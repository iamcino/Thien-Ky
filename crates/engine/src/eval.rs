//! Static evaluation: material, placement, pawns, mobility and king safety.
//!
//! Every number here was chosen by hand for this project; none comes from
//! another engine. Middlegame and endgame scores are kept side by side and
//! blended by the material left. Checkmate and draws by rule belong to the
//! search, except for endings that cannot be won, which are scaled down here.
use std::ops::{AddAssign, Neg, Sub, SubAssign};

use tk_protocol::{Side, Square};
use tk_rules::{attacks, opponent, Bitboard, Kind, Piece, Position};

/// Raise when any number in this file changes, so old measurements are not
/// compared with new ones by mistake.
pub const EVAL_VERSION: u32 = 1;

/// Exchange values by [`Kind`]. The king is never exchanged.
pub(crate) const VALUE: [i32; 6] = [100, 320, 330, 500, 950, 0];

pub(crate) const KINDS: [Kind; 6] = [
    Kind::Pawn,
    Kind::Knight,
    Kind::Bishop,
    Kind::Rook,
    Kind::Queen,
    Kind::King,
];
const SIDES: [Side; 2] = [Side::White, Side::Black];

/// No static score reaches this, so it is never mistaken for a mate.
pub(crate) const LIMIT: i32 = 20_000;

/// Middlegame and endgame scores.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pair {
    pub mg: i32,
    pub eg: i32,
}

const fn p(mg: i32, eg: i32) -> Pair {
    Pair { mg, eg }
}

impl AddAssign for Pair {
    fn add_assign(&mut self, other: Self) {
        self.mg += other.mg;
        self.eg += other.eg;
    }
}

impl SubAssign for Pair {
    fn sub_assign(&mut self, other: Self) {
        self.mg -= other.mg;
        self.eg -= other.eg;
    }
}

impl Sub for Pair {
    type Output = Self;
    fn sub(mut self, other: Self) -> Self {
        self -= other;
        self
    }
}

impl Neg for Pair {
    type Output = Self;
    fn neg(self) -> Self {
        p(-self.mg, -self.eg)
    }
}

impl std::ops::Mul<i32> for Pair {
    type Output = Self;
    fn mul(self, times: i32) -> Self {
        p(self.mg * times, self.eg * times)
    }
}

const MATERIAL: [Pair; 6] = [
    p(85, 105),
    p(325, 300),
    p(340, 315),
    p(480, 540),
    p(980, 960),
    p(0, 0),
];

/// Added by rank, seen from the piece's own side.
const RANK: [[Pair; 8]; 6] = [
    [
        p(0, 0),
        p(-4, 4),
        p(-2, 0),
        p(4, 2),
        p(14, 14),
        p(26, 34),
        p(48, 66),
        p(0, 0),
    ],
    [
        p(-18, -14),
        p(-8, -8),
        p(2, 0),
        p(8, 6),
        p(16, 10),
        p(20, 6),
        p(6, -2),
        p(-24, -16),
    ],
    [
        p(-8, -6),
        p(4, -2),
        p(6, 2),
        p(6, 4),
        p(8, 6),
        p(8, 4),
        p(-4, 0),
        p(-12, -4),
    ],
    [
        p(0, -4),
        p(-8, -4),
        p(-8, -2),
        p(-6, 2),
        p(0, 6),
        p(6, 8),
        p(22, 14),
        p(10, 8),
    ],
    [
        p(0, -20),
        p(2, -12),
        p(2, 0),
        p(0, 10),
        p(2, 16),
        p(6, 16),
        p(4, 14),
        p(4, 6),
    ],
    [
        p(14, -26),
        p(-6, -10),
        p(-34, 2),
        p(-54, 12),
        p(-66, 18),
        p(-70, 18),
        p(-70, 8),
        p(-70, -14),
    ],
];

/// Added by distance of the file from the edge: a/h, b/g, c/f, d/e.
const FILE: [[Pair; 4]; 6] = [
    [p(-8, 2), p(-2, 2), p(0, 0), p(8, -2)],
    [p(-20, -14), p(-6, -4), p(6, 4), p(10, 8)],
    [p(-6, -4), p(2, 0), p(2, 2), p(4, 4)],
    [p(-6, 0), p(-2, 0), p(4, 0), p(8, 0)],
    [p(-4, -10), p(0, -2), p(2, 4), p(2, 8)],
    [p(10, -18), p(22, -4), p(-8, 6), p(-14, 12)],
];

