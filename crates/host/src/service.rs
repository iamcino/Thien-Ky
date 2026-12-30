//! The Host itself: one thread that owns every match.
//!
//! Requests are stamped with Host time and queued under one lock, so the queue
//! is in time order. The thread therefore judges each command by when it
//! arrived, and a flag never overtakes a move that came in first.
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::json;
use tk_protocol::Move;
use tk_rules::{pgn, Position};
use tk_search_api::{Report, StopToken};

use crate::{
    game::{self, Cause, Change, Match},
    search::{self, Engines, Need, Purpose},
    store::{Seats, Store, StoreError, StudyRow},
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
/// Searches for one machine turn before the Host gives up on it.
const MAX_ATTEMPTS: u8 = 3;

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

pub type Reply = Box<dyn FnOnce(Response) + Send>;

enum Job {
    Call {
        actor: String,
        call: Call,
        reply: Reply,
    },
    Searched {
        ticket: u64,
        report: Option<Report<Move>>,
    },
    Admin(Admin, Sender<Result<bool, StoreError>>),
    Stop,
}

enum Admin {
    Seats(String, String, Option<Seats>),
    DeleteMatch(String),
    DeleteStudy(String),
}

#[derive(Clone)]
struct Inbox {
    queue: Arc<Mutex<Sender<(Duration, Job)>>>,
    time: Arc<dyn Time>,
}

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Sender<(Duration, Job)>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, job: Job) {
        let queue = self.lock();
        // After the Host has stopped, dropping the job is the answer.
        let _ = queue.send((self.time.now(), job));
    }
}

/// The match service. Share it between threads with an [`Arc`].
///
/// `actor` is the identity that the transport established. It never comes from
/// the message itself.
pub struct Host {
    inbox: Inbox,
    worker: Option<JoinHandle<()>>,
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
        let store = Store::open(path)?;
        let (sender, jobs) = mpsc::channel();
        let inbox = Inbox {
            queue: Arc::new(Mutex::new(sender)),
            time,
        };
        let worker = Worker::new(store, engines, inbox.clone());
        let worker = thread::Builder::new()
            .name("tk-host".to_owned())
            .spawn(move || worker.run(&jobs))
            .map_err(|e| StoreError::Damaged(format!("no thread: {e}")))?;
        Ok(Self {
            inbox,
            worker: Some(worker),
        })
    }

    /// Queues a request. `reply` runs on a Host thread, once, and must be quick.
    /// Hints answer later than requests queued after them.
    pub fn submit(&self, actor: &str, call: Call, reply: Reply) {
        if !call.within_limits() {
            return reply(refuse(ErrorCode::InvalidRequest, None).into());
        }
        self.inbox.send(Job::Call {
            actor: actor.to_owned(),
            call,
            reply,
        });
    }

    /// Waits for the answer.
    pub fn handle(&self, actor: &str, call: Call) -> Response {
        let (sender, answer) = mpsc::channel();
        let reply = Box::new(move |response| drop(sender.send(response)));
        self.submit(actor, call, reply);
        answer.recv().unwrap_or(Response::Error {
            code: ErrorCode::Unavailable,
            current_rev: None,
        })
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
                &Response::Error {
                    code: ErrorCode::InvalidRequest,
                    current_rev: None,
                },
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
        self.admin(Admin::Seats(match_id.to_owned(), actor.to_owned(), seats))
    }

    /// Deletes a match with its receipts. Returns whether it existed.
    pub fn delete_match(&self, match_id: &str) -> Result<bool, StoreError> {
        self.admin(Admin::DeleteMatch(match_id.to_owned()))
    }

    pub fn delete_study(&self, study_id: &str) -> Result<bool, StoreError> {
        self.admin(Admin::DeleteStudy(study_id.to_owned()))
    }

    fn admin(&self, admin: Admin) -> Result<bool, StoreError> {
        let (sender, answer) = mpsc::channel();
        self.inbox.send(Job::Admin(admin, sender));
        answer
            .recv()
            .unwrap_or_else(|_| Err(StoreError::Damaged("the Host has stopped".to_owned())))
    }
}

