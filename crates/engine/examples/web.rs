//! Checks that the engine runs where there is no clock and no thread, as in
//! WebAssembly in a browser. Runs on every system; `web.mjs` runs it there.
//!
//! It cannot print in a browser, so it ends with 0, or with the number of the
//! first check that failed.
use std::{
    num::NonZeroU64,
    process::ExitCode,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use tk_engine::{
    has_clock, use_clock, Finish, Level, Limits, Line, Machine, Options, Player, Rating, Searcher,
};
use tk_protocol::Ruleset;
use tk_rules::{Game, Position};
use tk_search_api::{Budget, SearchEngine, SearchError, StopToken};

const BROWSER: bool = cfg!(all(target_family = "wasm", target_os = "unknown"));

/// Every system must find the same moves, scores and node counts as this. Taken
/// from Linux; it changes with every change to evaluation or search.
pub const SAME: u64 = 8_033_701_245_384_674_333;

fn main() -> ExitCode {
    ExitCode::from(check())
}

pub fn check() -> u8 {
    let game = Game::new(Ruleset::CasualV1);
    let stop = StopToken::default();
    let mut player = Player::new(1 << 20);
    let second = Budget::Millis(NonZeroU64::new(1_000).unwrap());

    if has_clock() == BROWSER {
        return 1;
    }
    if fingerprint(1) != SAME {
        return 2;
    }
    if BROWSER {
        // Refused, and not a search without end.
        if player.search(&game, second, &stop) != Err(SearchError::Unavailable) {
            return 3;
        }
        // Asking for threads changes nothing.
        if fingerprint(4) != SAME {
            return 4;
        }
    }

    // The machine reads the player and plays at every level.
    let mut later = game.clone();
    for mv in ["e2e4", "e7e5", "g1f3"] {
        if later.play(mv.parse().unwrap()).is_err() {
            return 10;
        }
    }
    let nodes = Budget::Nodes(NonZeroU64::new(20_000).unwrap());
    for level in Level::ALL {
        let mut machine = Machine::new(1 << 20, level, Rating::default(), 1);
        match machine.search(&later, nodes, &stop) {
            Ok(report) if report.best.is_some() => {}
            _ => return 11,
        }
    }

    // A clock that moves on by 20 ms whenever somebody looks.
    static TICKS: AtomicU64 = AtomicU64::new(0);
    let now = || Duration::from_millis(20 * TICKS.fetch_add(1, Ordering::Relaxed));
    if !use_clock(now) || !has_clock() {
        return 5;
    }
    let Ok(report) = player.search(&game, second, &stop) else {
        return 6;
    };
    // It looked about fifty times, once in 64 nodes.
    if report.best.is_none() || !(2_000..5_000).contains(&report.nodes) {
        return 7;
    }
    let nodes = Budget::Nodes(NonZeroU64::new(5_000).unwrap());
    match player.with_threads(4).search(&game, nodes, &stop) {
        Ok(report) if report.best.is_some() => {}
        _ => return 8,
    }
    if use_clock(now) {
        return 9;
    }
    0
}

/// Moves, scores and nodes of a few searches in one number.
pub fn fingerprint(threads: usize) -> u64 {
    let mut out = 0xCBF2_9CE4_8422_2325u64;
    for fen in [
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "r1b3kr/ppp1Bp1p/1b6/n2P4/2p3q1/2Q2N2/P4PPP/RN2R1K1 w - - 1 1",
    ] {
        let line = Line::new(Position::from_fen(fen).unwrap());
        let limits = Limits {
            nodes: 60_000,
            threads,
            ..Limits::default()
        };
        let stop = StopToken::default();
        let mut searcher = Searcher::new(1 << 20);
        let Finish::Best { report, .. } =
            searcher.search(&line, None, limits, Options::default(), &stop, |_| {})
        else {
            continue;
        };
        let mut add = |value: u64| out = (out ^ value).wrapping_mul(0x100_0000_01B3);
        add(report.nodes);
        add(u64::from(report.depth));
        add(report.value as i64 as u64);
        for mv in report.pv {
            mv.to_string().bytes().for_each(|byte| add(byte.into()));
        }
    }
    out
}
