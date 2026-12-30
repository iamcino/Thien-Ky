//! The search against slow references written here, and against the rules.
use std::time::{Duration, Instant};

use tk_engine::{
    evaluate_position, mate_distance, Finish, Limits, Line, Options, Report, Searcher, MATE,
};
use tk_protocol::{Move, Side};
use tk_rules::{Kind, Position};
use tk_search_api::StopToken;

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const PROMOTIONS: &str = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
const ROOK_ENDING: &str = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";

fn line(fen: &str) -> Line {
    Line::new(Position::from_fen(fen).unwrap())
}

fn play(line: &mut Line, moves: &str) {
    for mv in moves.split_whitespace() {
        line.play(mv.parse().unwrap()).unwrap();
    }
}

fn depth(depth: u32) -> Limits {
    Limits {
        depth,
        ..Limits::default()
    }
}

fn nodes(nodes: u64) -> Limits {
    Limits {
        nodes,
        ..Limits::default()
    }
}

#[track_caller]
fn find(line: &Line, limits: Limits, options: Options) -> (Move, Report) {
    let mut searcher = Searcher::new(4 << 20);
    match searcher.search(line, None, limits, options, &StopToken::default(), |_| {}) {
        Finish::Best { mv, report, .. } => {
            assert_eq!(report.pv.first(), Some(&mv));
            let mut follow = line.clone();
            for &mv in &report.pv {
                follow
                    .play(mv)
                    .unwrap_or_else(|_| panic!("{mv} in the main line of {}", line.position()));
            }
            (mv, report)
        }
        Finish::NoMove => panic!("no move in {}", line.position()),
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
        (self.0 >> 33) as usize % limit
    }
}

/// A random game of up to `plies` moves.
fn wander(random: &mut Random, plies: usize) -> Line {
    let mut line = Line::new(Position::start());
    for _ in 0..plies {
        let moves = line.position().legal_moves();
        if moves.is_empty() {
            break;
        }
        line.play(moves[random.below(moves.len())]).unwrap();
    }
    line
}

fn bare(position: &Position) -> bool {
    let of = |kind| position.pieces(Side::White, kind) | position.pieces(Side::Black, kind);
    let minor = of(Kind::Knight) | of(Kind::Bishop);
    of(Kind::Pawn) | of(Kind::Rook) | of(Kind::Queen) == 0 && minor.count_ones() <= 1
}

/// Minimax without any shortcut. The draw rules are spelled out from the whole
/// list of positions.
fn minimax(past: &mut Vec<Position>, depth: u32, ply: i32) -> i32 {
    let position = past.last().unwrap().clone();
    let moves = position.legal_moves();
    if moves.is_empty() && position.in_check() {
        return ply - MATE;
    }
    if ply > 0 {
        let key = position.repetition_key();
        let same = past.iter().filter(|p| p.repetition_key() == key).count();
        if same >= 3 || position.halfmove_clock() >= 100 || bare(&position) {
            return 0;
        }
    }
    if moves.is_empty() {
        return 0;
    }
    if depth == 0 {
        return evaluate_position(&position);
    }
    let mut best = -MATE;
    for &mv in &moves {
        let mut next = position.clone();
        let _ = next.play(mv).unwrap();
        past.push(next);
        best = best.max(-minimax(past, depth - 1, ply + 1));
        past.pop();
    }
    best
}

fn positions(line: &Line) -> Vec<Position> {
    let mut all = vec![line.start().clone()];
    for &mv in line.moves() {
        let mut next = all.last().unwrap().clone();
        let _ = next.play(mv).unwrap();
        all.push(next);
    }
    all
}

#[test]
fn exact_search_equals_minimax() {
    let mut lines: Vec<Line> = [
        KIWIPETE,
        PROMOTIONS,
        ROOK_ENDING,
        "7k/5Q2/5K2/8/8/8/8/8 b - - 0 1",
        "8/8/8/8/8/5k2/6q1/7K w - - 0 1",
        "k7/2Q5/1K6/8/8/8/8/8 b - - 97 90",
        "7k/8/5KQ1/8/8/8/8/8 w - - 98 90",
        "4k3/8/8/2pP4/8/8/8/4K2R w K c6 0 1",
        "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
        "4k3/8/8/8/8/8/3n4/4K1N1 w - - 0 1",
    ]
    .map(line)
    .into();
    // The next return to the start is the third time.
    let mut shuffled = line("6k1/5ppp/8/8/8/8/r4PPP/1R4K1 w - - 0 1");
    play(
        &mut shuffled,
        "b1c1 a2b2 c1a1 b2c2 a1b1 c2a2 b1c1 a2b2 c1a1 b2c2",
    );
    lines.push(shuffled);
    let mut random = Random(5);
    lines.extend((0..12).map(|i| wander(&mut random, 10 + 7 * i)));
    for line in lines {
        if line.position().legal_moves().is_empty() {
            continue;
        }
        let most = if line.position().legal_moves().len() > 25 {
            2
        } else {
            3
        };
        for deep in 1..=most {
            let expected = minimax(&mut positions(&line), deep, 0);
            let (_, report) = find(&line, depth(deep), Options::EXACT);
            assert_eq!(report.value, expected, "depth {deep}, {}", line.position());
        }
    }
}

