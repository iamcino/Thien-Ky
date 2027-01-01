//! The real program, talked to over pipes as a chess program would.
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use tk_protocol::Move;
use tk_rules::{Game, Position};

const PATIENCE: Duration = Duration::from_secs(20);

struct Engine {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<String>,
}

impl Engine {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tk-uci"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let (send, output) = mpsc::channel();
        thread::spawn(move || {
            lines
                .map_while(Result::ok)
                .all(|line| send.send(line).is_ok())
        });
        Self {
            child,
            input,
            output,
        }
    }

    fn say(&mut self, text: &str) {
        self.raw(format!("{text}\n").as_bytes());
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.input.as_mut().unwrap().write_all(bytes).unwrap();
    }

    /// Lines up to and including the first that starts with `word`.
    #[track_caller]
    fn until(&mut self, word: &str) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let line = self
                .output
                .recv_timeout(PATIENCE)
                .unwrap_or_else(|_| panic!("no {word} after {lines:?}"));
            assert!(
                ["id ", "option ", "uciok", "readyok", "info ", "bestmove "]
                    .iter()
                    .any(|known| line.starts_with(known)),
                "not UCI: {line}"
            );
            let done = line.starts_with(word);
            lines.push(line);
            if done {
                return lines;
            }
        }
    }

    #[track_caller]
    fn best(&mut self) -> String {
        let lines = self.until("bestmove ");
        let words: Vec<&str> = lines.last().unwrap().split(' ').collect();
        assert!(words.len() == 2 || words.len() == 4 && words[2] == "ponder");
        words[1].to_owned()
    }

    /// Everything still to come, once the program has ended by itself.
    fn finish(mut self) -> Vec<String> {
        let started = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(started.elapsed() < PATIENCE, "does not end");
            thread::sleep(Duration::from_millis(5));
        };
        assert!(status.success(), "{status}");
        let mut errors = String::new();
        let mut stderr = self.child.stderr.take().unwrap();
        stderr.read_to_string(&mut errors).unwrap();
        assert_eq!(errors, "");
        self.output.iter().collect()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn introduces_itself() {
    let mut engine = Engine::start();
    engine.say("uci");
    let lines = engine.until("uciok");
    assert!(lines[0].starts_with("id name Thien Ky "));
    assert!(lines.contains(&"id author Cino".to_owned()));
    for option in ["Hash", "Threads", "Move Overhead"] {
        let start = format!("option name {option} type spin default ");
        assert!(lines.iter().any(|line| line.starts_with(&start)));
    }
    engine.say("isready");
    engine.until("readyok");
    engine.say("quit");
    assert!(engine.finish().is_empty());
}

#[test]
fn plays_a_whole_game_against_itself() {
    let mut engine = Engine::start();
    let mut game = Game::new(tk_protocol::Ruleset::CasualV1);
    let mut moves = String::new();
    engine.say("ucinewgame");
    while game.outcome().is_none() && game.moves().len() < 120 {
        engine.say(&format!("position startpos moves{moves}"));
        engine.say("go nodes 400");
        let best = engine.best();
        let mv: Move = best.parse().unwrap();
        game.play(mv).unwrap();
        moves += &format!(" {best}");
    }
}

#[test]
fn info_lines_are_complete_and_agree_with_the_move() {
    let mut engine = Engine::start();
    engine.say("position fen 7k/8/8/8/8/8/R7/1R4K1 w - - 0 1");
    engine.say("go depth 6");
    let lines = engine.until("bestmove ");
    let info = &lines[lines.len() - 2];
    let words: Vec<&str> = info.split(' ').collect();
    for field in ["depth", "score", "nodes", "nps", "hashfull", "time", "pv"] {
        assert!(words.contains(&field), "{info}");
    }
    assert!(info.contains(" score mate 2 "), "{info}");
    let first = words[words.iter().position(|&w| w == "pv").unwrap() + 1];
    let best = format!("bestmove {first} ");
    assert!(lines.last().unwrap().starts_with(&best), "{lines:?}");

    engine.say("position fen 7k/R7/8/8/8/8/8/1R4K1 b - - 0 1");
    engine.say("go depth 6");
    let lines = engine.until("bestmove ");
    assert!(lines[lines.len() - 2].contains(" score mate -1 "));
}

