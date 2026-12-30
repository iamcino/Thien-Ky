//! Choosing the strength of the machine for a player.
//!
//! A level names the share of the points the player should get, a win counting
//! as 100 and a draw as 50. The machine picks its strength for that from the
//! player's practice points. Only Sovereign holds nothing back and looks at
//! nobody's points.
//!
//! Easy, Medium and Hard keep one strength for the whole game. Auto starts the
//! same way and then follows what the player shows in this very game.
use crate::{judge::MOST, Slip, Strength};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Easy,
    Medium,
    Hard,
    /// Follows the player, and may well be harder than Hard for a strong one.
    Auto,
    /// Thiên Vương, Celestial Sovereign: full strength for everybody.
    Sovereign,
}

/// Practice points of somebody who has not played yet.
const START: i32 = 700;
/// Auto grants the most up to [`START`] and the least from here on.
const SEASONED: i32 = 2_100;

impl Level {
    pub const ALL: [Self; 5] = [
        Self::Easy,
        Self::Medium,
        Self::Hard,
        Self::Auto,
        Self::Sovereign,
    ];

    /// The share of the points, in percent, that a player with `points` should
    /// get. `None` when the level keeps to no share.
    pub fn wanted(self, points: i32) -> Option<u32> {
        match self {
            Self::Easy => Some(72),
            Self::Medium => Some(60),
            Self::Hard => Some(48),
            Self::Auto => {
                let seen = points.clamp(START, SEASONED) - START;
                Some(68 - (14 * seen / (SEASONED - START)) as u32)
            }
            Self::Sovereign => None,
        }
    }

    /// The strength to begin a game with.
    pub fn strength(self, rating: Rating) -> Strength {
        self.against(f64::from(rating.points()), rating.points())
    }

    /// The strength against somebody who plays at `shown` and is granted what
    /// belongs to `points`.
    fn against(self, shown: f64, points: i32) -> Strength {
        match self.wanted(points) {
            Some(wanted) => {
                let part = f64::from(wanted) / 100.0;
                let gap = 400.0 * (part / (1.0 - part)).log10();
                Strength::new((shown - gap).round() as i32)
            }
            None => Strength::FULL,
        }
    }

    /// The strength for the next move. `slips` are the player's moves of this game
    /// as [`crate::Judge`] reads them. Only Auto looks at them.
    ///
    /// The answer depends on nothing else, so it can be worked out again at any
    /// time, and storing it with the move is only for the record.
    pub fn next(self, rating: Rating, slips: &[Slip]) -> Strength {
        let start = self.strength(rating);
        if self != Self::Auto {
            return start;
        }
        let points = f64::from(rating.points());
        let usual = usual_loss(points);
        let (mut lost, mut weight) = (PRIOR * usual, PRIOR);
        let mut now = f64::from(start.points());
        for slip in slips {
            lost = lost * FADE + f64::from(slip.lost.clamp(0, MOST));
            weight = weight * FADE + 1.0;
            let shown = points + shown_by(lost / weight) - shown_by(usual);
            let goal = f64::from(self.against(shown, rating.points()).points());
            let goal = goal.clamp(
                f64::from(start.points()) - LOWER,
                f64::from(start.points()) + HIGHER,
            );
            // Somebody who gives points away and is still not worse needs no help.
            let least = if slip.before - slip.lost >= 0 {
                0.0
            } else {
                -DOWN
            };
            now += (goal - now).clamp(least, UP);
        }
        Strength::new(now.round() as i32)
    }
}

/// The usual loss counts like this many moves before the first one is seen.
const PRIOR: f64 = 8.0;
/// Each move counts this much less with every later one.
const FADE: f64 = 11.0 / 12.0;
/// Auto moves up or down by at most this much per move. Down is slower, so that
/// losing on purpose does not pay.
const UP: f64 = 40.0;
const DOWN: f64 = 20.0;
/// And never further than this from where the game began.
const HIGHER: f64 = 600.0;
const LOWER: f64 = 200.0;

