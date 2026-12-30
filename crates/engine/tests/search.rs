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
        "8/8/7K/8/8/2k4P/8/8 w - - 1 91",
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
    for count in [100, 110] {
        let unclaimed = line(&format!("7k/8/5K2/8/8/8/8/R7 w - - {count} 80"));
        let (_, report) = find(&unclaimed, depth(8), Options::default());
        assert!(report.value > MATE - 10);
    }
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
        // Other options must not see what these leave behind.
        used.new_game();
        let other = Options {
            null_move: false,
            ..Options::default()
        };
        used.search(
            &line,
            None,
            nodes(5_000),
            other,
            &StopToken::default(),
            |_| {},
        );
        assert_eq!(run(&mut used), fresh, "{}", line.position());
        used.new_game();
        assert_eq!(run(&mut used), fresh, "{}", line.position());
    }
}

/// Positions with few pieces, where short mates and draws are common.
fn scatter(random: &mut Random) -> Position {
    const SETS: [&str; 10] = [
        "KQkr",
        "KRRkb",
        "KQPkpp",
        "KRNkrp",
        "KBBkn",
        "KQQkqr",
        // Here a mate threatens in every other line.
        "KQQRRBNPPkqqrrbnpp",
        "KQRBNPPPkqrbnppp",
        "KQQQkqqq",
        "KRRBBNkrrbbn",
    ];
    loop {
        let mut board = ['1'; 64];
        for piece in SETS[random.below(SETS.len())].chars() {
            let at = loop {
                let at = random.below(64);
                let edge = at / 8 == 0 || at / 8 == 7;
                if board[at] == '1' && !(edge && piece.eq_ignore_ascii_case(&'p')) {
                    break at;
                }
            };
            board[at] = piece;
        }
        let ranks: Vec<String> = board.chunks(8).map(|rank| rank.iter().collect()).collect();
        let side = ['w', 'b'][random.below(2)];
        // One digit per gap, as the strict reader wants it.
        let mut placement = ranks.join("/");
        for n in (2..=8).rev() {
            placement = placement.replace(&"1".repeat(n), &n.to_string());
        }
        if let Ok(position) = Position::from_fen(&format!("{placement} {side} - - 0 1")) {
            if position.has_legal_move() {
                return position;
            }
        }
    }
}

/// Whatever the budget, a mate score for either side is a mate.
#[test]
fn claimed_mates_exist_however_early_the_search_ends() {
    let mut random = Random(77);
    let mut claims = [0, 0];
    for round in 0..3_000 {
        let line = Line::new(scatter(&mut random));
        let budget = [50, 200, 700, 2_000][round % 4];
        let (_, report) = find(&line, nodes(budget), Options::default());
        let Some(plies) = mate_distance(report.value).filter(|&plies| plies <= 3) else {
            continue;
        };
        let mut position = line.position().clone();
        let won = report.value > 0;
        let real = if won {
            solve(&mut position, plies)
        } else {
            lose(&mut position, plies)
        };
        assert!(
            real.is_some(),
            "{} in {plies}: {position}, {budget} nodes",
            report.value
        );
        claims[usize::from(won)] += 1;
    }
    assert!(claims[0] >= 5 && claims[1] >= 15, "{claims:?}");
}