#[test]
fn answers_0000_only_without_a_legal_move() {
    let mut engine = Engine::start();
    for (fen, score) in [
        ("R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1", "score mate 0"),
        ("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", "score cp 0"),
    ] {
        engine.say(&format!("position fen {fen}"));
        for go in ["go depth 3", "go movetime 10", "go wtime 100 btime 100"] {
            engine.say(go);
            let lines = engine.until("bestmove ");
            assert_eq!(lines.last().unwrap(), "bestmove 0000");
            assert!(lines[0].contains(score), "{lines:?}");
        }
    }
    // Drawn by rule, yet a move exists: the other program decides.
    engine.say("position fen 7k/8/5K2/8/8/8/8/R7 w - - 160 90");
    engine.say("go depth 4");
    assert_ne!(engine.best(), "0000");
    engine.say("position fen 7k/8/5K2/8/8/8/8/8 w - - 0 90");
    engine.say("go depth 4");
    assert_ne!(engine.best(), "0000");
}

/// A move for an older position must never be sent as if it were for the new one.
#[test]
fn a_position_it_cannot_read_leaves_nothing_to_play() {
    let mut engine = Engine::start();
    for bad in [
        "position startpos moves e2e5",
        "position startpos moves e2e4 e7e5 e1g1",
        "position fen 8/8/8/8/8/8/8/8 w - - 0 1",
        "position fen nonsense",
        "position",
    ] {
        engine.say("position startpos");
        engine.say("go nodes 50");
        assert_ne!(engine.best(), "0000");
        engine.say(bad);
        engine.say("go nodes 50");
        let lines = engine.until("bestmove ");
        assert!(lines[0].starts_with("info string ignored, position"));
        assert_eq!(lines.last().unwrap(), "bestmove 0000", "{bad}");
    }
}

#[test]
fn stop_ends_an_endless_search_at_once() {
    let mut engine = Engine::start();
    for go in ["go infinite", "go ponder wtime 1000 btime 1000", "go"] {
        engine.say("position startpos moves d2d4");
        engine.say(go);
        engine.until("info depth 5 ");
        // The search goes on, and the program still listens.
        engine.say("isready");
        engine.until("readyok");
        let started = Instant::now();
        engine.say(if go.contains("ponder") {
            "ponderhit"
        } else {
            "stop"
        });
        assert_ne!(engine.best(), "0000");
        assert!(started.elapsed() < Duration::from_millis(500));
    }
    // Nothing runs, so nothing may be answered.
    engine.say("stop");
    engine.say("stop");
    engine.say("isready");
    assert_eq!(engine.until("readyok"), ["readyok"]);
}

/// Even when the search has nothing left to do, `bestmove` waits for `stop`.
#[test]
fn an_endless_search_holds_its_answer() {
    let mut engine = Engine::start();
    for fen in [
        "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1",
        "R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1",
    ] {
        engine.say(&format!("position fen {fen}"));
        engine.say("go infinite");
        engine.until("info ");
        thread::sleep(Duration::from_millis(80));
        engine.say("isready");
        let lines = engine.until("readyok");
        assert!(lines.iter().all(|line| !line.starts_with("bestmove")));
        engine.say("stop");
        engine.best();
    }
}

#[test]
fn a_new_command_ends_the_search_before_it() {
    let mut engine = Engine::start();
    engine.say("position startpos");
    engine.say("go infinite");
    engine.say("position fen 6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1");
    engine.say("go depth 2");
    let first = engine.best();
    assert!(Position::start().is_legal(first.parse().unwrap()));
    assert_eq!(engine.best(), "d1d8");
    engine.say("go infinite");
    engine.say("setoption name Hash value 2");
    assert_eq!(engine.best(), "d1d8");
    engine.say("go infinite");
    engine.say("ucinewgame");
    assert_eq!(engine.best(), "d1d8");
}

/// The table is made before `readyok`, not on the clock of the first move.
#[test]
fn a_large_table_costs_no_thinking_time() {
    let mut engine = Engine::start();
    engine.say("setoption name Hash value 1024");
    engine.say("isready");
    engine.until("readyok");
    for _ in 0..2 {
        let started = Instant::now();
        engine.say("go movetime 40");
        engine.best();
        assert!(
            started.elapsed() < Duration::from_millis(140),
            "{:?}",
            started.elapsed()
        );
        engine.say("setoption name Clear Hash");
        engine.say("isready");
        engine.until("readyok");
    }
}

