//! Puzzles through a real Host with the real catalogue. The names at the tests are
//! those of `contracts/puzzle-v1/host-acceptance.md`.
mod common;

use std::collections::{HashMap, HashSet};

use common::*;
use serde_json::{json, Value};
use tk_engine::puzzle::{Difficulty, Puzzle, Solution};
use tk_host::{Host, Puzzles, Setup, Sorted, StoreError};
use tk_protocol::Move;
use tk_rules::Position;

/// One player at one puzzle, with every request and its answer.
struct Solver<'a> {
    rig: &'a Rig,
    puzzle: &'static Puzzle<'static>,
    solution: Solution,
    id: String,
    now: Value,
    sent: Vec<(Value, Value)>,
}

fn all() -> &'static [Puzzle<'static>] {
    Puzzle::bundled()
}

fn side(p: &Puzzle) -> &'static str {
    if p.fen.contains(" w ") {
        "white"
    } else {
        "black"
    }
}

fn first(which: impl Fn(&Puzzle) -> bool) -> &'static Puzzle<'static> {
    all().iter().find(|p| which(p)).expect("there is one")
}

fn of(difficulty: Difficulty) -> &'static Puzzle<'static> {
    first(|p| p.difficulty == difficulty)
}

fn base(difficulty: Difficulty) -> u64 {
    match difficulty {
        Difficulty::Easy => 100,
        Difficulty::Medium => 200,
        Difficulty::Hard => 300,
    }
}

impl<'a> Solver<'a> {
    fn new(rig: &'a Rig, puzzle: &'static Puzzle<'static>) -> Self {
        let request = rig.message(json!({"type": "select_puzzle", "puzzle_id": puzzle.id()}));
        let answer = rig.call(ME, &request);
        assert_eq!(answer["result"], "selected", "{answer}");
        Self {
            rig,
            puzzle,
            solution: puzzle.solution().unwrap(),
            id: id(&answer),
            now: answer["snapshot"].clone(),
            sent: vec![(request, answer)],
        }
    }

    fn body(&self, kind: &str) -> Value {
        let mut body = json!({
            "type": kind,
            "match_id": self.id,
            "expected_rev": self.now["rev"],
            "as_side": side(self.puzzle),
        });
        match kind {
            "piece" | "move" => {
                body["type"] = json!("puzzle_hint");
                body["level"] = json!(kind);
            }
            "puzzle_solution" | "puzzle_retry" => {}
            uci => {
                body["type"] = json!("command");
                body["command"] = play(uci);
            }
        }
        body
    }

    /// Does something that is carried out, and checks what always holds.
    fn act(&mut self, kind: &str) -> Value {
        let request = self.rig.message(self.body(kind));
        let answer = self.rig.call(ME, &request);
        assert_ne!(answer["type"], "error", "{kind}: {answer}");
        let now = answer["snapshot"].clone();
        assert_eq!(now, self.read());
        for same in ["match_id", "puzzle"] {
            assert_eq!(now[same], self.now[same]);
        }
        self.now = now;
        self.sent.push((request, answer.clone()));
        answer
    }

    /// Nothing happens, and this is why.
    fn refused(&self, kind: &str, code: &str) {
        let answer = self.rig.ask(ME, self.body(kind));
        assert_eq!(
            (&answer["code"], &answer["current_rev"]),
            (&json!(code), &self.now["rev"]),
            "{kind}: {answer}"
        );
        assert_eq!(self.now, self.read());
    }

    fn read(&self) -> Value {
        let body = json!({"type": "get_snapshot", "match_id": self.id});
        let answer = self.rig.ask(ME, body);
        assert_eq!(answer["type"], "puzzle_snapshot", "{answer}");
        answer["snapshot"].clone()
    }

    fn played(&self) -> Vec<Move> {
        let history = self.now["history"].as_array().unwrap().iter();
        history
            .map(|ply| ply["uci"].as_str().unwrap().parse().unwrap())
            .collect()
    }

    fn answers(&self) -> Vec<String> {
        let answers = self.solution.answers(&self.played());
        answers.iter().map(Move::to_string).collect()
    }

    /// Legal moves that do not mate in time.
    fn wrong(&self) -> Vec<String> {
        let answers = self.answers();
        let legal = self.now["legal_moves"].as_array().unwrap().iter();
        legal
            .map(|mv| mv.as_str().unwrap().to_owned())
            .filter(|mv| !answers.contains(mv))
            .collect()
    }

    /// Plays on to the mate, each time the answer that `choose` picks.
    fn solve(&mut self, choose: impl Fn(&[String]) -> String) -> Value {
        loop {
            let answer = self.act(&choose(&self.answers()));
            if answer["result"] != "correct" {
                return answer;
            }
        }
    }

    fn finish(&mut self) -> Value {
        self.solve(|answers| answers[0].clone())
    }

    /// Every request again, in any order of things: the very same answers.
    fn replay(&self) {
        for (request, answer) in &self.sent {
            assert_eq!(self.rig.call(ME, request), *answer);
        }
        assert_eq!(self.now, self.read());
    }

    fn sent(self) -> (Vec<(Value, Value)>, Value, String) {
        (self.sent, self.now, self.id)
    }
}

fn list(rig: &Rig, difficulty: Value, solved: &str, size: u64, cursor: Value) -> Value {
    let answer = rig.ask(
        ME,
        json!({
            "type": "list_puzzles", "difficulty": difficulty, "solved": solved,
            "page_size": size, "cursor": cursor,
        }),
    );
    assert_eq!(answer["type"], "puzzle_page", "{answer}");
    answer
}

fn names(page: &Value) -> Vec<String> {
    let items = page["items"].as_array().unwrap().iter();
    items
        .map(|item| item["puzzle"]["puzzle_id"].as_str().unwrap().to_owned())
        .collect()
}

