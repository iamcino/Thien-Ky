//! The Host itself: one loop that owns every match. It has a thread of its own,
//! or whoever opened the Host runs it as a [`Pump`].
//!
//! Requests are stamped with Host time and queued under one lock, so the queue
//! is in time order. The loop therefore judges each command by when it
//! arrived, and a flag never overtakes a move that came in first.
//!
//! So there are two readings of a clock. Receipts and snapshots show it as of
//! the request's arrival. The database gets it as of now ([`Worker::durable`]),
//! because that is where a crash resumes the game.
use std::{
    collections::{hash_map::Entry, HashMap, HashSet, VecDeque},
    io::{self, Write},
    path::Path,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::json;
use tk_protocol::{Clock, Move, Side};
use tk_rules::{pgn, Position};

use crate::{
    game::{self, Cause, Change, Match},
    puzzle::{
        desk::{self, Desk},
        Puzzles,
    },
    saved::{Loaded, Saving},
    search::{Cancel, Done, Engines, Found, Need, Purpose, Searches, Threads},
    store::{Backup, Seats, Store, StoreError, StudyRow},
    wire::{
        self, command_payload, Call, Command, DecodeError, ErrorCode, Mode, Request, Response,
        Settings, Study,
    },
};

/// How much clock time a crash can give back at most.
const CHECKPOINT: Duration = Duration::from_secs(5);
/// Hint searches running at once, over all matches.
const MAX_HINTS: usize = 4;
/// Finished hints remembered, over all matches, for late cancels and retries.
const HINTS_KEPT: usize = 256;
/// Matches kept in memory before idle ones are dropped.
const MATCHES_KEPT: usize = 256;
/// Machine turns searched at once. Further ones wait their turn.
const MAX_TURNS: usize = 64;
/// Useless searches for one machine turn before the Host gives up on it.
const MAX_ATTEMPTS: u8 = 3;
/// Requests waiting for the Host at once, over all matches. Further ones are
/// `busy`. Every commit looks through what waits for its match, so a queue
/// without a limit could take the Host's whole time.
pub const MAX_WAITING: usize = 256;
/// The same for changes of seats and deletions. They have their own places, so
/// that a flood of requests cannot keep anyone from being shut out.
const MAX_ADMIN_WAITING: usize = 64;
/// Pause before the Host tries again what it could not store or start.
const RETRY: Duration = Duration::from_secs(1);

/// A clock that never goes back. It need not mean anything outside this process.
pub trait Time: Send + Sync {
    fn now(&self) -> Duration;
}

struct Monotonic(Instant);

impl Time for Monotonic {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Gets the answer to one request. On a Host thread it holds up every match,
/// and there it must not call what waits for the Host: [`Host::handle`],
/// [`Host::set_seats`], the deletions, [`Host::save`] and [`Host::load`] would
/// wait for themselves for ever. [`Host::submit`] is fine, and so is everything
/// else that takes a reply.
pub type Reply = Box<dyn FnOnce(Response) + Send>;

/// Gets what became of a change of seats or a deletion: whether the match or
/// study exists. The same holds for it as for a [`Reply`].
pub type AdminReply = Box<dyn FnOnce(Result<bool, StoreError>) + Send>;

/// Gets a player's matches as a text. The same holds for it as for a [`Reply`].
pub type SaveReply = Box<dyn FnOnce(Result<Saving, StoreError>) + Send>;

/// Gets what became of a text that was loaded. The same holds for it as for a
/// [`Reply`].
pub type LoadReply = Box<dyn FnOnce(Result<Loaded, StoreError>) + Send>;

/// Gets what the operator should know, above all why something was
/// `unavailable`. The same holds for it as for a [`Reply`].
pub type Log = Box<dyn Fn(&StoreError) + Send>;

/// What a Host gets from the system that it runs on.
pub struct Setup {
    pub time: Arc<dyn Time>,
    /// Without it, machine games and hints answer `unavailable`.
    pub searches: Option<Arc<dyn Searches>>,
    pub log: Log,
    /// Keeps the one file of the database before the Host upgrades it from an
    /// older version. With `None` the Host puts a copy beside it, which takes a
    /// file system.
    pub backup: Option<Backup>,
    pub puzzles: Puzzles,
}

impl Setup {
    /// The system's clock, a thread for each search, and standard error. Not
    /// for a browser, which has none of them.
    pub fn new(engines: Option<Arc<dyn Engines>>) -> Self {
        Self::with_time(engines, Arc::new(Monotonic(Instant::now())))
    }

    fn with_time(engines: Option<Arc<dyn Engines>>, time: Arc<dyn Time>) -> Self {
        Self {
            time,
            searches: engines.map(|e| Arc::new(Threads(e)) as Arc<dyn Searches>),
            log: Box::new(complain),
            backup: None,
            puzzles: Puzzles::bundled(),
        }
    }
}

/// Nobody may be reading, which `eprintln!` would answer with a panic.
fn complain(e: &StoreError) {
    let _ = writeln!(io::stderr(), "tk-host: {e}");
}

enum Job {
    Call {
        actor: String,
        call: Call,
        reply: Reply,
    },
    Searched {
        ticket: u64,
        /// The match, if the search was for the machine's move there.
        turn: Option<String>,
        found: Option<Found>,
    },
    Admin(Admin, AdminReply),
    Save(String, SaveReply),
    Load {
        actor: String,
        text: String,
        reply: LoadReply,
    },
    Stop,
}

enum Admin {
    Seats(String, String, Option<Seats>),
    DeleteMatch(String),
    DeleteStudy(String),
}

impl Job {
    /// The match in which this job may end somebody's turn, or change what
    /// later jobs may do there.
    fn concerns(&self) -> Option<&str> {
        match self {
            Self::Call { call, .. } => match &call.request {
                Request::Command { match_id, .. } => Some(match_id),
                _ => None,
            },
            Self::Searched { turn, .. } => turn.as_deref(),
            Self::Admin(Admin::Seats(id, ..) | Admin::DeleteMatch(id), _) => Some(id),
            // What loading does to a match is settled there and then.
            Self::Admin(Admin::DeleteStudy(_), _)
            | Self::Save(..)
            | Self::Load { .. }
            | Self::Stop => None,
        }
    }

    /// What there is to know about such a job before it is judged.
    fn attempt(&self) -> Option<Attempt> {
        match self {
            Self::Call { actor, call, .. } => match &call.request {
                Request::Command {
                    expected_rev,
                    as_side,
                    command,
                    ..
                } => Some(Attempt::Command {
                    actor: actor.clone(),
                    request_id: call.request_id.clone(),
                    expected_rev: *expected_rev,
                    side: *as_side,
                    command: command.clone(),
                }),
                _ => None,
            },
            Self::Searched { ticket, found, .. } => Some(Attempt::Machine {
                ticket: *ticket,
                best: found.as_ref().and_then(|f| f.report.best),
            }),
            Self::Admin(Admin::Seats(_, actor, seats), _) => Some(Attempt::Seats {
                actor: actor.clone(),
                seats: *seats,
            }),
            Self::Admin(Admin::DeleteMatch(_), _) => Some(Attempt::Delete),
            Self::Admin(Admin::DeleteStudy(_), _)
            | Self::Save(..)
            | Self::Load { .. }
            | Self::Stop => None,
        }
    }
}

enum Attempt {
    Command {
        actor: String,
        request_id: String,
        expected_rev: u64,
        side: Side,
        command: Command,
    },
    Machine {
        ticket: u64,
        best: Option<Move>,
    },
    Seats {
        actor: String,
        seats: Option<Seats>,
    },
    Delete,
}

struct Line {
    sender: Sender<(Duration, Job)>,
    /// How many requests and how many other calls the Host has not begun.
    requests: usize,
    admin: usize,
}

impl Line {
    /// The places for this kind of job and how many there are. The Host's own
    /// jobs need none: there is one for each search, and those are limited.
    fn places(&mut self, job: &Job) -> Option<(&mut usize, usize)> {
        match job {
            Job::Call { .. } => Some((&mut self.requests, MAX_WAITING)),
            Job::Admin(..) | Job::Save(..) | Job::Load { .. } => {
                Some((&mut self.admin, MAX_ADMIN_WAITING))
            }
            Job::Searched { .. } | Job::Stop => None,
        }
    }
}

#[derive(Clone)]
struct Inbox {
    line: Arc<Mutex<Line>>,
    time: Arc<dyn Time>,
}

impl Inbox {
    fn new(sender: Sender<(Duration, Job)>, time: Arc<dyn Time>) -> Self {
        let line = Line {
            sender,
            requests: 0,
            admin: 0,
        };
        Self {
            line: Arc::new(Mutex::new(line)),
            time,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives the job back if too many wait already.
    fn send(&self, job: Job) -> Result<(), Job> {
        let mut line = self.lock();
        if line
            .places(&job)
            .is_some_and(|(taken, places)| *taken >= places)
        {
            return Err(job);
        }
        if let Some((taken, _)) = line.places(&job) {
            *taken += 1;
        }
        if let Err(SendError((_, job))) = line.sender.send((self.time.now(), job)) {
            // The Host has stopped. Dropping the job is the answer.
            if let Some((taken, _)) = line.places(&job) {
                *taken -= 1;
            }
        }
        Ok(())
    }

    /// The Host begins with this job, so its place is free.
    fn begin(&self, job: &Job) {
        if let Some((taken, _)) = self.lock().places(job) {
            *taken -= 1;
        }
    }
}

/// The match service. Share it between threads with an [`Arc`].
///
/// `actor` is the identity that the transport established. It never comes from
/// the message itself.
pub struct Host {
    inbox: Inbox,
    /// `None` if there is a [`Pump`] instead.
    worker: Option<JoinHandle<()>>,
}

/// The work of a Host that has no thread of its own, as in a browser. Nothing
/// happens in the Host unless [`Pump::run`] is called.
///
/// To close such a Host, drop the [`Host`] and run the pump once more.
/// Dropping the pump instead is like a crash: no further reply runs, and the
/// clocks stay as they were last written.
pub struct Pump(Option<Worker>);

impl Pump {
    /// Does everything there is to do, answers included, and returns how long
    /// there will be nothing more. Call it again when that time is over, and
    /// before that whenever something has been handed to the Host or a search
    /// has ended. `None` once the Host is closed: all is written and the
    /// database is free.
    pub fn run(&mut self) -> Option<Duration> {
        let wait = self.0.as_mut()?.pump();
        if wait.is_none() {
            self.0 = None;
        }
        wait
    }

    /// Writes the running clocks now and not only every five seconds, for when
    /// the Host may soon end without being closed, as a page that is left. This
    /// alone; [`Pump::run`] has to be called as usual after it.
    pub fn save_clocks(&mut self) {
        if let Some(worker) = &mut self.0 {
            let now = worker.catch_up();
            worker.checkpoint(now, |_| true);
        }
    }
}

impl Host {
    /// Opens or creates the database, upgrading an older one.
    pub fn open(path: &Path, engines: Option<Arc<dyn Engines>>) -> Result<Self, StoreError> {
        Self::with_time(path, engines, Arc::new(Monotonic(Instant::now())))
    }

    pub fn with_time(
        path: &Path,
        engines: Option<Arc<dyn Engines>>,
        time: Arc<dyn Time>,
    ) -> Result<Self, StoreError> {
        Self::with(path, Setup::with_time(engines, time))
    }

    /// A Host on a thread of its own.
    pub fn with(path: &Path, setup: Setup) -> Result<Self, StoreError> {
        let (inbox, worker) = Worker::open(path, setup)?;
        let worker = thread::Builder::new()
            .name("tk-host".to_owned())
            .spawn(move || worker.run())
            .map_err(|e| StoreError::Damaged(format!("no thread: {e}")))?;
        Ok(Self {
            inbox,
            worker: Some(worker),
        })
    }

    /// A Host that works only while its [`Pump`] runs. What waits for the Host
    /// ([`Host::handle`], [`Host::set_seats`], the deletions, [`Host::save`] and
    /// [`Host::load`]) would wait for ever on the pump's own thread; use what
    /// takes a reply there.
    pub fn without_thread(path: &Path, setup: Setup) -> Result<(Self, Pump), StoreError> {
        let (inbox, worker) = Worker::open(path, setup)?;
        let host = Self {
            inbox,
            worker: None,
        };
        Ok((host, Pump(Some(worker))))
    }

    /// Queues a request. `reply` runs once and must be quick: on a Host thread,
    /// or on this one if the request is not queued at all, because it breaks a
    /// limit of the wire (`invalid_request`) or [`MAX_WAITING`] others wait
    /// (`busy`; nothing has happened, so it may be sent again as it is).
    /// Hints answer later than requests queued after them.
    pub fn submit(&self, actor: &str, call: Call, reply: Reply) {
        if !call.within_limits() {
            return reply(error(ErrorCode::InvalidRequest, None));
        }
        let job = Job::Call {
            actor: actor.to_owned(),
            call,
            reply,
        };
        if let Err(Job::Call { reply, .. }) = self.inbox.send(job) {
            reply(error(ErrorCode::Busy, None));
        }
    }

    /// Waits for the answer.
    pub fn handle(&self, actor: &str, call: Call) -> Response {
        let (sender, answer) = mpsc::channel();
        let reply = Box::new(move |response| drop(sender.send(response)));
        self.submit(actor, call, reply);
        answer.recv().unwrap_or(error(ErrorCode::Unavailable, None))
    }

    /// One JSON message in, one out. An error means that the message cannot be
    /// answered on the wire and `reply` will not run.
    pub fn submit_wire(
        &self,
        actor: &str,
        message: &[u8],
        reply: impl FnOnce(String) + Send + 'static,
    ) -> Result<(), DecodeError> {
        match wire::decode(message) {
            Ok(call) => {
                let id = call.request_id.clone();
                let reply = move |response| reply(wire::encode(&id, &response));
                self.submit(actor, call, Box::new(reply));
            }
            Err(DecodeError::Invalid { request_id }) => reply(wire::encode(
                &request_id,
                &error(ErrorCode::InvalidRequest, None),
            )),
            Err(DecodeError::Transport) => return Err(DecodeError::Transport),
        }
        Ok(())
    }

    /// Lets `actor` see a match and hold these seats; `None` takes everything
    /// away. Old receipts that show a lost seat are no longer repeated. The
    /// machine's seat is refused. Returns whether the match exists.
    pub fn set_seats(
        &self,
        match_id: &str,
        actor: &str,
        seats: Option<Seats>,
    ) -> Result<bool, StoreError> {
        wait_for(|reply| self.submit_seats(match_id, actor, seats, reply))
    }

    /// Deletes a match with its receipts. Returns whether it existed.
    pub fn delete_match(&self, match_id: &str) -> Result<bool, StoreError> {
        wait_for(|reply| self.submit_match_deletion(match_id, reply))
    }

    pub fn delete_study(&self, study_id: &str) -> Result<bool, StoreError> {
        wait_for(|reply| self.submit_study_deletion(study_id, reply))
    }

    /// [`Host::set_seats`] without waiting. `reply` runs as in
    /// [`Host::submit`]; here [`StoreError::Busy`] says that too many wait.
    pub fn submit_seats(
        &self,
        match_id: &str,
        actor: &str,
        seats: Option<Seats>,
        reply: AdminReply,
    ) {
        let admin = Admin::Seats(match_id.to_owned(), actor.to_owned(), seats);
        self.admin(admin, reply);
    }

    /// [`Host::delete_match`] without waiting, like [`Host::submit_seats`].
    pub fn submit_match_deletion(&self, match_id: &str, reply: AdminReply) {
        self.admin(Admin::DeleteMatch(match_id.to_owned()), reply);
    }

    /// [`Host::delete_study`] without waiting, like [`Host::submit_seats`].
    pub fn submit_study_deletion(&self, study_id: &str, reply: AdminReply) {
        self.admin(Admin::DeleteStudy(study_id.to_owned()), reply);
    }

    /// Everything that `actor` has created, as a text to keep somewhere else:
    /// matches with their whole history, also unfinished ones, studies, and the
    /// puzzles that they have opened. Hints in ordinary matches, and matches that
    /// somebody else created, are not in it.
    pub fn save(&self, actor: &str) -> Result<Saving, StoreError> {
        wait_for(|reply| self.submit_save(actor, reply))
    }

    /// Takes up what such a text holds, for `actor`, whoever saved it. This only
    /// ever adds: a match that is not here, or the rest of one that is here up
    /// to some revision. What differs otherwise stays as it is here. An error
    /// means that nothing has changed.
    pub fn load(&self, actor: &str, text: String) -> Result<Loaded, StoreError> {
        wait_for(|reply| self.submit_load(actor, text, reply))
    }

    /// [`Host::save`] without waiting, like [`Host::submit_seats`].
    pub fn submit_save(&self, actor: &str, reply: SaveReply) {
        if let Err(Job::Save(_, reply)) = self.inbox.send(Job::Save(actor.to_owned(), reply)) {
            reply(Err(StoreError::Busy));
        }
    }

    /// [`Host::load`] without waiting, like [`Host::submit_seats`].
    pub fn submit_load(&self, actor: &str, text: String, reply: LoadReply) {
        let actor = actor.to_owned();
        let job = Job::Load { actor, text, reply };
        if let Err(Job::Load { reply, .. }) = self.inbox.send(job) {
            reply(Err(StoreError::Busy));
        }
    }

    fn admin(&self, admin: Admin, reply: AdminReply) {
        if let Err(Job::Admin(_, reply)) = self.inbox.send(Job::Admin(admin, reply)) {
            reply(Err(StoreError::Busy));
        }
    }
}

type Answer<T> = Box<dyn FnOnce(Result<T, StoreError>) + Send>;

fn wait_for<T: Send + 'static>(submit: impl FnOnce(Answer<T>)) -> Result<T, StoreError> {
    let (sender, answer) = mpsc::channel();
    submit(Box::new(move |result| drop(sender.send(result))));
    answer
        .recv()
        .unwrap_or_else(|_| Err(StoreError::Damaged("the Host has stopped".to_owned())))
}

impl Drop for Host {
    /// Answers what is queued, stops searches and writes the clocks.
    fn drop(&mut self) {
        let _ = self.inbox.send(Job::Stop);
        if let Some(worker) = self.worker.take() {
            // A reply may hold the last reference; that thread ends by itself.
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

pub(crate) struct Refusal {
    pub(crate) code: ErrorCode,
    rev: Option<u64>,
    /// The wire says only `unavailable`; the operator needs to know why.
    cause: Option<StoreError>,
}

impl Refusal {
    /// The same, for a match that stands there.
    pub(crate) fn at(self, rev: Option<u64>) -> Self {
        Self { rev, ..self }
    }
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        Self {
            cause: Some(e),
            ..refuse(ErrorCode::Unavailable, None)
        }
    }
}

pub(crate) fn refuse(code: ErrorCode, rev: Option<u64>) -> Refusal {
    Refusal {
        code,
        rev,
        cause: None,
    }
}

fn error(code: ErrorCode, current_rev: Option<u64>) -> Response {
    Response::Error { code, current_rev }
}

/// A caller's code must not take the Host down with it.
fn answer<T>(reply: Box<dyn FnOnce(T) + Send>, response: T) {
    let reply = std::panic::AssertUnwindSafe(|| reply(response));
    let _ = std::panic::catch_unwind(reply);
}

/// Undo and pause change the game for both players, so in a local match they
/// need one owner for both seats.
fn may_send(m: &Match, held: Seats, side: Side, command: &Command) -> bool {
    let shared = m.settings.mode == Mode::Local && held != Seats::BOTH;
    held.without(m.machine_side()).holds(side) && (!shared || matches!(command, Command::Rules(_)))
}

/// The match still stands at `expected_rev` with time on its clock.
fn stands_at(m: &Match, expected_rev: u64, now: Duration) -> Result<(), Refusal> {
    if m.rev != expected_rev {
        return Err(refuse(ErrorCode::StaleRevision, Some(m.rev)));
    }
    if m.time_is_up(now) {
        return Err(refuse(ErrorCode::Unavailable, Some(m.rev)));
    }
    Ok(())
}

/// What a command sent at `now` under a new request ID makes of the match.
pub(crate) fn judge(
    m: &Match,
    held: Seats,
    (expected_rev, side, command): (u64, Side, &Command),
    now: Duration,
) -> Result<(Match, Change), Refusal> {
    stands_at(m, expected_rev, now)?;
    if !may_send(m, held, side, command) {
        return Err(refuse(ErrorCode::Forbidden, Some(m.rev)));
    }
    let mut next = m.clone();
    next.charge(now);
    let change = next
        .apply(side, command)
        .map_err(|code| refuse(code, Some(m.rev)))?;
    Ok((next, change))
}

/// What the machine's move makes of the match. The rules decide again: an
/// illegal move changes nothing.
pub(crate) fn machine_plays(m: &Match, mv: Move, now: Duration) -> Option<(Match, Change)> {
    let machine = m.machine_side().filter(|_| m.machine_to_move())?;
    let mut next = m.clone();
    next.charge(now);
    let play = Command::Rules(tk_protocol::Command::Play(mv));
    let change = next.apply(machine, &play).ok()?;
    Some((next, change))
}

/// The machine turns down every draw offer.
pub(crate) fn machine_declines(m: &Match, now: Duration) -> Option<(Match, Change)> {
    let machine = m.machine_side().filter(|_| m.offered_to_machine())?;
    let mut next = m.clone();
    next.charge(now);
    let decline = Command::Rules(tk_protocol::Command::AnswerDraw { accept: false });
    let change = next.apply(machine, &decline).ok()?;
    Some((next, change))
}

/// The match once the machine has answered an open offer, if there is one.
fn foresee_answer(m: &mut Match) {
    if let Some((mut next, change)) = machine_declines(m, Duration::ZERO) {
        next.next_rev(change);
        *m = next;
    }
}

/// The search for one machine turn.
struct Turn {
    turn_rev: u64,
    attempts: u8,
    /// `None` once the Host has given up.
    running: Option<(u64, Cancel)>,
}

struct Hint {
    ticket: u64,
    cancel: Cancel,
    actor: String,
    request_id: String,
    asked: (String, u64, Side),
    reply: Reply,
}

struct FinishedHint {
    actor: String,
    request_id: String,
    asked: (String, u64, Side),
    response: Response,
}

/// Up to when a stored clock is charged, and when it was written. The first is
/// earlier if a waiting job held the clock back.
#[derive(Clone, Copy)]
struct Until {
    at: Duration,
    now: Duration,
}

/// Where the match stands whose waiting jobs are looked at.
#[derive(Clone, Copy)]
enum Stage<'a> {
    Stored,
    /// Its latest revision is only being stored, for this actor's request. If
    /// it is a draw offer to the machine, the answer follows at once.
    Storing(Option<(&'a str, &'a str)>),
}

struct Worker {
    store: Store,
    puzzles: Puzzles,
    searches: Option<Arc<dyn Searches>>,
    log: Log,
    inbox: Inbox,
    jobs: Receiver<(Duration, Job)>,
    /// Jobs taken from the channel but not handled yet, oldest first.
    queue: VecDeque<(Duration, Job)>,
    /// For each match, the queued jobs that concern it and when they came in.
    waiting: HashMap<String, VecDeque<(Duration, Attempt)>>,
    /// Matches in which this job did something, or tried to.
    touched: HashSet<String>,
    /// The time that the stored clock of a match stands for.
    stored: HashMap<String, Until>,
    /// When to come back to what the Host owes a match by itself, after a
    /// write failed or no search could start.
    retries: HashMap<String, Duration>,
    matches: HashMap<String, Match>,
    turns: HashMap<String, Turn>,
    hints: Vec<Hint>,
    finished_hints: VecDeque<FinishedHint>,
    /// Tickets of searches that have not ended, cancelled ones included.
    hint_threads: Vec<u64>,
    turn_threads: Vec<u64>,
    tickets: u64,
    checkpoint_at: Duration,
}

impl Worker {
    fn open(path: &Path, setup: Setup) -> Result<(Inbox, Self), StoreError> {
        let store = Store::open(path, setup.backup.as_ref())?;
        let (sender, jobs) = mpsc::channel();
        let inbox = Inbox::new(sender, setup.time);
        let (searches, log) = (setup.searches, setup.log);
        let worker = Self::new(store, setup.puzzles, searches, log, inbox.clone(), jobs);
        Ok((inbox, worker))
    }

    fn new(
        store: Store,
        puzzles: Puzzles,
        searches: Option<Arc<dyn Searches>>,
        log: Log,
        inbox: Inbox,
        jobs: Receiver<(Duration, Job)>,
    ) -> Self {
        Self {
            store,
            puzzles,
            searches,
            log,
            inbox,
            jobs,
            queue: VecDeque::new(),
            waiting: HashMap::new(),
            touched: HashSet::new(),
            stored: HashMap::new(),
            retries: HashMap::new(),
            matches: HashMap::new(),
            turns: HashMap::new(),
            hints: Vec::new(),
            finished_hints: VecDeque::new(),
            hint_threads: Vec::new(),
            turn_threads: Vec::new(),
            tickets: 0,
            checkpoint_at: Duration::ZERO,
        }
    }

    fn run(mut self) {
        while let Some(wait) = self.pump() {
            match self.jobs.recv_timeout(wait) {
                Ok(job) => self.queue_up(job),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Does all there is to do and returns how long there is nothing more.
    /// `None` once it has been told to stop.
    fn pump(&mut self) -> Option<Duration> {
        loop {
            let now = self.catch_up();
            let Some((came_in, job)) = self.next() else {
                if let Some(wait) = self.rest(now) {
                    return Some(wait);
                }
                continue;
            };
            if matches!(job, Job::Stop) {
                self.stop(came_in);
                return None;
            }
            self.step(came_in, job);
        }
    }

    fn report(&self, e: &StoreError) {
        let log = std::panic::AssertUnwindSafe(|| (self.log)(e));
        let _ = std::panic::catch_unwind(log);
    }

    /// With nothing in the queue: does what time alone brings, and returns how
    /// long there is nothing more to do. `None` if jobs came in meanwhile. The
    /// Host itself may have caused them: a reply that asks for more, or a search
    /// that ended as soon as it was started or cancelled.
    fn rest(&mut self, now: Duration) -> Option<Duration> {
        self.flag_all(now);
        self.checkpoint_if_due(now);
        self.retry_due(now);
        let until = now + self.idle(now);
        // Nothing may decide to wait on what it saw before this.
        let later = self.catch_up();
        self.queue.is_empty().then(|| until.saturating_sub(later))
    }

    /// Takes over everything sent so far and returns the time. Whatever comes
    /// later is stamped later: under the lock nobody is between taking a stamp
    /// and sending.
    fn catch_up(&mut self) -> Duration {
        let inbox = self.inbox.clone();
        let _sending = inbox.lock();
        while let Ok(job) = self.jobs.try_recv() {
            self.queue_up(job);
        }
        inbox.time.now()
    }

    fn queue_up(&mut self, (came_in, job): (Duration, Job)) {
        if let Some((id, attempt)) = job.concerns().zip(job.attempt()) {
            let waiting = self.waiting.entry(id.to_owned()).or_default();
            waiting.push_back((came_in, attempt));
        }
        self.queue.push_back((came_in, job));
    }

    fn next(&mut self) -> Option<(Duration, Job)> {
        let (came_in, job) = self.queue.pop_front()?;
        self.inbox.begin(&job);
        if let Some(id) = job.concerns() {
            if let Some(waiting) = self.waiting.get_mut(id) {
                waiting.pop_front();
                if waiting.is_empty() {
                    self.waiting.remove(id);
                }
            }
        }
        Some((came_in, job))
    }

    /// Up to when the running side's time is certainly used: until now, or
    /// until a job came in that stops that clock and only waits for the Host.
    /// `now` must be from [`Worker::catch_up`].
    ///
    /// Plays through what waits for this match, in order and by the rules that
    /// will judge it, because one job can decide what becomes of the next. Only
    /// a failing database is not foreseen; see [`Worker::settle`].
    fn certain(&self, m: &Match, stage: Stage<'_>, now: Duration) -> Result<Duration, StoreError> {
        let Some(waiting) = self.waiting.get(&m.id).filter(|_| m.running().is_some()) else {
            return Ok(now);
        };
        let mut m = m.clone();
        let mut seats: HashMap<&str, Option<Seats>> = HashMap::new();
        let mut used = HashSet::new();
        // After how many of these jobs the machine answers an open offer even
        // if none of them makes it.
        let answers_after = match stage {
            Stage::Storing(by) => {
                used.extend(by);
                Some(0)
            }
            Stage::Stored => self.retried_after(&m.id),
        };
        let waiting = waiting.iter().enumerate();
        for (n, (came_in, attempt)) in waiting.take_while(|(_, (came_in, _))| *came_in < now) {
            if answers_after.is_some_and(|after| after <= n) {
                foresee_answer(&mut m);
            }
            let next = match attempt {
                Attempt::Delete => return Ok(now),
                Attempt::Seats {
                    actor,
                    seats: given,
                } => {
                    if given.is_none_or(|s| s == s.without(m.machine_side())) {
                        seats.insert(actor, *given);
                    }
                    continue;
                }
                Attempt::Machine { ticket, best } => {
                    let turn = self.turns.get(&m.id);
                    let running = turn.and_then(|t| t.running.as_ref());
                    if running.is_none_or(|(running, _)| running != ticket) {
                        continue;
                    }
                    best.and_then(|mv| machine_plays(&m, mv, *came_in))
                }
                Attempt::Command {
                    actor,
                    request_id,
                    expected_rev,
                    side,
                    command,
                } => {
                    let held = match seats.entry(actor) {
                        Entry::Occupied(known) => *known.get(),
                        Entry::Vacant(place) => *place.insert(self.store.seats(&m.id, actor)?),
                    };
                    let sent = (*expected_rev, *side, command);
                    let next = held.and_then(|held| judge(&m, held, sent, *came_in).ok());
                    // An ID that is taken makes nothing happen, whatever for.
                    if next.is_some()
                        && (self.store.receipt(&m.id, actor, request_id)?.is_some()
                            || !used.insert((actor.as_str(), request_id.as_str())))
                    {
                        None
                    } else {
                        next
                    }
                }
            };
            if let Some((next, change)) = next {
                if change.undone > 0 || next.running() != m.running() {
                    return Ok(*came_in);
                }
                m = next;
                m.next_rev(change);
            }
            foresee_answer(&mut m);
        }
        Ok(now)
    }

    /// If the machine still owes this match an answer because a write failed:
    /// how many of the jobs waiting for the match come before the next try.
    fn retried_after(&self, id: &str) -> Option<usize> {
        let due = self.retries.get(id)?;
        let last = self.queue.iter().position(|(at, _)| at >= due)?;
        let before = self.queue.iter().take(last + 1);
        Some(before.filter(|(_, job)| job.concerns() == Some(id)).count())
    }

    /// The clock of `m` for the database, and the time it stands for. Once it
    /// is written, put it in `stored`.
    fn durable(
        &mut self,
        m: &Match,
        stage: Stage<'_>,
    ) -> Result<(Option<Clock>, Until), StoreError> {
        let now = self.catch_up();
        let at = self.certain(m, stage, now)?;
        Ok((m.reading(at), Until { at, now }))
    }

    /// Looks again at the stored clock after a job that may have ended
    /// otherwise than foreseen, for whatever reason: a write or a read failed,
    /// or the job that held the clock back is through. Corrects it both ways.
    fn settle(&mut self, id: &str) {
        let Some(stored) = self.stored.get(id).copied() else {
            return;
        };
        let now = self.catch_up();
        let Some(m) = self.matches.get(id) else {
            return;
        };
        let held = stored.at < stored.now;
        let right = match self.certain(m, Stage::Stored, now) {
            Ok(certain) => certain == stored.at || certain > stored.at && !held,
            Err(_) => false,
        };
        if !right {
            self.checkpoint(now, |other| other == id);
        }
    }

    fn step(&mut self, came_in: Duration, job: Job) {
        self.flag_all(came_in);
        self.touched.extend(job.concerns().map(str::to_owned));
        match job {
            Job::Call { actor, call, reply } => self.call(&actor, call, reply, came_in),
            Job::Searched { ticket, found, .. } => self.searched(ticket, found, came_in),
            Job::Admin(admin, reply) => {
                let result = self.admin(admin);
                answer(reply, result);
            }
            Job::Save(actor, reply) => {
                // The clocks in the database may be seconds old.
                let now = self.catch_up();
                self.checkpoint(now, |_| true);
                answer(reply, self.store.save(&actor, &self.puzzles));
            }
            Job::Load { actor, text, reply } => {
                let result = self.load(&actor, &text);
                answer(reply, result);
            }
            Job::Stop => {}
        }
        self.retry_due(came_in);
        for id in std::mem::take(&mut self.touched) {
            self.settle(&id);
        }
        let now = self.catch_up();
        self.checkpoint_if_due(now);
    }

    /// How long until a flag, a checkpoint or a retry is due.
    fn idle(&self, now: Duration) -> Duration {
        let flag = self.matches.values().filter_map(Match::flag_at).min();
        // One that is already due has just failed to be stored. Try again, but
        // not in a tight loop.
        let flag = flag.map(|at| if at <= now { now + RETRY } else { at });
        let checkpoint = flag.map(|_| self.checkpoint_at);
        let retry = self.retries.values().min().copied();
        [flag, checkpoint, retry]
            .into_iter()
            .flatten()
            .min()
            .map_or(Duration::from_secs(3600), |at| at.saturating_sub(now))
    }

    fn retry_due(&mut self, now: Duration) {
        let due: Vec<String> = self
            .retries
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.retries.remove(&id);
            self.advance(&id, now);
        }
    }

    fn checkpoint_if_due(&mut self, now: Duration) {
        if now >= self.checkpoint_at {
            self.checkpoint_at = now + CHECKPOINT;
            self.checkpoint(now, |_| true);
        }
    }

    /// Writes the running clocks of these matches.
    fn checkpoint(&mut self, now: Duration, which: impl Fn(&str) -> bool) {
        if let Err(e) = self.try_checkpoint(now, which) {
            self.report(&e);
            self.checkpoint_at = self.checkpoint_at.min(now + RETRY);
        }
    }

    /// Writes what it can even if some match cannot be judged.
    fn try_checkpoint(
        &mut self,
        now: Duration,
        which: impl Fn(&str) -> bool,
    ) -> Result<(), StoreError> {
        let mut clocks = Vec::new();
        let mut unknown = Ok(());
        for m in self.matches.values().filter(|m| which(&m.id)) {
            if m.running().is_none() {
                continue;
            }
            match self.certain(m, Stage::Stored, now) {
                Ok(at) => clocks.extend(m.reading(at).map(|left| (m, at, left))),
                Err(e) => unknown = Err(e),
            }
        }
        let rows: Vec<_> = clocks
            .iter()
            .map(|(m, _, left)| (m.id.as_str(), *left, m.seq_reserved()))
            .collect();
        self.store.checkpoint(&rows)?;
        for (m, at, _) in clocks {
            self.stored.insert(m.id.clone(), Until { at, now });
        }
        unknown
    }

    /// Nobody can send anything once the Host is being dropped, so the time it
    /// then takes to answer the queue is not charged to anyone.
    fn stop(&mut self, came_in: Duration) {
        self.flag_all(came_in);
        self.checkpoint(came_in, |_| true);
        for turn in self.turns.values() {
            if let Some((_, cancel)) = &turn.running {
                cancel();
            }
        }
        for hint in std::mem::take(&mut self.hints) {
            (hint.cancel)();
            answer(hint.reply, error(ErrorCode::Unavailable, None));
        }
    }

    /// Ends every match whose running side had no time left by `now`.
    fn flag_all(&mut self, now: Duration) {
        let due: Vec<String> = self
            .matches
            .values()
            .filter(|m| m.time_is_up(now))
            .map(|m| m.id.clone())
            .collect();
        for id in due {
            self.flag(&id, now);
        }
    }

    /// If this cannot be stored, time stays up and nothing else can happen in
    /// the match. The next job, or a second later the Host itself, tries again.
    fn flag(&mut self, id: &str, now: Duration) {
        let mut next = self.matches[id].clone();
        next.charge(now);
        if next.flag().is_some() {
            let body = json!({"type": "flag_fall"}).to_string();
            if let Err(e) = self.commit_as_host(next, body, Change::default()) {
                self.report(&e);
            }
        }
    }

    fn commit_as_host(
        &mut self,
        next: Match,
        body: String,
        change: Change,
    ) -> Result<(), StoreError> {
        let cause = Cause {
            actor: None,
            request_id: None,
            body,
            seats: Seats::default(),
        };
        self.commit(next, cause, change).map(drop)
    }

    /// Stores the next revision and only then lets anyone see it.
    fn commit(
        &mut self,
        mut next: Match,
        cause: Cause<'_>,
        change: Change,
    ) -> Result<Response, StoreError> {
        let seats = cause.seats;
        let stage = Stage::Storing(cause.actor.zip(cause.request_id));
        let event = next.next_event(cause, change);
        let (left, until) = self.durable(&next, stage)?;
        self.store
            .commit(&next.id, &event, left, next.seq_reserved())?;
        self.stored.insert(next.id.clone(), until);
        let response = Response::Receipt {
            snapshot: Box::new(next.snapshot(event.clock, seats)),
            claim: change.claim,
        };
        let (id, rev, turn_rev) = (next.id.clone(), next.rev, next.turn_rev);
        if next.finished() {
            self.forget(&id);
        }
        self.matches.insert(id.clone(), next);
        if self.turns.get(&id).is_some_and(|t| t.turn_rev != turn_rev) {
            self.drop_turn(&id);
        }
        self.end_hints(|h| h.asked.0 == id, ErrorCode::StaleRevision, Some(rev));
        Ok(response)
    }

    /// Lets go of what the engine keeps for this match.
    fn forget(&self, id: &str) {
        if let Some(searches) = &self.searches {
            searches.forget(id);
        }
    }

    fn drop_turn(&mut self, id: &str) {
        if let Some((_, cancel)) = self.turns.remove(id).and_then(|t| t.running) {
            cancel();
        }
    }

    /// Does what the Host owes this match by itself: the machine turns down an
    /// open draw offer, and thinks when it is on turn.
    fn advance(&mut self, id: &str, now: Duration) {
        let Some(m) = self.matches.get(id) else {
            return;
        };
        self.touched.insert(id.to_owned());
        if let Some((next, change)) = machine_declines(m, now) {
            let body = json!({"type": "machine_declines_draw"}).to_string();
            if let Err(e) = self.commit_as_host(next, body, change) {
                self.report(&e);
                self.retries.insert(id.to_owned(), now + RETRY);
            }
        }
        self.think(id, now);
    }

    /// Starts the machine's search unless this turn already has had one.
    fn think(&mut self, id: &str, now: Duration) {
        let Some(m) = self.matches.get(id).filter(|m| m.machine_to_move()) else {
            return self.drop_turn(id);
        };
        let Some(opponent) = m.opponent() else {
            return;
        };
        let turn_rev = m.turn_rev;
        let attempts = match self.turns.get(id) {
            Some(t) if t.running.is_some() || t.attempts >= MAX_ATTEMPTS => return,
            Some(t) => t.attempts,
            None => 0,
        };
        if self.searches.is_none() {
            return;
        }
        let running = if self.turn_threads.len() < MAX_TURNS {
            self.search(id, Purpose::Machine(opponent))
        } else {
            None
        };
        match &running {
            Some((ticket, _)) => self.turn_threads.push(*ticket),
            None => {
                self.retries.insert(id.to_owned(), now + RETRY);
            }
        }
        self.turns.insert(
            id.to_owned(),
            Turn {
                turn_rev,
                attempts,
                running,
            },
        );
    }

    /// `None` if no search can start now.
    fn search(&mut self, id: &str, purpose: Purpose) -> Option<(u64, Cancel)> {
        let m = self.matches.get(id)?;
        let searches = self.searches.as_ref()?;
        let increment = m.settings.time.map_or(0, |t| t.increment_ms);
        let need = Need {
            purpose,
            match_id: id.to_owned(),
            // As the engine starts, not as of the request that led here.
            clock: m.reading(self.inbox.time.now()).map(|c| (c, increment)),
        };
        self.tickets += 1;
        let ticket = self.tickets;
        let turn = matches!(purpose, Purpose::Machine(_)).then(|| id.to_owned());
        let inbox = self.inbox.clone();
        let done = Done::new(move |found| {
            let _ = inbox.send(Job::Searched {
                ticket,
                turn,
                found,
            });
        });
        // If it does not start, `done` may still send its job. Nobody waits for
        // that ticket, so the job does nothing.
        let cancel = searches.start(need, m.game(), done)?;
        Some((ticket, cancel))
    }

    fn searched(&mut self, ticket: u64, found: Option<Found>, now: Duration) {
        self.hint_threads.retain(|&t| t != ticket);
        self.turn_threads.retain(|&t| t != ticket);
        let best = found.as_ref().and_then(|f| f.report.best);
        if let Some(i) = self.hints.iter().position(|h| h.ticket == ticket) {
            // A hint outlives no revision, so the match still stands as asked.
            let hint = self.hints.swap_remove(i);
            let (id, rev, _) = &hint.asked;
            let legal = self.matches.get(id).zip(best).filter(|(m, mv)| {
                m.rev == *rev
                    && !m.finished()
                    && !m.time_is_up(now)
                    && m.game().position().is_legal(*mv)
            });
            let response = match legal {
                Some((_, mv)) => Response::Hint {
                    match_id: id.clone(),
                    rev: *rev,
                    mv,
                },
                None => error(ErrorCode::Unavailable, Some(*rev)),
            };
            return self.end_hint(hint, response);
        }
        let Some((id, turn)) = self
            .turns
            .iter_mut()
            .find(|(_, t)| t.running.as_ref().is_some_and(|(n, _)| *n == ticket))
        else {
            return; // Cancelled earlier: nobody wants this result any more.
        };
        turn.running = None;
        turn.attempts += 1;
        let id = id.clone();
        match self.machine_moves(&id, best, found, now) {
            Ok(()) => self.advance(&id, now),
            Err(e) => {
                self.report(&e);
                // The search was fine, so it does not count as useless.
                if let Some(turn) = self.turns.get_mut(&id) {
                    turn.attempts -= 1;
                }
                self.retries.insert(id, now + RETRY);
            }
        }
    }

    fn machine_moves(
        &mut self,
        id: &str,
        best: Option<Move>,
        found: Option<Found>,
        now: Duration,
    ) -> Result<(), StoreError> {
        let (Some(m), Some(mv), Some(found)) = (self.matches.get(id), best, found) else {
            return Ok(());
        };
        let Some((mut next, change)) = machine_plays(m, mv, now) else {
            return Ok(());
        };
        let Found { report, used } = found;
        next.used = used.or(next.used);
        let body = json!({
            "type": "machine_move",
            "model_id": report.model_id,
            "nodes": report.nodes,
            "depth": report.depth,
            "strength": used.map(tk_engine::Strength::points),
        });
        self.commit_as_host(next, body.to_string(), change)
    }

    /// Ends running hints with an error, their callers' cancels aside.
    fn end_hints(&mut self, which: impl Fn(&Hint) -> bool, code: ErrorCode, rev: Option<u64>) {
        let (end, keep) = std::mem::take(&mut self.hints).into_iter().partition(which);
        self.hints = keep;
        for hint in end {
            (hint.cancel)();
            self.end_hint(hint, error(code, rev));
        }
    }

    fn end_hint(&mut self, hint: Hint, response: Response) {
        if self.finished_hints.len() == HINTS_KEPT {
            self.finished_hints.pop_front();
        }
        self.finished_hints.push_back(FinishedHint {
            actor: hint.actor,
            request_id: hint.request_id,
            asked: hint.asked,
            response: response.clone(),
        });
        answer(hint.reply, response);
    }

    fn admin(&mut self, admin: Admin) -> Result<bool, StoreError> {
        match admin {
            Admin::Seats(id, actor, seats) => {
                let known = self.store.set_seats(&id, &actor, seats)?;
                let seats = seats.unwrap_or_default();
                self.end_hints(
                    |h| h.asked.0 == id && h.actor == actor && !seats.holds(h.asked.2),
                    ErrorCode::Forbidden,
                    None,
                );
                Ok(known)
            }
            Admin::DeleteMatch(id) => {
                let known = self.store.delete_match(&id)?;
                self.drop_turn(&id);
                self.forget(&id);
                self.end_hints(|h| h.asked.0 == id, ErrorCode::NotFound, None);
                self.finished_hints.retain(|h| h.asked.0 != id);
                self.matches.remove(&id);
                self.retries.remove(&id);
                self.stored.remove(&id);
                Ok(known)
            }
            Admin::DeleteStudy(id) => self.store.delete_study(&id),
        }
    }

    fn load(&mut self, actor: &str, text: &str) -> Result<Loaded, StoreError> {
        let loaded = self.store.load_saved(actor, text, &self.puzzles)?;
        // These are not as this Host remembers them any more.
        for id in &loaded.matches.continued {
            self.drop_turn(id);
            self.forget(id);
            let rev = self.store.load(id).ok().flatten().map(|row| row.rev);
            self.end_hints(|h| h.asked.0 == *id, ErrorCode::StaleRevision, rev);
            self.matches.remove(id);
            self.retries.remove(id);
            self.stored.remove(id);
        }
        Ok(loaded)
    }

    fn call(&mut self, actor: &str, call: Call, reply: Reply, now: Duration) {
        let request_id = call.request_id;
        if desk::is_for(&call.request) {
            let mut desk = Desk {
                store: &mut self.store,
                puzzles: &self.puzzles,
                actor,
                request_id: &request_id,
            };
            let result = desk.answer(&call.request);
            let response = result.unwrap_or_else(|refusal| self.refused(refusal));
            return answer(reply, response);
        }
        let mut touched = None;
        let result = match call.request {
            Request::CreateMatch { settings } => self
                .create(actor, &request_id, settings, now)
                .map(|(id, response)| {
                    touched = Some(id);
                    response
                }),
            Request::Command {
                match_id,
                expected_rev,
                as_side,
                command,
            } => {
                let result = self.command(
                    actor,
                    &request_id,
                    &match_id,
                    (expected_rev, as_side, &command),
                    now,
                );
                touched = Some(match_id);
                result
            }
            Request::GetSnapshot { match_id } => self.snapshot(actor, &match_id, now),
            Request::Review {
                match_id,
                expected_rev,
                ply,
            } => self.review(actor, &match_id, expected_rev, ply, now),
            Request::Hint {
                match_id,
                expected_rev,
                as_side,
            } => {
                let asked = (match_id, expected_rev, as_side);
                return self.hint(actor, request_id, asked, reply, now);
            }
            Request::CancelHint { match_id, target } => {
                self.cancel_hint(actor, match_id, target, now)
            }
            Request::ExportPgn {
                match_id,
                expected_rev,
            } => self.export(actor, &match_id, expected_rev, now),
            Request::ImportPgn { pgn } => self.import(actor, &request_id, pgn),
            Request::GetStudy { study_id } => self.study(actor, &study_id),
            // All of these are for puzzles.
            Request::ListPuzzles { .. }
            | Request::SelectPuzzle { .. }
            | Request::PuzzleHint { .. }
            | Request::PuzzleSolution { .. }
            | Request::PuzzleRetry { .. } => Err(refuse(ErrorCode::InvalidRequest, None)),
        };
        let response = result.unwrap_or_else(|refusal| self.refused(refusal));
        answer(reply, response);
        if let Some(id) = touched {
            self.advance(&id, now);
        }
    }

    fn refused(&self, refusal: Refusal) -> Response {
        if let Some(e) = &refusal.cause {
            self.report(e);
        }
        error(refusal.code, refusal.rev)
    }

    /// Drops matches that nothing is going on in. The database has them.
    fn make_room(&mut self) {
        if self.matches.len() < MATCHES_KEPT {
            return;
        }
        let (turns, retries, hints) = (&self.turns, &self.retries, &self.hints);
        let searches = &self.searches;
        self.matches.retain(|id, m| {
            let keep = m.flag_at().is_some()
                || turns.contains_key(id)
                || retries.contains_key(id)
                || hints.iter().any(|h| h.asked.0 == *id);
            if let Some(searches) = searches.as_ref().filter(|_| !keep) {
                searches.forget(id);
            }
            keep
        });
        let matches = &self.matches;
        self.stored.retain(|id, _| matches.contains_key(id));
    }

    /// Checks that `actor` may see the match and makes sure it is in memory.
    /// A match of someone else answers like one that does not exist.
    fn enter(&mut self, actor: &str, id: &str, now: Duration) -> Result<Seats, Refusal> {
        let seats = self
            .store
            .seats(id, actor)?
            .ok_or(refuse(ErrorCode::NotFound, None))?;
        if !self.matches.contains_key(id) {
            self.make_room();
            let damaged = || StoreError::Damaged(format!("{id} cannot be replayed"));
            let row = self.store.load(id)?.ok_or_else(damaged)?;
            let events = self.store.events(id, row.rev)?;
            let m = Match::restore(id, &row, &events, now).ok_or_else(damaged)?;
            let time_is_up = m.time_is_up(now);
            self.matches.insert(id.to_owned(), m);
            // The clock runs from the request's arrival, which may be long ago.
            self.checkpoint_at = self.checkpoint_at.min(now + CHECKPOINT);
            if time_is_up {
                self.flag(id, now);
            }
            self.advance(id, now);
        }
        Ok(seats.without(self.matches[id].machine_side()))
    }

    /// [`Worker::enter`], and the match still stands at `expected_rev` with
    /// time on its clock.
    fn enter_at(
        &mut self,
        actor: &str,
        id: &str,
        expected_rev: u64,
        now: Duration,
    ) -> Result<&Match, Refusal> {
        self.enter(actor, id, now)?;
        let m = &self.matches[id];
        stands_at(m, expected_rev, now)?;
        Ok(m)
    }

    fn create(
        &mut self,
        actor: &str,
        request_id: &str,
        settings: Settings,
        now: Duration,
    ) -> Result<(String, Response), Refusal> {
        if let Some(id) = self.store.created(actor, request_id)? {
            let Some(held) = self.store.seats(&id, actor)? else {
                return Err(refuse(ErrorCode::Forbidden, None));
            };
            self.enter(actor, &id, now)?;
            let (rev, stored) = (self.matches[&id].rev, self.matches[&id].settings);
            if !held.covers(first_seats(&stored)) {
                return Err(refuse(ErrorCode::Forbidden, Some(rev)));
            }
            if stored != settings {
                return Err(refuse(ErrorCode::RequestConflict, None));
            }
            let response = self.replay(&id, 0)?;
            return Ok((id, response));
        }
        if settings.machine_side().is_some() && self.searches.is_none() {
            return Err(refuse(ErrorCode::Unavailable, None));
        }
        let seats = first_seats(&settings);
        let id = self.store.new_id("m")?;
        let mut m = Match::new(id.clone(), settings, now);
        let rating = match settings.mode {
            Mode::Local => m.rating,
            Mode::Machine { .. } => self.store.rating(actor)?,
        };
        let body = game::creation(&settings, rating);
        // As it will be read after a restart.
        m.rating = game::created_with(&body).unwrap_or(rating);
        let cause = Cause {
            actor: Some(actor),
            request_id: None,
            body,
            seats,
        };
        let first = m.event(cause, Change::default());
        let (left, until) = self.durable(&m, Stage::Storing(None))?;
        self.store.create_match(
            (&id, actor, request_id),
            &settings,
            &first,
            left,
            m.seq_reserved(),
        )?;
        let response = Response::Receipt {
            snapshot: Box::new(m.snapshot(first.clock, seats)),
            claim: None,
        };
        self.make_room();
        self.stored.insert(id.clone(), until);
        self.matches.insert(id.clone(), m);
        Ok((id, response))
    }

    /// The receipt of an earlier revision, exactly as first sent.
    fn replay(&self, id: &str, rev: u64) -> Result<Response, Refusal> {
        let damaged = || StoreError::Damaged(format!("{id} has no receipt for revision {rev}"));
        let row = self.store.load(id)?.ok_or_else(damaged)?;
        let events = self.store.events(id, rev)?;
        let (snapshot, claim) = game::receipt(id, &row.settings, &events).ok_or_else(damaged)?;
        Ok(Response::Receipt {
            snapshot: Box::new(snapshot),
            claim,
        })
    }

    fn command(
        &mut self,
        actor: &str,
        request_id: &str,
        id: &str,
        (expected_rev, side, command): (u64, Side, &Command),
        now: Duration,
    ) -> Result<Response, Refusal> {
        let seats = self.enter(actor, id, now)?;
        let rev = self.matches[id].rev;
        if !seats.holds(side) {
            return Err(refuse(ErrorCode::Forbidden, Some(rev)));
        }
        let body = command_payload(expected_rev, side, command).to_string();
        if let Some((at, earlier, shown)) = self.store.receipt(id, actor, request_id)? {
            if !seats.covers(shown) {
                return Err(refuse(ErrorCode::Forbidden, Some(rev)));
            }
            if earlier != body {
                return Err(refuse(ErrorCode::RequestConflict, Some(rev)));
            }
            return self.replay(id, at);
        }
        let sent = (expected_rev, side, command);
        let (next, change) = judge(&self.matches[id], seats, sent, now)?;
        let cause = Cause {
            actor: Some(actor),
            request_id: Some(request_id),
            body,
            seats,
        };
        let result = self.commit(next, cause, change);
        result.map_err(|e| Refusal::from(e).at(Some(rev)))
    }

    fn snapshot(&mut self, actor: &str, id: &str, now: Duration) -> Result<Response, Refusal> {
        let seats = self.enter(actor, id, now)?;
        let mut m = self.matches[id].clone();
        if m.time_is_up(now) {
            return Err(refuse(ErrorCode::Unavailable, Some(m.rev)));
        }
        m.charge(now);
        let reserved = m.seq_reserved();
        let sample = m.sample();
        if m.seq_reserved() != reserved {
            if let (Some(left), until) = self.durable(&m, Stage::Stored)? {
                self.store.checkpoint(&[(id, left, m.seq_reserved())])?;
                self.stored.insert(id.to_owned(), until);
            }
        }
        let snapshot = Box::new(m.snapshot(sample, seats));
        self.matches.insert(id.to_owned(), m);
        Ok(Response::Snapshot(snapshot))
    }

    fn review(
        &mut self,
        actor: &str,
        id: &str,
        expected_rev: u64,
        ply: u64,
        now: Duration,
    ) -> Result<Response, Refusal> {
        let m = self.enter_at(actor, id, expected_rev, now)?;
        let moves = usize::try_from(ply)
            .ok()
            .and_then(|n| m.game().moves().get(..n))
            .ok_or(refuse(ErrorCode::NotApplicable, Some(m.rev)))?;
        let mut position = m.game().start().clone();
        for &mv in moves {
            let _ = position.make(mv);
        }
        Ok(Response::Review {
            match_id: id.to_owned(),
            rev: m.rev,
            ply,
            fen: position.to_fen(),
        })
    }

    fn hint(
        &mut self,
        actor: &str,
        request_id: String,
        asked: (String, u64, Side),
        reply: Reply,
        now: Duration,
    ) {
        match self.start_hint(actor, &request_id, &asked, now) {
            Ok(Some((ticket, cancel))) => {
                self.hint_threads.push(ticket);
                self.hints.push(Hint {
                    ticket,
                    cancel,
                    actor: actor.to_owned(),
                    request_id,
                    asked,
                    reply,
                });
            }
            Ok(None) => {
                let earlier = self.finished_hint(actor, &asked.0, &request_id);
                let response = earlier.expect("start_hint found it").response.clone();
                answer(reply, response);
            }
            Err(refusal) => {
                let response = self.refused(refusal);
                answer(reply, response);
            }
        }
    }

    /// `None`: this very hint was asked for and answered before.
    fn start_hint(
        &mut self,
        actor: &str,
        request_id: &str,
        asked: &(String, u64, Side),
        now: Duration,
    ) -> Result<Option<(u64, Cancel)>, Refusal> {
        let (id, expected_rev, side) = asked;
        let seats = self.enter(actor, id, now)?;
        let rev = Some(self.matches[id].rev);
        if !seats.holds(*side) {
            return Err(refuse(ErrorCode::Forbidden, rev));
        }
        if let Some(earlier) = self.finished_hint(actor, id, request_id) {
            return if earlier.asked == *asked {
                Ok(None)
            } else {
                Err(refuse(ErrorCode::RequestConflict, rev))
            };
        }
        let m = self.enter_at(actor, id, *expected_rev, now)?;
        if m.finished() {
            return Err(refuse(ErrorCode::Finished, rev));
        }
        if !m.settings.policy.hint {
            return Err(refuse(ErrorCode::Forbidden, rev));
        }
        if m.paused() || m.game().position().side_to_move() != *side {
            return Err(refuse(ErrorCode::NotApplicable, rev));
        }
        let mine = |h: &Hint| h.asked.0 == *id && h.actor == actor;
        if self.hints.iter().any(mine) || self.hint_threads.len() >= MAX_HINTS {
            return Err(refuse(ErrorCode::Busy, rev));
        }
        self.search(id, Purpose::Hint)
            .map(Some)
            .ok_or(refuse(ErrorCode::Unavailable, rev))
    }

    fn finished_hint(&self, actor: &str, id: &str, request_id: &str) -> Option<&FinishedHint> {
        self.finished_hints
            .iter()
            .find(|h| h.actor == actor && h.asked.0 == id && h.request_id == request_id)
    }

    fn cancel_hint(
        &mut self,
        actor: &str,
        id: String,
        target: String,
        now: Duration,
    ) -> Result<Response, Refusal> {
        self.enter(actor, &id, now)?;
        let rev = Some(self.matches[&id].rev);
        // Ends the hint if it is still running, and then finds it as finished.
        self.end_hints(
            |h| h.actor == actor && h.asked.0 == id && h.request_id == target,
            ErrorCode::Cancelled,
            rev,
        );
        let hint = self
            .finished_hint(actor, &id, &target)
            .ok_or(refuse(ErrorCode::NotFound, rev))?;
        let cancelled = matches!(
            hint.response,
            Response::Error {
                code: ErrorCode::Cancelled,
                ..
            }
        );
        Ok(Response::HintCancelled {
            match_id: id,
            target,
            cancelled,
        })
    }

    fn export(
        &mut self,
        actor: &str,
        id: &str,
        expected_rev: u64,
        now: Duration,
    ) -> Result<Response, Refusal> {
        let m = self.enter_at(actor, id, expected_rev, now)?;
        let pgn = pgn::export(m.game(), &[])
            .ok()
            .filter(|pgn| pgn.len() <= wire::PGN_MAX_BYTES)
            .ok_or(refuse(ErrorCode::Unavailable, Some(m.rev)))?;
        Ok(Response::Pgn {
            match_id: id.to_owned(),
            rev: m.rev,
            pgn,
        })
    }

    fn import(&mut self, actor: &str, request_id: &str, text: String) -> Result<Response, Refusal> {
        if let Some(earlier) = self.store.imported(actor, request_id)? {
            if earlier.pgn != text {
                return Err(refuse(ErrorCode::RequestConflict, None));
            }
            return Ok(Response::ImportedStudy(study(earlier)?));
        }
        let id = self.store.new_id("s")?;
        let row = study_row(id, text).ok_or(refuse(ErrorCode::InvalidPgn, None))?;
        self.store.add_study(actor, request_id, &row)?;
        Ok(Response::ImportedStudy(study(row)?))
    }

    fn study(&self, actor: &str, id: &str) -> Result<Response, Refusal> {
        let row = self
            .store
            .study(actor, id)?
            .ok_or(refuse(ErrorCode::NotFound, None))?;
        Ok(Response::Study(study(row)?))
    }
}

/// The seats of whoever creates a match.
pub(crate) fn first_seats(settings: &Settings) -> Seats {
    Seats::BOTH.without(settings.machine_side())
}

/// `None` if the text is not a PGN that can be read.
pub(crate) fn study_row(id: String, text: String) -> Option<StudyRow> {
    let pgn = pgn::parse(&text).ok()?;
    Some(StudyRow {
        id,
        pgn: text,
        start_fen: pgn.start.to_fen(),
        moves: pgn.moves,
        result: pgn.result.as_str().to_owned(),
        variations: pgn.skipped.variations > 0,
    })
}

fn study(row: StudyRow) -> Result<Study, StoreError> {
    let damaged = || StoreError::Damaged(format!("{} cannot be replayed", row.id));
    let start = Position::from_fen(&row.start_fen).map_err(|_| damaged())?;
    let mut position = start.clone();
    for &mv in &row.moves {
        let _ = position.play(mv).map_err(|_| damaged())?;
    }
    Ok(Study {
        initial_fen: row.start_fen,
        history: game::history(&start, &row.moves),
        result: row.result,
        variations_ignored: row.variations,
        study_id: row.id,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::Value;
    use tk_engine::{Rating, Strength};
    use tk_protocol::Outcome;
    use tk_search_api::{Budget, Report, SearchEngine, SearchError, StopToken};

    use super::*;
    use crate::{store::tests::Folder, Engine, Thinker};

    /// The Host's own thread, stepped by hand. Its database can be made to
    /// refuse a write, and it can be dropped the way a crash would end it.
    struct Bench {
        worker: Worker,
        engines: Arc<Silence>,
        time: Arc<TestTime>,
        requests: u32,
    }

    #[derive(Default)]
    struct TestTime(AtomicU64);

    impl Time for TestTime {
        fn now(&self) -> Duration {
            Duration::from_millis(self.0.load(Ordering::Relaxed))
        }
    }

    /// Thinks for ever. The tests hand in the machine's move themselves.
    struct Silent;

    impl SearchEngine for Silent {
        type Position = tk_rules::Game;
        type Move = Move;

        fn search(
            &mut self,
            _: &tk_rules::Game,
            _: Budget,
            _: &StopToken,
        ) -> Result<Report<Move>, SearchError> {
            loop {
                thread::park();
            }
        }
    }

    impl Thinker for Silent {}

    #[derive(Default)]
    struct Silence {
        last: Mutex<Option<Need>>,
        forgotten: Mutex<Vec<String>>,
    }

    impl Engines for Silence {
        fn open(&self, need: Need) -> Option<(Engine, Budget)> {
            *self.last.lock().unwrap() = Some(need);
            Some((Box::new(Silent), Budget::Nodes(1.try_into().unwrap())))
        }

        fn forget(&self, match_id: &str) {
            self.forgotten.lock().unwrap().push(match_id.to_owned());
        }
    }

    fn found(uci: &str) -> Found {
        Found {
            report: Report {
                best: uci.parse().ok(),
                pv: Vec::new(),
                score: None,
                nodes: 1,
                depth: 1,
                stopped: false,
                model_id: "test".to_owned(),
            },
            used: None,
        }
    }

    impl Bench {
        fn new(folder: &Folder) -> Self {
            let (sender, jobs) = mpsc::channel();
            let time = Arc::new(TestTime::default());
            let inbox = Inbox::new(sender, time.clone());
            let store = Store::open(&folder.db(), None).unwrap();
            let engines = Arc::new(Silence::default());
            let searches = Setup::new(Some(engines.clone())).searches;
            Self {
                worker: Worker::new(
                    store,
                    Puzzles::bundled(),
                    searches,
                    Box::new(complain),
                    inbox,
                    jobs,
                ),
                engines,
                time,
                requests: 0,
            }
        }

        /// No checkpoint from now on, as if one had just been written. What
        /// the database then holds, the commits themselves have put there.
        fn without_checkpoints(mut self) -> Self {
            self.worker.checkpoint_at = Duration::MAX;
            self
        }

        fn pass(&self, ms: u64) {
            self.time.0.fetch_add(ms, Ordering::Relaxed);
        }

        fn step(&mut self, job: Job) {
            self.worker.step(self.time.now(), job);
        }

        /// Puts a job in the queue as of now. There must be a place for it.
        fn put(&self, job: Job) {
            assert!(self.worker.inbox.send(job).is_ok());
        }

        /// Puts a request in the queue as of now.
        fn queue(&mut self, message: Value) -> Receiver<Value> {
            self.queue_as("me", message)
        }

        fn queue_as(&mut self, actor: &str, mut message: Value) -> Receiver<Value> {
            if message["request_id"].is_null() {
                self.requests += 1;
                message["request_id"] = json!(format!("r{}", self.requests));
            }
            message["version"] = json!(1);
            let call = wire::decode(message.to_string().as_bytes()).unwrap();
            let id = call.request_id.clone();
            let (sender, answer) = mpsc::channel();
            self.put(Job::Call {
                actor: actor.to_owned(),
                call,
                reply: Box::new(move |response| {
                    let text = wire::encode(&id, &response);
                    let _ = sender.send(serde_json::from_str(&text).unwrap());
                }),
            });
            answer
        }

        /// Handles the oldest job in the queue, however late.
        fn serve(&mut self) {
            self.worker.catch_up();
            let (came_in, job) = self.worker.next().unwrap();
            self.worker.step(came_in, job);
        }

        fn ask(&mut self, message: Value) -> Value {
            let answer = self.queue(message);
            self.serve_all();
            answer.try_recv().expect("an answer")
        }

        /// White's and Black's time as a crash right now would leave it.
        fn stored(&self, id: &str) -> (i64, i64) {
            let (white, black) = self.worker.store.load(id).unwrap().unwrap().left.unwrap();
            (white as i64, black as i64)
        }

        fn create(&mut self, mode: Value) -> String {
            let answer = self.ask(settings(mode, "casual_v1"));
            answer["snapshot"]["match_id"].as_str().unwrap().to_owned()
        }

        fn command(&mut self, id: &str, rev: u64, side: &str, command: Value) -> Value {
            self.ask(
                json!({"type": "command", "match_id": id, "expected_rev": rev,
                            "as_side": side, "command": command}),
            )
        }

        /// The latest search ends now with this move.
        fn found(&mut self, uci: &str) {
            self.put(Job::Searched {
                ticket: self.worker.tickets,
                turn: self.worker.turns.keys().next().cloned(),
                found: Some(found(uci)),
            });
        }

        fn searched(&mut self, uci: &str) {
            self.found(uci);
            self.serve_all();
        }

        fn serve_all(&mut self) {
            self.worker.catch_up();
            while !self.worker.queue.is_empty() {
                self.serve();
            }
        }

        /// From now on events that match `when` cannot be stored.
        fn refuse_events(&self, when: &str) {
            self.worker.store.sql(&format!(
                "CREATE TEMP TRIGGER refuse BEFORE INSERT ON main.events WHEN {when}
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ));
        }

        /// From now on `store.written()` tells every time that was stored.
        fn note_writes(&self) {
            self.worker.store.sql(
                "CREATE TEMP TABLE written (white INTEGER, black INTEGER);
                 CREATE TEMP TRIGGER note AFTER UPDATE ON main.matches
                 BEGIN INSERT INTO written VALUES (NEW.white_ms, NEW.black_ms); END;",
            );
        }

        /// From now on this kind of write to this table fails.
        fn refuse(&self, write: &str, table: &str) {
            self.worker.store.sql(&format!(
                "CREATE TEMP TRIGGER refuse_{write}_{table} BEFORE {write} ON main.{table}
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ));
        }

        fn accept(&self, write: &str, table: &str) {
            let sql = format!("DROP TRIGGER refuse_{write}_{table}");
            self.worker.store.sql(&sql);
        }

        fn accept_events(&self) {
            self.worker.store.sql("DROP TRIGGER refuse");
        }

        fn stored_rev(&self, id: &str) -> u64 {
            self.worker.store.load(id).unwrap().unwrap().rev
        }
    }

    /// A request for a match of one minute each and one second per move.
    fn settings(mode: Value, ruleset: &str) -> Value {
        let relaxed = ruleset == "casual_v1";
        json!({"type": "create_match", "settings": {
            "mode": mode,
            "policy": {"ruleset": ruleset, "allow_undo": relaxed,
                       "allow_pause": relaxed, "allow_hint": relaxed},
            "time_control": {"initial_ms": 60_000, "increment_ms": 1000},
        }})
    }

    const FLAG: &str = "NEW.reason = 'timeout'";

    #[test]
    fn nothing_happens_between_a_fallen_flag_and_its_event() {
        let folder = Folder::new("late-flag");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        for (rev, side, uci) in [(0, "white", "e2e4"), (1, "black", "e7e5")] {
            let play = json!({"type": "play", "uci": uci});
            assert_eq!(b.command(&m, rev, side, play)["type"], "receipt");
        }
        b.refuse_events(FLAG);
        b.pass(61_000);
        for (side, command) in [
            ("white", json!({"type": "play", "uci": "g1f3"})),
            (
                "white",
                json!({"type": "claim_draw", "reason": "threefold", "intended": null}),
            ),
            ("white", json!({"type": "offer_draw"})),
            ("white", json!({"type": "undo"})),
            ("white", json!({"type": "pause"})),
            ("black", json!({"type": "resign"})),
        ] {
            let answer = b.command(&m, 2, side, command.clone());
            assert_eq!(answer["code"], "unavailable", "{command}");
            assert_eq!(b.stored_rev(&m), 2);
        }
        // Nor does the Host show a game that runs on with no time left.
        for body in [
            json!({"type": "get_snapshot", "match_id": m}),
            json!({"type": "hint", "match_id": m, "expected_rev": 2, "as_side": "white"}),
            json!({"type": "export_pgn", "match_id": m, "expected_rev": 2}),
        ] {
            assert_eq!(b.ask(body.clone())["code"], "unavailable", "{body}");
        }
        b.accept_events();
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone();
        assert_eq!(
            (&s["rev"], &s["outcome"]["reason"]),
            (&json!(3), &json!("timeout"))
        );
        assert_eq!(s["clock"]["white_ms"], 0);
    }

    #[test]
    fn a_hint_found_after_time_is_up_is_not_given() {
        let folder = Folder::new("late-hint");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        let (sender, answer) = mpsc::channel();
        b.step(Job::Call {
            actor: "me".to_owned(),
            call: Call {
                request_id: "hint".to_owned(),
                request: Request::Hint {
                    match_id: m,
                    expected_rev: 0,
                    as_side: Side::White,
                },
            },
            reply: Box::new(move |response| sender.send(response).unwrap()),
        });
        b.refuse_events(FLAG);
        b.pass(61_000);
        b.searched("e2e4");
        let expected = error(ErrorCode::Unavailable, Some(0));
        assert_eq!(answer.try_recv(), Ok(expected));
    }

    #[test]
    fn the_machine_does_nothing_then_either() {
        let folder = Folder::new("late-machine");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "black", "level": "easy"});
        let m = b.create(machine.clone());
        b.refuse_events(FLAG);
        b.pass(61_000);
        b.searched("e2e4");
        assert_eq!(b.stored_rev(&m), 0);
        b.accept_events();

        // Its refusal of a draw could not be stored, and then time ran out.
        let m = b.create(machine);
        b.searched("e2e4");
        let play = json!({"type": "play", "uci": "e7e5"});
        assert_eq!(b.command(&m, 1, "black", play)["type"], "receipt");
        b.refuse_events("NEW.body LIKE '%machine_declines_draw%'");
        let offer = json!({"type": "offer_draw"});
        assert_eq!(b.command(&m, 2, "black", offer.clone())["type"], "receipt");
        b.accept_events();
        b.refuse_events(FLAG);
        b.pass(61_000);
        assert_eq!(b.command(&m, 3, "black", offer)["code"], "unavailable");
        assert_eq!(b.stored_rev(&m), 3);
    }

    #[test]
    fn a_flag_that_was_never_stored_falls_when_the_match_is_opened() {
        let folder = Folder::new("reopened-flag");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.refuse_events(FLAG);
        b.pass(61_000);
        b.worker.checkpoint(b.time.now(), |_| true);
        drop(b);
        let mut b = Bench::new(&folder);
        let play = json!({"type": "play", "uci": "e2e4"});
        assert_eq!(b.command(&m, 0, "white", play)["code"], "stale_revision");
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone();
        assert_eq!(s["outcome"]["reason"], "timeout");
    }

    #[test]
    fn a_match_opened_late_is_stored_in_time() {
        let folder = Folder::new("late-open");
        let mut b = Bench::new(&folder);
        let (m, other) = (
            b.create(json!({"type": "local"})),
            b.create(json!({"type": "local"})),
        );
        drop(b);
        let mut b = Bench::new(&folder);
        let look = |id: &str| json!({"type": "get_snapshot", "match_id": id});
        b.ask(look(&other));
        let answer = b.queue(look(&m));
        b.pass(4000);
        b.worker.checkpoint(b.time.now(), |_| true);
        b.worker.checkpoint_at = b.time.now() + CHECKPOINT;
        b.serve();
        assert_eq!(answer.try_recv().unwrap()["type"], "snapshot");
        b.pass(1000);
        b.worker.checkpoint_if_due(b.time.now());
        assert_eq!(b.stored(&m), (55_000, 60_000));
    }

    fn sample(receipt: &Value) -> (i64, i64) {
        let clock = &receipt["snapshot"]["clock"];
        (
            clock["white_ms"].as_i64().unwrap(),
            clock["black_ms"].as_i64().unwrap(),
        )
    }

    fn command_body(id: &str, rev: u64, side: &str, command: Value) -> Value {
        json!({"type": "command", "match_id": id, "expected_rev": rev,
               "as_side": side, "command": command})
    }

    fn play(uci: &str) -> Value {
        json!({"type": "play", "uci": uci})
    }

    #[test]
    fn a_late_commit_stores_the_time_that_really_passed() {
        let folder = Folder::new("late-commit");
        let mut b = Bench::new(&folder).without_checkpoints();
        let m = b.create(json!({"type": "local"}));
        b.pass(1000);
        let mut message = command_body(&m, 0, "white", play("e2e4"));
        message["request_id"] = json!("late");
        let answer = b.queue(message.clone());
        b.pass(14_000);
        b.serve();
        let receipt = answer.try_recv().unwrap();
        // The receipt reads the clock as the move came in...
        assert_eq!(sample(&receipt), (60_000, 60_000));
        // ...but Black has been on turn for 14 seconds since.
        assert_eq!(b.stored(&m), (60_000, 46_000));
        drop(b);
        let mut b = Bench::new(&folder);
        assert_eq!(b.ask(message), receipt);
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}));
        assert_eq!(sample(&s), (60_000, 46_000));
    }

    /// Every kind of commit, each handled 14 seconds after it came in.
    #[test]
    fn every_late_commit_stores_the_time_that_really_passed() {
        const LATE: i64 = 14_000;
        let folder = Folder::new("late-commits");
        let mut b = Bench::new(&folder).without_checkpoints();
        let late = |b: &mut Bench, body: Value| {
            let answer = b.queue(body);
            b.pass(LATE as u64);
            b.serve();
            let receipt = answer.try_recv().unwrap();
            assert_ne!(receipt["type"], "error", "{receipt}");
            let id = receipt["snapshot"]["match_id"].as_str().unwrap();
            let (white, black) = sample(&receipt);
            let expected = match receipt["snapshot"]["clock"]["running"].as_str() {
                Some("white") => (white - LATE, black),
                Some(_) => (white, black - LATE),
                None => (white, black),
            };
            assert_eq!(b.stored(id), expected, "{receipt}");
            receipt
        };
        let created = late(&mut b, settings(json!({"type": "local"}), "casual_v1"));
        let m = created["snapshot"]["match_id"].as_str().unwrap().to_owned();
        for (rev, (side, command)) in [
            ("white", play("e2e4")),
            ("black", play("e7e5")),
            ("white", json!({"type": "undo"})),
            ("white", json!({"type": "pause"})),
            ("white", json!({"type": "resume"})),
            ("black", play("c7c5")),
            ("white", json!({"type": "offer_draw"})),
            ("black", json!({"type": "answer_draw", "accept": false})),
            ("white", json!({"type": "resign"})),
        ]
        .into_iter()
        .enumerate()
        {
            late(&mut b, command_body(&m, rev as u64, side, command));
        }

        let created = b.ask(settings(json!({"type": "local"}), "fide_2023"));
        let m = created["snapshot"]["match_id"].as_str().unwrap().to_owned();
        for (rev, (side, intended)) in [("white", Some("e2e4")), ("black", None)]
            .into_iter()
            .enumerate()
        {
            let claim = json!({"type": "claim_draw", "reason": "threefold", "intended": intended});
            late(&mut b, command_body(&m, rev as u64, side, claim));
        }
        // The first snapshot of a reopened match reserves new sample numbers.
        drop(b);
        let mut b = Bench::new(&folder).without_checkpoints();
        late(&mut b, json!({"type": "get_snapshot", "match_id": m}));
    }

    #[test]
    fn the_machines_late_commits_store_real_time_too() {
        let folder = Folder::new("late-machine-commits");
        let mut b = Bench::new(&folder).without_checkpoints();
        let machine = json!({"type": "machine", "human_side": "black", "level": "easy"});
        let m = b.create(machine);
        b.found("e2e4");
        b.pass(14_000);
        b.serve_all();
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (1, (61_000, 46_000)));
        let _ = b.queue(command_body(&m, 1, "black", play("e7e5")));
        b.serve_all();
        let _ = b.queue(command_body(&m, 2, "black", json!({"type": "offer_draw"})));
        b.pass(14_000);
        b.serve_all();
        // The offer and the refusal are one job, and the machine is on turn.
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (4, (47_000, 47_000)));
    }

    #[test]
    fn a_waiting_machine_move_is_not_charged_for_the_wait() {
        let folder = Folder::new("waiting-machine");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let m = b.create(machine);
        let first = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(3000);
        b.serve();
        assert_eq!(sample(&first.try_recv().unwrap()), (61_000, 60_000));
        // The engine learns what is really left, not what was left when the
        // move came in.
        let last = b.engines.last.lock().unwrap().clone();
        let (clock, _) = last.unwrap().clock.unwrap();
        assert_eq!(clock.black_ms, 57_000);
        b.pass(4000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        b.found("e7e5");
        b.pass(100_000);
        b.serve();
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (1, (61_000, 53_000)));
        b.serve();
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (2, (0, 54_000)));
    }

    #[test]
    fn practice_points_follow_from_finished_matches() {
        let folder = Folder::new("practice-points");
        let mut b = Bench::new(&folder);
        let machine = |level| json!({"type": "machine", "human_side": "white", "level": level});
        let opponent = |b: &Bench, m: &str| b.worker.matches[m].opponent().unwrap();
        // Plays so many moves of each side, the machine at this strength.
        let moves = |b: &mut Bench, m: &str, count: u64, strength: i32| {
            let line = "a2a3 a7a6 b2b3 b7b6 c2c3 c7c6 d2d3 d7d6 e2e3 e7e6 f2f3 f7f6";
            let line: Vec<&str> = line.split(' ').collect();
            for (n, pair) in line.chunks(2).take(count as usize).enumerate() {
                let own = json!({"type": "play", "uci": pair[0]});
                let answer = b.command(m, 2 * n as u64, "white", own);
                assert_eq!(answer["type"], "receipt", "{answer}");
                answers(b, m, pair[1], Some(strength));
            }
            assert_eq!(b.worker.matches[m].used, Some(Strength::new(strength)));
        };
        let newcomer = Rating::default();
        let mut expected = newcomer;

        // Lost, against the mean of what the machine's moves were played with.
        let lost = b.create(machine("auto"));
        assert_eq!(opponent(&b, &lost).rating, newcomer);
        moves(&mut b, &lost, 5, 500);
        b.command(&lost, 10, "white", json!({"type": "resign"}));
        expected = expected.after(Strength::new(500), 0);

        // Won, for the machine's time ran out.
        let won = b.create(machine("hard"));
        assert_eq!(opponent(&b, &won).rating, expected);
        assert!(expected.points() < newcomer.points());
        moves(&mut b, &won, 5, 900);
        b.command(&won, 10, "white", json!({"type": "play", "uci": "f2f3"}));
        b.pass(100_000);
        b.ask(json!({"type": "get_snapshot", "match_id": won}));
        assert!(b.worker.matches[&won].finished());
        expected = expected.after(Strength::new(900), 2);

        // Too short, not finished, between two people: none of these counts.
        let short = b.create(machine("easy"));
        moves(&mut b, &short, 4, 100);
        b.command(&short, 8, "white", json!({"type": "resign"}));
        let undone = b.create(machine("easy"));
        moves(&mut b, &undone, 6, 100);
        for rev in 12..14 {
            let answer = b.command(&undone, rev, "white", json!({"type": "undo"}));
            assert_eq!(answer["type"], "receipt", "{answer}");
        }
        b.command(&undone, 14, "white", json!({"type": "resign"}));
        assert!(b.worker.matches[&undone].finished());
        let open = b.create(machine("easy"));
        moves(&mut b, &open, 6, 100);
        let local = b.create(json!({"type": "local"}));
        b.command(&local, 0, "white", json!({"type": "resign"}));
        let next = b.create(machine("sovereign"));
        assert_eq!(opponent(&b, &next).rating, expected);
        assert_eq!(b.worker.store.rating("somebody else").unwrap(), newcomer);
        let forgotten = b.engines.forgotten.lock().unwrap().clone();
        assert_eq!(
            forgotten,
            [&lost, &won, &short, &undone, &local].map(String::clone)
        );

        // A match keeps the points it began with, also after a restart, and goes
        // on from the last strength.
        let before = opponent(&b, &open);
        assert_eq!(before.used, Some(Strength::new(100)));
        drop(b);
        let mut b = Bench::new(&folder);
        for m in [&won, &open, &next] {
            b.ask(json!({"type": "get_snapshot", "match_id": m}));
        }
        assert_eq!(opponent(&b, &open), before);
        assert_ne!(opponent(&b, &next).seed, before.seed);
        assert_eq!(opponent(&b, &next).rating, expected);

        // A match that cannot be read any more does not count, but it does not
        // keep anybody from playing either.
        b.worker.store.sql(&format!(
            "UPDATE matches SET settings = 'nonsense' WHERE id = '{won}'"
        ));
        let rating = opponent(&b, &open).rating;
        let after = b.worker.store.rating("me").unwrap();
        let without = newcomer.after(Strength::new(500), 0);
        assert_eq!(after, without);
        assert_ne!(after, rating);
        b.worker.store.sql(&format!(
            "UPDATE matches SET settings = (SELECT settings FROM matches WHERE id = '{next}')
             WHERE id = '{won}'"
        ));
        assert_eq!(b.worker.store.rating("me").unwrap(), rating);
        b.requests = 1_000;
        let machine_move = "rev = 2";
        for (which, damage) in [
            (
                machine_move,
                r#"body = json_set(body, '$.strength', 'invalid')"#,
            ),
            (
                machine_move,
                r#"body = json_set(body, '$.strength', 99999999999)"#,
            ),
            (machine_move, r#"body = json_set(body, '$.strength', -1)"#),
            (
                machine_move,
                r#"body = json_set(body, '$.strength', 900.5)"#,
            ),
            (
                machine_move,
                r#"body = json_set(body, '$.strength', 1e300)"#,
            ),
            (
                machine_move,
                r#"body = json_set(body, '$.strength', json('[900]'))"#,
            ),
            (machine_move, "undone = -1"),
            (machine_move, "undone = 4294967296"),
            ("reason IS NOT NULL", "winner = 'nobody'"),
        ] {
            b.worker.store.sql(&format!(
                "CREATE TEMP TABLE was AS SELECT rowid AS n, * FROM events WHERE match_id = '{won}';
                 UPDATE events SET {damage} WHERE match_id = '{won}' AND {which};"
            ));
            assert_eq!(b.worker.store.rating("me").unwrap(), without, "{damage}");
            b.create(machine("easy"));
            b.worker.store.sql(
                "UPDATE events SET (body, undone, winner) =
                     (SELECT body, undone, winner FROM was WHERE n = events.rowid)
                 WHERE rowid IN (SELECT n FROM was);
                 DROP TABLE was;",
            );
            assert_eq!(b.worker.store.rating("me").unwrap(), rating, "{damage}");
        }

        // Who deletes a match takes it out of the count.
        assert!(b.worker.admin(Admin::DeleteMatch(lost)).unwrap());
        let again = b.create(machine("easy"));
        let won = newcomer.after(Strength::new(900), 2);
        assert_eq!(opponent(&b, &again).rating, won);
    }

    /// The machine's search ends with this move, played at this strength.
    fn answers(b: &mut Bench, m: &str, uci: &str, strength: Option<i32>) {
        b.put(Job::Searched {
            ticket: b.worker.tickets,
            turn: Some(m.to_owned()),
            found: Some(Found {
                used: strength.map(Strength::new),
                ..found(uci)
            }),
        });
        b.serve_all();
    }

    #[test]
    fn an_undone_move_does_not_count_but_is_remembered() {
        for restart in [false, true] {
            let folder = Folder::new(&format!("undone-strength-{restart}"));
            let mut b = Bench::new(&folder);
            let machine = json!({"type": "machine", "human_side": "white", "level": "auto"});
            let m = b.create(machine);
            let line = "a2a3 a7a6 b2b3 b7b6 c2c3 c7c6 d2d3 d7d6 e2e3 e7e6 f2f3 f7f6";
            let line: Vec<&str> = line.split(' ').collect();
            for (n, pair) in line.chunks(2).enumerate() {
                b.command(&m, 2 * n as u64, "white", play(pair[0]));
                answers(&mut b, &m, pair[1], Some(if n == 5 { 730 } else { 700 }));
            }
            let undo = b.command(&m, 12, "white", json!({"type": "undo"}));
            let history = undo["snapshot"]["history"].as_array().unwrap();
            assert_eq!(history.len(), 10);
            if restart {
                drop(b);
                b = Bench::new(&folder);
                b.requests = 1_000;
                b.ask(json!({"type": "get_snapshot", "match_id": m}));
            }
            // What Auto has learnt about the player stays, restart or not.
            let used = b.worker.matches[&m].opponent().unwrap().used;
            assert_eq!(used, Some(Strength::new(730)), "restart: {restart}");
            let end = b.command(&m, 13, "white", json!({"type": "resign"}));
            assert_eq!(end["type"], "receipt", "{end}");
            // For the player only the five moves count that they really met.
            assert_eq!(
                b.worker.store.rating("me").unwrap(),
                Rating::default().after(Strength::new(700), 0),
                "restart: {restart}"
            );
        }
    }

    /// Undoes of one turn and of many, new moves after them, pauses, draw offers
    /// and restarts, against a list of the moves on the board that this test keeps
    /// by itself.
    #[test]
    fn only_moves_left_on_the_board_count() {
        let folder = Folder::new("standing-moves");
        let mut b = Bench::new(&folder);
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut roll = move |sides: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % sides as u64) as usize
        };
        let mut expected = Rating::default();
        let (mut counted, mut taken_back) = (0, 0);
        for game in 0..60 {
            // Many commits, and nothing here depends on the disk.
            b.worker.store.sql("PRAGMA synchronous = OFF");
            let human = ["white", "black"][game % 2];
            let machine = json!({"type": "machine", "human_side": human, "level": "auto"});
            let m = b.create(machine);
            // For each move on the board what the machine played it with.
            let mut board: Vec<Option<i32>> = Vec::new();
            let machine_moves = |b: &mut Bench, board: &mut Vec<Option<i32>>, roll: usize| {
                if !b.worker.matches[&m].machine_to_move() {
                    return;
                }
                let moves = b.worker.matches[&m].game().legal_moves();
                // Once in a while an engine that does not say.
                let strength = (!roll.is_multiple_of(17)).then_some((roll % 2_000) as i32);
                answers(b, &m, &moves[roll % moves.len()].to_string(), strength);
                board.push(strength);
            };
            machine_moves(&mut b, &mut board, roll(1 << 20));
            for _ in 0..12 + roll(30) {
                let at = &b.worker.matches[&m];
                if at.finished() {
                    break;
                }
                let (rev, moves) = (at.rev, at.game().legal_moves());
                match roll(12) {
                    0..=2 => {
                        for _ in 0..1 + roll(4) {
                            let rev = b.worker.matches[&m].rev;
                            let answer = b.command(&m, rev, human, json!({"type": "undo"}));
                            if answer["type"] == "receipt" {
                                let left = answer["snapshot"]["history"].as_array().unwrap();
                                assert!(left.len() < board.len());
                                taken_back += board.len() - left.len();
                                board.truncate(left.len());
                            }
                        }
                    }
                    3 => {
                        b.command(&m, rev, human, json!({"type": "pause"}));
                        b.command(&m, rev + 1, human, json!({"type": "resume"}));
                    }
                    4 => {
                        b.command(&m, rev, human, json!({"type": "offer_draw"}));
                    }
                    5 => {
                        drop(b);
                        b = Bench::new(&folder);
                        b.worker.store.sql("PRAGMA synchronous = OFF");
                        b.requests = 1_000_000 * (game as u32 + 1) + 1_000 * rev as u32;
                        b.ask(json!({"type": "get_snapshot", "match_id": m}));
                    }
                    _ => {
                        let mv = moves[roll(moves.len())].to_string();
                        let answer = b.command(&m, rev, human, play(&mv));
                        assert_eq!(answer["type"], "receipt", "{answer}");
                        board.push(None);
                        machine_moves(&mut b, &mut board, roll(1 << 20));
                    }
                }
                let at = &b.worker.matches[&m];
                assert_eq!(at.game().moves().len(), board.len());
            }
            let at = &b.worker.matches[&m];
            if !at.finished() {
                let rev = at.rev;
                b.command(&m, rev, human, json!({"type": "resign"}));
            }
            let half = match b.worker.matches[&m].game().outcome().unwrap() {
                Outcome::Draw { .. } => 1,
                Outcome::Win { winner, .. } if wire::side(winner) == human => 2,
                Outcome::Win { .. } => 0,
            };
            let met: Vec<f64> = board.iter().flatten().map(|&s| f64::from(s)).collect();
            if board.len() >= 10 && !met.is_empty() {
                let mean = met.iter().sum::<f64>() / met.len() as f64;
                expected = expected.after(Strength::new(mean.round() as i32), half);
                counted += 1;
            }
            assert_eq!(b.worker.store.rating("me").unwrap(), expected, "{game}");
        }
        assert!(counted > 20 && taken_back > 200, "{counted}, {taken_back}");
    }

    /// Time stops being the mover's to lose when their command comes in.
    #[test]
    fn a_waiting_command_is_not_charged_for_the_wait() {
        let folder = Folder::new("waiting");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        let other = b.create(json!({"type": "local"}));
        let read = json!({"type": "get_study", "study_id": "none"});
        b.pass(50_000);
        let _ = b.queue(read.clone());
        b.pass(1000);
        let waiting = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(100_000);
        // Only the read is handled. White's flag would have fallen long ago.
        b.serve();
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (0, (9000, 60_000)));
        // Nobody has asked anything of the other match, so there it has.
        assert_eq!((b.stored_rev(&other), b.stored(&other)), (0, (0, 60_000)));
        b.serve();
        let receipt = waiting.try_recv().unwrap();
        assert_eq!(sample(&receipt), (10_000, 60_000));

        // After a crash in that moment the move can be sent again.
        drop(b);
        let folder = Folder::new("waiting-crash");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(50_000);
        let _ = b.queue(read);
        let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(100_000);
        b.serve();
        drop(b);
        let mut b = Bench::new(&folder);
        let receipt = b.ask(command_body(&m, 0, "white", play("e2e4")));
        assert_eq!(sample(&receipt), (11_000, 60_000));
    }

    #[test]
    fn a_waiting_answer_limits_what_a_late_commit_charges() {
        let folder = Folder::new("waiting-answer");
        let mut b = Bench::new(&folder).without_checkpoints();
        let m = b.create(json!({"type": "local"}));
        let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(2000);
        let answer = b.queue(command_body(&m, 1, "black", play("e7e5")));
        b.pass(100_000);
        b.serve();
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (1, (61_000, 58_000)));
        b.serve();
        let receipt = answer.try_recv().unwrap();
        assert_eq!(sample(&receipt), (61_000, 59_000));
        // White has had 100 seconds by now and nothing waiting: that flag may
        // fall, but only at the next job's own time.
        assert_eq!((b.stored_rev(&m), b.stored(&m)), (2, (0, 59_000)));
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}));
        assert_eq!(s["snapshot"]["outcome"]["reason"], "timeout");
    }

    #[test]
    fn a_busy_host_still_writes_its_clocks() {
        let folder = Folder::new("busy");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        let left = |b: &Bench, m: &str| b.worker.store.load(m).unwrap().unwrap().left.unwrap().0;
        // The queue never runs empty: no other work gets a turn.
        for used in 1..40 {
            b.pass(1000);
            b.ask(json!({"type": "get_study", "study_id": "none"}));
            assert!(
                left(&b, &m) <= 60_000 - used * 1000 + 5000,
                "after {used} s"
            );
        }
        // Requests that have waited long must not hide the time that passed.
        let queued = b.time.now();
        b.pass(10_000);
        b.worker.step(
            queued,
            Job::Admin(Admin::DeleteStudy("none".to_owned()), Box::new(drop)),
        );
        assert_eq!(left(&b, &m), 60_000 - 49_000);
    }

    #[test]
    fn the_machines_seat_is_nobodys_even_if_the_database_says_so() {
        let folder = Folder::new("machine-seat");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "machine", "human_side": "black", "level": "easy"}));
        b.worker.store.sql("UPDATE access SET white = 1");
        let play = json!({"type": "play", "uci": "e2e4"});
        assert_eq!(b.command(&m, 0, "white", play)["code"], "forbidden");
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone();
        assert_eq!(s["controlled_sides"], json!(["black"]));
    }

    #[test]
    fn closing_charges_nobody_for_the_time_it_takes() {
        let folder = Folder::new("closing");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(1000);
        let answer = b.queue(json!({"type": "get_snapshot", "match_id": m}));
        b.put(Job::Stop);
        b.pass(100_000);
        let Bench { worker, .. } = b;
        worker.run();
        assert_eq!(sample(&answer.try_recv().unwrap()), (59_000, 60_000));
        assert_eq!(Bench::new(&folder).stored(&m), (59_000, 60_000));
    }

    #[test]
    fn the_machine_goes_on_when_writes_work_again() {
        let folder = Folder::new("machine-goes-on");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "black", "level": "easy"});
        let mut untimed = settings(machine, "casual_v1");
        untimed["settings"]["time_control"] = Value::Null;
        let receipt = b.ask(untimed);
        let m = receipt["snapshot"]["match_id"].as_str().unwrap().to_owned();
        let retry = |b: &mut Bench| {
            b.pass(1000);
            let now = b.worker.catch_up();
            b.worker.retry_due(now);
        };
        b.refuse_events("1");
        for _ in 0..10 {
            let before = b.worker.tickets;
            b.searched("e2e4");
            assert_eq!(b.worker.tickets, before, "not before a pause");
            retry(&mut b);
            assert_eq!(b.worker.tickets, before + 1);
        }
        b.accept_events();
        b.searched("e2e4");
        assert_eq!(b.stored_rev(&m), 1);

        // The same for its answer to a draw offer.
        assert_eq!(b.command(&m, 1, "black", play("e7e5"))["type"], "receipt");
        b.refuse_events("NEW.body LIKE '%machine_declines_draw%'");
        b.command(&m, 2, "black", json!({"type": "offer_draw"}));
        retry(&mut b);
        assert_eq!(b.stored_rev(&m), 3);
        b.accept_events();
        retry(&mut b);
        assert_eq!(b.stored_rev(&m), 4);
        assert!(b.worker.retries.is_empty());
    }

    #[test]
    fn machine_turns_wait_for_a_free_place() {
        let folder = Folder::new("many-machines");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "black", "level": "easy"});
        for _ in 0..MAX_TURNS + 1 {
            b.create(machine.clone());
        }
        assert_eq!(b.worker.turn_threads.len(), MAX_TURNS);
        assert_eq!(b.worker.retries.len(), 1);
        let id = b.worker.turns.iter().find(|(_, t)| t.running.is_some());
        let (id, ticket) = (
            id.unwrap().0.clone(),
            id.unwrap().1.running.as_ref().unwrap().0,
        );
        b.put(Job::Searched {
            ticket,
            turn: Some(id),
            found: Some(found("e2e4")),
        });
        b.pass(1000);
        b.serve();
        let now = b.worker.catch_up();
        b.worker.retry_due(now);
        assert_eq!(b.worker.turn_threads.len(), MAX_TURNS);
        assert!(b.worker.retries.is_empty());
    }

    #[test]
    fn new_matches_do_not_pile_up_in_memory() {
        let folder = Folder::new("pile");
        let mut b = Bench::new(&folder);
        for _ in 0..MATCHES_KEPT + 50 {
            let mut untimed = settings(json!({"type": "local"}), "casual_v1");
            untimed["settings"]["time_control"] = Value::Null;
            assert_eq!(b.ask(untimed)["type"], "receipt");
        }
        assert!(b.worker.matches.len() <= MATCHES_KEPT);
    }

    /// Only a command that will be accepted stops the clock at its arrival.
    /// Everything else in the queue changes nothing about the time used.
    #[test]
    fn commands_that_will_be_refused_do_not_hold_time_back() {
        let folder = Folder::new("refused");
        let mut b = Bench::new(&folder);
        for (actor, rev, side, command) in [
            ("stranger", 2, "white", json!({"type": "resign"})),
            ("black's guest", 2, "white", json!({"type": "resign"})),
            ("me", 1, "white", play("g1f3")),
            ("me", 2, "white", play("g1g3")),
            ("me", 2, "black", play("b8c6")),
            ("me", 2, "white", json!({"type": "offer_draw"})),
            (
                "me",
                2,
                "black",
                json!({"type": "answer_draw", "accept": true}),
            ),
            (
                "me",
                2,
                "white",
                json!({"type": "claim_draw", "reason": "threefold", "intended": null}),
            ),
            ("me", 2, "white", json!({"type": "resume"})),
        ] {
            let m = b.create(json!({"type": "local"}));
            for (rev, side, uci) in [(0, "white", "e2e4"), (1, "black", "e7e5")] {
                b.command(&m, rev, side, play(uci));
            }
            let store = &mut b.worker.store;
            let black = Seats {
                white: false,
                black: true,
            };
            store.set_seats(&m, "black's guest", Some(black)).unwrap();
            b.pass(5000);
            let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
            let _ = b.queue_as(actor, command_body(&m, rev, side, command.clone()));
            b.pass(20_000);
            b.serve();
            assert_eq!(
                b.stored(&m),
                (36_000, 61_000),
                "{actor} {rev} {side} {command}"
            );
            b.serve_all();
        }
    }

    /// Five seconds pass, then all of `messages` come in behind a request that
    /// has nothing to do with them, and the Host gets to that one 20 seconds
    /// later. Returns the time stored then and how the last message ended.
    fn stored_while_waiting(b: &mut Bench, m: &str, messages: Vec<Value>) -> ((i64, i64), Value) {
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let answers: Vec<_> = messages.into_iter().map(|m| b.queue(m)).collect();
        b.pass(20_000);
        b.serve();
        let stored = b.stored(m);
        b.serve_all();
        (stored, answers.last().unwrap().try_recv().unwrap())
    }

    /// A match after 1. e4 e5, when draws may be offered.
    fn opened(b: &mut Bench, mode: Value) -> String {
        let local = mode["type"] == "local";
        let m = b.create(mode);
        b.command(&m, 0, "white", play("e2e4"));
        if local {
            b.command(&m, 1, "black", play("e7e5"));
        } else {
            b.searched("e7e5");
        }
        assert_eq!(b.stored_rev(&m), 2);
        m
    }

    /// Team A found this one: the ID already belongs to another command.
    #[test]
    fn a_used_request_id_does_not_hold_time_back() {
        let folder = Folder::new("used-id");
        let mut b = Bench::new(&folder);
        let with_id = |id: &str, mut message: Value| {
            message["request_id"] = json!(id);
            message
        };
        let m = b.create(json!({"type": "local"}));
        let first = with_id("used", command_body(&m, 0, "white", play("e2e4")));
        assert_eq!(b.ask(first.clone())["type"], "receipt");
        let again = with_id("used", command_body(&m, 1, "black", play("e7e5")));
        let (stored, answer) = stored_while_waiting(&mut b, &m, vec![again]);
        assert_eq!(answer["code"], "request_conflict");
        assert_eq!(stored, (61_000, 35_000));

        // Asking for the old receipt again moves nothing either.
        let m = b.create(json!({"type": "local"}));
        let first = with_id("used", command_body(&m, 0, "white", play("e2e4")));
        b.ask(first.clone());
        let (stored, answer) = stored_while_waiting(&mut b, &m, vec![first]);
        assert_eq!(answer["type"], "receipt");
        assert_eq!(stored, (61_000, 35_000));

        // The command that uses the ID may itself still be waiting.
        let m = opened(&mut b, json!({"type": "local"}));
        let offer = json!({"type": "offer_draw"});
        let offer = with_id("twice", command_body(&m, 2, "white", offer));
        let mv = with_id("twice", command_body(&m, 3, "white", play("g1f3")));
        let (stored, answer) = stored_while_waiting(&mut b, &m, vec![offer, mv]);
        assert_eq!(answer["code"], "request_conflict");
        assert_eq!(stored, (36_000, 61_000));
    }

    /// What waits is judged in order, so an earlier command may spoil a later
    /// one, or be what makes it possible.
    #[test]
    fn earlier_commands_in_the_queue_count_too() {
        let offer = json!({"type": "offer_draw"});
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        // Against the machine an offer makes two revisions: it is turned down.
        for (n, (mode, rev, holds)) in [
            (json!({"type": "local"}), 2, false),
            (json!({"type": "local"}), 3, true),
            (machine.clone(), 2, false),
            (machine.clone(), 3, false),
            (machine, 4, true),
        ]
        .into_iter()
        .enumerate()
        {
            let folder = Folder::new(&format!("in-order-{n}"));
            let mut b = Bench::new(&folder);
            let m = opened(&mut b, mode);
            let waiting = vec![
                command_body(&m, 2, "white", offer.clone()),
                command_body(&m, rev, "white", play("g1f3")),
            ];
            let (stored, answer) = stored_while_waiting(&mut b, &m, waiting);
            let left = if holds { 56_000 } else { 36_000 };
            assert_eq!(stored, (left, 61_000), "{n}");
            if holds {
                assert_eq!(answer["type"], "receipt");
            } else {
                assert_eq!(answer["code"], "stale_revision");
            }
        }
    }

    /// A crash may come between two writes of one job, so the first must be
    /// right already: it knows the ID it is about to store, and that the
    /// machine is about to turn an offer down.
    #[test]
    fn the_first_write_of_a_job_is_right() {
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let offer = json!({"type": "offer_draw"});
        for (n, (mode, first, id, rev, code, left)) in [
            (
                json!({"type": "local"}),
                offer.clone(),
                "same",
                3,
                "request_conflict",
                40_000,
            ),
            (
                machine.clone(),
                offer.clone(),
                "new",
                3,
                "stale_revision",
                40_000,
            ),
            (machine, offer, "new", 4, "", 60_000),
        ]
        .into_iter()
        .enumerate()
        {
            let folder = Folder::new(&format!("first-write-{n}"));
            let mut b = Bench::new(&folder);
            let m = opened(&mut b, mode);
            let mut b = b.without_checkpoints();
            b.note_writes();
            let mut first = command_body(&m, 2, "white", first);
            first["request_id"] = json!("same");
            let _ = b.queue(first);
            b.pass(1000);
            let mut second = command_body(&m, rev, "white", play("g1f3"));
            second["request_id"] = json!(id);
            let answer = b.queue(second);
            b.pass(20_000);
            b.serve();
            let written = b.worker.store.written();
            assert!(!written.is_empty());
            assert!(
                written.iter().all(|w| *w == (left, 61_000)),
                "{n} {written:?}"
            );
            b.serve();
            let answer = answer.try_recv().unwrap();
            assert_eq!(answer["code"].as_str().unwrap_or(""), code, "{n}");
        }
    }

    /// The machine's answer to an offer could not be written, and the next try
    /// is due before the move that waits: that move will be stale.
    #[test]
    fn an_answer_that_is_due_first_counts_too() {
        let folder = Folder::new("due-first");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let m = opened(&mut b, machine);
        b.refuse_events("NEW.body LIKE '%machine_declines%'");
        b.command(&m, 2, "white", json!({"type": "offer_draw"}));
        b.accept_events();
        assert_eq!(b.stored_rev(&m), 3);
        let read = json!({"type": "get_study", "study_id": "none"});
        b.pass(500);
        let _ = b.queue(read.clone());
        b.pass(1500);
        let _ = b.queue(read);
        b.pass(500);
        let answer = b.queue(command_body(&m, 3, "white", play("g1f3")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (38_500, 61_000));
        b.serve_all();
        assert_eq!(answer.try_recv().unwrap()["code"], "stale_revision");
    }

    /// The queue has an end, and up to that end every job counts. Nobody can
    /// fill the places of the Host's own jobs or keep a revocation out.
    #[test]
    fn a_full_queue_is_looked_at_to_its_end() {
        let folder = Folder::new("full-queue");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        for _ in 2..MAX_WAITING {
            let _ = b.queue(command_body(&m, 9, "white", play("e2e4")));
        }
        let nobody = || {
            let seats = Admin::Seats(m.clone(), "nobody".to_owned(), None);
            Job::Admin(seats, Box::new(drop))
        };
        for _ in 0..MAX_ADMIN_WAITING {
            b.put(nobody());
        }
        assert!(b.worker.inbox.send(nobody()).is_err());
        let mv = b.queue(command_body(&m, 0, "white", play("e2e4")));
        let call = || {
            let message = json!({"version": 1, "request_id": "late", "type": "get_study",
                                 "study_id": "none"});
            Job::Call {
                actor: "me".to_owned(),
                call: wire::decode(message.to_string().as_bytes()).unwrap(),
                reply: Box::new(|_| ()),
            }
        };
        assert!(b.worker.inbox.send(call()).is_err());
        b.put(Job::Searched {
            ticket: 0,
            turn: Some(m.clone()),
            found: None,
        });
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (55_000, 60_000));
        b.put(call());
        assert!(b.worker.inbox.send(call()).is_err());
        b.serve_all();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
        let line = b.worker.inbox.lock();
        assert_eq!((line.requests, line.admin), (0, 0));
    }

    #[test]
    fn seats_that_change_before_a_command_count_too() {
        let folder = Folder::new("seats-first");
        let mut b = Bench::new(&folder);
        let white = Some(Seats::only(Side::White));
        for (before, then, holds) in [(white, None, false), (None, white, true)] {
            let m = b.create(json!({"type": "local"}));
            b.worker.store.set_seats(&m, "guest", before).unwrap();
            b.pass(5000);
            let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
            let seats = Admin::Seats(m.clone(), "guest".to_owned(), then);
            b.put(Job::Admin(seats, Box::new(drop)));
            let answer = b.queue_as("guest", command_body(&m, 0, "white", play("e2e4")));
            b.pass(20_000);
            b.serve();
            let left = if holds { 55_000 } else { 35_000 };
            assert_eq!(b.stored(&m), (left, 60_000));
            b.serve_all();
            let accepted = answer.try_recv().unwrap()["type"] == "receipt";
            assert_eq!(accepted, holds);
        }
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let gone = Job::Admin(Admin::DeleteMatch(m.clone()), Box::new(drop));
        b.put(gone);
        let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (35_000, 60_000));
        b.serve_all();
    }

    /// Random queues: every time the Host writes must run up to the arrival of
    /// the first job that then really stops the running clock, or up to now.
    #[test]
    fn what_the_host_foresees_is_what_it_does() {
        let mut held = 0;
        for seed in 1..=300 {
            held += foresee(seed, false);
        }
        assert!(held > 200, "only {held} queues ended a turn");
    }

    /// The same while reads and any kind of write may fail during any job. No
    /// failure can be foreseen, but after each the stored time must be right
    /// again.
    #[test]
    fn what_fails_is_put_right() {
        let mut held = 0;
        for seed in 1..=300 {
            held += foresee(seed, true);
        }
        assert!(held > 100, "only {held} queues ended a turn");
    }

    /// What a job in such a queue did.
    struct Done {
        came_in: Duration,
        /// Whether it stopped the clock that ran.
        ended: bool,
        /// Whether something could not be read or written meanwhile.
        failing: bool,
        m: Match,
        /// The times stored meanwhile, or after a failure only the last.
        written: Vec<(i64, i64)>,
    }

    const WRITES: [(&str, &str); 5] = [
        ("INSERT", "events"),
        ("UPDATE", "matches"),
        ("INSERT", "access"),
        ("UPDATE", "access"),
        ("DELETE", "access"),
    ];

    fn foresee(seed: u64, faulty: bool) -> usize {
        let mut random = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut roll = move |sides: usize| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random % sides as u64) as usize
        };
        let folder = Folder::new(&format!("foresee-{faulty}-{seed}"));
        let mut b = Bench::new(&folder);
        b.note_writes();
        // This test would have no match left.
        b.refuse("DELETE", "matches");
        let mode = match roll(3) {
            0 => json!({"type": "machine", "human_side": "white", "level": "easy"}),
            1 => json!({"type": "machine", "human_side": "black", "level": "easy"}),
            _ => json!({"type": "local"}),
        };
        let rules = ["casual_v1", "fide_2023"][roll(2)];
        let created = b.ask(settings(mode, rules));
        let id = created["snapshot"]["match_id"].as_str().unwrap().to_owned();
        let (mut held, mut answered) = (0, HashSet::new());
        for _ in 0..12 {
            if roll(6) == 0 {
                // The machine may start by owing an answer.
                b.refuse_events("NEW.body LIKE '%machine_declines%'");
                let m = &b.worker.matches[&id];
                let (rev, side) = (m.rev, m.machine_side().map(tk_rules::opponent));
                let side = wire::side(side.unwrap_or(Side::White));
                b.command(&id, rev, side, json!({"type": "offer_draw"}));
                b.accept_events();
            }
            // A match as it will be once the jobs so far are done, more or less.
            let mut ahead = b.worker.matches[&id].clone();
            for _ in 0..=roll(5) {
                let most = if roll(12) == 0 { 9000 } else { 300 };
                b.pass(1 + roll(most) as u64);
                let side = wire::side(ahead.game().position().side_to_move());
                let side = if roll(8) == 0 { "black" } else { side };
                let moves = ahead.game().legal_moves();
                let mv = moves.get(roll(moves.len().max(1))).copied();
                let mv = mv.map_or("e2e4".to_owned(), |mv| mv.to_string());
                let actor = ["me", "me", "me", "guest"][roll(4)];
                if faulty && roll(12) == 0 {
                    let gone = Admin::DeleteMatch(id.clone());
                    b.put(Job::Admin(gone, Box::new(drop)));
                    continue;
                }
                if roll(8) == 0 {
                    let seats = [
                        None,
                        Some(Seats::BOTH),
                        Some(Seats::only(Side::White)),
                        Some(Seats::only(Side::Black)),
                    ][roll(4)];
                    let seats = Admin::Seats(id.clone(), actor.to_owned(), seats);
                    b.put(Job::Admin(seats, Box::new(drop)));
                    continue;
                }
                if roll(6) == 0 {
                    let best = moves.get(roll(moves.len() + 1)).copied();
                    let ticket = b.worker.tickets.saturating_sub(u64::from(roll(5) == 0));
                    // A search answers once.
                    if !answered.insert(ticket) {
                        continue;
                    }
                    b.put(Job::Searched {
                        ticket,
                        turn: Some(id.clone()),
                        found: Some(Found {
                            report: Report {
                                best,
                                ..found("e2e4").report
                            },
                            used: None,
                        }),
                    });
                    continue;
                }
                let offer = json!({"type": "offer_draw"});
                let command = match roll(12) {
                    0..=3 => offer.clone(),
                    4 => json!({"type": "answer_draw", "accept": false}),
                    5 => json!({"type": "answer_draw", "accept": roll(6) == 0}),
                    6 => json!({"type": (["undo", "pause", "resume"][roll(3)])}),
                    7 => json!({"type": "claim_draw", "reason": "threefold", "intended": mv}),
                    8 => json!({"type": "claim_draw", "reason": "fifty_move", "intended": null}),
                    _ => play(&mv),
                };
                let mut message = command_body(&id, ahead.rev, side, command.clone());
                if roll(4) == 0 {
                    message["request_id"] = json!(format!("shared-{}", roll(6)));
                }
                if command == offer || roll(8) == 0 {
                    ahead.rev += 1 + u64::from(ahead.machine_side().is_some());
                }
                let _ = b.queue_as(actor, message);
            }
            b.pass(1);
            let now = b.worker.catch_up();
            b.worker.checkpoint(now, |_| true);
            b.worker.store.written();
            let mut done = vec![Done {
                came_in: Duration::ZERO,
                ended: false,
                failing: false,
                m: b.worker.matches[&id].clone(),
                written: vec![b.stored(&id)],
            }];
            while let Some((came_in, job)) = b.worker.queue.front() {
                let came_in = *came_in;
                let deletes = matches!(job, Job::Admin(Admin::DeleteMatch(_), _));
                let failing = (0..WRITES.len()).filter(|_| faulty && roll(8) == 0);
                let failing: Vec<_> = failing.map(|n| WRITES[n]).collect();
                let blind = faulty && failing.is_empty() && roll(8) == 0;
                for (write, table) in &failing {
                    b.refuse(write, table);
                }
                if blind {
                    b.worker.store.sql("ALTER TABLE access RENAME TO hidden");
                }
                b.serve();
                if blind {
                    b.worker.store.sql("ALTER TABLE hidden RENAME TO access");
                }
                for (write, table) in &failing {
                    b.accept(write, table);
                }
                let failed = !failing.is_empty() || deletes || blind;
                let m = b.worker.matches[&id].clone();
                let turn = |m: &Match| (m.running(), m.game().moves().len());
                let mut written = b.worker.store.written();
                if failed {
                    written.clear();
                }
                if !failing.contains(&("UPDATE", "matches")) && !blind {
                    written.push(b.stored(&id));
                }
                done.push(Done {
                    came_in,
                    ended: turn(&m) != turn(&done.last().unwrap().m),
                    failing: failed,
                    m,
                    written,
                });
            }
            for (n, job) in done.iter().enumerate() {
                let next = done[n + 1..].iter().find(|job| job.ended || job.failing);
                if job.m.running().is_none() || next.is_some_and(|job| !job.ended) {
                    continue;
                }
                let end = next.map_or(now, |job| job.came_in);
                let certain = job.m.reading(end).unwrap();
                let expected = (certain.white_ms as i64, certain.black_ms as i64);
                held += usize::from(next.is_some() && !job.written.is_empty());
                for &left in &job.written {
                    assert_eq!(left, expected, "seed {seed}, job {n}");
                }
            }
            if b.worker.matches[&id].finished() {
                break;
            }
            if b.worker.matches[&id].paused() {
                let rev = b.worker.matches[&id].rev;
                let actor_side = if created["snapshot"]["controlled_sides"][0] == "black" {
                    "black"
                } else {
                    "white"
                };
                b.command(&id, rev, actor_side, json!({"type": "resume"}));
            }
        }
        held
    }

    #[test]
    fn a_result_nobody_wants_does_not_hold_time_back() {
        let folder = Folder::new("unwanted");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let m = b.create(machine);
        b.command(&m, 0, "white", play("e2e4"));
        let cancelled = b.worker.tickets;
        b.command(&m, 1, "white", json!({"type": "undo"}));
        b.command(&m, 2, "white", play("d2d4"));
        assert!(b.worker.tickets > cancelled);
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        b.put(Job::Searched {
            ticket: cancelled,
            turn: Some(m.clone()),
            found: Some(found("e7e5")),
        });
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (61_000, 35_000));
    }

    #[test]
    fn a_command_that_fails_after_all_holds_nothing_back() {
        let folder = Folder::new("failed-after-all");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        let answer = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(20_000);
        let now = b.worker.catch_up();
        b.worker.checkpoint(now, |_| true);
        assert_eq!(b.stored(&m), (55_000, 60_000));
        let mut b = b.without_checkpoints();
        b.refuse_events("1");
        b.serve();
        assert_eq!(answer.try_recv().unwrap()["code"], "unavailable");
        assert_eq!(b.stored(&m), (35_000, 60_000));
    }

    /// The same, when another commit and not a checkpoint has stored the time.
    #[test]
    fn a_commit_is_put_right_when_the_next_command_fails() {
        let folder = Folder::new("commit-put-right");
        let mut b = Bench::new(&folder).without_checkpoints();
        let m = b.create(json!({"type": "local"}));
        let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(5000);
        let answer = b.queue(command_body(&m, 1, "black", play("e7e5")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (61_000, 55_000));
        b.refuse_events("1");
        b.serve();
        assert_eq!(answer.try_recv().unwrap()["code"], "unavailable");
        assert_eq!(b.stored(&m), (61_000, 35_000));
    }

    /// The other way round: a move seemed too late for its revision, but the
    /// command before it could not be stored.
    #[test]
    fn a_failed_write_can_save_a_later_command() {
        let folder = Folder::new("saved-by-failure");
        let mut b = Bench::new(&folder);
        let m = opened(&mut b, json!({"type": "local"}));
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let offer = json!({"type": "offer_draw"});
        let offer = b.queue(command_body(&m, 2, "white", offer));
        let mv = b.queue(command_body(&m, 2, "white", play("g1f3")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (36_000, 61_000));
        b.refuse_events("1");
        b.serve();
        assert_eq!(offer.try_recv().unwrap()["code"], "unavailable");
        assert_eq!(b.stored(&m), (56_000, 61_000));
        b.accept_events();
        b.serve();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
    }

    /// Team A found these two: what stands before a move may fail to be stored
    /// even if it is no command, and then the move counts after all.
    fn move_after_a_failed(name: &str, table: &str, admin: impl Fn(&str) -> Admin) {
        let folder = Folder::new(name);
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let (done, failed) = mpsc::channel();
        let done = move |result| drop(done.send(result));
        b.put(Job::Admin(admin(&m), Box::new(done)));
        let mv = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (35_000, 60_000));
        b.refuse("DELETE", table);
        b.serve();
        assert!(failed.try_recv().unwrap().is_err());
        assert_eq!(b.stored(&m), (55_000, 60_000));
        b.serve();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
    }

    /// The Host was busy with a fallen flag when this came in, and nothing else
    /// comes after it. Found by an independent review.
    #[test]
    fn a_job_that_comes_in_during_a_rest_is_not_forgotten() {
        let folder = Folder::new("rest");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(61_000);
        let now = b.worker.catch_up();
        assert!(b.worker.next().is_none());
        let answer = b.queue(json!({"type": "get_snapshot", "match_id": m}));
        assert!(b.worker.rest(now).is_none());
        b.serve();
        assert_eq!(answer.try_recv().unwrap()["type"], "snapshot");
        assert!(b.worker.rest(now).is_some());
    }

    /// What a log function does counts like everything else that runs during a
    /// rest: what it sends, and the time it takes.
    #[test]
    fn a_rest_ends_with_a_look_at_what_was_sent_and_at_the_clock() {
        let folder = Folder::new("rest-sends");
        let mut b = Bench::new(&folder);
        b.create(json!({"type": "local"}));
        b.refuse_events(FLAG);
        let (inbox, time) = (b.worker.inbox.clone(), b.time.clone());
        let sends = Arc::new(AtomicU64::new(1));
        let left = sends.clone();
        b.worker.log = Box::new(move |_| {
            time.0.fetch_add(400, Ordering::Relaxed);
            if left.swap(0, Ordering::Relaxed) > 0 {
                let job = Job::Admin(Admin::DeleteStudy("none".to_owned()), Box::new(drop));
                assert!(inbox.send(job).is_ok());
            }
        });
        b.pass(61_000);
        let now = b.worker.catch_up();
        assert_eq!(b.worker.rest(now), None);
        b.serve_all();
        // The flag still cannot be stored. Of the second until the next try,
        // the log has used a part.
        let now = b.worker.catch_up();
        assert_eq!(b.worker.rest(now), Some(RETRY - Duration::from_millis(400)));
    }

    /// A `create_match` sent again lets the machine try its answer again. If
    /// that fails once more, a waiting move gets its chance.
    #[test]
    fn a_repeated_create_is_looked_at_too() {
        let folder = Folder::new("repeated-create");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let mut create = settings(machine, "casual_v1");
        create["request_id"] = json!("create");
        let created = b.ask(create.clone());
        let m = created["snapshot"]["match_id"].as_str().unwrap().to_owned();
        b.command(&m, 0, "white", play("e2e4"));
        b.searched("e7e5");
        b.refuse_events("NEW.body LIKE '%machine_declines%'");
        b.command(&m, 2, "white", json!({"type": "offer_draw"}));
        let read = json!({"type": "get_study", "study_id": "none"});
        b.pass(400);
        let _ = b.queue(read.clone());
        b.pass(100);
        let _ = b.queue(create);
        b.pass(600);
        let _ = b.queue(read);
        b.pass(100);
        let mv = b.queue(command_body(&m, 3, "white", play("g1f3")));
        b.pass(20_000);
        for _ in 0..3 {
            b.serve();
        }
        assert_eq!(b.stored(&m), (59_800, 61_000));
        b.serve();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
    }

    /// The answer the machine owes is tried again after a job of some other
    /// match. If that fails too, the move that waits is still good.
    #[test]
    fn an_answer_that_fails_again_is_looked_at_too() {
        let folder = Folder::new("fails-again");
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "white", "level": "easy"});
        let m = opened(&mut b, machine);
        b.refuse_events("NEW.body LIKE '%machine_declines%'");
        b.command(&m, 2, "white", json!({"type": "offer_draw"}));
        let read = json!({"type": "get_study", "study_id": "none"});
        b.pass(500);
        let _ = b.queue(read.clone());
        b.pass(1000);
        let _ = b.queue(read);
        b.pass(500);
        let mv = b.queue(command_body(&m, 3, "white", play("g1f3")));
        b.pass(20_000);
        b.serve();
        // The answer was going to come first and make the move stale.
        assert_eq!(b.stored(&m), (39_000, 61_000));
        b.serve();
        assert_eq!(b.stored(&m), (59_000, 61_000));
        b.serve();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
    }

    /// Not knowing whether a job will be accepted is no reason to charge for
    /// the wait. The Host looks again a second later.
    #[test]
    fn a_failed_read_charges_nobody() {
        let folder = Folder::new("failed-read");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        for _ in 0..2 {
            let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        }
        let mv = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(20_000);
        let store = &b.worker.store;
        store.sql("ALTER TABLE access RENAME TO hidden");
        b.serve();
        assert_eq!(b.stored(&m), (60_000, 60_000));
        // Nor does it wait for the next checkpoint if that was not the cause.
        b.worker.checkpoint_at = Duration::MAX;
        b.worker.settle(&m);
        assert_eq!(b.worker.checkpoint_at, b.time.now() + RETRY);
        let store = &b.worker.store;
        store.sql("ALTER TABLE hidden RENAME TO access");
        b.pass(1000);
        b.serve();
        assert_eq!(b.stored(&m), (55_000, 60_000));
        b.serve();
        assert_eq!(mv.try_recv().unwrap()["type"], "receipt");
    }

    /// Looking again is not writing again.
    #[test]
    fn nothing_is_written_without_need() {
        let folder = Folder::new("needless");
        let mut b = Bench::new(&folder);
        b.note_writes();
        let m = b.create(json!({"type": "local"}));
        b.worker.store.written();
        for n in 0..200 {
            let _ = b.queue(match n % 4 {
                0 => command_body(&m, 9, "white", play("e2e4")),
                1 => command_body(&m, 0, "black", play("e2e4")),
                2 => json!({"type": "get_snapshot", "match_id": m}),
                _ => command_body(&m, 0, "white", play("e2e5")),
            });
            b.pass(3);
        }
        b.worker.catch_up();
        while !b.worker.queue.is_empty() {
            b.serve();
            b.pass(10);
        }
        // Less than three seconds, so no more than one checkpoint was due.
        assert!(b.worker.store.written().len() <= 1);
    }

    #[test]
    fn a_stopped_host_is_not_busy() {
        let folder = Folder::new("stopped");
        let host = Host::open(&folder.db(), None).unwrap();
        let _ = host.inbox.send(Job::Stop);
        let message = json!({"version": 1, "request_id": "r", "type": "get_study",
                             "study_id": "none"});
        let message = message.to_string();
        for _ in 0..=MAX_WAITING {
            let call = wire::decode(message.as_bytes()).unwrap();
            let Response::Error { code, .. } = host.handle("me", call) else {
                panic!("no error");
            };
            assert!(matches!(code, ErrorCode::Unavailable));
        }
    }

    #[test]
    fn the_operator_hears_of_every_failure_once() {
        let folder = Folder::new("log");
        let mut b = Bench::new(&folder).without_checkpoints();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = heard.clone();
        b.worker.log = Box::new(move |e| {
            log.lock().unwrap().push(e.to_string());
            panic!("on purpose: a bad log must not take the Host down");
        });
        let heard = || std::mem::take(&mut *heard.lock().unwrap());
        let m = b.create(json!({"type": "local"}));
        let other = b.create(json!({"type": "local"}));
        // A refusal is nothing to tell the operator.
        assert_eq!(
            b.command(&m, 7, "white", play("e2e4"))["code"],
            "stale_revision"
        );
        assert!(heard().is_empty());

        let full = ["database: disk full"];
        b.refuse_events("NEW.reason IS NULL");
        let answer = b.command(&m, 0, "white", play("e2e4"));
        assert_eq!(
            (&answer["code"], &answer["current_rev"]),
            (&json!("unavailable"), &json!(0))
        );
        assert_eq!(heard(), full);
        let answer = b.ask(settings(json!({"type": "local"}), "casual_v1"));
        assert_eq!(answer["code"], "unavailable");
        assert_eq!(heard(), full);
        b.accept_events();

        b.refuse_events(FLAG);
        b.pass(61_000);
        let now = b.worker.catch_up();
        b.worker.flag(&m, now);
        assert_eq!(heard(), full);
        b.accept_events();

        // A match that cannot be read, for a hint and for everything else.
        b.worker.matches.remove(&other);
        b.worker
            .store
            .sql("UPDATE events SET reason = 'nonsense' WHERE rev = 0");
        let hint = json!({"type": "hint", "match_id": other, "expected_rev": 0,
                          "as_side": "white"});
        for message in [hint, json!({"type": "get_snapshot", "match_id": other})] {
            assert_eq!(b.ask(message)["code"], "unavailable");
            assert_eq!(heard().len(), 1);
        }
    }

    /// The correction may fail too. Then it is tried again a second later, not
    /// at the next checkpoint, and without waiting for another command.
    #[test]
    fn a_failed_correction_is_tried_again() {
        let folder = Folder::new("failed-correction");
        let mut b = Bench::new(&folder);
        let m = b.create(json!({"type": "local"}));
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (55_000, 60_000));
        b.refuse("INSERT", "events");
        b.refuse("UPDATE", "matches");
        b.serve();
        assert_eq!(b.stored(&m), (55_000, 60_000));
        b.accept("INSERT", "events");
        b.accept("UPDATE", "matches");
        b.pass(1000);
        b.worker.checkpoint_if_due(b.time.now());
        assert_eq!(b.stored(&m), (34_000, 60_000));
    }

    #[test]
    fn a_failed_revocation_does_not_cost_the_mover_time() {
        move_after_a_failed("failed-revocation", "access", |m| {
            Admin::Seats(m.to_owned(), "me".to_owned(), None)
        });
    }

    /// The Host must know what every write of a clock stood for, also that of a
    /// snapshot which needs new sample numbers, and also when it makes room.
    #[test]
    fn every_write_of_a_clock_is_remembered() {
        for room in [false, true] {
            let folder = Folder::new(&format!("remembered-{room}"));
            let mut b = Bench::new(&folder);
            let m = b.create(json!({"type": "local"}));
            let look = json!({"type": "get_snapshot", "match_id": m});
            let mut untimed = settings(json!({"type": "local"}), "casual_v1");
            untimed["settings"]["time_control"] = Value::Null;
            if room {
                for _ in 1..MATCHES_KEPT {
                    b.ask(untimed.clone());
                }
                assert_eq!(b.worker.matches.len(), MATCHES_KEPT);
            } else {
                while b.worker.matches[&m].seq_left() > 0 {
                    b.ask(look.clone());
                }
                b = b.without_checkpoints();
            }
            b.pass(5000);
            let _ = b.queue(look);
            let _ = b.queue(untimed);
            let seats = Admin::Seats(m.clone(), "me".to_owned(), None);
            b.put(Job::Admin(seats, Box::new(drop)));
            let _ = b.queue(command_body(&m, 0, "white", play("e2e4")));
            b.pass(20_000);
            b.serve();
            b.serve();
            assert_eq!(b.stored(&m), (35_000, 60_000));
            b.refuse("DELETE", "access");
            b.serve();
            assert_eq!(b.stored(&m), (55_000, 60_000));
        }
    }

    #[test]
    fn a_failed_deletion_does_not_cost_the_mover_time() {
        move_after_a_failed("failed-deletion", "matches", |m| {
            Admin::DeleteMatch(m.to_owned())
        });
    }

    #[test]
    fn commands_that_will_be_accepted_do() {
        let folder = Folder::new("accepted");
        let mut b = Bench::new(&folder);
        for (side, command) in [
            ("white", play("g1f3")),
            ("white", json!({"type": "undo"})),
            ("black", json!({"type": "pause"})),
            ("black", json!({"type": "resign"})),
            ("black", json!({"type": "answer_draw", "accept": true})),
        ] {
            let m = b.create(json!({"type": "local"}));
            for (rev, side, uci) in [(0, "white", "e2e4"), (1, "black", "e7e5")] {
                b.command(&m, rev, side, play(uci));
            }
            b.command(&m, 2, "white", json!({"type": "offer_draw"}));
            b.pass(5000);
            let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
            let waiting = b.queue(command_body(&m, 3, side, command.clone()));
            b.pass(20_000);
            b.serve();
            assert_eq!(b.stored(&m), (56_000, 61_000), "{side} {command}");
            b.serve();
            assert_eq!(
                waiting.try_recv().unwrap()["type"],
                "receipt",
                "{side} {command}"
            );
        }
        // Under tournament rules even a wrong claim, if it announces a move.
        let created = b.ask(settings(json!({"type": "local"}), "fide_2023"));
        let m = created["snapshot"]["match_id"].as_str().unwrap().to_owned();
        b.pass(5000);
        let _ = b.queue(json!({"type": "get_study", "study_id": "none"}));
        let claim = json!({"type": "claim_draw", "reason": "threefold", "intended": "e2e4"});
        let _ = b.queue(command_body(&m, 0, "white", claim));
        b.pass(20_000);
        b.serve();
        assert_eq!(b.stored(&m), (55_000, 60_000));
    }

    /// Three matches at once with a backlog, refused writes, crashes and clean
    /// stops. Whatever happens, receipts repeat exactly, sample numbers go up,
    /// the database matches memory, and a crash gives back little time and
    /// takes none.
    #[test]
    fn random_trouble() {
        for seed in 1..=6 {
            trouble(seed);
        }
    }

    fn trouble(seed: u64) {
        let mut random = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut roll = move |sides: usize| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random % sides as u64) as usize
        };
        let folder = Folder::new(&format!("trouble-{seed}"));
        let mut b = Bench::new(&folder);
        let machine = json!({"type": "machine", "human_side": "black", "level": "easy"});
        let mut receipts: Vec<(Value, Value)> = Vec::new();
        let mut ids = Vec::new();
        for (n, (mode, rules)) in [
            (json!({"type": "local"}), "casual_v1"),
            (machine, "casual_v1"),
            (json!({"type": "local"}), "fide_2023"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut message = settings(mode, rules);
            message["request_id"] = json!(format!("c{n}"));
            let receipt = b.ask(message.clone());
            ids.push(receipt["snapshot"]["match_id"].as_str().unwrap().to_owned());
            receipts.push((message, receipt));
        }
        let mut open: Vec<(Value, Receiver<Value>)> = Vec::new();
        let mut last_seq: HashMap<String, i64> = HashMap::new();
        let mut refusing = false;
        let mut asked = 0;
        // Time in which the Host had no chance to write, or was not allowed to.
        let mut idle = 0;
        for _ in 0..300 {
            let id = &ids[roll(3)];
            match roll(20) {
                0..=9 => {
                    let rev = b.stored_rev(id) + u64::from(roll(6) == 0);
                    let (side, moves) = b.worker.matches.get(id).map_or(("white", vec![]), |m| {
                        let side = m.game().position().side_to_move();
                        (wire::side(side), m.game().legal_moves())
                    });
                    let mv = match moves.len() {
                        0 => "e2e4".to_owned(),
                        n => moves[roll(n)].to_string(),
                    };
                    let command = match roll(16) {
                        0 => json!({"type": "offer_draw"}),
                        1 => json!({"type": "answer_draw", "accept": false}),
                        2 => json!({"type": "undo"}),
                        3 => json!({"type": "pause"}),
                        4 | 5 => json!({"type": "resume"}),
                        6 => json!({"type": "claim_draw", "reason": "threefold", "intended": mv}),
                        7 => {
                            json!({"type": "claim_draw", "reason": "fifty_move", "intended": null})
                        }
                        _ => play(&mv),
                    };
                    let side = if roll(8) == 0 { "black" } else { side };
                    let mut message = command_body(id, rev, side, command);
                    asked += 1;
                    message["request_id"] = json!(format!("p{asked}"));
                    let answer = b.queue(message.clone());
                    open.push((message, answer));
                }
                10 => {
                    let read = json!({"type": "get_snapshot", "match_id": id});
                    let answer = b.queue(read.clone());
                    open.push((read, answer));
                }
                11 => {
                    let turn = b.worker.turns.get(&ids[1]);
                    if let Some((ticket, _)) = turn.and_then(|t| t.running.as_ref()) {
                        let moves = b.worker.matches[&ids[1]].game().legal_moves();
                        let best = moves.get(roll(moves.len() + 1)).copied();
                        let job = Job::Searched {
                            ticket: *ticket,
                            turn: Some(ids[1].clone()),
                            found: Some(Found {
                                report: Report {
                                    best,
                                    ..found("e2e4").report
                                },
                                used: None,
                            }),
                        };
                        b.put(job);
                    }
                }
                12 => {
                    if refusing {
                        b.accept_events();
                    } else {
                        b.refuse_events("1");
                    }
                    refusing = !refusing;
                }
                13 if roll(3) == 0 => {
                    let clean = roll(2) == 0;
                    if clean {
                        b.serve_all();
                    }
                    let now = b.worker.catch_up();
                    for id in &ids {
                        let Some(m) = b.worker.matches.get(id) else {
                            continue;
                        };
                        let used = m
                            .reading(b.worker.certain(m, Stage::Stored, now).unwrap())
                            .unwrap();
                        let (white, black) = b.stored(id);
                        let back = (white - used.white_ms as i64, black - used.black_ms as i64);
                        assert!(back.0 >= 0 && back.1 >= 0, "seed {seed}: takes {back:?}");
                        assert!(
                            back.0 + back.1 <= 5000 + idle,
                            "seed {seed}: gives {back:?}"
                        );
                    }
                    let Bench { worker, .. } = b;
                    if clean {
                        let _ = worker.inbox.send(Job::Stop);
                        worker.run();
                    } else {
                        drop(worker);
                    }
                    b = Bench::new(&folder);
                    (refusing, idle) = (false, 0);
                    for (message, answer) in std::mem::take(&mut open) {
                        let before = answer.try_recv().ok();
                        if message["type"] != "command" {
                            continue;
                        }
                        // Asked again, as a client would that heard nothing.
                        let now = b.ask(message.clone());
                        if let Some(before) = before.filter(|a| a["type"] == "receipt") {
                            assert_eq!(now, before, "seed {seed}");
                        }
                        if now["type"] == "receipt" {
                            receipts.push((message, now));
                        }
                    }
                    last_seq.clear();
                }
                _ => {
                    let most = if roll(6) == 0 { 9000 } else { 1200 };
                    let ms = roll(most);
                    b.pass(ms as u64);
                    idle += ms as i64;
                    let now = b.worker.catch_up();
                    if b.worker.queue.is_empty() {
                        b.worker.flag_all(now);
                        b.worker.checkpoint_if_due(now);
                        b.worker.retry_due(now);
                        idle = 0;
                    }
                }
            }
            b.worker.catch_up();
            if roll(3) > 0 && !b.worker.queue.is_empty() {
                b.serve();
                if b.worker.queue.is_empty() && !refusing {
                    idle = 0;
                }
            }
            open.retain(|(message, answer)| {
                let Ok(answer) = answer.try_recv() else {
                    return true;
                };
                if let Some(seq) = answer["snapshot"]["clock"]["sample_seq"].as_i64() {
                    let id = answer["snapshot"]["match_id"].as_str().unwrap();
                    let last = last_seq.insert(id.to_owned(), seq);
                    assert!(last.is_none_or(|last| last < seq), "seed {seed}");
                }
                if answer["type"] == "receipt" {
                    receipts.push((message.clone(), answer));
                }
                false
            });
            for (id, m) in &b.worker.matches {
                let row = b.worker.store.load(id).unwrap().unwrap();
                let events = b.worker.store.events(id, row.rev).unwrap();
                let again = Match::restore(id, &row, &events, Duration::ZERO).unwrap();
                assert_eq!((again.game(), again.rev), (m.game(), m.rev), "seed {seed}");
                assert_eq!(again.paused(), m.paused(), "seed {seed}");
            }
        }
        if refusing {
            b.accept_events();
        }
        b.serve_all();
        for (message, receipt) in &receipts {
            assert_eq!(&b.ask(message.clone()), receipt, "seed {seed}");
        }
    }
}