/// After `ponderhit` the clock given with `go ponder` counts, from that moment.
#[test]
fn ponderhit_goes_on_thinking_on_the_clock() {
    let mut engine = Engine::start();
    engine.say("position startpos moves e2e4 e7e5");
    engine.say("go ponder wtime 6000 btime 6000");
    engine.say("ponderhit");
    let started = Instant::now();
    let lines = engine.until("bestmove ");
    let took = started.elapsed();
    assert!(took > Duration::from_millis(60), "{took:?}");
    // It means to take far less, but a busy machine may hold it up.
    assert!(took < Duration::from_millis(6_000), "{took:?}");
    assert_ne!(lines.last().unwrap(), "bestmove 0000");
    engine.say("ponderhit");
    engine.say("isready");
    assert_eq!(engine.until("readyok"), ["readyok"], "one answer only");
    // Without a clock there is nothing to count, so it answers at once.
    engine.say("go ponder");
    engine.until("info depth 3 ");
    engine.say("ponderhit");
    assert_ne!(engine.best(), "0000");
}

#[test]
fn go_mate_ends_with_a_short_enough_mate() {
    let mut engine = Engine::start();
    engine.say("position fen 7k/8/8/8/8/8/R7/1R4K1 w - - 0 1");
    engine.say("go mate 2");
    let lines = engine.until("bestmove ");
    assert!(lines[lines.len() - 2].contains(" score mate 2 "));
}

#[test]
fn keeps_to_the_clock() {
    let mut engine = Engine::start();
    engine.say("position startpos moves e2e4 c7c5");
    for (go, most) in [
        ("go movetime 100", 100),
        ("go wtime 100 btime 100", 100),
        ("go wtime 1 btime 1", 1),
        ("go wtime 0 btime 0", 0),
        ("go wtime -30 btime -30 winc 0 binc 0", 0),
        ("go wtime 300 btime 300 movestogo 1", 300),
        ("go movetime 1", 1),
    ] {
        let started = Instant::now();
        engine.say(go);
        assert_ne!(engine.best(), "0000");
        // Room for slow test machines.
        assert!(
            started.elapsed() < Duration::from_millis(most + 400),
            "{go}"
        );
    }
}

#[test]
fn the_same_game_gives_the_same_answers() {
    let run = || {
        let mut engine = Engine::start();
        engine.say("setoption name Hash value 4");
        let mut answers = Vec::new();
        for _ in 0..2 {
            engine.say("ucinewgame");
            for moves in ["e2e4 e7e5", "e2e4 e7e5 g1f3 b8c6", "d2d4"] {
                engine.say(&format!("position startpos moves {moves}"));
                engine.say("go nodes 6000");
                let mut lines = engine.until("bestmove ");
                // Speed and time differ from run to run.
                for line in &mut lines {
                    let words: Vec<&str> = line.split(' ').collect();
                    let skip = |name| words.iter().position(|&w| w == name);
                    let (nps, time) = (skip("nps"), skip("time"));
                    *line = words
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| ![nps, time].iter().flatten().any(|at| *i == at + 1))
                        .map(|(_, word)| *word)
                        .collect::<Vec<_>>()
                        .join(" ");
                }
                answers.push(lines);
            }
        }
        answers
    };
    let first = run();
    assert_eq!(first[..3], first[3..], "a new game forgets the last one");
    assert_eq!(run(), first);
}

#[test]
fn options_out_of_range_or_unknown_do_no_harm() {
    let mut engine = Engine::start();
    for line in [
        "setoption name Hash value 0",
        "setoption name Hash value 1",
        "setoption name hash value 3",
        "setoption name Threads value 2",
        "setoption name Threads value 0",
        "setoption name Move Overhead value 99999999",
        "setoption name Move Overhead value 5",
        "setoption name Clear Hash",
        "setoption name Tune value margin=90,window=30",
        "setoption name Tune value <empty>",
    ] {
        engine.say(line);
    }
    engine.say("isready");
    assert_eq!(engine.until("readyok"), ["readyok"]);
    for line in [
        "setoption",
        "setoption name",
        "setoption name Hash",
        "setoption name Hash value -5",
        "setoption name Hash value many",
        "setoption name Tune value margin",
        "setoption name Tune value nothing=1",
        "setoption value 3",
    ] {
        engine.say(line);
        let lines = engine.until("info string ignored, option");
        assert_eq!(lines.len(), 1, "{line}");
    }
    engine.say("go nodes 500");
    assert_ne!(engine.best(), "0000");
}

