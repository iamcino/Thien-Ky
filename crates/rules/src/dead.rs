//! Proofs that a side can never deliver checkmate (Articles 5.2.2 and 6.9).
//!
//! The general question is open-ended, so this is one-directional: `true` is a
//! proof, `false` only means "no proof found". Callers must play on after
//! `false`. Three proofs are tried on every position:
//!
//! 1. Material: a bare king; king and knight against a king with at most
//!    queens; king and one-coloured bishops when nothing else on the board can
//!    help (no pawn, no knight, no bishop of the other colour).
//! 2. Locked pawns: only kings, bishops and head-to-head pawns remain, nobody
//!    can ever capture or be captured by a pawn, and no reachable square lets
//!    the king be mated.
//! 3. Forced lines: every legal continuation, within a small budget, ends in a
//!    position covered by 1 or 2 or in a finished game without that mate.
use tk_protocol::Side;

use crate::{
    bitboard::{bishop, bit, file, ix, rank, Bitboard, Squares, KING, LIGHT, PAWN},
    opponent,
    position::{Kind, Position},
    zobrist::side_index,
};

const MAX_PLIES: u32 = 8;
const MAX_NODES: u32 = 2_000;

impl Position {
    /// `true` proves that no series of legal moves lets `winner` give checkmate.
    /// `false` proves nothing. See the module notes for what is covered.
    pub fn proves_no_mate_by(&self, winner: Side) -> bool {
        let mut nodes = MAX_NODES;
        forced(&mut self.clone(), winner, MAX_PLIES, &mut nodes)
    }

    /// `true` proves a dead position. `false` proves nothing.
    pub fn proves_dead(&self) -> bool {
        self.proves_no_mate_by(Side::White) && self.proves_no_mate_by(Side::Black)
    }
}

fn forced(p: &mut Position, winner: Side, plies: u32, nodes: &mut u32) -> bool {
    if *nodes == 0 {
        return false;
    }
    *nodes -= 1;
    let moves = p.legal_moves();
    if moves.is_empty() {
        return !(p.in_check() && p.side_to_move() != winner);
    }
    if material(p, winner) || locked(p, winner) {
        return true;
    }
    plies > 0
        && moves.iter().all(|&mv| {
            let undo = p.make(mv);
            let proved = forced(p, winner, plies - 1, nodes);
            p.unmake(undo);
            proved
        })
}

/// Assumes the position is not already checkmate.
fn material(p: &Position, winner: Side) -> bool {
    let loser = opponent(winner);
    let has = |side, kind| p.pieces(side, kind) != 0;
    if has(winner, Kind::Pawn) || has(winner, Kind::Rook) || has(winner, Kind::Queen) {
        return false;
    }
    let knights = p.pieces(winner, Kind::Knight).count_ones();
    let bishops = p.pieces(winner, Kind::Bishop);
    match (knights, bishops) {
        (0, 0) => true,
        (1, 0) => {
            p.side_pieces(loser) & !p.pieces(loser, Kind::King) & !p.pieces(loser, Kind::Queen) == 0
        }
        (0, _) => {
            let all = bishops | p.pieces(loser, Kind::Bishop);
            (all & LIGHT == 0 || all & !LIGHT == 0)
                && !has(loser, Kind::Pawn)
                && !has(loser, Kind::Knight)
        }
        _ => false,
    }
}

fn colour(square: Bitboard) -> usize {
    usize::from(square & LIGHT != 0)
}

/// Assumes the position is not already checkmate.
///
/// Everything here errs towards "a piece can get there": other pieces never
/// block, and any square of a bishop's colour counts as covered.
fn locked(p: &Position, winner: Side) -> bool {
    let pawns = [
        p.pieces(Side::White, Kind::Pawn),
        p.pieces(Side::Black, Kind::Pawn),
    ];
    let bishops = [
        p.pieces(Side::White, Kind::Bishop),
        p.pieces(Side::Black, Kind::Bishop),
    ];
    let kings = p.pieces(Side::White, Kind::King) | p.pieces(Side::Black, Kind::King);
    let simple = p.occupied() == pawns[0] | pawns[1] | bishops[0] | bishops[1] | kings;
    if !simple || pawns[0] == 0 || pawns[0] << 8 != pawns[1] || p.legal_en_passant().is_some() {
        return false;
    }
    let attacks = [0, 1].map(|s: usize| {
        Squares(pawns[s])
            .map(|q| PAWN[s][ix(q)])
            .fold(0, |a, b| a | b)
    });
    if attacks[0] & pawns[1] != 0 || attacks[1] & pawns[0] != 0 {
        return false;
    }

    // From here the pawns are frozen unless a king or bishop opens the lock.
    let mut king_reach = [0; 2];
    for s in [0, 1] {
        let side = [Side::White, Side::Black][s];
        let mut reach = bit(p.king(side));
        let mut fresh = reach;
        while let Some(from) = Squares(fresh).next() {
            let next = KING[ix(from)] & !pawns[s] & !attacks[1 - s];
            fresh = (fresh | (next & !reach)) & !bit(from);
            reach |= next;
        }
        if reach & pawns[1 - s] != 0 {
            return false;
        }
        king_reach[s] = reach;

        let walls = pawns[0] | pawns[1];
        let mut reach = bishops[s];
        let mut fresh = reach;
        while let Some(from) = Squares(fresh).next() {
            let next = bishop(from, walls) & !pawns[s];
            fresh = (fresh | (next & !reach)) & !bit(from);
            reach |= next;
        }
        // A square where a pawn could take the bishop touches that pawn
        // diagonally, so "never reaches a pawn" also rules that capture out.
        if reach & pawns[1 - s] != 0 {
            return false;
        }
    }

    // Frozen for good. Only a bishop can still give check.
    let w = side_index(winner);
    let l = 1 - w;
    let mut checks = [false; 2];
    let mut covered = pawns[l] | attacks[w];
    for square in Squares(bishops[w] | bishops[l]) {
        let same = if colour(bit(square)) == 1 {
            LIGHT
        } else {
            !LIGHT
        };
        covered |= same;
        if bishops[w] & bit(square) != 0 {
            checks[colour(bit(square))] = true;
        }
    }
    !Squares(king_reach[l])
        .filter(|&k| checks[colour(bit(k))])
        .any(|k| {
            let open = KING[ix(k)] & !covered;
            Squares(king_reach[w]).any(|wk| {
                let distance = file(wk).abs_diff(file(k)).max(rank(wk).abs_diff(rank(k)));
                distance >= 2 && open & !KING[ix(wk)] == 0
            })
        })
}
