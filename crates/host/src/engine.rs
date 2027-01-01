//! `tk-engine` behind the Host's [`Engines`]. Nothing here starts a thread or
//! reads a clock; the engine does the latter by itself.
use std::{
    num::NonZeroU64,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tk_engine::{Clock, Machine, Player, Strength};
use tk_protocol::{Move, Side};
use tk_rules::Game;
use tk_search_api::{Budget, Report, SearchEngine, SearchError, StopToken};

use crate::{
    search::{Engine, Engines, Need, Opponent, Purpose, Thinker},
    wire::Level,
};

/// The most the machine thinks about one move. Only full strength gets there;
/// the others stop after a number of nodes.
const MACHINE: Duration = Duration::from_secs(5);
const HINT: Duration = Duration::from_secs(1);
/// What a move costs on the clock besides thinking: starting the search and
/// storing the move.
const OVERHEAD: Duration = Duration::from_millis(50);
/// Transposition table of one engine. All in all an engine takes about twice
/// as much.
const TABLE_BYTES: usize = 16 << 20;
/// Machines kept for matches that go on. One that was dropped is made anew and
/// goes on from the strength stored last. Its style then has to get to know the
/// player again, and Auto has to read the whole game again before it follows the
/// player further, which takes too long when there is little time.
const KEPT: usize = 8;

/// The machine of one match, `None` until its first search and after a panic.
/// A search holds the lock, so after an undo the next one waits until the
/// cancelled one has stopped, and then goes on with what that one knows.
type Seat = Arc<Mutex<Option<Machine>>>;

/// Plays and gives hints with `tk-engine`.
#[derive(Default)]
pub struct TkEngines {
    budget: Option<Budget>,
    /// Latest last.
    seats: Mutex<Vec<(String, Seat)>>,
}

impl TkEngines {
    pub fn new() -> Self {
        Self::default()
    }

    /// Searches every move within `budget`, whatever the clock says. With nodes
    /// the same games repeat themselves.
    #[must_use]
    pub fn with_budget(budget: Budget) -> Self {
        Self {
            budget: Some(budget),
            ..Self::default()
        }
    }

    fn seat(&self, match_id: &str) -> Seat {
        let mut seats = lock(&self.seats);
        let known = seats.iter().position(|(id, _)| id == match_id);
        let (id, seat) = match known {
            Some(index) => seats.remove(index),
            None => (match_id.to_owned(), Seat::default()),
        };
        if seats.len() == KEPT {
            seats.remove(0);
        }
        seats.push((id, seat.clone()));
        seat
    }
}

impl Engines for TkEngines {
    fn open(&self, need: Need) -> Option<(Engine, Budget)> {
        let budget = self.budget.unwrap_or_else(|| budget(&need));
        let engine: Engine = match need.purpose {
            Purpose::Machine(opponent) => Box::new(Resident {
                opponent,
                seat: self.seat(&need.match_id),
                used: None,
            }),
            Purpose::Hint => Box::new(Adviser),
        };
        Some((engine, budget))
    }

    fn forget(&self, match_id: &str) {
        lock(&self.seats).retain(|(id, _)| id != match_id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn budget(need: &Need) -> Budget {
    let most = match need.purpose {
        Purpose::Machine(_) => MACHINE,
        Purpose::Hint => HINT,
    };
    let share = need.clock.map_or(most, |(clock, increment)| {
        let left = match clock.running {
            Some(Side::Black) => clock.black_ms,
            _ => clock.white_ms,
        };
        let clock = Clock {
            left: Duration::from_millis(left),
            increment: Duration::from_millis(increment),
            moves_to_go: None,
        };
        clock.share(OVERHEAD).aim
    });
    let ms = share.min(most).as_millis() as u64;
    Budget::Millis(NonZeroU64::new(ms).unwrap_or(NonZeroU64::MIN))
}

fn level(level: Level) -> tk_engine::Level {
    match level {
        Level::Easy => tk_engine::Level::Easy,
        Level::Medium => tk_engine::Level::Medium,
        Level::Hard => tk_engine::Level::Hard,
        Level::Auto => tk_engine::Level::Auto,
        Level::Sovereign => tk_engine::Level::Sovereign,
    }
}

/// One turn of the machine that belongs to a match.
struct Resident {
    opponent: Opponent,
    seat: Seat,
    used: Option<Strength>,
}

impl SearchEngine for Resident {
    type Position = Game;
    type Move = Move;

    fn search(
        &mut self,
        game: &Game,
        budget: Budget,
        stop: &StopToken,
    ) -> Result<Report<Move>, SearchError> {
        let mut seat = lock(&self.seat);
        // Taken out, so that a panic leaves nothing behind that is half done.
        let mut machine = seat.take().unwrap_or_else(|| {
            let o = self.opponent;
            let machine = Machine::new(TABLE_BYTES, level(o.level), o.rating, o.seed);
            match o.used {
                Some(used) => machine.resume(used),
                None => machine,
            }
        });
        let found = machine.search(game, budget, stop);
        self.used = machine.used();
        *seat = Some(machine);
        found
    }
}

impl Thinker for Resident {
    fn used(&self) -> Option<Strength> {
        self.used
    }
}

/// Finds the best move without any style, whoever asks and whatever the level.
struct Adviser;

impl SearchEngine for Adviser {
    type Position = Game;
    type Move = Move;

    fn search(
        &mut self,
        game: &Game,
        budget: Budget,
        stop: &StopToken,
    ) -> Result<Report<Move>, SearchError> {
        Player::new(TABLE_BYTES).search(game, budget, stop)
    }
}

impl Thinker for Adviser {}

#[cfg(test)]
mod tests {
    use tk_engine::Rating;
    use tk_protocol::Ruleset;

    use super::*;

    fn need(match_id: &str, purpose: Purpose) -> Need {
        Need {
            purpose,
            match_id: match_id.to_owned(),
            clock: None,
        }
    }

    fn auto(used: Option<i32>) -> Purpose {
        Purpose::Machine(Opponent {
            level: Level::Auto,
            rating: Rating::default(),
            seed: 1,
            used: used.map(Strength::new),
        })
    }

    fn millis(purpose: Purpose, clock: Option<(u64, u64, Side, u64)>) -> u64 {
        let clock = clock.map(|(white_ms, black_ms, side, increment)| {
            let clock = tk_protocol::Clock {
                white_ms,
                black_ms,
                running: Some(side),
            };
            (clock, increment)
        });
        let need = Need {
            clock,
            ..need("m", purpose)
        };
        match budget(&need) {
            Budget::Millis(ms) => ms.get(),
            Budget::Nodes(_) => panic!("nodes"),
        }
    }

    #[test]
    fn the_clock_limits_every_search() {
        let machine = auto(None);
        assert_eq!(millis(machine, None), 5_000);
        assert_eq!(millis(Purpose::Hint, None), 1_000);
        let hours = Some((7_200_000, 7_200_000, Side::White, 30_000));
        assert_eq!(millis(machine, hours), 5_000);
        assert_eq!(millis(Purpose::Hint, hours), 1_000);
        // The clock of the side to move counts, whoever that is.
        let white = millis(machine, Some((60_000, 1_000, Side::White, 0)));
        let black = millis(machine, Some((60_000, 1_000, Side::Black, 0)));
        assert!((1_000..3_000).contains(&white) && black < 40, "{black}");
        for left in [0, 1, 50, 51, 200] {
            let ms = millis(machine, Some((left, 0, Side::White, 0)));
            assert!(ms >= 1 && ms <= left.saturating_sub(50).max(1), "{left}");
        }
        // Never runs out of time by itself, whatever each move costs besides.
        let mut left = 20_000;
        for _ in 0..300 {
            let cost = millis(machine, Some((left, 0, Side::White, 0))) + 40;
            assert!(cost < left);
            left -= cost;
            if left < 2_000 {
                break;
            }
        }
    }

    #[test]
    fn a_few_machines_are_kept_and_others_go_on_as_strongly() {
        let engines = TkEngines::with_budget(Budget::Nodes(NonZeroU64::new(2_000).unwrap()));
        let mut game = Game::new(Ruleset::CasualV1);
        for uci in ["e2e4", "e7e5", "g1f3"] {
            game.play(uci.parse().unwrap()).unwrap();
        }
        let stop = StopToken::default();
        let turn = |match_id: &str, used| {
            let (mut engine, budget) = engines.open(need(match_id, auto(used))).unwrap();
            assert_eq!(engine.used(), None);
            engine.search(&game, budget, &stop).unwrap();
            engine.used().unwrap()
        };
        // Too little time to read any of the game: the answer is what was read
        // earlier, or else what was stored.
        let hurried = |match_id: &str, used| {
            let (mut engine, _) = engines.open(need(match_id, auto(Some(used)))).unwrap();
            let least = Budget::Millis(NonZeroU64::MIN);
            engine.search(&game, least, &stop).unwrap();
            engine.used().unwrap().points()
        };
        let known = |match_id: &str| {
            let seats = lock(&engines.seats);
            let seat = seats.iter().find(|(id, _)| id == match_id);
            seat.is_some_and(|(_, seat)| lock(seat).is_some())
        };
        let first = turn("m0", None);
        assert_ne!(first.points(), 1_000);
        assert_eq!(hurried("m0", 1_000), first.points(), "the same machine");
        engines.forget("m0");
        assert!(!known("m0"));
        assert_eq!(hurried("m0", 1_000), 1_000, "a new one");
        for n in 1..KEPT {
            turn(&format!("m{n}"), None);
        }
        turn("m0", None);
        assert!(known("m0") && known("m1"));
        turn("one more", None);
        assert!(known("m0") && !known("m1"));
        assert_eq!(turn("m1", Some(1_000)), first);

        // Cancelled before it began: nothing found, and the machine stays.
        let cancelled = StopToken::default();
        cancelled.cancel();
        let (mut engine, budget) = engines.open(need("m1", auto(None))).unwrap();
        let found = engine.search(&game, budget, &cancelled);
        assert_eq!(found.unwrap_err(), SearchError::Cancelled);
        assert!(known("m1"));
    }

    #[test]
    fn the_player_and_the_match_decide_how_it_plays() {
        // With fewer nodes it could not check a glanced move, and would play none.
        let engines = TkEngines::with_budget(Budget::Nodes(NonZeroU64::new(20_000).unwrap()));
        let mut game = Game::new(Ruleset::CasualV1);
        for uci in ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"] {
            game.play(uci.parse().unwrap()).unwrap();
        }
        let turn = |match_id: &str, level, points, seed| {
            let purpose = Purpose::Machine(Opponent {
                level,
                rating: Rating::from_points(points),
                seed,
                used: None,
            });
            let (mut engine, budget) = engines.open(need(match_id, purpose)).unwrap();
            let found = engine.search(&game, budget, &StopToken::default());
            (found.unwrap().best, engine.used().unwrap().points())
        };
        let strength = |level, points| turn(&format!("{level:?} {points}"), level, points, 1).1;
        for level in [Level::Easy, Level::Medium, Level::Hard, Level::Auto] {
            assert!(strength(level, 700) < strength(level, 1_500), "{level:?}");
        }
        for points in [0, 3_000] {
            assert_eq!(strength(Level::Sovereign, points), Strength::FULL.points());
        }
        assert!(strength(Level::Easy, 1_500) < strength(Level::Medium, 1_500));
        assert!(strength(Level::Medium, 1_500) < strength(Level::Hard, 1_500));
        // The luck of the match decides when it only glances.
        let played = |seed| turn(&format!("seed {seed}"), Level::Easy, 400, seed).0;
        let first = played(0);
        assert!((1..40).any(|seed| played(seed) != first));
    }

    #[test]
    fn a_poisoned_seat_is_used_again() {
        let engines = TkEngines::with_budget(Budget::Nodes(NonZeroU64::new(2_000).unwrap()));
        let seat = engines.seat("m");
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = seat.lock();
            panic!("on purpose");
        }));
        assert!(seat.is_poisoned());
        let mut game = Game::new(Ruleset::CasualV1);
        game.play("e2e4".parse().unwrap()).unwrap();
        let (mut engine, budget) = engines.open(need("m", auto(None))).unwrap();
        let found = engine.search(&game, budget, &StopToken::default()).unwrap();
        assert!(game.position().is_legal(found.best.unwrap()));
    }
}