/// A round that was cut short may improve on the last finished one, never undo it.
#[test]
fn an_unfinished_round_does_not_spoil_the_finished_one() {
    let mate = line("5b2/r1p3pr/2nkp2p/p2pq1pP/PP1P1Pn1/B1N1PKPQ/R1b5/5BR1 b - - 7 25");
    let only: Vec<Move> = "c6b4 e5e3 g4e3 e5d4 e5f4 c6d4 g4h2 c6e7 a5b4 g5f4"
        .split(' ')
        .map(|mv| mv.parse().unwrap())
        .collect();
    let close = line("rn3knr/5pb1/7p/2pq2N1/1PP2pp1/pR2PQPP/P2P4/2B1KBNR w - - 81 90");
    let mut random = Random(21);
    let others: Vec<Line> = (0..300).map(|i| wander(&mut random, i % 60)).collect();
    let mut cases = Vec::new();
    for budget in (500..6_000).step_by(137) {
        cases.push((&mate, Some(only.as_slice()), budget));
        cases.push((&close, None, budget));
    }
    cases.extend(others.iter().map(|line| (line, None, 1_500)));
    let mut improved = 0;
    for (line, only, budget) in cases {
        if line.position().has_legal_move() {
            let mut finished = None;
            let finish = Searcher::new(1 << 20).search(
                line,
                only,
                nodes(budget),
                Options::default(),
                &StopToken::default(),
                |report| finished = Some((report.pv[0], report.value)),
            );
            let Finish::Best { mv, report, .. } = finish else {
                panic!("no move");
            };
            let Some((last, value)) = finished else {
                continue;
            };
            if mv == last {
                assert!(
                    report.value >= value,
                    "{budget}: {} < {value}",
                    report.value
                );
            } else {
                improved += 1;
            }
            assert!(
                value < MATE - 100 || report.value >= value,
                "{budget}: {last} {value}, then {mv} {}",
                report.value
            );
        }
    }
    assert!(
        improved > 0,
        "better moves of unfinished rounds are never used"
    );
}