/// P02, P03: every length for both sides, whichever of several answers is played.
#[test]
fn solves_every_length_for_both_sides() {
    let mut rig = Rig::new();
    let mut sent = Vec::new();
    for mate_in in 2..=5 {
        for (n, white) in [true, false].into_iter().enumerate() {
            // One where there is a choice on the way.
            let choice = |p: &Puzzle| {
                let (solution, mut played) = (p.solution().unwrap(), Vec::new());
                while let Some(&mv) = solution.answers(&played).last() {
                    if solution.answers(&played).len() > 1 {
                        return true;
                    }
                    played.push(mv);
                    played.extend(solution.reply(&played));
                }
                false
            };
            let puzzle = first(|p| {
                p.moves == mate_in && (side(p) == "white") == white && (n == 1 || choice(p))
            });
            let mut s = Solver::new(&rig, puzzle);
            assert_eq!(s.now["remaining_mate"], mate_in);
            for left in (1..=mate_in).rev() {
                let before = s.now.clone();
                let answers = s.answers();
                let answer = s.act(answers.last().unwrap());
                let plies = |s: &Value| s["history"].as_array().unwrap().len();
                assert_eq!(rev(&s.now), rev(&before) + 1);
                assert_eq!(s.now["remaining_mate"], left - 1);
                if left > 1 {
                    assert_eq!(answer["result"], "correct");
                    assert_eq!(plies(&s.now), plies(&before) + 2);
                    assert_eq!(s.now["side_to_move"], before["side_to_move"]);
                } else {
                    assert_eq!(answer["result"], "solved");
                    assert_eq!(plies(&s.now), plies(&before) + 1);
                }
            }
            let end = Position::from_fen(s.now["fen"].as_str().unwrap()).unwrap();
            assert!(end.is_checkmate());
            assert_eq!(s.now["attempt_points"], base(puzzle.difficulty));
            s.replay();
            sent.push(s.sent());
        }
    }
    rig.restart();
    for (sent, now, id) in sent {
        for (request, answer) in sent {
            assert_eq!(rig.call(ME, &request), answer);
        }
        let again = rig.ask(ME, json!({"type": "get_snapshot", "match_id": id}));
        assert_eq!(again["snapshot"], now);
    }
}

/// P02: all of the catalogue, and every move at the start of it.
#[test]
fn every_puzzle_can_be_solved_and_every_other_move_is_wrong() {
    let rig = Rig::new();
    let (mut wrong, mut promotions) = (0, 0);
    for (n, puzzle) in all().iter().enumerate() {
        let mut s = Solver::new(&rig, puzzle);
        // For all of them this would take minutes.
        if n % 25 == 0 {
            for uci in s.wrong() {
                let fen = s.now["fen"].clone();
                let answer = s.act(&uci);
                assert_eq!(answer["result"], "wrong", "{uci}");
                assert_eq!(s.now["fen"], fen);
                let _ = s.act("puzzle_retry");
                wrong += 1;
            }
        }
        let answer = s.finish();
        assert_eq!(answer["result"], "solved", "{}", puzzle.fen);
        promotions += usize::from(s.played().iter().any(|mv| mv.promotion.is_some()));
    }
    assert!(wrong > 400 && promotions > 0, "{wrong} {promotions}");
    let page = list(&rig, Value::Null, "unsolved", 50, Value::Null);
    assert_eq!(page["total_matching"], 0);
    assert_eq!(page["solved_count"], all().len());
}

/// P04.
#[test]
fn a_wrong_move_ends_the_attempt_and_shows_nothing() {
    let mut rig = Rig::new();
    let puzzle = first(|p| p.moves == 3 && p.difficulty == Difficulty::Hard);
    let mut s = Solver::new(&rig, puzzle);
    let _ = s.act(&s.answers()[0].clone());
    let before = s.now.clone();
    // Not legal: nothing happens, and it costs nothing.
    s.refused("a1a8", "illegal_move");
    let wrong = s.wrong()[0].clone();
    let answer = s.act(&wrong);
    assert_eq!(answer["result"], "wrong");
    for same in [
        "fen",
        "history",
        "remaining_mate",
        "side_to_move",
        "attempt",
    ] {
        assert_eq!(s.now[same], before[same], "{same}");
    }
    assert_eq!((rev(&s.now), &s.now["status"]), (2, &json!("failed")));
    assert!(!answer
        .to_string()
        .contains(&format!("\"{}\"", s.answers()[0])));
    s.refused(&wrong, "finished");

    // Opening it again is no new attempt.
    let again = Solver::new(&rig, puzzle);
    assert_eq!((&again.id, &again.now), (&s.id, &s.now));
    let _ = s.act("puzzle_retry");
    assert_eq!((rev(&s.now), &s.now["attempt"]), (3, &json!(2)));
    assert_eq!(s.now["fen"], puzzle.fen);
    assert_eq!(s.now["score_cap_percent"], 60);

    // What was meant for the last attempt does not touch this one.
    let (old, receipt) = s.sent[1].clone();
    let mut late = old.clone();
    late["request_id"] = json!("late");
    let answer = rig.call(ME, &late);
    assert_eq!(
        (&answer["code"], &answer["current_rev"]),
        (&json!("stale_revision"), &json!(3))
    );
    assert_eq!(rig.call(ME, &old), receipt);
    s.replay();
    assert_eq!(s.finish()["snapshot"]["attempt_points"], 180);
    let (sent, _, _) = s.sent();
    rig.restart();
    for (request, answer) in sent {
        assert_eq!(rig.call(ME, &request), answer);
    }
}

