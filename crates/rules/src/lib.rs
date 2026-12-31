//! Standard chess rules for Thiên Kỳ. Pure: no UI, Host, engine or clock source.
//!
//! * [`Position`]: strict six-field FEN, legal moves, make/unmake, Zobrist key.
//! * [`Game`]: history, repetition, claims and every way a game can end.
//! * [`GameClock`]: clock arithmetic only. The Host supplies elapsed time.
//! * [`pgn`]: main line PGN import/export.
//!
//! Rules follow the FIDE Laws of Chess in force from 1 January 2023
//! (<https://handbook.fide.com/chapter/e012023>). Article numbers in comments
//! refer to that text. Chess960 is out of scope.
pub mod attacks;
mod bitboard;
mod clock;
mod dead;
mod fen;
mod game;
mod movegen;
pub mod pgn;
mod position;
mod san;
mod zobrist;

pub use bitboard::Bitboard;
pub use clock::GameClock;
pub use fen::FenError;
pub use game::{Applied, ClaimDecision, Game, GameRecord, RecordError, RuleError};
pub use movegen::MoveList;
pub use position::{IllegalMove, Kind, Pass, Piece, Position, RepetitionKey, Undo, Wing};
pub use san::SanError;

use tk_protocol::Side;

/// The other player.
pub const fn opponent(side: Side) -> Side {
    match side {
        Side::White => Side::Black,
        Side::Black => Side::White,
    }
}
