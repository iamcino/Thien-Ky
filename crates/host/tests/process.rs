//! The `tk-host` program itself: standard input and output, sudden death, and
//! two processes on one file.
mod common;

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use common::*;
use serde_json::{json, Value};

struct Program {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
}

impl Program {
    fn start(db: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tk-host"))
            .arg("--db")
            .arg(db)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let (sender, output) = mpsc::channel();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                let _ = sender.send(serde_json::from_str(&line).unwrap());
            }
        });
        Self {
            input: child.stdin.take(),
            child,
            output,
        }
    }

    fn write(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn read(&self) -> Value {
        let answer = self.output.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(Schema::wire().response(&answer), "{answer}");
        answer
    }

    fn call(&mut self, message: &Value) -> Value {
        self.write(&message.to_string());
        self.read()
    }

    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

fn message(id: &str, mut body: Value) -> Value {
    body["version"] = json!(1);
    body["request_id"] = json!(id);
    body
}

fn new_match(id: &str) -> Value {
    message(
        id,
        create(json!({"type": "local"}), plain(), minutes(60, 1)),
    )
}

#[test]
fn a_killed_host_loses_no_commit_and_repeats_none() {
    let folder = Folder::new();
    let mut program = Program::start(&folder.db());
    let m = id(&program.call(&new_match("c")));
    let mut receipts = Vec::new();
    let moves = quiet_game(20);
    for (n, uci) in moves.split(' ').enumerate() {
        let side = ["white", "black"][n % 2];
        let command = message(
            &format!("p{n}"),
            command_body(&m, n as u64, side, play(uci)),
        );
        // Killed at some point before, during or after the commit.
        program.write(&command.to_string());
        std::thread::sleep(Duration::from_micros(n as u64 * 250));
        program.kill();
        program = Program::start(&folder.db());
        let receipt = program.call(&command);
        assert_eq!(receipt["snapshot"]["rev"], n as u64 + 1, "{receipt}");
        assert_eq!(
            receipt["snapshot"]["history"].as_array().unwrap().len(),
            n + 1
        );
        receipts.push((command, receipt));
    }
    let numbers: Vec<u64> = receipts
        .iter()
        .map(|(_, r)| r["snapshot"]["clock"]["sample_seq"].as_u64().unwrap())
        .collect();
    assert!(numbers.windows(2).all(|w| w[0] < w[1]));
    for (command, receipt) in &receipts {
        assert_eq!(&program.call(command), receipt);
    }
    program.kill();
}

#[test]
fn skips_what_it_cannot_answer_and_closes_cleanly() {
    let folder = Folder::new();
    let mut program = Program::start(&folder.db());
    program.write("hello");
    program.write(&"x".repeat(5_000_000));
    program.write(r#"{"version":3,"type":"nothing","request_id":"bad"}"#);
    assert_eq!(program.read()["code"], "invalid_request");

    // Input may end right after the last request.
    for n in 0..20 {
        program.write(&new_match(&format!("c{n}")).to_string());
    }
    drop(program.input.take());
    for _ in 0..20 {
        assert_eq!(program.read()["type"], "receipt");
    }
    assert!(program.child.wait().unwrap().success());
    let mut errors = String::new();
    let mut stderr = program.child.stderr.take().unwrap();
    stderr.read_to_string(&mut errors).unwrap();
    assert_eq!(errors.lines().count(), 2, "{errors}");
}

#[test]
fn one_process_per_database() {
    let folder = Folder::new();
    let mut first = Program::start(&folder.db());
    first.call(&new_match("c"));
    let mut second = Program::start(&folder.db());
    assert_eq!(second.child.wait().unwrap().code(), Some(2));
    first.kill();
    let mut third = Program::start(&folder.db());
    assert_eq!(third.call(&new_match("c"))["type"], "receipt");
    third.kill();
}

#[test]
fn a_flag_falls_without_anyone_asking() {
    let folder = Folder::new();
    let mut program = Program::start(&folder.db());
    let body = create(
        json!({"type": "local"}),
        plain(),
        json!({"initial_ms": 60, "increment_ms": 0}),
    );
    let m = id(&program.call(&message("c", body)));
    std::thread::sleep(Duration::from_millis(400));
    program.kill(); // No request came after the flag, so only the Host can have written it.
    let mut program = Program::start(&folder.db());
    let read = message("g", json!({"type": "get_snapshot", "match_id": m}));
    let s = program.call(&read)["snapshot"].clone();
    assert_eq!(
        (&s["rev"], &s["outcome"]["reason"]),
        (&json!(1), &json!("timeout"))
    );
    program.kill();
}

#[test]
fn nobody_has_to_read_the_errors() {
    let folder = Folder::new();
    let mut program = Program::start(&folder.db());
    drop(program.child.stderr.take());
    program.write("hello");
    assert_eq!(program.call(&new_match("c"))["type"], "receipt");
    program.kill();
}

#[test]
fn a_client_that_stops_reading_does_not_stop_the_host() {
    let folder = Folder::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tk-host"))
        .arg("--db")
        .arg(folder.db())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let time = json!({"initial_ms": 1500, "increment_ms": 0});
    let body = create(json!({"type": "local"}), plain(), time);
    writeln!(input, "{}", message("c", body)).unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let m = id(&serde_json::from_str(&line).unwrap());
    // Far more answers than a pipe holds, and nobody takes them out.
    let read = message("g", json!({"type": "get_snapshot", "match_id": m}));
    let flood = std::thread::spawn(move || while writeln!(input, "{read}").is_ok() {});
    std::thread::sleep(Duration::from_millis(3000));
    child.kill().unwrap();
    child.wait().unwrap();
    flood.join().unwrap();
    // The flag fell all the same.
    let mut program = Program::start(&folder.db());
    let read = message("g", json!({"type": "get_snapshot", "match_id": m}));
    let s = program.call(&read)["snapshot"].clone();
    assert_eq!(
        (&s["rev"], &s["outcome"]["reason"]),
        (&json!(1), &json!("timeout"))
    );
    program.kill();
}

/// Real clocks, short enough that the machine would lose on time if it did not
/// look at them.
#[test]
fn the_machine_plays_every_level_on_a_real_clock() {
    std::thread::scope(|scope| {
        for level in ["easy", "medium", "hard", "auto", "sovereign"] {
            for (human, first) in [("white", 0), ("black", 1)] {
                scope.spawn(move || {
                    let folder = Folder::new();
                    let mut program = Program::start(&folder.db());
                    let time = json!({"initial_ms": 15_000, "increment_ms": 0});
                    let body = create(machine(human, level), plain(), time);
                    let m = id(&program.call(&message("c", body)));
                    let moves = quiet_game(24);
                    let mut asked = 0;
                    let mut reach = |program: &mut Program, plies: usize| loop {
                        asked += 1;
                        let read = json!({"type": "get_snapshot", "match_id": m});
                        let s = program.call(&message(&format!("g{asked}"), read));
                        let s = s["snapshot"].clone();
                        let over = s["outcome"].is_object();
                        assert_ne!(s["outcome"]["reason"], "timeout", "{level} {human}");
                        if over || s["history"].as_array().unwrap().len() >= plies {
                            return s;
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    };
                    let mut s = reach(&mut program, first);
                    for n in 0..12 {
                        // Playing like this, one is mated soon.
                        if s["outcome"].is_object() {
                            break;
                        }
                        // Any legal move will do; the list tells which are.
                        let legal: Vec<&str> = s["legal_moves"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|mv| mv.as_str().unwrap())
                            .collect();
                        let uci = moves
                            .split(' ')
                            .find(|uci| legal.contains(uci))
                            .unwrap_or(legal[0]);
                        let command = command_body(&m, rev(&s), human, play(uci));
                        let answer = program.call(&message(&format!("p{n}"), command));
                        assert_eq!(answer["type"], "receipt", "{answer}");
                        s = reach(&mut program, first + 2 * (n + 1));
                    }
                    let machine_ms = if human == "white" {
                        left(&s).1
                    } else {
                        left(&s).0
                    };
                    assert!(machine_ms > 3_000, "{level} {human}: {machine_ms}");
                    program.kill();
                });
            }
        }
    });
}

#[test]
fn a_host_killed_while_the_machine_thinks_lets_it_move_once() {
    let folder = Folder::new();
    let mut program = Program::start(&folder.db());
    let body = create(machine("white", "sovereign"), plain(), minutes(1, 0));
    let m = id(&program.call(&message("c", body)));
    let command = message("p", command_body(&m, 0, "white", play("e2e4")));
    let receipt = program.call(&command);
    std::thread::sleep(Duration::from_millis(200));
    program.kill();

    let mut program = Program::start(&folder.db());
    let mut asked = 0;
    let mut look = |program: &mut Program| {
        asked += 1;
        let read = json!({"type": "get_snapshot", "match_id": m});
        program.call(&message(&format!("g{asked}"), read))["snapshot"].clone()
    };
    let mut s = look(&mut program);
    assert_eq!((rev(&s), &s["side_to_move"]), (1, &json!("black")));
    while rev(&s) == 1 {
        std::thread::sleep(Duration::from_millis(5));
        s = look(&mut program);
    }
    assert_eq!(program.call(&command), receipt);
    std::thread::sleep(Duration::from_millis(200));
    let s = look(&mut program);
    assert_eq!((rev(&s), &s["side_to_move"]), (2, &json!("white")));
    program.kill();
}
