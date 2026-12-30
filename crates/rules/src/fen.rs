//! Strict six-field FEN.
use std::fmt;

use tk_protocol::{Side, Square};

use crate::{
    bitboard::{at, bit, rank},
    opponent,
    position::{right, Kind, Piece, Position, Wing},
    zobrist::side_index,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenError {
    /// Not exactly six fields separated by single spaces.
    Fields,
    /// Bad character, rank count, rank length or two digits in a row.
    Placement,
    SideToMove,
    /// Bad character, repeated letter or letters out of KQkq order.
    CastlingSyntax,
    EnPassantSyntax,
    /// Not a plain decimal number, or out of range.
    Counter,
    /// Not exactly one king for each side.
    Kings,
    /// A pawn on the first or last rank.
    PawnRank,
    /// More pieces than a side can own, counting promotions.
    TooManyPieces,
    /// A castling right without its king and rook at home.
    CastlingPlacement,
    /// No double step can have produced this target square.
    EnPassantPlacement,
    /// The side that just moved left its king in check.
    OpponentInCheck,
    /// More than two pieces give check.
    TooManyCheckers,
}

impl fmt::Display for FenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Fields => "FEN needs six fields separated by single spaces",
            Self::Placement => "invalid piece placement",
            Self::SideToMove => "side to move must be w or b",
            Self::CastlingSyntax => "invalid castling field",
            Self::EnPassantSyntax => "invalid en passant field",
            Self::Counter => "invalid move counter",
            Self::Kings => "each side needs exactly one king",
            Self::PawnRank => "pawn on the first or last rank",
            Self::TooManyPieces => "a side has more pieces than possible",
            Self::CastlingPlacement => "castling right without king and rook at home",
            Self::EnPassantPlacement => "impossible en passant square",
            Self::OpponentInCheck => "the side not to move is in check",
            Self::TooManyCheckers => "more than two checking pieces",
        })
    }
}

impl std::error::Error for FenError {}

const LETTERS: [(char, Kind); 6] = [
    ('p', Kind::Pawn),
    ('n', Kind::Knight),
    ('b', Kind::Bishop),
    ('r', Kind::Rook),
    ('q', Kind::Queen),
    ('k', Kind::King),
];

const RIGHTS: [(char, Side, Wing); 4] = [
    ('K', Side::White, Wing::King),
    ('Q', Side::White, Wing::Queen),
    ('k', Side::Black, Wing::King),
    ('q', Side::Black, Wing::Queen),
];

fn letter(piece: Piece) -> char {
    let lower = LETTERS[piece.kind as usize].0;
    match piece.side {
        Side::White => lower.to_ascii_uppercase(),
        Side::Black => lower,
    }
}

/// Digits only, no sign and no leading zero.
fn counter<T: std::str::FromStr>(text: &str) -> Result<T, FenError> {
    let plain = text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    if !plain {
        return Err(FenError::Counter);
    }
    text.parse().map_err(|_| FenError::Counter)
}

impl Position {
    /// Parses and validates. The checks reject syntax errors and positions that
    /// break the rules directly; they do not prove a position reachable.
    pub fn from_fen(fen: &str) -> Result<Self, FenError> {
        let fields: Vec<&str> = fen.split(' ').collect();
        let [placement, side, castling, en_passant, halfmove, fullmove] = fields[..] else {
            return Err(FenError::Fields);
        };
        let mut p = Self::empty();
        p.read_placement(placement)?;
        p.side = match side {
            "w" => Side::White,
            "b" => Side::Black,
            _ => return Err(FenError::SideToMove),
        };
        p.read_castling(castling)?;
        p.en_passant = match en_passant {
            "-" => None,
            text => Some(
                text.parse::<Square>()
                    .map_err(|_| FenError::EnPassantSyntax)?,
            ),
        };
        p.halfmove = counter(halfmove)?;
        p.fullmove = counter(fullmove)?;
        if p.fullmove == 0 {
            return Err(FenError::Counter);
        }
        p.validate()?;
        p.refresh_en_passant();
        p.key = p.computed_key();
        Ok(p)
    }

    fn read_placement(&mut self, text: &str) -> Result<(), FenError> {
        let ranks: Vec<&str> = text.split('/').collect();
        if ranks.len() != 8 {
            return Err(FenError::Placement);
        }
        for (row, text) in ranks.into_iter().enumerate() {
            let mut file = 0;
            let mut after_digit = false;
            for c in text.chars() {
                if let Some(gap) = c.to_digit(10) {
                    if after_digit || !(1..=8).contains(&gap) {
                        return Err(FenError::Placement);
                    }
                    file += gap;
                    after_digit = true;
                } else {
                    let kind = LETTERS
                        .iter()
                        .find(|(l, _)| *l == c.to_ascii_lowercase())
                        .ok_or(FenError::Placement)?
                        .1;
                    if file > 7 {
                        return Err(FenError::Placement);
                    }
                    let side = if c.is_ascii_uppercase() {
                        Side::White
                    } else {
                        Side::Black
                    };
                    self.put(at((7 - row as u32) * 8 + file), Piece { side, kind });
                    file += 1;
                    after_digit = false;
                }
            }
            if file != 8 {
                return Err(FenError::Placement);
            }
        }
        Ok(())
    }

