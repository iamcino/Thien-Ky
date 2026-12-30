//! `proves_no_mate_by` must never be wrong when it says `true`.
use tk_protocol::Side::{self, Black, White};
use tk_rules::{Kind, Position};

fn at(fen: &str) -> Position {
    Position::from_fen(fen).unwrap_or_else(|e| panic!("{fen}: {e}"))
}

/// (FEN, White proved unable to mate, Black proved unable to mate)
#[test]
fn known_positions() {
    let table = [
        // Material.
        ("4k3/8/8/8/8/8/8/4K3 w - - 0 1", true, true),
        ("4k3/8/8/8/8/8/8/4KB2 w - - 0 1", true, true),
        ("4k3/8/8/8/8/8/8/4KN2 w - - 0 1", true, true),
        ("4kb2/8/8/8/8/8/8/2B1K3 w - - 0 1", true, true),
        ("4k3/8/8/8/8/8/8/B1B1K3 w - - 0 1", true, true),
        ("2b1k3/8/8/8/8/8/8/2B1K3 w - - 0 1", false, false),
        ("4k1n1/8/8/8/8/8/8/2B1K3 w - - 0 1", false, false),
        ("4k1n1/8/8/8/8/8/8/4K1N1 w - - 0 1", false, false),
        ("4k3/8/8/8/8/8/8/1N2K1N1 w - - 0 1", false, true),
        ("4k3/8/8/8/8/8/8/1N2KB2 w - - 0 1", false, true),
        ("4k3/8/8/8/8/8/8/1BB1K3 w - - 0 1", false, true),
        ("4k3/8/8/8/8/8/P7/4K3 w - - 0 1", false, true),
        ("3qk3/8/8/8/8/8/8/1N2K3 w - - 0 1", true, false),
        ("r3k3/8/8/8/8/8/8/1N2K3 w - - 0 1", false, false),
        ("r3k3/8/8/8/8/8/8/2B1K3 w - - 0 1", true, false),
        // A wall of pawns that no king can pass or take.
        ("4k3/8/8/p1p1p1p1/P1P1P1P1/8/8/4K3 w - - 0 1", true, true),
        // The light bishop is shut in behind its own pawns.
        ("8/2k5/8/p1p1p1p1/P1P1P1P1/8/8/4KB2 w - - 0 1", true, true),
        // The dark bishop can be given up to open the wall.
        (
            "8/2k5/8/p1p1p1p1/P1P1P1P1/8/8/2B1K3 w - - 0 1",
            false,
            false,
        ),
        // One free file is enough to walk round.
        ("4k3/8/8/p1p1p3/P1P1P3/8/8/4K3 w - - 0 1", false, false),
        // A pawn that can still move or capture.
        ("4k3/8/8/p1p1p1p1/P1P1P1P1/8/7P/4K3 w - - 0 1", false, false),
        ("4k3/8/8/p1p1pp1p/P1P1PP1P/8/8/4K3 w - - 0 1", false, false),
        // The only move takes the last mating piece.
        ("8/8/8/8/8/5k2/8/6qK w - - 0 1", true, true),
    ];
    for (fen, white, black) in table {
        let p = at(fen);
        assert_eq!(p.proves_no_mate_by(White), white, "White in {fen}");
        assert_eq!(p.proves_no_mate_by(Black), black, "Black in {fen}");
        assert_eq!(p.proves_dead(), white && black, "{fen}");
    }
    // Checkmate on the board is not "impossible".
    assert!(!at("7k/5KQ1/8/8/8/8/8/8 b - - 0 1").proves_no_mate_by(White));
}

const KING: [(i32, i32); 8] = [
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
    (-1, -1),
    (-1, 0),
    (-1, 1),
];
const KNIGHT: [(i32, i32); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];

fn squares() -> impl Iterator<Item = (i32, i32)> {
    (0..64).map(|i| (i % 8, i / 8))
}

fn near(s: (i32, i32), steps: &[(i32, i32)]) -> Vec<(i32, i32)> {
    steps
        .iter()
        .map(|(f, r)| (s.0 + f, s.1 + r))
        .filter(|(f, r)| (0..8).contains(f) && (0..8).contains(r))
        .collect()
}

/// Whether a line piece on `from` moving by `steps` sees `to` past `blocker`.
fn sees(from: (i32, i32), to: (i32, i32), blocker: (i32, i32), steps: &[(i32, i32)]) -> bool {
    steps.iter().any(|(df, dr)| {
        (1..8)
            .map(|n| (from.0 + df * n, from.1 + dr * n))
            .take_while(|s| *s != blocker)
            .any(|s| s == to)
    })
}

/// King and knight never mate a king helped only by queens.
///
/// Every escape square the attackers do not cover must hold a queen. If any of
/// those queens sees the knight with only the white king in the way, some queen
/// can take it: a queen standing in between looks along the same line. The
/// attacker has no line piece, so none of them is pinned.
#[test]
fn knight_against_queens_is_exhaustively_impossible() {
    let mut boxed_in = 0;
    for loser in squares() {
        for knight in near(loser, &KNIGHT) {
            for winner in squares() {
                if winner == knight || winner == loser || near(loser, &KING).contains(&winner) {
                    continue;
                }
                let covers =
                    |s| near(winner, &KING).contains(&s) || near(knight, &KNIGHT).contains(&s);
                let queens: Vec<_> = near(loser, &KING)
                    .into_iter()
                    .filter(|&s| !covers(s))
                    .collect();
                boxed_in += 1;
                assert!(
                    queens.iter().any(|&q| sees(q, knight, winner, &KING)),
                    "{loser:?} {knight:?} {winner:?}"
                );
            }
        }
    }
    assert!(boxed_in > 10_000);
}

