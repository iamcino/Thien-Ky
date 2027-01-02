//! A Host without a thread, as a browser has to run it: one thread does
//! everything, nothing ever waits, and searches run somewhere else. Here the
//! test itself is the browser and plays the engine by hand.
mod common;

use std::{
    cell::RefCell,
    sync::{
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::Duration,
};

use common::*;
use serde_json::{json, Value};
use tk_engine::Strength;
use tk_host::{
    Cancel, Done, Found, Host, Need, Pump, Purpose, Searches, Seats, Setup, StoreError, TkEngines,
};
use tk_protocol::Side;
use tk_rules::Game;
use tk_search_api::{Budget, Report};

const ENGLISH: &str = "c2c4";

/// A search that the Host has asked for.
struct Asked {
    need: Need,
    moves: String,
    done: Option<Done>,
    cancelled: bool,
}

#[derive(Default)]
struct Elsewhere {
    asked: Arc<Mutex<Vec<Asked>>>,
    closed: Mutex<bool>,
    /// Found even before `start` returns.
    at_once: Mutex<Option<&'static str>>,
    forgotten: Mutex<Vec<String>>,
}

impl Searches for Elsewhere {
    fn start(&self, need: Need, game: &Game, done: Done) -> Option<Cancel> {
        if *self.closed.lock().unwrap() {
            return None;
        }
        if let Some(uci) = *self.at_once.lock().unwrap() {
            done.found(found(uci, 1000));
            return Some(Box::new(|| panic!("it has ended")));
        }
        let mut asked = self.asked.lock().unwrap();
        let n = asked.len();
        asked.push(Asked {
            need,
            moves: text(game.moves()),
            done: Some(done),
            cancelled: false,
        });
        let asked = self.asked.clone();
        Some(Box::new(move || {
            // Ending a Worker ends its search at once.
            let mut asked = asked.lock().unwrap();
            assert!(!asked[n].cancelled, "cancelled twice");
            asked[n].cancelled = true;
            asked[n].done = None;
        }))
    }

    fn forget(&self, match_id: &str) {
        self.forgotten.lock().unwrap().push(match_id.to_owned());
    }
}

fn found(uci: &str, used: i32) -> Found {
    let report = Report {
        best: uci.parse().ok(),
        pv: Vec::new(),
        score: None,
        nodes: 1,
        depth: 1,
        stopped: false,
        model_id: "test-by-hand".to_owned(),
    };
    Found {
        report,
        used: Some(Strength::new(used)),
    }
}

type Errors = Arc<Mutex<Vec<String>>>;

struct Page {
    host: Option<Host>,
    pump: RefCell<Pump>,
    time: Arc<ManualTime>,
    searches: Arc<Elsewhere>,
    errors: Errors,
    schema: Schema,
    ids: RefCell<u32>,
    folder: Folder,
}

impl Page {
    fn new() -> Self {
        Self::open(Folder::new())
    }

    fn open(folder: Folder) -> Self {
        let time = Arc::new(ManualTime::default());
        let searches = Arc::new(Elsewhere::default());
        let errors = Errors::default();
        let log = errors.clone();
        let setup = Setup {
            time: time.clone(),
            searches: Some(searches.clone()),
            log: Box::new(move |e| log.lock().unwrap().push(e.to_string())),
            backup: None,
            puzzles: tk_host::Puzzles::bundled(),
        };
        let (host, pump) = Host::without_thread(&folder.db(), setup).unwrap();
        Self {
            host: Some(host),
            pump: RefCell::new(pump),
            time,
            searches,
            errors,
            schema: Schema::wire(),
            ids: RefCell::new(0),
            folder,
        }
    }

    fn host(&self) -> &Host {
        self.host.as_ref().unwrap()
    }

    /// Milliseconds until the Host wants to run again, rounded up as a timer
    /// has to.
    fn run(&self) -> u64 {
        let wait = self.pump.borrow_mut().run().expect("still open");
        wait.as_micros().div_ceil(1000) as u64
    }

    /// Lets time pass the way a timer does: the Host runs only when it asked to.
    fn let_pass(&self, mut ms: u64) {
        loop {
            let wait = self.run();
            assert!(wait > 0, "a timer without end");
            if wait > ms {
                return self.time.pass(ms);
            }
            self.time.pass(wait);
            ms -= wait;
        }
    }

    fn send(&self, actor: &str, mut body: Value) -> Receiver<Value> {
        body["version"] = json!(1);
        if body["request_id"].is_null() {
            *self.ids.borrow_mut() += 1;
            body["request_id"] = json!(format!("r-{}", self.ids.borrow()));
        }
        assert!(self.schema.request(&body), "bad request {body}");
        let (sender, answer) = mpsc::channel();
        let message = body.to_string();
        let reply = move |text: String| sender.send(serde_json::from_str(&text).unwrap()).unwrap();
        let host = self.host();
        host.submit_wire(actor, message.as_bytes(), reply).unwrap();
        answer
    }

    fn ask(&self, body: Value) -> Value {
        let answer = self.send(ME, body);
        assert!(answer.try_recv().is_err(), "answered before its turn");
        self.run();
        let answer = answer.try_recv().expect("an answer");
        assert!(self.schema.response(&answer), "bad response {answer}");
        answer
    }

    fn create(&self, mode: Value, time: Value) -> String {
        id(&self.ask(create(mode, relaxed(), time)))
    }

    fn snapshot(&self, m: &str) -> Value {
        self.ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone()
    }

    fn act(&self, m: &str, side: &str, command: Value) -> Value {
        let rev = rev(&self.snapshot(m));
        let answer = self.ask(command_body(m, rev, side, command));
        assert_eq!(answer["type"], "receipt", "{answer}");
        answer["snapshot"].clone()
    }

    fn hint(&self, m: &str) -> Value {
        json!({"type": "hint", "match_id": m, "expected_rev": rev(&self.snapshot(m)),
               "as_side": "white"})
    }

    /// The number of searches asked for so far.
    fn asked(&self) -> usize {
        self.searches.asked.lock().unwrap().len()
    }

    fn cancelled(&self, n: usize) -> bool {
        self.searches.asked.lock().unwrap()[n].cancelled
    }

    /// Takes search `n` as the Worker with the engine would.
    fn take(&self, n: usize) -> Done {
        let done = self.searches.asked.lock().unwrap()[n].done.take();
        done.expect("neither ended nor cancelled")
    }

    fn close(mut self) -> Folder {
        self.host = None;
        assert_eq!(self.pump.borrow_mut().run(), None);
        assert_eq!(self.pump.borrow_mut().run(), None);
        self.folder
    }
}

#[test]
fn nothing_happens_until_the_pump_runs() {
    let p = Page::new();
    let m = p.create(json!({"type": "local"}), minutes(1, 0));
    let first = p.send(ME, command_body(&m, 0, "white", play("e2e4")));
    p.time.pass(3000);
    let second = p.send(ME, command_body(&m, 1, "black", play("e7e5")));
    p.time.pass(9000);
    assert!(first.try_recv().is_err() && second.try_recv().is_err());
    p.run();
    // Each is judged by when it came in, however late the Host gets to it.
    assert_eq!(
        left(&first.try_recv().unwrap()["snapshot"]),
        (60_000, 60_000)
    );
    assert_eq!(
        left(&second.try_recv().unwrap()["snapshot"]),
        (60_000, 57_000)
    );
    assert_eq!(left(&p.snapshot(&m)), (51_000, 57_000));
}

#[test]
fn the_host_says_when_it_has_to_run_again() {
    let p = Page::new();
    assert!(p.run() > 60_000, "nothing to do without a match");
    let m = p.create(json!({"type": "local"}), minutes(1, 0));
    // The running clock has to be written every five seconds.
    assert!((1..=5000).contains(&p.run()));
    p.let_pass(59_999);
    assert!(p.run() <= 1);
    assert_eq!(p.snapshot(&m)["rev"], 0);
    // Nobody sends anything, and the flag still falls.
    p.let_pass(1);
    p.run();
    let s = p.snapshot(&m);
    assert_eq!((&s["rev"], left(&s)), (&json!(1), (0, 60_000)));
    assert_eq!(s["outcome"]["reason"], "timeout");
    assert!(p.run() > 60_000);
    assert!(p.errors.lock().unwrap().is_empty());
}

#[test]
fn closing_writes_everything_and_frees_the_file() {
    let p = Page::new();
    let m = p.create(json!({"type": "local"}), minutes(1, 0));
    p.act(&m, "white", play("e2e4"));
    p.time.pass(1234);
    let moved = command_body(&m, 1, "black", play("e7e5"));
    let (waiting, hint) = (p.send(ME, moved), p.hint_after(&m, 2));
    let folder = p.close();
    // What had been sent is still answered.
    assert_eq!(waiting.try_recv().unwrap()["type"], "receipt");
    assert_eq!(hint.try_recv().unwrap()["code"], "unavailable");
    let p = Page::open(folder);
    let s = p.snapshot(&m);
    assert_eq!((&s["rev"], left(&s)), (&json!(2), (60_000, 58_766)));
}

#[test]
fn the_clocks_can_be_written_just_before_a_crash() {
    for save in [false, true] {
        let mut p = Page::new();
        let m = p.create(json!({"type": "local"}), minutes(1, 0));
        p.act(&m, "white", play("e2e4"));
        p.time.pass(1234);
        let moved = p.send(ME, command_body(&m, 1, "black", play("e7e5")));
        p.time.pass(1000);
        if save {
            p.pump.borrow_mut().save_clocks();
            assert!(moved.try_recv().is_err(), "it does nothing else");
        }
        let Page {
            host, pump, folder, ..
        } = p;
        drop((pump, host));
        p = Page::open(folder);
        let s = p.snapshot(&m);
        // No more than what the move that still waits will cost.
        let black = if save { 58_766 } else { 60_000 };
        assert_eq!((&s["rev"], left(&s)), (&json!(1), (60_000, black)));
    }
}

impl Page {
    fn hint_after(&self, m: &str, rev: u64) -> Receiver<Value> {
        self.send(
            ME,
            json!({"type": "hint", "match_id": m, "expected_rev": rev, "as_side": "white"}),
        )
    }
}

#[test]
fn a_crash_loses_no_answered_move() {
    let mut p = Page::new();
    let m = p.create(json!({"type": "local"}), minutes(1, 0));
    let sent = p.send(ME, command_body(&m, 0, "white", play("e2e4")));
    p.run();
    let receipt = sent.try_recv().unwrap();
    let unheard = p.send(ME, command_body(&m, 1, "black", play("e7e5")));
    // The whole Worker of the page is gone, with nothing said to the Host.
    let Page {
        host, pump, folder, ..
    } = p;
    drop(pump);
    assert!(unheard.try_recv().is_err());
    drop(host);
    p = Page::open(folder);
    assert_eq!(p.snapshot(&m)["rev"], 1);
    let mut again = command_body(&m, 0, "white", play("e2e4"));
    again["request_id"] = receipt["request_id"].clone();
    assert_eq!(p.ask(again), receipt);
}

#[test]
fn searches_run_elsewhere() {
    let p = Page::new();
    let m = p.create(machine("white", "auto"), minutes(5, 2));
    assert_eq!(p.asked(), 0);
    p.act(&m, "white", play(ENGLISH));
    p.time.pass(1000);
    {
        let asked = p.searches.asked.lock().unwrap();
        let Purpose::Machine(opponent) = asked[0].need.purpose else {
            panic!("not for the machine");
        };
        assert_eq!((asked[0].moves.as_str(), opponent.used), (ENGLISH, None));
        assert_eq!(asked[0].need.match_id, m);
        assert_eq!(asked[0].need.clock.unwrap().1, 2000);
    }
    // The Host goes on answering meanwhile.
    assert_eq!(p.snapshot(&m)["rev"], 1);
    p.take(0).found(found("e7e5", 650));
    assert_eq!(p.snapshot(&m)["history"][1]["uci"], "e7e5");

    // An undo cancels, and what the old search still finds counts for nothing.
    p.act(&m, "white", play("g1f3"));
    let old = p.take(1);
    assert!(!p.cancelled(1));
    p.act(&m, "white", simple("undo"));
    assert!(p.cancelled(1));
    let s = p.act(&m, "white", play("b1c3"));
    old.found(found("b8c6", 650));
    p.run();
    assert_eq!(p.snapshot(&m)["rev"], s["rev"]);
    {
        let asked = p.searches.asked.lock().unwrap();
        assert_eq!(
            (asked.len(), asked[2].moves.as_str()),
            (3, "c2c4 e7e5 b1c3")
        );
        let Purpose::Machine(opponent) = asked[2].need.purpose else {
            panic!("not for the machine");
        };
        assert_eq!(opponent.used, Some(Strength::new(650)));
    }
    p.take(2).found(found("g8f6", 660));
    let s = p.snapshot(&m);
    assert_eq!(s["history"][3]["uci"], "g8f6");

    // Hints, one found and one cancelled.
    let hint = p.send(ME, p.hint(&m));
    p.run();
    assert!(matches!(
        p.searches.asked.lock().unwrap()[3].need.purpose,
        Purpose::Hint
    ));
    p.take(3).found(found("g1f3", 1000));
    p.run();
    assert_eq!(hint.try_recv().unwrap()["uci"], "g1f3");
    let mut body = p.hint(&m);
    body["request_id"] = json!("the-hint");
    let hint = p.send(ME, body);
    p.run();
    p.ask(json!({"type": "cancel_hint", "match_id": m, "target_request_id": "the-hint"}));
    assert_eq!(hint.try_recv().unwrap()["code"], "cancelled");
    assert!(p.cancelled(4));

    assert!(p.searches.forgotten.lock().unwrap().is_empty());
    p.act(&m, "white", simple("resign"));
    assert_eq!(*p.searches.forgotten.lock().unwrap(), [m]);
}

#[test]
fn a_search_that_gets_lost_is_asked_for_again() {
    let p = Page::new();
    let m = p.create(machine("black", "hard"), minutes(5, 0));
    drop(p.take(0));
    p.run();
    assert_eq!(p.asked(), 2);
    // Against the rules, so it is as useless.
    p.take(1).found(found("e2e5", 1000));
    p.run();
    assert_eq!(p.asked(), 3);
    drop(p.take(2));
    p.let_pass(5000);
    assert_eq!((p.asked(), rev(&p.snapshot(&m))), (3, 0));
    // A new turn gets new tries.
    p.act(&m, "black", simple("pause"));
    p.act(&m, "black", simple("resume"));
    p.take(3).found(found("e2e4", 1000));
    assert_eq!(p.snapshot(&m)["rev"], 3);
}

#[test]
fn a_search_that_cannot_start_is_tried_a_second_later() {
    let p = Page::new();
    *p.searches.closed.lock().unwrap() = true;
    let m = p.create(machine("black", "hard"), minutes(5, 0));
    for _ in 0..10 {
        // Far more often than a turn has tries.
        assert!((1..=1000).contains(&p.run()));
        p.let_pass(1000);
    }
    *p.searches.closed.lock().unwrap() = false;
    p.let_pass(1000);
    p.run();
    assert_eq!(p.asked(), 1);
    p.take(0).found(found("e2e4", 1000));
    assert_eq!(p.snapshot(&m)["rev"], 1);

    let m = p.create(json!({"type": "local"}), minutes(5, 0));
    *p.searches.closed.lock().unwrap() = true;
    assert_eq!(p.ask(p.hint(&m))["code"], "unavailable");
}

#[test]
fn a_search_may_end_before_it_has_started() {
    let p = Page::new();
    *p.searches.at_once.lock().unwrap() = Some("e2e4");
    let m = p.create(machine("black", "hard"), minutes(5, 0));
    assert_eq!(p.snapshot(&m)["rev"], 1);
    let m = p.create(json!({"type": "local"}), minutes(5, 0));
    assert_eq!(p.ask(p.hint(&m))["uci"], "e2e4");
}

/// Team A found this one. Nothing is stored when the retry starts its search, so
/// nothing but the pump itself can notice that the result is there already.
#[test]
fn a_retried_search_may_end_at_once_too() {
    let p = Page::new();
    let m = p.create(machine("white", "easy"), Value::Null);
    *p.searches.closed.lock().unwrap() = true;
    p.act(&m, "white", play(ENGLISH));
    *p.searches.closed.lock().unwrap() = false;
    *p.searches.at_once.lock().unwrap() = Some("e7e5");
    p.time.pass(1000);
    assert!(p.run() > 60_000, "nothing is left to do");
    // Looked up in the database, because asking this Host would run it again.
    let Page {
        host, pump, folder, ..
    } = p;
    drop(pump);
    drop(host);
    assert_eq!(Page::open(folder).snapshot(&m)["rev"], 2);
}

#[test]
fn what_a_reply_asks_for_is_answered_in_the_same_run() {
    let mut p = Page::new();
    let m = p.create(json!({"type": "local"}), minutes(1, 0));
    let host = Arc::new(p.host.take().unwrap());
    let (sender, answer) = mpsc::channel();
    let message = |id: &str, body: Value| {
        let mut body = body;
        body["version"] = json!(1);
        body["request_id"] = json!(id);
        body.to_string().into_bytes()
    };
    let more = message("more", json!({"type": "get_snapshot", "match_id": m}));
    let hint = json!({"type": "hint", "match_id": m, "expected_rev": 0, "as_side": "white"});
    let inner = host.clone();
    host.submit_wire(ME, &message("hint", hint), move |_| {
        let reply = move |text| sender.send(text).unwrap();
        inner.submit_wire(ME, &more, reply).unwrap();
    })
    .unwrap();
    p.let_pass(59_999);
    assert!(answer.try_recv().is_err());
    // The flag falls without any message, which ends the hint.
    p.time.pass(1);
    assert!(p.run() > 60_000);
    let answer: Value = serde_json::from_str(&answer.try_recv().unwrap()).unwrap();
    assert_eq!(answer["snapshot"]["outcome"]["reason"], "timeout");
}

#[test]
fn closing_cancels_searches() {
    let p = Page::new();
    let local = p.create(json!({"type": "local"}), minutes(5, 0));
    p.create(machine("black", "hard"), minutes(5, 0));
    let hint = p.send(ME, p.hint(&local));
    p.run();
    let searches = p.searches.clone();
    let late = p.take(0);
    p.close();
    assert_eq!(hint.try_recv().unwrap()["code"], "unavailable");
    let asked = searches.asked.lock().unwrap();
    assert!(asked.len() == 2 && asked.iter().all(|a| a.cancelled));
    drop(asked);
    late.found(found("e2e4", 1000)); // Nobody is there any more.
}

type Heard = Arc<Mutex<Vec<Result<bool, String>>>>;

fn hear(heard: &Heard) -> Box<dyn FnOnce(Result<bool, StoreError>) + Send> {
    let heard = heard.clone();
    Box::new(move |r| heard.lock().unwrap().push(r.map_err(|e| e.to_string())))
}

#[test]
fn seats_and_deletions_answer_without_anybody_waiting() {
    let p = Page::new();
    let m = p.create(json!({"type": "local"}), minutes(5, 0));
    let pgn = "1. e4 e5 *\n";
    let study = p.ask(json!({"type": "import_pgn", "pgn": pgn}));
    let study = study["study_id"].as_str().unwrap().to_owned();
    let heard = Heard::default();
    let told = || std::mem::take(&mut *heard.lock().unwrap());
    let host = p.host();

    let black = Some(Seats::only(Side::Black));
    host.submit_seats(&m, "guest", black, hear(&heard));
    host.submit_seats("none", "guest", black, hear(&heard));
    // Queued like everything else, so what comes later finds it done.
    let see = p.send("guest", json!({"type": "get_snapshot", "match_id": m}));
    assert!(told().is_empty());
    p.run();
    assert_eq!(told(), [Ok(true), Ok(false)]);
    let see = see.try_recv().unwrap();
    assert_eq!(see["snapshot"]["controlled_sides"], json!(["black"]));

    host.submit_match_deletion(&m, hear(&heard));
    host.submit_match_deletion(&m, hear(&heard));
    host.submit_study_deletion(&study, hear(&heard));
    host.submit_study_deletion(&study, hear(&heard));
    p.run();
    assert_eq!(told(), [Ok(true), Ok(false), Ok(true), Ok(false)]);
    let gone = p.ask(json!({"type": "get_snapshot", "match_id": m}));
    assert_eq!(gone["code"], "not_found");

    let machine = p.create(machine("black", "hard"), minutes(5, 0));
    host.submit_seats(&machine, "guest", Some(Seats::BOTH), hear(&heard));
    p.run();
    assert_eq!(told(), [Err(StoreError::MachineSeat.to_string())]);

    // Too many at once: told so right away.
    for _ in 0..70 {
        host.submit_match_deletion("none", hear(&heard));
    }
    assert_eq!(told(), vec![Err(StoreError::Busy.to_string()); 6]);
    p.run();
    assert_eq!(told(), vec![Ok(false); 64]);
}

/// On a thread of its own the Host takes the same calls, also from inside a
/// reply, where waiting would never end.
#[test]
fn a_reply_may_ask_for_more() {
    let rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 0));
    let folder = rig.close();
    let host = Arc::new(Host::open(&folder.db(), None).unwrap());
    let (sender, heard) = mpsc::channel();
    let (inner, id) = (host.clone(), m.clone());
    let first: Box<dyn FnOnce(_) + Send> = Box::new(move |known: Result<bool, StoreError>| {
        sender.send(known.unwrap()).unwrap();
        let last = move |known: Result<bool, _>| sender.send(known.unwrap()).unwrap();
        inner.submit_match_deletion(&id, Box::new(last));
        drop(inner);
        panic!("on purpose: this must not take the Host down");
    });
    host.submit_seats(&m, "guest", Some(Seats::BOTH), first);
    let wait = Duration::from_secs(20);
    assert!(heard.recv_timeout(wait).unwrap() && heard.recv_timeout(wait).unwrap());
    assert!(!host.delete_match(&m).unwrap());
}