/// P03, P04: the table in section 3 of the contract, each cell of it.
#[test]
fn every_operation_in_every_state() {
    let rig = Rig::new();
    let reach = |state: &str, puzzle| {
        let mut s = Solver::new(&rig, puzzle);
        match state {
            "failed" => drop(s.act(&s.wrong()[0].clone())),
            "solved" => drop(s.finish()),
            "solved and seen" => {
                let _ = s.finish();
                let _ = s.act("puzzle_solution");
            }
            "revealed" => drop(s.act("puzzle_solution")),
            _ => {}
        }
        s
    };
    let states = ["active", "failed", "solved", "solved and seen", "revealed"];
    let operations = ["play", "piece", "move", "puzzle_solution", "puzzle_retry"];
    let mut puzzles = all().iter();
    for state in states {
        for operation in operations {
            let mut s = reach(state, puzzles.next().unwrap());
            let before = s.now.clone();
            let kind = match operation {
                "play" => s.solution.line()[0].to_string(),
                other => other.to_owned(),
            };
            let ends = |s: &Value| (s["attempt"].clone(), s["best_points"].clone());
            match (operation, state) {
                ("play" | "piece" | "move", "active") => {
                    let _ = s.act(&kind);
                    assert_eq!(rev(&s.now), rev(&before) + 1);
                }
                ("play" | "piece" | "move", _) => s.refused(&kind, "finished"),
                ("puzzle_solution", _) => {
                    let answer = s.act(&kind);
                    let new = !matches!(state, "solved and seen" | "revealed");
                    assert_eq!(rev(&s.now), rev(&before) + u64::from(new), "{state}");
                    let solved = state.starts_with("solved");
                    let after = if solved { "solved" } else { "revealed" };
                    assert_eq!(s.now["status"], after);
                    assert_eq!(ends(&s.now), ends(&before));
                    assert_eq!(s.now["attempt_points"], before["attempt_points"]);
                    assert_eq!(s.now["history"], before["history"]);
                    assert_eq!(
                        answer["line"].as_array().unwrap().len(),
                        2 * s.puzzle.moves as usize - 1
                    );
                }
                _ => {
                    let _ = s.act(&kind);
                    assert_eq!(rev(&s.now), rev(&before) + 1);
                    assert_eq!(s.now["attempt"], 2);
                    assert_eq!(s.now["status"], "active");
                    assert_eq!(s.now["fen"], s.puzzle.fen);
                    for same in ["best_points", "solved_before", "revealed_ever"] {
                        assert_eq!(s.now[same], before[same]);
                    }
                }
            }
            s.replay();
        }
    }
}

/// P03, P12: no way around through the ordinary commands.
#[test]
fn ordinary_commands_do_not_apply() {
    let rig = Rig::new();
    let mut s = Solver::new(&rig, of(Difficulty::Easy));
    let ordinary = |s: &Solver| {
        let rev = rev(&s.now);
        let me = side(s.puzzle);
        let commands = [
            simple("undo"),
            simple("pause"),
            simple("resume"),
            simple("resign"),
            simple("offer_draw"),
            json!({"type": "answer_draw", "accept": true}),
            claim("threefold", None),
            claim("fifty_move", Some("a1a2")),
        ];
        let mut all: Vec<Value> = commands
            .into_iter()
            .map(|command| command_body(&s.id, rev, me, command))
            .collect();
        all.extend([
            json!({"type": "hint", "match_id": s.id, "expected_rev": rev, "as_side": me}),
            json!({"type": "review", "match_id": s.id, "expected_rev": rev, "ply": 0}),
            json!({"type": "export_pgn", "match_id": s.id, "expected_rev": rev}),
            json!({"type": "cancel_hint", "match_id": s.id, "target_request_id": "r"}),
        ]);
        all
    };
    for state in 0..4 {
        match state {
            1 => drop(s.act(&s.wrong()[0].clone())),
            2 => {
                let _ = s.act("puzzle_retry");
                let _ = s.finish();
            }
            3 => drop(s.act("puzzle_solution")),
            _ => {}
        }
        for body in ordinary(&s) {
            let answer = rig.ask(ME, body.clone());
            assert_eq!(answer["code"], "not_applicable", "{body}");
            assert_eq!(answer["current_rev"], s.now["rev"]);
            if body.get("expected_rev").is_some() {
                let mut late = body.clone();
                late["expected_rev"] = json!(99);
                assert_eq!(rig.ask(ME, late)["code"], "stale_revision");
            }
            if body.get("as_side").is_some() {
                let mut other = body;
                other["as_side"] = json!(if side(s.puzzle) == "white" {
                    "black"
                } else {
                    "white"
                });
                assert_eq!(rig.ask(ME, other)["code"], "forbidden");
            }
        }
        s.replay();
    }
    // Nobody else's match, and none at all, look the same.
    for body in ordinary(&s) {
        assert_eq!(rig.ask("somebody", body.clone())["code"], "not_found");
        let text = body.to_string().replace(&s.id, "puz-none");
        let answer = rig.ask(ME, serde_json::from_str(&text).unwrap());
        assert_eq!(answer["code"], "not_found");
    }
}

