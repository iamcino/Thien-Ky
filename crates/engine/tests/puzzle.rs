//! The puzzles that come with the engine, and what a Host asks of them.
use std::collections::{BTreeMap, HashSet};

use tk_engine::puzzle::{
    check, effort, line, rate, Difficulty, Flaw, Forcer, Puzzle, Solution, Source, Stand,
};
use tk_protocol::Move;
use tk_rules::Position;

/// Both moves cut off the king, and the other rook mates.
const ROOKS: &str = "2\te\t7k/8/8/8/8/8/R7/1R5K w - - 3 40\ttk\t\
    a2a7(h8g8:b1b8)/b1b7(h8g8:a2a8)/b1g1(h8h7:a2h2)";

fn puzzle(text: &str) -> Puzzle<'_> {
    Puzzle::read(text).unwrap().remove(0)
}

fn moves(text: &str) -> Vec<Move> {
    let moves = text.split_whitespace();
    moves.map(|mv| mv.parse().unwrap()).collect()
}

#[test]
fn every_puzzle_mates_in_just_as_many_moves_as_it_says() {
    let puzzles = Puzzle::bundled();
    assert_eq!(puzzles.len(), 700);
    for puzzle in puzzles {
        let (id, start) = (puzzle.id(), puzzle.start());
        let solution = puzzle.solution().unwrap();
        assert!((2..=5).contains(&puzzle.moves), "{id}");
        assert_eq!(solution.moves(), puzzle.moves, "{id}");
        check(&start, &solution, puzzle.moves).unwrap_or_else(|flaw| panic!("{id}: {flaw}"));
        let mut played = Vec::new();
        for left in (1..=puzzle.moves).rev() {
            let stand = solution.stand(&played);
            assert_eq!(stand, Some(Stand::Solve { moves: left }), "{id}");
            let answers = solution.answers(&played);
            // Otherwise it would matter which first move one thought of.
            assert!(!played.is_empty() || answers.len() == 1, "{id}");
            played.push(answers[0]);
            if left > 1 {
                assert_eq!(solution.stand(&played), Some(Stand::Reply), "{id}");
                played.push(solution.reply(&played).unwrap());
            }
        }
        assert_eq!(solution.stand(&played), Some(Stand::Solved), "{id}");
        assert_eq!(solution.line(), played, "{id}");
    }
    let ids: HashSet<String> = puzzles.iter().map(Puzzle::id).collect();
    assert_eq!(ids.len(), puzzles.len());
}

/// Whether the side to move mates within `moves`. Written anew and without any
/// cleverness, to compare.
fn mates(position: &Position, moves: u32) -> bool {
    moves > 0
        && position.legal_moves().iter().any(|&mv| {
            let mut after = position.clone();
            let _ = after.play(mv).unwrap();
            mated(&after, moves - 1)
        })
}

fn mated(position: &Position, moves: u32) -> bool {
    let replies = position.legal_moves();
    if replies.is_empty() {
        return position.in_check();
    }
    moves > 0
        && replies.iter().all(|&reply| {
            let mut after = position.clone();
            let _ = after.play(reply).unwrap();
            mates(&after, moves)
        })
}

#[test]
fn nothing_else_mates_in_two() {
    for puzzle in Puzzle::bundled().iter().filter(|puzzle| puzzle.moves == 2) {
        let (id, start) = (puzzle.id(), puzzle.start());
        assert!(!mates(&start, 1), "{id}");
        let legal = start.legal_moves();
        let keys = legal.iter().copied().filter(|&mv| {
            let mut after = start.clone();
            let _ = after.play(mv).unwrap();
            mated(&after, 1)
        });
        let keys: Vec<Move> = keys.collect();
        assert_eq!(keys, puzzle.solution().unwrap().answers(&[]), "{id}");
    }
}

