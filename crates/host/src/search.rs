//! Where an engine plugs in. Without one the Host never fakes it: machine games
//! and hints then answer `unavailable`.
//!
//! [`Searches`] is all that the Host itself knows. Where there are threads, each
//! search gets its own and runs on an engine from [`Engines`]. A browser has to
//! hand its searches to another Worker instead.
use std::{sync::Arc, thread};

use tk_engine::{Rating, Strength};
use tk_protocol::{Clock, Move};
use tk_rules::Game;
use tk_search_api::{Budget, Report, SearchEngine, StopToken};

use crate::wire::Level;

/// Gets the whole game, because repetition needs its history.
pub trait Thinker: SearchEngine<Position = Game, Move = Move> + Send {
    /// How strongly the move just found was played, to be stored with it.
    fn used(&self) -> Option<Strength> {
        None
    }
}

pub type Engine = Box<dyn Thinker>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Purpose {
    /// The machine's own move.
    Machine(Opponent),
    Hint,
}

/// How the machine should play in one match.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opponent {
    pub level: Level,
    /// The player's practice points as the match began.
    pub rating: Rating,
    /// Belongs to the match and never changes.
    pub seed: u64,
    /// The strength stored with the machine's latest move.
    pub used: Option<Strength>,
}

#[derive(Debug, Clone)]
pub struct Need {
    pub purpose: Purpose,
    pub match_id: String,
    /// Time left as the search starts, and the increment.
    pub clock: Option<(Clock, u64)>,
}

/// Chooses engine, strength and budget. Called on the Host's own thread, so it
/// must return quickly; heavy loading belongs into the engine's `search`.
pub trait Engines: Send + Sync {
    fn open(&self, need: Need) -> Option<(Engine, Budget)>;

    /// The Host has no use for what was kept for this match any more: it is over,
    /// deleted, or nobody has asked for it in a long time.
    fn forget(&self, _match_id: &str) {}
}

/// Runs the Host's searches somewhere else than on the Host's own thread, which
/// calls this. So it must return quickly.
pub trait Searches: Send + Sync {
    /// Starts a search for the side to move in `game` and returns what cancels
    /// it. `None` if none can start now: a hint is then `unavailable`, and for
    /// the machine's move the Host tries again a second later.
    fn start(&self, need: Need, game: &Game, done: Done) -> Option<Cancel>;

    /// See [`Engines::forget`].
    fn forget(&self, _match_id: &str) {}
}

/// Tells a search that nobody wants its result any more. Called at most once,
/// perhaps after the search has ended, and on the Host's own thread. The search
/// counts as running until its [`Done`] is used or dropped.
pub type Cancel = Box<dyn Fn() + Send>;

/// Takes what a search found back to the Host, from any thread. Dropping it
/// says that the search failed, so a search that got lost holds nothing up.
pub struct Done(Option<Box<dyn FnOnce(Option<Found>) + Send>>);

impl Done {
    pub(crate) fn new(tell: impl FnOnce(Option<Found>) + Send + 'static) -> Self {
        Self(Some(Box::new(tell)))
    }

    /// The rules still decide whether the move counts.
    pub fn found(mut self, found: Found) {
        self.tell(Some(found));
    }

    fn tell(&mut self, found: Option<Found>) {
        if let Some(tell) = self.0.take() {
            tell(found);
        }
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        self.tell(None);
    }
}

/// Each search on a thread of its own.
pub(crate) struct Threads(pub Arc<dyn Engines>);

impl Searches for Threads {
    fn start(&self, need: Need, game: &Game, done: Done) -> Option<Cancel> {
        let (engine, budget) = self.0.open(need)?;
        let (game, stop) = (game.clone(), StopToken::default());
        let token = stop.clone();
        thread::Builder::new()
            .name("tk-search".to_owned())
            .stack_size(tk_engine::STACK)
            .spawn(move || {
                if let Some(found) = run(engine, &game, budget, &token) {
                    done.found(found);
                }
            })
            .ok()?;
        Some(Box::new(move || stop.cancel()))
    }

    fn forget(&self, match_id: &str) {
        self.0.forget(match_id);
    }
}

/// What a search found.
#[derive(Debug, Clone)]
pub struct Found {
    pub report: Report<Move>,
    /// See [`Thinker::used`].
    pub used: Option<Strength>,
}

/// `None` when the search failed, whatever the reason.
fn run(mut engine: Engine, game: &Game, budget: Budget, stop: &StopToken) -> Option<Found> {
    let search = std::panic::AssertUnwindSafe(|| {
        let report = engine.search(game, budget, stop).ok()?;
        Some(Found {
            report,
            used: engine.used(),
        })
    });
    std::panic::catch_unwind(search).ok().flatten()
}