/// P06.
#[test]
fn help_lowers_the_points_once() {
    let rig = Rig::new();
    // What is done before solving it, and the percentage that is left.
    let ways: [(&[&str], u64); 12] = [
        (&[], 100),
        (&["piece"], 85),
        (&["piece", "piece"], 85),
        (&["move"], 60),
        (&["piece", "move"], 60),
        (&["move", "piece", "move"], 60),
        (&["puzzle_retry"], 60),
        (&["wrong", "puzzle_retry", "piece"], 60),
        (&["move", "wrong", "puzzle_retry", "move"], 60),
        (&["puzzle_solution", "puzzle_retry"], 0),
        (
            &["wrong", "puzzle_solution", "puzzle_retry", "puzzle_retry"],
            0,
        ),
        (
            &[
                "piece",
                "puzzle_solution",
                "puzzle_solution",
                "puzzle_retry",
                "piece",
            ],
            0,
        ),
    ];
    let mut total = 0;
    for difficulty in [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard] {
        let mut puzzles = all().iter().filter(|p| p.difficulty == difficulty);
        for (way, percent) in ways {
            let mut s = Solver::new(&rig, puzzles.next().unwrap());
            for step in way {
                let step = match *step {
                    "wrong" => s.wrong()[0].clone(),
                    step => step.to_owned(),
                };
                let _ = s.act(&step);
            }
            assert_eq!(s.now["score_cap_percent"], percent, "{way:?}");
            let points = base(difficulty) * percent / 100;
            let now = s.finish()["snapshot"].clone();
            assert_eq!(now["attempt_points"], points, "{way:?}");
            assert_eq!(now["best_points"], points);
            assert_eq!(now["solved_before"], true, "also with no points");
            total += points;

            // Nothing that comes later takes them away or gives them twice.
            let _ = s.act("puzzle_solution");
            assert_eq!(s.now["attempt_points"], points);
            assert_eq!(s.now["score_cap_percent"], percent);
            let _ = s.act("puzzle_retry");
            assert_eq!(s.now["score_cap_percent"], 0, "it has been seen");
            let now = s.finish()["snapshot"].clone();
            assert_eq!(now["attempt_points"], 0);
            assert_eq!(now["best_points"], points);
            s.replay();
            let page = list(&rig, Value::Null, "all", 1, Value::Null);
            assert_eq!(page["total_points"], total);
        }
    }
    let page = list(&rig, Value::Null, "all", 1, Value::Null);
    assert_eq!(page["solved_count"], 3 * ways.len());
}

/// P05: what may be known before somebody asks for it. The schema, which every
/// answer is held to, has no place for an answer; so this looks for the words.
#[test]
fn nothing_gives_the_solution_away() {
    let rig = Rig::new();
    let puzzle = first(|p| p.moves == 4 && p.source.lichess.is_some());
    let name = puzzle.source.lichess.unwrap();
    let mut s = Solver::new(&rig, puzzle);
    let hint = s.act("piece");
    let first = s.answers()[0].clone();
    assert_eq!(hint["hint"], json!({"level": "piece", "from": first[..2]}));
    let hint = s.act("move");
    assert_eq!(
        hint["hint"],
        json!({"level": "move", "uci": first}),
        "the same piece"
    );
    let _ = s.act(&first);
    let _ = s.act(&s.wrong()[0].clone());
    let page = list(&rig, Value::Null, "all", 50, Value::Null);
    let saved = rig.host().save(ME).unwrap().text;
    let all = json!([s.sent, page, s.read(), saved]).to_string();
    for secret in [
        name,
        "lichess:",
        "source_refs",
        "upstream",
        "line",
        "solution",
    ] {
        assert!(!all.contains(secret), "{secret}");
    }
    // Nor to somebody else, who asks with the same words.
    for (request, _) in &s.sent[1..] {
        assert_eq!(rig.call("somebody", request)["code"], "not_found");
    }

    let answer = s.act("puzzle_solution");
    assert!(answer["source_refs"]
        .as_array()
        .unwrap()
        .contains(&json!({"kind": "lichess", "upstream_id": name})));
    let line = answer["line"].as_array().unwrap();
    assert_eq!(line.len(), 7);
    let mut position = puzzle.start();
    for (n, ply) in line.iter().enumerate() {
        let mv = ply["uci"].as_str().unwrap().parse().unwrap();
        assert_eq!(ply["ply"], n + 1);
        assert_eq!(ply["san"], position.san(mv).unwrap());
        let _ = position.play(mv).unwrap();
        assert_eq!(ply["fen_after"], position.to_fen());
    }
    assert!(position.is_checkmate());
    // Later answers do not bring it up again.
    let _ = s.act("puzzle_retry");
    let _ = s.act(&first);
    let page = list(&rig, Value::Null, "all", 50, Value::Null);
    let later = json!([&s.sent[6..], s.read(), page]).to_string();
    assert!(!later.contains(name) && !later.contains("line"));
}

/// P07: one ID is one request.
#[test]
fn an_id_that_is_taken_conflicts() {
    let rig = Rig::new();
    let (a, b) = (of(Difficulty::Easy), of(Difficulty::Hard));
    let mut s = Solver::new(&rig, a);
    for kind in ["piece", "move"] {
        let _ = s.act(kind);
    }
    let _ = s.act(&s.answers()[0].clone());
    let _ = s.act(&s.wrong()[0].clone());
    let _ = s.act("puzzle_solution");
    let _ = s.act("puzzle_retry");
    let answers: Vec<String> = s.sent[1..]
        .iter()
        .map(|(request, _)| request["request_id"].as_str().unwrap().to_owned())
        .collect();
    for taken in &answers {
        for (other, _) in &s.sent[1..] {
            let mut request = other.clone();
            request["request_id"] = json!(taken);
            let answer = rig.call(ME, &request);
            if other["request_id"] == *taken {
                assert_ne!(answer["type"], "error");
            } else {
                assert_eq!(answer["code"], "request_conflict", "{request}");
            }
        }
        let mut undo = command_body(&s.id, rev(&s.now), side(a), simple("undo"));
        undo["request_id"] = json!(taken);
        undo["version"] = json!(1);
        assert_eq!(rig.call(ME, &undo)["code"], "request_conflict");
    }
    s.replay();
    // Opening has IDs of its own.
    let mut other = s.sent[0].0.clone();
    other["puzzle_id"] = json!(b.id());
    assert_eq!(rig.call(ME, &other)["code"], "request_conflict");
    other["request_id"] = json!(answers[0]);
    assert_eq!(rig.call(ME, &other)["result"], "selected");
    // And so has every player.
    let theirs = rig.call("somebody", &s.sent[0].0);
    assert_eq!(theirs["snapshot"]["rev"], 0);
    assert_ne!(id(&theirs), s.id);
}