/// As `examples/puzzles.rs` does for all of them.
#[test]
fn solving_again_gives_the_same() {
    for puzzle in Puzzle::bundled().iter().step_by(99) {
        let (id, start) = (puzzle.id(), puzzle.start());
        let mut forcer = Forcer::new(20_000_000);
        let moves = forcer.shortest(&start, puzzle.moves).unwrap();
        assert_eq!(moves, Some(puzzle.moves), "{id}");
        let solution = Solution::of(&mut forcer, &start, puzzle.moves, 1_000);
        let solution = solution.unwrap().unwrap();
        let again = line(&start, &solution, puzzle.difficulty, puzzle.source);
        assert_eq!(again, puzzle.to_string(), "{id}");
    }
}

#[test]
fn an_attempt_from_the_first_move_to_the_last() {
    let puzzle = puzzle(ROOKS);
    let solution = puzzle.solution().unwrap();
    check(&puzzle.start(), &solution, 2).unwrap();
    let stand = |played| solution.stand(&moves(played));
    assert_eq!(stand(""), Some(Stand::Solve { moves: 2 }));
    assert_eq!(solution.answers(&[]), moves("a2a7 b1b7 b1g1"));
    // Any of them will do, and each has its own way on.
    assert_eq!(stand("b1b7"), Some(Stand::Reply));
    assert_eq!(solution.reply(&moves("b1b7")), Some(moves("h8g8")[0]));
    assert_eq!(stand("b1b7 h8g8"), Some(Stand::Solve { moves: 1 }));
    assert_eq!(solution.answers(&moves("b1b7 h8g8")), moves("a2a8"));
    assert_eq!(stand("b1b7 h8g8 a2a8"), Some(Stand::Solved));
    // Still winning, but too slow.
    assert_eq!(stand("h1g1"), Some(Stand::Missed));
    assert_eq!(stand("b1b7 h8g8 h1g1"), Some(Stand::Missed));
    // Nothing goes on after the end, and the machine plays what is offered to it.
    for played in ["h1g1 h8g8", "b1b7 h8g8 a2a8 g8h8", "b1b7 h8h7"] {
        assert_eq!(stand(played), None, "{played}");
    }
    // Out of turn there is nothing to answer.
    assert!(solution.answers(&moves("b1b7")).is_empty());
    assert_eq!(solution.reply(&[]), None);
    assert_eq!(solution.reply(&moves("h1g1")), None);
}

#[test]
fn the_machine_resists_for_as_long_as_it_can() {
    // Not a real puzzle: of three replies one loses at once.
    let text = "3\te\t8/8/8/8/8/8/8/K1k5 w - - 3 40\ttk\t\
        a1a2(c1c2:a2a3(c2c3:a3a4,c2d3:a3a4),c1d2:a2a3,c1d1:a2a3(d1e1:a3a4))";
    let solution = puzzle(text).solution().unwrap();
    // Of the two others, the first as text.
    assert_eq!(solution.reply(&moves("a1a2")), Some(moves("c1c2")[0]));
    assert_eq!(solution.stand(&moves("a1a2 c1d1")), None);
    // The checker is not taken in by it.
    assert!(check(&puzzle(text).start(), &solution, 3).is_err());
}

#[test]
fn the_checker_finds_what_is_wrong() {
    let start = puzzle(ROOKS).start();
    let flaw = |solution: &str, moves| {
        let text = format!("2\te\t7k/8/8/8/8/8/R7/1R5K w - - 3 40\ttk\t{solution}");
        check(&start, &puzzle(&text).solution().unwrap(), moves).unwrap_err()
    };
    assert!(matches!(flaw("b1b7(h8g8:a2a8)", 1), Flaw::TooLong { .. }));
    assert!(matches!(flaw("b1b7(h8g8:a2b2)", 2), Flaw::NoMate { .. }));
    assert!(matches!(flaw("b1b7", 2), Flaw::NoMate { .. }));
    assert!(matches!(flaw("b1c2(h8g8:a2a8)", 2), Flaw::Illegal { .. }));
    assert!(matches!(flaw("b1b7(h8h7:a2a8)", 2), Flaw::Replies { .. }));
    let twice = "b1b7(h8g8:a2a8,h8g8:a2a8)";
    assert!(matches!(flaw(twice, 2), Flaw::Replies { .. }));
    // A legal reply that is not answered: after h1g1 the king has three.
    let missing = "h1g1(h8g8:a2a8,h8g7:a2a7)";
    assert!(matches!(flaw(missing, 2), Flaw::Replies { .. }));
    // Good moves do not make up for a bad one.
    let third = "b1b7(h8g8:a2a8)/b1b6(h8g8:a2a8)";
    assert!(matches!(
        flaw(third, 2),
        Flaw::Replies { .. } | Flaw::NoMate { .. }
    ));
}

