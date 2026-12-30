//! Playing below full strength, reading a player, and the machine as a whole.
use std::num::NonZeroU64;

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
                // 250 by its own shallow count.
                assert!(lost < 420, "{}: {mv} loses {lost}", at.position());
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
    let fresh = |line: &Line| Judge::new().read(line, Side::Black, &stop).unwrap();
    let mut kept = Judge::new();
    let mut at = Line::new(Position::start());
    for (ply, &mv) in game.moves().iter().enumerate() {
        at.play(mv).unwrap();
        if ply % 9 == 0 {
            assert_eq!(kept.read(&at, Side::Black, &stop).unwrap(), fresh(&at));
        }
    }
    let all = kept.read(&game, Side::Black, &stop).unwrap();
    assert_eq!(all, fresh(&game));
    assert!(all.iter().any(|slip| slip.lost > 0));
    assert!(all.iter().all(|slip| (0..=200).contains(&slip.lost)));
    // Moves taken back, another move played instead, then the other side read.
    let mut back = Line::new(Position::start());
    for &mv in &game.moves()[..21] {
        back.play(mv).unwrap();
    }
    assert_eq!(kept.read(&back, Side::Black, &stop).unwrap(), fresh(&back));
    let other = back.position().legal_moves()[0];
    back.play(other).unwrap();
    assert_eq!(kept.read(&back, Side::Black, &stop).unwrap(), fresh(&back));
    assert_eq!(
        kept.read(&back, Side::White, &stop).unwrap(),
        Judge::new().read(&back, Side::White, &stop).unwrap()
    );
    // Stopped halfway, it finishes later with the same result.
    let halt = StopToken::default();
    halt.cancel();
    assert_eq!(kept.read(&game, Side::Black, &halt), None);
    assert_eq!(kept.read(&game, Side::Black, &stop).unwrap(), all);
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
    assert!(all.windows(2).all(|pair| (pair[0] - pair[1]).abs() <= 41));
    assert!(all.last() > all.first(), "{all:?}");
}

#[test]
fn the_machine_keeps_the_rules_of_the_seam() {
    let stop = StopToken::default();
    for level in Level::ALL {
        let mut machine = Machine::new(1 << 20, level, Rating::default(), 1);
        let mut game = Game::new(Ruleset::Fide2023);
        let report = machine.search(&game, budget(30_000), &stop).unwrap();
        assert!(report.nodes <= 60_000 && report.best.is_some());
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
