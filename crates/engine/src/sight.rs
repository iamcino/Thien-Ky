//! What a player sees on the board without searching: weak spots, pressure on
//! them, how free the pieces are, and which moves press.
//!
//! The ideas come from `weave.rs` and `trap.rs` of Dịch Trận (d11c2b2). What
//! counts as weak or pressing is written anew, because chess differs.
use tk_protocol::{Move, Side, Square};
use tk_rules::{attacks, opponent, Bitboard, Kind, Position};

use crate::{
    eval::{ahead, beside, files, height, pawn_attacks, widened, Squares, PHASE},
    exchange::{gain, is_noisy},
};

/// Taking at least this much counts as winning something.
pub(crate) const PRIZE: i32 = 100;
/// The surest a weak spot can be.
pub(crate) const SURE: i32 = 100;

fn bit(square: Square) -> Bitboard {
    1 << square.index()
}

/// All pieces but pawns, 24 at the start of the game.
pub(crate) fn phase(position: &Position) -> i32 {
    let mut sum = 0;
    for square in Squares(position.occupied()) {
        sum += position
            .piece_at(square)
            .map_or(0, |piece| PHASE[piece.kind as usize]);
    }
    sum
}

/// The king of `side` and the squares around it.
fn ring(position: &Position, side: Side) -> Bitboard {
    let king = position.king(side);
    attacks::king(king) | bit(king)
}

/// How many of the three files at its king `side` has no pawn on near the king.
fn holes_in_shield(position: &Position, side: Side) -> i32 {
    let king = bit(position.king(side));
    let near = {
        let front = ahead(side, widened(king));
        let far = ahead(side, ahead(side, ahead(side, front)));
        front & !far
    };
    let pawns = files(position.pieces(side, Kind::Pawn) & near);
    let around = files(widened(king)) & 0xFF;
    (around & !pawns).count_ones() as i32
}

/// Whether `side` is close to a decisive attack: two of its pieces aim at the
/// king, or one does and hardly a pawn is left before it.
pub(crate) fn ripe(position: &Position, side: Side) -> bool {
    let them = opponent(side);
    let target = ring(position, them);
    let occupied = position.occupied();
    let mut aiming = 0;
    for square in Squares(position.side_pieces(side)) {
        let Some(piece) = position.piece_at(square) else {
            continue;
        };
        let seen = match piece.kind {
            Kind::Pawn | Kind::King => 0,
            Kind::Knight => attacks::knight(square),
            Kind::Bishop => attacks::bishop(square, occupied),
            Kind::Rook => attacks::rook(square, occupied),
            Kind::Queen => attacks::bishop(square, occupied) | attacks::rook(square, occupied),
        };
        aiming += i32::from(seen & target != 0);
    }
    aiming >= 2 || aiming == 1 && holes_in_shield(position, them) >= 2
}

/// Who has seen a weak spot. Only one seen in two ways is believed.
pub(crate) mod by {
    pub const TAKING: u8 = 1;
    pub const STRIKE: u8 = 2;
    pub const TRAP: u8 = 4;
    pub const KING: u8 = 8;
    pub const SEARCH: u8 = 16;
    pub const PAWNS: u8 = 32;
    pub const PIN: u8 = 64;
}

/// The weak spots of the side not to move, kept from move to move and fading.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weak {
    sure: [i32; 64],
    seen_by: [u8; 64],
}

impl Default for Weak {
    fn default() -> Self {
        Self {
            sure: [0; 64],
            seen_by: [0; 64],
        }
    }
}

impl Weak {
    pub(crate) fn expose(&mut self, square: Square, sure: i32, by: u8) {
        let place = usize::from(square.index());
        self.seen_by[place] |= by;
        self.sure[place] = (self.sure[place] + sure).min(SURE);
    }

    /// How sure a spot is weak, 0 until two have seen it.
    pub(crate) fn at(&self, square: Square) -> i32 {
        let place = usize::from(square.index());
        if self.seen_by[place].count_ones() < 2 {
            0
        } else {
            self.sure[place]
        }
    }