/// What a machine of so many points loses per move by the count of
/// [`crate::Judge`], in centipawns. From `examples/losses.rs`.
const LOSSES: [(f64, f64); 5] = [
    (0.0, 57.0),
    (600.0, 32.0),
    (900.0, 20.0),
    (1200.0, 10.0),
    (1500.0, 6.0),
];

/// The loss per move to expect from somebody with so many points.
fn usual_loss(points: f64) -> f64 {
    along(LOSSES.iter().copied(), points)
}

/// The strength that such a loss per move speaks for.
fn shown_by(loss: f64) -> f64 {
    along(
        LOSSES.iter().rev().map(|&(points, loss)| (loss, points)),
        loss,
    )
}

/// Reads `x` off a line through `knots`, which ascend. Flat beyond both ends.
fn along(knots: impl Iterator<Item = (f64, f64)>, x: f64) -> f64 {
    let mut last: Option<(f64, f64)> = None;
    for (right, high) in knots {
        if x <= right {
            return match last {
                Some((left, low)) => low + (high - low) * (x - left) / (right - left),
                None => high,
            };
        }
        last = Some((right, high));
    }
    last.map_or(0.0, |(_, y)| y)
}

/// Practice points of a player against the machine, from finished games.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rating {
    points: f64,
    games: u32,
    /// Games won in a row, or lost in a row when negative.
    streak: i32,
}

impl Default for Rating {
    fn default() -> Self {
        Self::from_points(START)
    }
}

/// Nobody leaves this range, or somebody who only ever plays the weakest or the
/// strongest machine would drift away for good.
const RANGE: (f64, f64) = (-300.0, 3_000.0);
/// Twice what a win against an equal gains a seasoned player.
const STEADY: f64 = 48.0;
/// Added for the first game, less for every later one.
const QUICK: f64 = 900.0;
/// No game changes the points by more than this.
const LEAP: f64 = 250.0;

impl Rating {
    pub fn from_points(points: i32) -> Self {
        Self {
            points: f64::from(points).clamp(RANGE.0, RANGE.1),
            games: 0,
            streak: 0,
        }
    }

    pub fn points(self) -> i32 {
        self.points.round() as i32
    }

    pub fn games(self) -> u32 {
        self.games
    }

    /// After a game against a machine of strength `rival`, for Auto the mean of
    /// all its moves. `half` counts the half points the player got: 0, 1 or 2.
    ///
    /// The first games change much, to get near quickly. Later ones change
    /// little, unless a row of wins or losses shows that the points are far off.
    #[must_use]
    pub fn after(self, rival: Strength, half: u32) -> Self {
        let half = half.min(2);
        let expected = share(self.points - f64::from(rival.points()));
        let streak = match half {
            2 => self.streak.max(0) + 1,
            0 => self.streak.min(0) - 1,
            _ => 0,
        };
        let likely = if streak > 0 { expected } else { 1.0 - expected };
        let hurry = match likely.powi(streak.abs()) {
            ..0.03 => 4.0,
            ..0.1 => 2.0,
            _ => 1.0,
        };
        let step = STEADY * hurry + QUICK / f64::from(self.games.saturating_add(1));
        let change = step * (f64::from(half) / 2.0 - expected);
        Self {
            points: (self.points + change.clamp(-LEAP, LEAP)).clamp(RANGE.0, RANGE.1),
            games: self.games.saturating_add(1),
            streak,
        }
    }
}