/// One-coloured bishops never mate a king helped only by rooks and queens.
///
/// The escape squares of the other colour must be covered by the white king or
/// held by a black rook or queen. Taking the rook, which sees least, one of them
/// must reach the checking bishop or a square in between. Those blockers stand
/// on the other colour, so no bishop pins them.
#[test]
fn one_coloured_bishops_against_rooks_is_exhaustively_impossible() {
    let straight = [KING[0], KING[2], KING[4], KING[6]];
    let slanted = [KING[1], KING[3], KING[5], KING[7]];
    let mut boxed_in = 0;
    for loser in squares() {
        for winner in squares() {
            if winner == loser || near(loser, &KING).contains(&winner) {
                continue;
            }
            let rooks: Vec<_> = near(loser, &straight)
                .into_iter()
                .filter(|s| !near(winner, &KING).contains(s))
                .collect();
            for (df, dr) in slanted {
                let mut path = Vec::new();
                for n in 1..8 {
                    let bishop = (loser.0 + df * n, loser.1 + dr * n);
                    if near(bishop, &KING).is_empty()
                        || !(0..8).contains(&bishop.0)
                        || !(0..8).contains(&bishop.1)
                        || bishop == winner
                    {
                        break;
                    }
                    path.push(bishop);
                    boxed_in += 1;
                    assert!(
                        rooks
                            .iter()
                            .any(|&r| path.iter().any(|&s| sees(r, s, winner, &straight))),
                        "{loser:?} {winner:?} {bishop:?}"
                    );
                }
            }
        }
    }
    assert!(boxed_in > 10_000);
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Both sides helping: is there a mate by `winner` within `plies`?
fn helpmate(p: &mut Position, winner: Side, plies: u32) -> bool {
    let moves = p.legal_moves();
    if moves.is_empty() {
        return p.in_check() && p.side_to_move() != winner;
    }
    plies > 0
        && moves.iter().any(|&mv| {
            let undo = p.make(mv);
            let found = helpmate(p, winner, plies - 1);
            p.unmake(undo);
            found
        })
}

/// Random small positions, many with locked pawns. A proof is wrong if a short
/// cooperative search or a long random game still finds the mate.
fn hunt_for_wrong_proofs(positions: usize, plies: u32, seed: u64) -> usize {
    let mut random = Random(seed);
    let mut proofs = 0;
    let mut tried = 0;
    while tried < positions {
        let mut grid = [b'.'; 64];
        for _ in 0..random.below(8) {
            let s = 8 + random.below(40);
            if grid[s] == b'.' && grid[s + 8] == b'.' && s + 8 < 56 {
                (grid[s], grid[s + 8]) = (b'P', b'p');
            }
        }
        for piece in [
            "Kk", "KkB", "KkBb", "Kkb", "KkN", "KkNq", "KkBr", "KkBBr", "KkBbq",
        ][random.below(9)]
        .bytes()
        {
            loop {
                let s = random.below(64);
                if grid[s] == b'.' {
                    grid[s] = piece;
                    break;
                }
            }
        }
        let rows: Vec<String> = grid
            .chunks(8)
            .rev()
            .map(|row| {
                let mut text = String::from_utf8(row.to_vec()).unwrap();
                for n in (1..=8).rev() {
                    text = text.replace(&".".repeat(n), &n.to_string());
                }
                text
            })
            .collect();
        let side = ["w", "b"][random.below(2)];
        let Ok(p) = Position::from_fen(&format!("{} {side} - - 0 1", rows.join("/"))) else {
            continue;
        };
        tried += 1;
        for winner in [White, Black] {
            if p.pieces(winner, Kind::King) == p.side_pieces(winner) || !p.proves_no_mate_by(winner)
            {
                continue;
            }
            proofs += 1;
            assert!(!helpmate(&mut p.clone(), winner, plies), "{winner:?} {p}");
            let mut walk = p.clone();
            for _ in 0..150 {
                let moves = walk.legal_moves();
                if moves.is_empty() {
                    assert!(
                        !walk.in_check() || walk.side_to_move() == winner,
                        "{winner:?} {p}"
                    );
                    break;
                }
                let _ = walk.make(moves[random.below(moves.len())]);
            }
        }
    }
    proofs
}

#[test]
fn proofs_survive_a_search_for_counterexamples() {
    let proofs = hunt_for_wrong_proofs(1_500, 2, 99);
    assert!(proofs > 100, "only {proofs} proofs exercised");
}

/// Run with `cargo test --release -p tk-rules --test dead -- --ignored`.
#[test]
#[ignore = "deeper search; run in release"]
fn proofs_survive_a_deeper_search() {
    let proofs = hunt_for_wrong_proofs(60_000, 4, 4_242);
    println!("{proofs} proofs checked");
}
