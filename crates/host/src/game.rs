//! One match in memory: rules, clock, pause and undo. No storage, no threads.
use std::time::Duration;

use serde_json::{json, Value};
use tk_engine::{Rating, Strength};
use tk_protocol::{Clock, FinishReason, Move, Outcome, Side, START_FEN};
use tk_rules::{opponent, Applied, Game, GameClock, GameRecord, Position, RuleError};

use crate::{
    search::Opponent,
    store::{Event, MatchRow, Seats},
    wire::{ClaimResult, ClockSample, Command, ErrorCode, Mode, MoveRecord, Settings, Snapshot},
};

/// Article 9.5.3: extra time for the opponent after a wrong claim.
const WRONG_CLAIM_MS: u64 = 120_000;
/// Clock samples are numbered from blocks reserved on disk, so that numbers
/// keep growing after a crash without one write per sample.
const SEQ_BLOCK: u64 = 1024;

#[derive(Debug, Clone)]
struct RunningClock {
    clock: GameClock,
    /// Host time up to which `clock` is charged.
    since: Duration,
    next_seq: u64,
    reserved: u64,
}

#[derive(Debug, Clone)]
pub struct Match {
    pub id: String,
    pub settings: Settings,
    pub rev: u64,
    /// The revision that brought up this turn. Draw offers change `rev` only;
    /// a move, an undo, a pause or a resume changes both.
    pub turn_rev: u64,
    /// The player's practice points as a match with the machine began.
    pub rating: Rating,
    /// The strength of the machine's latest move, also when it was undone since.
    /// It is what Auto has learnt about the player so far, and holds only until
    /// the engine has read the game again.
    pub used: Option<Strength>,
    game: Game,
    paused: bool,
    clock: Option<RunningClock>,
    /// White's and Black's time when each ply was reached, the start included.
    turn_left: Vec<(u64, u64)>,
}

/// What a command did beyond the state it left.
#[derive(Debug, Default, Clone, Copy)]
pub struct Change {
    /// The same side is on turn in the same position without a break.
    pub same_turn: bool,
    pub undone: usize,
    pub mv: Option<Move>,
    pub claim: Option<ClaimResult>,
}

/// Who caused an event, and the text stored with it.
pub struct Cause<'a> {
    pub actor: Option<&'a str>,
    pub request_id: Option<&'a str>,
    pub body: String,
    pub seats: Seats,
}

impl Match {
    pub fn new(id: String, settings: Settings, now: Duration) -> Self {
        let clock = settings.time.map(|t| {
            let mut clock = GameClock::new(t.initial_ms, t.increment_ms);
            clock.start(Side::White);
            RunningClock {
                clock,
                since: now,
                next_seq: 0,
                reserved: 0,
            }
        });
        let start = settings.time.map_or(0, |t| t.initial_ms);
        Self {
            id,
            settings,
            rev: 0,
            turn_rev: 0,
            rating: Rating::default(),
            used: None,
            game: Game::new(settings.policy.ruleset),
            paused: false,
            clock,
            turn_left: vec![(start, start)],
        }
    }

    /// Rebuilds the match from its events. `None` if they do not fit together.
    /// Time does not pass while no Host has the match open.
    pub fn restore(id: &str, row: &MatchRow, events: &[Event], now: Duration) -> Option<Self> {
        let last = events.last().filter(|e| e.rev == row.rev)?;
        let mut turn_rev = 0;
        let mut paused = false;
        let mut turn_left = Vec::new();
        for (rev, e) in (0..).zip(events) {
            if e.rev != rev || e.clock.is_some() != row.settings.time.is_some() {
                return None;
            }
            if rev == 0 || e.undone > 0 || e.mv.is_some() || e.paused != paused {
                turn_rev = rev;
            }
            paused = e.paused;
            turn_left.truncate(turn_left.len().checked_sub(e.undone)?);
            if rev == 0 || e.mv.is_some() {
                turn_left.push(
                    e.clock
                        .map_or((0, 0), |c| (c.clock.white_ms, c.clock.black_ms)),
                );
            }
        }
        let clock = match (last.clock, row.left) {
            (Some(sample), Some((white_ms, black_ms))) => Some(RunningClock {
                clock: GameClock::restore(
                    Clock {
                        white_ms,
                        black_ms,
                        running: sample.clock.running,
                    },
                    row.settings.time?.increment_ms,
                ),
                since: now,
                next_seq: row.seq_reserved,
                reserved: row.seq_reserved,
            }),
            (None, None) => None,
            _ => return None,
        };
        Some(Self {
            id: id.to_owned(),
            settings: row.settings,
            rev: row.rev,
            turn_rev,
            rating: created_with(&events[0].body).unwrap_or_default(),
            used: events.iter().rev().find_map(used_in),
            game: replay(&row.settings, events)?,
            paused,
            clock,
            turn_left,
        })
    }