/// One legal game may be long. Its length must not eat the time for the move.
#[test]
fn a_very_long_game_is_read_in_time() {
    let mut line = line("k1n4n/8/8/8/8/8/8/K1N4N w - - 0 1");
    let mut random = Random(4);
    for _ in 0..30_000 {
        let quiet: Vec<Move> = line
            .position()
            .legal_moves()
            .iter()
            .copied()
            .filter(|mv| line.position().piece_at(mv.to).is_none())
            .collect();
        line.play(quiet[random.below(quiet.len())]).unwrap();
    }
    let started = Instant::now();
    let _ = find(&line, nodes(100), Options::default());
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_first_guess_minds_mate_stalemate_exchange_and_history() {
    let guess = |line: &Line| find(line, nodes(1), Options::default()).0.to_string();
    // f1f7 is stalemate, f1f8 mate.
    assert_eq!(guess(&line("7k/8/6K1/8/8/8/8/5Q2 w - - 0 1")), "f1f8");
    // Both pawns can be taken; one is guarded.
    let greedy = line("4k3/2p5/1p1p4/8/1Q6/8/6p1/4K3 w - - 0 1");
    let mv = guess(&greedy);
    assert!(!["b4b6", "b4d6"].contains(&mv.as_str()), "{mv}");
    let mut shuffled = line("6k1/8/8/8/8/8/8/R5K1 w - - 0 1");
    play(&mut shuffled, "a1a2 g8h8 a2a1 h8g8 a1a2 g8h8 a2a1 h8g8");
    assert_ne!(guess(&shuffled), "a1a2");
}

#[test]
fn a_time_goal_ends_the_search_between_rounds() {
    let long = Some(Duration::from_secs(20));
    let limits = Limits {
        time: long,
        aim: Some(Duration::from_millis(5)),
        ..Limits::default()
    };
    let started = Instant::now();
    let _ = find(&line(KIWIPETE), limits, Options::default());
    assert!(started.elapsed() < Duration::from_secs(5));
    // With one legal move there is nothing to think about on a clock.
    let limits = Limits {
        aim: long,
        ..limits
    };
    let (_, report) = find(
        &line("7k/8/8/8/8/8/6q1/K6R b - - 0 1"),
        limits,
        Options::default(),
    );
    assert!(report.depth >= 1);
    let only = line("k7/8/1K6/8/8/8/8/7R b - - 0 1");
    assert_eq!(only.position().legal_moves().len(), 1);
    let (_, report) = find(&only, limits, Options::default());
    assert_eq!(report.depth, 1);
}

#[test]
fn a_short_enough_mate_ends_the_search() {
    let line = line("7k/8/8/8/8/8/R7/1R4K1 w - - 0 1");
    let depth_with = |mate| {
        let limits = Limits { mate, ..depth(20) };
        find(&line, limits, Options::default()).1.depth
    };
    assert!(depth_with(Some(3)) < depth_with(None));
    assert_eq!(depth_with(Some(1)), depth_with(None));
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
fn a_small_stack_is_enough() {
    let search = || {
        for fen in [KIWIPETE, "8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1"] {
            let (_, report) = find(&line(fen), nodes(60_000), Options::default());
            assert!(report.depth > 5);
        }
    };
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(search)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_board_full_of_queens_does_not_drown_the_captures() {
    let line = line("qqqqkqqq/q6q/8/8/8/8/Q6Q/QQQQKQQQ w - - 0 1");
    let limits = Limits {
        depth: 1,
        nodes: 3_000_000,
        ..Limits::default()
    };
    let Finish::Best { report, .. } = Searcher::new(1 << 20).search(
        &line,
        None,
        limits,
        Options::default(),
        &StopToken::default(),
        |_| {},
    ) else {
        panic!("a move was expected");
    };
    assert!(report.nodes < 200_000, "{} nodes", report.nodes);
    assert_eq!(report.depth, 1);
}

/// Every claimed mate must fit in before the fifty-move draw, however long the
/// table has been in use. Both sides dawdle, so the table sees much of the ending.
#[test]
fn a_mate_from_the_table_still_fits_before_the_draw() {
    let mut claims = 0;
    for seed in [5, 8] {
        let mut random = Random(seed);
        let mut line = line("8/8/8/3k4/8/8/8/KR6 w - - 0 1");
        let mut searcher = Searcher::new(4 << 20);
        let mut seen = vec![line.position().repetition_key()];
        while line.position().halfmove_clock() < 99 {
            let budget = [3_000, 30_000, 100_000][random.below(3)];
            let stop = StopToken::default();
            let finish = searcher.search(
                &line,
                None,
                nodes(budget),
                Options::default(),
                &stop,
                |_| {},
            );
            let Finish::Best { report, .. } = finish else {
                break;
            };
            let left = 100 - u32::from(line.position().halfmove_clock());
            match mate_distance(report.value) {
                Some(plies) => {
                    assert!(plies <= left, "{plies} plies: {}", line.position());
                    claims += 1;
                }
                None => assert!(report.value.abs() < 15_000, "{}", report.value),
            }
            // Nobody mates, loses the rook or repeats.
            let mut moves = line.position().legal_moves().to_vec();
            moves.retain(|&mv| {
                let mut after = line.position().clone();
                let _ = after.make(mv);
                after.has_legal_move()
                    && after.legal_captures().is_empty()
                    && !seen.contains(&after.repetition_key())
            });
            if moves.is_empty() {
                break;
            }
            line.play(moves[random.below(moves.len())]).unwrap();
            seen.push(line.position().repetition_key());
        }
    }
    assert!(claims > 5, "{claims} mates");
}

/// Once a round has found a better move, more time in the same round must not
/// bring back the move it has replaced.
#[test]
fn a_better_move_survives_the_end_of_the_time() {
    let mut replaced = 0;
    for fen in [
        "1r2kbr1/p4p2/3Pp2p/2p3Q1/1Pp2PPP/2PN4/PB6/RR1bK3 w - - 0 28",
        "r1b2rk1/ppq2ppp/2p1pn2/8/2BP4/P1P1PN2/2Q2PPP/R1B2RK1 b - - 0 12",
        "r1bqkb1r/1ppppp2/2Q4p/p5pn/6P1/3P4/PPPBPP1P/RN2KBNR w KQkq g6 0 7",
    ] {
        let line = line(fen);
        let mut round: Vec<(u32, Move)> = Vec::new();
        for budget in (2_000..14_000).step_by(200) {
            let (mv, report) = find(&line, nodes(budget), Options::default());
            if round
                .last()
                .is_some_and(|&(depth, _)| depth != report.depth)
            {
                round.clear();
            }
            if round.last() != Some(&(report.depth, mv)) {
                assert!(
                    round.iter().all(|&(_, old)| old != mv),
                    "back to {mv} at {budget} nodes: {fen}"
                );
                replaced += usize::from(!round.is_empty());
                round.push((report.depth, mv));
            }
        }
    }
    assert!(replaced > 0);
}
