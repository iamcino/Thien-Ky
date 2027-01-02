//! How hard a puzzle is, by how much this engine has to look at.
use tk_rules::Position;
use tk_search_api::StopToken;

use super::{Difficulty, Solution};
use crate::{mate_distance, Finish, Limits, Line, Options, Report, Searcher};

/// An easy puzzle is never longer, even if the engine sees it at once.
const EASY_MOVES: u32 = 3;
const EASY: u64 = 1_000;
const MEDIUM: u64 = 10_000;

/// The nodes after which the engine first sees the answer, when it may look at
/// `most`: a first move of the solution, with a mate no longer than the puzzle asks
/// for. Another move or a longer mate is no answer. What it has found when the nodes
/// run out counts too, so with more of them it may see the same answer later. The
/// same on every computer.
pub fn effort(position: &Position, solution: &Solution, most: u64) -> Option<u64> {
    let keys = solution.answers(&[]);
    let plies = (2 * solution.moves()).saturating_sub(1);
    let mut seen = None;
    let mut look = |report: &Report| {
        let mates = report.value > 0 && mate_distance(report.value).is_some_and(|d| d <= plies);
        if mates && report.pv.first().is_some_and(|mv| keys.contains(mv)) {
            seen.get_or_insert(report.nodes);
        }
    };
    let limits = Limits {
        nodes: most,
        ..Limits::default()
    };
    let line = Line::new(position.clone());
    let mut searcher = Searcher::new(8 << 20);
    let stop = StopToken::default();
    let end = searcher.search(&line, None, limits, Options::default(), &stop, &mut look);
    if let Finish::Best { report, .. } = &end {
        look(report);
    }
    seen
}

/// Each level is a search of its own with just so many nodes, and the engine finds
/// the answer in it or does not. Counted in nodes, because their number grows with
/// the length of the line as well as with its turns: many replies, a quiet move, a
/// sacrifice.
pub fn rate(position: &Position, solution: &Solution) -> Difficulty {
    let finds = |nodes| effort(position, solution, nodes).is_some();
    if solution.moves() <= EASY_MOVES && finds(EASY) {
        Difficulty::Easy
    } else if finds(MEDIUM) {
        Difficulty::Medium
    } else {
        Difficulty::Hard
    }
}
