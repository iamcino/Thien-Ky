//! Standard Algebraic Notation, English letters.
use std::fmt;

use tk_protocol::{Move, Promotion, Side, Square};

use crate::{
    bitboard::{at, bit, file, rank},
    position::{is_castling, Kind, Position},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SanError {
    /// Not a SAN move at all.
    Syntax,
    /// Reads as SAN, but no legal move fits it.
    NoSuchMove,
    /// More than one legal move fits.
    Ambiguous,
    /// The move exists, but SAN writes it differently.
    NotCanonical,
}

impl fmt::Display for SanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "not a SAN move",
            Self::NoSuchMove => "no legal move matches",
            Self::Ambiguous => "more than one legal move matches",
            Self::NotCanonical => "not the standard way to write this move",
        })
    }
}

impl std::error::Error for SanError {}

fn piece_letter(kind: Kind) -> Option<char> {
    match kind {
        Kind::Pawn => None,
        Kind::Knight => Some('N'),
        Kind::Bishop => Some('B'),
        Kind::Rook => Some('R'),
        Kind::Queen => Some('Q'),
        Kind::King => Some('K'),
    }
}

/// What the text says, before looking at the board.
struct Pattern {
    kind: Kind,
    from_file: Option<u8>,
    from_rank: Option<u8>,
    capture: bool,
    to: Square,
    promotion: Option<Promotion>,
}

fn read(text: &str) -> Option<Pattern> {
    let mut rest = text.as_bytes();
    let kind = match rest.first()? {
        b'N' => Kind::Knight,
        b'B' => Kind::Bishop,
        b'R' => Kind::Rook,
        b'Q' => Kind::Queen,
        b'K' => Kind::King,
        _ => Kind::Pawn,
    };
    if kind != Kind::Pawn {
        rest = &rest[1..];
    }
    let mut promotion = None;
    if let [head @ .., b'=', p] = rest {
        promotion = Some(match p {
            b'Q' => Promotion::Queen,
            b'R' => Promotion::Rook,
            b'B' => Promotion::Bishop,
            b'N' => Promotion::Knight,
            _ => return None,
        });
        rest = head;
    }
    let [head @ .., f @ b'a'..=b'h', r @ b'1'..=b'8'] = rest else {
        return None;
    };
    let to = Square::new(f - b'a', r - b'1')?;
    let (head, capture) = match head {
        [head @ .., b'x'] => (head, true),
        _ => (head, false),
    };
    let (from_file, from_rank) = match head {
        [] => (None, None),
        [f @ b'a'..=b'h'] => (Some(f - b'a'), None),
        [r @ b'1'..=b'8'] => (None, Some(r - b'1')),
        [f @ b'a'..=b'h', r @ b'1'..=b'8'] => (Some(f - b'a'), Some(r - b'1')),
        _ => return None,
    };
    Some(Pattern {
        kind,
        from_file,
        from_rank,
        capture,
        to,
        promotion,
    })
}

impl Position {
    /// SAN with the check or mate mark, or `None` if the move is illegal.
    pub fn san(&self, mv: Move) -> Option<String> {
        let legal = self.legal_moves();
        if !legal.contains(&mv) {
            return None;
        }
        let kind = self.piece_at(mv.from)?.kind;
        let mut out = String::new();
        if is_castling(kind, mv) {
            out.push_str(if file(mv.to) == 6 { "O-O" } else { "O-O-O" });
        } else {
            let capture = self.is_capture(mv);
            if let Some(letter) = piece_letter(kind) {
                out.push(letter);
                // Only pieces that can legally get there count (PGN 8.2.3.4).
                let rivals = legal
                    .iter()
                    .filter(|m| {
                        m.to == mv.to
                            && m.from != mv.from
                            && self.piece_at(m.from).is_some_and(|p| p.kind == kind)
                    })
                    .map(|m| m.from);
                let (mut any, mut same_file, mut same_rank) = (false, false, false);
                for from in rivals {
                    any = true;
                    same_file |= file(from) == file(mv.from);
                    same_rank |= rank(from) == rank(mv.from);
                }
                let origin = mv.from.to_string();
                if any && (!same_file || same_rank) {
                    out.push_str(&origin[..1]);
                }
                if same_file {
                    out.push_str(&origin[1..]);
                }
            } else if capture {
                out.push_str(&mv.from.to_string()[..1]);
            }
            if capture {
                out.push('x');
            }
            out.push_str(&mv.to.to_string());
            if let Some(letter) = mv.promotion.and_then(|p| piece_letter(p.into())) {
                out.push('=');
                out.push(letter);
            }
        }
        let mut after = self.clone();
        let _ = after.make(mv);
        if after.in_check() {
            out.push(if after.has_legal_move() { '+' } else { '#' });
        }
        Some(out)
    }

    /// Accepts exactly what [`Position::san`] writes.
    pub fn parse_san(&self, text: &str) -> Result<Move, SanError> {
        let mv = self.parse_san_loose(text)?;
        if self.san(mv).as_deref() == Some(text) {
            Ok(mv)
        } else {
            Err(SanError::NotCanonical)
        }
    }

    /// For files written by other programs. Also accepts a missing `+` or `#`,
    /// `+` in place of `#`, extra origin squares, and zeros in castling.
    /// A mark that claims a check or mate that is not there is still an error.
    pub fn parse_san_loose(&self, text: &str) -> Result<Move, SanError> {
        let (body, mark) = match text.as_bytes().last() {
            Some(b'+') => (&text[..text.len() - 1], 1),
            Some(b'#') => (&text[..text.len() - 1], 2),
            _ => (text, 0),
        };
        let legal = self.legal_moves();
        let mv = match body {
            "O-O" | "0-0" => self.castling_to(6).filter(|m| legal.contains(m)),
            "O-O-O" | "0-0-0" => self.castling_to(2).filter(|m| legal.contains(m)),
            _ => {
                let p = read(body).ok_or(SanError::Syntax)?;
                let mut fits = legal.iter().copied().filter(|&m| {
                    m.to == p.to
                        && m.promotion == p.promotion
                        && self.piece_at(m.from).is_some_and(|x| x.kind == p.kind)
                        && !is_castling(p.kind, m)
                        && p.from_file.is_none_or(|f| f == file(m.from))
                        && p.from_rank.is_none_or(|r| r == rank(m.from))
                        && p.capture == self.is_capture(m)
                        // A pawn capture always names its file.
                        && (p.kind != Kind::Pawn || !p.capture || p.from_file.is_some())
                });
                let first = fits.next();
                if fits.next().is_some() {
                    return Err(SanError::Ambiguous);
                }
                first
            }
        }
        .ok_or(SanError::NoSuchMove)?;
        if mark > 0 {
            let mut after = self.clone();
            let _ = after.make(mv);
            if !after.in_check() || (mark == 2 && after.has_legal_move()) {
                return Err(SanError::NoSuchMove);
            }
        }
        Ok(mv)
    }

    fn castling_to(&self, to_file: u32) -> Option<Move> {
        let home = match self.side {
            Side::White => 0,
            Side::Black => 56,
        };
        let from = self.king(self.side);
        (from == at(home + 4)).then(|| Move {
            from,
            to: at(home + to_file),
            promotion: None,
        })
    }

    /// For a legal move of this position.
    pub(crate) fn is_capture(&self, mv: Move) -> bool {
        self.occupied() & bit(mv.to) != 0
            || (self.en_passant == Some(mv.to)
                && file(mv.from) != file(mv.to)
                && self.piece_at(mv.from).is_some_and(|p| p.kind == Kind::Pawn))
    }
}
