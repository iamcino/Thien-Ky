//! Playing below full strength, reading a player, and the machine as a whole.
use std::{
    num::NonZeroU64,
    time::{Duration, Instant},
};

use tk_engine::{
    Finish, Judge, Level, Limits, Line, Machine, Options, Rating, Rival, Searcher, Strength,
};
use tk_protocol::{DrawClaim, Move, Ruleset, Side};
use tk_rules::{Game, Position};
use tk_search_api::{Budget, SearchEngine, SearchError, StopToken};

fn line(fen: &str) -> Line {
    Line::new(Position::from_fen(fen).unwrap())
}

fn nodes(nodes: u64) -> Limits {
    Limits {
        nodes,
        ..Limits::default()
    }
}

fn budget(nodes: u64) -> Budget {
    Budget::Nodes(NonZeroU64::new(nodes).unwrap())
}

fn choose(rival: &mut Rival, line: &Line, strength: Strength, seed: u64) -> Move {
    let stop = StopToken::default();
    match rival.choose(
        line,
        None,
        strength,
        seed,
        nodes(100_000),
        Options::default(),
        &stop,
        |_| {},
    ) {
        Finish::Best { mv, report, .. } => {
            assert_eq!(report.pv.first(), Some(&mv));
            assert!(line.position().is_legal(mv));
            mv
        }
        Finish::NoMove => panic!("no move in {}", line.position()),
    }
}

fn value(line: &Line, only: Option<Move>) -> i32 {
    let only = only.map(|mv| [mv]);
    let only = only.as_ref().map(<[_; 1]>::as_slice);
    let stop = StopToken::default();
    match Searcher::new(8 << 20).search(
        line,
        only,
        nodes(25_000),
        Options::default(),
        &stop,
        |_| {},
    ) {
        Finish::Best { report, .. } => report.value,
        Finish::NoMove => panic!("no move in {}", line.position()),
    }
}

/// A game of a machine of `strength` against itself.
fn record(strength: Strength, seed: u64, plies: usize) -> Line {
    let mut line = Line::new(Position::start());
    let mut rivals = [Rival::new(1 << 20), Rival::new(1 << 20)];
    for ply in 0..plies {
        if line.position().legal_moves().is_empty() {
            break;
        }
        let mv = choose(&mut rivals[ply % 2], &line, strength, seed);
        line.play(mv).unwrap();
    }
    line
}

#[test]
fn even_the_weakest_gives_no_piece_for_nothing() {
    let mut moved = 0;
    for seed in 0..2 {
        let game = record(Strength::new(0), seed, 70);
        let mut at = Line::new(Position::start());
        for &mv in game.moves() {
            let best = value(&at, None);
            if best.abs() < 600 {
                let lost = best - value(&at, Some(mv));
                // 220 by its own shallow count, and two searches never agree.
                assert!(lost < 400, "{}: {mv} loses {lost}", at.position());
                moved += i32::from(lost > 60);
            }
            at.play(mv).unwrap();
        }
    }
    assert!(moved > 10, "only {moved} weak moves");
}

#[test]
fn a_won_game_is_not_thrown_away() {
    // A rook and two pawns up. Every glance must keep that.
    let line = line("6k1/5p2/6p1/8/8/5PP1/R5K1/8 w - - 0 1");
    let mut rival = Rival::new(1 << 20);
    for seed in 0..60 {
        let mv = choose(&mut rival, &line, Strength::new(0), seed);
        assert!(value(&line, Some(mv)) > 100, "{mv}");
    }
}

#[test]
fn the_seed_decides_the_game() {
    let strength = Strength::new(700);
    assert_eq!(record(strength, 3, 30), record(strength, 3, 30));
    assert_ne!(record(strength, 3, 30), record(strength, 4, 30));
}

#[test]
fn full_strength_is_the_search_itself() {
    let line = line("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5");
    let stop = StopToken::default();
    let search = Searcher::new(1 << 20).search(
        &line,
        None,
        nodes(20_000),
        Options::default(),
        &stop,
        |_| {},
    );
    let full = Rival::new(1 << 20).choose(
        &line,
        None,
        Strength::FULL,
        9,
        nodes(20_000),
        Options::default(),
        &stop,
        |_| {},
    );
    let bare = |finish: Finish| match finish {
        Finish::Best { report, .. } => (report.pv, report.value, report.nodes),
        Finish::NoMove => panic!("no move"),
    };
    assert_eq!(bare(search), bare(full));
    assert_eq!(Strength::FULL.manner(), None);
}

