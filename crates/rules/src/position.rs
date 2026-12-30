//! Board state, make and unmake.
use std::fmt;

use tk_protocol::{Move, Promotion, Side, Square};

use crate::{
    bitboard::{at, bishop, bit, file, ix, rank, rook, Bitboard, Squares, KING, KNIGHT, PAWN},
    opponent,
    zobrist::{side_index, KEYS},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl From<Promotion> for Kind {
    fn from(p: Promotion) -> Self {
        match p {
            Promotion::Queen => Self::Queen,
            Promotion::Rook => Self::Rook,
            Promotion::Bishop => Self::Bishop,
            Promotion::Knight => Self::Knight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub side: Side,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wing {
    King,
    Queen,
}

pub(crate) const fn right(side: Side, wing: Wing) -> u8 {
    match (side, wing) {
        (Side::White, Wing::King) => 1,
        (Side::White, Wing::Queen) => 2,
        (Side::Black, Wing::King) => 4,
        (Side::Black, Wing::Queen) => 8,
    }
}

/// Rights that survive a move from or to this square.
fn rights_kept(square: Square) -> u8 {
    match square.index() {
        0 => !2,
        4 => !3,
        7 => !1,
        56 => !8,
        60 => !12,
        63 => !4,
        _ => !0,
    }
}

/// Rook (from, to) for a king that lands on `king_to` by castling.
fn castling_rook(king_to: Square) -> (Square, Square) {
    let base = u32::from(rank(king_to)) * 8;
    if file(king_to) == 6 {
        (at(base + 7), at(base + 5))
    } else {
        (at(base), at(base + 3))
    }
}

/// The move is not legal in this position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IllegalMove;

impl fmt::Display for IllegalMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("illegal move")
    }
}

impl std::error::Error for IllegalMove {}

/// Everything [`Position::unmake`] needs. Use each value once, newest first.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct Undo {
    mv: Move,
    captured: Option<(Square, Piece)>,
    castling: u8,
    en_passant: Option<Square>,
    en_passant_live: bool,
    halfmove: u16,
    fullmove: u32,
    key: u64,
}

impl Undo {
    pub fn captured(&self) -> Option<Piece> {
        self.captured.map(|(_, piece)| piece)
    }
}

/// Everything [`Position::unpass`] needs.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct Pass {
    en_passant: Option<Square>,
    en_passant_live: bool,
    halfmove: u16,
    fullmove: u32,
    key: u64,
}

/// Exact identity for repetition (Article 9.2.3): placement, side to move,
/// castling rights, and an en passant capture only when it is legal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RepetitionKey {
    kinds: [Bitboard; 6],
    white: Bitboard,
    side: Side,
    castling: u8,
    en_passant: Option<Square>,
}

/// A position that passed FEN validation or was reached from one by legal moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub(crate) kinds: [Bitboard; 6],
    pub(crate) sides: [Bitboard; 2],
    pub(crate) board: [Option<Piece>; 64],
    pub(crate) side: Side,
    pub(crate) castling: u8,
    /// FEN field four: set after every double step, capturable or not.
    pub(crate) en_passant: Option<Square>,
    /// True only if capturing on `en_passant` is a legal move now.
    pub(crate) en_passant_live: bool,
    pub(crate) halfmove: u16,
    pub(crate) fullmove: u32,
    pub(crate) key: u64,
}

impl Position {
    pub(crate) fn empty() -> Self {
        Self {
            kinds: [0; 6],
            sides: [0; 2],
            board: [None; 64],
            side: Side::White,
            castling: 0,
            en_passant: None,
            en_passant_live: false,
            halfmove: 0,
            fullmove: 1,
            key: 0,
        }
    }

    pub fn start() -> Self {
        Self::from_fen(tk_protocol::START_FEN).expect("the start FEN is valid")
    }

    pub fn side_to_move(&self) -> Side {
        self.side
    }

    pub fn piece_at(&self, square: Square) -> Option<Piece> {
        self.board[ix(square)]
    }

    pub fn occupied(&self) -> Bitboard {
        self.sides[0] | self.sides[1]
    }

    pub fn pieces(&self, side: Side, kind: Kind) -> Bitboard {
        self.kinds[kind as usize] & self.sides[side_index(side)]
    }

    pub fn side_pieces(&self, side: Side) -> Bitboard {
        self.sides[side_index(side)]
    }

    pub fn king(&self, side: Side) -> Square {
        at(self.pieces(side, Kind::King).trailing_zeros())
    }

    /// The right only: castling may still be impossible right now.
    pub fn castling_right(&self, side: Side, wing: Wing) -> bool {
        self.castling & right(side, wing) != 0
    }