/// P08.
#[test]
fn lists_come_in_pages_that_hold_still() {
    let rig = Rig::new();
    let walk = |difficulty: Value, solved: &str, size: u64| {
        let (mut found, mut cursor) = (Vec::new(), Value::Null);
        loop {
            let page = list(&rig, difficulty.clone(), solved, size, cursor);
            found.extend(names(&page));
            cursor = page["next_cursor"].clone();
            let more = found.len() < page["total_matching"].as_u64().unwrap() as usize;
            assert_eq!(more, !cursor.is_null());
            if !more {
                return found;
            }
            assert_eq!(names(&page).len() as u64, size);
        }
    };
    let none = list(&rig, Value::Null, "all", 1, Value::Null);
    assert_eq!(none["progress_rev"], 0);
    let whole = walk(Value::Null, "all", 50);
    assert_eq!(whole.len(), all().len());
    let about: HashMap<String, &Puzzle> = all().iter().map(|p| (p.id(), p)).collect();
    let key = |id: &String| (about[id].difficulty, 9 - about[id].moves, id.clone());
    assert!(
        whole.windows(2).all(|w| key(&w[0]) < key(&w[1])),
        "in order"
    );
    for size in [1, 7, 49] {
        let medium = walk(json!("medium"), "all", size);
        let expected = whole
            .iter()
            .filter(|id| about[*id].difficulty == Difficulty::Medium);
        assert!(medium.iter().eq(expected));
    }
    assert!(walk(json!("easy"), "solved", 50).is_empty());

    // Something happens in the middle of a list. What did not change its side is
    // neither missing nor there twice.
    let page = list(&rig, Value::Null, "unsolved", 20, Value::Null);
    let (shown, cursor) = (names(&page), page["next_cursor"].clone());
    let solve = |id: &String| {
        let mut s = Solver::new(&rig, all().iter().find(|p| p.id() == *id).unwrap());
        let _ = s.act("piece");
        let _ = s.finish();
    };
    solve(&shown[3]);
    solve(&whole[30]);
    let two = list(&rig, Value::Null, "all", 1, Value::Null)["progress_rev"].as_u64();
    // Opening one is progress as well.
    let mut opened = Solver::new(&rig, about[&whole[25]]);
    let three = list(&rig, Value::Null, "all", 1, Value::Null)["progress_rev"].as_u64();
    assert!(three > two);
    let _ = opened.act("move");
    let next = list(&rig, Value::Null, "unsolved", 20, cursor.clone());
    let expected: Vec<String> = whole[20..41]
        .iter()
        .filter(|id| **id != whole[30])
        .cloned()
        .collect();
    assert_eq!(names(&next), expected);
    assert_eq!(next["total_matching"], all().len() - 2);
    assert!(next["progress_rev"].as_u64() > page["progress_rev"].as_u64());
    let fresh = list(&rig, Value::Null, "unsolved", 20, Value::Null);
    assert!(!names(&fresh).contains(&shown[3]));
    assert_eq!(
        HashSet::<String>::from_iter(walk(Value::Null, "solved", 1)),
        HashSet::from([shown[3].clone(), whole[30].clone()])
    );
    let item = &next["items"][5];
    assert_eq!(item["puzzle"]["puzzle_id"], whole[25]);
    assert_eq!(item["progress"]["attempts"], 1);

    // A cursor is for this list and this player alone.
    let ask = |actor: &str, difficulty: Value, solved: &str, size: u64, cursor: &str| {
        rig.ask(
            actor,
            json!({
                "type": "list_puzzles", "difficulty": difficulty, "solved": solved,
                "page_size": size, "cursor": cursor,
            }),
        )
    };
    let good = cursor.as_str().unwrap();
    assert_eq!(
        ask(ME, Value::Null, "unsolved", 20, good)["type"],
        "puzzle_page"
    );
    let last = good.rsplit_once('.').unwrap().0;
    let elsewhere = format!("{last}.{}", whole[40]);
    for answer in [
        ask("somebody", Value::Null, "unsolved", 20, good),
        ask(ME, json!("easy"), "unsolved", 20, good),
        ask(ME, Value::Null, "all", 20, good),
        ask(ME, Value::Null, "unsolved", 21, good),
        ask(ME, Value::Null, "unsolved", 20, &elsewhere),
        ask(ME, Value::Null, "unsolved", 20, &good.replace("c-", "d-")),
        ask(ME, Value::Null, "unsolved", 20, "x"),
        ask(ME, Value::Null, "unsolved", 20, "..."),
    ] {
        assert_eq!(answer["code"], "invalid_request", "{answer}");
        assert_eq!(answer["current_rev"], Value::Null);
    }
}

fn reopen(folder: &Folder, puzzles: Puzzles) -> Result<Host, StoreError> {
    let setup = Setup {
        puzzles,
        ..Setup::new(None)
    };
    Host::with(&folder.db(), setup)
}

fn ask(host: &Host, body: &Value) -> Value {
    let (sender, answer) = std::sync::mpsc::channel();
    let mut message = body.clone();
    message["version"] = json!(1);
    if message.get("request_id").is_none() {
        message["request_id"] = json!("new");
    }
    let text = message.to_string();
    let sent = host.submit_wire(ME, text.as_bytes(), move |a| sender.send(a).unwrap());
    sent.unwrap();
    let answer: Value = serde_json::from_str(&answer.recv().unwrap()).unwrap();
    assert!(Schema::puzzles().response(&answer), "{answer}");
    answer
}

