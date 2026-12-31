//! `contracts/v1/host-acceptance.md` against the real Host, without an engine.
//! Rows that need a machine opponent are in `engine_seam.rs`; that file does
//! not count as their acceptance.
mod common;

use std::sync::Arc;

use common::*;
use serde_json::{json, Value};
use tk_host::Seats;
use tk_protocol::Side;

const PENALTY: u64 = 120_000;

#[test]
fn a1_01_create_is_idempotent_and_starts_from_the_standard_board() {
    let mut rig = Rig::new();
    let mut message = rig.message(create(json!({"type": "local"}), relaxed(), minutes(5, 3)));
    let first = rig.call(ME, &message);
    let s = &first["snapshot"];
    assert_eq!(s["fen"], tk_protocol::START_FEN);
    assert_eq!(s["initial_fen"], tk_protocol::START_FEN);
    assert_eq!(s["legal_moves"].as_array().unwrap().len(), 20);
    assert_eq!(s["controlled_sides"], json!(["white", "black"]));
    assert_eq!(s["clock"]["running"], "white");
    rig.play(&id(&first), "e2e4");
    rig.time.pass(1000);
    assert_eq!(rig.call(ME, &message), first);
    rig.restart();
    assert_eq!(rig.call(ME, &message), first);

    message["settings"]["time_control"]["initial_ms"] = json!(1);
    assert_eq!(rig.call(ME, &message)["code"], "request_conflict");
    // The ID belongs to its sender.
    let other = rig.call("someone", &message);
    assert_eq!(other["type"], "receipt");
    assert_ne!(id(&other), id(&first));
}

#[test]
fn a1_01_a_machine_game_without_an_engine_is_unavailable() {
    let rig = Rig::new();
    for level in ["easy", "medium", "hard", "auto", "sovereign"] {
        for human in ["white", "black"] {
            let answer = rig.ask(ME, create(machine(human, level), relaxed(), Value::Null));
            assert_eq!(answer["code"], "unavailable");
        }
    }
}

#[test]
fn a1_02_seats_are_checked_by_actor() {
    let rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 0));
    rig.refused(&m, "black", play("e7e5"), "illegal_move");
    let before = rig.snapshot(&m);

    // To a stranger the match does not exist, whatever is asked.
    let stranger = |body: Value| {
        let answer = rig.ask("stranger", body);
        assert_eq!(answer["code"], "not_found", "{answer}");
        assert_eq!(answer["current_rev"], Value::Null);
    };
    for expected in [0, 7] {
        stranger(command_body(&m, expected, "white", play("e2e4")));
        stranger(json!({"type": "review", "match_id": m, "expected_rev": expected, "ply": 0}));
        stranger(json!({"type": "export_pgn", "match_id": m, "expected_rev": expected}));
        stranger(
            json!({"type": "hint", "match_id": m, "expected_rev": expected, "as_side": "white"}),
        );
    }
    stranger(json!({"type": "get_snapshot", "match_id": m}));
    stranger(json!({"type": "cancel_hint", "match_id": m, "target_request_id": "x"}));

    // An observer sees everything and commands nothing.
    let host = rig.host();
    assert!(host
        .set_seats(&m, "observer", Some(Seats::default()))
        .unwrap());
    let seen = rig.ask("observer", json!({"type": "get_snapshot", "match_id": m}));
    assert_eq!(seen["snapshot"]["controlled_sides"], json!([]));
    for command in [
        play("e2e4"),
        simple("resign"),
        simple("undo"),
        simple("pause"),
    ] {
        let answer = rig.ask("observer", command_body(&m, 0, "white", command));
        assert_eq!(answer["code"], "forbidden");
    }
    rig.unchanged(&m, &before);

    // Someone with one seat moves that seat only, and cannot take back or
    // stop the clock over the other player's head.
    host.set_seats(&m, "guest", Some(Seats::only(Side::White)))
        .unwrap();
    let answer = rig.ask("guest", command_body(&m, 0, "black", simple("resign")));
    assert_eq!(answer["code"], "forbidden");
    let answer = rig.ask("guest", command_body(&m, 0, "white", simple("pause")));
    assert_eq!(answer["code"], "forbidden");
    let answer = rig.ask("guest", command_body(&m, 0, "white", play("e2e4")));
    assert_eq!(answer["snapshot"]["controlled_sides"], json!(["white"]));
}

#[test]
fn a1_03_a_lost_receipt_is_repeated_exactly() {
    let mut rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 3));
    rig.time.pass(1234);
    let message = rig.message(command_body(&m, 0, "white", play("e2e4")));
    let first = rig.call(ME, &message);
    assert_eq!(first["snapshot"]["rev"], 1);
    assert_eq!(left(&first["snapshot"]), (300_000 - 1234 + 3000, 300_000));
    assert_eq!(first["claim_result"], Value::Null);
    rig.time.pass(500);
    assert_eq!(rig.call(ME, &message), first);
    rig.play(&m, "e7e5 g1f3");
    assert_eq!(rig.call(ME, &message), first);
    rig.restart();
    assert_eq!(rig.call(ME, &message), first);
    assert_eq!(rig.snapshot(&m)["rev"], 3);

    for (field, value) in [
        ("command", play("d2d4")),
        ("expected_rev", json!(3)),
        ("as_side", json!("black")),
    ] {
        let mut other = message.clone();
        other[field] = value;
        let answer = rig.call(ME, &other);
        assert_eq!(answer["code"], "request_conflict");
        assert_eq!(answer["current_rev"], 3);
    }
    // Refused commands leave no receipt, so the ID can still be used.
    let mut retry = rig.message(command_body(&m, 3, "black", play("e5e4")));
    assert_eq!(rig.call(ME, &retry)["code"], "illegal_move");
    retry["command"] = play("b8c6");
    assert_eq!(rig.call(ME, &retry)["type"], "receipt");
}