    /// Looks again at a new position: old spots fade, new ones are noted.
    pub(crate) fn look_over(&mut self, position: &Position) {
        let us = position.side_to_move();
        let them = opponent(us);
        let enemies = position.side_pieces(them);
        let king = ring(position, them);
        let pawns = position.pieces(them, Kind::Pawn);
        let ours = position.pieces(us, Kind::Pawn);
        // Squares in their half that no pawn of theirs can ever guard, and ours do.
        let camp: Bitboard = match them {
            Side::White => 0x0000_0000_FFFF_FF00,
            Side::Black => 0x00FF_FFFF_0000_0000,
        };
        let guardable = pawns.count_ones() > 0;
        let span = beside(ahead(them, pawns));
        let holes = if guardable {
            camp & !span & pawn_attacks(us, ours)
        } else {
            0
        };
        for place in 0..64 {
            let here: Bitboard = 1 << place;
            self.sure[place] = if here & (enemies | king | holes) != 0 {
                self.sure[place] * 3 / 4
            } else {
                0
            };
            if self.sure[place] == 0 {
                self.seen_by[place] = 0;
            }
        }
        let open = holes_in_shield(position, them);
        if open > 0 {
            for square in Squares(king) {
                self.expose(square, 6 * open, by::KING);
            }
        }
        self.look_at_back_rank(position, them);
        for square in Squares(holes) {
            self.expose(square, 8, by::PAWNS);
        }
        for square in Squares(pawns) {
            let here = bit(square);
            let alone = pawns & files(beside(here)) == 0;
            // Nobody stands beside or behind it to guard it, and it cannot advance
            // safely to where somebody does.
            let behind = beside(here | ahead(us, here));
            let left_back =
                pawns & behind == 0 && pawn_attacks(us, ours) & pawn_step(them, here) != 0;
            if alone || left_back {
                self.expose(square, 10, by::PAWNS);
            }
        }
        for square in Squares(pinned(position, them)) {
            self.expose(square, 15, by::PIN);
        }
        for &mv in &position.legal_captures() {
            if gain(position, mv) >= PRIZE {
                self.expose(mv.to, 15, by::TAKING);
            }
        }
    }

    /// A king behind its own pawns with no way out is weak along the whole rank.
    fn look_at_back_rank(&mut self, position: &Position, them: Side) {
        let king = position.king(them);
        if height(them, king) != 0 {
            return;
        }
        let front = pawn_step(them, widened(bit(king)));
        if front & !position.side_pieces(them) == 0 {
            for square in Squares(attacks::king(king) & !front | bit(king)) {
                self.expose(square, 12, by::KING);
            }
        }
    }

    /// How strongly `side` aims at the weak spots.
    pub(crate) fn aim(&self, position: &Position, side: Side) -> i32 {
        let own = position.side_pieces(side);
        let mut sum = 0;
        for place in 0..64u8 {
            let Some(square) = Square::new(place % 8, place / 8) else {
                continue;
            };
            let sure = self.at(square);
            if sure > 0 {
                let seen = position.attackers(square, position.occupied()) & own;
                sum += sure * seen.count_ones().min(2) as i32;
            }
        }
        sum
    }
}

fn pawn_step(side: Side, squares: Bitboard) -> Bitboard {
    crate::eval::push(side, squares)
}

/// Pieces of `side` that shield its king from a line piece.
fn pinned(position: &Position, side: Side) -> Bitboard {
    let king = position.king(side);
    let them = opponent(side);
    let occupied = position.occupied();
    let own = position.side_pieces(side);
    let queens = position.pieces(them, Kind::Queen);
    let mut out = 0;
    for (look, kinds) in [
        (
            attacks::bishop as fn(Square, Bitboard) -> Bitboard,
            position.pieces(them, Kind::Bishop) | queens,
        ),
        (attacks::rook, position.pieces(them, Kind::Rook) | queens),
    ] {
        for shield in Squares(look(king, occupied) & own) {
            let without = occupied & !bit(shield);
            if look(king, without) & !look(king, occupied) & kinds != 0 {
                out |= bit(shield);
            }
        }
    }
    out
}

/// How freely the pieces of `side` stand, the worst one counting three times.
/// About twelve at most.
pub(crate) fn room(position: &Position, side: Side) -> i32 {
    let occupied = position.occupied();
    let own = position.side_pieces(side);
    let guarded = pawn_attacks(opponent(side), position.pieces(opponent(side), Kind::Pawn));
    let (mut worst, mut sum, mut any) = (8, 0, false);
    for square in Squares(own) {
        let seen = match position.piece_at(square).map(|piece| piece.kind) {
            Some(Kind::Knight) => attacks::knight(square),
            Some(Kind::Bishop) => attacks::bishop(square, occupied),
            Some(Kind::Rook) => attacks::rook(square, occupied),
            Some(Kind::Queen) => {
                attacks::bishop(square, occupied) | attacks::rook(square, occupied)
            }
            _ => continue,
        };
        let free = (seen & !own & !guarded).count_ones().min(8) as i32;
        (worst, sum, any) = (worst.min(free), sum + free, true);
    }
    if any {
        (3 * worst + sum) / 6
    } else {
        0
    }
}

