//! What the opening book is worth: the machine plays the same games once with and
//! once without its book, against the same opponent.
//!
//! ```sh
//! cargo run --release -p tk-engine --example openings -- pairs=200 nodes=20000 \
//!     [us=2570] [them=2570] [off=60] [seed=1]
//! ```
//! `us` and `them` are strengths, `nodes` bounds every move. In its first six moves
//! the opponent plays by chance any move that loses at most `off` centipawns, or
//! all games would open alike. Every seed is played with both colours.
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    thread,
};

use tk_engine::{Book, Finish, Limits, Line, Options, Rival, Searcher, Strength, STACK};
use tk_protocol::{Move, Outcome, Ruleset, Side};
use tk_rules::Game;
use tk_search_api::StopToken;

/// Plies in which the opponent plays by chance.
const OPENING: usize = 12;
/// Nodes to weigh each of its moves there.
const GLANCE: u64 = 2_000;

#[derive(Clone, Copy)]
struct Setup {
    nodes: u64,
    us: Strength,
    them: Strength,
    off: i32,
}

struct Played {
    /// Half points of the machine.
    half: i32,
    /// Moves it had in the book.
    known: usize,
    opening: String,
}

/// Any move that loses at most `off`, by the seed and the number of plies.
fn by_chance(line: &Line, seed: u64, off: i32) -> [Move; 1] {
    let mut searcher = Searcher::new(1 << 20);
    let limits = Limits {
        nodes: GLANCE,
        ..Limits::default()
    };
    let stop = StopToken::default();
    let mut weigh = |mv: Move| {
        let mut next = line.clone();
        next.play(mv).expect("a legal move");
        searcher.new_game();
        match searcher.search(&next, None, limits, Options::default(), &stop, |_| {}) {
            Finish::Best { report, .. } => -report.value,
            Finish::NoMove => 0,
        }
    };
    let moves = line.position().legal_moves().to_vec();
    let scored: Vec<(Move, i32)> = moves.into_iter().map(|mv| (mv, weigh(mv))).collect();
    let top = scored.iter().map(|&(_, score)| score).max().unwrap_or(0);
    let good: Vec<Move> = scored
        .iter()
        .filter(|&&(_, score)| score >= top - off)
        .map(|&(mv, _)| mv)
        .collect();
    // A step of a linear congruential generator for each ply.
    let luck = (0..=line.moves().len()).fold(seed | 1 << 40, |x, _| {
        x.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11)
    });
    [good[(luck >> 33) as usize % good.len()]]
}

fn play(setup: Setup, seed: u64, ours: Side, book: bool) -> Played {
    let mut options = Options::default();
    options.tune = options.tune.cunning();
    options.tune.luck = (seed % 1_000_000) as i32;
    options.tune.book = i32::from(book);
    let limits = Limits {
        nodes: setup.nodes,
        ..Limits::default()
    };
    let stop = StopToken::default();
    let (mut we, mut they) = (Rival::new(8 << 20), Rival::new(8 << 20));
    let mut game = Game::new(Ruleset::CasualV1);
    let mut known = 0;
    while game.outcome().is_none() && game.moves().len() < 400 {
        let line = Line::from(&game);
        let ply = line.moves().len();
        let finish = if line.position().side_to_move() == ours {
            known += usize::from(!Book::bundled().moves(&line).is_empty());
            we.choose(&line, None, setup.us, seed, limits, options, &stop, |_| {})
        } else {
            let plain = Options::default();
            let free = (ply < OPENING).then(|| by_chance(&line, seed, setup.off));
            they.choose(
                &line,
                free.as_ref().map(<[Move; 1]>::as_slice),
                setup.them,
                seed,
                limits,
                plain,
                &stop,
                |_| {},
            )
        };
        let Finish::Best { mv, .. } = finish else {
            break;
        };
        let _ = game.play(mv).expect("a legal move");
    }
    let half = match game.outcome() {
        Some(Outcome::Win { winner, .. }) if winner == ours => 2,
        Some(Outcome::Win { .. }) => 0,
        _ => 1,
    };
    let moves: Vec<String> = game
        .moves()
        .iter()
        .take(8)
        .map(|mv| mv.to_string())
        .collect();
    Played {
        half,
        known,
        opening: moves.join(" "),
    }
}

fn main() {
    let number = |name: &str, usual: u64| {
        let prefix = format!("{name}=");
        std::env::args()
            .find_map(|word| word.strip_prefix(&prefix)?.parse().ok())
            .unwrap_or(usual)
    };
    let full = Strength::FULL.points() as u64;
    let strength = |name: &str, usual: u64| Strength::new(number(name, usual) as i32);
    let setup = Setup {
        nodes: number("nodes", 20_000),
        us: strength("us", full),
        them: strength("them", full),
        off: number("off", 60) as i32,
    };
    let (pairs, seed) = (number("pairs", 100), number("seed", 1));
    let next = AtomicU64::new(0);
    let all: Mutex<Vec<[Played; 2]>> = Mutex::new(Vec::new());
    let jobs = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..jobs {
            let run = || loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= 2 * pairs {
                    break;
                }
                let ours = [Side::White, Side::Black][(index % 2) as usize];
                let seed = seed * 1_000_003 + index / 2;
                let both = [true, false].map(|book| play(setup, seed, ours, book));
                all.lock().expect("no panic").push(both);
            };
            thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, run)
                .expect("a thread");
        }
    });
    let all = all.into_inner().expect("no panic");
    let count = all.len().max(1) as f64;
    for (arm, name) in ["book", "none"].iter().enumerate() {
        let games = || all.iter().map(|both| &both[arm]);
        let with = |half| games().filter(|game| game.half == half).count();
        let openings: HashSet<&str> = games().map(|game| game.opening.as_str()).collect();
        println!(
            "{name}: +{} ={} -{}, {:.1}%, {:.1} positions of the book, {} openings of 8 plies",
            with(2),
            with(1),
            with(0),
            games().map(|game| f64::from(game.half)).sum::<f64>() * 50.0 / count,
            games().map(|game| game.known as f64).sum::<f64>() / count,
            openings.len()
        );
    }
    let gains: Vec<f64> = all
        .iter()
        .map(|both| f64::from(both[0].half - both[1].half) * 50.0)
        .collect();
    let mean = gains.iter().sum::<f64>() / count;
    let spread = gains.iter().map(|gain| (gain - mean).powi(2)).sum::<f64>() / count;
    println!(
        "the book gains {mean:+.1} ± {:.1} percent points",
        1.96 * (spread / count).sqrt()
    );
}
