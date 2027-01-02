//! Saving all matches as a text and loading them back, elsewhere or here. What
//! is stored must never get lost or change by it, whatever the text says.
mod common;

use std::{num::NonZeroU64, sync::Arc, time::Duration};

use common::*;
use serde_json::{json, Value};
use tk_host::{Loaded, Saving, Seats, Sorted, StoreError, TkEngines};
use tk_search_api::Budget;

const STUDY: &str = "[Result \"1-0\"]\n\n1. e4 (1. d4 d5) e5 2. Nf3 1-0\n";

fn rig() -> Rig {
    let budget = Budget::Nodes(NonZeroU64::new(300).unwrap());
    Rig::with(Some(Arc::new(TkEngines::with_budget(budget))))
}

fn save(rig: &Rig) -> Saving {
    rig.host().save(ME).unwrap()
}

fn load(rig: &Rig, text: &str) -> Loaded {
    rig.host().load(ME, text.to_owned()).unwrap()
}

fn ids(text: &str, kind: &str) -> Vec<String> {
    let lines = text
        .lines()
        .skip(1)
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let id = |line: Value| Some(line.get(kind)?["id"].as_str()?.to_owned());
    lines.filter_map(id).collect()
}

fn known(text: &str) -> Loaded {
    let sorted = |kind| Sorted {
        known: ids(text, kind),
        ..Sorted::default()
    };
    Loaded {
        matches: sorted("match"),
        studies: sorted("study"),
        puzzles: sorted("puzzle"),
        unreadable: 0,
    }
}

fn added(text: &str) -> Loaded {
    let Loaded {
        mut matches,
        mut studies,
        mut puzzles,
        ..
    } = known(text);
    for sorted in [&mut matches, &mut studies, &mut puzzles] {
        sorted.added = std::mem::take(&mut sorted.known);
    }
    Loaded {
        matches,
        studies,
        puzzles,
        unreadable: 0,
    }
}

