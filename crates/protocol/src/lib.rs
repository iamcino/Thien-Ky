//! Product boundary. Coordinates are syntactically validated; rules are not.
use std::{fmt, str::FromStr};

pub const PROTOCOL_VERSION: u32 = 0;
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    White,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Square(u8);

impl Square {
    pub fn new(file: u8, rank: u8) -> Option<Self> {
        (file < 8 && rank < 8).then(|| Self(rank * 8 + file))
    }

    pub fn index(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotationError;

impl fmt::Display for NotationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid coordinate notation")
    }
}

impl std::error::Error for NotationError {}

impl Square {
    fn parse(bytes: &[u8]) -> Result<Self, NotationError> {
        if bytes.len() != 2
            || !(b'a'..=b'h').contains(&bytes[0])
            || !(b'1'..=b'8').contains(&bytes[1])
        {
            return Err(NotationError);
        }
        Self::new(bytes[0] - b'a', bytes[1] - b'1').ok_or(NotationError)
    }
}

impl FromStr for Square {
    type Err = NotationError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s.as_bytes())
    }
}

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            char::from(b'a' + self.0 % 8),
            char::from(b'1' + self.0 / 8)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Promotion {
    Queen,
    Rook,
    Bishop,
    Knight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<Promotion>,
}

impl FromStr for Move {
    type Err = NotationError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let b = s.as_bytes();
        if !matches!(b.len(), 4 | 5) {
            return Err(NotationError);
        }
        let from = Square::parse(&b[..2])?;
        let to = Square::parse(&b[2..4])?;
        if from == to {
            return Err(NotationError);
        }
        let promotion = match b.get(4) {
            None => None,
            Some(b'q') => Some(Promotion::Queen),
            Some(b'r') => Some(Promotion::Rook),
            Some(b'b') => Some(Promotion::Bishop),
            Some(b'n') => Some(Promotion::Knight),
            Some(_) => return Err(NotationError),
        };
        Ok(Self {
            from,
            to,
            promotion,
        })
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.from, self.to)?;
        if let Some(p) = self.promotion {
            f.write_str(match p {
                Promotion::Queen => "q",
                Promotion::Rook => "r",
                Promotion::Bishop => "b",
                Promotion::Knight => "n",
            })?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ruleset {
    CasualV1,
    Fide2023,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    Checkmate,
    Stalemate,
    DeadPosition,
    Resignation,
    Timeout,
    TimeoutNoPossibleMate,
    Agreement,
    ThreefoldClaim,
    FiftyMoveClaim,
    FivefoldRepetition,
    SeventyFiveMoveRule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Win { winner: Side, reason: FinishReason },
    Draw { reason: FinishReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawClaim {
    Threefold,
    FiftyMove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Play(Move),
    Resign,
    OfferDraw,
    AnswerDraw {
        accept: bool,
    },
    ClaimDraw {
        reason: DrawClaim,
        intended: Option<Move>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub match_id: String,
    pub request_id: String,
    pub expected_rev: u64,
    pub command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub white_ms: u64,
    pub black_ms: u64,
    pub running: Option<Side>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub match_id: String,
    pub rev: u64,
    pub ruleset: Ruleset,
    /// Produced and validated by the rules/Host, never trusted from UI.
    pub fen: String,
    pub side_to_move: Side,
    pub legal_moves: Vec<Move>,
    pub clock: Option<Clock>,
    pub outcome: Option<Outcome>,
    pub draw_offer: Option<Side>,
    pub claimable_draws: Vec<DrawClaim>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotFound,
    Forbidden,
    StaleRevision,
    RequestConflict,
    IllegalMove,
    InvalidClaim,
    Finished,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub request_id: String,
    pub snapshot: Snapshot,
}

/// Identity/authorization belongs to the Host adapter. This is not a wire schema.
pub trait MatchService {
    fn snapshot(&self, match_id: &str) -> Result<Snapshot, Error>;
    fn command(&mut self, envelope: Envelope) -> Result<Receipt, Error>;
}
