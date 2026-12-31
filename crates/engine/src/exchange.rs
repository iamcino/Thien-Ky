//! What a capture is really worth once both sides have taken back on the same
//! square, each with its cheapest piece and each free to stop.
use tk_protocol::{Move, Promotion};
use tk_rules::{opponent, Bitboard, Kind, Position};

use crate::eval::{side_index, Squares, KINDS, VALUE};

/// Enough for all sixteen pieces of both sides.
const LONGEST: usize = 32;

pub(crate) fn promoted(mv: Move) -> i32 {
    mv.promotion.map_or(0, |to| {
        VALUE[Kind::from(to) as usize] - VALUE[Kind::Pawn as usize]
    })
}

/// The kind of piece that `mv` takes, en passant included.
pub(crate) fn victim(position: &Position, mv: Move) -> Option<Kind> {
    match position.piece_at(mv.to) {
        Some(piece) => Some(piece.kind),
        None => is_en_passant(position, mv).then_some(Kind::Pawn),
    }
}

pub(crate) fn is_en_passant(position: &Position, mv: Move) -> bool {
    position.en_passant_target() == Some(mv.to)
        && mv.from.index() % 8 != mv.to.index() % 8
        && position
            .piece_at(mv.from)
            .is_some_and(|piece| piece.kind == Kind::Pawn)
}

/// A capture, or a promotion to a queen.
pub(crate) fn is_noisy(position: &Position, mv: Move) -> bool {
    position.piece_at(mv.to).is_some()
        || mv.promotion == Some(Promotion::Queen)
        || is_en_passant(position, mv)
}

/// Material that the side to move gains with `mv`, negative if it loses.
/// Pins are ignored, so a few exchanges are misjudged.
pub(crate) fn gain(position: &Position, mv: Move) -> i32 {
    let bit = |index: u8| -> Bitboard { 1 << index };
    let Some(piece) = position.piece_at(mv.from) else {
        return 0;
    };
    // `balance[n]` is what the side making capture `n` has won if it is the last.
    let mut balance = [0; LONGEST];
    balance[0] = victim(position, mv).map_or(0, |kind| VALUE[kind as usize]) + promoted(mv);
    let mut standing = VALUE[mv.promotion.map_or(piece.kind, Kind::from) as usize];
    let mut occupied = position.occupied() & !bit(mv.from.index()) | bit(mv.to.index());
    if is_en_passant(position, mv) {
        occupied &= !bit(mv.to.index() ^ 8);
    }
    if piece.kind == Kind::King {
        // A legal king move is never answered by a capture.
        return balance[0];
    }
    let mut side = opponent(piece.side);
    let mut last = 0;
    while last + 1 < LONGEST {
        // Line pieces standing behind the one that left join in here.
        let attackers = position.attackers(mv.to, occupied) & occupied;
        let ours = attackers & position.side_pieces(side);
        let Some((kind, from)) = KINDS.into_iter().find_map(|kind| {
            Squares(ours & position.pieces(side, kind))
                .next()
                .map(|from| (kind, from))
        }) else {
            break;
        };
        if kind == Kind::King && attackers & position.side_pieces(opponent(side)) != 0 {
            break;
        }
        last += 1;
        balance[last] = standing - balance[last - 1];
        standing = VALUE[kind as usize];
        occupied &= !bit(from.index());
        side = opponent(side);
    }
    // Backwards: nobody makes a capture that leaves them worse off.
    while last > 0 {
        balance[last - 1] = balance[last - 1].min(-balance[last]);
        last -= 1;
    }
    balance[0]
}

/// Whether `mv` may give check. Castling, promotion and en passant answer yes
/// without looking.
pub(crate) fn may_check(position: &Position, mv: Move) -> bool {
    use tk_rules::attacks;
    let side = position.side_to_move();
    let king = position.king(opponent(side));
    let bit = |index: u8| -> Bitboard { 1 << index };
    let Some(piece) = position.piece_at(mv.from) else {
        return false;
    };
    let castles = piece.kind == Kind::King && mv.from.index().abs_diff(mv.to.index()) == 2;
    if castles || mv.promotion.is_some() || is_en_passant(position, mv) {
        return true;
    }
    let occupied = position.occupied() & !bit(mv.from.index()) | bit(mv.to.index());
    let target = bit(king.index());
    let direct = match piece.kind {
        Kind::Pawn => attacks::pawn(side, mv.to),
        Kind::Knight => attacks::knight(mv.to),
        Kind::Bishop => attacks::bishop(mv.to, occupied),
        Kind::Rook => attacks::rook(mv.to, occupied),
        Kind::Queen => attacks::bishop(mv.to, occupied) | attacks::rook(mv.to, occupied),
        Kind::King => 0,
    };
    let behind = position.attackers(king, occupied)
        & position.side_pieces(side)
        & occupied
        & !bit(mv.from.index())
        & !bit(mv.to.index());
    direct & target != 0 || behind != 0
}

