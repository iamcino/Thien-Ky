//! One game from its first position to its result.
use std::fmt;

use tk_protocol::{
    Clock, Command, DrawClaim, FinishReason, Move, Outcome, Ruleset, Side, Snapshot,
};

use crate::{
    fen::FenError,
    opponent,
    position::{Position, RepetitionKey},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleError {
    Finished,
    IllegalMove,
    NotYourTurn,
    /// A wrong claim under `CasualV1`, or a second claim while the move
    /// announced with the first one still has to be played.
    InvalidClaim,
    NoDrawOffer,
    DrawOfferPending,
    /// Article 5.2.3: no agreement before both players have moved.
    TooEarlyToAgree,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Finished => "the game is over",
            Self::IllegalMove => "illegal move",
            Self::NotYourTurn => "not this player's turn",
            Self::InvalidClaim => "no draw claim is allowed now",
            Self::NoDrawOffer => "there is no draw offer to answer",
            Self::DrawOfferPending => "a draw offer is already open",
            Self::TooEarlyToAgree => "both players must move before agreeing a draw",
        })
    }
}

impl std::error::Error for RuleError {}

/// Article 9.5: how a claim was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimDecision {
    Accepted(Outcome),
    /// Only under `Fide2023`. Play continues. `must_play` is the announced
    /// move, now binding: the Host plays it and adds the time penalty. The
    /// claim stays open as a draw offer (Article 9.1.2.3).
    Rejected {
        must_play: Option<Move>,
    },
}

/// What a [`Command`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The outcome is set if this command ended the game.
    Done(Option<Outcome>),
    ClaimRejected {
        must_play: Option<Move>,
    },
}

/// Everything needed to rebuild a [`Game`]. FEN alone loses the history that
/// repetition needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRecord {
    pub ruleset: Ruleset,
    pub start_fen: String,
    pub moves: Vec<Move>,
    pub draw_offer: Option<Side>,
    pub must_play: Option<Move>,
    pub outcome: Option<Outcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    Fen(FenError),
    /// The move at this index is illegal or follows the end of the game.
    Move(usize),
    /// The stored outcome contradicts the moves.
    Outcome,
    /// `draw_offer` or `must_play` cannot occur in this position.
    State,
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fen(e) => write!(f, "invalid start position: {e}"),
            Self::Move(i) => write!(f, "move {} cannot be played", i + 1),
            Self::Outcome => f.write_str("the outcome contradicts the moves"),
            Self::State => f.write_str("impossible draw offer or announced move"),
        }
    }
}

impl std::error::Error for RecordError {}

/// A game in progress or finished. Who may send which command, revisions and
/// storage belong to the Host.
///
/// The two rulesets differ in one point, a wrong draw claim: `CasualV1` refuses
/// it and changes nothing, `Fide2023` applies Article 9.5.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    ruleset: Ruleset,
    start: Position,
    position: Position,
    moves: Vec<Move>,
    /// One entry per position, the start included.
    seen: Vec<RepetitionKey>,
    draw_offer: Option<Side>,
    must_play: Option<Move>,
    outcome: Option<Outcome>,
}

impl Game {
    pub fn new(ruleset: Ruleset) -> Self {
        Self::from_position(ruleset, Position::start())
    }

    /// The game may be over at once, for example when set up in stalemate.
    pub fn from_position(ruleset: Ruleset, start: Position) -> Self {
        let mut game = Self {
            ruleset,
            seen: vec![start.repetition_key()],
            position: start.clone(),
            start,
            moves: Vec::new(),
            draw_offer: None,
            must_play: None,
            outcome: None,
        };
        game.outcome = game.automatic_outcome();
        game
    }

    pub fn ruleset(&self) -> Ruleset {
        self.ruleset
    }

    pub fn start(&self) -> &Position {
        &self.start
    }

    pub fn position(&self) -> &Position {
        &self.position
    }

    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    pub fn draw_offer(&self) -> Option<Side> {
        self.draw_offer
    }

    /// The move a rejected claim made binding (Article 9.5.3).
    pub fn must_play(&self) -> Option<Move> {
        self.must_play
    }

