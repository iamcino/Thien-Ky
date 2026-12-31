//! Squares that a piece attacks, for evaluation and exchange counting. Legality
//! (pins, checks) is not considered here; see [`crate::Position::legal_moves`].
use tk_protocol::{Side, Square};

use crate::{
    bitboard::{ix, Bitboard, KING, KNIGHT, PAWN},
    zobrist::side_index,
};

pub fn pawn(side: Side, square: Square) -> Bitboard {
    PAWN[side_index(side)][ix(square)]
}

pub fn knight(square: Square) -> Bitboard {
    KNIGHT[ix(square)]
}

pub fn king(square: Square) -> Bitboard {
    KING[ix(square)]
}

/// Up to and including the first piece in `occupied` on each diagonal.
pub fn bishop(square: Square, occupied: Bitboard) -> Bitboard {
    crate::bitboard::bishop(square, occupied)
}

/// Up to and including the first piece in `occupied` on each rank and file.
pub fn rook(square: Square, occupied: Bitboard) -> Bitboard {
    crate::bitboard::rook(square, occupied)
}