/// The same requests at the same times give the same answers, whether the Host
/// has a thread or a pump.
#[test]
fn a_pump_and_a_thread_do_the_same() {
    for seed in 1..=20 {
        let (p, rig) = (Page::new(), Rig::new());
        let mut dice = Dice(seed * 7919);
        let mode = json!({"type": "local"});
        let time = json!({"initial_ms": 20_000, "increment_ms": 300});
        let new = create(mode, relaxed(), time);
        let both = |mut body: Value, ids: Option<(&str, &str)>, request: usize| {
            body["request_id"] = json!(format!("q{request}"));
            body["version"] = json!(1);
            let mut other = body.clone();
            if let Some((ours, theirs)) = ids {
                body["match_id"] = json!(ours);
                other["match_id"] = json!(theirs);
            }
            (p.ask(body), rig.call(ME, &other))
        };
        let (ours, theirs) = both(new, None, 0);
        let (a, b) = (id(&ours), id(&theirs));
        let mut now = ours["snapshot"].clone();
        for n in 1..60 {
            let ms = dice.roll(900) as u64;
            p.time.pass(ms);
            rig.time.pass(ms);
            let side = now["side_to_move"].as_str().unwrap().to_owned();
            let moves = now["legal_moves"].as_array().unwrap();
            let body = match dice.roll(12) {
                0 => json!({"type": "get_snapshot"}),
                1 => command_body("", rev(&now), &side, simple("pause")),
                2 => command_body("", rev(&now), &side, simple("resume")),
                3 => command_body("", rev(&now), &side, simple("undo")),
                4 => command_body("", rev(&now) + 1, &side, play("e2e4")),
                _ if moves.is_empty() => json!({"type": "get_snapshot"}),
                _ => {
                    let uci = moves[dice.roll(moves.len())].as_str().unwrap();
                    command_body("", rev(&now), &side, play(uci))
                }
            };
            let (ours, theirs) = both(body, Some((&a, &b)), n);
            let same = ours.to_string().replace(&a, &b);
            assert_eq!(same, theirs.to_string(), "seed {seed}, request {n}");
            if ours["snapshot"].is_object() {
                now = ours["snapshot"].clone();
            }
        }
    }
}