/// Whether `mv` presses: it takes, checks, promotes, threatens to win something,
/// attacks a pawn with a pawn, or pushes a passed pawn.
pub(crate) fn presses(position: &Position, mv: Move) -> bool {
    if is_noisy(position, mv) || mv.promotion.is_some() {
        return true;
    }
    let us = position.side_to_move();
    let them = opponent(us);
    let mut next = position.clone();
    let _ = next.make(mv);
    if next.in_check() {
        return true;
    }
    let landed = bit(mv.to);
    if position.pieces(us, Kind::Pawn) & bit(mv.from) != 0 {
        let enemy = position.pieces(them, Kind::Pawn);
        let breaks = attacks::pawn(us, mv.to) & enemy != 0;
        let passed = height(us, mv.to) >= 4 && enemy & widened(ahead(us, landed)) == 0;
        if breaks || passed {
            return true;
        }
    }
    let _ = next.pass();
    let captures = next.legal_captures();
    captures
        .iter()
        .any(|threat| threat.from == mv.to && gain(&next, *threat) >= PRIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(fen: &str) -> Position {
        Position::from_fen(fen).unwrap()
    }

    fn at(name: &str) -> Square {
        let name = name.as_bytes();
        Square::new(name[0] - b'a', name[1] - b'1').unwrap()
    }

    #[test]
    fn a_weak_spot_needs_two_witnesses() {
        let mut weak = Weak::default();
        weak.expose(at("e5"), 30, by::TAKING);
        weak.expose(at("e5"), 30, by::TAKING);
        assert_eq!(weak.at(at("e5")), 0, "seen twice by the same one");
        weak.expose(at("e5"), 30, by::STRIKE);
        assert_eq!(weak.at(at("e5")), 90);
        weak.expose(at("e5"), 30, by::STRIKE);
        assert_eq!(weak.at(at("e5")), SURE);
    }

    #[test]
    fn finds_pins_and_bad_pawns() {
        let position = read("4k3/4b3/8/3p4/2P5/8/8/4RK2 w - - 0 1");
        assert_eq!(pinned(&position, Side::Black), bit(at("e7")));
        assert_eq!(pinned(&position, Side::White), 0);
        let mut weak = Weak::default();
        weak.look_over(&position);
        // Alone, and there for the taking.
        assert!(weak.at(at("d5")) > 0);
        // Pinned, and near a king without pawns.
        assert!(weak.at(at("e7")) > 0);
        assert_eq!(weak.at(at("a5")), 0);
        assert!(weak.aim(&position, Side::White) > 0);
    }

    #[test]
    fn weak_spots_fade() {
        let quiet = Position::start();
        let mut weak = Weak::default();
        weak.expose(at("e7"), 100, by::TRAP);
        weak.expose(at("e7"), 0, by::STRIKE);
        weak.look_over(&quiet);
        let first = weak.at(at("e7"));
        assert!(first < 100 && first > 0);
        for _ in 0..30 {
            weak.look_over(&quiet);
        }
        assert!(weak.at(at("e7")) < first / 4);
    }

    #[test]
    fn a_king_without_shield_or_escape() {
        assert_eq!(holes_in_shield(&Position::start(), Side::White), 0);
        let open = read("6k1/5p2/8/8/8/8/5PPP/6K1 w - - 0 1");
        assert_eq!(holes_in_shield(&open, Side::Black), 2);
        assert_eq!(holes_in_shield(&open, Side::White), 0);
        let mut weak = Weak::default();
        weak.look_at_back_rank(&read("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1"), Side::Black);
        weak.expose(at("f8"), 0, by::SEARCH);
        assert!(weak.at(at("f8")) > 0);
        weak = Weak::default();
        weak.look_at_back_rank(&read("6k1/5pp1/7p/8/8/8/8/R5K1 w - - 0 1"), Side::Black);
        weak.expose(at("f8"), 0, by::SEARCH);
        assert_eq!(weak.at(at("f8")), 0);
    }

    #[test]
    fn ripe_needs_pieces_at_the_king() {
        assert!(!ripe(&Position::start(), Side::White));
        let attack = read("6k1/5ppp/8/6NQ/8/8/5PPP/6K1 w - - 0 1");
        assert!(ripe(&attack, Side::White));
        assert!(!ripe(&attack, Side::Black));
    }

    #[test]
    fn knows_a_pressing_move() {
        let check = |fen: &str, mv: &str| presses(&read(fen), mv.parse().unwrap());
        let start = Position::start().to_fen();
        assert!(!check(&start, "g1f3"));
        assert!(!check(&start, "e2e4"));
        // Attacks a pawn, is a passed pawn, gives check, threatens a rook.
        assert!(check("4k3/8/8/3p4/8/8/2P5/4K3 w - - 0 1", "c2c4"));
        assert!(check("4k3/8/8/8/2P5/8/8/4K3 w - - 0 1", "c4c5"));
        assert!(check("4k3/8/8/8/8/8/8/R3K3 w - - 0 1", "a1a8"));
        assert!(!check("k7/8/8/2r5/8/8/8/1N2K3 w - - 0 1", "b1a3"));
        assert!(!check("k7/8/8/2r5/8/3N4/8/4K3 w - - 0 1", "d3b4"));
        assert!(!check("k7/8/8/2r5/8/8/4N3/4K3 w - - 0 1", "e2g3"));
        assert!(check("k7/8/8/2r5/8/8/8/N3K3 w - - 0 1", "a1b3"));
    }

    #[test]
    fn room_counts_the_worst_piece() {
        let shut = Position::start();
        let open = read("rnbqkbnr/pppppppp/8/8/3PP3/2N2N2/PPP2PPP/R1BQKB1R w KQkq - 0 1");
        assert!(room(&open, Side::White) >= room(&shut, Side::White));
        assert_eq!(
            room(&read("4k3/8/8/8/8/8/P7/4K3 w - - 0 1"), Side::White),
            0
        );
    }
}