#[test]
fn a1_04_of_competing_commands_one_commits() {
    let rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    for (rev, moves) in [["e2e4", "d2d4"], ["e7e5", "d7d5"]].into_iter().enumerate() {
        let side = ["white", "black"][rev];
        let answers: Vec<Value> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..16)
                .map(|i| {
                    let (rig, m) = (&rig, &m);
                    scope.spawn(move || rig.command(m, rev as u64, side, play(moves[i % 2])))
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let won = answers.iter().filter(|a| a["type"] == "receipt").count();
        assert_eq!(won, 1);
        for lost in answers.iter().filter(|a| a["type"] == "error") {
            assert_eq!(lost["code"], "stale_revision");
            assert_eq!(lost["current_rev"], rev as u64 + 1);
        }
    }
    let s = rig.snapshot(&m);
    assert_eq!(s["history"].as_array().unwrap().len(), 2);
    for body in [
        json!({"type": "review", "match_id": m, "expected_rev": 1, "ply": 0}),
        json!({"type": "export_pgn", "match_id": m, "expected_rev": 3}),
    ] {
        let answer = rig.ask(ME, body);
        assert_eq!(answer["code"], "stale_revision");
        assert_eq!(answer["current_rev"], 2);
    }
}

#[test]
fn a1_05_everything_survives_a_restart() {
    let mut rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 2));
    rig.time.pass(700);
    rig.play(&m, "e2e4 e7e5 g1f3");
    rig.act(&m, "white", simple("offer_draw"));
    rig.time.pass(900);
    let mut before = rig.snapshot(&m);
    // The answer to this one is lost with the old process.
    let message = rig.message(command_body(&m, rev(&before), "black", play("b8c6")));
    drop(rig.send(ME, &message));
    rig.restart();
    let receipt = rig.call(ME, &message);
    assert_eq!(receipt["snapshot"]["rev"], rev(&before) + 1);
    assert_eq!(receipt["snapshot"]["draw_offer"], Value::Null);
    before = rig.snapshot(&m);
    assert_eq!(before["history"], receipt["snapshot"]["history"]);
    assert_eq!(left(&before), left(&receipt["snapshot"]));

    // Time used since the last command is kept by a clean shutdown, a pause
    // stays a pause, and time without a Host does not count.
    rig.time.pass(1500);
    let used = left(&rig.snapshot(&m));
    rig.restart();
    assert_eq!(left(&rig.snapshot(&m)), used);
    rig.act(&m, "white", simple("pause"));
    rig.restart();
    rig.time.pass(60_000);
    let s = rig.snapshot(&m);
    assert_eq!((left(&s), &s["paused"]), (used, &json!(true)));
}

#[test]
fn a1_06_special_moves() {
    let rig = Rig::new();
    let start = |moves: &str| {
        let m = rig.local(plain(), Value::Null);
        let s = rig.play(&m, moves);
        (m, s)
    };
    for piece in ["q", "r", "b", "n"] {
        let (m, _) = start("a2a4 h7h5 a4a5 h5h4 a5a6 h4h3 a6b7 h3g2");
        rig.refused(&m, "white", play("b7a8"), "illegal_move");
        let s = rig.play(&m, &format!("b7a8{piece} g2h1{piece}"));
        let sans: Vec<&str> = s["history"].as_array().unwrap()[8..]
            .iter()
            .map(|r| r["san"].as_str().unwrap())
            .collect();
        let p = piece.to_uppercase();
        assert_eq!(sans, [format!("bxa8={p}"), format!("gxh1={p}")]);
    }

    let (m, s) = start("e2e4 e7e5 g1f3 g8f6 f1c4 f8c5 e1g1 e8g8");
    assert_eq!(s["history"][6]["san"], "O-O");
    assert_eq!(
        s["fen"],
        "rnbq1rk1/pppp1ppp/5n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQ1RK1 w - - 6 5"
    );
    let pgn = rig.ask(
        ME,
        json!({"type": "export_pgn", "match_id": m, "expected_rev": 8}),
    );
    assert!(pgn["pgn"].as_str().unwrap().contains("4. O-O O-O *"));

    // The square is always written, but only a real capture tells positions
    // apart: here nobody can take, so the third visit counts from move one.
    let (m, s) = start("e2e4");
    assert!(s["fen"].as_str().unwrap().contains(" e3 "));
    let s = rig.play(&m, "b8c6 g1f3 c6b8 f3g1 b8c6 g1f3 c6b8 f3g1");
    assert_eq!(s["claimable_draws"], json!(["threefold"]));
    // Here it can, so the first visit was a different position.
    let (m, s) = start("e2e4 a7a6 e4e5 d7d5");
    assert!(s["fen"].as_str().unwrap().contains(" d6 "));
    assert!(s["legal_moves"]
        .as_array()
        .unwrap()
        .contains(&json!("e5d6")));
    let s = rig.play(&m, "g1f3 b8c6 f3g1 c6b8 g1f3 b8c6 f3g1 c6b8");
    assert_eq!(s["claimable_draws"], json!([]));
    let (_, s) = start("e2e4 a7a6 e4e5 d7d5 e5d6");
    assert_eq!(s["history"][4]["san"], "exd6");
}

const TWICE: &str = "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1";

