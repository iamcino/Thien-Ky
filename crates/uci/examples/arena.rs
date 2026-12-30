//! Two UCI engines play each other: pairs of games from the same random opening,
//! colours swapped. The rules come from `tk-rules`, not from the engines.
//!
//! ```sh
//! cargo run --release -p tk-uci --example arena -- A B pairs=200 nodes=20000 jobs=4 seed=1
//! ```
//! `A` and `B` are programs. Give one of `nodes=`, `ms=` (per move) or
//! `clock=8000+80` (milliseconds for the game and per move). `hash=` in MB, `a=`
//! and `b=` set numbers of the `Tune` option, or whole options such as
//! `Strength=1200`, of one side.
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use tk_engine::{Finish, Limits, Line, Options, Searcher};
use tk_protocol::{Move, Outcome, Ruleset, Side};
use tk_rules::{Game, Position};
use tk_search_api::StopToken;

#[derive(Clone, Copy)]
enum Pace {
    Nodes(u64),
    Millis(u64),
    Clock { left: u64, increment: u64 },
}

struct Setup {
    programs: [String; 2],
    tunes: [String; 2],
    pairs: usize,
    pace: Pace,
    jobs: usize,
    seed: u64,
    hash: usize,
}

/// Longer than any search asked for; a program silent for this long has hung.
const PATIENCE: Duration = Duration::from_secs(60);
/// Allowed on top of `ms=` before a move counts as late.
const GRACE: Duration = Duration::from_millis(50);

struct Engine {
    child: Child,
    input: ChildStdin,
    output: Receiver<String>,
}

impl Engine {
    fn start(program: &str, tune: &str, hash: usize) -> Result<Self, String> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;
        let input = child.stdin.take().ok_or("no input")?;
        let lines = BufReader::new(child.stdout.take().ok_or("no output")?).lines();
        let (send, output) = mpsc::channel();
        thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut engine = Self {
            child,
            input,
            output,
        };
        engine.say("uci")?;
        engine.wait_for("uciok")?;
        engine.say(&format!("setoption name Hash value {hash}"))?;
        // Numbers with a capital letter are options of their own.
        let (options, tune): (Vec<_>, Vec<_>) = tune
            .split(',')
            .filter(|pair| !pair.is_empty())
            .partition(|pair| pair.starts_with(char::is_uppercase));
        for pair in options {
            let (name, value) = pair.split_once('=').ok_or("no value")?;
            engine.say(&format!("setoption name {name} value {value}"))?;
        }
        if !tune.is_empty() {
            engine.say(&format!("setoption name Tune value {}", tune.join(",")))?;
        }
        Ok(engine)
    }

    fn say(&mut self, text: &str) -> Result<(), String> {
        writeln!(self.input, "{text}").map_err(|error| error.to_string())
    }

    /// The rest of the first line that starts with `word`.
    fn wait_for(&mut self, word: &str) -> Result<String, String> {
        loop {
            let line = self
                .output
                .recv_timeout(PATIENCE)
                .map_err(|_| format!("no {word}"))?;
            if line.contains("ignored") || line.contains("failed") {
                return Err(line);
            }
            if let Some(rest) = line.strip_prefix(word) {
                return Ok(rest.trim().to_owned());
            }
        }
    }

    fn new_game(&mut self) -> Result<(), String> {
        self.say("ucinewgame")?;
        self.say("isready")?;
        self.wait_for("readyok").map(drop)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.say("quit");
        let _ = self.child.wait();
    }
}

fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (*seed ^ (*seed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Eight random plies that leave neither side much ahead.
fn opening(seed: u64) -> Vec<Move> {
    let mut seed = seed;
    let mut judge = Searcher::new(1 << 20);
    loop {
        let mut line = Line::new(Position::start());
        for _ in 0..8 {
            let moves = line.position().legal_moves();
            if moves.is_empty() {
                break;
            }
            let _ = line.play(moves[(next(&mut seed) >> 32) as usize % moves.len()]);
        }
        let limits = Limits {
            depth: 8,
            ..Limits::default()
        };
        judge.new_game();
        let stop = StopToken::default();
        let finish = judge.search(&line, None, limits, Options::default(), &stop, |_| {});
        if let Finish::Best { report, .. } = finish {
            if line.moves().len() == 8 && report.value.abs() <= 90 {
                return line.moves().to_vec();
            }
        }
    }
}

/// How a game ended: who won, and why.
struct Ended {
    winner: Option<Side>,
    why: String,
}

/// `Err` holds the side that broke down, and how.
fn play(engines: [&mut Engine; 2], opening: &[Move], pace: Pace) -> Result<Ended, (Side, String)> {
    let mut game = Game::new(Ruleset::CasualV1);
    let mut text = "position startpos moves".to_owned();
    for &mv in opening {
        game.play(mv).expect("openings are legal");
        text += &format!(" {mv}");
    }
    let [white, black] = engines;
    white.new_game().map_err(|error| (Side::White, error))?;
    black.new_game().map_err(|error| (Side::Black, error))?;
    let mut clocks = match pace {
        Pace::Clock { left, .. } => [Duration::from_millis(left); 2],
        _ => [Duration::ZERO; 2],
    };
    loop {
        if let Some(outcome) = game.outcome() {
            return Ok(match outcome {
                Outcome::Win { winner, reason } => Ended {
                    winner: Some(winner),
                    why: format!("{reason:?}"),
                },
                Outcome::Draw { reason } => Ended {
                    winner: None,
                    why: format!("{reason:?}"),
                },
            });
        }
        if let Some(claim) = game.claimable_now().first() {
            return Ok(Ended {
                winner: None,
                why: format!("{claim:?}"),
            });
        }
        let side = game.position().side_to_move();
        let (engine, own) = match side {
            Side::White => (&mut *white, 0),
            Side::Black => (&mut *black, 1),
        };
        let go = match pace {
            Pace::Nodes(nodes) => format!("go nodes {nodes}"),
            Pace::Millis(ms) => format!("go movetime {ms}"),
            Pace::Clock { increment, .. } => format!(
                "go wtime {} btime {} winc {increment} binc {increment}",
                clocks[0].as_millis(),
                clocks[1].as_millis()
            ),
        };
        let broken = |error: String| (side, error);
        engine.say(&text).map_err(broken)?;
        let started = Instant::now();
        engine.say(&go).map_err(broken)?;
        let answer = engine.wait_for("bestmove").map_err(broken)?;
        let took = started.elapsed();
        match pace {
            Pace::Clock { increment, .. } => {
                if took > clocks[own] {
                    return Err((side, format!("time loss by {:?}", took - clocks[own])));
                }
                clocks[own] = clocks[own] - took + Duration::from_millis(increment);
            }
            Pace::Millis(ms) if took > Duration::from_millis(ms) + GRACE => {
                return Err((side, format!("late: {took:?}")));
            }
            _ => {}
        }
        let mv: Move = answer
            .split_whitespace()
            .next()
            .and_then(|word| word.parse().ok())
            .ok_or_else(|| (side, format!("bad move {answer:?}")))?;
        if game.play(mv).is_err() {
            return Err((side, format!("illegal move {mv} in {}", game.position())));
        }
        text += &format!(" {mv}");
    }
}

#[derive(Default)]
struct Tally {
    /// Pairs by half points of the first program: 0 to 4.
    pairs: [usize; 5],
    wins: usize,
    draws: usize,
    losses: usize,
    reasons: BTreeMap<String, usize>,
    faults: Vec<String>,
}

impl Tally {
    fn print(&self) {
        let games = self.wins + self.draws + self.losses;
        let count: usize = self.pairs.iter().sum();
        if count == 0 {
            return;
        }
        let share = |half: usize| half as f64 / 4.0;
        let total = count as f64;
        let mean = (0..5).map(|i| self.pairs[i] as f64 * share(i)).sum::<f64>() / total;
        let spread = (0..5)
            .map(|i| self.pairs[i] as f64 * (share(i) - mean).powi(2))
            .sum::<f64>()
            / (total - 1.0).max(1.0);
        let error = 1.96 * (spread / total).sqrt();
        let elo = |share: f64| {
            let share = share.clamp(0.001, 0.999);
            -400.0 * (1.0 / share - 1.0).log10()
        };
        println!(
            "games {games} W {} D {} L {} | score {:.1}% ± {:.1} | Elo {:+.0} [{:+.0}, {:+.0}] | pairs {:?}",
            self.wins,
            self.draws,
            self.losses,
            mean * 100.0,
            error * 100.0,
            elo(mean),
            elo(mean - error),
            elo(mean + error),
            self.pairs
        );
    }
}

fn setup() -> Result<Setup, String> {
    let mut setup = Setup {
        programs: [String::new(), String::new()],
        tunes: [String::new(), String::new()],
        pairs: 100,
        pace: Pace::Nodes(20_000),
        jobs: thread::available_parallelism().map_or(1, usize::from),
        seed: 1,
        hash: 16,
    };
    let mut programs = 0;
    for arg in std::env::args().skip(1) {
        let bad = || format!("cannot read {arg:?}");
        let number = |text: &str| text.parse::<u64>().map_err(|_| bad());
        match arg.split_once('=') {
            Some(("pairs", v)) => setup.pairs = number(v)? as usize,
            Some(("jobs", v)) => setup.jobs = number(v)?.max(1) as usize,
            Some(("seed", v)) => setup.seed = number(v)?,
            Some(("hash", v)) => setup.hash = number(v)? as usize,
            Some(("nodes", v)) => setup.pace = Pace::Nodes(number(v)?),
            Some(("ms", v)) => setup.pace = Pace::Millis(number(v)?),
            Some(("clock", v)) => {
                let (left, increment) = v.split_once('+').unwrap_or((v, "0"));
                setup.pace = Pace::Clock {
                    left: number(left)?,
                    increment: number(increment)?,
                };
            }
            Some(("a", v)) => setup.tunes[0] = v.to_owned(),
            Some(("b", v)) => setup.tunes[1] = v.to_owned(),
            None if programs < 2 => {
                setup.programs[programs].clone_from(&arg);
                programs += 1;
            }
            _ => return Err(bad()),
        }
    }
    if programs < 2 {
        return Err("two programs, please; see the top of this file".to_owned());
    }
    Ok(setup)
}

fn work(setup: &Setup, next_pair: &AtomicUsize, tally: &Mutex<Tally>) -> Result<(), String> {
    let start = |i: usize| Engine::start(&setup.programs[i], &setup.tunes[i], setup.hash);
    let (mut a, mut b) = (start(0)?, start(1)?);
    loop {
        let pair = next_pair.fetch_add(1, Ordering::Relaxed);
        if pair >= setup.pairs {
            return Ok(());
        }
        let opening = opening(setup.seed.wrapping_mul(1_000_003).wrapping_add(pair as u64));
        let mut half = 0;
        for first_is_white in [true, false] {
            let engines = if first_is_white {
                [&mut a, &mut b]
            } else {
                [&mut b, &mut a]
            };
            let ended = play(engines, &opening, setup.pace);
            let mut tally = tally.lock().map_err(|_| "poisoned")?;
            let (winner, why) = match ended {
                Ok(ended) => (ended.winner, ended.why),
                Err((side, fault)) => {
                    let name = if (side == Side::White) == first_is_white {
                        "A"
                    } else {
                        "B"
                    };
                    tally.faults.push(format!("pair {pair}, {name}: {fault}"));
                    let winner = match side {
                        Side::White => Side::Black,
                        Side::Black => Side::White,
                    };
                    (Some(winner), "fault".to_owned())
                }
            };
            *tally.reasons.entry(why).or_default() += 1;
            match winner.map(|side| (side == Side::White) == first_is_white) {
                Some(true) => {
                    tally.wins += 1;
                    half += 2;
                }
                Some(false) => tally.losses += 1,
                None => {
                    tally.draws += 1;
                    half += 1;
                }
            }
            drop(tally);
            // A program that broke down may be in any state.
            for (engine, i) in [(&mut a, 0), (&mut b, 1)] {
                if !matches!(engine.child.try_wait(), Ok(None)) {
                    *engine = start(i)?;
                }
            }
        }
        let mut tally = tally.lock().map_err(|_| "poisoned")?;
        tally.pairs[half] += 1;
        if tally.pairs.iter().sum::<usize>().is_multiple_of(50) {
            tally.print();
        }
    }
}

fn main() {
    let setup = setup().unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    let tally = Mutex::new(Tally::default());
    let next_pair = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..setup.jobs.min(setup.pairs) {
            scope.spawn(|| {
                if let Err(error) = work(&setup, &next_pair, &tally) {
                    eprintln!("{error}");
                }
            });
        }
    });
    let tally = tally.into_inner().expect("every thread has ended");
    println!("done");
    tally.print();
    println!("endings {:?}", tally.reasons);
    for fault in &tally.faults {
        println!("FAULT {fault}");
    }
}