/// Index of a piece of `side` and `kind` standing on or moving to `to`.
pub(crate) fn slot(side: tk_protocol::Side, kind: Kind, to: tk_protocol::Square) -> usize {
    (side_index(side) * 6 + kind as usize) * 64 + usize::from(to.index())
}

/// Number of different values of [`slot`].
pub(crate) const SLOTS: usize = 2 * 6 * 64;

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(fen: &str, mv: &str, expected: i32) {
        let position = Position::from_fen(fen).unwrap();
        let mv = mv.parse().unwrap();
        assert!(position.is_legal(mv), "{mv} in {fen}");
        assert_eq!(gain(&position, mv), expected, "{mv} in {fen}");
    }

    #[test]
    fn counts_exchanges() {
        // Rook takes an unguarded pawn.
        check("1k6/8/8/4p3/8/8/8/1K2R3 w - - 0 1", "e1e5", 100);
        // Guarded by a pawn: rook for pawn.
        check("1k6/8/3p4/4p3/8/8/8/1K2R3 w - - 0 1", "e1e5", -400);
        // A second rook behind the first makes the defender stop.
        check("1k2r3/8/8/4p3/8/8/4R3/1K2R3 w - - 0 1", "e2e5", 100);
        // Without the support behind, the recapture stands.
        check("1k2r3/8/8/4p3/8/8/4R3/1K6 w - - 0 1", "e2e5", -400);
        // Quiet move onto a square covered by a pawn.
        check("1k6/8/3p4/8/8/8/8/1K2R3 w - - 0 1", "e1e5", -500);
        // En passant, taken back by a pawn, and not.
        check("1k6/2p5/8/3pP3/8/8/8/1K6 w - d6 0 1", "e5d6", 0);
        check("1k6/8/8/3pP3/8/8/8/1K6 w - d6 0 1", "e5d6", 100);
        // The rook behind the pawn taken in passing looks through its square.
        check("1k6/8/8/3pP3/8/8/3r4/6K1 w - d6 0 1", "e5d6", 0);
        // Promotion, guarded and unguarded.
        check("8/4P3/1k6/8/8/8/8/1K6 w - - 0 1", "e7e8q", 850);
        check("3r4/4P3/1k6/8/8/8/8/1K6 w - - 0 1", "e7e8q", -100);
        check("3r4/4P3/1k6/8/8/8/8/1K6 w - - 0 1", "e7d8q", 1350);
    }

    #[test]
    fn a_king_takes_back_only_when_it_may() {
        check("8/8/3k4/4p3/8/8/8/1K2R3 w - - 0 1", "e1e5", -400);
        check("8/8/3k4/4p3/8/8/4R3/1K2R3 w - - 0 1", "e2e5", 100);
    }

    #[test]
    fn check_guess_never_misses_a_check() {
        for fen in [
            tk_protocol::START_FEN,
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        ] {
            let mut position = Position::from_fen(fen).unwrap();
            let mut seed = 7u64;
            for _ in 0..200 {
                let moves = position.legal_moves();
                if moves.is_empty() {
                    break;
                }
                for &mv in &moves {
                    let guess = may_check(&position, mv);
                    let undo = position.make(mv);
                    let checks = position.in_check();
                    position.unmake(undo);
                    assert!(guess || !checks, "{mv} in {position}");
                    let special = mv.promotion.is_some()
                        || is_en_passant(&position, mv)
                        || position.piece_at(mv.from).unwrap().kind == Kind::King;
                    assert!(checks || !guess || special, "{mv} in {position}");
                }
                seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
                let _ = position.make(moves[(seed >> 33) as usize % moves.len()]);
            }
        }
    }
}
