//! Budgets on a machine that is too slow for them. In a file of its own and with a
//! single test, for it changes the clock of the whole program.
use std::{
    num::NonZeroU64,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};

use tk_engine::{use_clock, Judge, Level, Line, Machine, Rating, Strength};
use tk_protocol::{Move, Ruleset, Side};
use tk_rules::{Game, Position};
use tk_search_api::{Budget, SearchEngine, StopToken};

static TICKS: AtomicU64 = AtomicU64::new(0);
/// A search to cancel, and at which tick.
static CANCEL: Mutex<Option<(u64, StopToken)>> = Mutex::new(None);

/// A millisecond goes by whenever somebody looks. A search looks every 64 nodes, so
/// one of the two that judge a move takes about a hundred.
fn now() -> Duration {
    let tick = TICKS.fetch_add(1, Ordering::Relaxed);
    if let Some((at, stop)) = &*CANCEL.lock().unwrap() {
        if tick >= *at {
            stop.cancel();
        }
    }
    Duration::from_millis(tick)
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

    // What was found for one game says nothing about another one that begins from
    // another position, or about the other side of the same game.
    let start = |fen: &str, moves: &str| {
        let mut line = Line::new(Position::from_fen(fen).unwrap());
        for mv in moves.split_whitespace() {
            line.play(mv.parse().unwrap()).unwrap();
        }
        line
    };
    let begin = |moves| {
        start(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            moves,
        )
    };
    let one = start(
        "rnbqkbnr/1ppp1ppp/p7/4p3/4P3/2N2N2/PPPP1PPP/R1BQKB1R w KQkq - 0 1",
        "h2h3 h7h6",
    );
    let two = start(
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPP2PPP/RNBQKBNR w KQkq - 0 1",
        "a2a3 a7a6",
    );
    let black = start(
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPP2PPP/RNBQKBNR b KQkq - 0 1",
        "a7a6 a2a3",
    );
    let games = [one, two, black, begin("h2h4 a7a6"), begin("a2a3 h7h5")];
    let sides = [Side::White, Side::Black];
    let fresh = games.each_ref().map(|line| {
        sides.map(|side| {
            let mut judge = Judge::new();
            assert!(judge.read(line, side, None, &stop));
            judge.slips()
        })
    });
    let mut halves = 0;
    for (from, first) in games.iter().enumerate() {
        for (to, then) in games.iter().enumerate() {
            for (watched, other) in sides.iter().flat_map(|a| [0, 1].map(|b| (*a, b))) {
                let side = sides[other];
                for ms in [50, 150, 350] {
                    let mut judge = Judge::new();
                    let part = Some(Duration::from_millis(ms));
                    halves += usize::from(!judge.read(first, watched, part, &stop));
                    assert!(judge.read(then, side, None, &stop));
                    let case = format!("{from} {watched:?}, then {to} {side:?}, {ms} ms");
                    assert_eq!(judge.slips(), fresh[to][other], "{case}");
                }
            }
        }
    }
    assert!(halves > 100, "{halves}");

    // A cancel while Auto still reads the player. The move owed then is a small
    // search on one thread, however many the machine may use.
    let owed = |threads, after| {
        let mut machine =
            Machine::new(1 << 20, Level::Auto, Rating::default(), 1).with_threads(threads);
        let stop = StopToken::default();
        let at = TICKS.load(Ordering::Relaxed) + after;
        *CANCEL.lock().unwrap() = Some((at, stop.clone()));
        let budget = Budget::Millis(NonZeroU64::new(10_000).unwrap());
        let report = machine.search(&game, budget, &stop).unwrap();
        *CANCEL.lock().unwrap() = None;
        report
    };
    for after in [5, 50, 150] {
        let one = owed(1, after);
        assert!(one.stopped && one.depth > 0 && one.nodes <= 2_000);
        for threads in [2, 8, 8, 8, 32] {
            assert_eq!(owed(threads, after), one, "{threads} threads, {after} ms");
        }
    }
}
