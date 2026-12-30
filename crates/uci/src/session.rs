//! One conversation with a chess program.
use std::{
    io::{self, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    thread::{self, JoinHandle},
    time::Duration,
};

use tk_engine::{score, Finish, Line, Options, Report, Searcher, STACK};
use tk_rules::Position;
use tk_search_api::{Score, StopToken};

use crate::command::{self, Go};

const HASH: (usize, usize, usize) = (64, 1, 1_024);
const THREADS: (usize, usize, usize) = (1, 1, 64);
const OVERHEAD: (usize, usize, usize) = (20, 0, 5_000);

/// Writes whole lines at once, so that two threads never mix theirs. A reader
/// that has gone away is noticed when the input ends.
fn say(text: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(format!("{text}\n").as_bytes());
    let _ = out.flush();
}

struct Job {
    stop: StopToken,
    thread: JoinHandle<Searcher>,
}

pub struct Session {
    /// `None` after a `position` that could not be read. Playing on from an older
    /// one would send a move for the wrong board.
    line: Option<Line>,
    /// At rest here, on loan to the thread while a search runs.
    searcher: Option<Searcher>,
    job: Option<Job>,
    options: Options,
    hash: usize,
    threads: usize,
    overhead: Duration,
}

impl Session {
    pub fn new() -> Self {
        Self {
            line: Some(Line::new(Position::start())),
            searcher: None,
            job: None,
            options: Options::default(),
            hash: HASH.0,
            threads: THREADS.0,
            overhead: Duration::from_millis(OVERHEAD.0 as u64),
        }
    }

    /// Runs one line. `false` when the conversation is over.
    pub fn handle(&mut self, line: &str) -> bool {
        // The protocol asks to skip unknown words and read on.
        let mut words = line.split_whitespace();
        while let Some(word) = words.next() {
            let rest = || words.clone().collect::<Vec<_>>();
            match word {
                "uci" => self.introduce(),
                "isready" => say("readyok"),
                "ucinewgame" => {
                    self.finish_job();
                    if let Some(searcher) = &mut self.searcher {
                        searcher.new_game();
                    }
                }
                "setoption" => self.set_option(&rest()),
                "position" => {
                    self.finish_job();
                    match command::position(&rest()) {
                        Ok(line) => self.line = Some(line),
                        Err(error) => self.refuse(&format!("position: {error}")),
                    }
                }
                "go" => self.go(&rest()),
                // The clock ran while we were pondering, so answer at once.
                "stop" | "ponderhit" => {
                    if let Some(job) = &self.job {
                        job.stop.cancel();
                    }
                }
                "quit" => return false,
                "debug" | "register" => {}
                _ => continue,
            }
            break;
        }
        true
    }

    /// Something could not be read, so there is no position to play from.
    pub fn refuse(&mut self, why: &str) {
        self.finish_job();
        self.line = None;
        say(&format!("info string ignored, {why}"));
    }

    pub fn end(&mut self) {
        self.finish_job();
    }

    fn introduce(&self) {
        let spin = |name: &str, (now, least, most): (usize, usize, usize)| {
            format!("option name {name} type spin default {now} min {least} max {most}")
        };
        say(&[
            format!("id name Thien Ky {}", env!("CARGO_PKG_VERSION")),
            "id author Cino".to_owned(),
            spin("Hash", HASH),
            spin("Threads", THREADS),
            spin("Move Overhead", OVERHEAD),
            "option name Clear Hash type button".to_owned(),
            "option name Tune type string default <empty>".to_owned(),
            "uciok".to_owned(),
        ]
        .join("\n"));
    }

    /// Stops a running search and waits for its `bestmove`.
    fn finish_job(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.cancel();
            self.searcher = job.thread.join().ok();
        }
    }

    fn set_option(&mut self, words: &[&str]) {
        self.finish_job();
        let value_at = words.iter().position(|&word| word == "value");
        let (name, value) = match value_at {
            Some(at) => (&words[..at], words[at + 1..].join(" ")),
            None => (words, String::new()),
        };
        let name = match name {
            ["name", name @ ..] => name.join(" ").to_lowercase(),
            _ => String::new(),
        };
        let spin = |(_, least, most): (usize, usize, usize)| {
            let value: Option<usize> = value.parse().ok();
            value.map(|value| value.clamp(least, most))
        };
        let known = match name.as_str() {
            "hash" => spin(HASH).map(|hash| {
                if hash != self.hash {
                    self.hash = hash;
                    self.searcher = None;
                }
            }),
            "threads" => spin(THREADS).map(|threads| self.threads = threads),
            "move overhead" => {
                spin(OVERHEAD).map(|ms| self.overhead = Duration::from_millis(ms as u64))
            }
            "clear hash" => {
                self.searcher = None;
                Some(())
            }
            "tune" => self.tune(&value),
            _ => None,
        };
        if known.is_none() {
            say(&format!(
                "info string ignored, option {} {}",
                command::shown(&name),
                command::shown(&value)
            ));
        }
    }

    /// For the lab: `name=number` pairs separated by commas or spaces, starting
    /// from the built-in set. All or nothing.
    fn tune(&mut self, value: &str) -> Option<()> {
        let mut options = Options::default();
        let pairs = value.split([',', ' ']).filter(|pair| !pair.is_empty());
        for pair in pairs.filter(|pair| *pair != "<empty>") {
            let (name, number) = pair.split_once('=')?;
            let number: i32 = number.parse().ok()?;
            *options.tune.named(name)? = number.clamp(-100_000, 100_000);
        }
        self.options = options;
        Some(())
    }

    fn go(&mut self, words: &[&str]) {
        self.finish_job();
        let Some(line) = self.line.clone() else {
            say("info string no position to search\nbestmove 0000");
            return;
        };
        let side = line.position().side_to_move();
        let go = command::go(words, side, self.overhead, self.threads);
        let mut searcher = self
            .searcher
            .take()
            .unwrap_or_else(|| Searcher::new(self.hash << 20));
        let stop = StopToken::default();
        let token = stop.clone();
        let (options, hash) = (self.options, self.hash);
        let thread = thread::Builder::new()
            .name("tk-uci-search".into())
            .stack_size(STACK)
            .spawn(move || {
                let search = AssertUnwindSafe(|| run(&mut searcher, &line, &go, options, &token));
                let best = match catch_unwind(search) {
                    Ok(best) => best,
                    Err(_) => {
                        // Never leave the other side waiting.
                        say("info string search failed");
                        searcher = Searcher::new(hash << 20);
                        let moves = line.position().legal_moves();
                        moves.first().map(ToString::to_string)
                    }
                };
                while go.wait && !token.cancelled() {
                    thread::sleep(Duration::from_millis(1));
                }
                say(&format!("bestmove {}", best.as_deref().unwrap_or("0000")));
                searcher
            });
        match thread {
            Ok(thread) => self.job = Some(Job { stop, thread }),
            Err(_) => say("info string cannot start a thread\nbestmove 0000"),
        }
    }
}