#[test]
fn manners_grow_with_strength() {
    let manners: Vec<_> = (0..Strength::FULL.points())
        .step_by(20)
        .map(|points| Strength::new(points).manner().unwrap())
        .collect();
    for pair in manners.windows(2) {
        let (low, high) = (pair[0], pair[1]);
        assert!(low.nodes <= high.nodes && low.glance <= high.glance);
        assert!(low.lapse >= high.lapse && low.whim >= high.whim);
        assert!(low.trades <= high.trades && low.slack >= high.slack);
    }
    assert!(manners[0].slack <= 250);
}

#[test]
fn reading_goes_on_where_it_stopped() {
    let game = record(Strength::new(600), 5, 40);
    let stop = StopToken::default();
    let read = |judge: &mut Judge, line: &Line, side| {
        assert!(judge.read(line, side, None, &stop));
        judge.slips()
    };
    let fresh = |line: &Line| read(&mut Judge::new(), line, Side::Black);
    let mut kept = Judge::new();
    let mut at = Line::new(Position::start());
    for (ply, &mv) in game.moves().iter().enumerate() {
        at.play(mv).unwrap();
        if ply % 9 == 0 {
            assert_eq!(read(&mut kept, &at, Side::Black), fresh(&at));
        }
    }
    let all = read(&mut kept, &game, Side::Black);
    assert_eq!(all, fresh(&game));
    assert!(all.iter().any(|slip| slip.lost > 0));
    assert!(all.iter().all(|slip| (0..=100).contains(&slip.lost)));
    // Moves taken back, another move played instead, then the other side read.
    let mut back = Line::new(Position::start());
    for &mv in &game.moves()[..21] {
        back.play(mv).unwrap();
    }
    assert_eq!(read(&mut kept, &back, Side::Black), fresh(&back));
    let other = back.position().legal_moves()[0];
    back.play(other).unwrap();
    assert_eq!(read(&mut kept, &back, Side::Black), fresh(&back));
    assert_eq!(
        read(&mut kept, &back, Side::White),
        read(&mut Judge::new(), &back, Side::White)
    );
    // Stopped halfway, it finishes later with the same result.
    let halt = StopToken::default();
    halt.cancel();
    assert!(!kept.read(&game, Side::Black, None, &halt));
    // How long one search takes depends on the machine, so ever more is allowed.
    let mut little = Duration::from_micros(500);
    let mut parts = 0;
    while !kept.read(&game, Side::Black, Some(little), &stop) {
        assert!(all.starts_with(&kept.slips()) && parts < 100);
        parts += 1;
        little = little * 5 / 4;
    }
    assert!(parts > 0);
    assert_eq!(read(&mut kept, &game, Side::Black), all);
}

#[test]
fn auto_can_be_worked_out_again() {
    let rating = Rating::from_points(900);
    let stop = StopToken::default();
    let mut game = Game::new(Ruleset::CasualV1);
    let mut kept = Machine::new(1 << 20, Level::Auto, rating, 7);
    let mut player = Rival::new(1 << 20);
    let mut all = Vec::new();
    for ply in 0..40 {
        if game.legal_moves().is_empty() {
            break;
        }
        let mv = if ply % 2 == 0 {
            choose(&mut player, &Line::from(&game), Strength::new(1_900), 1)
        } else {
            let report = kept.search(&game, budget(20_000), &stop).unwrap();
            let used = kept.used().unwrap();
            let mut fresh = Machine::new(1 << 20, Level::Auto, rating, 7);
            fresh.search(&game, budget(100), &stop).unwrap();
            assert_eq!(fresh.used(), Some(used));
            all.push(used.points());
            report.best.unwrap()
        };
        game.play(mv).unwrap();
    }
    assert!(all.windows(2).all(|pair| (pair[0] - pair[1]).abs() <= 31));
    assert!(all.last() > all.first(), "{all:?}");
}