/// Plies until the side to move mates with best play, if that takes at most
/// `most`. Tries everything.
fn solve(position: &mut Position, most: u32) -> Option<u32> {
    let mut best = None;
    let mut left = most;
    for &mv in &position.legal_moves() {
        if left == 0 {
            break;
        }
        let undo = position.make(mv);
        if let Some(n) = lose(position, left - 1) {
            best = Some(n + 1);
            left = n;
        }
        position.unmake(undo);
    }
    best
}

/// The same for the side that gets mated.
fn lose(position: &mut Position, most: u32) -> Option<u32> {
    let moves = position.legal_moves();
    if moves.is_empty() {
        return position.in_check().then_some(0);
    }
    if most < 2 {
        return None;
    }
    let mut longest = 0;
    for &mv in &moves {
        let undo = position.make(mv);
        let n = solve(position, most - 1);
        position.unmake(undo);
        longest = longest.max(n? + 1);
    }
    Some(longest)
}

#[test]
fn finds_the_shortest_mate_with_the_right_sign() {
    for (fen, plies) in [
        ("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1", 1),
        ("3r2k1/5ppp/8/8/8/8/5PPP/6K1 b - - 0 1", 1),
        ("6rk/6pp/8/6N1/8/8/8/6K1 w - - 0 1", 1),
        ("7k/8/8/8/8/8/R7/1R4K1 w - - 0 1", 3),
        ("8/8/8/8/1r6/r7/7K/k7 b - - 0 1", 3),
        ("5k2/8/5K2/8/8/8/8/R7 w - - 0 1", 1),
        ("7k/8/5K2/8/8/8/8/R7 w - - 0 1", 3),
    ] {
        let line = line(fen);
        let known = solve(&mut line.position().clone(), 3);
        assert_eq!(known, Some(plies), "{fen}");
        let (_, report) = find(&line, depth(8), Options::default());
        assert_eq!(report.value, MATE - plies as i32, "{fen}");
    }
    // A quiet rook sacrifice (Paul Morphy) that selective search is slow to see.
    let morphy = line("kbK5/pp6/1P6/8/8/8/8/R7 w - - 0 1");
    assert_eq!(solve(&mut morphy.position().clone(), 3), Some(3));
    let (mv, report) = find(&morphy, depth(4), Options::EXACT);
    assert_eq!((mv.to_string().as_str(), report.value), ("a1a6", MATE - 3));
}

#[test]
fn a_lost_side_sees_the_same_distance() {
    // Mate in one follows whatever Black does.
    let line = line("7k/R7/8/8/8/8/8/1R4K1 b - - 0 1");
    let expected = lose(&mut line.position().clone(), 6).unwrap();
    let (_, report) = find(&line, depth(6), Options::default());
    assert_eq!(report.value, expected as i32 - MATE);
    assert_eq!(expected % 2, 0);
}

/// Short mates that the search claims, for either side, exist and are no longer
/// than claimed. Then the game really ends in mate.
fn mates_from(fens: &[&str], budget: u64) {
    for fen in fens {
        let mut line = line(fen);
        let mut searcher = Searcher::new(16 << 20);
        for _ in 0..200 {
            if line.position().legal_moves().is_empty() {
                break;
            }
            let stop = StopToken::default();
            let limits = nodes(budget);
            let finish = searcher.search(&line, None, limits, Options::default(), &stop, |_| {});
            let Finish::Best { mv, report, .. } = finish else {
                panic!("{}", line.position());
            };
            if let Some(plies) = mate_distance(report.value).filter(|&plies| plies <= 5) {
                let mut position = line.position().clone();
                let real = if report.value > 0 {
                    solve(&mut position, plies)
                } else {
                    lose(&mut position, plies)
                };
                assert!(
                    real.is_some(),
                    "no mate in {plies} plies in {}",
                    line.position()
                );
            }
            line.play(mv).unwrap();
        }
        assert!(line.position().is_checkmate(), "{fen}: {}", line.position());
    }
}