/// Searches and reports. The answer is `None` only when no legal move is left.
fn run(
    searcher: &mut Searcher,
    line: &Line,
    go: &Go,
    options: Options,
    stop: &StopToken,
) -> Option<String> {
    let position = line.position();
    let only: Vec<_> = go
        .only
        .iter()
        .copied()
        .filter(|&mv| position.is_legal(mv))
        .collect();
    if only.is_empty() && !go.only.is_empty() {
        say("info string ignored, searchmoves holds no legal move");
    }
    let mut limits = go.limits;
    limits.mate = go.mate.map(|moves| 2 * moves.min(1_000) - 1);
    let mut shown = None;
    let only = (!only.is_empty()).then_some(only.as_slice());
    match searcher.search(line, only, limits, options, stop, |report| {
        say(&info(report));
        shown = Some((report.value, report.pv.clone()));
    }) {
        Finish::Best { mv, report, .. } => {
            // The last, unfinished round may have found something better.
            if shown.as_ref() != Some(&(report.value, report.pv.clone())) {
                say(&info(&report));
            }
            Some(mv.to_string())
        }
        Finish::NoMove => {
            say(if position.in_check() {
                "info depth 0 score mate 0"
            } else {
                "info depth 0 score cp 0"
            });
            None
        }
    }
}

fn info(report: &Report) -> String {
    let score = match score(report.value) {
        Score::Centipawns(value) => format!("cp {value}"),
        Score::MateIn(moves) => format!("mate {moves}"),
    };
    let micros = report.elapsed.as_micros().max(1);
    let pv: Vec<String> = report.pv.iter().map(ToString::to_string).collect();
    format!(
        "info depth {} score {score} nodes {} nps {} hashfull {} time {} pv {}",
        report.depth,
        report.nodes,
        u128::from(report.nodes) * 1_000_000 / micros,
        report.full,
        report.elapsed.as_millis(),
        pv.join(" ")
    )
}
