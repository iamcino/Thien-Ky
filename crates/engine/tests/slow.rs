//! Budgets on a machine that is too slow for them. In a file of its own and with a
//! single test, for it changes the clock of the whole program.
use std::{
    num::NonZeroU64,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use tk_engine::{use_clock, Judge, Level, Line, Machine, Rating, Strength};
use tk_protocol::{Move, Ruleset, Side};
use tk_rules::Game;
use tk_search_api::{Budget, SearchEngine, StopToken};

static TICKS: AtomicU64 = AtomicU64::new(0);

/// A millisecond goes by whenever somebody looks. A search looks every 64 nodes, so
/// one of the two that judge a move takes about a hundred.
fn now() -> Duration {
    Duration::from_millis(TICKS.fetch_add(1, Ordering::Relaxed))
}

const MOVES: &str = "e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 d2d3 h7h6 e1g1 a7a6 f1e1 g7g5 c2c3 g5g4";

fn play(moves: &str) -> Game {
    let mut game = Game::new(Ruleset::CasualV1);
    for mv in moves.split_whitespace() {
        game.play(mv.parse::<Move>().unwrap()).unwrap();
    }
    game
}

#[test]
fn a_slow_machine_keeps_its_time() {
    assert!(use_clock(now));
    let stop = StopToken::default();
    let game = play(MOVES);
    let line = Line::from(&game);

    // The move keeps its share of the time, however little of the game was read.
    for level in Level::ALL {
        for ms in [30, 100, 400] {
            let mut machine = Machine::new(1 << 20, level, Rating::default(), 1);
            let stored = Strength::new(700);
            if level == Level::Auto {
                machine = machine.resume(stored);
            }
            let budget = Budget::Millis(NonZeroU64::new(ms).unwrap());
            let before = TICKS.load(Ordering::Relaxed);
            let report = machine.search(&game, budget, &stop).unwrap();
            let took = TICKS.load(Ordering::Relaxed) - before;
            assert!(took <= ms + 10, "{level:?}: {took} of {ms} ms");
            assert!(report.depth > 0 && report.nodes > 0, "{level:?}, {ms} ms");
            if level == Level::Auto {
                assert_eq!(machine.used(), Some(stored));
            }
        }
    }

    let side = Side::Black;
    let slips = |line: &Line| {
        let mut judge = Judge::new();
        assert!(judge.read(line, side, None, &stop));
        judge.slips()
    };
    let whole = slips(&line);
    assert!(whole.len() >= 6, "{whole:?}");

    // One search fits and two do not. Reading still gets to the end, and on the way
    // it never holds anything but what reading at one go finds.
    let mut judge = Judge::new();
    let mut calls = 0;
    loop {
        let before = TICKS.load(Ordering::Relaxed);
        let done = judge.read(&line, side, Some(Duration::from_millis(150)), &stop);
        let took = TICKS.load(Ordering::Relaxed) - before;
        assert!(took <= 155, "{took}");
        let so_far = judge.slips();
        assert_eq!(so_far, whole[..so_far.len()]);
        calls += 1;
        if done {
            break;
        }
        assert!(calls < 30, "{so_far:?}");
    }
    assert_eq!(judge.slips(), whole);
    assert!(calls >= 6, "{calls}");

    // Not even one fits: nothing is kept, and nothing is spoilt.
    let mut judge = Judge::new();
    for _ in 0..5 {
        assert!(!judge.read(&line, side, Some(Duration::from_millis(10)), &stop));
        assert_eq!(judge.slips(), []);
    }
    assert!(judge.read(&line, side, None, &stop));
    assert_eq!(judge.slips(), whole);

    // Another game after a move that was read by half.
    for stopped in 1..8 {
        for (keep, other) in [(5, "g8e7"), (4, "f1b5 g8f6"), (3, "d7d6")] {
            let moves: Vec<_> = MOVES.split(' ').take(keep).collect();
            let other = Line::from(&play(&format!("{} {other}", moves.join(" "))));
            let mut judge = Judge::new();
            for _ in 0..stopped {
                judge.read(&line, side, Some(Duration::from_millis(150)), &stop);
            }
            assert!(judge.read(&other, side, None, &stop));
            assert_eq!(judge.slips(), slips(&other), "{stopped}, {keep}");
        }
    }
}
