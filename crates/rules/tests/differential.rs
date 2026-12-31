//! `tk-rules` against the slow reference, plus invariants on every position.
mod reference;

use reference::Reference;
use tk_protocol::Move;
use tk_rules::Position;

/// Small xorshift so runs are reproducible without a dependency.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const MOST_MOVES: &str = "R6R/3Q4/1Q4Q1/4Q3/2Q4Q/Q4Q2/pp1Q4/kBNN1KB1 w - - 0 1";

const FIXTURES: &[&str] = &[
    tk_protocol::START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    // Our own positions, one theme each.
    // En passant would expose the king along the rank.
    "8/8/8/K2pP2r/8/8/8/4k3 w - d6 0 2",
    // The capturing pawn is pinned, but en passant stays on the pin line.
    "4k3/2b5/8/3pP3/8/8/7K/8 w - d6 0 2",
    // En passant removes the pawn that gives check.
    "8/8/8/2k5/3Pp3/8/8/4K3 b - d3 0 1",
    // The capturing pawn is pinned on its file.
    "4k3/8/8/8/3Pp3/8/8/K3R3 b - d3 0 1",
    // The double step discovered a check that en passant cannot stop.
    "8/8/6k1/8/2Pp4/8/8/KB6 b - c3 0 1",
    // Two pawns can take en passant and then shield the king.
    "4r1k1/8/8/3PpP2/8/8/8/4K3 w - e6 0 2",
    // Double check: only the king may move.
    "4k3/8/8/8/8/5n2/4r3/R3K2R w KQ - 0 1",
    // Rook attacked, b1 attacked: queenside castling stays legal.
    "1r2k3/8/8/8/8/8/8/R3K3 w Q - 0 1",
    // d1 attacked: queenside castling is not legal.
    "3rk3/8/8/8/8/8/8/R3K2R w KQ - 0 1",
    // Capturing a rook at home removes the right.
    "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
    // Promotions with captures on both sides, for both colours.
    "n1n1k3/1P6/8/8/8/8/1p6/N1N1K3 w - - 0 1",
    "n1n1k3/1P6/8/8/8/8/1p6/N1N1K3 b - - 0 1",
    // A cage of pinned pieces.
    "4k3/8/1b2r3/8/3NR3/4K1Pq/3B4/8 w - - 0 1",
    // 218 moves, the known maximum (N. Petrovic, 1964).
    MOST_MOVES,
];

#[test]
fn move_list_holds_the_known_maximum() {
    let p = Position::from_fen(MOST_MOVES).unwrap();
    assert_eq!(p.legal_moves().len(), 218);
}

fn uci(p: &Position) -> Vec<String> {
    let mut moves: Vec<String> = p.legal_moves().iter().map(ToString::to_string).collect();
    moves.sort();
    moves
}

fn compare(p: &Position, r: &Reference) {
    let fen = p.to_fen();
    assert!(
        fen.starts_with(&r.first_fields()),
        "{fen} / {}",
        r.first_fields()
    );
    assert_eq!(uci(p), r.legal(), "{fen}");
    assert_eq!(p.in_check(), r.in_check(), "{fen}");
    assert_eq!(p.has_legal_move(), !r.legal().is_empty(), "{fen}");
    let takes = |mv: &&Move| {
        let pawn = p.piece_at(mv.from).unwrap().kind == tk_rules::Kind::Pawn;
        let leaves_file = mv.from.index() % 8 != mv.to.index() % 8;
        p.piece_at(mv.to).is_some() || mv.promotion.is_some() || pawn && leaves_file
    };
    let captures: Vec<Move> = p.legal_moves().iter().filter(takes).copied().collect();
    assert_eq!(p.legal_captures().to_vec(), captures, "{fen}");
    if !p.in_check() {
        let mut other = p.clone();
        let undo = other.pass();
        assert_ne!(other.side_to_move(), p.side_to_move());
        assert_eq!(other.key(), other.computed_key(), "{fen}");
        assert_eq!(other.legal_en_passant(), None);
        other.unpass(undo);
        assert_eq!(&other, p);
    }
    assert_eq!(p.key(), p.computed_key(), "{fen}");
    let back = Position::from_fen(&fen).unwrap_or_else(|e| panic!("{fen}: {e}"));
    assert_eq!(&back, p);
    assert_eq!(back.repetition_key(), p.repetition_key());
    // An en passant capture is live exactly when some pawn can really play it.
    let live = p.legal_en_passant().map(|s| s.to_string());
    let played = r.legal().into_iter().any(|m| {
        let from = m[..2].parse().unwrap();
        let pawn = p.piece_at(from).unwrap().kind == tk_rules::Kind::Pawn;
        pawn && m[..1] != m[2..3] && p.piece_at(m[2..4].parse().unwrap()).is_none()
    });
    assert_eq!(live.is_some(), played, "{fen}");
}

