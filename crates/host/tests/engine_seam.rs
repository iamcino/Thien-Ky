//! What the Host does around a search: when it starts one, what it accepts,
//! what it throws away. The "engine" here is the test itself, answering by
//! hand. **It proves nothing about machine play**; `machine.rs` has the real
//! engine for that.
mod common;

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::Duration,
};

use common::*;
use serde_json::{json, Value};
use tk_host::{wire::Level, Engine, Engines, Need, Purpose, Seats, Thinker};
use tk_protocol::{Move, Side};
use tk_rules::Game;
use tk_search_api::{Budget, Report, SearchEngine, SearchError, StopToken};

/// A search in progress, waiting for the test to finish it.
struct Search {
    need: Need,
    moves: String,
    stop: StopToken,
    answer: Sender<Answer>,
}

enum Answer {
    Best(&'static str),
    Nothing,
    Panic,
}

impl Search {
    fn best(&self, uci: &'static str) {
        self.answer.send(Answer::Best(uci)).unwrap();
    }

    fn wait_for_stop(&self) {
        wait(|| self.stop.cancelled());
    }
}

struct ByHand {
    started: Sender<Search>,
    need: Need,
    stubborn: Arc<AtomicBool>,
}

impl SearchEngine for ByHand {
    type Position = Game;
    type Move = Move;

    fn search(
        &mut self,
        game: &Game,
        _: Budget,
        stop: &StopToken,
    ) -> Result<Report<Move>, SearchError> {
        let (answer, answers) = mpsc::channel();
        let search = Search {
            need: self.need.clone(),
            moves: text(game.moves()),
            stop: stop.clone(),
            answer,
        };
        self.started
            .send(search)
            .map_err(|_| SearchError::Cancelled)?;
        let best = loop {
            match answers.recv_timeout(Duration::from_millis(2)) {
                Ok(Answer::Best(uci)) => break Some(uci.parse().unwrap()),
                Ok(Answer::Nothing) => break None,
                Ok(Answer::Panic) => panic!("on purpose"),
                Err(RecvTimeoutError::Disconnected) => return Err(SearchError::Cancelled),
                Err(RecvTimeoutError::Timeout) => {
                    if stop.cancelled() && !self.stubborn.load(Ordering::Relaxed) {
                        return Err(SearchError::Cancelled);
                    }
                }
            }
        };
        Ok(Report {
            best,
            pv: Vec::new(),
            score: None,
            nodes: 1,
            depth: 1,
            stopped: false,
            model_id: "test-by-hand".to_owned(),
        })
    }
}

impl Thinker for ByHand {}

struct Hands {
    started: Mutex<Sender<Search>>,
    stubborn: Arc<AtomicBool>,
}

impl Engines for Hands {
    fn open(&self, need: Need) -> Option<(Engine, Budget)> {
        let engine = ByHand {
            started: self.started.lock().unwrap().clone(),
            need,
            stubborn: self.stubborn.clone(),
        };
        Some((Box::new(engine), Budget::Millis(1000.try_into().unwrap())))
    }
}

struct Table {
    rig: Rig,
    started: Receiver<Search>,
    /// Makes searches ignore their stop token.
    stubborn: Arc<AtomicBool>,
}

impl Table {
    fn new() -> Self {
        let (sender, started) = mpsc::channel();
        let stubborn = Arc::new(AtomicBool::new(false));
        let hands = Hands {
            started: Mutex::new(sender),
            stubborn: stubborn.clone(),
        };
        Self {
            rig: Rig::with(Some(Arc::new(hands))),
            started,
            stubborn,
        }
    }

    fn search(&self) -> Search {
        self.started
            .recv_timeout(Duration::from_secs(20))
            .expect("a search")
    }

    fn no_search(&self) {
        let next = self.started.recv_timeout(Duration::from_millis(60));
        assert!(next.is_err(), "unexpected search");
    }

    fn reach(&self, m: &str, rev: u64) -> Value {
        wait(|| common::rev(&self.rig.snapshot(m)) >= rev);
        let s = self.rig.snapshot(m);
        assert_eq!(common::rev(&s), rev);
        s
    }

    fn hint(&self, m: &str, rev: u64, side: &str) -> (Value, Receiver<Value>) {
        let message = self
            .rig
            .message(json!({"type": "hint", "match_id": m, "expected_rev": rev, "as_side": side}));
        let answer = self.rig.send(ME, &message);
        (message, answer)
    }