#[test]
fn the_machine_keeps_the_rules_of_the_seam() {
    let stop = StopToken::default();
    for level in Level::ALL {
        let mut machine = Machine::new(1 << 20, level, Rating::default(), 1);
        let mut game = Game::new(Ruleset::Fide2023);
        let report = machine.search(&game, budget(30_000), &stop).unwrap();
        assert!(report.nodes <= 30_000 && report.best.is_some());
        let odd: Move = "a2a3".parse().unwrap();
        game.claim_draw(Side::White, DrawClaim::Threefold, Some(odd))
            .unwrap();
        let bound = machine.search(&game, budget(5_000), &stop).unwrap();
        assert_eq!(bound.best, Some(odd), "{level:?}");
        let halt = StopToken::default();
        halt.cancel();
        assert_eq!(
            machine.search(&game, budget(5_000), &halt),
            Err(SearchError::Cancelled)
        );
        game.resign(Side::White).unwrap();
        let over = machine.search(&game, budget(5_000), &stop).unwrap();
        assert_eq!(over.best, None);
    }
}

#[test]
fn budgets_hold_at_every_strength() {
    let line = line("r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5");
    let stop = StopToken::default();
    let mut options = Options::default();
    options.tune = options.tune.cunning();
    let mut rival = Rival::new(1 << 20);
    for points in (0..=Strength::FULL.points()).step_by(150) {
        for budget in [1, 300, 2_500, 9_000, 40_000] {
            for seed in 0..6 {
                rival.new_game();
                let finish = rival.choose(
                    &line,
                    None,
                    Strength::new(points),
                    seed,
                    nodes(budget),
                    options,
                    &stop,
                    |_| {},
                );
                let Finish::Best { report, .. } = finish else {
                    panic!("no move");
                };
                assert!(report.nodes <= budget, "{points}: {}", report.nodes);
            }
        }
    }
}

/// Without time for the check, no glance is played.
#[test]
fn a_glance_that_cannot_be_checked_is_not_played() {
    let line = line("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 3");
    let stop = StopToken::default();
    let none = Limits {
        time: Some(Duration::ZERO),
        ..Limits::default()
    };
    let mut rival = Rival::new(1 << 20);
    let mut moves: Vec<Move> = (0..50)
        .map(|seed| {
            rival.new_game();
            match rival.choose(
                &line,
                None,
                Strength::new(0),
                seed,
                none,
                Options::default(),
                &stop,
                |_| {},
            ) {
                Finish::Best { mv, .. } => mv,
                Finish::NoMove => panic!("no move"),
            }
        })
        .collect();
    moves.dedup();
    assert_eq!(moves.len(), 1);
}

/// An aim ends a search with a single move after one round. The check of a glanced
/// move is such a search, and must be as good as without a clock.
#[test]
fn a_clock_does_not_weaken_the_check() {
    let limits = |aim| Limits {
        aim,
        ..nodes(100_000)
    };
    let mut rival = Rival::new(1 << 20);
    for fen in [
        "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5",
        "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 3",
        "6k1/5p2/6p1/8/8/5PP1/R5K1/8 w - - 0 1",
    ] {
        let line = line(fen);
        for seed in 0..40 {
            let [plain, timed] = [None, Some(Duration::from_secs(600))].map(|aim| {
                rival.new_game();
                let stop = StopToken::default();
                let options = Options::default();
                match rival.choose(
                    &line,
                    None,
                    Strength::new(0),
                    seed,
                    limits(aim),
                    options,
                    &stop,
                    |_| {},
                ) {
                    Finish::Best { mv, report, .. } => (mv, report.value),
                    Finish::NoMove => panic!("no move"),
                }
            });
            assert_eq!(timed, plain, "{fen}, seed {seed}");
        }
    }
}