    /// The square behind a pawn that has just made a double step.
    pub fn en_passant_target(&self) -> Option<Square> {
        self.en_passant
    }

    /// Same as [`Self::en_passant_target`], but only if the capture is legal.
    pub fn legal_en_passant(&self) -> Option<Square> {
        self.en_passant.filter(|_| self.en_passant_live)
    }

    pub fn halfmove_clock(&self) -> u16 {
        self.halfmove
    }

    pub fn fullmove_number(&self) -> u32 {
        self.fullmove
    }

    /// Incremental Zobrist key over the same facts as [`RepetitionKey`].
    pub fn key(&self) -> u64 {
        self.key
    }

    pub fn repetition_key(&self) -> RepetitionKey {
        RepetitionKey {
            kinds: self.kinds,
            white: self.sides[0],
            side: self.side,
            castling: self.castling,
            en_passant: self.legal_en_passant(),
        }
    }

    /// The Zobrist key from scratch. Always equal to [`Self::key`].
    pub fn computed_key(&self) -> u64 {
        let mut key = KEYS.castling[self.castling as usize];
        for square in Squares(self.occupied()) {
            let piece = self.board[ix(square)].expect("occupied square");
            key ^= KEYS.piece[side_index(piece.side)][piece.kind as usize][ix(square)];
        }
        if let Some(square) = self.legal_en_passant() {
            key ^= KEYS.en_passant[file(square) as usize];
        }
        if self.side == Side::Black {
            key ^= KEYS.black_to_move;
        }
        key
    }

    pub(crate) fn put(&mut self, square: Square, piece: Piece) {
        debug_assert!(self.board[ix(square)].is_none());
        self.board[ix(square)] = Some(piece);
        self.kinds[piece.kind as usize] |= bit(square);
        self.sides[side_index(piece.side)] |= bit(square);
        self.key ^= KEYS.piece[side_index(piece.side)][piece.kind as usize][ix(square)];
    }

    fn take(&mut self, square: Square) -> Option<Piece> {
        let piece = self.board[ix(square)].take()?;
        self.kinds[piece.kind as usize] ^= bit(square);
        self.sides[side_index(piece.side)] ^= bit(square);
        self.key ^= KEYS.piece[side_index(piece.side)][piece.kind as usize][ix(square)];
        Some(piece)
    }

    /// Pieces of both sides that attack `square` when `occupied` blocks lines.
    pub fn attackers(&self, square: Square, occupied: Bitboard) -> Bitboard {
        let s = ix(square);
        let k = &self.kinds;
        let queens = k[Kind::Queen as usize];
        (KNIGHT[s] & k[Kind::Knight as usize])
            | (KING[s] & k[Kind::King as usize])
            | (PAWN[1][s] & k[Kind::Pawn as usize] & self.sides[0])
            | (PAWN[0][s] & k[Kind::Pawn as usize] & self.sides[1])
            | (rook(square, occupied) & (k[Kind::Rook as usize] | queens))
            | (bishop(square, occupied) & (k[Kind::Bishop as usize] | queens))
    }

    /// Whether `by` attacks `square` (a pinned piece still attacks, Article 3.1.2).
    pub fn is_attacked(&self, square: Square, by: Side) -> bool {
        self.attackers(square, self.occupied()) & self.side_pieces(by) != 0
    }

    /// Pieces giving check to the side to move.
    pub fn checkers(&self) -> Bitboard {
        self.attackers(self.king(self.side), self.occupied())
            & self.side_pieces(opponent(self.side))
    }

    pub fn in_check(&self) -> bool {
        self.checkers() != 0
    }

    /// Recomputes `en_passant_live`; call when `en_passant` or the board is new.
    pub(crate) fn refresh_en_passant(&mut self) {
        self.en_passant_live = self.en_passant.is_some_and(|target| {
            let behind = PAWN[side_index(opponent(self.side))][ix(target)];
            Squares(behind & self.pieces(self.side, Kind::Pawn))
                .any(|from| self.en_passant_is_legal(from, target))
        });
    }

    /// Plays the capture on paper, so it sees both pawns leaving the rank.
    pub(crate) fn en_passant_is_legal(&self, from: Square, target: Square) -> bool {
        let victim = bit(at(u32::from(target.index() ^ 8)));
        let occupied = (self.occupied() & !bit(from) & !victim) | bit(target);
        self.attackers(self.king(self.side), occupied)
            & self.side_pieces(opponent(self.side))
            & !victim
            == 0
    }

    /// Checks legality, then plays the move.
    pub fn play(&mut self, mv: Move) -> Result<Undo, IllegalMove> {
        if !self.is_legal(mv) {
            return Err(IllegalMove);
        }
        Ok(self.make(mv))
    }

