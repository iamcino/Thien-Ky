//! How much of the clock to spend on one move.
use std::time::Duration;

/// The clock of the side to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub left: Duration,
    pub increment: Duration,
    /// Moves until more time is added, if the time control says so.
    pub moves_to_go: Option<u32>,
}

/// Time for one move, see `Limits::aim` and `Limits::time`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    pub aim: Duration,
    pub most: Duration,
}

/// Moves assumed to remain when the time control does not say.
const EXPECTED: u32 = 26;

impl Clock {
    /// `overhead` is what is lost between the engine and the clock on every move.
    /// Nothing returned here is ever longer than the time left less `overhead`,
    /// except that at least a millisecond is granted.
    pub fn share(&self, overhead: Duration) -> Share {
        let least = Duration::from_millis(1);
        let left = self.left.saturating_sub(overhead);
        // Some programs send 0 when there is no such control.
        let moves = match self.moves_to_go {
            None | Some(0) => EXPECTED,
            Some(moves) => moves.min(EXPECTED + 14),
        };
        // Every coming move also loses the overhead, so set it aside now.
        let spare = left.saturating_sub(overhead * (moves - 1).min(10));
        let aim = spare / moves + self.increment * 3 / 4;
        // The last move before new time may use nearly all, any other a part.
        let ceiling = if moves == 1 {
            left * 9 / 10
        } else {
            left * 2 / 5
        };
        let most = (aim * 4).min(ceiling).max(least);
        Share {
            aim: (aim * 7 / 10).clamp(least, most),
            most,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn never_asks_for_more_than_is_left() {
        for left in [0, 1, 5, 20, 31, 100, 999, 60_000, 10_000_000, u64::MAX / 4] {
            for increment in [0, 1, 100, 60_000, 10_000_000] {
                for moves_to_go in [None, Some(0), Some(1), Some(2), Some(40), Some(u32::MAX)] {
                    for overhead in [0, 10, 500] {
                        let clock = Clock {
                            left: ms(left),
                            increment: ms(increment),
                            moves_to_go,
                        };
                        let share = clock.share(ms(overhead));
                        assert!(share.aim <= share.most, "{clock:?}");
                        assert!(
                            share.most <= ms(left.saturating_sub(overhead).max(1)),
                            "{clock:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn spends_more_when_new_time_is_near() {
        let share = |moves_to_go| {
            Clock {
                left: ms(60_000),
                increment: ms(0),
                moves_to_go,
            }
            .share(ms(20))
        };
        assert!(share(Some(1)).most > share(Some(5)).most);
        assert!(share(Some(5)).aim > share(None).aim);
        assert!(share(Some(40)).aim < share(None).aim);
        assert!(share(Some(1)).most > ms(40_000));
    }

    #[test]
    fn increment_and_overhead_count() {
        let share = |left, increment, overhead| {
            Clock {
                left: ms(left),
                increment: ms(increment),
                moves_to_go: None,
            }
            .share(ms(overhead))
        };
        assert!(share(60_000, 1_000, 0).aim >= share(60_000, 0, 0).aim + ms(500));
        // Ten more moves will each lose the overhead too.
        assert!(share(3_000, 0, 200).aim < share(2_800, 0, 0).aim / 2);
        let plain = share(60_000, 0, 0);
        assert!(plain.most >= plain.aim * 3, "room for a hard move");
        // Between a sixtieth and a twentieth of the clock.
        assert!((ms(1_000)..ms(3_000)).contains(&plain.aim));
    }

    #[test]
    fn no_moves_to_go_is_no_control() {
        let share = |moves_to_go| {
            Clock {
                left: ms(10_000),
                increment: ms(0),
                moves_to_go,
            }
            .share(ms(20))
        };
        assert_eq!(share(Some(0)), share(None));
        assert!(share(Some(1)).most > share(None).most);
    }

    /// With an increment no game runs dry, even when every move takes all it may.
    /// Without one the least time of a millisecond per move ends a game at last.
    #[test]
    fn a_long_game_keeps_some_time() {
        let turns = |left, increment| {
            let mut left = ms(left);
            for turn in 0..300 {
                let share = Clock {
                    left,
                    increment: ms(increment),
                    moves_to_go: None,
                }
                .share(ms(0));
                if share.most >= left {
                    return turn;
                }
                left = left - share.most + ms(increment);
            }
            300
        };
        assert_eq!(turns(10_000, 100), 300);
        assert_eq!(turns(300, 10), 300);
        // At the usual pace, a fifth of the most, that is over a hundred moves.
        assert!(turns(1_000, 0) > 30 && turns(60_000, 0) > 55);
    }
}
