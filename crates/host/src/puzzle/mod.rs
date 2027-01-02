//! Puzzles: a second kind of match, by `contracts/puzzle-v1`. One player, no clock
//! and nothing to wait for, because each puzzle comes with its whole solution.
//!
//! * [`catalogue`]: which puzzles there are, and lists of them.
//! * [`attempt`]: what happens to one. Nothing else decides about moves and points.
//! * [`table`]: what is stored.
//! * [`desk`]: answers the requests.
//! * [`file`]: lines in a file of saved matches.
pub(crate) mod attempt;
pub(crate) mod catalogue;
pub(crate) mod desk;
pub(crate) mod file;
pub(crate) mod table;

pub use catalogue::Puzzles;