    /// Moves that [`Game::play`] accepts now. Empty once the game is over.
    pub fn legal_moves(&self) -> Vec<Move> {
        match (self.outcome, self.must_play) {
            (Some(_), _) => Vec::new(),
            (None, Some(mv)) => vec![mv],
            (None, None) => self.position.legal_moves().to_vec(),
        }
    }

    pub fn play(&mut self, mv: Move) -> Result<Option<Outcome>, RuleError> {
        self.check_running()?;
        if self.must_play.is_some_and(|only| only != mv) {
            return Err(RuleError::IllegalMove);
        }
        let mover = self.position.side_to_move();
        let _ = self.position.play(mv).map_err(|_| RuleError::IllegalMove)?;
        self.moves.push(mv);
        self.seen.push(self.position.repetition_key());
        self.must_play = None;
        // Moving turns down the other side's offer (Article 9.1.2.1).
        if self.draw_offer == Some(opponent(mover)) {
            self.draw_offer = None;
        }
        if let Some(outcome) = self.automatic_outcome() {
            self.finish(outcome);
        }
        Ok(self.outcome)
    }

    /// Article 5.1.2, including the draw when the opponent could never mate.
    pub fn resign(&mut self, side: Side) -> Result<Outcome, RuleError> {
        self.check_running()?;
        let winner = opponent(side);
        let reason = FinishReason::Resignation;
        Ok(self.finish(if self.position.proves_no_mate_by(winner) {
            Outcome::Draw { reason }
        } else {
            Outcome::Win { winner, reason }
        }))
    }

    /// Article 6.9. The Host decides that `side` ran out of time.
    pub fn flag_fall(&mut self, side: Side) -> Result<Outcome, RuleError> {
        self.check_running()?;
        let winner = opponent(side);
        Ok(self.finish(if self.position.proves_no_mate_by(winner) {
            Outcome::Draw {
                reason: FinishReason::TimeoutNoPossibleMate,
            }
        } else {
            Outcome::Win {
                winner,
                reason: FinishReason::Timeout,
            }
        }))
    }

    /// Stays open until the opponent answers or moves. It cannot be withdrawn.
    pub fn offer_draw(&mut self, side: Side) -> Result<(), RuleError> {
        self.check_running()?;
        if self.draw_offer.is_some() {
            return Err(RuleError::DrawOfferPending);
        }
        if self.moves.len() < 2 {
            return Err(RuleError::TooEarlyToAgree);
        }
        self.draw_offer = Some(side);
        Ok(())
    }

    pub fn answer_draw(&mut self, side: Side, accept: bool) -> Result<Option<Outcome>, RuleError> {
        self.check_running()?;
        if self.draw_offer != Some(opponent(side)) {
            return Err(RuleError::NoDrawOffer);
        }
        // Possible only between a rejected claim and its announced move.
        if accept && self.moves.len() < 2 {
            return Err(RuleError::TooEarlyToAgree);
        }
        self.draw_offer = None;
        Ok(accept.then(|| {
            self.finish(Outcome::Draw {
                reason: FinishReason::Agreement,
            })
        }))
    }

    /// Articles 9.2 and 9.3. Without `intended` the claim is about the position
    /// on the board; with it, only about the position after that move.
    ///
    /// A wrong claim is [`RuleError::InvalidClaim`] under `CasualV1`. Under
    /// `Fide2023` it binds the claimant to `intended` and replaces any open
    /// offer with the claimant's own, provided both players will have moved
    /// once `intended` is played (Articles 5.2.3 and 9.1.2.3).
    pub fn claim_draw(
        &mut self,
        side: Side,
        claim: DrawClaim,
        intended: Option<Move>,
    ) -> Result<ClaimDecision, RuleError> {
        self.check_running()?;
        if side != self.position.side_to_move() {
            return Err(RuleError::NotYourTurn);
        }
        if self.must_play.is_some() {
            return Err(RuleError::InvalidClaim);
        }
        if self.claim_holds(claim, intended)? {
            let reason = match claim {
                DrawClaim::Threefold => FinishReason::ThreefoldClaim,
                DrawClaim::FiftyMove => FinishReason::FiftyMoveClaim,
            };
            return Ok(ClaimDecision::Accepted(
                self.finish(Outcome::Draw { reason }),
            ));
        }
        if self.ruleset == Ruleset::CasualV1 {
            return Err(RuleError::InvalidClaim);
        }
        self.must_play = intended;
        if self.moves.len() + usize::from(intended.is_some()) >= 2 {
            self.draw_offer = Some(side);
        }
        Ok(ClaimDecision::Rejected {
            must_play: intended,
        })
    }

