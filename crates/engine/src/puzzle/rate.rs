//! How hard a puzzle is, by how much this engine has to look at.
use tk_rules::Position;
use tk_search_api::StopToken;

use super::Difficulty;
use crate::{mate_distance, Finish, Limits, Line, Options, Report, Searcher};

/// An easy puzzle is never longer, even if the engine sees it at once.
const EASY_MOVES: u32 = 3;
const EASY: u64 = 1_000;
const MEDIUM: u64 = 10_000;

/// The nodes after which the engine first sees that the side to move mates, if
/// `most` are enough. The same on every computer.
pub fn effort(position: &Position, most: u64) -> Option<u64> {
    let mut seen = None;
    let mut look = |report: &Report| {
        if report.value > 0 && mate_distance(report.value).is_some() {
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

/// Counted in nodes, because their number grows with the length of the line as well
/// as with its turns: many replies, a quiet move, a sacrifice.
pub fn rate(position: &Position, moves: u32) -> Difficulty {
    match effort(position, MEDIUM) {
        Some(nodes) if nodes <= EASY && moves <= EASY_MOVES => Difficulty::Easy,
        Some(_) => Difficulty::Medium,
        None => Difficulty::Hard,
    }
}