/// Extra for the sixteen central squares, and again for the inner four.
const CENTRE: [Pair; 6] = [p(6, 0), p(8, 6), p(5, 4), p(0, 0), p(0, 6), p(-10, 6)];

/// By side, kind and square, positive for White.
static PLACED: [[[Pair; 64]; 6]; 2] = {
    let mut table = [[[p(0, 0); 64]; 6]; 2];
    let mut kind = 0;
    while kind < 6 {
        let mut square = 0;
        while square < 64 {
            let (file, rank) = (square % 8, square / 8);
            let edge = if file < 4 { file } else { 7 - file };
            let height = if rank < 4 { rank } else { 7 - rank };
            let ring = if edge < height { edge } else { height };
            let centre = if ring > 1 { ring as i32 - 1 } else { 0 };
            let mg = MATERIAL[kind].mg
                + RANK[kind][rank].mg
                + FILE[kind][edge].mg
                + CENTRE[kind].mg * centre;
            let eg = MATERIAL[kind].eg
                + RANK[kind][rank].eg
                + FILE[kind][edge].eg
                + CENTRE[kind].eg * centre;
            table[0][kind][square] = p(mg, eg);
            table[1][kind][square ^ 56] = p(-mg, -eg);
            square += 1;
        }
        kind += 1;
    }
    table
};

/// Share of each kind in the game phase. 24 is the full set of pieces.
pub(crate) const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const FULL_PHASE: i32 = 24;

/// Material and placement of one piece, positive for White.
pub(crate) fn placed(piece: Piece, square: Square) -> Pair {
    PLACED[side_index(piece.side)][piece.kind as usize][square.index() as usize]
}

pub(crate) const fn side_index(side: Side) -> usize {
    match side {
        Side::White => 0,
        Side::Black => 1,
    }
}

const FILE_A: Bitboard = 0x0101_0101_0101_0101;
const RANK_1: Bitboard = 0xFF;

pub(crate) struct Squares(pub Bitboard);

impl Iterator for Squares {
    type Item = Square;
    fn next(&mut self) -> Option<Square> {
        if self.0 == 0 {
            return None;
        }
        let index = self.0.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        Square::new(index % 8, index / 8)
    }
}

pub(crate) fn files(squares: Bitboard) -> Bitboard {
    let mut all = squares;
    all |= all >> 8;
    all |= all >> 16;
    all |= all >> 32;
    (all & RANK_1).wrapping_mul(FILE_A)
}

/// The same squares and their neighbours to the left and right.
pub(crate) fn widened(squares: Bitboard) -> Bitboard {
    squares | beside(squares)
}

pub(crate) fn beside(squares: Bitboard) -> Bitboard {
    (squares & !FILE_A) >> 1 | (squares & !(FILE_A << 7)) << 1
}

/// Every square in front of these, seen from `side`.
pub(crate) fn ahead(side: Side, squares: Bitboard) -> Bitboard {
    let mut all = push(side, squares);
    match side {
        Side::White => {
            all |= all << 8;
            all |= all << 16;
            all | all << 32
        }
        Side::Black => {
            all |= all >> 8;
            all |= all >> 16;
            all | all >> 32
        }
    }
}

pub(crate) fn push(side: Side, squares: Bitboard) -> Bitboard {
    match side {
        Side::White => squares << 8,
        Side::Black => squares >> 8,
    }
}

pub(crate) fn pawn_attacks(side: Side, pawns: Bitboard) -> Bitboard {
    push(side, beside(pawns))
}

/// Rank from 0 to 7 seen from `side`.
pub(crate) fn height(side: Side, square: Square) -> usize {
    let rank = usize::from(square.index() / 8);
    match side {
        Side::White => rank,
        Side::Black => 7 - rank,
    }
}

pub(crate) fn distance(a: Square, b: Square) -> i32 {
    let (a, b) = (a.index(), b.index());
    i32::from((a % 8).abs_diff(b % 8).max((a / 8).abs_diff(b / 8)))
}

const ISOLATED: Pair = p(-10, -12);
const DOUBLED: Pair = p(-8, -18);
const BACKWARD: Pair = p(-7, -8);
/// A pawn guarded by another or standing beside one, by height.
const LINKED: [Pair; 8] = [
    p(0, 0),
    p(3, 0),
    p(6, 3),
    p(9, 6),
    p(16, 14),
    p(30, 28),
    p(44, 48),
    p(0, 0),
];
const PASSED: [Pair; 8] = [
    p(0, 0),
    p(2, 10),
    p(2, 14),
    p(6, 30),
    p(24, 54),
    p(50, 92),
    p(80, 140),
    p(0, 0),
];