fn tree(p: &mut Position, r: &Reference, depth: u32) -> u64 {
    compare(p, r);
    if depth == 0 {
        return 1;
    }
    let mut nodes = 0;
    for &mv in &p.legal_moves() {
        let before = p.clone();
        let undo = p.make(mv);
        nodes += tree(p, &r.play(&mv.to_string()), depth - 1);
        p.unmake(undo);
        assert_eq!(*p, before, "unmake {mv}");
    }
    nodes
}

#[test]
fn every_node_of_shallow_trees() {
    for fen in FIXTURES {
        let mut p = Position::from_fen(fen).unwrap_or_else(|e| panic!("{fen}: {e}"));
        let nodes = tree(&mut p, &Reference::new(fen), 2);
        assert_eq!(nodes, Reference::new(fen).perft(2));
    }
}

fn random_games(games: u64, plies: usize, seed: u64) -> usize {
    let mut positions = 0;
    for game in 0..games {
        let mut random = Random(seed + game * 0x9E37_79B9);
        let fen = FIXTURES[game as usize % FIXTURES.len()];
        let mut p = Position::from_fen(fen).unwrap();
        let mut r = Reference::new(fen);
        let first = p.clone();
        let mut undos = Vec::new();
        for _ in 0..plies {
            compare(&p, &r);
            positions += 1;
            let moves = p.legal_moves();
            if moves.is_empty() {
                break;
            }
            let mv = moves[random.below(moves.len())];
            undos.push(p.play(mv).unwrap());
            r = r.play(&mv.to_string());
        }
        while let Some(undo) = undos.pop() {
            p.unmake(undo);
            assert_eq!(p.key(), p.computed_key());
        }
        assert_eq!(p, first);
    }
    positions
}

#[test]
fn random_games_agree_and_rewind() {
    assert!(random_games(120, 120, 20_261_230) > 5_000);
}

/// Run with `cargo test --release -p tk-rules --test differential -- --ignored`.
#[test]
#[ignore = "about a million positions; run in release"]
fn many_random_games() {
    let positions = random_games(10_000, 200, 7);
    println!("{positions} positions compared");
    for fen in FIXTURES {
        let mut p = Position::from_fen(fen).unwrap();
        println!("{} {fen}", tree(&mut p, &Reference::new(fen), 3));
    }
}

/// Swapping colours and flipping the board must not change anything.
#[test]
fn colour_mirror_is_symmetric() {
    for fen in FIXTURES {
        let f: Vec<&str> = fen.split(' ').collect();
        let swap = |text: &str| -> String {
            text.chars()
                .map(|c| {
                    if c.is_ascii_uppercase() {
                        c.to_ascii_lowercase()
                    } else {
                        c.to_ascii_uppercase()
                    }
                })
                .collect()
        };
        let rows: Vec<String> = f[0].split('/').rev().map(swap).collect();
        let mut castling: Vec<char> = swap(f[2]).chars().collect();
        castling.sort_unstable();
        let side = if f[1] == "w" { "b" } else { "w" };
        let en_passant = f[3].replace('6', "x").replace('3', "6").replace('x', "3");
        let castling: String = castling.into_iter().collect();
        let mirrored = format!(
            "{} {side} {castling} {en_passant} {} {}",
            rows.join("/"),
            f[4],
            f[5]
        );
        let count = |fen: &str| {
            let mut p = Position::from_fen(fen).unwrap_or_else(|e| panic!("{fen}: {e}"));
            let mut nodes = 0;
            for &mv in &p.legal_moves() {
                let undo = p.make(mv);
                nodes += p.legal_moves().len();
                p.unmake(undo);
            }
            nodes
        };
        assert_eq!(count(fen), count(&mirrored), "{mirrored}");
    }
}

#[test]
fn legality_gate_rejects_every_other_coordinate_move() {
    for fen in FIXTURES {
        let p = Position::from_fen(fen).unwrap();
        let legal = Reference::new(fen).legal();
        for from in 0..64_u8 {
            for to in 0..64_u8 {
                for suffix in ["", "q", "r", "b", "n"] {
                    let name = |s: u8| tk_protocol::Square::new(s % 8, s / 8).unwrap();
                    let text = format!("{}{}{suffix}", name(from), name(to));
                    let Ok(mv) = text.parse() else { continue };
                    let mut q = p.clone();
                    assert_eq!(q.play(mv).is_ok(), legal.contains(&text), "{fen} {text}");
                    if !legal.contains(&text) {
                        assert_eq!(q, p);
                    }
                }
            }
        }
    }
}
