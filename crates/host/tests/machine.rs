//! The real Host with the real engine, driven through the wire: A1-01, A1-04,
//! A1-05, A1-08, A1-10 and A1-13 for matches against the machine.
mod common;

use std::{
    num::NonZeroU64,
    sync::{mpsc::Receiver, Arc},
    time::{Duration, Instant},
};

use common::*;
use serde_json::{json, Value};
use tk_host::TkEngines;
use tk_search_api::Budget;

const LEVELS: [&str; 5] = ["easy", "medium", "hard", "auto", "sovereign"];

fn nodes(count: u64) -> Rig {
    with(Budget::Nodes(NonZeroU64::new(count).unwrap()))
}

/// Real time, although the clocks of the matches stand still.
fn millis(ms: u64) -> Rig {
    with(Budget::Millis(NonZeroU64::new(ms).unwrap()))
}

fn with(budget: Budget) -> Rig {
    Rig::with(Some(Arc::new(TkEngines::with_budget(budget))))
}

/// The match once the machine has nothing to do in it any more.
fn settled(rig: &Rig, m: &str, human: &str) -> Value {
    let started = Instant::now();
    loop {
        let s = rig.snapshot(m);
        if s["outcome"].is_object() || s["side_to_move"] == human && s["draw_offer"].is_null() {
            return s;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{s}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn plies(s: &Value) -> usize {
    s["history"].as_array().unwrap().len()
}

fn any_move(s: &Value, dice: &mut Dice) -> String {
    let moves = s["legal_moves"].as_array().unwrap();
    moves[dice.roll(moves.len())].as_str().unwrap().to_owned()
}

/// What the database holds of the machine's moves: revision and strength.
fn strengths(rig: Rig, m: &str) -> Vec<(u64, i64)> {
    // The file is free only when the Host is closed.
    let path = rig.folder.db();
    let folder = rig.close();
    let db = rusqlite::Connection::open(path).unwrap();
    let mut rows = db
        .prepare(
            "SELECT rev, json_extract(body, '$.strength') FROM events
             WHERE match_id = ?1 AND json_extract(body, '$.type') = 'machine_move' ORDER BY rev",
        )
        .unwrap();
    let found = rows
        .query_map([m], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(rows);
    drop(db);
    drop(folder);
    found
}

/// Two colours and five levels. The Host judges every move of the machine by the
/// rules again, so a revision for each is proof that all of them were legal.
#[test]
fn a_whole_game_at_every_level_with_either_colour() {
    std::thread::scope(|scope| {
        for (index, level) in LEVELS.iter().enumerate() {
            for (human, first) in [("white", 1), ("black", 0)] {
                scope.spawn(move || {
                    let rig = nodes(20_000);
                    let m = rig.create(machine(human, level), relaxed(), minutes(5, 3));
                    let mut dice = Dice(index as u64 + 77);
                    let mut s = settled(&rig, &m, human);
                    while s["outcome"].is_null() && plies(&s) < 120 {
                        let before = plies(&s);
                        let answer =
                            rig.command(&m, rev(&s), human, play(&any_move(&s, &mut dice)));
                        assert_eq!(answer["type"], "receipt", "{answer}");
                        s = settled(&rig, &m, human);
                        assert_eq!(rev(&s) as usize, plies(&s), "one revision for each move");
                        assert!(plies(&s) == before + 2 || s["outcome"].is_object());
                    }
                    let moves = strengths(rig, &m);
                    let of_machine = (plies(&s) + 1 - first) / 2;
                    assert_eq!(moves.len(), of_machine);
                    let changes = moves.windows(2).any(|pair| pair[0].1 != pair[1].1);
                    // Auto needs a few moves to see how somebody plays.
                    if *level != "auto" || moves.len() > 10 {
                        assert_eq!(changes, *level == "auto", "{level}: {moves:?}");
                    }
                    assert_eq!(moves[0].1 == 2_570, *level == "sovereign", "{moves:?}");
                });
            }
        }
    });
}

#[test]
fn a_restart_goes_on_with_the_same_match() {
    let mut rig = nodes(3_000);
    let m = rig.create(machine("black", "auto"), relaxed(), minutes(5, 0));
    let mut dice = Dice(5);
    let mut s = settled(&rig, &m, "black");
    for turn in 1..=8 {
        // Closed at some point of the machine's turn, or right after it.
        let answer = rig.command(&m, rev(&s), "black", play(&any_move(&s, &mut dice)));
        assert_eq!(answer["type"], "receipt", "{answer}");
        std::thread::sleep(Duration::from_micros(turn * 300));
        rig.restart();
        s = settled(&rig, &m, "black");
        if s["outcome"].is_object() {
            break;
        }
        assert_eq!(plies(&s) as u64, 2 * turn + 1);
        assert_eq!(rev(&s), 2 * turn + 1);
    }
    let moves = strengths(rig, &m);
    // Auto moves by at most 30 points for each move of the player, restart or not.
    assert!(
        moves
            .windows(2)
            .all(|pair| (pair[0].1 - pair[1].1).abs() <= 31),
        "{moves:?}"
    );
}

#[test]
fn an_undo_stops_the_search_and_the_next_one_follows() {
    let rig = millis(3_000);
    let m = rig.create(machine("white", "sovereign"), relaxed(), Value::Null);
    let started = Instant::now();
    for uci in ["e2e4", "d2d4", "c2c4"] {
        rig.act(&m, "white", play(uci));
        std::thread::sleep(Duration::from_millis(30));
        let s = rig.act(&m, "white", simple("undo"))["snapshot"].clone();
        assert_eq!((plies(&s), &s["side_to_move"]), (0, &json!("white")));
    }
    // Pausing stops it as well.
    rig.act(&m, "white", play("g1f3"));
    rig.act(&m, "white", simple("pause"));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(plies(&rig.snapshot(&m)), 1);
    rig.act(&m, "white", simple("resume"));
    let s = settled(&rig, &m, "white");
    assert_eq!((plies(&s), rev(&s)), (2, 10));
    assert_eq!(s["history"][0]["uci"], "g1f3");
    // One full search and what a slow disk takes. Had the four others gone on, it
    // would have waited for them.
    let took = started.elapsed();
    assert!(took < Duration::from_millis(12_000), "{took:?}");
    // Nothing of the cancelled searches comes in later.
    std::thread::sleep(Duration::from_millis(100));
    rig.unchanged(&m, &s);
}

#[test]
fn it_declines_draws_and_ends_games() {
    let rig = nodes(20_000);
    let m = rig.create(machine("white", "sovereign"), relaxed(), minutes(5, 0));
    rig.act(&m, "white", play("f2f3"));
    let s = settled(&rig, &m, "white");
    let offer = rig.command(&m, rev(&s), "white", simple("offer_draw"));
    assert_eq!(offer["snapshot"]["draw_offer"], "white");
    let s = settled(&rig, &m, "white");
    assert!(s["outcome"].is_null() && plies(&s) == 2);
    // Somebody who moves at random gets mated.
    let mut s = s;
    let mut dice = Dice(11);
    while s["outcome"].is_null() {
        assert!(plies(&s) < 150, "{s}");
        rig.act(&m, "white", play(&any_move(&s, &mut dice)));
        s = settled(&rig, &m, "white");
    }
    let end = json!({"type": "win", "winner": "black", "reason": "checkmate"});
    assert_eq!(s["outcome"], end);
}

fn hint(rig: &Rig, m: &str, side: &str) -> (Value, Receiver<Value>) {
    let expected = rev(&rig.snapshot(m));
    let message = rig
        .message(json!({"type": "hint", "match_id": m, "expected_rev": expected, "as_side": side}));
    let answer = rig.send(ME, &message);
    (message, answer)
}

#[test]
fn hints_are_the_best_move_at_any_level() {
    let rig = nodes(20_000);
    let m = rig.local(relaxed(), minutes(5, 0));
    let before = rig.play(&m, "f2f3 e7e5 g2g4");
    let answer = rig.receive(&hint(&rig, &m, "black").1);
    assert_eq!(
        (&answer["uci"], &answer["rev"]),
        (&json!("d8h4"), &json!(3))
    );
    rig.unchanged(&m, &before);

    // Against the weakest machine as well, a hint is not played down.
    let m = rig.create(machine("white", "easy"), relaxed(), Value::Null);
    let first = rig.receive(&hint(&rig, &m, "white").1);
    let again = rig.receive(&hint(&rig, &m, "white").1);
    assert_eq!(first["type"], "hint");
    assert_eq!(first["uci"], again["uci"], "nothing left of the one before");
}

#[test]
fn a_cancelled_hint_frees_its_place() {
    let rig = millis(60_000);
    let m = rig.local(relaxed(), minutes(5, 0));
    // More than may run at once, so each must really have ended.
    for _ in 0..12 {
        let started = Instant::now();
        let (message, answer) = loop {
            let (message, answer) = hint(&rig, &m, "white");
            // Once this is answered, so is a hint that was turned down.
            rig.snapshot(&m);
            match answer.try_recv() {
                Ok(busy) => assert_eq!(busy["code"], "busy", "{busy}"),
                Err(_) => break (message, answer),
            }
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        };
        let target = &message["request_id"];
        let cancel = json!({"type": "cancel_hint", "match_id": m, "target_request_id": target});
        assert_eq!(rig.ask(ME, cancel)["status"], "cancelled");
        assert_eq!(rig.receive(&answer)["code"], "cancelled");
    }
}
