//! Playing from the opening book.
use std::{collections::HashSet, num::NonZeroU64};

use tk_engine::{
    Book, Finish, Level, Limits, Line, Machine, Options, Player, Rating, Rival, Searcher, Strength,
};
use tk_protocol::{Move, Ruleset};
use tk_rules::{Game, Position};
use tk_search_api::{Budget, SearchEngine, StopToken};

fn with_book(book: i32) -> Options {
    let mut options = Options::default();
    options.tune = options.tune.cunning();
    options.tune.book = book;
    options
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

fn start() -> Line {
    Line::new(Position::start())
}

fn known(line: &Line) -> Vec<Move> {
    let moves = Book::bundled().moves(line).iter();
    moves.map(|(mv, _)| *mv).collect()
}

fn full() -> i32 {
    Strength::FULL.points()
}

/// A new player looks at `line`.
fn choose(
    line: &Line,
    only: Option<&[Move]>,
    points: i32,
    seed: u64,
    limits: Limits,
    book: i32,
) -> (Move, u64) {
    let stop = StopToken::default();
    let (strength, options) = (Strength::new(points), with_book(book));
    match Rival::new(1 << 20).choose(line, only, strength, seed, limits, options, &stop, |_| {}) {
        Finish::Best { mv, report, .. } => {
            assert_eq!(report.pv.first(), Some(&mv));
            (mv, report.nodes)
        }
        Finish::NoMove => panic!("no move"),
    }
}

/// The longest way through the book when both sides play the first move known.
fn walk() -> Vec<Line> {
    let mut lines = vec![start()];
    while let Some(&mv) = known(lines.last().unwrap()).first() {
        let mut next = lines.last().unwrap().clone();
        next.play(mv).unwrap();
        lines.push(next);
    }
    lines
}

#[test]
fn the_bundled_book_is_whole() {
    let text = include_str!("../book/book.txt");
    // `bundled` turns a broken book into an empty one, so it is read here.
    let book = Book::read(text).expect("a whole book");
    assert_eq!(&book, Book::bundled());
    assert!(book.len() > 500, "{}", book.len());
    // It was built with the engine that plays from it.
    let recipe = text.lines().next().unwrap();
    assert!(
        recipe.starts_with(&format!("# {} ", tk_engine::MODEL)),
        "{recipe}"
    );
    // Both sides have an answer from the very first move.
    let first = known(&start());
    assert!(!first.is_empty());
    for mv in first {
        let mut line = start();
        line.play(mv).unwrap();
        assert!(!known(&line).is_empty(), "no answer to {mv}");
    }
}

#[test]
fn games_do_not_open_alike() {
    let (mut firsts, mut seconds) = (HashSet::new(), HashSet::new());
    let mut line = start();
    line.play("e2e4".parse().unwrap()).unwrap();
    for seed in 0..60 {
        for (line, seen) in [(&start(), &mut firsts), (&line, &mut seconds)] {
            let (mv, _) = choose(line, None, full(), seed, nodes(2_000), 1);
            assert!(known(line).contains(&mv));
            // The same game goes the same way again, after an undo or a restart.
            assert_eq!(choose(line, None, full(), seed, nodes(2_000), 1).0, mv);
            seen.insert(mv);
        }
    }
    assert!(firsts.len() > 1 && seconds.len() > 1);
}

#[test]
fn somebody_weak_knows_less_of_it() {
    let line = start();
    let book = known(&line);
    // Seeds whose move is another one than without the book.
    let uses = |points: i32| {
        let by = |book, seed| choose(&line, None, points, seed, nodes(30_000), book);
        let same = |seed: &u64| by(1, *seed) == by(0, *seed);
        (0..40).filter(|seed| !same(seed)).count()
    };
    let (weak, strong) = (uses(300), uses(1_565));
    assert!(weak < strong, "{weak} {strong}");
    for seed in 0..10 {
        let (mv, _) = choose(&line, None, full(), seed, nodes(2_000), 1);
        assert!(book.contains(&mv));
    }
}

#[test]
fn a_budget_holds_in_the_book() {
    for points in (0..=full()).step_by(200) {
        for most in [1, 300, 9_000, 150_000] {
            let (_, used) = choose(&start(), None, points, 3, nodes(most), 1);
            assert!(used <= most, "{points}: {used} of {most}");
        }
    }
    // A move that is known costs no long thought.
    assert!(choose(&start(), None, full(), 1, nodes(5_000_000), 1).1 <= 100_000);
}

#[test]
fn never_outside_of_what_is_allowed() {
    let line = start();
    let odd: Move = "a2a3".parse().unwrap();
    assert!(!known(&line).contains(&odd));
    for points in [200, 1_200, full()] {
        let only = [odd];
        assert_eq!(
            choose(&line, Some(&only), points, 1, nodes(3_000), 1).0,
            odd
        );
    }
}

#[test]
fn nothing_changes_outside_of_the_book() {
    // The same board as at the start, but four plies into the game.
    let mut shuffled = start();
    for mv in ["g1f3", "g8f6", "f3g1", "f6g8"] {
        shuffled.play(mv.parse().unwrap()).unwrap();
    }
    // A game that did not begin at the start.
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 4 9";
    let other = Line::new(Position::from_fen(fen).unwrap());
    for line in [&shuffled, &other] {
        for points in [200, 1_200, full()] {
            let by = |book| choose(line, None, points, 7, nodes(20_000), book);
            assert_eq!(by(1), by(0));
        }
    }
}

/// Somebody who looks into a position without an end wants more than the book.
#[test]
fn an_endless_search_does_not_stop_at_the_book() {
    let limits = Limits {
        depth: 9,
        ..Limits::default()
    };
    assert_eq!(
        choose(&start(), None, full(), 1, limits, 1),
        choose(&start(), None, full(), 1, limits, 0)
    );
}

#[test]
fn hints_come_from_a_search() {
    let game = Game::new(Ruleset::CasualV1);
    let stop = StopToken::default();
    let hint = Player::new(1 << 20)
        .search(&game, budget(50_000), &stop)
        .unwrap();
    let found = Searcher::new(1 << 20).search(
        &start(),
        None,
        nodes(50_000),
        Options::default(),
        &stop,
        |_| {},
    );
    let Finish::Best { mv, report, .. } = found else {
        panic!("no move");
    };
    assert_eq!((hint.best, hint.nodes), (Some(mv), report.nodes));
}

/// Two machines play on from the book to where it ends and beyond.
#[test]
fn every_level_gets_through_the_opening() {
    let stop = StopToken::default();
    for level in Level::ALL {
        let mut game = Game::new(Ruleset::CasualV1);
        let mut machines = [1, 2].map(|seed| Machine::new(1 << 20, level, Rating::default(), seed));
        for ply in 0..30 {
            let report = machines[ply % 2]
                .search(&game, budget(20_000), &stop)
                .unwrap();
            let _ = game.play(report.best.unwrap()).unwrap();
        }
    }
    // So the book was left on the way.
    assert!((6..30).contains(&walk().len()), "{}", walk().len());
}
