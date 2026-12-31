//! The Host: the one place that changes a match.
//!
//! It speaks wire v1 (`contracts/v1`), leaves every question of chess to
//! `tk-rules`, and stores each revision in SQLite before anyone sees it.
//!
//! * [`Host`]: the service, called with typed or JSON requests.
//! * [`wire`]: the messages.
//! * [`Engines`]: where an engine plugs in.
mod game;
mod search;
mod service;
mod store;
pub mod wire;

pub use search::{Engine, Engines, Need, Purpose};
pub use service::{Host, Pump, Reply, Time, MAX_WAITING};
pub use store::{Seats, StoreError};
