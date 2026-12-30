//! Clock arithmetic. The Host owns the time source and reports elapsed time.
use tk_protocol::{Clock, Side};

use crate::{opponent, zobrist::side_index};

/// One time budget per player with an optional increment per completed move.
/// Multi-period controls (40 moves in 90 minutes, then more) are not modelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameClock {
    left: [u64; 2],
    increment: u64,
    running: Option<Side>,
}

impl GameClock {
    /// Stopped, with `initial_ms` for each side.
    pub fn new(initial_ms: u64, increment_ms: u64) -> Self {
        Self {
            left: [initial_ms; 2],
            increment: increment_ms,
            running: None,
        }
    }

    pub fn restore(clock: Clock, increment_ms: u64) -> Self {
        Self {
            left: [clock.white_ms, clock.black_ms],
            increment: increment_ms,
            running: clock.running,
        }
    }

    pub fn left(&self, side: Side) -> u64 {
        self.left[side_index(side)]
    }

    pub fn start(&mut self, side: Side) {
        self.running = Some(side);
    }

    pub fn pause(&mut self) {
        self.running = None;
    }

    /// Charges elapsed time to the running side. Returns that side if its flag
    /// has fallen, which happens at exactly zero.
    pub fn elapse(&mut self, ms: u64) -> Option<Side> {
        let side = self.running?;
        let left = &mut self.left[side_index(side)];
        *left = left.saturating_sub(ms);
        (*left == 0).then_some(side)
    }

    /// Completes a move: adds the increment and starts the other side.
    /// Does nothing when stopped or when the running flag has fallen.
    pub fn press(&mut self) -> bool {
        let Some(side) = self.running else {
            return false;
        };
        let left = &mut self.left[side_index(side)];
        if *left == 0 {
            return false;
        }
        *left = left.saturating_add(self.increment);
        self.running = Some(opponent(side));
        true
    }

    /// For arbiter adjustments such as Article 9.5.3.
    pub fn add(&mut self, side: Side, ms: u64) {
        let left = &mut self.left[side_index(side)];
        *left = left.saturating_add(ms);
    }
}

impl From<&GameClock> for Clock {
    fn from(c: &GameClock) -> Self {
        Self {
            white_ms: c.left[0],
            black_ms: c.left[1],
            running: c.running,
        }
    }
}
