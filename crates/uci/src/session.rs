//! One conversation with a chess program.
use std::{
    io::{self, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use tk_engine::{mate_distance, score, Finish, Line, Options, Report, Rival, Strength, STACK};
use tk_protocol::Move;
use tk_rules::Position;
use tk_search_api::{Score, StopToken};

use crate::command::{self, Go};

const HASH: (usize, usize, usize) = (64, 1, 1_024);
const THREADS: (usize, usize, usize) = (1, 1, 64);
const SEED: (usize, usize, usize) = (0, 0, 1 << 31);
const OVERHEAD: (usize, usize, usize) = (20, 0, 5_000);

/// Practice points of `tk-engine`, not Elo, so not under `UCI_Elo`.
fn strengths() -> (usize, usize, usize) {
    let full = Strength::FULL.points() as usize;
    (full, 0, full)
}

/// Writes whole lines at once, so that two threads never mix theirs. A reader
/// that has gone away is noticed when the input ends.
fn say(text: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(format!("{text}\n").as_bytes());
    let _ = out.flush();
}

struct Job {
    stop: StopToken,
    /// Set to end the search without an answer.
    silent: Arc<AtomicBool>,
    /// The words of `go`, if this is a search on the other side's time.
    ponder: Option<String>,
    thread: JoinHandle<(Rival, Option<Report>)>,
}

pub struct Session {
    /// `None` after a `position` that could not be read. Playing on from an older
    /// one would send a move for the wrong board.
    line: Option<Line>,
    /// At rest here, on loan to the thread while a search runs.
    rival: Option<Rival>,
    job: Option<Job>,
    options: Options,
    strength: Strength,
    /// Play with the style of `tk-engine`, for games against people. Off, every
    /// answer is the best move the search knows.
    skills: bool,
    /// Decides which moves are played at a glance below full strength.
    seed: u64,
    hash: usize,
    threads: usize,
    overhead: Duration,
}

impl Session {
    pub fn new() -> Self {
        Self {
            line: Some(Line::new(Position::start())),
            // Made on the first word that needs it, after `Hash` had its chance.
            rival: None,
            job: None,
            options: Options::default(),
            strength: Strength::FULL,
            skills: false,
            seed: SEED.0 as u64,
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
                "isready" => {
                    if self.job.is_none() {
                        self.rival();
                    }
                    say("readyok");
                }
                "ucinewgame" => {
                    self.finish_job();
                    self.rival().new_game();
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
                "stop" => {
                    if let Some(job) = &mut self.job {
                        // A `ponderhit` that comes too late changes nothing.
                        job.ponder = None;
                        job.stop.cancel();
                    }
                }
                "ponderhit" => self.ponderhit(),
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

    /// Takes a while when the table is large.
    fn rival(&mut self) -> &mut Rival {
        self.rival
            .get_or_insert_with(|| Rival::new(self.hash << 20))
    }

    /// The move we thought about was played: go on, now on our own clock. The
    /// table still holds what was found so far, and the result itself stands
    /// until the new search has come as deep.
    fn ponderhit(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        let Some(words) = job.ponder.take() else {
            return;
        };
        let words: Vec<&str> = words.split(' ').filter(|&word| word != "ponder").collect();
        if words.iter().any(|word| command::LIMITS.contains(word)) {
            job.silent.store(true, Ordering::Relaxed);
            let received = Instant::now();
            let known = self.finish_job();
            self.start(&words, received, known);
        } else {
            job.stop.cancel();
        }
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
            spin("Strength", strengths()),
            spin("Seed", SEED),
            "option name Ponder type check default false".to_owned(),
            "option name Clear Hash type button".to_owned(),
            "option name Skills type check default false".to_owned(),
            "option name Tune type string default <empty>".to_owned(),
            "uciok".to_owned(),
        ]
        .join("\n"));
    }

    /// Stops a running search and waits for its `bestmove`. Returns what it found.
    fn finish_job(&mut self) -> Option<Report> {
        let job = self.job.take()?;
        job.stop.cancel();
        let (rival, found) = job.thread.join().ok()?;
        self.rival = Some(rival);
        found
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
                    self.rival = None;
                }
            }),
            "threads" => spin(THREADS).map(|threads| self.threads = threads),
            "move overhead" => {
                spin(OVERHEAD).map(|ms| self.overhead = Duration::from_millis(ms as u64))
            }
            "strength" => {
                spin(strengths()).map(|points| self.strength = Strength::new(points as i32))
            }
            "seed" => spin(SEED).map(|seed| self.seed = seed as u64),
            "clear hash" => {
                self.rival = None;
                Some(())
            }
            "skills" => value.parse().ok().map(|on| self.skills = on),
            // Only tells that `go ponder` may come, and that needs no preparing.
            "ponder" => Some(()),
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
            // Beyond this the arithmetic of the search could overflow.
            *options.tune.named(name)? = number.clamp(0, 30_000);
        }
        self.options = options;
        Some(())
    }

    fn go(&mut self, words: &[&str]) {
        let received = Instant::now();
        self.finish_job();
        self.start(words, received, None);
    }

    /// `known` is the result of a search of the same position before.
    fn start(&mut self, words: &[&str], received: Instant, known: Option<Report>) {
        let Some(line) = self.line.clone() else {
            say("info string no position to search\nbestmove 0000");
            return;
        };
        let side = line.position().side_to_move();
        let mut go = command::go(words, side, self.overhead, self.threads);
        self.rival();
        let Some(mut rival) = self.rival.take() else {
            return;
        };
        let stop = StopToken::default();
        let silent = Arc::new(AtomicBool::new(false));
        let ponder = words.contains(&"ponder").then(|| words.join(" "));
        let first = Vec::from_iter(line.position().legal_moves().first().copied());
        let spare = first.clone();
        let (mut options, hash) = (self.options, self.hash);
        if self.skills {
            options.tune = options.tune.cunning();
            options.tune.luck = (self.seed % 1_000_000) as i32;
        }
        let (strength, seed) = (self.strength, self.seed);
        let (token, mute) = (stop.clone(), silent.clone());
        let thread = thread::Builder::new()
            .name("tk-uci-search".into())
            .stack_size(STACK)
            .spawn(move || {
                // Whatever came before the search also ran on the clock.
                for limit in [&mut go.limits.time, &mut go.limits.aim]
                    .into_iter()
                    .flatten()
                {
                    *limit = limit.saturating_sub(received.elapsed());
                }
                let search = AssertUnwindSafe(|| {
                    run(&mut rival, &line, &go, (strength, seed), options, &token)
                });
                let failed = catch_unwind(search).map_err(|_| {
                    // Never leave the other side waiting.
                    say("info string search failed");
                    rival = Rival::new(hash << 20);
                });
                let (mut found, broken) = match failed {
                    Ok(found) => (found, false),
                    Err(()) => (None, true),
                };
                if let Some(known) = known {
                    let wins =
                        |report: &Report| report.value > 0 && mate_distance(report.value).is_some();
                    let deeper = |found: &Report| {
                        found.depth >= known.depth && (wins(found) || !wins(&known))
                    };
                    if !found.as_ref().is_some_and(deeper) {
                        say(&info(&known));
                        found = Some(known);
                    }
                }
                let best = match &found {
                    Some(found) => found.pv.clone(),
                    None if broken => spare,
                    None => Vec::new(),
                };
                while go.wait && !token.cancelled() {
                    thread::sleep(Duration::from_millis(1));
                }
                if !mute.load(Ordering::Relaxed) {
                    answer(&best);
                }
                (rival, found)
            });
        match thread {
            Ok(thread) => {
                self.job = Some(Job {
                    stop,
                    silent,
                    ponder,
                    thread,
                });
            }
            Err(_) => {
                say("info string cannot start a thread, playing the first legal move");
                answer(&first);
            }
        }
    }
}

/// The first move of `line`, and the reply expected to it.
fn answer(line: &[Move]) {
    match line {
        [] => say("bestmove 0000"),
        [mv] => say(&format!("bestmove {mv}")),
        [mv, reply, ..] => say(&format!("bestmove {mv} ponder {reply}")),
    }
}

/// Searches and reports. `None` only when no legal move is left.
fn run(
    rival: &mut Rival,
    line: &Line,
    go: &Go,
    (strength, seed): (Strength, u64),
    options: Options,
    stop: &StopToken,
) -> Option<Report> {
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
    match rival.choose(
        line,
        only,
        strength,
        seed,
        limits,
        options,
        stop,
        |report| {
            say(&info(report));
            shown = Some((report.value, report.pv.clone()));
        },
    ) {
        Finish::Best { report, .. } => {
            // The last, unfinished round may have found something better.
            if shown.as_ref() != Some(&(report.value, report.pv.clone())) {
                say(&info(&report));
            }
            Some(report)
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