/// P01, P08: a puzzle that the catalogue has no more.
#[test]
fn a_retired_puzzle_keeps_its_points_and_its_history() {
    let rig = Rig::new();
    let (a, b, c) = (&all()[0], &all()[1], &all()[2]);
    let mut solved = Solver::new(&rig, a);
    let _ = solved.finish();
    let mut seen = Solver::new(&rig, b);
    let _ = seen.act("puzzle_solution");
    let _ = seen.act("puzzle_retry");
    let begun = Solver::new(&rig, c);
    let before = list(&rig, Value::Null, "all", 50, Value::Null);
    let solved = solved.sent();
    let (begun_body, retry) = (begun.body(&begun.answers()[0]), begun.body("puzzle_retry"));
    let hint = begun.body("piece");
    let solution = begun.body("puzzle_solution");
    let again = seen.body("puzzle_solution");
    let line = seen.sent[1].1["line"].clone();
    drop(begun.sent());
    drop(seen.sent());
    let folder = rig.close();

    let fewer = || all()[3..].to_vec();
    let host = reopen(&folder, Puzzles::new(fewer)).unwrap();
    let page = json!({"type": "list_puzzles", "difficulty": null, "solved": "all", "page_size": 50, "cursor": null});
    let now = ask(&host, &page);
    assert_eq!(now["total_matching"], all().len() - 3);
    assert_eq!(now["total_points"], before["total_points"]);
    assert_eq!(now["solved_count"], 1);
    assert_eq!(now["progress_rev"], before["progress_rev"]);
    assert_ne!(now["catalog_version"], before["catalog_version"]);
    let mut stale = page.clone();
    stale["cursor"] = before["next_cursor"].clone();
    let answer = ask(&host, &stale);
    assert_eq!(
        (&answer["code"], &answer["current_rev"]),
        (&json!("stale_revision"), &Value::Null)
    );

    for (request, answer) in &solved.0 {
        assert_eq!(ask(&host, request), *answer);
    }
    let read = json!({"type": "get_snapshot", "match_id": solved.2});
    assert_eq!(ask(&host, &read)["snapshot"], solved.1);
    for body in [&begun_body, &hint, &solution, &retry] {
        let answer = ask(&host, body);
        assert_eq!(
            (&answer["code"], &answer["current_rev"]),
            (&json!("unavailable"), &json!(0))
        );
    }
    // What has been shown already can be shown again.
    assert_eq!(ask(&host, &again)["line"], line);
    // Nobody new gets it.
    let select = json!({"type": "select_puzzle", "puzzle_id": all()[1].id()});
    assert_eq!(ask(&host, &select)["result"], "selected");
    drop(host);

    // The same ID for something else is as good as none.
    let other = || {
        let mut puzzles = all().to_vec();
        puzzles[2].difficulty = Difficulty::Hard;
        puzzles
    };
    let host = reopen(&folder, Puzzles::new(other)).unwrap();
    assert_eq!(ask(&host, &begun_body)["code"], "unavailable");
    drop(host);
    let host = reopen(&folder, Puzzles::bundled()).unwrap();
    assert_ne!(ask(&host, &begun_body)["type"], "error");
}

/// Anything at all, over and over, held against rules that are written once more
/// here. Every receipt is the same after a restart.
#[test]
fn whatever_is_asked_the_books_are_right() {
    let mut rig = Rig::new();
    let mut dice = Dice(20_270_102);
    let puzzles = [&all()[0], &all()[200], &all()[400], &all()[650]];
    #[derive(Default, Clone)]
    struct Book {
        seen: bool,
        best: u64,
        solved: bool,
        attempt: u64,
        help: u64,
    }
    let mut books = vec![
        Book {
            attempt: 1,
            help: 100,
            ..Book::default()
        };
        puzzles.len()
    ];
    let mut sent: Vec<(Value, Value)> = Vec::new();
    for round in 0..600 {
        let n = dice.roll(puzzles.len());
        let book = &mut books[n];
        let mut s = Solver::new(&rig, puzzles[n]);
        let active = s.now["status"] == "active";
        let kind = match dice.roll(10) {
            0 => "piece".to_owned(),
            1 => "move".to_owned(),
            2 => "puzzle_solution".to_owned(),
            3 | 4 if !active => "puzzle_retry".to_owned(),
            5 if active => s.wrong()[0].clone(),
            _ if active => s.answers()[0].clone(),
            _ => "puzzle_retry".to_owned(),
        };
        if !active && matches!(kind.as_str(), "piece" | "move") {
            s.refused(&kind, "finished");
            continue;
        }
        let progress = |rig| list(rig, Value::Null, "all", 1, Value::Null)["progress_rev"].as_u64();
        let (before, was) = (progress(&rig).unwrap(), rev(&s.now));
        let answer = s.act(&kind);
        assert_eq!(progress(&rig).unwrap() - before, rev(&s.now) - was);
        match kind.as_str() {
            "piece" => book.help = book.help.min(85),
            "move" => book.help = book.help.min(60),
            "puzzle_solution" => book.seen = true,
            "puzzle_retry" => {
                book.attempt += 1;
                book.help = if book.seen { 0 } else { 60 };
            }
            _ if answer["result"] == "solved" => {
                book.solved = true;
                book.best = book.best.max(base(puzzles[n].difficulty) * book.help / 100);
            }
            _ => {}
        }
        assert_eq!(s.now["attempt"], book.attempt);
        assert_eq!(s.now["best_points"], book.best);
        assert_eq!(s.now["solved_before"], book.solved);
        assert_eq!(s.now["revealed_ever"], book.seen);
        if s.now["status"] == "active" {
            assert_eq!(s.now["score_cap_percent"], book.help);
        }
        sent.extend(s.sent().0);
        if round % 100 == 99 {
            rig.restart();
            for (request, answer) in &sent {
                assert_eq!(rig.call(ME, request), *answer);
            }
            let page = list(&rig, Value::Null, "all", 1, Value::Null);
            assert_eq!(
                page["total_points"],
                books.iter().map(|b| b.best).sum::<u64>()
            );
            let solved = books.iter().filter(|b| b.solved).count();
            assert_eq!(page["solved_count"], solved);
        }
    }
    assert!(books.iter().all(|b| b.attempt > 10), "enough has happened");
}

fn save(rig: &Rig) -> String {
    let saved = rig.host().save(ME).unwrap();
    assert_eq!(saved.left_out, 0);
    saved.text
}

fn load(rig: &Rig, text: &str) -> Sorted {
    let loaded = rig.host().load(ME, text.to_owned()).unwrap();
    assert_eq!(loaded.unreadable, 0);
    loaded.puzzles
}