/// Points expected per game with a lead of `gap`.
fn share(gap: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-gap / 400.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slips(count: usize, before: i32, lost: i32) -> Vec<Slip> {
        vec![Slip { before, lost }; count]
    }

    fn auto(points: i32, slips: &[Slip]) -> i32 {
        Level::Auto
            .next(Rating::from_points(points), slips)
            .points()
    }

    #[test]
    fn levels_are_in_order_for_everybody() {
        for points in (-300..=3_000).step_by(100) {
            let rating = Rating::from_points(points);
            let [easy, medium, hard, auto, sovereign] =
                Level::ALL.map(|level| level.strength(rating));
            assert!(easy <= medium && medium <= hard && hard <= sovereign);
            assert!(easy <= auto && auto <= hard);
            assert_eq!(sovereign, Strength::FULL);
        }
        let wanted = |points| Level::Auto.wanted(points);
        assert_eq!((wanted(0), wanted(START)), (Some(68), Some(68)));
        assert_eq!((wanted(SEASONED), wanted(9_000)), (Some(54), Some(54)));
    }

    #[test]
    fn only_auto_changes_during_a_game() {
        let rating = Rating::from_points(1_000);
        let well = slips(20, 0, 0);
        for level in Level::ALL {
            let changed = level.next(rating, &well) != level.strength(rating);
            assert_eq!(changed, level == Level::Auto, "{level:?}");
        }
    }

    #[test]
    fn auto_rises_past_hard_for_somebody_who_plays_well() {
        let rating = Rating::from_points(900);
        let hard = Level::Hard.strength(rating).points();
        assert!(auto(900, &[]) < hard);
        assert!(auto(900, &slips(15, 0, 4)) > hard);
    }

    #[test]
    fn auto_moves_step_by_step_and_stays_near_the_start() {
        for points in [0, 700, 1_200, 2_500] {
            let start = auto(points, &[]);
            let mut game = Vec::new();
            let mut last = start;
            for turn in 0..80 {
                // Swings between perfect and hopeless play every ten moves.
                let lost = if turn / 10 % 2 == 0 { 0 } else { MOST };
                game.push(Slip { before: -200, lost });
                let now = auto(points, &game);
                assert!((now - last).abs() <= UP as i32 + 1, "{last} to {now}");
                assert!(now >= start - LOWER as i32 - 1 && now <= start + HIGHER as i32 + 1);
                last = now;
            }
        }
    }

    #[test]
    fn auto_keeps_still_for_somebody_who_plays_as_usual() {
        for points in [0, 700, 1_200] {
            let usual = usual_loss(f64::from(points)).round() as i32;
            let now = auto(points, &slips(40, -50, usual));
            assert!((now - auto(points, &[])).abs() < 25, "{points}: {now}");
        }
    }

    #[test]
    fn losing_on_purpose_does_not_pay() {
        // Throwing points away while still ahead changes nothing.
        assert_eq!(auto(1_200, &slips(10, 400, 150)), auto(1_200, &[]));
        // Blunders at first, then play far above the points: soon above the start.
        let mut game = slips(6, -100, MOST);
        assert!(auto(1_200, &game) < auto(1_200, &[]));
        game.extend(slips(25, -300, 0));
        assert!(auto(1_200, &game) >= auto(1_200, &[]));
        // One blunder is one blunder, however large.
        let one = |lost| auto(1_200, &[Slip { before: -900, lost }]);
        assert_eq!(one(MOST), one(5_000));
    }

    #[test]
    fn points_find_the_player() {
        // Somebody who wins exactly as 1,300 points should, on Medium.
        let mut rating = Rating::default();
        let mut seed = 7u64;
        let (mut got, mut games) = (0, 0);
        for game in 0..400 {
            let machine = Level::Medium.strength(rating);
            seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
            let drawn = ((seed >> 40) % 1_000) as f64 / 1_000.0;
            let half = 2 * u32::from(drawn < share(1_300.0 - f64::from(machine.points())));
            rating = rating.after(machine, half);
            if game >= 50 {
                (got, games) = (got + half, games + 2);
            }
        }
        let percent = got * 100 / games;
        assert!((55..=65).contains(&percent), "{percent}%");
        assert!((1_150..=1_450).contains(&rating.points()), "{rating:?}");
        assert_eq!(rating.games(), 400);
    }

    #[test]
    fn a_line_through_knots() {
        assert_eq!(usual_loss(-500.0), 57.0);
        assert_eq!(usual_loss(750.0), 26.0);
        assert_eq!(usual_loss(5_000.0), 6.0);
        assert_eq!(shown_by(26.0), 750.0);
        assert_eq!((shown_by(0.0), shown_by(500.0)), (1_500.0, 0.0));
    }
}