#[test]
fn a_line_is_read_as_it_was_written_or_not_at_all() {
    let read = puzzle(ROOKS);
    assert_eq!(read.to_string(), ROOKS);
    assert_eq!(
        (read.moves, read.difficulty, read.source),
        (2, Difficulty::Easy, Source::OWN)
    );
    for (text, own) in [("lichess:00sHx", false), ("tk+lichess:00sHx", true)] {
        let line = ROOKS.replace("\ttk\t", &format!("\t{text}\t"));
        let taken = puzzle(&line);
        let lichess = Some("00sHx");
        assert_eq!(taken.source, Source { own, lichess });
        assert_eq!(taken.to_string(), line);
        // It is the same puzzle, whoever found it.
        assert_eq!(taken.id(), read.id());
    }
    assert_eq!(
        Puzzle::read(&format!("# a comment\n{ROOKS}\n"))
            .unwrap()
            .len(),
        1
    );
    for bad in [
        "".to_string(),
        ROOKS.replace("2\te", "2\tx"),
        ROOKS.replace("2\te", "two\te"),
        ROOKS.replace("7k/", "8/"),
        ROOKS.replace("\ttk\t", "\t"),
        ROOKS.replace("\ttk\t", "\ttk+\t"),
        ROOKS.replace("\ttk\t", "\tlichess:\t"),
        ROOKS.replace("\ttk\t", "\tsomewhere\t"),
        format!("{ROOKS}\tmore"),
    ] {
        assert_eq!(Puzzle::read(&format!("{bad}\n")), None, "{bad}");
    }
}

#[test]
fn a_puzzle_is_named_by_what_matters_on_the_board() {
    let id = |fen: &str| puzzle(&format!("2\te\t{fen}\ttk\ta1a2")).id();
    let same = |one: &str, two: &str| id(one) == id(two);
    let castles = "4k3/8/8/8/8/8/4P3/4K2R w K - 0 1";
    assert!(same(castles, "4k3/8/8/8/8/8/4P3/4K2R w K - 31 60"));
    assert!(!same(castles, "4k3/8/8/8/8/8/4P3/4K2R w - - 0 1"));
    assert!(!same(castles, "4k3/8/8/8/8/8/4P3/4K2R b K - 0 1"));
    // En passant matters only where somebody can take.
    let nobody = "4k3/8/8/4p3/8/8/8/4K3 w - e6 0 1";
    assert!(same(nobody, "4k3/8/8/4p3/8/8/8/4K3 w - - 0 1"));
    let somebody = "4k3/8/8/3Pp3/8/8/8/4K3 w - e6 0 1";
    assert!(!same(somebody, "4k3/8/8/3Pp3/8/8/8/4K3 w - - 0 1"));
    // Names of puzzles that are out must never change.
    assert_eq!(id(castles), "pz-765a23641eabcf51");
}

#[test]
fn a_draw_in_between_is_found() {
    // The same mate in two with the counter near fifty moves: Black may claim.
    let text = ROOKS.replace("3 40", "98 90");
    let late = puzzle(&text);
    let flaw = check(&late.start(), &late.solution().unwrap(), 2).unwrap_err();
    assert!(matches!(flaw, Flaw::Draw { .. }), "{flaw}");
}