    /// Plays a move taken from [`Position::legal_moves`] of this exact position.
    ///
    /// No legality check: any other move leaves a meaningless position or panics.
    /// Use [`Position::play`] for a move that came from outside.
    pub fn make(&mut self, mv: Move) -> Undo {
        let piece = self.board[ix(mv.from)].expect("a generated move starts on a piece");
        let mut undo = Undo {
            mv,
            captured: None,
            castling: self.castling,
            en_passant: self.en_passant,
            en_passant_live: self.en_passant_live,
            halfmove: self.halfmove,
            fullmove: self.fullmove,
            key: self.key,
        };
        self.key ^= KEYS.castling[self.castling as usize] ^ KEYS.black_to_move;
        if self.en_passant_live {
            self.key ^= KEYS.en_passant[file(mv_target(self.en_passant)) as usize];
        }

        let is_pawn = piece.kind == Kind::Pawn;
        let victim = if is_pawn && self.en_passant == Some(mv.to) && file(mv.from) != file(mv.to) {
            at(u32::from(mv.to.index() ^ 8))
        } else {
            mv.to
        };
        undo.captured = self.take(victim).map(|p| (victim, p));
        self.take(mv.from);
        self.put(
            mv.to,
            Piece {
                side: piece.side,
                kind: mv.promotion.map_or(piece.kind, Kind::from),
            },
        );
        if is_castling(piece.kind, mv) {
            let (from, to) = castling_rook(mv.to);
            let rook = self.take(from).expect("castling right implies a rook");
            self.put(to, rook);
        }

        self.castling &= rights_kept(mv.from) & rights_kept(mv.to);
        self.halfmove = if is_pawn || undo.captured.is_some() {
            0
        } else {
            self.halfmove.saturating_add(1)
        };
        if self.side == Side::Black {
            self.fullmove = self.fullmove.saturating_add(1);
        }
        self.side = opponent(self.side);
        self.en_passant = (is_pawn && mv.from.index().abs_diff(mv.to.index()) == 16)
            .then(|| at(u32::from(mv.from.index() + mv.to.index()) / 2));
        self.refresh_en_passant();

        self.key ^= KEYS.castling[self.castling as usize];
        if self.en_passant_live {
            self.key ^= KEYS.en_passant[file(mv.to) as usize];
        }
        undo
    }

    /// Gives the turn away without moving. Not a chess move: a search uses it to
    /// ask what the other side threatens. The fifty-move count restarts, so no
    /// repetition can be found across it.
    ///
    /// Must not be called in check, because the king could then be captured.
    pub fn pass(&mut self) -> Pass {
        debug_assert!(!self.in_check());
        let undo = Pass {
            en_passant: self.en_passant,
            en_passant_live: self.en_passant_live,
            halfmove: self.halfmove,
            fullmove: self.fullmove,
            key: self.key,
        };
        self.key ^= KEYS.black_to_move;
        if self.en_passant_live {
            self.key ^= KEYS.en_passant[file(mv_target(self.en_passant)) as usize];
        }
        self.en_passant = None;
        self.en_passant_live = false;
        self.halfmove = 0;
        if self.side == Side::Black {
            self.fullmove = self.fullmove.saturating_add(1);
        }
        self.side = opponent(self.side);
        undo
    }

    /// Reverts the latest [`Position::pass`].
    pub fn unpass(&mut self, undo: Pass) {
        self.side = opponent(self.side);
        self.en_passant = undo.en_passant;
        self.en_passant_live = undo.en_passant_live;
        self.halfmove = undo.halfmove;
        self.fullmove = undo.fullmove;
        self.key = undo.key;
    }

    /// Reverts the latest [`Position::make`] or [`Position::play`].
    pub fn unmake(&mut self, undo: Undo) {
        let mv = undo.mv;
        self.side = opponent(self.side);
        let mut piece = self.take(mv.to).expect("the moved piece");
        if mv.promotion.is_some() {
            piece.kind = Kind::Pawn;
        }
        self.put(mv.from, piece);
        if is_castling(piece.kind, mv) {
            let (from, to) = castling_rook(mv.to);
            let rook = self.take(to).expect("the castled rook");
            self.put(from, rook);
        }
        if let Some((square, captured)) = undo.captured {
            self.put(square, captured);
        }
        self.castling = undo.castling;
        self.en_passant = undo.en_passant;
        self.en_passant_live = undo.en_passant_live;
        self.halfmove = undo.halfmove;
        self.fullmove = undo.fullmove;
        self.key = undo.key;
    }
}

fn mv_target(en_passant: Option<Square>) -> Square {
    en_passant.expect("a live en passant has a target")
}

pub(crate) fn is_castling(kind: Kind, mv: Move) -> bool {
    kind == Kind::King && file(mv.from).abs_diff(file(mv.to)) == 2
}