/// Everything that can happen to a puzzle, in three of them.
fn busy(rig: &Rig) -> Vec<Solver<'_>> {
    let mut a = Solver::new(rig, &all()[10]);
    let _ = a.act("piece");
    let _ = a.act(&a.wrong()[0].clone());
    let _ = a.act("puzzle_retry");
    let _ = a.act("move");
    let _ = a.finish();
    let _ = a.act("puzzle_solution");
    let _ = a.act("puzzle_solution");
    let mut b = Solver::new(rig, first(|p| p.moves == 5 && p.source.lichess.is_some()));
    let _ = b.act(&b.answers()[0].clone());
    b.sent.extend(Solver::new(rig, b.puzzle).sent().0);
    let _ = b.act("puzzle_solution");
    let _ = b.act("puzzle_retry");
    let mut c = Solver::new(rig, first(|p| p.moves == 4 && p.source.own));
    let _ = c.act(&c.answers()[0].clone());
    vec![a, b, c]
}

/// P10.
#[test]
fn puzzles_move_to_another_host_and_back() {
    let (here, mut there) = (Rig::new(), Rig::new());
    let m = here.local(plain(), Value::Null);
    // Without puzzles it is a file as it always was.
    assert!(save(&here)
        .starts_with(r#"{"format":"thien-ky-saved","matches":1,"studies":0,"version":1}"#));
    let mut solvers = busy(&here);
    let text = save(&here);
    let ids: Vec<String> = solvers.iter().map(|s| s.id.clone()).collect();
    assert_eq!(load(&there, &text).added, ids);
    let page = |rig: &Rig| list(rig, Value::Null, "all", 50, Value::Null);
    for restarted in [false, true] {
        if restarted {
            there.restart();
        }
        assert_eq!(page(&there)["total_points"], page(&here)["total_points"]);
        for s in &solvers {
            for (request, answer) in &s.sent {
                assert_eq!(there.call(ME, request), *answer);
            }
        }
        assert_eq!(save(&there), text);
        assert_eq!(load(&there, &text).known, ids);
    }

    // It goes on there, and then here.
    let mut c = Solver::new(&there, solvers[2].puzzle);
    let _ = c.act("piece");
    let _ = c.finish();
    let back = save(&there);
    let loaded = load(&here, &back);
    assert_eq!(loaded.continued, ids[2..]);
    assert_eq!(loaded.known, ids[..2]);
    for (request, answer) in &c.sent {
        assert_eq!(here.call(ME, request), *answer);
    }
    assert_eq!(page(&here)["total_points"], page(&there)["total_points"]);
    assert_eq!(save(&here), back);
    assert_eq!(load(&here, &text).known, ids, "nothing is taken back");
    assert_eq!(save(&here), back);

    // Both go on, each in its own way: what is here stays.
    let _ = solvers[0].act("puzzle_retry");
    let mut a = Solver::new(&there, solvers[0].puzzle);
    let _ = a.act("puzzle_retry");
    let mine = save(&here);
    let loaded = load(&here, &save(&there));
    assert_eq!(loaded.different, ids[..1]);
    assert_eq!(save(&here), mine);

    // The same puzzle begun anew is another history. It adds no points.
    let third = Rig::new();
    let mut own = Solver::new(&third, solvers[0].puzzle);
    let _ = own.finish();
    let points = |rig: &Rig| page(rig)["total_points"].as_u64().unwrap();
    // Solved here at the first try there, and at the second after a hint.
    let (all_of_it, less) = (
        own.now["best_points"].as_u64(),
        solvers[0].now["best_points"].as_u64(),
    );
    assert!(all_of_it > less);
    let loaded = load(&third, &mine);
    assert_eq!(
        (&loaded.different[..], &loaded.added[..]),
        (&ids[..1], &ids[1..])
    );
    assert_eq!(
        points(&third),
        points(&here) - less.unwrap() + all_of_it.unwrap()
    );

    // And what belongs to somebody here is not given to anybody else.
    let loaded = here.host().load("stranger", mine).unwrap();
    assert_eq!(
        (loaded.puzzles.different, loaded.matches.different),
        (ids, vec![m])
    );
}

/// The ways to all values in there.
fn leaves(at: &Value, way: &str, all: &mut Vec<String>) {
    match at {
        Value::Object(map) => map
            .iter()
            .for_each(|(key, v)| leaves(v, &format!("{way}/{key}"), all)),
        Value::Array(list) if !list.is_empty() => (0..)
            .zip(list)
            .for_each(|(n, v): (usize, _)| leaves(v, &format!("{way}/{n}"), all)),
        _ => all.push(way.to_owned()),
    }
}

/// P10: one value after the other is wrong, missing or too much. Such a puzzle is
/// refused, or the change says something that could have been so.
#[test]
fn a_file_cannot_make_up_points() {
    let here = Rig::new();
    let _ = busy(&here);
    let text = save(&here);
    let header = text
        .lines()
        .next()
        .unwrap()
        .replace("\"puzzles\":3", "\"puzzles\":1");
    let there = Rig::new();
    let others = [
        json!("invalid"),
        json!("solved"),
        json!("correct"),
        json!("wrong"),
        json!("white"),
        json!("easy"),
        json!("e2e4"),
        json!("e2"),
        json!(-1),
        json!(0),
        json!(1),
        json!(1.5),
        json!(99_999_999_999_u64),
        json!(true),
        json!(null),
        json!([]),
        json!({}),
    ];
    let (mut players, mut taken, mut refused) = (0, Vec::new(), 0);
    let mut try_this = |line: &Value, why: String| {
        // The bodies are texts again.
        let mut line = line.clone();
        for event in line["puzzle"]["events"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            for part in event.as_array_mut().into_iter().flatten().skip(1) {
                if !part.is_string() {
                    *part = json!(part.to_string());
                }
            }
        }
        // A player for each, since one Host has room for only one of these.
        players += 1;
        let text = format!("{header}\n{line}\n").replace("puz-", &format!("puz-{players}-"));
        let player = format!("player-{players}");
        let loaded = there.host().load(&player, text).unwrap();
        if loaded.unreadable == 1 {
            refused += 1;
            return;
        }
        assert_eq!(loaded.puzzles.added.len(), 1);
        // It works like one that was played here.
        let saved = there.host().save(&player).unwrap();
        assert_eq!((saved.puzzles, saved.left_out), (1, 0), "{why}");
        let id = &loaded.puzzles.added[0];
        let answer = there.ask(&player, json!({"type": "get_snapshot", "match_id": id}));
        assert_eq!(answer["type"], "puzzle_snapshot", "{why}");
        taken.push(why);
    };
    for line in text.lines().filter(|line| line.contains("\"puzzle\"")) {
        let mut good: Value = serde_json::from_str(line).unwrap();
        for event in good["puzzle"]["events"].as_array_mut().unwrap() {
            for part in [1, 2] {
                event[part] = serde_json::from_str(event[part].as_str().unwrap()).unwrap();
            }
        }
        let mut ways = Vec::new();
        leaves(&good, "", &mut ways);
        for way in &ways {
            for other in &others {
                let mut bad = good.clone();
                *bad.pointer_mut(way).unwrap() = other.clone();
                if bad != good {
                    try_this(&bad, format!("{way} = {other}"));
                }
            }
            let (parent, key) = way.rsplit_once('/').unwrap();
            let mut bad = good.clone();
            match bad.pointer_mut(parent).unwrap() {
                Value::Object(map) => drop(map.remove(key)),
                Value::Array(list) => drop(list.remove(key.parse().unwrap())),
                _ => unreachable!(),
            }
            try_this(&bad, format!("{way} is missing"));
            if let Value::Object(map) = bad.pointer_mut(parent).unwrap() {
                map.insert(key.to_owned(), good.pointer(way).unwrap().clone());
                map.insert("more".to_owned(), json!(1));
                try_this(&bad, format!("{parent} has more"));
            }
        }
        // Whole events gone, twice, or in another order.
        let count = good["puzzle"]["events"].as_array().unwrap().len();
        for n in 0..count {
            for change in 0..3 {
                let mut bad = good.clone();
                let events = bad["puzzle"]["events"].as_array_mut().unwrap();
                match change {
                    0 => drop(events.remove(n)),
                    1 => events.insert(n, events[n].clone()),
                    _ => events.rotate_left(n + 1),
                }
                if bad != good {
                    let last = n + 1 == count && change == 0;
                    let why = if last {
                        "the last event is missing"
                    } else {
                        "events"
                    };
                    try_this(&bad, format!("{why}: {n}, {change}"));
                }
            }
        }
    }
    assert!(refused > 1000, "{refused} refused");
    // Only the names of requests, when it was opened again, and a shorter history.
    let harmless = |why: &String| {
        let request = why.starts_with("/puzzle/events/") || why.starts_with("/puzzle/opened/");
        request && why.contains("/0 = \"")
            || why == "/puzzle/opened/1/1 = 0"
            || why.starts_with("the last event is missing")
    };
    let odd: Vec<&String> = taken.iter().filter(|why| !harmless(why)).collect();
    assert!(odd.is_empty(), "{odd:#?}");
    assert!(taken.len() > 20, "{}", taken.len());
}

/// P10, P12: an ordinary match cannot take the place of a puzzle, and a file of the
/// first version has none.
#[test]
fn puzzles_are_only_where_they_belong() {
    let here = Rig::new();
    let m = here.local(plain(), Value::Null);
    let text = save(&here);
    let there = Rig::new();
    let loaded = there.host().load(ME, text.replace(&m, "puz-1")).unwrap();
    assert_eq!((loaded.matches.added.len(), loaded.unreadable), (0, 1));

    let _ = busy(&here);
    let text = save(&here);
    let (first, rest) = text.split_once('\n').unwrap();
    let old = r#"{"format":"thien-ky-saved","version":1,"matches":4,"studies":0}"#;
    let loaded = there.host().load(ME, format!("{old}\n{rest}")).unwrap();
    assert_eq!((loaded.matches.added.len(), loaded.unreadable), (1, 3));
    assert!(loaded.puzzles.added.is_empty());
    for bad in [
        first.replace(",\"puzzles\":3", ""),
        first.replace("\"catalog\"", "\"other\""),
        first.replace("\"puzzles\":3", "\"puzzles\":\"3\""),
    ] {
        assert_ne!(bad, first);
        let result = there.host().load(ME, format!("{bad}\n{rest}"));
        assert!(matches!(result, Err(StoreError::NotSaved)), "{bad}");
    }
}

/// Another day's Host may prefer another hint. It only has to be right.
#[test]
fn any_right_hint_is_taken_from_a_file() {
    let here = Rig::new();
    let mut choices = all().iter().filter_map(|p| {
        let (solution, mut played) = (p.solution().unwrap(), Vec::new());
        let &key = solution.answers(&played).first()?;
        played.push(key);
        played.push(solution.reply(&played)?);
        (solution.answers(&played).len() > 1).then_some(p)
    });
    let mut s = Solver::new(&here, choices.next().unwrap());
    let _ = s.act(&s.answers()[0].clone());
    let (answers, wrong) = (s.answers(), s.wrong());
    let _ = s.act("move");
    let text = save(&here);
    let given = |uci: &str| format!(r#"{{\"uci\":\"{uci}\"}}"#);
    assert_eq!(text.matches(&given(&answers[0])).count(), 1);
    for (uci, added) in [(&answers[1], 1), (&wrong[0], 0)] {
        let there = Rig::new();
        let changed = text.replace(&given(&answers[0]), &given(uci));
        let loaded = there.host().load(ME, changed).unwrap();
        assert_eq!(loaded.puzzles.added.len(), added, "{uci}");
    }
}
