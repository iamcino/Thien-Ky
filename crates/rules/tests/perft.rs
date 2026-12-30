//! Node counts against published figures.
//!
//! Source for every fixture below, including the event columns:
//! <https://www.chessprogramming.org/Perft_Results>. Only the numbers and FENs
//! are used, as facts.
use tk_protocol::START_FEN;
use tk_rules::{Kind, Position, Undo};

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const ROOK_ENDING: &str = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";
const PROMOTIONS: &str = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
const PROMOTIONS_MIRROR: &str = "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1";
const POSITION_5: &str = "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8";
const POSITION_6: &str = "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10";

fn perft(p: &mut Position, depth: u32) -> u64 {
    let moves = p.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    let mut nodes = 0;
    for &mv in &moves {
        let undo = p.make(mv);
        nodes += perft(p, depth - 1);
        p.unmake(undo);
    }
    nodes
}

#[track_caller]
fn check(fen: &str, counts: &[u64]) {
    let mut p = Position::from_fen(fen).unwrap();
    let before = p.clone();
    for (depth, &expected) in (1..).zip(counts) {
        assert_eq!(perft(&mut p, depth), expected, "{fen} depth {depth}");
    }
    assert_eq!(p, before);
}

#[test]
fn start_position_depth_1_to_5() {
    check(START_FEN, &[20, 400, 8_902, 197_281, 4_865_609]);
}

#[test]
fn castling_en_passant_and_promotion_positions() {
    check(KIWIPETE, &[48, 2_039, 97_862, 4_085_603]);
    check(ROOK_ENDING, &[14, 191, 2_812, 43_238, 674_624]);
    check(PROMOTIONS, &[6, 264, 9_467, 422_333]);
    check(PROMOTIONS_MIRROR, &[6, 264, 9_467, 422_333]);
    check(POSITION_5, &[44, 1_486, 62_379, 2_103_487]);
    check(POSITION_6, &[46, 2_079, 89_890, 3_894_594]);
}

/// Run with `cargo test --release -p tk-rules --test perft -- --ignored`.
#[test]
#[ignore = "about 1.5 billion nodes; run in release"]
fn deep() {
    check(
        START_FEN,
        &[20, 400, 8_902, 197_281, 4_865_609, 119_060_324],
    );
    check(KIWIPETE, &[48, 2_039, 97_862, 4_085_603, 193_690_690]);
    check(
        ROOK_ENDING,
        &[14, 191, 2_812, 43_238, 674_624, 11_030_083, 178_633_661],
    );
    check(
        PROMOTIONS,
        &[6, 264, 9_467, 422_333, 15_833_292, 706_045_033],
    );
    check(POSITION_5, &[44, 1_486, 62_379, 2_103_487, 89_941_194]);
    check(POSITION_6, &[46, 2_079, 89_890, 3_894_594, 164_075_551]);
}

/// Nodes, captures, en passant, castles, promotions, checks, checkmates.
type Events = [u64; 7];

fn events(p: &mut Position, depth: u32, total: &mut Events) {
    for &mv in &p.legal_moves() {
        let king = p.piece_at(mv.from).unwrap().kind == Kind::King;
        let pawn = p.piece_at(mv.from).unwrap().kind == Kind::Pawn;
        let en_passant = pawn && p.legal_en_passant() == Some(mv.to);
        let undo: Undo = p.make(mv);
        if depth > 1 {
            events(p, depth - 1, total);
        } else {
            let castled = king && mv.from.index().abs_diff(mv.to.index()) == 2;
            for (slot, hit) in total.iter_mut().zip([
                true,
                undo.captured().is_some(),
                en_passant && undo.captured().is_some(),
                castled,
                mv.promotion.is_some(),
                p.in_check(),
                p.is_checkmate(),
            ]) {
                *slot += u64::from(hit);
            }
        }
        p.unmake(undo);
    }
}

#[test]
fn event_columns_match() {
    let table: [(&str, u32, Events); 8] = [
        (START_FEN, 4, [197_281, 1_576, 0, 0, 0, 469, 8]),
        (KIWIPETE, 1, [48, 8, 0, 2, 0, 0, 0]),
        (KIWIPETE, 2, [2_039, 351, 1, 91, 0, 3, 0]),
        (KIWIPETE, 3, [97_862, 17_102, 45, 3_162, 0, 993, 1]),
        (ROOK_ENDING, 4, [43_238, 3_348, 123, 0, 0, 1_680, 17]),
        (PROMOTIONS, 2, [264, 87, 0, 6, 48, 10, 0]),
        (PROMOTIONS, 3, [9_467, 1_021, 4, 0, 120, 38, 22]),
        (
            PROMOTIONS,
            4,
            [422_333, 131_393, 0, 7_795, 60_032, 15_492, 5],
        ),
    ];
    for (fen, depth, expected) in table {
        let mut total = [0; 7];
        events(&mut Position::from_fen(fen).unwrap(), depth, &mut total);
        assert_eq!(total, expected, "{fen} depth {depth}");
    }
}
