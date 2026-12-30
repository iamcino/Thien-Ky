//! `u64` boards, bit 0 = a1, bit 63 = h8, and attack tables built at compile time.
use tk_protocol::Square;

pub type Bitboard = u64;

pub(crate) const LIGHT: Bitboard = 0x55AA_55AA_55AA_55AA;

/// (file, rank) steps, clockwise from north. The first four entries of each
/// parity matter: even = rook lines, odd = bishop lines.
const STEPS: [(i8, i8); 8] = [
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
    (-1, -1),
    (-1, 0),
    (-1, 1),
];

const fn step(square: usize, file: i8, rank: i8) -> Option<usize> {
    let f = (square % 8) as i8 + file;
    let r = (square / 8) as i8 + rank;
    if f < 0 || f > 7 || r < 0 || r > 7 {
        None
    } else {
        Some((r * 8 + f) as usize)
    }
}

const fn leaper<const N: usize>(steps: [(i8, i8); N]) -> [Bitboard; 64] {
    let mut table = [0; 64];
    let mut s = 0;
    while s < 64 {
        let mut i = 0;
        while i < N {
            if let Some(t) = step(s, steps[i].0, steps[i].1) {
                table[s] |= 1 << t;
            }
            i += 1;
        }
        s += 1;
    }
    table
}

pub(crate) static KING: [Bitboard; 64] = leaper(STEPS);
pub(crate) static KNIGHT: [Bitboard; 64] = leaper([
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
]);
/// Squares attacked by a pawn, indexed by side (white, black) then square.
pub(crate) static PAWN: [[Bitboard; 64]; 2] =
    [leaper([(-1, 1), (1, 1)]), leaper([(-1, -1), (1, -1)])];

const fn rays() -> [[Bitboard; 64]; 8] {
    let mut table = [[0; 64]; 8];
    let mut d = 0;
    while d < 8 {
        let mut s = 0;
        while s < 64 {
            let mut at = s;
            while let Some(t) = step(at, STEPS[d].0, STEPS[d].1) {
                table[d][s] |= 1 << t;
                at = t;
            }
            s += 1;
        }
        d += 1;
    }
    table
}

static RAYS: [[Bitboard; 64]; 8] = rays();

/// `[0]`: squares strictly between two aligned squares.
/// `[1]`: the whole edge-to-edge line through them. Both empty if not aligned.
const fn lines() -> [[[Bitboard; 64]; 64]; 2] {
    let ray = rays();
    let mut table = [[[0; 64]; 64]; 2];
    let mut s = 0;
    while s < 64 {
        let mut d = 0;
        while d < 8 {
            let mut between = 0;
            let mut at = s;
            while let Some(t) = step(at, STEPS[d].0, STEPS[d].1) {
                table[0][s][t] = between;
                table[1][s][t] = ray[d][s] | ray[(d + 4) % 8][s] | (1 << s);
                between |= 1 << t;
                at = t;
            }
            d += 1;
        }
        s += 1;
    }
    table
}

static LINES: [[[Bitboard; 64]; 64]; 2] = lines();

pub(crate) fn between(a: Square, b: Square) -> Bitboard {
    LINES[0][ix(a)][ix(b)]
}

pub(crate) fn line(a: Square, b: Square) -> Bitboard {
    LINES[1][ix(a)][ix(b)]
}

fn ray_attack(direction: usize, square: usize, occupied: Bitboard) -> Bitboard {
    let ray = RAYS[direction][square];
    let blockers = ray & occupied;
    if blockers == 0 {
        return ray;
    }
    // North, north-east, east and north-west run towards higher indices.
    let first = if matches!(direction, 0 | 1 | 2 | 7) {
        blockers.trailing_zeros() as usize
    } else {
        63 - blockers.leading_zeros() as usize
    };
    ray ^ RAYS[direction][first]
}

pub(crate) fn rook(square: Square, occupied: Bitboard) -> Bitboard {
    let s = ix(square);
    ray_attack(0, s, occupied)
        | ray_attack(2, s, occupied)
        | ray_attack(4, s, occupied)
        | ray_attack(6, s, occupied)
}

pub(crate) fn bishop(square: Square, occupied: Bitboard) -> Bitboard {
    let s = ix(square);
    ray_attack(1, s, occupied)
        | ray_attack(3, s, occupied)
        | ray_attack(5, s, occupied)
        | ray_attack(7, s, occupied)
}

pub(crate) fn ix(square: Square) -> usize {
    square.index() as usize
}

pub(crate) fn bit(square: Square) -> Bitboard {
    1 << square.index()
}

/// `index` must be below 64. Only the low six bits are read.
pub(crate) fn at(index: u32) -> Square {
    Square::new((index % 8) as u8, (index / 8 % 8) as u8).expect("masked to the board")
}

pub(crate) fn file(square: Square) -> u8 {
    square.index() % 8
}

pub(crate) fn rank(square: Square) -> u8 {
    square.index() / 8
}

/// Iterates set bits from a1 to h8.
pub(crate) struct Squares(pub Bitboard);

impl Iterator for Squares {
    type Item = Square;
    fn next(&mut self) -> Option<Square> {
        if self.0 == 0 {
            return None;
        }
        let square = at(self.0.trailing_zeros());
        self.0 &= self.0 - 1;
        Some(square)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(square: usize, directions: [usize; 4], occupied: Bitboard) -> Bitboard {
        let mut out = 0;
        for d in directions {
            let mut s = square;
            while let Some(t) = step(s, STEPS[d].0, STEPS[d].1) {
                out |= 1 << t;
                if occupied & (1 << t) != 0 {
                    break;
                }
                s = t;
            }
        }
        out
    }

    #[test]
    fn sliders_match_a_square_by_square_walk() {
        let mut state = 0x7468_6965_6e6b_7901;
        for _ in 0..400 {
            let occupied = crate::zobrist::next(&mut state) & crate::zobrist::next(&mut state);
            for s in 0..64 {
                let square = at(s as u32);
                assert_eq!(rook(square, occupied), walk(s, [0, 2, 4, 6], occupied));
                assert_eq!(bishop(square, occupied), walk(s, [1, 3, 5, 7], occupied));
            }
        }
    }

    #[test]
    fn between_and_line_geometry() {
        let sq = |s: &str| s.parse::<Square>().unwrap();
        assert_eq!(between(sq("a1"), sq("d4")), bit(sq("b2")) | bit(sq("c3")));
        assert_eq!(between(sq("a1"), sq("b2")), 0);
        assert_eq!(between(sq("a1"), sq("b3")), 0);
        assert_eq!(line(sq("a1"), sq("b3")), 0);
        assert_eq!(line(sq("c1"), sq("c5")), 0x0404_0404_0404_0404);
        assert_eq!(LIGHT & bit(sq("a1")), 0);
        assert_ne!(LIGHT & bit(sq("h1")), 0);
    }
}