    fn cancel(&self, actor: &str, m: &str, hint: &Value) -> Value {
        let target = &hint["request_id"];
        let body = json!({"type": "cancel_hint", "match_id": m, "target_request_id": target});
        self.rig.ask(actor, body)
    }
}

fn wait(done: impl Fn() -> bool) {
    for _ in 0..4000 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("waited too long");
}

#[test]
fn the_machine_moves_once_per_turn() {
    let mut t = Table::new();
    let levels = [
        ("easy", Level::Easy),
        ("medium", Level::Medium),
        ("hard", Level::Hard),
        ("auto", Level::Auto),
        ("sovereign", Level::Sovereign),
    ];
    for (name, level) in levels {
        let body = create(machine("black", name), relaxed(), minutes(5, 3));
        let message = t.rig.message(body);
        let first = t.rig.call(ME, &message);
        let m = id(&first);
        assert_eq!(first["snapshot"]["rev"], 0);
        assert_eq!(first["snapshot"]["controlled_sides"], json!(["black"]));
        let search = t.search();
        let Purpose::Machine(opponent) = search.need.purpose else {
            panic!("not for the machine");
        };
        assert_eq!((opponent.level, &search.need.match_id), (level, &m));
        assert_eq!(search.need.clock.unwrap().0.white_ms, 300_000);
        assert_eq!(t.rig.call(ME, &message), first);
        // Its seat is not the human's to use.
        let steal = t.rig.command(&m, 0, "white", play("e2e4"));
        assert_eq!(steal["code"], "forbidden");
        t.rig.time.pass(1000);
        search.best("e2e4");
        let s = t.reach(&m, 1);
        assert_eq!(left(&s), (302_000, 300_000));
        assert_eq!(s["side_to_move"], "black");
        assert_eq!(t.rig.call(ME, &message), first);
        t.no_search();

        let m = t
            .rig
            .create(machine("white", name), relaxed(), minutes(5, 3));
        t.no_search();
        t.rig.play(&m, "d2d4");
        let search = t.search();
        assert_eq!(search.moves, "d2d4");
        search.best("d7d5");
        t.reach(&m, 2);
    }

    // A crash while it thinks: it starts over, and still moves only once.
    let m = t
        .rig
        .create(machine("black", "hard"), relaxed(), minutes(5, 0));
    let lost = t.search();
    t.rig.restart();
    assert!(lost.stop.cancelled());
    t.no_search(); // Nobody has opened the match yet.
    t.rig.snapshot(&m);
    t.search().best("e2e4");
    t.reach(&m, 1);
    t.rig.restart();
    assert_eq!(rev(&t.rig.snapshot(&m)), 1);
    t.no_search();
}

#[test]
fn the_machines_seat_cannot_be_given_away() {
    let t = Table::new();
    let m = t
        .rig
        .create(machine("black", "hard"), relaxed(), Value::Null);
    let search = t.search();
    for actor in [ME, "guest"] {
        for seats in [Seats::BOTH, Seats::only(Side::White)] {
            assert!(t.rig.host().set_seats(&m, actor, Some(seats)).is_err());
        }
    }
    let steal = t
        .rig
        .ask("guest", command_body(&m, 0, "white", play("e2e4")));
    assert_eq!(steal["code"], "not_found");
    let s = t.rig.snapshot(&m);
    assert_eq!(
        (&s["rev"], &s["controlled_sides"]),
        (&json!(0), &json!(["black"]))
    );
    // The human's seat may be shared.
    let human = Some(Seats::only(Side::Black));
    assert!(t.rig.host().set_seats(&m, "guest", human).unwrap());
    search.best("e2e4");
    t.reach(&m, 1);
    let answer = t
        .rig
        .ask("guest", command_body(&m, 1, "black", play("e7e5")));
    assert_eq!(answer["type"], "receipt");
}

#[test]
fn a_useless_search_changes_nothing() {
    let t = Table::new();
    let m = t
        .rig
        .create(machine("black", "easy"), relaxed(), Value::Null);
    let before = t.rig.snapshot(&m);
    t.search().best("e2e5");
    t.search().answer.send(Answer::Nothing).unwrap();
    t.search().answer.send(Answer::Panic).unwrap();
    // Three tries for one turn, then the Host stops trying.
    t.no_search();
    t.rig.unchanged(&m, &before);
    // A new turn gets new tries.
    t.rig.act(&m, "black", simple("pause"));
    t.rig.act(&m, "black", simple("resume"));
    t.search().best("e2e4");
    t.reach(&m, 3);
}

#[test]
fn a_late_result_is_thrown_away() {
    let t = Table::new();
    t.stubborn.store(true, Ordering::Relaxed);
    let m = t
        .rig
        .create(machine("white", "hard"), relaxed(), minutes(5, 0));
    t.rig.play(&m, "e2e4");
    let old = t.search();
    // Taken back while the machine thinks: only the human's own move goes.
    let s = t.rig.act(&m, "white", simple("undo"))["snapshot"].clone();
    assert_eq!(
        (&s["side_to_move"], &s["rev"]),
        (&json!("white"), &json!(2))
    );
    old.wait_for_stop();
    let s = t.rig.play(&m, "d2d4");
    let new = t.search();
    old.best("e7e5"); // Legal here too, but searched for another position.
    std::thread::sleep(Duration::from_millis(50));
    t.rig.unchanged(&m, &s);
    new.best("d7d5");
    assert_eq!(t.reach(&m, 4)["history"][1]["uci"], "d7d5");

    // Pausing stops the machine, resuming lets it think again.
    t.rig.play(&m, "c2c4");
    let old = t.search();
    t.rig.act(&m, "white", simple("pause"));
    old.wait_for_stop();
    old.best("e7e6");
    t.no_search();
    assert_eq!(rev(&t.rig.snapshot(&m)), 6);
    t.rig.act(&m, "white", simple("resume"));
    t.search().best("e7e6");
    t.reach(&m, 8);

    // And so does the end of the game.
    t.rig.play(&m, "b1c3");
    let old = t.search();
    t.rig.act(&m, "white", simple("resign"));
    old.wait_for_stop();
    old.best("g8f6");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rev(&t.rig.snapshot(&m)), 10);
}

