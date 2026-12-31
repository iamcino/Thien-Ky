//! Fully legal move generation from check and pin masks.
use std::ops::Deref;

use tk_protocol::{Move, Promotion, Side, Square};

use crate::{
    bitboard::{
        at, between, bishop, bit, ix, line, rank, rook, Bitboard, Squares, KING, KNIGHT, PAWN,
    },
    opponent,
    position::{Kind, Position, Wing},
    zobrist::side_index,
};

/// No legal chess position has more than 218 moves.
const CAPACITY: usize = 256;

/// Legal moves on the stack. Reads as a slice.
#[derive(Clone)]
pub struct MoveList {
    moves: [Move; CAPACITY],
    len: usize,
}

impl MoveList {
    fn new() -> Self {
        let filler = Move {
            from: at(0),
            to: at(1),
            promotion: None,
        };
        Self {
            moves: [filler; CAPACITY],
            len: 0,
        }
    }

    fn push(&mut self, from: Square, to: Square, promotion: Option<Promotion>) {
        self.moves[self.len] = Move {
            from,
            to,
            promotion,
        };
        self.len += 1;
    }
}

impl Deref for MoveList {
    type Target = [Move];
    fn deref(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

impl<'a> IntoIterator for &'a MoveList {
    type Item = &'a Move;
    type IntoIter = std::slice::Iter<'a, Move>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl std::fmt::Debug for MoveList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.iter().map(ToString::to_string))
            .finish()
    }
}

const PROMOTIONS: [Promotion; 4] = [
    Promotion::Queen,
    Promotion::Rook,
    Promotion::Bishop,
    Promotion::Knight,
];

impl Position {
    pub fn is_legal(&self, mv: Move) -> bool {
        self.legal_moves().contains(&mv)
    }

    pub fn has_legal_move(&self) -> bool {
        self.has_simple_move() || !self.legal_moves().is_empty()
    }

    /// A shortcut for most positions: out of check, a pawn or knight that is not
    /// pinned can move. `false` proves nothing.
    fn has_simple_move(&self) -> bool {
        if self.in_check() {
            return false;
        }
        let us = self.side;
        let (own, enemy) = (self.side_pieces(us), self.side_pieces(opponent(us)));
        let occupied = own | enemy;
        let free = !self.pinned(self.king(us), own, enemy, occupied);
        let pawns = self.pieces(us, Kind::Pawn) & free;
        let steps = match us {
            Side::White => pawns << 8,
            Side::Black => pawns >> 8,
        };
        steps & !occupied != 0
            || Squares(self.pieces(us, Kind::Knight) & free)
                .any(|from| KNIGHT[ix(from)] & !own != 0)
    }

    pub fn is_checkmate(&self) -> bool {
        self.in_check() && !self.has_legal_move()
    }

    pub fn is_stalemate(&self) -> bool {
        !self.in_check() && !self.has_legal_move()
    }

    /// Every legal move, in a fixed order for a given position.
    pub fn legal_moves(&self) -> MoveList {
        self.moves_to(!0, true)
    }

    /// The legal moves that capture or promote, in the order of
    /// [`Position::legal_moves`].
    pub fn legal_captures(&self) -> MoveList {
        self.moves_to(self.side_pieces(opponent(self.side)), false)
    }