/// The part of the score that depends on pawns alone, and the passed pawns.
/// Cached by the search, because pawns rarely move.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Pawns {
    pub score: Pair,
    pub passed: Bitboard,
}

impl Pawns {
    pub fn new(position: &Position) -> Self {
        let mut out = Self::default();
        for side in SIDES {
            let own = position.pieces(side, Kind::Pawn);
            let enemy = position.pieces(opponent(side), Kind::Pawn);
            let guarded = pawn_attacks(side, own);
            let enemy_guards = pawn_attacks(opponent(side), enemy);
            let mut score = Pair::default();
            for square in Squares(own) {
                let here = bit(square);
                let front = ahead(side, here);
                let neighbours = files(beside(here));
                if own & front != 0 {
                    score += DOUBLED;
                } else if enemy & widened(front) == 0 {
                    out.passed |= here;
                    score += PASSED[height(side, square)];
                }
                if own & neighbours == 0 {
                    score += ISOLATED;
                } else if (guarded | beside(own)) & here != 0 {
                    score += LINKED[height(side, square)];
                } else if own & neighbours & !ahead(side, neighbours & rank_of(square)) == 0
                    && enemy_guards & push(side, here) != 0
                {
                    score += BACKWARD;
                }
            }
            match side {
                Side::White => out.score += score,
                Side::Black => out.score -= score,
            }
        }
        out
    }
}

fn bit(square: Square) -> Bitboard {
    1 << square.index()
}

fn rank_of(square: Square) -> Bitboard {
    RANK_1 << (square.index() / 8 * 8)
}

const TEMPO: i32 = 12;
const BISHOP_PAIR: Pair = p(28, 48);
const ROOK_OPEN: Pair = p(28, 10);
const ROOK_HALF_OPEN: Pair = p(12, 6);
const OUTPOST: Pair = p(20, 10);
/// Per square that a piece reaches beyond the usual number.
const MOBILITY: [(i32, Pair); 6] = [
    (0, p(0, 0)),
    (4, p(5, 5)),
    (6, p(5, 5)),
    (7, p(3, 5)),
    (13, p(1, 3)),
    (0, p(0, 0)),
];
/// Weight of one attacked square next to the king.
const KING_THREAT: [i32; 6] = [0, 7, 6, 9, 11, 0];
/// A pawn attacks this piece.
const PAWN_THREAT: Pair = p(48, 40);
/// A knight or bishop attacks a rook or queen.
const MINOR_THREAT: Pair = p(32, 28);
/// Attacked and not guarded at all.
const LOOSE: Pair = p(18, 22);
/// Missing pawns on the king's file and the two beside it.
const NO_SHIELD: i32 = -16;
const FAR_SHIELD: i32 = -7;
const OPEN_KING_FILE: i32 = -18;

/// The score from White's side before scaling.
struct Survey<'a> {
    position: &'a Position,
    occupied: Bitboard,
    /// Squares attacked by pawns, minor pieces, and anything.
    by_pawn: [Bitboard; 2],
    by_minor: [Bitboard; 2],
    by_any: [Bitboard; 2],
    /// Pressure against the other king.
    pressure: [i32; 2],
    attackers: [i32; 2],
}