#[test]
fn a1_07_correct_claims() {
    for policy in [plain(), fide()] {
        for time in [minutes(5, 0), Value::Null] {
            let rig = Rig::new();
            // On the board.
            let m = rig.local(policy.clone(), time.clone());
            let s = rig.play(&m, &format!("{TWICE} f6g8"));
            assert_eq!(s["claimable_draws"], json!(["threefold"]));
            let message = rig.message(command_body(&m, rev(&s), "white", claim("threefold", None)));
            let done = rig.call(ME, &message);
            assert_eq!(done["claim_result"], "accepted");
            let end = json!({"type": "draw", "reason": "threefold_claim"});
            assert_eq!(done["snapshot"]["outcome"], end);
            assert_eq!(rig.call(ME, &message), done);
            // By announcing a move, which is then not played.
            let m = rig.local(policy.clone(), time.clone());
            let s = rig.play(&m, TWICE);
            assert_eq!(
                s["claimable_intended_draws"],
                json!([{"uci": "f6g8", "reason": "threefold"}])
            );
            let done = rig.act(&m, "black", claim("threefold", Some("f6g8")));
            assert_eq!(done["claim_result"], "accepted");
            assert_eq!(done["snapshot"]["history"].as_array().unwrap().len(), 7);
        }
    }
}

#[test]
fn a1_07_a_wrong_casual_claim_changes_nothing() {
    let rig = Rig::new();
    for time in [minutes(5, 0), Value::Null] {
        let m = rig.local(plain(), time);
        rig.play(&m, "e2e4 e7e5");
        rig.refused(&m, "white", claim("threefold", None), "invalid_claim");
        rig.refused(
            &m,
            "white",
            claim("fifty_move", Some("g1f3")),
            "invalid_claim",
        );
        rig.refused(
            &m,
            "white",
            claim("threefold", Some("g1g3")),
            "illegal_move",
        );
        rig.refused(&m, "black", claim("threefold", None), "not_applicable");
    }
}

#[test]
fn a1_07_a_wrong_fide_claim_costs_time_and_binds_the_move() {
    let mut rig = Rig::new();
    let m = rig.local(fide(), minutes(5, 3));
    rig.play(&m, "e2e4 e7e5 g1f3");
    rig.act(&m, "white", simple("offer_draw"));
    let before = rig.snapshot(&m);
    rig.refused(
        &m,
        "black",
        claim("threefold", Some("b8b6")),
        "illegal_move",
    );
    rig.time.pass(2000);

    // With a move: penalty, move, increment and the claimant's own offer.
    let message = rig.message(command_body(
        &m,
        rev(&before),
        "black",
        claim("threefold", Some("b8c6")),
    ));
    let done = rig.call(ME, &message);
    let s = &done["snapshot"];
    assert_eq!(done["claim_result"], "rejected");
    assert_eq!(s["rev"], rev(&before) + 1);
    let (white, black) = left(&before);
    assert_eq!(left(s), (white + PENALTY, black - 2000 + 3000));
    assert_eq!(s["history"][3]["uci"], "b8c6");
    assert_eq!(
        (&s["draw_offer"], &s["clock"]["running"]),
        (&json!("black"), &json!("white"))
    );
    assert_eq!(rig.call(ME, &message), done);
    rig.restart();
    assert_eq!(rig.call(ME, &message), done);
    assert_eq!(left(&rig.snapshot(&m)), left(s));

    // Without a move: the same turn goes on, and it replaces the open offer.
    let done = rig.act(&m, "white", claim("fifty_move", None));
    let after = &done["snapshot"];
    assert_eq!(done["claim_result"], "rejected");
    assert_eq!(left(after), (white + PENALTY, black + 1000 + PENALTY));
    assert_eq!(after["draw_offer"], "white");
    assert_eq!(after["side_to_move"], "white");
    assert_eq!(after["history"], s["history"]);

    // Too early for an offer, and untimed: still a revision.
    let m = rig.local(fide(), Value::Null);
    let done = rig.act(&m, "white", claim("threefold", None));
    assert_eq!(done["claim_result"], "rejected");
    assert_eq!(done["snapshot"]["rev"], 1);
    assert_eq!(done["snapshot"]["draw_offer"], Value::Null);
    let done = rig.act(&m, "white", claim("threefold", Some("e2e4")));
    assert_eq!(done["snapshot"]["draw_offer"], Value::Null);
    // This move is the second one, so now both have moved.
    let done = rig.act(&m, "black", claim("threefold", Some("e7e5")));
    assert_eq!(done["snapshot"]["draw_offer"], "black");
}