    fn read_castling(&mut self, text: &str) -> Result<(), FenError> {
        if text == "-" {
            return Ok(());
        }
        let mut left = RIGHTS.iter();
        for c in text.chars() {
            // Searching only what is left enforces order and no repeats.
            let (_, side, wing) = left
                .find(|(l, ..)| *l == c)
                .ok_or(FenError::CastlingSyntax)?;
            self.castling |= right(*side, *wing);
        }
        if self.castling == 0 {
            return Err(FenError::CastlingSyntax);
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), FenError> {
        const EDGE_RANKS: u64 = 0xFF00_0000_0000_00FF;
        for side in [Side::White, Side::Black] {
            let count = |kind| self.pieces(side, kind).count_ones();
            if count(Kind::King) != 1 {
                return Err(FenError::Kings);
            }
            if self.pieces(side, Kind::Pawn) & EDGE_RANKS != 0 {
                return Err(FenError::PawnRank);
            }
            let promoted = count(Kind::Knight).saturating_sub(2)
                + count(Kind::Bishop).saturating_sub(2)
                + count(Kind::Rook).saturating_sub(2)
                + count(Kind::Queen).saturating_sub(1);
            if count(Kind::Pawn) + promoted > 8 {
                return Err(FenError::TooManyPieces);
            }
        }
        for (_, side, wing) in RIGHTS {
            let home = match side {
                Side::White => 0,
                Side::Black => 56,
            };
            let rook = match wing {
                Wing::King => home + 7,
                Wing::Queen => home,
            };
            if self.castling_right(side, wing)
                && (self.pieces(side, Kind::King) != 1 << (home + 4)
                    || self.pieces(side, Kind::Rook) & (1 << rook) == 0)
            {
                return Err(FenError::CastlingPlacement);
            }
        }
        let us = self.side;
        if self.is_attacked(self.king(opponent(us)), us) {
            return Err(FenError::OpponentInCheck);
        }
        if self.checkers().count_ones() > 2 {
            return Err(FenError::TooManyCheckers);
        }
        self.validate_en_passant()
    }

    fn validate_en_passant(&self) -> Result<(), FenError> {
        let Some(target) = self.en_passant else {
            return Ok(());
        };
        let them = opponent(self.side);
        // Black to move means White stepped over rank 3, and the reverse.
        let (target_rank, pawn, origin) = match self.side {
            Side::Black => (2, bit(target) << 8, bit(target) >> 8),
            Side::White => (5, bit(target) >> 8, bit(target) << 8),
        };
        if rank(target) != target_rank
            || self.halfmove != 0
            || self.occupied() & (bit(target) | origin) != 0
            || self.pieces(them, Kind::Pawn) & pawn == 0
        {
            return Err(FenError::EnPassantPlacement);
        }
        // Take the double step back: our king cannot have been in check then.
        let before = (self.occupied() & !pawn) | origin;
        let king = self.king(self.side);
        let mut checkers = self.attackers(king, before) & self.sides[side_index(them)] & !pawn;
        checkers |= crate::bitboard::PAWN[side_index(self.side)][king.index() as usize] & origin;
        if checkers != 0 {
            return Err(FenError::EnPassantPlacement);
        }
        Ok(())
    }

    /// Canonical FEN. The en passant field is set after every double step, as
    /// the PGN standard (section 16.1.3.4) defines it.
    pub fn to_fen(&self) -> String {
        let mut out = String::with_capacity(90);
        for r in (0..8).rev() {
            let mut gap = 0;
            for f in 0..8 {
                match self.board[(r * 8 + f) as usize] {
                    None => gap += 1,
                    Some(piece) => {
                        if gap > 0 {
                            out.push(char::from(b'0' + gap));
                            gap = 0;
                        }
                        out.push(letter(piece));
                    }
                }
            }
            if gap > 0 {
                out.push(char::from(b'0' + gap));
            }
            if r > 0 {
                out.push('/');
            }
        }
        out.push_str(match self.side {
            Side::White => " w ",
            Side::Black => " b ",
        });
        if self.castling == 0 {
            out.push('-');
        }
        for (c, side, wing) in RIGHTS {
            if self.castling_right(side, wing) {
                out.push(c);
            }
        }
        let target = self
            .en_passant
            .map_or_else(|| "-".to_owned(), |s| s.to_string());
        out.push_str(&format!(" {target} {} {}", self.halfmove, self.fullmove));
        out
    }
}

impl std::str::FromStr for Position {
    type Err = FenError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_fen(s)
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_fen())
    }
}