impl Survey<'_> {
    fn pieces(&mut self, side: Side) -> Pair {
        let position = self.position;
        let (us, them) = (side_index(side), side_index(opponent(side)));
        let own_pawns = position.pieces(side, Kind::Pawn);
        let enemy_pawns = position.pieces(opponent(side), Kind::Pawn);
        let king = position.king(opponent(side));
        let near = attacks::king(king) | bit(king);
        let zone = near | push(opponent(side), near);
        let safe = !(own_pawns | bit(position.king(side)) | self.by_pawn[them]);
        let diagonal = position.pieces(side, Kind::Bishop) | position.pieces(side, Kind::Queen);
        let straight = position.pieces(side, Kind::Rook) | position.pieces(side, Kind::Queen);
        let mut score = Pair::default();
        for kind in [Kind::Knight, Kind::Bishop, Kind::Rook, Kind::Queen] {
            for square in Squares(position.pieces(side, kind)) {
                // Pieces that work along one line see through each other.
                let reach = match kind {
                    Kind::Knight => attacks::knight(square),
                    Kind::Bishop => attacks::bishop(square, self.occupied & !diagonal),
                    Kind::Rook => attacks::rook(square, self.occupied & !straight),
                    _ => {
                        attacks::bishop(square, self.occupied)
                            | attacks::rook(square, self.occupied)
                    }
                };
                self.by_any[us] |= reach;
                let (usual, each) = MOBILITY[kind as usize];
                score += each * ((reach & safe).count_ones() as i32 - usual);
                let hits = (reach & zone & !self.by_pawn[them]).count_ones() as i32;
                if hits > 0 {
                    self.attackers[us] += 1;
                    self.pressure[us] += hits.min(4) * KING_THREAT[kind as usize];
                }
                if matches!(kind, Kind::Knight | Kind::Bishop) {
                    self.by_minor[us] |= reach;
                    let here = bit(square);
                    if (3..=5).contains(&height(side, square))
                        && self.by_pawn[us] & here != 0
                        && enemy_pawns & ahead(side, beside(here)) == 0
                    {
                        score += OUTPOST;
                    }
                } else if kind == Kind::Rook {
                    let line = files(bit(square));
                    if own_pawns & line == 0 {
                        score += if enemy_pawns & line == 0 {
                            ROOK_OPEN
                        } else {
                            ROOK_HALF_OPEN
                        };
                    }
                }
            }
        }
        if position.pieces(side, Kind::Bishop).count_ones() > 1 {
            score += BISHOP_PAIR;
        }
        self.by_any[us] |= self.by_pawn[us] | attacks::king(position.king(side));
        score
    }

    /// Needs the attack maps of both sides.
    fn threats(&self, side: Side) -> Pair {
        let position = self.position;
        let (us, them) = (side_index(side), side_index(opponent(side)));
        let enemy = position.side_pieces(opponent(side));
        let pawns = position.pieces(opponent(side), Kind::Pawn);
        let king = position.pieces(opponent(side), Kind::King);
        let heavy = position.pieces(opponent(side), Kind::Rook)
            | position.pieces(opponent(side), Kind::Queen);
        let count = |squares: Bitboard| squares.count_ones() as i32;
        let mut score = PAWN_THREAT * count(self.by_pawn[us] & enemy & !pawns & !king);
        score += MINOR_THREAT * count(self.by_minor[us] & heavy);
        score += LOOSE * count(self.by_any[us] & enemy & !king & !self.by_any[them]);
        score
    }

    fn king_safety(&self, side: Side) -> i32 {
        let position = self.position;
        let them = side_index(opponent(side));
        let king = position.king(side);
        let own = position.pieces(side, Kind::Pawn);
        let enemy = position.pieces(opponent(side), Kind::Pawn);
        let mut score = 0;
        let here = bit(king);
        let first = push(side, widened(here));
        let second = push(side, first);
        for file in [here, (here & !FILE_A) >> 1, (here & !(FILE_A << 7)) << 1] {
            if file == 0 {
                continue;
            }
            let line = files(file);
            if own & line & first == 0 {
                score += if own & line & second != 0 {
                    FAR_SHIELD
                } else {
                    NO_SHIELD
                };
            }
            if (own | enemy) & line == 0 {
                score += OPEN_KING_FILE;
            }
        }
        // One lone attacker is no attack.
        if self.attackers[them] > 1 {
            let pressure = self.pressure[them] * self.attackers[them];
            let pressure = pressure.min(360);
            score -= pressure * pressure / 400 + pressure / 8;
        }
        score
    }

    fn passed_pawns(&self, side: Side, passed: Bitboard) -> Pair {
        let position = self.position;
        let (own_king, enemy_king) = (position.king(side), position.king(opponent(side)));
        let mut score = Pair::default();
        for square in Squares(passed & position.pieces(side, Kind::Pawn)) {
            let height = height(side, square) as i32;
            let Some(front) = Squares(push(side, bit(square))).next() else {
                continue;
            };
            let weight = (height - 1).max(0);
            score.eg += weight * (3 * distance(enemy_king, front) - 2 * distance(own_king, front));
            if self.occupied & bit(front) != 0 {
                score -= p(3, 6) * weight;
            } else if self.by_any[side_index(opponent(side))] & ahead(side, bit(square)) == 0 {
                score += p(4, 9) * weight;
            }
        }
        score
    }
}