/// The project's own engine behind a Host without a thread. Its searches have
/// threads here; only the Host has none.
#[test]
fn a_real_game_against_the_machine() {
    let folder = Folder::new();
    let engines = TkEngines::with_budget(Budget::Nodes(3000.try_into().unwrap()));
    let setup = Setup::new(Some(Arc::new(engines)));
    let (host, mut pump) = Host::without_thread(&folder.db(), setup).unwrap();
    let (sender, answers) = mpsc::channel();
    let mut ids = 0;
    let mut ask = |mut body: Value| -> Value {
        ids += 1;
        body["version"] = json!(1);
        body["request_id"] = json!(format!("r{ids}"));
        let sender = sender.clone();
        let reply = move |text: String| sender.send(text).unwrap();
        let message = body.to_string();
        host.submit_wire(ME, message.as_bytes(), reply).unwrap();
        assert!(pump.run().is_some());
        serde_json::from_str(&answers.try_recv().unwrap()).unwrap()
    };
    let new = create(machine("white", "medium"), relaxed(), minutes(5, 0));
    let m = id(&ask(new));
    let mut dice = Dice(5);
    let (mut plies, mut over) = (0, false);
    for _ in 0..20_000 {
        let s = ask(json!({"type": "get_snapshot", "match_id": m}))["snapshot"].clone();
        plies = s["history"].as_array().unwrap().len();
        over = !s["outcome"].is_null();
        if over || plies >= 30 {
            break;
        }
        if s["side_to_move"] == "black" {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let moves = s["legal_moves"].as_array().unwrap();
        let uci = moves[dice.roll(moves.len())].as_str().unwrap();
        ask(command_body(&m, rev(&s), "white", play(uci)));
    }
    assert!(plies >= 30 || over && plies >= 8, "only {plies} plies");
}