impl Drop for Host {
    /// Answers what is queued, stops searches and writes the clocks.
    fn drop(&mut self) {
        self.inbox.send(Job::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Refusal {
    code: ErrorCode,
    rev: Option<u64>,
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        report(&e);
        refuse(ErrorCode::Unavailable, None)
    }
}

impl From<Refusal> for Response {
    fn from(r: Refusal) -> Self {
        Self::Error {
            code: r.code,
            current_rev: r.rev,
        }
    }
}

fn refuse(code: ErrorCode, rev: Option<u64>) -> Refusal {
    Refusal { code, rev }
}

/// The wire says only `unavailable`; the operator needs to know why.
fn report(e: &StoreError) {
    eprintln!("tk-host: {e}");
}

/// The search for one machine turn.
struct Turn {
    turn_rev: u64,
    attempts: u8,
    /// `None` once the Host has given up.
    running: Option<(u64, StopToken)>,
}

struct Hint {
    ticket: u64,
    stop: StopToken,
    actor: String,
    request_id: String,
    asked: (String, u64, tk_protocol::Side),
    reply: Reply,
}

struct FinishedHint {
    actor: String,
    request_id: String,
    asked: (String, u64, tk_protocol::Side),
    response: Response,
}

struct Worker {
    store: Store,
    engines: Option<Arc<dyn Engines>>,
    inbox: Inbox,
    matches: HashMap<String, Match>,
    turns: HashMap<String, Turn>,
    hints: Vec<Hint>,
    finished_hints: VecDeque<FinishedHint>,
    /// Tickets of hint threads still alive, cancelled ones included.
    hint_threads: Vec<u64>,
    tickets: u64,
    checkpoint_at: Duration,
}

impl Worker {
    fn new(store: Store, engines: Option<Arc<dyn Engines>>, inbox: Inbox) -> Self {
        Self {
            store,
            engines,
            inbox,
            matches: HashMap::new(),
            turns: HashMap::new(),
            hints: Vec::new(),
            finished_hints: VecDeque::new(),
            hint_threads: Vec::new(),
            tickets: 0,
            checkpoint_at: Duration::ZERO,
        }
    }

    fn run(mut self, jobs: &Receiver<(Duration, Job)>) {
        loop {
            // Under the lock nobody is between taking a stamp and queueing, so
            // an empty queue proves that nothing earlier than `now` is coming.
            let next = {
                let _queue = self.inbox.lock();
                jobs.try_recv().map_err(|_| self.inbox.time.now())
            };
            let (now, job) = match next {
                Ok(job) => job,
                Err(now) => {
                    self.flag_all(now);
                    self.checkpoint_if_due(now);
                    let wait = self.idle(now);
                    match jobs.recv_timeout(wait) {
                        Ok(job) => job,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            };
            if matches!(job, Job::Stop) {
                return self.stop(now);
            }
            self.step(now, job);
        }
    }

    fn step(&mut self, now: Duration, job: Job) {
        self.flag_all(now);
        // By the time it is, not when this job came in: a long queue must not
        // hide time that has passed.
        self.checkpoint_if_due(self.inbox.time.now());
        match job {
            Job::Call { actor, call, reply } => self.call(&actor, call, reply, now),
            Job::Searched { ticket, report } => self.searched(ticket, report, now),
            Job::Admin(admin, done) => {
                let _ = done.send(self.admin(admin));
            }
            Job::Stop => {}
        }
    }

    /// How long until a flag or a checkpoint is due.
    fn idle(&self, now: Duration) -> Duration {
        let Some(flag) = self.matches.values().filter_map(Match::flag_at).min() else {
            return Duration::from_secs(3600);
        };
        if flag <= now {
            // Its commit has just failed. Try again, but not in a tight loop.
            return Duration::from_secs(1);
        }
        flag.min(self.checkpoint_at).saturating_sub(now)
    }

    fn checkpoint_if_due(&mut self, now: Duration) {
        if now >= self.checkpoint_at {
            self.checkpoint(now);
            self.checkpoint_at = now + CHECKPOINT;
        }
    }

    fn checkpoint(&mut self, now: Duration) {
        for m in self.matches.values().filter(|m| m.flag_at().is_some()) {
            if let Some(clock) = m.reading(now) {
                if let Err(e) = self.store.checkpoint(&m.id, clock, m.seq_reserved()) {
                    report(&e);
                }
            }
        }
    }

    fn stop(mut self, now: Duration) {
        self.flag_all(now);
        self.checkpoint(now);
        for turn in self.turns.values() {
            if let Some((_, stop)) = &turn.running {
                stop.cancel();
            }
        }
        for hint in std::mem::take(&mut self.hints) {
            hint.stop.cancel();
            (hint.reply)(refuse(ErrorCode::Unavailable, None).into());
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
                report(&e);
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
        let event = next.next_event(cause, change);
        self.store.commit(&next.id, &event, next.seq_reserved())?;
        let response = Response::Receipt {
            snapshot: Box::new(next.snapshot(event.clock, seats)),
            claim: change.claim,
        };
        let (id, rev, turn_rev) = (next.id.clone(), next.rev, next.turn_rev);
        self.matches.insert(id.clone(), next);
        if self.turns.get(&id).is_some_and(|t| t.turn_rev != turn_rev) {
            self.drop_turn(&id);
        }
        self.end_hints(|h| h.asked.0 == id, ErrorCode::StaleRevision, Some(rev));
        Ok(response)
    }

    fn drop_turn(&mut self, id: &str) {
        if let Some((_, stop)) = self.turns.remove(id).and_then(|t| t.running) {
            stop.cancel();
        }
    }

    /// Does what the Host owes this match by itself: the machine turns down an
    /// open draw offer, and thinks when it is on turn.
    fn advance(&mut self, id: &str, now: Duration) {
        let Some(m) = self.matches.get(id) else {
            return;
        };
        if let (true, Some(machine)) = (m.offered_to_machine(), m.machine_side()) {
            let mut next = m.clone();
            next.charge(now);
            let decline = tk_protocol::Command::AnswerDraw { accept: false };
            if let Ok(change) = next.apply(machine, &Command::Rules(decline)) {
                let body = json!({"type": "machine_declines_draw"}).to_string();
                if let Err(e) = self.commit_as_host(next, body, change) {
                    report(&e);
                }
            }
        }
        self.think(id, now);
    }

    /// Starts the machine's search unless this turn already has had one.
    fn think(&mut self, id: &str, now: Duration) {
        let Some(m) = self.matches.get(id).filter(|m| m.machine_to_move()) else {
            return self.drop_turn(id);
        };
        let Mode::Machine { level, .. } = m.settings.mode else {
            return;
        };
        let turn_rev = m.turn_rev;
        let attempts = match self.turns.get(id) {
            Some(t) if t.running.is_some() || t.attempts >= MAX_ATTEMPTS => return,
            Some(t) => t.attempts,
            None => 0,
        };
        let running = self.search(id, Purpose::Machine(level), now);
        self.turns.insert(
            id.to_owned(),
            Turn {
                turn_rev,
                attempts: attempts + 1,
                running,
            },
        );
    }

    fn search(&mut self, id: &str, purpose: Purpose, now: Duration) -> Option<(u64, StopToken)> {
        let m = self.matches.get(id)?;
        let increment = m.settings.time.map_or(0, |t| t.increment_ms);
        let need = Need {
            purpose,
            clock: m.reading(now).map(|c| (c, increment)),
        };
        let (engine, budget) = self.engines.as_ref()?.open(need)?;
        self.tickets += 1;
        let ticket = self.tickets;
        let stop = StopToken::default();
        let (game, token, inbox) = (m.game().clone(), stop.clone(), self.inbox.clone());
        thread::Builder::new()
            .name("tk-search".to_owned())
            .spawn(move || {
                let report = search::run(engine, &game, budget, &token);
                inbox.send(Job::Searched { ticket, report });
            })
            .ok()?;
        Some((ticket, stop))
    }

    fn searched(&mut self, ticket: u64, report: Option<Report<Move>>, now: Duration) {
        self.hint_threads.retain(|&t| t != ticket);
        let best = report.as_ref().and_then(|r| r.best);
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
                None => refuse(ErrorCode::Unavailable, Some(*rev)).into(),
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
        let id = id.clone();
        self.machine_moves(&id, best, report, now);
        self.advance(&id, now);
    }

    fn machine_moves(
        &mut self,
        id: &str,
        best: Option<Move>,
        found: Option<Report<Move>>,
        now: Duration,
    ) {
        let (Some(m), Some(mv), Some(found)) = (self.matches.get(id), best, found) else {
            return;
        };
        let Some(machine) = m.machine_side().filter(|_| m.machine_to_move()) else {
            return;
        };
        let mut next = m.clone();
        next.charge(now);
        // The rules decide again; an illegal move changes nothing.
        let play = Command::Rules(tk_protocol::Command::Play(mv));
        if let Ok(change) = next.apply(machine, &play) {
            let body = json!({
                "type": "machine_move",
                "model_id": found.model_id,
                "nodes": found.nodes,
                "depth": found.depth,
            });
            if let Err(e) = self.commit_as_host(next, body.to_string(), change) {
                report(&e);
            }
        }
    }

    /// Ends running hints with an error, their callers' cancels aside.
    fn end_hints(&mut self, which: impl Fn(&Hint) -> bool, code: ErrorCode, rev: Option<u64>) {
        let (end, keep) = std::mem::take(&mut self.hints).into_iter().partition(which);
        self.hints = keep;
        for hint in end {
            hint.stop.cancel();
            self.end_hint(hint, refuse(code, rev).into());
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
        (hint.reply)(response);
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
                self.end_hints(|h| h.asked.0 == id, ErrorCode::NotFound, None);
                self.finished_hints.retain(|h| h.asked.0 != id);
                self.matches.remove(&id);
                Ok(known)
            }
            Admin::DeleteStudy(id) => self.store.delete_study(&id),
        }
    }

    fn call(&mut self, actor: &str, call: Call, reply: Reply, now: Duration) {
        let request_id = call.request_id;
        let mut touched = None;
        let answer = match call.request {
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
                let answer = self.command(
                    actor,
                    &request_id,
                    &match_id,
                    (expected_rev, as_side, &command),
                    now,
                );
                touched = Some(match_id);
                answer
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
        };
        reply(answer.unwrap_or_else(Response::from));
        if let Some(id) = touched {
            self.advance(&id, now);
        }
    }

    /// Checks that `actor` may see the match and makes sure it is in memory.
    /// A match of someone else answers like one that does not exist.
    fn enter(&mut self, actor: &str, id: &str, now: Duration) -> Result<Seats, Refusal> {
        let seats = self
            .store
            .seats(id, actor)?
            .ok_or(refuse(ErrorCode::NotFound, None))?;
        if !self.matches.contains_key(id) {
            if self.matches.len() >= MATCHES_KEPT {
                let (turns, hints) = (&self.turns, &self.hints);
                self.matches.retain(|id, m| {
                    m.flag_at().is_some()
                        || turns.contains_key(id)
                        || hints.iter().any(|h| h.asked.0 == *id)
                });
            }
            let damaged = || StoreError::Damaged(format!("{id} cannot be replayed"));
            let row = self.store.load(id)?.ok_or_else(damaged)?;
            let events = self.store.events(id, row.rev)?;
            let m = Match::restore(id, &row, &events, now).ok_or_else(damaged)?;
            let time_is_up = m.time_is_up(now);
            self.matches.insert(id.to_owned(), m);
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
        if m.rev != expected_rev {
            return Err(refuse(ErrorCode::StaleRevision, Some(m.rev)));
        }
        if m.time_is_up(now) {
            return Err(refuse(ErrorCode::Unavailable, Some(m.rev)));
        }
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
        if settings.machine_side().is_some() && self.engines.is_none() {
            return Err(refuse(ErrorCode::Unavailable, None));
        }
        let seats = first_seats(&settings);
        let id = self.store.new_id("m")?;
        let mut m = Match::new(id.clone(), settings, now);
        let cause = Cause {
            actor: Some(actor),
            request_id: None,
            body: json!({"type": "create"}).to_string(),
            seats,
        };
        let first = m.event(cause, Change::default());
        self.store
            .create_match(&id, actor, request_id, &settings, &first, m.seq_reserved())?;
        let response = Response::Receipt {
            snapshot: Box::new(m.snapshot(first.clock, seats)),
            claim: None,
        };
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
        (expected_rev, side, command): (u64, tk_protocol::Side, &Command),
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
        let mut next = self.enter_at(actor, id, expected_rev, now)?.clone();
        // Undo and pause change the game for both players, so they need one
        // owner for every human seat.
        let shared = next.settings.mode == Mode::Local && seats != Seats::BOTH;
        if shared && !matches!(command, Command::Rules(_)) {
            return Err(refuse(ErrorCode::Forbidden, Some(rev)));
        }
        next.charge(now);
        let change = next
            .apply(side, command)
            .map_err(|code| refuse(code, Some(rev)))?;
        let cause = Cause {
            actor: Some(actor),
            request_id: Some(request_id),
            body,
            seats,
        };
        self.commit(next, cause, change).map_err(|e| {
            report(&e);
            refuse(ErrorCode::Unavailable, Some(rev))
        })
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
        if let (true, Some(sample)) = (m.seq_reserved() != reserved, sample) {
            self.store.checkpoint(id, sample.clock, m.seq_reserved())?;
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
        asked: (String, u64, tk_protocol::Side),
        reply: Reply,
        now: Duration,
    ) {
        match self.start_hint(actor, &request_id, &asked, now) {
            Ok(Some((ticket, stop))) => {
                self.hint_threads.push(ticket);
                self.hints.push(Hint {
                    ticket,
                    stop,
                    actor: actor.to_owned(),
                    request_id,
                    asked,
                    reply,
                });
            }
            Ok(None) => {
                let earlier = self.finished_hint(actor, &asked.0, &request_id);
                let response = earlier.expect("start_hint found it").response.clone();
                reply(response);
            }
            Err(refusal) => reply(refusal.into()),
        }
    }

    /// `None`: this very hint was asked for and answered before.
    fn start_hint(
        &mut self,
        actor: &str,
        request_id: &str,
        asked: &(String, u64, tk_protocol::Side),
        now: Duration,
    ) -> Result<Option<(u64, StopToken)>, Refusal> {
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
        self.search(id, Purpose::Hint, now)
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
        let pgn = pgn::parse(&text).map_err(|_| refuse(ErrorCode::InvalidPgn, None))?;
        let row = StudyRow {
            id: self.store.new_id("s")?,
            pgn: text,
            start_fen: pgn.start.to_fen(),
            moves: pgn.moves,
            result: pgn.result.as_str().to_owned(),
            variations: pgn.skipped.variations > 0,
        };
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
fn first_seats(settings: &Settings) -> Seats {
    Seats::BOTH.without(settings.machine_side())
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
    use tk_search_api::{Budget, SearchEngine, SearchError};

    use super::*;
    use crate::{store::tests::Folder, Engine};

    /// The Host's own thread, stepped by hand. Its database can be made to
    /// refuse a write, and it can be dropped the way a crash would end it.
    struct Bench {
        worker: Worker,
        time: Arc<Clock>,
        requests: u32,
        _jobs: Receiver<(Duration, Job)>,
    }

    #[derive(Default)]
    struct Clock(AtomicU64);

    impl Time for Clock {
        fn now(&self) -> Duration {
            Duration::from_millis(self.0.load(Ordering::Relaxed))
        }
    }

    /// Finds nothing. The tests hand in the machine's move themselves.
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
            Err(SearchError::Unavailable)
        }
    }

    struct Silence;

    impl Engines for Silence {
        fn open(&self, _: Need) -> Option<(Engine, Budget)> {
            Some((Box::new(Silent), Budget::Nodes(1.try_into().unwrap())))
        }
    }

    impl Bench {
        fn new(folder: &Folder) -> Self {
            let (sender, jobs) = mpsc::channel();
            let time = Arc::new(Clock::default());
            let inbox = Inbox {
                queue: Arc::new(Mutex::new(sender)),
                time: time.clone(),
            };
            let store = Store::open(&folder.db()).unwrap();
            Self {
                worker: Worker::new(store, Some(Arc::new(Silence)), inbox),
                time,
                requests: 0,
                _jobs: jobs,
            }
        }

        fn pass(&self, ms: u64) {
            self.time.0.fetch_add(ms, Ordering::Relaxed);
        }

        fn step(&mut self, job: Job) {
            self.worker.step(self.time.now(), job);
        }

        fn ask(&mut self, mut message: Value) -> Value {
            self.requests += 1;
            message["version"] = json!(1);
            message["request_id"] = json!(format!("r{}", self.requests));
            let call = wire::decode(message.to_string().as_bytes()).unwrap();
            let (sender, answer) = mpsc::channel();
            self.step(Job::Call {
                actor: "me".to_owned(),
                call,
                reply: Box::new(move |response| sender.send(response).unwrap()),
            });
            // Everything these tests ask is answered at once.
            let answer = answer.try_recv().expect("an answer");
            serde_json::from_str(&wire::encode("r", &answer)).unwrap()
        }

        fn create(&mut self, mode: Value) -> String {
            let answer = self.ask(json!({"type": "create_match", "settings": {
                "mode": mode,
                "policy": {"ruleset": "casual_v1", "allow_undo": true,
                           "allow_pause": true, "allow_hint": true},
                "time_control": {"initial_ms": 60_000, "increment_ms": 1000},
            }}));
            answer["snapshot"]["match_id"].as_str().unwrap().to_owned()
        }

        fn command(&mut self, id: &str, rev: u64, side: &str, command: Value) -> Value {
            self.ask(
                json!({"type": "command", "match_id": id, "expected_rev": rev,
                            "as_side": side, "command": command}),
            )
        }

        fn searched(&mut self, uci: &str) {
            let ticket = self.worker.tickets;
            let report = Report {
                best: uci.parse().ok(),
                pv: Vec::new(),
                score: None,
                nodes: 1,
                depth: 1,
                stopped: false,
                model_id: "test".to_owned(),
            };
            self.step(Job::Searched {
                ticket,
                report: Some(report),
            });
        }

        /// From now on events that match `when` cannot be stored.
        fn refuse_events(&self, when: &str) {
            self.worker.store.sql(&format!(
                "CREATE TEMP TRIGGER refuse BEFORE INSERT ON main.events WHEN {when}
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ));
        }

        fn accept_events(&self) {
            self.worker.store.sql("DROP TRIGGER refuse");
        }

        fn stored_rev(&self, id: &str) -> u64 {
            self.worker.store.load(id).unwrap().unwrap().rev
        }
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
                    as_side: tk_protocol::Side::White,
                },
            },
            reply: Box::new(move |response| sender.send(response).unwrap()),
        });
        b.refuse_events(FLAG);
        b.pass(61_000);
        b.searched("e2e4");
        let expected = refuse(ErrorCode::Unavailable, Some(0)).into();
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
        b.worker.checkpoint(b.time.now());
        drop(b);
        let mut b = Bench::new(&folder);
        let play = json!({"type": "play", "uci": "e2e4"});
        assert_eq!(b.command(&m, 0, "white", play)["code"], "stale_revision");
        let s = b.ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone();
        assert_eq!(s["outcome"]["reason"], "timeout");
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
            Job::Admin(Admin::DeleteStudy("none".to_owned()), mpsc::channel().0),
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
}