/// `placed` is the sum of [`placed`] over the board and `phase` that of
/// [`PHASE`]; the search keeps both up to date move by move.
/// Seen from the side to move.
pub(crate) fn evaluate(position: &Position, placed: Pair, phase: i32, pawns: &Pawns) -> i32 {
    let mut survey = Survey {
        position,
        occupied: position.occupied(),
        by_pawn: SIDES.map(|side| pawn_attacks(side, position.pieces(side, Kind::Pawn))),
        by_minor: [0; 2],
        by_any: [0; 2],
        pressure: [0; 2],
        attackers: [0; 2],
    };
    let mut score = placed;
    score += pawns.score;
    score += survey.pieces(Side::White);
    score -= survey.pieces(Side::Black);
    for side in SIDES {
        let mut own = survey.threats(side);
        own += survey.passed_pawns(side, pawns.passed);
        own.mg += survey.king_safety(side);
        match side {
            Side::White => score += own,
            Side::Black => score -= own,
        }
    }
    let phase = phase.min(FULL_PHASE);
    let white = (score.mg * phase + score.eg * (FULL_PHASE - phase)) / FULL_PHASE;
    let white = finish(position, white);
    // Shuffling brings the fifty-move draw closer.
    let white = white * (200 - i32::from(position.halfmove_clock().min(100))) / 200;
    let own = match position.side_to_move() {
        Side::White => white,
        Side::Black => -white,
    };
    (own + TEMPO).clamp(1 - LIMIT, LIMIT - 1)
}

/// Endings: scale down what cannot be won, and show the way to mate against a
/// bare king.
fn finish(position: &Position, white: i32) -> i32 {
    let strong = if white >= 0 { Side::White } else { Side::Black };
    let weak = opponent(strong);
    let count = |side, kind| position.pieces(side, kind).count_ones() as i32;
    let force = |side| {
        [Kind::Knight, Kind::Bishop, Kind::Rook, Kind::Queen]
            .map(|kind| count(side, kind) * VALUE[kind as usize])
            .iter()
            .sum::<i32>()
    };
    let (ours, theirs) = (force(strong), force(weak));
    if count(strong, Kind::Pawn) == 0 {
        let knights_only = ours == count(strong, Kind::Knight) * VALUE[Kind::Knight as usize];
        if ours <= VALUE[Kind::Bishop as usize]
            || knights_only && ours <= 2 * VALUE[Kind::Knight as usize]
        {
            return white / 32;
        }
        if ours - theirs <= VALUE[Kind::Bishop as usize] {
            return white / 6;
        }
    }
    if theirs == 0 && count(weak, Kind::Pawn) == 0 && ours >= VALUE[Kind::Rook as usize] {
        let drive = drive(position, strong);
        return if strong == Side::White {
            white + drive
        } else {
            white - drive
        };
    }
    // One bishop each on different colours: hard to win even two pawns up.
    let bishop = VALUE[Kind::Bishop as usize];
    if ours == bishop && theirs == bishop && count(strong, Kind::Bishop) == 1 {
        let light = 0x55AA_55AA_55AA_55AA;
        let both = position.pieces(strong, Kind::Bishop) | position.pieces(weak, Kind::Bishop);
        if count(weak, Kind::Bishop) == 1 && (both & light).count_ones() == 1 {
            return white / 2;
        }
    }
    white
}

/// Push the bare king to the edge, and to the right corner when only a bishop
/// and knight are left, with the own king close by.
fn drive(position: &Position, strong: Side) -> i32 {
    let bare = position.king(opponent(strong));
    let (file, rank) = (i32::from(bare.index() % 8), i32::from(bare.index() / 8));
    let from_edge = |x: i32| x.min(7 - x);
    let near = 14 - 2 * distance(bare, position.king(strong));
    let bishops = position.pieces(strong, Kind::Bishop);
    let others = position.pieces(strong, Kind::Rook)
        | position.pieces(strong, Kind::Queen)
        | position.pieces(strong, Kind::Pawn);
    let corner = if others == 0 && bishops.count_ones() == 1 {
        // Light corners are a8 and h1, where file and rank add up to 7.
        let light = bishops & 0x55AA_55AA_55AA_55AA != 0;
        let away = if light {
            (file - rank + 7).min(rank - file + 7)
        } else {
            (file + rank).min(14 - file - rank)
        };
        20 * (7 - away)
    } else {
        10 * (6 - from_edge(file) - from_edge(rank))
    };
    200 + corner + 6 * near
}