    /// Whether [`Game::claim_draw`] would be accepted. Changes nothing.
    pub fn claim_holds(&self, claim: DrawClaim, intended: Option<Move>) -> Result<bool, RuleError> {
        let mut after = self.position.clone();
        let mut same = 0;
        if let Some(mv) = intended {
            let _ = after.play(mv).map_err(|_| RuleError::IllegalMove)?;
            same = 1;
        }
        Ok(match claim {
            DrawClaim::Threefold => same + self.occurrences(&after.repetition_key()) >= 3,
            DrawClaim::FiftyMove => after.halfmove_clock() >= 100,
        })
    }

    /// Claims that hold for the position on the board, without an intended move.
    pub fn claimable_now(&self) -> Vec<DrawClaim> {
        if self.outcome.is_some() || self.must_play.is_some() {
            return Vec::new();
        }
        [DrawClaim::Threefold, DrawClaim::FiftyMove]
            .into_iter()
            .filter(|&c| self.claim_holds(c, None) == Ok(true))
            .collect()
    }

    /// Claims that hold only by announcing a move first.
    pub fn claimable_by_move(&self) -> Vec<(DrawClaim, Move)> {
        if self.outcome.is_some() || self.must_play.is_some() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for claim in [DrawClaim::Threefold, DrawClaim::FiftyMove] {
            for &mv in &self.position.legal_moves() {
                if self.claim_holds(claim, Some(mv)) == Ok(true) {
                    found.push((claim, mv));
                }
            }
        }
        found
    }

    /// Runs a contract command. The Host has already authorised `actor`.
    pub fn apply(&mut self, actor: Side, command: &Command) -> Result<Applied, RuleError> {
        Ok(Applied::Done(match *command {
            Command::Play(mv) => {
                self.check_running()?;
                if actor != self.position.side_to_move() {
                    return Err(RuleError::NotYourTurn);
                }
                self.play(mv)?
            }
            Command::Resign => Some(self.resign(actor)?),
            Command::OfferDraw => {
                self.offer_draw(actor)?;
                None
            }
            Command::AnswerDraw { accept } => self.answer_draw(actor, accept)?,
            Command::ClaimDraw { reason, intended } => {
                match self.claim_draw(actor, reason, intended)? {
                    ClaimDecision::Accepted(outcome) => Some(outcome),
                    ClaimDecision::Rejected { must_play } => {
                        return Ok(Applied::ClaimRejected { must_play })
                    }
                }
            }
        }))
    }

    /// The v0 contract view. `claimable_draws` lists claims on the current
    /// position only, because the contract has no field for an intended move.
    pub fn snapshot(&self, match_id: &str, rev: u64, clock: Option<Clock>) -> Snapshot {
        Snapshot {
            match_id: match_id.to_owned(),
            rev,
            ruleset: self.ruleset,
            fen: self.position.to_fen(),
            side_to_move: self.position.side_to_move(),
            legal_moves: self.legal_moves(),
            clock,
            outcome: self.outcome,
            draw_offer: self.draw_offer,
            claimable_draws: self.claimable_now(),
        }
    }

    pub fn record(&self) -> GameRecord {
        GameRecord {
            ruleset: self.ruleset,
            start_fen: self.start.to_fen(),
            moves: self.moves.clone(),
            draw_offer: self.draw_offer,
            must_play: self.must_play,
            outcome: self.outcome,
        }
    }

