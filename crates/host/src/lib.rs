//! The Host: the one place that changes a match.
//!
//! It speaks wire v1 (`contracts/v1`), leaves every question of chess to
//! `tk-rules`, and stores each revision in SQLite before anyone sees it.
//!
//! * [`Host`]: the service, called with typed or JSON requests.
//! * [`wire`]: the messages.
//! * [`Engines`]: where an engine plugs in; [`TkEngines`] is the project's own.
//! * [`Pump`] and [`Searches`]: the same Host where there are no threads.
mod engine;
mod game;
mod saved;
mod search;
mod service;
mod store;
pub mod wire;

pub use engine::TkEngines;
pub use saved::{Loaded, Saving, Sorted};
pub use search::{
    Cancel, Done, Engine, Engines, Found, Need, Opponent, Purpose, Searches, Thinker,
};
pub use service::{
    AdminReply, Host, LoadReply, Log, Pump, Reply, SaveReply, Setup, Time, MAX_WAITING,
};
pub use store::{Backup, Seats, StoreError};