#[test]
fn the_machine_declines_draws_by_its_own_event() {
    let t = Table::new();
    let m = t
        .rig
        .create(machine("white", "hard"), relaxed(), minutes(5, 0));
    t.rig.play(&m, "e2e4");
    t.search().best("e7e5");
    t.reach(&m, 2);
    let receipt = t.rig.command(&m, 2, "white", simple("offer_draw"));
    assert_eq!(receipt["snapshot"]["draw_offer"], "white");
    let s = t.reach(&m, 4);
    assert_eq!(
        (&s["draw_offer"], &s["outcome"]),
        (&Value::Null, &Value::Null)
    );
    // Offers while it thinks do not make it start again.
    t.rig.play(&m, "g1f3");
    let search = t.search();
    for _ in 0..3 {
        t.rig.act(&m, "white", simple("offer_draw"));
    }
    t.no_search();
    assert!(!search.stop.cancelled());
    search.best("b8c6");
    assert_eq!(t.reach(&m, 12)["side_to_move"], "white");

    // A rejected FIDE claim is an offer too, answered by its move or a refusal.
    let m = t
        .rig
        .create(machine("white", "hard"), fide(), minutes(5, 0));
    t.rig.play(&m, "e2e4");
    t.search().best("e7e5");
    t.reach(&m, 2);
    let receipt = t
        .rig
        .command(&m, 2, "white", claim("threefold", Some("g1f3")));
    assert_eq!(receipt["snapshot"]["draw_offer"], "white");
    assert_eq!(t.reach(&m, 4)["draw_offer"], Value::Null);
    t.search().best("b8c6");
    t.reach(&m, 5);
}

#[test]
fn undo_against_the_machine() {
    let t = Table::new();
    let m = t
        .rig
        .create(machine("black", "hard"), relaxed(), minutes(5, 0));
    t.search().best("e2e4");
    t.rig.time.pass(1000);
    let opened = t.reach(&m, 1);
    // Its opening move stays.
    t.rig.refused(&m, "black", simple("undo"), "not_applicable");
    t.rig.time.pass(2000);
    t.rig.play(&m, "e7e5");
    t.rig.time.pass(3000);
    t.search().best("g1f3");
    t.reach(&m, 3);
    let s = t.rig.act(&m, "black", simple("undo"))["snapshot"].clone();
    assert_eq!((&s["rev"], &s["fen"]), (&json!(4), &opened["fen"]));
    assert_eq!(left(&s).0, left(&opened).0);
    assert_eq!(left(&s).1, 300_000);
    assert_eq!(s["clock"]["running"], "black");
    t.no_search();
}