#[test]
fn a1_07_a_binding_move_can_end_the_game() {
    let rig = Rig::new();
    let m = rig.local(fide(), minutes(5, 3));
    rig.play(&m, "f2f3 e7e5 g2g4");
    rig.act(&m, "white", simple("offer_draw"));
    let done = rig.act(&m, "black", claim("threefold", Some("d8h4")));
    let s = &done["snapshot"];
    assert_eq!(done["claim_result"], "rejected");
    let mate = json!({"type": "win", "winner": "black", "reason": "checkmate"});
    assert_eq!(s["outcome"], mate);
    assert_eq!(
        (&s["draw_offer"], &s["clock"]["running"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn a1_07_fifty_and_seventy_five_moves() {
    let rig = Rig::new();
    let m = rig.local(plain(), Value::Null);
    let s = rig.play(&m, &quiet_game(99));
    assert_eq!(s["claimable_draws"], json!(["threefold"]));
    let quiet = json!({"uci": "h6f5", "reason": "fifty_move"});
    let intended = s["claimable_intended_draws"].as_array().unwrap();
    assert!(intended.contains(&quiet));
    assert!(!intended.iter().any(|c| c["uci"] == "d7d6"));
    rig.refused(&m, "black", claim("fifty_move", None), "invalid_claim");
    rig.refused(
        &m,
        "black",
        claim("fifty_move", Some("d7d6")),
        "invalid_claim",
    );

    let m = rig.local(plain(), Value::Null);
    let s = rig.play(&m, &quiet_game(100));
    assert!(s["claimable_draws"]
        .as_array()
        .unwrap()
        .contains(&json!("fifty_move")));
    let done = rig.act(&m, "white", claim("fifty_move", None));
    assert_eq!(done["snapshot"]["outcome"]["reason"], "fifty_move_claim");

    let m = rig.local(plain(), Value::Null);
    let s = rig.play(&m, &quiet_game(150));
    let end = json!({"type": "draw", "reason": "seventy_five_move_rule"});
    assert_eq!(s["outcome"], end);
    // Mate with the very same move number wins instead.
    let m = rig.local(plain(), Value::Null);
    let s = rig.play(&m, &format!("{} d8h4", quiet_game(149)));
    let mate = json!({"type": "win", "winner": "black", "reason": "checkmate"});
    assert_eq!(s["outcome"], mate);

    let m = rig.local(plain(), Value::Null);
    let round = "g1f3 g8f6 f3g1 f6g8 ";
    let s = rig.play(&m, &round.repeat(4));
    let end = json!({"type": "draw", "reason": "fivefold_repetition"});
    assert_eq!(s["outcome"], end);
}

#[test]
fn a1_08_resignation_and_draw_offers() {
    let rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    // One may resign out of turn.
    let s = rig.act(&m, "black", simple("resign"))["snapshot"].clone();
    let end = json!({"type": "win", "winner": "white", "reason": "resignation"});
    assert_eq!(
        (&s["outcome"], &s["clock"]["running"]),
        (&end, &Value::Null)
    );
    for command in [
        play("e2e4"),
        simple("offer_draw"),
        simple("resign"),
        claim("threefold", None),
    ] {
        rig.refused(&m, "white", command, "finished");
    }

    let m = rig.local(plain(), minutes(5, 0));
    let answer = |accept: bool| json!({"type": "answer_draw", "accept": accept});
    for moves in ["", "e2e4"] {
        rig.play(&m, moves);
        rig.refused(&m, "white", simple("offer_draw"), "not_applicable");
        rig.refused(&m, "black", answer(true), "not_applicable");
    }
    rig.play(&m, "e7e5");
    let s = rig.act(&m, "white", simple("offer_draw"))["snapshot"].clone();
    assert_eq!(s["draw_offer"], "white");
    rig.refused(&m, "white", answer(true), "not_applicable");
    rig.refused(&m, "black", simple("offer_draw"), "not_applicable");
    // It outlives the offerer's move, and ends with the opponent's.
    assert_eq!(rig.play(&m, "g1f3")["draw_offer"], "white");
    assert_eq!(rig.play(&m, "b8c6")["draw_offer"], Value::Null);
    rig.act(&m, "black", simple("offer_draw"));
    let s = rig.act(&m, "white", answer(false))["snapshot"].clone();
    assert_eq!(
        (&s["draw_offer"], &s["outcome"]),
        (&Value::Null, &Value::Null)
    );
    rig.act(&m, "black", simple("offer_draw"));
    let s = rig.act(&m, "white", answer(true))["snapshot"].clone();
    assert_eq!(s["outcome"], json!({"type": "draw", "reason": "agreement"}));

    // Resigning against someone who cannot mate is a draw.
    let m = rig.local(plain(), Value::Null);
    rig.play(&m, &text(&game_with_bare(Side::White)));
    let s = rig.act(&m, "black", simple("resign"))["snapshot"].clone();
    assert_eq!(
        s["outcome"],
        json!({"type": "draw", "reason": "resignation"})
    );
}

#[test]
fn a1_09_the_host_clock_decides() {
    let rig = Rig::new();
    let m = rig.local(plain(), json!({"initial_ms": 1000, "increment_ms": 50}));
    rig.time.pass(999);
    let s = rig.play(&m, "e2e4");
    assert_eq!(left(&s), (51, 1000));
    // At zero the flag has fallen, and it falls before the late move is read.
    rig.time.pass(1000);
    let late = rig.command(&m, 1, "black", play("e7e5"));
    assert_eq!(
        (&late["code"], &late["current_rev"]),
        (&json!("stale_revision"), &json!(2))
    );
    let s = rig.snapshot(&m);
    assert_eq!(
        s["outcome"],
        json!({"type": "win", "winner": "white", "reason": "timeout"})
    );
    assert_eq!(left(&s), (51, 0));
    rig.time.pass(5000);
    rig.unchanged(&m, &s);

    // Many reads in between must not hold the clock back.
    let m = rig.local(plain(), json!({"initial_ms": 1000, "increment_ms": 0}));
    for n in 1..1000 {
        rig.time.pass_micros(700);
        assert_eq!(left(&rig.snapshot(&m)).0, 1000 - n * 7 / 10);
    }

    let m = rig.local(plain(), Value::Null);
    rig.time.pass(1 << 50);
    assert_eq!(rig.play(&m, "e2e4")["clock"], Value::Null);
}

#[test]
fn a1_09_a_flag_against_someone_who_cannot_mate_is_a_draw() {
    let rig = Rig::new();
    for bare in [Side::White, Side::Black] {
        let m = rig.local(plain(), minutes(5, 0));
        let s = rig.play(&m, &text(&game_with_bare(bare)));
        let mover_is_bare = (s["side_to_move"] == "white") == (bare == Side::White);
        rig.time.pass(300_000);
        let s = rig.snapshot(&m);
        let expected = if mover_is_bare {
            "timeout"
        } else {
            "timeout_no_possible_mate"
        };
        assert_eq!(s["outcome"]["reason"], expected);
        assert_eq!(s["rev"], s["history"].as_array().unwrap().len() as u64 + 1);
    }
}

#[test]
fn a1_10_undo() {
    let mut rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 2));
    rig.refused(&m, "white", simple("undo"), "not_applicable");
    rig.time.pass(1000);
    let first = rig.play(&m, "e2e4");
    rig.time.pass(3000);
    rig.play(&m, "e7e5");
    rig.act(&m, "black", simple("offer_draw"));
    rig.time.pass(4000);
    // Back to Black's turn as it began, whatever has been used since.
    let done = rig.act(&m, "white", simple("undo"));
    let s = &done["snapshot"];
    assert_eq!(s["rev"], 4);
    assert_eq!(
        (&s["fen"], &s["history"]),
        (&first["fen"], &first["history"])
    );
    assert_eq!(left(s), left(&first));
    assert_eq!(
        (&s["clock"]["running"], &s["draw_offer"]),
        (&json!("black"), &Value::Null)
    );
    // The other branch is gone, also after a restart.
    let s = rig.play(&m, "c7c5");
    assert_eq!(s["history"][1]["san"], "c5");
    rig.restart();
    rig.act(&m, "white", simple("undo"));
    let s = rig.act(&m, "white", simple("undo"))["snapshot"].clone();
    assert_eq!(
        (s["fen"].as_str().unwrap(), left(&s)),
        (tk_protocol::START_FEN, (300_000, 300_000))
    );
    rig.act(&m, "white", simple("resign"));
    rig.refused(&m, "white", simple("undo"), "finished");
}

#[test]
fn a1_10_pause() {
    let rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 0));
    rig.refused(&m, "white", simple("resume"), "not_applicable");
    rig.play(&m, TWICE);
    rig.time.pass(1000);
    // Either seat of the one owner may stop both clocks.
    let s = rig.act(&m, "white", simple("pause"))["snapshot"].clone();
    assert_eq!(
        (&s["paused"], &s["clock"]["running"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(s["claimable_intended_draws"], json!([]));
    assert!(!s["legal_moves"].as_array().unwrap().is_empty());
    rig.time.pass(600_000);
    for command in [
        play("f6g8"),
        claim("threefold", Some("f6g8")),
        simple("pause"),
    ] {
        rig.refused(&m, "black", command, "not_applicable");
    }
    let hint = json!({"type": "hint", "match_id": m, "expected_rev": 8, "as_side": "black"});
    assert_eq!(rig.ask(ME, hint)["code"], "not_applicable");
    let after = rig.act(&m, "black", simple("resume"))["snapshot"].clone();
    assert_eq!(
        (left(&after), &after["clock"]["running"]),
        (left(&s), &json!("black"))
    );
    rig.time.pass(100);
    assert_eq!(left(&rig.snapshot(&m)).1, left(&s).1 - 100);

    // Taking back while paused keeps the pause; resigning ends it.
    rig.act(&m, "white", simple("pause"));
    let s = rig.act(&m, "white", simple("undo"))["snapshot"].clone();
    assert_eq!(
        (&s["paused"], &s["clock"]["running"]),
        (&json!(true), &Value::Null)
    );
    let s = rig.act(&m, "white", simple("resign"))["snapshot"].clone();
    assert_eq!(s["paused"], json!(false));
}

#[test]
fn a1_11_what_the_policy_forbids() {
    let rig = Rig::new();
    for policy in [fide(), plain()] {
        let m = rig.local(policy, minutes(5, 0));
        rig.play(&m, "e2e4 e7e5");
        for command in ["undo", "pause", "resume"] {
            rig.refused(&m, "white", simple(command), "forbidden");
        }
        let hint = json!({"type": "hint", "match_id": m, "expected_rev": 2, "as_side": "white"});
        assert_eq!(rig.ask(ME, hint)["code"], "forbidden");
    }
}

#[test]
fn a1_12_review_only_reads() {
    let mut rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    let now = rig.play(&m, "e2e4 e7e5 g1f3");
    let review = |rig: &Rig, ply: u64| {
        rig.ask(
            ME,
            json!({"type": "review", "match_id": m, "expected_rev": 3, "ply": ply}),
        )
    };
    for _ in 0..2 {
        assert_eq!(review(&rig, 0)["fen"], tk_protocol::START_FEN);
        for ply in 1..=3 {
            let fen = &now["history"][ply as usize - 1]["fen_after"];
            assert_eq!(&review(&rig, ply)["fen"], fen);
        }
        for ply in [4, (1 << 53) - 1] {
            assert_eq!(review(&rig, ply)["code"], "not_applicable");
        }
        rig.unchanged(&m, &now);
        rig.restart();
    }
}

#[test]
fn a1_13_hints_without_an_engine() {
    let rig = Rig::new();
    let m = rig.local(relaxed(), minutes(5, 0));
    let hint = |rev: u64, side: &str| {
        rig.ask(
            ME,
            json!({"type": "hint", "match_id": m, "expected_rev": rev, "as_side": side}),
        )
    };
    assert_eq!(hint(0, "white")["code"], "unavailable");
    assert_eq!(hint(0, "black")["code"], "not_applicable");
    assert_eq!(hint(1, "white")["code"], "stale_revision");
    let cancel = json!({"type": "cancel_hint", "match_id": m, "target_request_id": "nothing"});
    assert_eq!(rig.ask(ME, cancel)["code"], "not_found");
}

#[test]
fn a1_14_studies() {
    let mut rig = Rig::new();
    let pgn = "[Event \"Tập ♚\"]\n[Result \"1-0\"]\n\n1. e4 {hay} e5 (1... c5 2. Nf3) 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0";
    let import = |rig: &Rig, pgn: &str| rig.message(json!({"type": "import_pgn", "pgn": pgn}));
    let message = import(&rig, pgn);
    let study = rig.call(ME, &message);
    assert_eq!(study["type"], "imported_study");
    assert_eq!(study["variations_ignored"], true);
    assert_eq!(study["pgn_result"], "1-0");
    assert_eq!(study["history"].as_array().unwrap().len(), 7);
    assert_eq!(study["final_fen"], study["history"][6]["fen_after"]);
    rig.restart();
    assert_eq!(rig.call(ME, &message), study);
    let mut other = message.clone();
    other["pgn"] = json!("1. e4 *");
    assert_eq!(rig.call(ME, &other)["code"], "request_conflict");

    let get = json!({"type": "get_study", "study_id": study["study_id"]});
    let mut read = rig.ask(ME, get.clone());
    assert_eq!(read["type"], "study");
    read["type"] = study["type"].clone();
    read["request_id"] = study["request_id"].clone();
    assert_eq!(read, study);
    assert_eq!(rig.ask("someone", get.clone())["code"], "not_found");

    for bad in [
        "hello",
        "1. e5 *",
        "1. e4",
        "1. e4 *\n1. d4 *",
        "[Variant \"Chess960\"]\n\n*",
    ] {
        let message = import(&rig, bad);
        assert_eq!(rig.call(ME, &message)["code"], "invalid_pgn", "{bad}");
        // Nothing was stored under this ID.
        let mut good = message.clone();
        good["pgn"] = json!("1. e4 *");
        let study = rig.call(ME, &good);
        assert_eq!(study["variations_ignored"], false);
    }

    // A live game goes out and comes back the same.
    let m = rig.local(plain(), Value::Null);
    let s = rig.play(&m, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7");
    let out = rig.ask(
        ME,
        json!({"type": "export_pgn", "match_id": m, "expected_rev": 7}),
    );
    let back = rig.call(ME, &import(&rig, out["pgn"].as_str().unwrap()));
    assert_eq!(
        (&back["history"], &back["pgn_result"]),
        (&s["history"], &json!("1-0"))
    );

    let id = study["study_id"].as_str().unwrap();
    assert!(rig.host().delete_study(id).unwrap());
    assert!(!rig.host().delete_study(id).unwrap());
    assert_eq!(rig.ask(ME, get)["code"], "not_found");
}

#[test]
fn a1_15_receipts_need_the_right_to_see_them() {
    let mut rig = Rig::new();
    let create_message = rig.message(create(json!({"type": "local"}), relaxed(), minutes(5, 0)));
    let m = id(&rig.call(ME, &create_message));
    rig.host()
        .set_seats(&m, "guest", Some(Seats::only(Side::White)))
        .unwrap();
    let message = rig.message(command_body(&m, 0, "white", play("e2e4")));
    let receipt = rig.call("guest", &message);
    // The same ID from someone else is another request.
    assert_eq!(rig.call(ME, &message)["code"], "stale_revision");
    rig.restart();
    assert_eq!(rig.call("guest", &message), receipt);

    rig.host()
        .set_seats(&m, "guest", Some(Seats::default()))
        .unwrap();
    assert_eq!(rig.call("guest", &message)["code"], "forbidden");
    rig.host().set_seats(&m, "guest", None).unwrap();
    rig.restart();
    assert_eq!(rig.call("guest", &message)["code"], "not_found");
    rig.host().set_seats(&m, ME, None).unwrap();
    assert_eq!(rig.call(ME, &create_message)["code"], "forbidden");

    // Deleting ends everything about the match.
    rig.host().set_seats(&m, ME, Some(Seats::BOTH)).unwrap();
    assert!(rig.host().delete_match(&m).unwrap());
    assert!(!rig.host().delete_match(&m).unwrap());
    assert!(!rig.host().set_seats(&m, ME, Some(Seats::BOTH)).unwrap());
    let read = json!({"type": "get_snapshot", "match_id": m});
    assert_eq!(rig.ask(ME, read)["code"], "not_found");
    assert_ne!(id(&rig.call(ME, &create_message)), m);
}

#[test]
fn a1_15_losing_one_seat_ends_the_receipts_that_showed_it() {
    let mut rig = Rig::new();
    let create_message = rig.message(create(json!({"type": "local"}), relaxed(), minutes(5, 0)));
    let created = rig.call(ME, &create_message);
    let m = id(&created);
    let white = rig.message(command_body(&m, 0, "white", play("e2e4")));
    let played = rig.call(ME, &white);
    assert_eq!(
        played["snapshot"]["controlled_sides"],
        json!(["white", "black"])
    );

    for seats in [Seats::only(Side::White), Seats::default()] {
        rig.host().set_seats(&m, ME, Some(seats)).unwrap();
        for _ in 0..2 {
            for old in [&create_message, &white] {
                let answer = rig.call(ME, old);
                assert_eq!(answer["code"], "forbidden", "{answer}");
                assert_eq!(answer["current_rev"], 1);
            }
            rig.restart();
        }
    }
    // A receipt that shows no more than the actor still holds is repeated.
    rig.host()
        .set_seats(&m, ME, Some(Seats::only(Side::Black)))
        .unwrap();
    let black = rig.message(command_body(&m, 1, "black", play("e7e5")));
    let reply = rig.call(ME, &black);
    assert_eq!(reply["snapshot"]["controlled_sides"], json!(["black"]));
    assert_eq!(rig.call(ME, &black), reply);
    rig.host().set_seats(&m, ME, Some(Seats::BOTH)).unwrap();
    assert_eq!(rig.call(ME, &black), reply);
    assert_eq!(rig.call(ME, &white), played);
    assert_eq!(rig.call(ME, &create_message), created);
}

/// Whatever the caller's own code does with an answer.
#[test]
fn a_reply_cannot_take_the_host_down() {
    let rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    let call = || {
        let message =
            json!({"version": 1, "type": "get_study", "request_id": "x", "study_id": "s"});
        tk_host::wire::decode(message.to_string().as_bytes()).unwrap()
    };
    rig.host()
        .submit(ME, call(), Box::new(|_| panic!("on purpose")));
    assert_eq!(rig.snapshot(&m)["rev"], 0);

    // The last reference to a Host may be dropped on its own thread.
    let folder = Folder::new();
    let host = Arc::new(tk_host::Host::open(&folder.db(), None).unwrap());
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let last = host.clone();
    host.submit(
        ME,
        call(),
        Box::new(move |_| {
            let _ = wait.recv();
            drop(last);
        }),
    );
    drop(host);
    go.send(()).unwrap();
    // It lets go of the file, so it has ended and not just stopped.
    let free = (0..400).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        tk_host::Host::open(&folder.db(), None).is_ok()
    });
    assert!(free);
}

/// However requests come in, only so many wait. The rest are told at once and
/// may come back unchanged. Taking a seat away still gets through.
#[test]
fn a_full_queue_is_busy() {
    let rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    let read =
        |id: &str| json!({"version": 1, "type": "get_study", "request_id": id, "study_id": "s"});
    let decode = |message: &Value| tk_host::wire::decode(message.to_string().as_bytes()).unwrap();
    // The Host stands still in the answer to this one.
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (began, begins) = std::sync::mpsc::channel();
    rig.host().submit(
        ME,
        decode(&read("first")),
        Box::new(move |_| {
            began.send(()).unwrap();
            let _ = wait.recv();
        }),
    );
    begins.recv().unwrap();
    let waiting: Vec<_> = (0..tk_host::MAX_WAITING)
        .map(|n| rig.send(ME, &read(&format!("w{n}"))))
        .collect();
    let mv = rig.message(command_body(&m, 0, "white", play("e2e4")));
    let busy = rig.call(ME, &mv);
    assert_eq!(
        (&busy["code"], &busy["current_rev"]),
        (&json!("busy"), &Value::Null)
    );
    assert!(matches!(
        rig.host().handle(ME, decode(&mv)),
        tk_host::wire::Response::Error {
            code: tk_host::wire::ErrorCode::Busy,
            ..
        }
    ));
    assert!(waiting.iter().all(|answer| answer.try_recv().is_err()));
    std::thread::scope(|scope| {
        let revoked = scope.spawn(|| rig.host().set_seats(&m, "guest", None));
        std::thread::sleep(std::time::Duration::from_millis(50));
        go.send(()).unwrap();
        assert!(revoked.join().unwrap().unwrap());
    });
    for answer in &waiting {
        assert_eq!(rig.receive(answer)["code"], "not_found");
    }
    assert_eq!(rig.call(ME, &mv)["type"], "receipt");
}

#[test]
fn a_huge_import_does_not_hold_up_the_host() {
    let letters: Vec<char> = ('a'..='z').chain('A'..='Z').collect();
    let mut pgn = String::new();
    'full: for a in &letters {
        for b in &letters {
            for c in &letters {
                if pgn.len() > 262_100 {
                    break 'full;
                }
                pgn += &format!("[{a}{b}{c}\"\"]");
            }
        }
    }
    pgn += "*";
    let rig = Rig::new();
    let start = std::time::Instant::now();
    let answer = rig.ask(ME, json!({"type": "import_pgn", "pgn": pgn}));
    assert_eq!(answer["type"], "imported_study");
    // Well under a second. It was eight when each tag was compared with all.
    assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
}

/// Rust callers do not pass through the JSON decoder.
#[test]
fn typed_requests_meet_the_same_limits() {
    use tk_host::wire::{Call, ErrorCode, Mode, Policy, Request, Response, Settings, TimeControl};
    use tk_protocol::Ruleset;

    let mut rig = Rig::new();
    let good = Settings {
        mode: Mode::Local,
        policy: Policy {
            ruleset: Ruleset::Fide2023,
            undo: false,
            pause: false,
            hint: false,
        },
        time: Some(TimeControl {
            initial_ms: 86_400_000,
            increment_ms: 3_600_000,
        }),
    };
    let mut bad = Vec::new();
    for change in [
        |s: &mut Settings| s.policy.undo = true,
        |s: &mut Settings| s.policy.pause = true,
        |s: &mut Settings| s.policy.hint = true,
        |s: &mut Settings| s.time.as_mut().unwrap().initial_ms = 0,
        |s: &mut Settings| s.time.as_mut().unwrap().initial_ms = 86_400_001,
        |s: &mut Settings| s.time.as_mut().unwrap().initial_ms = u64::MAX,
        |s: &mut Settings| s.time.as_mut().unwrap().increment_ms = 3_600_001,
        |s: &mut Settings| s.time.as_mut().unwrap().increment_ms = u64::MAX,
    ] {
        let mut settings = good;
        change(&mut settings);
        bad.push(("r".to_owned(), Request::CreateMatch { settings }));
    }
    for id in ["", "a b", &"a".repeat(129)] {
        bad.push((id.to_owned(), Request::CreateMatch { settings: good }));
    }
    for pgn in [String::new(), "1. e4 *".to_owned() + &" ".repeat(262_144)] {
        bad.push(("r".to_owned(), Request::ImportPgn { pgn }));
    }
    let review = |ply| Request::Review {
        match_id: "m".to_owned(),
        expected_rev: 0,
        ply,
    };
    bad.push(("r".to_owned(), review(1 << 53)));
    for (request_id, request) in bad {
        let shown = format!("{request:.200?}");
        let answer = rig.host().handle(
            ME,
            Call {
                request_id,
                request,
            },
        );
        let Response::Error { code, .. } = answer else {
            panic!("accepted {shown}");
        };
        assert_eq!(code, ErrorCode::InvalidRequest, "{shown}");
    }

    let call = Call {
        request_id: "r".to_owned(),
        request: Request::CreateMatch { settings: good },
    };
    let first = rig.host().handle(ME, call.clone());
    assert!(matches!(first, Response::Receipt { .. }), "{first:?}");
    rig.restart();
    assert_eq!(rig.host().handle(ME, call), first);
}

#[test]
fn a1_16_clock_samples_only_go_up() {
    let mut rig = Rig::new();
    let m = rig.local(plain(), minutes(5, 0));
    let seq = |s: &Value| s["clock"]["sample_seq"].as_u64().unwrap();
    let message = rig.message(command_body(&m, 0, "white", play("e2e4")));
    let receipt = rig.call(ME, &message);
    let mut highest = seq(&receipt["snapshot"]);
    for _ in 0..3 {
        let mut seen: Vec<u64> = std::thread::scope(|scope| {
            let polls: Vec<_> = (0..8)
                .map(|_| {
                    let (rig, m) = (&rig, &m);
                    // More than one reserved block in total.
                    scope.spawn(move || -> Vec<u64> {
                        let polls: Vec<u64> = (0..200)
                            .map(|_| rig.snapshot(m)["clock"]["sample_seq"].as_u64().unwrap())
                            .collect();
                        assert!(polls.is_sorted());
                        polls
                    })
                })
                .collect();
            polls.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        seen.sort_unstable();
        assert!(seen[0] > highest);
        assert!(seen.windows(2).all(|w| w[0] < w[1]));
        highest = *seen.last().unwrap();
        assert_eq!(rig.call(ME, &message), receipt);
        rig.restart();
    }
    assert!(seq(&rig.snapshot(&m)) > highest);
    assert_eq!(rig.snapshot(&m)["rev"], 1);
}

#[test]
fn idle_matches_leave_memory_and_come_back() {
    let rig = Rig::new();
    let mut message = rig.message(create(json!({"type": "local"}), plain(), minutes(5, 0)));
    let matches: Vec<(String, Value)> = (0..300)
        .map(|_| {
            message["request_id"] = json!(rig.new_id());
            let m = id(&rig.call(ME, &message));
            let last = rig.act(&m, "white", simple("resign"));
            (m, last["snapshot"].clone())
        })
        .collect();
    for (m, last) in &matches {
        rig.unchanged(m, last);
    }
}

/// Random commands, right and wrong, with restarts. Afterwards every receipt
/// must still read as it did, and the game must be one the rules allow.
#[test]
fn random_games_replay_exactly() {
    std::thread::scope(|scope| {
        for seed in 1..=6 {
            scope.spawn(move || random_game(seed));
        }
    });
}

fn random_game(seed: u64) {
    let mut dice = Dice(seed * 7919);
    let mut rig = Rig::new();
    let policy = if seed.is_multiple_of(2) {
        fide()
    } else {
        relaxed()
    };
    let time = if seed.is_multiple_of(3) {
        Value::Null
    } else {
        minutes(3, 1)
    };
    let m = rig.local(policy, time);
    let mut receipts: Vec<(Value, Value)> = Vec::new();
    for _ in 0..250 {
        rig.time.pass(dice.roll(3000) as u64);
        let s = rig.snapshot(&m);
        let moves = s["legal_moves"].as_array().unwrap();
        let some_move = |dice: &mut Dice| match moves.len() {
            0 => "a1a2".to_owned(),
            n => moves[dice.roll(n)].as_str().unwrap().to_owned(),
        };
        let command = match dice.roll(24) {
            0 => simple("offer_draw"),
            1 => json!({"type": "answer_draw", "accept": dice.roll(20) == 0}),
            2 => claim("threefold", None),
            3 => claim("fifty_move", Some(&some_move(&mut dice))),
            4 => simple("undo"),
            5 => simple("pause"),
            6 | 7 => simple("resume"),
            8 if dice.roll(30) == 0 => simple("resign"),
            _ => play(&some_move(&mut dice)),
        };
        let on_turn = s["side_to_move"].as_str().unwrap();
        let other = if on_turn == "white" { "black" } else { "white" };
        let side = if dice.roll(6) == 0 { other } else { on_turn };
        let message = rig.message(command_body(&m, rev(&s), side, command));
        let answer = rig.call(ME, &message);
        if answer["type"] == "receipt" {
            assert_eq!(answer["snapshot"]["rev"], rev(&s) + 1);
            receipts.push((message, answer));
        } else {
            rig.unchanged(&m, &s);
        }
        if dice.roll(40) == 0 {
            rig.restart();
        }
    }
    assert!(receipts.len() > 20, "{}", receipts.len());
    rig.restart();
    for (message, answer) in &receipts {
        assert_eq!(&rig.call(ME, message), answer);
    }
}

#[test]
fn answers_queued_requests_before_it_closes() {
    let rig = Arc::new(Rig::new());
    let m = rig.local(plain(), Value::Null);
    let answers: Vec<_> = (0..50)
        .map(|_| {
            rig.send(
                ME,
                &rig.message(json!({"type": "get_snapshot", "match_id": m})),
            )
        })
        .collect();
    drop(rig);
    assert!(answers.iter().all(|a| a.recv().is_ok()));
}