#[test]
fn a_new_machine_reads_a_long_game_within_its_time() {
    let long = record(Strength::new(900), 2, 160);
    let mut game = Game::new(Ruleset::CasualV1);
    for &mv in long.moves() {
        if game.legal_moves().is_empty() {
            break;
        }
        let before = game.clone();
        game.play(mv).unwrap();
        if game.legal_moves().is_empty() {
            game = before;
            break;
        }
    }
    assert!(game.moves().len() > 40);
    let stop = StopToken::default();
    let mut machine = Machine::new(1 << 20, Level::Auto, Rating::from_points(2_000), 7);
    let millis = Budget::Millis(NonZeroU64::new(120).unwrap());
    let started = Instant::now();
    let report = machine.search(&game, millis, &stop).unwrap();
    let spent = started.elapsed();
    assert!(report.depth > 0 && report.nodes > 0, "{report:?}");
    assert!(spent < Duration::from_millis(400), "{spent:?}");

    // Without the time to read, the strength stored with the game holds.
    let used = Strength::new(1_234);
    let new = || Machine::new(1 << 20, Level::Auto, Rating::from_points(900), 7);
    let millis = Budget::Millis(NonZeroU64::new(2).unwrap());
    let mut machine = new().resume(used);
    machine.search(&game, millis, &stop).unwrap();
    assert_eq!(machine.used(), Some(used));
    // Once there is time, what the game shows counts again.
    machine.search(&game, budget(100), &stop).unwrap();
    let mut other = new();
    other.search(&game, budget(100), &stop).unwrap();
    assert_ne!(machine.used(), Some(used));
    assert_eq!(machine.used(), other.used());
}

#[test]
fn a_cancel_on_the_way_brings_the_best_move_so_far() {
    let long = record(Strength::new(900), 3, 60);
    let mut game = Game::new(Ruleset::CasualV1);
    for &mv in &long.moves()[..30] {
        game.play(mv).unwrap();
    }
    for level in Level::ALL {
        for wait in [0, 3, 15] {
            let stop = StopToken::default();
            let mut machine = Machine::new(1 << 20, level, Rating::from_points(2_600), 7);
            let token = stop.clone();
            let other = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(wait));
                token.cancel();
            });
            match machine.search(&game, budget(u64::MAX), &stop) {
                Ok(report) => {
                    let done = report.nodes > 0 && !report.stopped;
                    // Below full strength it may have been faster than the cancel.
                    assert!(report.stopped || done && level != Level::Sovereign);
                    assert!(game.legal_moves().contains(&report.best.unwrap()));
                    // Also when the cancel came while Auto was still reading.
                    let owed = level == Level::Auto && wait > 0;
                    assert!(report.depth > 0 || !owed, "{level:?} {wait}: {report:?}");
                }
                Err(error) => assert_eq!((error, wait), (SearchError::Cancelled, 0)),
            }
            other.join().unwrap();
        }
    }
}

/// Found by team A: with few nodes left the glanced move was checked less deep than
/// the best one, and could lose more than it may.
#[test]
fn a_glance_is_checked_as_deep_as_the_best_move() {
    let line = line("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1");
    let stop = StopToken::default();
    let to_five = |only: Option<&[Move]>| {
        let limits = Limits {
            depth: 5,
            ..Limits::default()
        };
        let mut searcher = Searcher::new(1 << 20);
        match searcher.search(&line, only, limits, Options::default(), &stop, |_| {}) {
            Finish::Best { report, .. } => report.value,
            Finish::NoMove => panic!("no move"),
        }
    };
    let best = to_five(None);
    for seed in 0..20 {
        let finish = Rival::new(1 << 20).choose(
            &line,
            None,
            Strength::new(0),
            seed,
            nodes(4_500),
            Options::default(),
            &stop,
            |_| {},
        );
        let Finish::Best { mv, .. } = finish else {
            panic!("no move");
        };
        let lost = best - to_five(Some(&[mv]));
        assert!(lost <= 220, "seed {seed}: {mv} loses {lost}");
    }
}

/// Sovereign plays everybody at full strength. Its style reads the moves of the
/// game, but the rating of the player changes nothing.
#[test]
fn sovereign_never_asks_who_is_playing() {
    let stop = StopToken::default();
    let mut game = Game::new(Ruleset::Fide2023);
    let mut machines = [400, 1_000, 2_400].map(|points| {
        let rating = Rating::restore(f64::from(points), 40, 3);
        Machine::new(4 << 20, Level::Sovereign, rating, 5)
    });
    let mut player = Rival::new(1 << 20);
    for round in 0..8 {
        let reports = machines
            .each_mut()
            .map(|machine| machine.search(&game, budget(40_000), &stop).unwrap());
        assert_eq!(reports[0], reports[1], "round {round}");
        assert_eq!(reports[0], reports[2], "round {round}");
        for machine in &machines {
            assert_eq!(machine.used(), Some(Strength::FULL));
        }
        game.play(reports[0].best.unwrap()).unwrap();
        let line = Line::from(&game);
        game.play(choose(&mut player, &line, Strength::new(100), round))
            .unwrap();
    }
}