#[test]
fn the_machine_can_lose_on_time_and_win_by_mate() {
    let t = Table::new();
    let blitz = json!({"initial_ms": 1000, "increment_ms": 0});
    let m = t.rig.create(machine("black", "hard"), plain(), blitz);
    let slow = t.search();
    t.rig.time.pass(1000);
    let s = t.rig.snapshot(&m);
    let end = json!({"type": "win", "winner": "black", "reason": "timeout"});
    assert_eq!((&s["outcome"], &s["rev"]), (&end, &json!(1)));
    slow.wait_for_stop();

    let m = t.rig.create(machine("white", "hard"), plain(), Value::Null);
    t.rig.play(&m, "f2f3");
    t.search().best("e7e5");
    t.reach(&m, 2);
    t.rig.play(&m, "g2g4");
    t.search().best("d8h4");
    assert_eq!(t.reach(&m, 4)["outcome"]["reason"], "checkmate");
    t.no_search();
}

#[test]
fn a_hint_reads_only() {
    let t = Table::new();
    let m = t.rig.local(relaxed(), minutes(5, 0));
    let before = t.rig.snapshot(&m);
    let (message, answer) = t.hint(&m, 0, "white");
    let search = t.search();
    assert_eq!(search.need.purpose, Purpose::Hint);
    t.rig.time.pass(1000);
    assert_eq!(left(&t.rig.snapshot(&m)).0, 299_000);
    search.best("e2e4");
    let hint = t.rig.receive(&answer);
    assert_eq!(
        (&hint["type"], &hint["uci"]),
        (&json!("hint"), &json!("e2e4"))
    );
    let after = t.rig.snapshot(&m);
    assert_eq!(
        (&after["rev"], &after["fen"]),
        (&before["rev"], &before["fen"])
    );

    // Asked again, the same hint is not searched again.
    assert_eq!(t.rig.call(ME, &message), hint);
    let mut other = message.clone();
    other["expected_rev"] = json!(5);
    assert_eq!(t.rig.call(ME, &other)["code"], "request_conflict");
    assert_eq!(t.cancel(ME, &m, &message)["status"], "already_finished");
    t.no_search();

    for useless in [Answer::Best("e2e5"), Answer::Nothing, Answer::Panic] {
        let (_, answer) = t.hint(&m, 0, "white");
        t.search().answer.send(useless).unwrap();
        assert_eq!(t.rig.receive(&answer)["code"], "unavailable");
    }
    let (_, answer) = t.hint(&m, 0, "black");
    assert_eq!(t.rig.receive(&answer)["code"], "not_applicable");
}

#[test]
fn a_hint_can_be_cancelled_by_its_owner_only() {
    let t = Table::new();
    let m = t.rig.local(relaxed(), minutes(5, 0));
    t.rig
        .host()
        .set_seats(&m, "guest", Some(Seats::BOTH))
        .unwrap();
    let (message, answer) = t.hint(&m, 0, "white");
    let search = t.search();
    assert_eq!(t.cancel("guest", &m, &message)["code"], "not_found");
    assert_eq!(t.cancel("stranger", &m, &message)["code"], "not_found");
    assert!(!search.stop.cancelled());

    assert_eq!(t.cancel(ME, &m, &message)["status"], "cancelled");
    let original = answer.try_recv().expect("answered before the cancel");
    assert_eq!(original["code"], "cancelled");
    search.wait_for_stop();
    assert_eq!(t.cancel(ME, &m, &message)["status"], "cancelled");
    assert_eq!(t.rig.call(ME, &message), original);
    t.no_search();
    assert_eq!(rev(&t.rig.snapshot(&m)), 0);
}