#[test]
fn rubbish_is_skipped() {
    let mut engine = Engine::start();
    engine.raw(b"\n\r\n   \n\xff\xfe\x00\x80\n");
    engine.say("hello there");
    engine.say("joho debug on");
    engine.say("register later");
    engine.say("  isready  ");
    assert_eq!(engine.until("readyok"), ["readyok"]);
    // Windows line ends, tabs, and an unknown word in front.
    engine.raw(b"please position\tstartpos  moves e2e4 \r\n");
    engine.raw(b"go depth 1 whatever searchmoves e7e5 zz\r\n");
    assert_eq!(engine.best(), "e7e5");
    engine.say("go searchmoves e2e4 depth 1");
    let lines = engine.until("bestmove ");
    assert!(lines[0].starts_with("info string ignored, searchmoves"));
    assert_ne!(lines.last().unwrap(), "bestmove 0000");
}

#[test]
fn an_endless_line_neither_fills_memory_nor_plays_on() {
    let mut engine = Engine::start();
    engine.raw(b"position startpos moves");
    for _ in 0..3_000 {
        engine.raw(" e2e4 zz".repeat(128).as_bytes());
    }
    engine.raw(b"\n");
    engine.say("go depth 1");
    let lines = engine.until("bestmove ");
    assert_eq!(
        lines,
        [
            "info string ignored, line too long",
            "info string no position to search",
            "bestmove 0000"
        ]
    );
    engine.say("position startpos");
    engine.say("go depth 1");
    assert_ne!(engine.best(), "0000");
}

#[test]
fn a_game_of_thousands_of_moves_is_read() {
    let mut engine = Engine::start();
    let moves = " g1f3 g8f6 f3g1 f6g8".repeat(2_000);
    engine.say(&format!("position startpos moves{moves}"));
    engine.say("go nodes 300");
    assert_ne!(engine.best(), "0000");
}

#[test]
fn closed_input_ends_the_program() {
    for go in ["", "go infinite", "go nodes 999999999999"] {
        let mut engine = Engine::start();
        engine.say(go);
        engine.input = None;
        let rest = engine.finish();
        let answers = rest.iter().filter(|line| line.starts_with("bestmove"));
        assert_eq!(answers.count(), usize::from(!go.is_empty()));
    }
    let mut engine = Engine::start();
    engine.say("go infinite");
    engine.say("quit");
    let rest = engine.finish();
    assert!(rest.last().unwrap().starts_with("bestmove "));
}

#[test]
fn offers_a_move_to_ponder_on() {
    let mut engine = Engine::start();
    engine.say("uci");
    let lines = engine.until("uciok");
    assert!(lines
        .iter()
        .any(|line| line.starts_with("option name Ponder type check")));
    engine.say("setoption name Ponder value true\nposition startpos moves e2e4\ngo depth 6");
    let lines = engine.until("bestmove ");
    assert!(lines.iter().all(|line| !line.contains("ignored")));
    let words: Vec<&str> = lines.last().unwrap().split(' ').collect();
    assert_eq!((words.len(), words[2]), (4, "ponder"), "{words:?}");
    let mut game = Game::new(tk_protocol::Ruleset::CasualV1);
    for mv in ["e2e4", words[1], words[3]] {
        game.play(mv.parse().unwrap()).unwrap();
    }
    // Mate in one leaves nothing to ponder on.
    engine.say("position fen 7k/8/6K1/8/8/8/8/R7 w - - 0 1\ngo depth 4");
    assert_eq!(engine.until("bestmove ").pop().unwrap(), "bestmove a1a8");
}

#[test]
fn ponderhit_after_stop_starts_nothing() {
    let mut engine = Engine::start();
    engine.say("position startpos\ngo ponder wtime 1000 btime 1000");
    thread::sleep(Duration::from_millis(30));
    engine.say("stop");
    engine.until("bestmove ");
    engine.say("ponderhit\nisready");
    engine.until("readyok");
    thread::sleep(Duration::from_millis(300));
    engine.say("quit");
    let rest = engine.finish();
    assert!(
        !rest.iter().any(|line| line.starts_with("bestmove")),
        "{rest:?}"
    );
}

/// The time shown by the last `info` line, in milliseconds.
/// Milliseconds until the answer.
fn waited(engine: &mut Engine, go: &str) -> u64 {
    let started = Instant::now();
    engine.say(go);
    engine.until("bestmove ");
    started.elapsed().as_millis() as u64
}

