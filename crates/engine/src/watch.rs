//! Where the engine gets the time from.
//!
//! Most systems have a clock of their own. WebAssembly in a browser has none, and
//! asking the standard library for the time there ends the program. So all of the
//! engine reads the time here, and a program for the browser hands in its clock.
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

/// Tells the time passed since some moment that never changes.
pub type Now = fn() -> Duration;

/// Whether the standard library can tell the time on this system.
const SYSTEM: bool = !cfg!(all(target_family = "wasm", target_os = "unknown"));

static GIVEN: OnceLock<Now> = OnceLock::new();

/// Reads the time from `now` from here on, in the whole program. `false` when
/// another clock was given before, which then stays.
///
/// In a browser this must come before the first search with a limit in time.
pub fn use_clock(now: Now) -> bool {
    GIVEN.set(now).is_ok()
}

/// Whether limits in time can be kept.
pub fn has_clock() -> bool {
    SYSTEM || GIVEN.get().is_some()
}

/// Runs from the moment it is started. Never fails, also without a clock.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Watch {
    System(Instant),
    Given(Now, Duration),
    None,
}

impl Watch {
    pub(crate) fn start() -> Self {
        match GIVEN.get() {
            Some(&now) => Self::Given(now, now()),
            None if SYSTEM => Self::System(Instant::now()),
            None => Self::None,
        }
    }

    /// Zero without a clock.
    pub(crate) fn elapsed(self) -> Duration {
        match self {
            Self::System(started) => started.elapsed(),
            Self::Given(now, started) => now().saturating_sub(started),
            Self::None => Duration::ZERO,
        }
    }

    /// Whether `limit` has passed. Without a clock it always has: a search that
    /// cannot tell the time must not go on for ever.
    pub(crate) fn passed(self, limit: Duration) -> bool {
        matches!(self, Self::None) || self.elapsed() >= limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_clock_every_limit_has_passed() {
        assert!(Watch::None.passed(Duration::MAX));
        assert_eq!(Watch::None.elapsed(), Duration::ZERO);
    }

    #[test]
    fn a_clock_that_goes_back_does_no_harm() {
        let watch = Watch::Given(|| Duration::from_secs(3), Duration::from_secs(5));
        assert_eq!(watch.elapsed(), Duration::ZERO);
        assert!(!watch.passed(Duration::from_millis(1)));
        let watch = Watch::Given(|| Duration::from_secs(9), Duration::from_secs(5));
        assert_eq!(watch.elapsed(), Duration::from_secs(4));
        assert!(watch.passed(Duration::from_secs(4)));
    }
}