#[test]
fn mates_a_bare_king_with_a_queen_or_a_rook() {
    mates_from(
        &[
            "8/8/8/8/3k4/8/8/KQ6 w - - 0 1",
            "8/8/8/3k4/8/8/8/KR6 w - - 0 1",
        ],
        5_000,
    );
}

/// `cargo test --release -p tk-engine --test search -- --ignored`
#[test]
#[ignore = "slow without optimisation"]
fn mates_a_bare_king_with_two_bishops() {
    mates_from(&["8/8/8/3k4/8/8/8/KBB5 w - - 0 1"], 100_000);
}

#[test]
fn keeps_a_win_that_repetition_or_stalemate_would_spoil() {
    // Every queen move but some is stalemate or a third repetition.
    let line = line("7k/8/6K1/8/8/8/8/5Q2 w - - 0 1");
    let (mv, report) = find(&line, depth(6), Options::default());
    assert!(report.value > MATE - 10);
    assert_ne!(mv.to_string(), "f1f7");

    // Rook and king have gone to and fro twice.
    let mut game = crate::line("6k1/8/8/8/8/8/8/R5K1 w - - 0 1");
    play(&mut game, "a1a2 g8h8 a2a1 h8g8 a1a2 g8h8 a2a1");
    // Black repeats for the third time and has a draw.
    let (mv, report) = find(&game, depth(8), Options::default());
    assert_eq!((mv.to_string().as_str(), report.value), ("h8g8", 0));
    // If nobody claims it, White must not repeat once more.
    play(&mut game, "h8g8");
    let (mv, report) = find(&game, depth(8), Options::default());
    assert!(report.value >= 300);
    assert_ne!(mv.to_string(), "a1a2");
}

#[test]
fn a_lost_side_takes_the_draw() {
    // Queen checks on e1 and h4 without end, a rook and more behind.
    let perpetual = line("6k1/1Q3ppp/8/1R6/8/2q5/R5P1/7K b - - 0 1");
    let (_, report) = find(&perpetual, nodes(20_000), Options::default());
    assert_eq!(report.value, 0, "{report:?}");
}

#[test]
fn the_fifty_move_rule_yields_only_to_mate() {
    // Mate on the hundredth ply counts.
    let mate = line("7k/8/6K1/8/8/8/8/R7 w - - 99 80");
    let (mv, report) = find(&mate, depth(4), Options::default());
    assert_eq!((mv.to_string().as_str(), report.value), ("a1a8", MATE - 1));
    // Mate one move later does not.
    let late = line("7k/8/5K2/8/8/8/8/R7 w - - 99 80");
    let (_, report) = find(&late, depth(6), Options::default());
    assert_eq!(report.value, 0);
    // A pawn move starts the count again.
    let pawn = line("7k/8/5K2/8/8/8/P7/R7 w - - 99 80");
    let (mv, report) = find(&pawn, depth(6), Options::default());
    assert!(mv.to_string().starts_with("a2"), "{mv}");
    assert!(report.value > 300);
    // Past a hundred nobody claimed, so play goes on to a hundred and fifty.
    let unclaimed = line("7k/8/5K2/8/8/8/8/R7 w - - 110 80");
    let (_, report) = find(&unclaimed, depth(8), Options::default());
    assert!(report.value > MATE - 10);
}

#[test]
fn hopeless_material_is_a_draw() {
    for fen in [
        "8/8/4k3/8/8/3BK3/8/8 w - - 0 1",
        "8/8/4k3/8/8/3NK3/8/8 b - - 0 1",
        "8/8/4kb2/8/8/3BK3/8/8 w - - 0 1",
    ] {
        let (_, report) = find(&line(fen), depth(6), Options::default());
        assert!(report.value.abs() < 40, "{fen}: {}", report.value);
    }
    // Two knights cannot force mate, and the score says so.
    let (_, report) = find(
        &line("8/8/4k3/8/8/2NNK3/8/8 w - - 0 1"),
        depth(8),
        Options::default(),
    );
    assert!(report.value.abs() < 60, "{}", report.value);
}