/// Milliseconds up to the last finished round, which may be much earlier.
fn spent(engine: &mut Engine, go: &str) -> u64 {
    engine.say(go);
    let lines = engine.until("bestmove ");
    let info = lines.iter().rfind(|line| line.contains(" time ")).unwrap();
    let words: Vec<&str> = info.split(' ').collect();
    let at = words.iter().position(|&word| word == "time").unwrap();
    words[at + 1].parse().unwrap()
}

#[test]
fn odd_clocks_are_read_with_care() {
    let mut engine = Engine::start();
    engine.say("position startpos");
    // No moves to go means that nothing is known about new time.
    assert!(spent(&mut engine, "go wtime 3000 btime 3000 movestogo 0") < 500);
    // An increment without a clock is all there is.
    assert!(spent(&mut engine, "go winc 100 binc 100") < 400);
    assert!(spent(&mut engine, "go binc 100") < 400);
    // The own increment counts, not the other one.
    let rich = waited(&mut engine, "go wtime 1000 btime 1000 winc 2000 binc 0");
    let poor = waited(&mut engine, "go wtime 1000 btime 1000 winc 0 binc 2000");
    assert!(rich > poor + 80, "{rich} and {poor}");
}

#[test]
fn options_change_what_they_say() {
    let mut engine = Engine::start();
    let total = |engine: &mut Engine| {
        engine.say("ucinewgame\nposition startpos\ngo depth 8");
        let lines = engine.until("bestmove ");
        let info = lines.iter().rfind(|line| line.contains(" nodes ")).unwrap();
        let words: Vec<&str> = info.split(' ').collect();
        let at = words.iter().position(|&word| word == "nodes").unwrap();
        words[at + 1].parse::<u64>().unwrap()
    };
    let plain = total(&mut engine);
    assert_eq!(plain, total(&mut engine));
    engine.say("setoption name Tune value margin=0,late_base=0");
    assert_ne!(plain, total(&mut engine));
    engine.say("setoption name Tune value <empty>");
    assert_eq!(plain, total(&mut engine));
    engine.say("setoption name Move Overhead value 300");
    assert!(spent(&mut engine, "go movetime 400") < 200);
    engine.say("setoption name Move Overhead value 0");
    assert!(waited(&mut engine, "go movetime 400") > 350);
    // The shorter of the two holds.
    assert!(spent(&mut engine, "go movetime 100 wtime 90000 btime 90000") < 200);
}

/// What was found on the other side's time is not lost when little is left.
#[test]
fn ponderhit_keeps_what_was_found() {
    let mut engine = Engine::start();
    for (fen, clock) in [
        (
            "r1b3kr/ppp1Bp1p/1b6/n2P4/2p3q1/2Q2N2/P4PPP/RN2R1K1 w - - 1 1",
            15,
        ),
        ("r5rk/5p1p/5R2/4B3/8/8/7P/7K w - - 0 1", 40),
        (
            "r1b3kr/ppp1Bp1p/1b6/n2P4/2p3q1/2Q2N2/P4PPP/RN2R1K1 w - - 1 1",
            9_000,
        ),
    ] {
        engine.say(&format!("ucinewgame\nposition fen {fen}"));
        engine.say(&format!("go ponder wtime {clock} btime {clock}"));
        loop {
            // In both positions mate in three can be forced.
            let line = engine.until("info ").pop().unwrap();
            if line.contains("score mate 3") {
                break;
            }
        }
        engine.say(if clock > 1_000 {
            "ponderhit\nstop"
        } else {
            "ponderhit"
        });
        let lines = engine.until("bestmove ");
        let info = lines.iter().rfind(|line| line.contains(" score ")).unwrap();
        assert!(info.contains("score mate "), "{fen}: {lines:?}");
    }
}

/// With a limit in depth alone the skills have no nodes to share out, and the
/// search for a strike must not run without an end.
#[test]
fn a_depth_ends_the_search_with_skills_on() {
    let mut engine = Engine::start();
    engine.say("setoption name Skills value true");
    for fen in [
        "r1bq2k1/ppp2ppp/2np4/4p3/2B1P1Q1/2NP4/PPP2PPP/R1B2RK1 w - - 0 10",
        "r1b3kr/ppp1Bp1p/1b6/n2P4/2p3q1/2Q2N2/P4PPP/RN2R1K1 w - - 1 1",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    ] {
        engine.say(&format!("ucinewgame\nposition fen {fen}\ngo depth 9"));
        engine.best();
    }
}