    /// Replays every move. An outcome that the board does not decide (a
    /// resignation, a flag, an agreement, a claim) is taken from the record
    /// after a check that its shape is possible.
    pub fn from_record(record: &GameRecord) -> Result<Self, RecordError> {
        let start = Position::from_fen(&record.start_fen).map_err(RecordError::Fen)?;
        let mut game = Self::from_position(record.ruleset, start);
        for (i, &mv) in record.moves.iter().enumerate() {
            game.play(mv).map_err(|_| RecordError::Move(i))?;
        }
        match (game.outcome, record.outcome) {
            (None, Some(outcome)) if game.may_be_declared(outcome) => {
                game.finish(outcome);
            }
            (on_board, stored) if on_board == stored => {}
            _ => return Err(RecordError::Outcome),
        }
        if !game.fits_open_state(record.draw_offer, record.must_play) {
            return Err(RecordError::State);
        }
        game.draw_offer = record.draw_offer;
        game.must_play = record.must_play;
        Ok(game)
    }

    /// Whether play can leave this offer and announced move open here.
    fn fits_open_state(&self, draw_offer: Option<Side>, must_play: Option<Move>) -> bool {
        if self.outcome.is_some() {
            return draw_offer.is_none() && must_play.is_none();
        }
        let announced_fits = must_play.is_none_or(|mv| {
            self.ruleset == Ruleset::Fide2023
                && [DrawClaim::Threefold, DrawClaim::FiftyMove]
                    .into_iter()
                    .any(|claim| self.claim_holds(claim, Some(mv)) == Ok(false))
        });
        let offer_fits = match self.moves.len() {
            0 => draw_offer.is_none(),
            // Only a rejected claim that announced the second move.
            1 => draw_offer
                .is_none_or(|side| must_play.is_some() && side == self.position.side_to_move()),
            _ => true,
        };
        announced_fits && offer_fits
    }

    fn may_be_declared(&self, outcome: Outcome) -> bool {
        use FinishReason as R;
        match outcome {
            Outcome::Win { winner, reason } => {
                matches!(reason, R::Resignation | R::Timeout)
                    && !self.position.proves_no_mate_by(winner)
            }
            Outcome::Draw { reason } => match reason {
                R::Agreement => self.moves.len() >= 2,
                R::Resignation | R::TimeoutNoPossibleMate => [Side::White, Side::Black]
                    .into_iter()
                    .any(|side| self.position.proves_no_mate_by(side)),
                R::ThreefoldClaim => self.claim_was_possible(DrawClaim::Threefold),
                R::FiftyMoveClaim => self.claim_was_possible(DrawClaim::FiftyMove),
                _ => false,
            },
        }
    }

    fn claim_was_possible(&self, claim: DrawClaim) -> bool {
        self.claimable_now().contains(&claim)
            || self.claimable_by_move().iter().any(|(c, _)| *c == claim)
    }

    fn check_running(&self) -> Result<(), RuleError> {
        match self.outcome {
            Some(_) => Err(RuleError::Finished),
            None => Ok(()),
        }
    }

    fn finish(&mut self, outcome: Outcome) -> Outcome {
        self.outcome = Some(outcome);
        self.draw_offer = None;
        self.must_play = None;
        outcome
    }

    /// How often this position is in the history, the current one included.
    fn occurrences(&self, key: &RepetitionKey) -> usize {
        self.seen.iter().filter(|k| *k == key).count()
    }

    /// Results that need no claim. Checkmate comes first (Article 9.6.2).
    fn automatic_outcome(&self) -> Option<Outcome> {
        let p = &self.position;
        let reason = if !p.has_legal_move() {
            if p.in_check() {
                return Some(Outcome::Win {
                    winner: opponent(p.side_to_move()),
                    reason: FinishReason::Checkmate,
                });
            }
            FinishReason::Stalemate
        } else if p.proves_dead() {
            FinishReason::DeadPosition
        } else if self.occurrences(&p.repetition_key()) >= 5 {
            FinishReason::FivefoldRepetition
        } else if p.halfmove_clock() >= 150 {
            FinishReason::SeventyFiveMoveRule
        } else {
            return None;
        };
        Some(Outcome::Draw { reason })
    }
}
