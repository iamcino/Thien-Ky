//! Where an engine plugs in. The Host brings none and never fakes one: without
//! an [`Engines`], machine games and hints answer `unavailable`.
use tk_protocol::{Clock, Move};
use tk_rules::Game;
use tk_search_api::{Budget, Report, SearchEngine, StopToken};

use crate::wire::Level;

/// Gets the whole game, because repetition needs its history.
pub type Engine = Box<dyn SearchEngine<Position = Game, Move = Move> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Machine(Level),
    Hint,
}

#[derive(Debug, Clone, Copy)]
pub struct Need {
    pub purpose: Purpose,
    /// Time left as the search starts, and the increment.
    pub clock: Option<(Clock, u64)>,
}

/// Chooses engine, strength and budget. Called on the Host's own thread, so it
/// must return quickly; heavy loading belongs into the engine's `search`.
pub trait Engines: Send + Sync {
    fn open(&self, need: Need) -> Option<(Engine, Budget)>;
}

/// `None` when the search failed, whatever the reason.
pub(crate) fn run(
    mut engine: Engine,
    game: &Game,
    budget: Budget,
    stop: &StopToken,
) -> Option<Report<Move>> {
    let search = std::panic::AssertUnwindSafe(|| engine.search(game, budget, stop).ok());
    std::panic::catch_unwind(search).ok().flatten()
}