fn settled(rig: &Rig, m: &str) -> Value {
    for _ in 0..4000 {
        let s = rig.snapshot(m);
        let mine = s["controlled_sides"].as_array().unwrap();
        let waits = !mine.contains(&s["side_to_move"]) || !s["draw_offer"].is_null();
        if !s["outcome"].is_null() || s["paused"] == true || mine.len() == 2 || !waits {
            return s;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the machine does not move");
}

/// Every kind of thing that can happen in a match, in matches that ended and
/// in others that did not.
fn busy(rig: &Rig, matches: usize, dice: &mut Dice) -> Vec<String> {
    let mut all = Vec::new();
    for n in 0..matches {
        let mode = match n % 4 {
            0 => machine("white", "auto"),
            1 => machine("black", "easy"),
            _ => json!({"type": "local"}),
        };
        let policy = if n % 3 == 0 { fide() } else { relaxed() };
        let time = if n % 2 == 0 {
            minutes(5, 2)
        } else {
            Value::Null
        };
        let m = rig.create(mode, policy, time);
        for _ in 0..dice.roll(60) {
            let s = settled(rig, &m);
            let on_turn = s["side_to_move"].as_str().unwrap();
            let moves = s["legal_moves"].as_array().unwrap();
            if s["paused"] == true {
                let _ = rig.act(&m, on_turn, simple("resume"));
                continue;
            }
            if moves.is_empty() {
                break;
            }
            let uci = moves[dice.roll(moves.len())].as_str().unwrap();
            let command = match dice.roll(24) {
                0 => simple("undo"),
                1 => simple("pause"),
                2 => simple("offer_draw"),
                3 => claim("threefold", Some(uci)),
                4 if dice.roll(5) == 0 => simple("resign"),
                _ => play(uci),
            };
            rig.time.pass(dice.roll(3000) as u64);
            // Some of them are refused, which is as good.
            let _ = rig.act(&m, on_turn, command);
        }
        settled(rig, &m);
        all.push(m);
    }
    let answer = rig.ask(ME, json!({"type": "import_pgn", "pgn": STUDY}));
    assert_eq!(answer["type"], "imported_study", "{answer}");
    all
}

/// Apart from the number of the clock sample, which has to grow.
fn seen(rig: &Rig, m: &str) -> Value {
    let mut s = rig.snapshot(m);
    if s["clock"].is_object() {
        s["clock"]["sample_seq"] = Value::Null;
    }
    s
}

#[test]
fn everything_arrives_elsewhere_as_it_was() {
    let here = rig();
    let all = busy(&here, 24, &mut Dice(4711));
    let saved = save(&here);
    assert_eq!((saved.matches, saved.studies), (24, 1));
    assert_eq!(saved.left_out, 0);
    let ended = all.iter().filter(|m| !seen(&here, m)["outcome"].is_null());
    assert!((3..=21).contains(&ended.count()), "not much of a test");

    // Another computer, where the player has another name.
    let there = rig();
    let loaded = there.host().load("somebody", saved.text.clone()).unwrap();
    assert_eq!(loaded, added(&saved.text));
    let again = there.host().save("somebody").unwrap();
    assert_eq!(again, saved);
    let nobody = there.host().save(ME).unwrap();
    assert_eq!((nobody.matches, nobody.studies), (0, 0));

    // And back into an empty place under the old name: it goes on from there,
    // also after a restart, and old requests still get their old answers.
    let mut back = rig();
    let old = back.message(json!({"type": "import_pgn", "pgn": STUDY}));
    assert_eq!(load(&back, &saved.text), added(&saved.text));
    for restarted in [false, true] {
        if restarted {
            back.restart();
        }
        for m in &all {
            assert_eq!(seen(&back, m), seen(&here, m));
        }
    }
    for line in saved
        .text
        .lines()
        .filter(|line| line.contains("\"events\""))
    {
        for request in requests(&serde_json::from_str(line).unwrap()) {
            let answer = back.call(ME, &request);
            assert_eq!(answer["type"], "receipt", "{request}");
            assert_eq!(answer, here.call(ME, &request));
        }
    }
    assert_eq!(back.call(ME, &old)["type"], "imported_study");
    let open = all.iter().find(|m| {
        let s = seen(&back, m);
        s["outcome"].is_null() && s["paused"] == false
    });
    let s = back.snapshot(open.unwrap());
    let uci = s["legal_moves"][0].as_str().unwrap();
    let side = s["side_to_move"].as_str().unwrap();
    let answer = back.act(open.unwrap(), side, play(uci));
    assert_eq!(answer["type"], "receipt", "{answer}");
}

#[test]
fn loading_it_again_changes_nothing() {
    let rig = rig();
    busy(&rig, 12, &mut Dice(99));
    let saved = save(&rig);
    for _ in 0..2 {
        assert_eq!(load(&rig, &saved.text), known(&saved.text));
        assert_eq!(save(&rig), saved);
    }
    // The same things twice in one file are there only once, too.
    let twice: String = saved
        .text
        .lines()
        .skip(1)
        .fold(saved.text.clone(), |text, line| text + line + "\n");
    let elsewhere = Rig::new();
    let loaded = load(&elsewhere, &twice);
    assert_eq!(loaded.matches.added, loaded.matches.known);
    assert_eq!(save(&elsewhere), saved);
}

#[test]
fn a_match_goes_on_where_the_file_knows_more() {
    let (phone, desk) = (Rig::new(), Rig::new());
    let m = phone.local(relaxed(), minutes(5, 0));
    phone.play(&m, "e2e4 e7e5");
    let early = save(&phone).text;
    load(&desk, &early);
    // It is open here, with its clock running.
    desk.snapshot(&m);
    desk.time.pass(7000);
    assert_eq!(left(&desk.snapshot(&m)).0, 293_000);
    // Far more samples of the clock than the other Host has handed out.
    for _ in 0..5000 {
        desk.snapshot(&m);
    }
    let last = desk.snapshot(&m)["clock"]["sample_seq"].as_u64();

    phone.time.pass(20_000);
    phone.play(&m, "g1f3");
    phone.act(&m, "black", simple("undo"));
    phone.play(&m, "f1c4 b8c6");
    let late = save(&phone).text;
    let loaded = load(&desk, &late);
    assert_eq!(loaded.matches.continued, [m.as_str()]);
    assert!(desk.snapshot(&m)["clock"]["sample_seq"].as_u64() > last);
    assert_eq!(seen(&desk, &m), seen(&phone, &m));
    // All but how many clock samples were handed out, and that only grows.
    let count = |text: &str| {
        let (_, after) = text.split_once("\"samples\":").unwrap();
        let digits = after.split(',').next().unwrap();
        (digits.parse::<u64>().unwrap(), text.replace(digits, ""))
    };
    let (more, text) = count(&save(&desk).text);
    let (fewer, same) = count(&late);
    assert!(more > fewer);
    assert_eq!(text, same);
    desk.play(&m, "d1h5");

    // The older file does not take anything back.
    let before = save(&desk).text;
    assert_eq!(load(&desk, &early), known(&early));
    assert_eq!(load(&desk, &late), known(&late));
    assert_eq!(save(&desk).text, before);
}

#[test]
fn what_went_on_otherwise_stays_as_it_is() {
    let (phone, desk) = (Rig::new(), Rig::new());
    let m = phone.local(relaxed(), Value::Null);
    phone.play(&m, "e2e4");
    load(&desk, &save(&phone).text);
    phone.play(&m, "e7e5 g1f3 b8c6");
    desk.play(&m, "c7c5");
    let (theirs, mine) = (save(&phone).text, save(&desk).text);
    let loaded = load(&desk, &theirs);
    assert_eq!(loaded.matches.different, [m.as_str()]);
    assert_eq!(save(&desk).text, mine);
    assert_eq!(load(&phone, &mine).matches.different, [m.as_str()]);
    assert_eq!(save(&phone).text, theirs);

    // A match of somebody else is not touched and not given away either.
    let loaded = desk.host().load("stranger", theirs).unwrap();
    assert_eq!(loaded.matches.different, [m.as_str()]);
    let peek = json!({"type": "get_snapshot", "match_id": m});
    assert_eq!(desk.ask("stranger", peek)["code"], "not_found");
}

#[test]
fn it_says_what_it_leaves_out() {
    let rig = Rig::new();
    let m = rig.local(plain(), Value::Null);
    let other = rig.local(plain(), Value::Null);
    rig.host()
        .set_seats(&m, "friend", Some(Seats::BOTH))
        .unwrap();
    // Only looking on is no reason.
    assert_eq!(save(&rig).left_out, 0);
    let body = command_body(&m, 0, "white", play("e2e4"));
    assert_eq!(rig.ask("friend", body)["type"], "receipt");
    let saved = save(&rig);
    assert_eq!((saved.matches, saved.left_out), (1, 1));
    assert_eq!(ids(&saved.text, "match"), [other]);
}

#[test]
fn only_files_of_saved_matches_are_read() {
    let rig = Rig::new();
    rig.local(plain(), Value::Null);
    let before = save(&rig).text;
    let first = |version: &str| {
        format!(r#"{{"format":"thien-ky-saved","version":{version},"matches":0,"studies":0}}"#)
    };
    for text in [
        "",
        "\n",
        "1. e4 e5",
        "{}",
        "[]",
        &before[1..],
        &first("0"),
        &first("\"1\""),
    ] {
        let result = rig.host().load(ME, text.to_owned());
        assert!(matches!(result, Err(StoreError::NotSaved)), "{text}");
    }
    let newer = first("3").replace("studies", "endgames");
    let result = rig.host().load(ME, newer);
    assert!(matches!(result, Err(StoreError::SavedByNewer)));
    // The second version has puzzles, and says so.
    let result = rig.host().load(ME, first("2"));
    assert!(matches!(result, Err(StoreError::NotSaved)));
    assert_eq!(load(&rig, &first("1")), Loaded::default());
    assert_eq!(save(&rig).text, before);
}

#[test]
fn damage_costs_only_what_is_damaged() {
    let here = Rig::new();
    for moves in ["e2e4 e7e5", "d2d4", "c2c4 c7c5 b1c3"] {
        let m = here.local(relaxed(), minutes(1, 0));
        here.play(&m, moves);
    }
    let text = save(&here).text;
    let all = ids(&text, "match");
    // A download that broke off.
    let there = Rig::new();
    let cut = &text[..text.len() - 40];
    let loaded = load(&there, cut);
    assert_eq!(
        (&loaded.matches.added[..], loaded.unreadable),
        (&all[..2], 1)
    );
    let two_lines = text.match_indices('\n').nth(1).unwrap().0;
    let there = Rig::new();
    let loaded = load(&there, &text[..two_lines]);
    assert_eq!(
        (&loaded.matches.added[..], loaded.unreadable),
        (&all[..1], 2)
    );

    for (from, to) in [
        ("\"move\":\"d2d4\"", "\"move\":\"d2d5\""),
        ("\"move\":\"d2d4\"", "\"move\":\"d2d4\",\"more\":1"),
        ("\"move\":\"d2d4\"", "\"move\":\"d2d4\",\"undone\":1"),
        ("\"move\":\"d2d4\"", "\"move\":\"d2d4\",\"by_host\":true"),
        (
            "\"move\":\"d2d4\"",
            "\"move\":\"d2d4\",\"reason\":\"checkmate\",\"winner\":\"white\"",
        ),
        // The clock of somebody who is not on turn, one that overflows, none.
        ("[60000,60000,\"black\"", "[60000,60000,\"white\""),
        (
            "\"left\":[60000,60000]",
            "\"left\":[60000,9007199254740991]",
        ),
        ("\"left\":[60000,60000]", "\"left\":null"),
        ("\"left\":[60000,60000]", "\"left\":[50000,60000]"),
        ("\"left\":[60000,60000]", "\"left\":[60000,70000]"),
        // Numbers of clock samples that come twice, or will.
        ("\"black\",2]", "\"black\",0]"),
        ("\"samples\":1024", "\"samples\":2"),
        (
            "{\\\"type\\\":\\\"create\\\"}",
            "{\\\"type\\\":\\\"start\\\"}",
        ),
        // The same request in another spelling would get no receipt.
        ("\"{\\\"as_side", "\"{ \\\"as_side"),
    ] {
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let bad = lines[2].replace(from, to);
        assert_ne!(bad, lines[2], "{from}");
        let there = Rig::new();
        let loaded = load(&there, &text.replace(&lines[2], &bad));
        assert_eq!(loaded.unreadable, 1, "{to}");
        assert_eq!(loaded.matches.added, [all[0].clone(), all[2].clone()]);
    }
}

/// Files that somebody, or some disk, has changed anywhere. Whatever is taken
/// from them has to be a whole match, and what is here stays.
#[test]
fn no_file_can_do_harm() {
    let here = rig();
    busy(&here, 6, &mut Dice(7));
    let mine = save(&here).text;
    let first = mine.lines().next().unwrap().len() + 1;
    let mut dice = Dice(20_270_102);
    let mut taken = 0;
    for _ in 0..250 {
        let mut bytes = mine.clone().into_bytes();
        for _ in 0..1 + dice.roll(4) {
            let at = first + dice.roll(bytes.len() - first);
            match dice.roll(4) {
                0 => drop(bytes.remove(at)),
                1 => bytes.insert(at, b"0123456789,:\"{}[]tn-"[dice.roll(20)]),
                2 => bytes[at] = b"0123456789abcdefgh\"\\"[dice.roll(20)],
                _ => bytes[at] ^= 1,
            }
        }
        let text = String::from_utf8(bytes).unwrap();
        let there = Rig::new();
        let loaded = load(&there, &text);
        let saved = save(&there);
        assert_eq!(saved.left_out, 0);
        assert_eq!(saved.matches, loaded.matches.added.len());
        for m in &loaded.matches.added {
            there.snapshot(m);
        }
        let changed = |line: &&str| !mine.contains(*line);
        taken += saved.text.lines().skip(1).filter(changed).count();
        let _ = load(&here, &text);
    }
    // Hardly any change makes another match that could have been played.
    assert!(taken > 0, "not much of a test");
    let now = save(&here).text;
    for line in mine.lines().skip(1) {
        // All of the match, up to its last event. A file may know more.
        let all = line.split("\"events\"").nth(1).unwrap_or(line);
        assert!(now.contains(all.trim_end_matches("]}}")));
    }
}

/// What was taken back has been played as well, and its request can come again.
#[test]
fn damage_to_what_was_taken_back_is_damage_too() {
    let here = Rig::new();
    let m = here.local(relaxed(), Value::Null);
    here.play(&m, "e2e4");
    here.act(&m, "white", simple("undo"));
    here.play(&m, "d2d4");
    let text = save(&here).text;
    let was = r#""move":"e2e4""#;
    assert_eq!(text.matches(was).count(), 1);
    for now in [
        // Illegal; legal, but not what the request says; none.
        r#""move":"e2e5""#,
        r#""move":"e2e3""#,
        r#""paused":false"#,
    ] {
        let there = Rig::new();
        let loaded = load(&there, &text.replace(was, now));
        assert_eq!((loaded.matches.added.len(), loaded.unreadable), (0, 1));
    }
}

/// Every command in this match, as it was sent, and the creation.
fn requests(saved: &Value) -> Vec<Value> {
    let m = &saved["match"];
    let create = json!({
        "version": 1, "type": "create_match",
        "request_id": m["request_id"], "settings": m["settings"],
    });
    let commands = m["events"].as_array().unwrap().iter().filter_map(|e| {
        let mut body: Value = serde_json::from_str(e["body"].as_str()?).ok()?;
        body["version"] = json!(1);
        body["type"] = json!("command");
        body["match_id"] = m["id"].clone();
        body["request_id"] = e.get("request_id")?.clone();
        Some(body)
    });
    std::iter::once(create).chain(commands).collect()
}

/// What is taken from a file works like a match that was played here: all old
/// requests get their receipts, and new matches can begin.
fn wholly_usable(rig: &Rig, saved: &Value) -> Result<(), String> {
    for (n, request) in requests(saved).iter().enumerate() {
        // What is no request at all has never been one either.
        let (sender, answer) = std::sync::mpsc::channel();
        let sent = rig
            .host()
            .submit_wire(ME, request.to_string().as_bytes(), move |text| {
                let _ = sender.send(text);
            });
        let answer = sent.map_or("none".to_owned(), |()| answer.recv().unwrap());
        if !answer.contains(r#""type":"receipt""#) {
            return Err(format!("request {n}: {answer}"));
        }
    }
    let id = saved["match"]["id"].as_str().unwrap();
    let s = settled(rig, id);
    let pgn = json!({"type": "export_pgn", "match_id": id, "expected_rev": s["rev"]});
    let create = create(machine("white", "auto"), relaxed(), Value::Null);
    for ask in [pgn, create] {
        let answer = rig.ask(ME, ask);
        if answer["type"] == "error" {
            return Err(answer.to_string());
        }
    }
    Ok(())
}

/// The ways to all values in there, also in the text of a `body`.
fn leaves(at: &Value, way: &str, all: &mut Vec<String>) {
    match at {
        Value::Object(map) => map
            .iter()
            .for_each(|(key, v)| leaves(v, &format!("{way}/{key}"), all)),
        Value::Array(list) => (0..)
            .zip(list)
            .for_each(|(n, v): (usize, _)| leaves(v, &format!("{way}/{n}"), all)),
        _ => all.push(way.to_owned()),
    }
}

/// The same with each `body` as an object, and back.
fn opened(saved: &str) -> Value {
    let mut saved: Value = serde_json::from_str(saved).unwrap();
    for e in saved["match"]["events"].as_array_mut().unwrap() {
        e["body"] = serde_json::from_str(e["body"].as_str().unwrap()).unwrap();
    }
    saved
}

fn closed(mut saved: Value) -> Value {
    for e in saved["match"]["events"].as_array_mut().unwrap() {
        e["body"] = Value::String(e["body"].to_string());
    }
    saved
}

/// One value after the other is wrong, missing, or too much. Such a match is
/// refused, or the change says something that could have been so.
#[test]
fn a_match_is_taken_only_if_it_could_have_been_played() {
    let here = rig();
    let all = busy(&here, 12, &mut Dice(31));
    for m in &all[..4] {
        // So that they count for the practice points.
        let _ = here.act(m, "white", simple("resign"));
        let _ = here.act(m, "black", simple("resign"));
    }
    let text = save(&here).text;
    let there = rig();
    let mut dice = Dice(5);
    let (mut taken, mut refused, mut wrong) = (0, 0, Vec::new());
    for line in text.lines().filter(|line| line.contains("\"events\"")) {
        let good = opened(line);
        let mut ways = Vec::new();
        leaves(&good, "", &mut ways);
        for (n, way) in ways.iter().enumerate() {
            // All of the short ones, and some of each long one.
            if ways.len() > 200 && dice.roll(ways.len() / 200 + 1) > 0 {
                continue;
            }
            let (parent, key) = way.rsplit_once('/').unwrap();
            let others = [
                json!("invalid"),
                json!("e2e5"),
                json!("white"),
                json!("undo"),
                json!(-1),
                json!(1),
                json!(1.5),
                json!(99_999_999_999_u64),
                json!(true),
                json!(false),
                json!(null),
                json!([]),
            ];
            let mut bad = good.clone();
            let change = match dice.roll(others.len() + 2) {
                pick if pick < others.len() => {
                    *bad.pointer_mut(way).unwrap() = others[pick].clone();
                    others[pick].to_string()
                }
                pick => match bad.pointer_mut(parent).unwrap() {
                    Value::Object(map) if pick == others.len() => {
                        map.remove(key);
                        "nothing".to_owned()
                    }
                    Value::Object(map) => {
                        map.insert("more".to_owned(), json!(1));
                        "more".to_owned()
                    }
                    _ => continue,
                },
            };
            if bad == good || way.ends_with("/id") {
                continue;
            }
            // Under a name of its own, so that one Host can take them all.
            let id = format!("m-{}-{n}", dice.roll(1 << 40));
            bad["match"]["id"] = json!(id);
            if !way.starts_with("/match/request_id") {
                bad["match"]["request_id"] = json!(id);
            }
            let bad = closed(bad);
            let first = text.lines().next().unwrap();
            let one = first.replace(
                "\"matches\":12,\"studies\":1",
                "\"matches\":1,\"studies\":0",
            );
            let loaded = load(&there, &format!("{one}\n{bad}\n"));
            if loaded.unreadable == 1 {
                refused += 1;
                continue;
            }
            assert_eq!(loaded.matches.added, [id.as_str()], "{way} = {change}");
            taken += 1;
            if let Err(e) = wholly_usable(&there, &bad) {
                wrong.push(format!("{way} = {change}: {e}"));
            }
            there.host().delete_match(&id).unwrap();
        }
    }
    assert!(
        refused > 500 && taken > 20,
        "{refused} refused, {taken} taken"
    );
    assert!(
        wrong.is_empty(),
        "{} of {taken} taken are wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