    pub fn game(&self) -> &Game {
        &self.game
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn finished(&self) -> bool {
        self.game.outcome().is_some()
    }

    pub fn machine_side(&self) -> Option<Side> {
        self.settings.machine_side()
    }

    /// How the machine is to play here, if it does.
    pub fn opponent(&self) -> Option<Opponent> {
        match self.settings.mode {
            Mode::Local => None,
            Mode::Machine { level, .. } => Some(Opponent {
                level,
                rating: self.rating,
                seed: seed(&self.id),
                used: self.used,
            }),
        }
    }

    pub fn machine_to_move(&self) -> bool {
        !self.finished()
            && !self.paused
            && self.machine_side() == Some(self.game.position().side_to_move())
    }

    /// An offer that the machine still has to answer.
    pub fn offered_to_machine(&self) -> bool {
        self.machine_side()
            .is_some_and(|side| self.game.draw_offer() == Some(opponent(side)))
    }

    /// The side whose clock is running.
    pub fn running(&self) -> Option<Side> {
        Clock::from(&self.clock.as_ref()?.clock).running
    }

    /// Host time at which the running side has no time left.
    pub fn flag_at(&self) -> Option<Duration> {
        let c = self.clock.as_ref()?;
        let side = Clock::from(&c.clock).running?;
        Some(c.since + Duration::from_millis(c.clock.left(side)))
    }

    /// The clock as it reads at `now`, without charging it.
    pub fn reading(&self, now: Duration) -> Option<Clock> {
        let c = self.clock.as_ref()?;
        let mut clock = c.clock.clone();
        clock.elapse(millis(now, c.since));
        Some(Clock::from(&clock))
    }

    /// Charges the running side up to `now`. Every change starts with this.
    pub fn charge(&mut self, now: Duration) {
        if let Some(c) = &mut self.clock {
            let ms = millis(now, c.since);
            c.clock.elapse(ms);
            // Whole milliseconds only: frequent polls must not lose the rest.
            c.since += Duration::from_millis(ms);
        }
    }

    /// The flag has fallen, but no event says so yet. Until one is stored
    /// nobody may change the match.
    pub fn time_is_up(&self, now: Duration) -> bool {
        self.flag_at().is_some_and(|at| at <= now)
    }

    /// The running side ran out of time.
    pub fn flag(&mut self) -> Option<Outcome> {
        let c = self.clock.as_mut()?;
        let side = Clock::from(&c.clock).running?;
        c.clock.pause();
        self.game.flag_fall(side).ok()
    }

    /// The revision is already checked, `side` belongs to the actor and the
    /// clock is charged. `unavailable` if that left the running side no time.
    /// On an error the caller drops this copy.
    pub fn apply(&mut self, side: Side, command: &Command) -> Result<Change, ErrorCode> {
        if self.finished() {
            return Err(ErrorCode::Finished);
        }
        if self
            .clock
            .as_ref()
            .is_some_and(|c| self.time_is_up(c.since))
        {
            return Err(ErrorCode::Unavailable);
        }
        match command {
            Command::Undo => self.undo(),
            Command::Pause | Command::Resume => {
                let pause = *command == Command::Pause;
                if !self.settings.policy.pause {
                    return Err(ErrorCode::Forbidden);
                }
                if self.paused == pause {
                    return Err(ErrorCode::NotApplicable);
                }
                self.paused = pause;
                self.run_clock();
                Ok(Change::default())
            }
            Command::Rules(rules) => self.apply_rules(side, rules),
        }
    }

    /// How many moves an undo leaves, if there is enough to take back.
    fn kept_after_undo(&self) -> Option<usize> {
        let undone = match self.machine_side() {
            Some(machine) if machine != self.game.position().side_to_move() => 2,
            _ => 1,
        };
        self.game.moves().len().checked_sub(undone)
    }

    fn apply_rules(
        &mut self,
        side: Side,
        command: &tk_protocol::Command,
    ) -> Result<Change, ErrorCode> {
        use tk_protocol::Command as Rules;
        let moves = matches!(command, Rules::Play(_) | Rules::ClaimDraw { .. });
        if self.paused && moves {
            return Err(ErrorCode::NotApplicable);
        }
        let applied = self.game.apply(side, command).map_err(|e| match e {
            RuleError::Finished => ErrorCode::Finished,
            RuleError::IllegalMove => ErrorCode::IllegalMove,
            RuleError::NotYourTurn if matches!(command, Rules::Play(_)) => ErrorCode::IllegalMove,
            RuleError::InvalidClaim => ErrorCode::InvalidClaim,
            RuleError::NotYourTurn
            | RuleError::NoDrawOffer
            | RuleError::DrawOfferPending
            | RuleError::TooEarlyToAgree => ErrorCode::NotApplicable,
        })?;
        let mut change = Change::default();
        match (command, applied) {
            (Rules::Play(mv), _) => change.mv = Some(*mv),
            (Rules::ClaimDraw { .. }, Applied::Done(_)) => {
                change.claim = Some(ClaimResult::Accepted);
            }
            (_, Applied::ClaimRejected { must_play }) => {
                change.claim = Some(ClaimResult::Rejected);
                change.mv = must_play;
                if let Some(c) = &mut self.clock {
                    c.clock.add(opponent(side), WRONG_CLAIM_MS);
                }
                if let Some(mv) = must_play {
                    self.game.play(mv).map_err(|_| ErrorCode::IllegalMove)?;
                }
            }
            _ => {}
        }
        if let Some(c) = &mut self.clock {
            if self.game.outcome().is_some() {
                c.clock.pause();
            } else if change.mv.is_some() && !c.clock.press() {
                return Err(ErrorCode::Unavailable);
            }
        }
        self.paused &= self.game.outcome().is_none();
        change.same_turn = change.mv.is_none();
        if change.mv.is_some() {
            self.turn_left.push(self.left());
        }
        Ok(change)
    }

    /// Takes back one move, or against the machine everything back to the
    /// human's previous turn. The machine's own first move stays.
    fn undo(&mut self) -> Result<Change, ErrorCode> {
        if !self.settings.policy.undo {
            return Err(ErrorCode::Forbidden);
        }
        let kept = self.kept_after_undo().ok_or(ErrorCode::NotApplicable)?;
        let undone = self.game.moves().len() - kept;
        let mut record = self.game.record();
        record.moves.truncate(kept);
        record.draw_offer = None;
        self.game = Game::from_record(&record).map_err(|_| ErrorCode::Unavailable)?;
        self.turn_left.truncate(kept + 1);
        if let (Some(c), Some(time)) = (&mut self.clock, self.settings.time) {
            let (white_ms, black_ms) = self.turn_left[kept];
            let left = Clock {
                white_ms,
                black_ms,
                running: None,
            };
            c.clock = GameClock::restore(left, time.increment_ms);
        }
        self.run_clock();
        Ok(Change {
            undone,
            ..Change::default()
        })
    }

    /// Starts the clock of the side to move, or stops both while paused.
    fn run_clock(&mut self) {
        if let Some(c) = &mut self.clock {
            if self.paused {
                c.clock.pause();
            } else {
                c.clock.start(self.game.position().side_to_move());
            }
        }
    }

    fn left(&self) -> (u64, u64) {
        self.clock.as_ref().map_or((0, 0), |c| {
            (c.clock.left(Side::White), c.clock.left(Side::Black))
        })
    }

    /// Moves on to the next revision.
    pub fn next_rev(&mut self, change: Change) {
        self.rev += 1;
        if !change.same_turn {
            self.turn_rev = self.rev;
        }
    }

    /// Moves on to the next revision and describes it.
    pub fn next_event(&mut self, cause: Cause<'_>, change: Change) -> Event {
        self.next_rev(change);
        self.event(cause, change)
    }

    pub fn event(&mut self, cause: Cause<'_>, change: Change) -> Event {
        Event {
            rev: self.rev,
            actor: cause.actor.map(str::to_owned),
            request_id: cause.request_id.map(str::to_owned),
            body: cause.body,
            claim: change.claim,
            undone: change.undone,
            mv: change.mv,
            draw_offer: self.game.draw_offer(),
            paused: self.paused,
            outcome: self.game.outcome(),
            clock: self.sample(),
            seats: cause.seats,
        }
    }

    /// A newly numbered reading of the clock as last charged.
    pub fn sample(&mut self) -> Option<ClockSample> {
        let c = self.clock.as_mut()?;
        if c.next_seq == c.reserved {
            c.reserved += SEQ_BLOCK;
        }
        let seq = c.next_seq;
        c.next_seq += 1;
        Some(ClockSample {
            clock: Clock::from(&c.clock),
            seq,
        })
    }

    /// Samples that can still be numbered without writing to the disk.
    #[cfg(test)]
    pub fn seq_left(&self) -> u64 {
        self.clock.as_ref().map_or(0, |c| c.reserved - c.next_seq)
    }

    pub fn seq_reserved(&self) -> u64 {
        self.clock.as_ref().map_or(0, |c| c.reserved)
    }

    pub fn snapshot(&self, clock: Option<ClockSample>, seats: Seats) -> Snapshot {
        snapshot(
            &self.id,
            &self.settings,
            self.rev,
            &self.game,
            self.paused,
            clock,
            seats,
        )
    }
}

/// The body of the event that creates a match. Against the machine it holds the
/// player's practice points, which set the machine's strength.
pub fn creation(settings: &Settings, rating: Rating) -> String {
    let mut body = json!({"type": "create"});
    if settings.machine_side().is_some() {
        body["rating"] = json!({
            "points": rating.exact(),
            "games": rating.games(),
            "streak": rating.streak(),
        });
    }
    body.to_string()
}

/// The practice points in a body made by [`creation`].
pub fn created_with(body: &str) -> Option<Rating> {
    let body: Value = serde_json::from_str(body).ok()?;
    let rating = &body["rating"];
    Some(Rating::restore(
        rating["points"].as_f64()?,
        rating["games"].as_u64()?.try_into().ok()?,
        rating["streak"].as_i64()?.try_into().ok()?,
    ))
}

/// The strength stored with a move of the machine.
fn used_in(event: &Event) -> Option<Strength> {
    if event.actor.is_some() || event.mv.is_none() {
        return None;
    }
    let body: Value = serde_json::from_str(&event.body).ok()?;
    let points = body["strength"].as_i64()?;
    Some(Strength::new(points.try_into().ok()?))
}

/// Decides what looks like chance in the machine's play. Match IDs are random,
/// so this need not be stored. FNV-1a, because it must never change.
fn seed(match_id: &str) -> u64 {
    match_id.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The snapshot and claim result that the last of these events was answered with.
pub fn receipt(
    id: &str,
    settings: &Settings,
    events: &[Event],
) -> Option<(Snapshot, Option<ClaimResult>)> {
    let last = events.last()?;
    let game = replay(settings, events)?;
    Some((
        snapshot(
            id,
            settings,
            last.rev,
            &game,
            last.paused,
            last.clock,
            last.seats,
        ),
        last.claim,
    ))
}

fn replay(settings: &Settings, events: &[Event]) -> Option<Game> {
    let last = events.last()?;
    let mut moves = Vec::new();
    for e in events {
        moves.truncate(moves.len().checked_sub(e.undone)?);
        moves.extend(e.mv);
    }
    let record = GameRecord {
        ruleset: settings.policy.ruleset,
        start_fen: START_FEN.to_owned(),
        moves,
        draw_offer: last.draw_offer,
        must_play: None,
        outcome: last.outcome,
    };
    let game = Game::from_record(&record).ok()?;
    let timed_out = matches!(
        last.outcome,
        Some(
            Outcome::Win {
                reason: FinishReason::Timeout,
                ..
            } | Outcome::Draw {
                reason: FinishReason::TimeoutNoPossibleMate
            }
        )
    );
    (settings.time.is_some() || !timed_out).then_some(game)
}

fn snapshot(
    id: &str,
    settings: &Settings,
    rev: u64,
    game: &Game,
    paused: bool,
    clock: Option<ClockSample>,
    seats: Seats,
) -> Snapshot {
    let (claimable_draws, claimable_intended_draws) = if paused {
        Default::default()
    } else {
        (game.claimable_now(), game.claimable_by_move())
    };
    Snapshot {
        match_id: id.to_owned(),
        rev,
        settings: *settings,
        initial_fen: game.start().to_fen(),
        fen: game.position().to_fen(),
        history: history(game.start(), game.moves()),
        side_to_move: game.position().side_to_move(),
        legal_moves: game.legal_moves(),
        clock,
        paused,
        outcome: game.outcome(),
        draw_offer: game.draw_offer(),
        claimable_draws,
        claimable_intended_draws,
        controlled_sides: [Side::White, Side::Black]
            .into_iter()
            .filter(|&s| seats.holds(s))
            .collect(),
    }
}

/// `moves` must be legal in order from `start`.
pub fn history(start: &Position, moves: &[Move]) -> Vec<MoveRecord> {
    let mut position = start.clone();
    moves
        .iter()
        .map(|&mv| {
            let san = position.san(mv).expect("the moves are legal");
            let _ = position.make(mv);
            MoveRecord {
                mv,
                san,
                fen_after: position.to_fen(),
            }
        })
        .collect()
}

fn millis(now: Duration, since: Duration) -> u64 {
    u64::try_from(now.saturating_sub(since).as_millis()).unwrap_or(u64::MAX)
}
