//! Speed, a fingerprint of the search, and how fast it stops.
//!
//! `cargo run --release -p tk-engine --example bench -- [depth]`
//!
//! The node count depends only on the code, so two builds that print the same
//! number search alike. Times depend on the machine.
use std::time::{Duration, Instant};

use tk_engine::{Limits, Line, Options, Searcher};
use tk_rules::Position;
use tk_search_api::StopToken;

/// Reached by random moves from the start, or written by hand for this project.
const POSITIONS: [&str; 10] = [
    tk_protocol::START_FEN,
    "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 4 8",
    "r2q1rk1/1b1nbppp/p2ppn2/1p6/3NPP2/1BN1B3/PPP1Q1PP/2KR3R w - - 2 13",
    "2r2rk1/pp1bqpbp/3p1np1/n2Pp3/2p1P3/2N1BNPP/PPQ2PB1/R2R2K1 b - - 1 16",
    "r4rk1/pp3ppp/2pq1n2/3p1b2/3P4/1QN1P3/PP2BPPP/R4RK1 b - - 5 14",
    "3r2k1/5ppp/p1p5/1p1bP3/3P4/P1R2N2/1P3PPP/6K1 b - - 0 27",
    "8/5pk1/3p2p1/2pP3p/2P1K2P/6P1/5P2/8 w - - 0 45",
    "8/1p3k2/p1p2p2/P1P2Pp1/1P1K2P1/8/8/8 b - - 0 50",
    "6k1/1R3p2/4p1p1/3pP2p/3P1P1P/r5P1/5K2/8 w - - 4 38",
    "4rrk1/1pp2ppp/p2p4/4nq2/2P5/1PB1P1P1/P3QPBP/R4RK1 w - - 3 19",
];

fn main() {
    let depth = std::env::args()
        .nth(1)
        .and_then(|text| text.parse().ok())
        .unwrap_or(12);
    let mut searcher = Searcher::new(16 << 20);
    let (mut nodes, mut time) = (0, Duration::ZERO);
    for fen in POSITIONS {
        let line = Line::new(Position::from_fen(fen).expect("a valid position"));
        let limits = Limits {
            depth,
            ..Limits::default()
        };
        searcher.new_game();
        let stop = StopToken::default();
        let started = Instant::now();
        let mut last = 0;
        searcher.search(&line, None, limits, Options::default(), &stop, |report| {
            last = report.nodes;
        });
        time += started.elapsed();
        nodes += last;
    }
    println!(
        "depth {depth}: {nodes} nodes, {:.0} knodes/s",
        nodes as f64 / time.as_secs_f64() / 1_000.0
    );

    // From the moment of the cancel to the moment the search has returned.
    let mut waits: Vec<Duration> = (0..100)
        .map(|i| {
            let fen = POSITIONS[i % POSITIONS.len()];
            let line = Line::new(Position::from_fen(fen).expect("a valid position"));
            let stop = StopToken::default();
            let token = stop.clone();
            let cancel = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(15));
                let now = Instant::now();
                token.cancel();
                now
            });
            searcher.search(
                &line,
                None,
                Limits::default(),
                Options::default(),
                &stop,
                |_| {},
            );
            let back = Instant::now();
            back - cancel.join().expect("the timer ends")
        })
        .collect();
    waits.sort();
    println!(
        "cancel: median {:?}, 99 of 100 within {:?}, longest {:?}",
        waits[50], waits[98], waits[99]
    );
}