#[test]
fn a_new_revision_ends_the_hint() {
    let t = Table::new();
    t.stubborn.store(true, Ordering::Relaxed);
    let m = t.rig.local(relaxed(), minutes(5, 0));
    let other = t.rig.local(relaxed(), Value::Null);
    let (message, answer) = t.hint(&m, 0, "white");
    let search = t.search();
    t.rig.play(&other, "e2e4");
    assert!(answer.try_recv().is_err());
    let s = t.rig.play(&m, "e2e4");
    let ended = answer.try_recv().unwrap();
    assert_eq!(
        (&ended["code"], &ended["current_rev"]),
        (&json!("stale_revision"), &json!(1))
    );
    search.wait_for_stop();
    search.best("d2d4");
    std::thread::sleep(Duration::from_millis(50));
    t.rig.unchanged(&m, &s);
    assert!(answer.try_recv().is_err());
    assert_eq!(t.cancel(ME, &m, &message)["status"], "already_finished");

    // So do a lost seat, a deleted match and a closing Host.
    let (_, answer) = t.hint(&m, 1, "black");
    t.rig
        .host()
        .set_seats(&m, ME, Some(Seats::default()))
        .unwrap();
    assert_eq!(t.rig.receive(&answer)["code"], "forbidden");
    t.rig.host().set_seats(&m, ME, Some(Seats::BOTH)).unwrap();
    let (_, answer) = t.hint(&m, 1, "black");
    t.rig.host().delete_match(&m).unwrap();
    assert_eq!(t.rig.receive(&answer)["code"], "not_found");
    let (_, answer) = t.hint(&other, 1, "black");
    let Table { rig, started, .. } = t;
    drop(rig);
    let last = answer.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(last["code"], "unavailable");
    drop(started);
}

#[test]
fn hints_are_limited() {
    let t = Table::new();
    t.stubborn.store(true, Ordering::Relaxed);
    let matches: Vec<String> = (0..5)
        .map(|_| t.rig.local(relaxed(), Value::Null))
        .collect();
    let running: Vec<_> = matches[..4].iter().map(|m| t.hint(m, 0, "white")).collect();
    let searches: Vec<Search> = running.iter().map(|_| t.search()).collect();
    let busy = |m: &str| {
        let (_, answer) = t.hint(m, 0, "white");
        assert_eq!(t.rig.receive(&answer)["code"], "busy");
    };
    busy(&matches[0]);
    busy(&matches[4]);
    // A search that ignores its cancel still counts until it really ends.
    t.cancel(ME, &matches[0], &running[0].0);
    busy(&matches[4]);
    searches[0].answer.send(Answer::Nothing).unwrap();
    wait(|| {
        let (message, answer) = t.hint(&matches[4], 0, "white");
        // Kept until after the cancel: dropping it would end the search.
        let search = t.started.recv_timeout(Duration::from_millis(100));
        if search.is_ok() {
            t.cancel(ME, &matches[4], &message);
        }
        search.is_ok() && t.rig.receive(&answer)["code"] == "cancelled"
    });
}

/// Loading a file that knows more of a match ends what was being searched for
/// it here, and the machine goes on from where the match stands now.
#[test]
fn a_match_that_is_continued_gets_a_new_search() {
    let (here, there) = (Table::new(), Table::new());
    let m = here
        .rig
        .create(machine("white", "hard"), relaxed(), minutes(5, 0));
    here.rig.play(&m, "e2e4");
    let asked = here.search();
    let early = here.rig.host().save(ME).unwrap().text;
    let (_, hint) = {
        asked.best("e7e5");
        here.reach(&m, 2);
        here.rig.play(&m, "g1f3");
        here.search().best("b8c6");
        here.reach(&m, 4);
        here.hint(&m, 4, "white")
    };
    let late = here.rig.host().save(ME).unwrap().text;
    drop(here.search());

    let loaded = there.rig.host().load(ME, early.clone()).unwrap();
    assert_eq!(loaded.matches.added, [m.as_str()]);
    there.no_search();
    there.rig.snapshot(&m);
    let old = there.search();
    let loaded = there.rig.host().load(ME, late).unwrap();
    assert_eq!(loaded.matches.continued, [m.as_str()]);
    old.wait_for_stop();
    let s = there.reach(&m, 4);
    assert_eq!(s["side_to_move"], "white");
    there.rig.play(&m, "f1b5");
    let next = there.search();
    assert_eq!(next.moves, "e2e4 e7e5 g1f3 b8c6 f1b5");
    next.best("a7a6");
    there.reach(&m, 6);
    drop(hint);

    // The same for a hint: whoever asked learns that the match went on.
    let (_, waiting) = there.hint(&m, 6, "white");
    let search = there.search();
    let ahead = Table::new();
    let text = there.rig.host().save(ME).unwrap().text;
    ahead.rig.host().load(ME, text).unwrap();
    ahead.rig.play(&m, "b5c6");
    let text = ahead.rig.host().save(ME).unwrap().text;
    there.rig.host().load(ME, text).unwrap();
    search.wait_for_stop();
    let answer = there.rig.receive(&waiting);
    assert_eq!(answer["code"], "stale_revision");
    assert_eq!(answer["current_rev"], 7);
}