/// The score from scratch, seen from the side to move.
pub fn evaluate_position(position: &Position) -> i32 {
    let mut sum = Pair::default();
    let mut phase = 0;
    for square in Squares(position.occupied()) {
        if let Some(piece) = position.piece_at(square) {
            sum += placed(piece, square);
            phase += PHASE[piece.kind as usize];
        }
    }
    evaluate(position, sum, phase, &Pawns::new(position))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same position with colours and ranks swapped.
    fn mirrored(position: &Position) -> Position {
        let fen = position.to_fen();
        let fields: Vec<&str> = fen.split(' ').collect();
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
        let board: Vec<String> = fields[0].split('/').rev().map(swap).collect();
        let side = if fields[1] == "w" { "b" } else { "w" };
        let mut rights: Vec<char> = swap(fields[2]).chars().collect();
        rights.sort_unstable();
        let rights: String = rights.into_iter().collect();
        let target = match fields[3].strip_suffix(['3', '6']) {
            Some(file) if fields[3].ends_with('3') => format!("{file}6"),
            Some(file) => format!("{file}3"),
            None => "-".to_owned(),
        };
        let fen = format!(
            "{} {side} {rights} {target} {} {}",
            board.join("/"),
            fields[4],
            fields[5]
        );
        Position::from_fen(&fen).unwrap()
    }

    #[test]
    fn both_colours_are_judged_alike() {
        let mut seed = 9u64;
        for _ in 0..40 {
            let mut position = Position::start();
            for _ in 0..120 {
                let moves = position.legal_moves();
                if moves.is_empty() {
                    break;
                }
                seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
                let _ = position.make(moves[(seed >> 33) as usize % moves.len()]);
                assert_eq!(
                    evaluate_position(&position),
                    evaluate_position(&mirrored(&position)),
                    "{position}"
                );
            }
        }
    }

    #[test]
    fn pawn_terms_are_what_they_say() {
        let pawns = |fen: &str| Pawns::new(&Position::from_fen(fen).unwrap());
        let square = |name: &str| bit(name.parse().unwrap());
        let passed = pawns("4k3/8/8/p2P4/8/8/1p6/4K3 w - - 0 1").passed;
        assert_eq!(passed, square("a5") | square("d5") | square("b2"));
        // A pawn beside its path, or a second own pawn in front, stops it.
        let none = pawns("4k3/2p5/8/3P4/8/8/8/4K3 w - - 0 1").passed;
        assert_eq!(none, 0);
        let front = pawns("4k3/8/8/3P4/3P4/8/8/4K3 w - - 0 1").passed;
        assert_eq!(front, square("d5"));
    }

    /// Each pair has the same pieces on squares of the same worth, so only how
    /// they work together tells them apart.
    #[test]
    fn pieces_working_together_count_the_right_way() {
        let score = |fen: &str| evaluate_position(&Position::from_fen(fen).unwrap());
        for (better, worse, what) in [
            (
                "6k1/5ppp/8/6NQ/r6r/3B4/P6P/R3K2R w - - 0 1",
                "1k6/ppp5/8/6NQ/r6r/3B4/P6P/R3K2R w - - 0 1",
                "two pieces at the king",
            ),
            (
                "4k3/8/8/3n4/4P3/8/8/4K2R w - - 0 1",
                "4k3/8/8/4n3/4P3/8/8/4K2R w - - 0 1",
                "a pawn attacking a knight",
            ),
            (
                "6k1/8/1P6/8/8/8/8/4K2R w - - 0 1",
                "1k6/8/1P6/8/8/8/8/4K2R w - - 0 1",
                "a king far from a passed pawn",
            ),
            (
                "4k3/8/8/8/8/2P5/1P6/R3K3 w - - 0 1",
                "4k3/8/8/8/8/2P5/1P6/R3K3 w - - 80 90",
                "few quiet moves so far",
            ),
        ] {
            let (better, worse) = (score(better), score(worse));
            assert!(better > worse + 5, "{what}: {better} and {worse}");
        }
    }

    #[test]
    fn a_bare_king_is_driven_to_the_right_corner() {
        let score = |fen: &str| evaluate_position(&Position::from_fen(fen).unwrap());
        // The bishop is on dark squares, so a1 is right and a8 is wrong.
        let right = score("8/8/8/8/8/2K5/3BN3/k7 w - - 0 1");
        let wrong = score("k7/8/2K5/8/8/8/3BN3/8 w - - 0 1");
        assert!(right > wrong + 50, "{right} {wrong}");
    }
}
