//! What each move of a player cost, seen by a small search of fixed size.
//!
//! Everything here follows from the moves of the game alone. So the same game
//! always gives the same reading, also after a move was taken back or the
//! program was started again.
use std::time::Duration;

use tk_protocol::Side;
use tk_search_api::StopToken;

use crate::{
    mate_distance,
    search::{Finish, Limits, Options, Searcher},
    watch::Watch,
    Line,
};

/// Nodes of each of the two searches a move is judged with.
const NODES: u64 = 6_000;
/// Reading one move takes somewhat longer than this. With less no new one is begun,
/// for a move cut short would read differently the next time.
const ONE: Duration = Duration::from_millis(3);
/// No move counts as costing more than this, so that one blunder is one blunder.
pub(crate) const MOST: i32 = 100;
/// Beyond this lead the rest of the game says little about either side.
const DECIDED: i32 = 700;

/// One move as the judge saw it, in centipawns for the side that moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slip {
    /// Score before the move.
    pub before: i32,
    /// What the move cost against the best one, from 0 to 100.
    pub lost: i32,
}

/// Remembers what it has read, so that a game that goes on costs little.
pub struct Judge {
    searcher: Searcher,
    /// The game read so far and the side that was watched.
    read: Option<(Line, Side)>,
    /// One for each move of that side, `None` for moves that say nothing.
    slips: Vec<Option<Slip>>,
}

impl Default for Judge {
    fn default() -> Self {
        Self::new()
    }
}

impl Judge {
    pub fn new() -> Self {
        Self {
            searcher: Searcher::new(1 << 18),
            read: None,
            slips: Vec::new(),
        }
    }

    /// Reads the moves of `side` in the game so far. `false` when `time` or `stop`
    /// ended it early; the next call goes on from there.
    pub fn read(
        &mut self,
        line: &Line,
        side: Side,
        time: Option<Duration>,
        stop: &StopToken,
    ) -> bool {
        let started = Watch::start();
        let over = || time.is_some_and(|time| started.elapsed() + ONE > time);
        let mut at = Line::new(line.start().clone());
        let known = match self.read.take() {
            Some((last, watched)) if watched == side && last.start() == line.start() => {
                let pairs = last.moves().iter().zip(line.moves());
                pairs.take_while(|(old, new)| old == new).count()
            }
            _ => 0,
        };
        let mut own = 0;
        for (ply, &mv) in line.moves().iter().enumerate() {
            if at.position().side_to_move() == side {
                if ply >= known {
                    self.slips.truncate(own);
                    let slip = if over() || stop.cancelled() {
                        None
                    } else {
                        Some(self.weigh(&at, mv, stop))
                    };
                    let Some(slip) = slip.filter(|_| !stop.cancelled()) else {
                        self.read = Some((at, side));
                        return false;
                    };
                    self.slips.push(slip);
                }
                own += 1;
            }
            if at.play(mv).is_err() {
                return false;
            }
        }
        self.slips.truncate(own);
        self.read = Some((at, side));
        true
    }

    /// Every telling move among those read so far.
    pub fn slips(&self) -> Vec<Slip> {
        self.slips.iter().flatten().copied().collect()
    }

    fn weigh(&mut self, line: &Line, played: tk_protocol::Move, stop: &StopToken) -> Option<Slip> {
        if line.position().legal_moves().len() < 2 {
            return None;
        }
        let (before, best) = self.score(line, None, stop)?;
        if before.abs() > DECIDED {
            return None;
        }
        let lost = if best == played {
            0
        } else {
            let (after, _) = self.score(line, Some(played), stop)?;
            (before - after).clamp(0, MOST)
        };
        Some(Slip { before, lost })
    }

    fn score(
        &mut self,
        line: &Line,
        only: Option<tk_protocol::Move>,
        stop: &StopToken,
    ) -> Option<(i32, tk_protocol::Move)> {
        let limits = Limits {
            nodes: NODES,
            ..Limits::default()
        };
        self.searcher.new_game();
        let only = only.map(|mv| [mv]);
        let only = only.as_ref().map(<[_; 1]>::as_slice);
        match self
            .searcher
            .search(line, only, limits, Options::default(), stop, |_| {})
        {
            Finish::Best { mv, report, .. } => {
                let value = match mate_distance(report.value) {
                    Some(_) => report.value.signum() * 10_000,
                    None => report.value,
                };
                Some((value, mv))
            }
            Finish::NoMove => None,
        }
    }
}
