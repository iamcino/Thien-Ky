//! Where an engine plugs in. Without an [`Engines`] the Host never fakes one:
//! machine games and hints then answer `unavailable`.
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

pub(crate) struct Found {
    pub report: Report<Move>,
    pub used: Option<Strength>,
}

/// `None` when the search failed, whatever the reason.
pub(crate) fn run(
    mut engine: Engine,
    game: &Game,
    budget: Budget,
    stop: &StopToken,
) -> Option<Found> {
    let search = std::panic::AssertUnwindSafe(|| {
        let report = engine.search(game, budget, stop).ok()?;
        Some(Found {
            report,
            used: engine.used(),
        })
    });
    std::panic::catch_unwind(search).ok().flatten()
}