    /// Legal moves onto `targets`. En passant and promotions are always included,
    /// castling only on request.
    fn moves_to(&self, targets: Bitboard, castling: bool) -> MoveList {
        let mut list = MoveList::new();
        let us = self.side;
        let them = opponent(us);
        let own = self.side_pieces(us);
        let enemy = self.side_pieces(them);
        let occupied = own | enemy;
        let king = self.king(us);
        let checkers = self.attackers(king, occupied) & enemy;

        // The king must not hide behind itself from a line piece.
        let without_king = occupied ^ bit(king);
        for to in Squares(KING[ix(king)] & !own & targets) {
            if self.attackers(to, without_king) & enemy == 0 {
                list.push(king, to, None);
            }
        }
        if checkers.count_ones() > 1 {
            return list;
        }
        // Against one check: capture the checker or step in between.
        let evasion = if checkers == 0 {
            !0
        } else {
            checkers | between(king, at(checkers.trailing_zeros()))
        };
        let pinned = self.pinned(king, own, enemy, occupied);
        let allowed = |from: Square| -> Bitboard {
            if pinned & bit(from) == 0 {
                evasion & !own
            } else {
                evasion & !own & line(king, from)
            }
        };

        let reachable = |from: Square| allowed(from) & targets;
        for from in Squares(self.pieces(us, Kind::Knight)) {
            push_all(&mut list, from, KNIGHT[ix(from)] & reachable(from));
        }
        for from in Squares(self.pieces(us, Kind::Bishop)) {
            push_all(&mut list, from, bishop(from, occupied) & reachable(from));
        }
        for from in Squares(self.pieces(us, Kind::Rook)) {
            push_all(&mut list, from, rook(from, occupied) & reachable(from));
        }
        for from in Squares(self.pieces(us, Kind::Queen)) {
            let reach = rook(from, occupied) | bishop(from, occupied);
            push_all(&mut list, from, reach & reachable(from));
        }
        const LAST_RANKS: Bitboard = 0xFF00_0000_0000_00FF;
        self.pawn_moves(&mut list, enemy, occupied, |from| {
            allowed(from) & (targets | LAST_RANKS)
        });
        if castling && checkers == 0 {
            self.castling_moves(&mut list, king, occupied, enemy);
        }
        list
    }

    /// Own pieces that alone shield the king from an enemy line piece.
    fn pinned(&self, king: Square, own: Bitboard, enemy: Bitboard, occupied: Bitboard) -> Bitboard {
        let queens = self.kinds[Kind::Queen as usize];
        let snipers = enemy
            & ((rook(king, 0) & (self.kinds[Kind::Rook as usize] | queens))
                | (bishop(king, 0) & (self.kinds[Kind::Bishop as usize] | queens)));
        let mut pinned = 0;
        for sniper in Squares(snipers) {
            let shield = between(king, sniper) & occupied;
            if shield.count_ones() == 1 {
                pinned |= shield & own;
            }
        }
        pinned
    }

    fn pawn_moves(
        &self,
        list: &mut MoveList,
        enemy: Bitboard,
        occupied: Bitboard,
        allowed: impl Fn(Square) -> Bitboard,
    ) {
        let us = self.side;
        let (home, last) = match us {
            Side::White => (1, 7),
            Side::Black => (6, 0),
        };
        let forward = |board: Bitboard| match us {
            Side::White => board << 8,
            Side::Black => board >> 8,
        };
        for from in Squares(self.pieces(us, Kind::Pawn)) {
            let one = forward(bit(from)) & !occupied;
            let two = if rank(from) == home {
                forward(one) & !occupied
            } else {
                0
            };
            let attacks = PAWN[side_index(us)][ix(from)];
            for to in Squares((one | two | (attacks & enemy)) & allowed(from)) {
                if rank(to) == last {
                    for promotion in PROMOTIONS {
                        list.push(from, to, Some(promotion));
                    }
                } else {
                    list.push(from, to, None);
                }
            }
            if let Some(target) = self.legal_en_passant() {
                if attacks & bit(target) != 0 && self.en_passant_is_legal(from, target) {
                    list.push(from, target, None);
                }
            }
        }
    }

    /// Article 3.8.2. The caller has already ruled out being in check.
    fn castling_moves(
        &self,
        list: &mut MoveList,
        king: Square,
        occupied: Bitboard,
        enemy: Bitboard,
    ) {
        let base = u32::from(king.index());
        for wing in [Wing::King, Wing::Queen] {
            if !self.castling_right(self.side, wing) {
                continue;
            }
            // The right guarantees king and rook are on their home squares.
            let (rook, path, to) = match wing {
                Wing::King => (at(base + 3), [base + 1, base + 2], base + 2),
                Wing::Queen => (at(base - 4), [base - 1, base - 2], base - 2),
            };
            let clear = between(king, rook) & occupied == 0;
            let safe = || {
                path.iter()
                    .all(|&s| self.attackers(at(s), occupied) & enemy == 0)
            };
            if clear && safe() {
                list.push(king, at(to), None);
            }
        }
    }
}

fn push_all(list: &mut MoveList, from: Square, targets: Bitboard) {
    for to in Squares(targets) {
        list.push(from, to, None);
    }
}