#[test]
fn promotes_to_a_knight_when_only_that_wins() {
    let fork = line("8/q1P1k3/8/8/8/8/6PP/7K w - - 0 1");
    let (mv, report) = find(&fork, depth(8), Options::default());
    assert_eq!(mv.to_string(), "c7c8n");
    assert!(report.value > 0);
}

#[test]
fn any_budget_gives_a_legal_move() {
    let mut random = Random(11);
    let mut searcher = Searcher::new(1 << 20);
    for game in 0..60 {
        let line = wander(&mut random, 3 * game);
        let legal = line.position().legal_moves();
        for budget in [1, 2, 3, 7, 20, 63, 64, 65, 500, 3_000] {
            let finish = searcher.search(
                &line,
                None,
                nodes(budget),
                Options::default(),
                &StopToken::default(),
                |_| {},
            );
            match finish {
                Finish::NoMove => assert!(legal.is_empty()),
                Finish::Best { mv, report, .. } => {
                    assert!(legal.contains(&mv));
                    assert!(report.nodes <= budget, "{} of {budget}", report.nodes);
                }
            }
        }
    }
}

#[test]
fn same_input_same_output() {
    let mut random = Random(3);
    let mut used = Searcher::new(2 << 20);
    for game in 0..12 {
        let line = wander(&mut random, 5 * game);
        if line.position().legal_moves().is_empty() {
            continue;
        }
        let run = |searcher: &mut Searcher| {
            let mut rounds = Vec::new();
            let finish = searcher.search(
                &line,
                None,
                nodes(20_000),
                Options::default(),
                &StopToken::default(),
                |report| rounds.push((report.value, report.pv.clone(), report.nodes)),
            );
            match finish {
                Finish::Best { mv, report, .. } => (rounds, mv, report.value, report.nodes),
                Finish::NoMove => unreachable!(),
            }
        };
        let fresh = run(&mut Searcher::new(2 << 20));
        used.new_game();
        assert_eq!(run(&mut used), fresh, "{}", line.position());
    }
}

#[test]
fn root_moves_can_be_limited() {
    let line = line(KIWIPETE);
    let only: Vec<Move> = ["a2a3", "h1g1"].map(|mv| mv.parse().unwrap()).into();
    let mut searcher = Searcher::new(1 << 20);
    let stop = StopToken::default();
    for limits in [nodes(1), depth(6)] {
        let finish = searcher.search(
            &line,
            Some(&only),
            limits,
            Options::default(),
            &stop,
            |_| {},
        );
        assert!(matches!(finish, Finish::Best { mv, .. } if only.contains(&mv)));
    }
    let finish = searcher.search(
        &line,
        Some(&[]),
        depth(3),
        Options::default(),
        &stop,
        |_| {},
    );
    assert_eq!(finish, Finish::NoMove);
}

#[test]
fn stops_when_told_and_on_time() {
    for threads in [1, 3] {
        let line = line(KIWIPETE);
        let mut searcher = Searcher::new(4 << 20);
        let stop = StopToken::default();
        let token = stop.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            token.cancel();
            Instant::now()
        });
        let limits = Limits {
            threads,
            ..Limits::default()
        };
        let finish = searcher.search(&line, None, limits, Options::default(), &stop, |_| {});
        let waited = canceller.join().unwrap().elapsed();
        assert!(matches!(
            finish,
            Finish::Best {
                cancelled: true,
                ..
            }
        ));
        // Generous, because test machines are busy.
        assert!(waited < Duration::from_millis(500), "{waited:?}");

        for ms in [1, 5, 40] {
            let limits = Limits {
                time: Some(Duration::from_millis(ms)),
                ..limits
            };
            let started = Instant::now();
            let stop = StopToken::default();
            let finish = searcher.search(&line, None, limits, Options::default(), &stop, |_| {});
            assert!(matches!(
                finish,
                Finish::Best {
                    cancelled: false,
                    ..
                }
            ));
            assert!(started.elapsed() < Duration::from_millis(ms + 500));
        }
    }
}

#[test]
fn survives_the_deepest_line_on_a_small_stack() {
    // Checks and evasions without end, in a thread with the default stack size.
    let deep = || {
        for fen in [
            "7k/6pp/8/8/8/8/1q6/3R2QK b - - 0 1",
            "8/8/8/8/8/4k3/4p3/4K3 b - - 0 1",
            "8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1",
        ] {
            let (_, report) = find(&line(fen), nodes(60_000), Options::default());
            assert!(report.depth > 0);
        }
    };
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(deep)
        .unwrap()
        .join()
        .unwrap();
}