/// People have points for the puzzles that are out.
#[test]
fn what_is_out_stays_as_it_is() {
    let lines = include_str!("../puzzles/released.txt").lines();
    let mut out = BTreeMap::new();
    for line in lines.filter(|line| !line.starts_with('#')) {
        let (pledge, retired) = match line.strip_suffix(" retired") {
            Some(pledge) => (pledge, true),
            None => (line, false),
        };
        let name = pledge.split(' ').next().unwrap();
        let twice = out.insert(name.to_string(), (pledge, retired));
        assert!(twice.is_none(), "{name} is there twice");
    }
    for puzzle in Puzzle::bundled() {
        let (id, now) = (puzzle.id(), puzzle.pledge());
        let pledged = out.remove(&id);
        assert_eq!(pledged, Some((now.as_str(), false)), "{id}");
    }
    let lost: Vec<&String> = out
        .iter()
        .filter(|(_, (_, retired))| !retired)
        .map(|(id, _)| id)
        .collect();
    assert!(lost.is_empty(), "gone, but not retired: {lost:?}");
}

/// Solved here, so that it does not matter whether the puzzle is in the list.
fn solved(id: &str, fen: &str) -> (Position, Solution) {
    let start = Position::from_fen(fen).unwrap();
    let mut forcer = Forcer::new(20_000_000);
    let moves = forcer.shortest(&start, 5).unwrap().unwrap();
    let solution = Solution::of(&mut forcer, &start, moves, 1_000);
    let solution = solution.unwrap().unwrap();
    let line = line(&start, &solution, Difficulty::Easy, Source::OWN);
    assert_eq!(puzzle(&line).id(), id);
    (start, solution)
}

#[test]
fn only_the_answer_makes_a_puzzle_easier() {
    // At 4,971 nodes the engine sees a mate in five, by another move.
    let fen = "r3r1k1/7p/4p1p1/3p1p1n/1pqn3P/5PN1/1P4BP/1K1QR1R1 b - - 1 32";
    let (start, solution) = solved("pz-1f9d04556c12f648", fen);
    assert_eq!(solution.answers(&[]), moves("e8c8"));
    assert_eq!(effort(&start, &solution, 10_000), None);
    assert_eq!(rate(&start, &solution), Difficulty::Hard);

    // The right move, but at first with a mate in four instead of three.
    let fen = "7k/1p1b3r/p2R4/5p2/6n1/1Pq3P1/P2p2K1/R3Q3 b - - 0 40";
    let (start, solution) = solved("pz-8f263031129c88da", fen);
    assert_eq!(effort(&start, &solution, 1_000), None);
    assert_eq!(rate(&start, &solution), Difficulty::Hard);

    // A wrong one within 1,000 nodes, the right one within 10,000.
    let fen = "1rb1Q3/3n1R2/p6k/Pp2p3/1P1PP3/2PB2q1/2KN4/8 w - - 11 37";
    let (start, solution) = solved("pz-87dbd2099cbe16b3", fen);
    assert_eq!(effort(&start, &solution, 1_000), None);
    assert_eq!(rate(&start, &solution), Difficulty::Medium);
}

#[test]
fn a_mate_by_a_move_that_is_not_in_the_solution_does_not_count() {
    // Three moves mate in two. Whichever the engine finds, it is not both of these.
    let whole = puzzle(ROOKS);
    let start = whole.start();
    assert!(effort(&start, &whole.solution().unwrap(), 10_000).is_some());
    let only = ["a2a7(h8g8:b1b8)", "b1b7(h8g8:a2a8)", "b1g1(h8h7:a2h2)"];
    let found = only.map(|one| {
        let line = format!("2\te\t{}\ttk\t{one}", whole.fen);
        effort(&start, &puzzle(&line).solution().unwrap(), 10_000).is_some()
    });
    assert_ne!(found, [true; 3]);
}

#[test]
fn what_is_found_when_the_nodes_run_out_counts_for_every_level() {
    // With more nodes it is seen a little later, at the end of a round.
    let fen = "6k1/1p3r1p/p5pB/3q2P1/8/5P2/P1r5/K2RR3 w - - 0 34";
    let (start, solution) = solved("pz-5cca27c2df7f1dcf", fen);
    assert_eq!(effort(&start, &solution, 1_000), Some(1_000));
    assert!(effort(&start, &solution, 10_000) > Some(1_000));
    assert_eq!(rate(&start, &solution), Difficulty::Easy);
}
