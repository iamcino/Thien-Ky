//! `scoring-1`: from what a move cost to a grade. Formulas only, no searching.
//! Grades of two versions never go into one sum, so change [`SCORING_VERSION`]
//! with any number here.
//!
//! The formulas come from `scoring.rs` of Dịch Trận (d11c2b2). The limits are set
//! anew, because a pawn here is worth 100.

pub const SCORING_VERSION: &str = "scoring-1";

/// A move that costs this much has 100/e, about 37, left of its quality.
const SCALE: f64 = 100.0;
/// Beyond this the game is clearly won. More of it does not count, so that nobody
/// loses points for the simpler way to win.
const DECIDED: i32 = 1_000;
/// Best moves beyond this, about a rook, come from games that are over in all but
/// name. Who is lost anyway loses nothing more by any move, so such moves would
/// only flatter.
const SETTLED: i32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grade {
    /// The only legal move.
    Forced,
    Best,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
    /// The search did not get far enough to say.
    Unclear,
}

/// What `played` costs against `best`, both seen from the player.
pub fn loss(best: i32, played: i32) -> i32 {
    let within = |value: i32| value.clamp(-DECIDED, DECIDED);
    (within(best) - within(played)).max(0)
}

/// Only while the game is open does a move tell how well somebody plays.
pub fn contested(best: i32) -> bool {
    best.abs() < SETTLED
}

/// From 100 for the best move down to 0.
pub fn move_quality(loss: u32) -> u8 {
    quality(f64::from(loss))
}

/// The quality of `moves` moves that cost `loss` together. This is the geometric
/// mean of their qualities, so easy moves do not hide a lost rook.
pub fn mean_quality(moves: u32, loss: u32) -> Option<u8> {
    (moves > 0).then(|| quality(f64::from(loss) / f64::from(moves)))
}

fn quality(loss: f64) -> u8 {
    (100.0 * (-loss / SCALE).exp()).round() as u8
}

/// A pawn is 100, a knight about 320.
pub fn grade(loss: i32) -> Grade {
    match loss {
        ..=10 => Grade::Best,
        11..=50 => Grade::Good,
        51..=120 => Grade::Inaccuracy,
        121..=280 => Grade::Mistake,
        _ => Grade::Blunder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_falls_with_loss() {
        assert_eq!([0, 50, 100, 2_000].map(move_quality), [100, 61, 37, 0]);
        assert_eq!(loss(30, 80), 0);
        assert_eq!(loss(4_000, 1_500), 0, "won either way");
        assert_eq!(loss(100, -4_000), 1_100);
        assert_eq!(grade(0), Grade::Best);
        assert_eq!(grade(320), Grade::Blunder);
    }

    #[test]
    fn easy_moves_do_not_hide_a_blunder() {
        assert_eq!(mean_quality(0, 0), None);
        assert_eq!(mean_quality(1, 50), Some(move_quality(50)));
        // Nine perfect moves and a lost rook would average 90.
        assert_eq!(mean_quality(10, 500), Some(61));
    }

    #[test]
    fn settled_positions_are_left_out() {
        assert!([-499, 0, 499].into_iter().all(contested));
        assert!(![-500, 500].into_iter().any(contested));
    }
}
