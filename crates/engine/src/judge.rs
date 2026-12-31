//! What each move of a player cost, seen by a small search of fixed size.
//!
//! Everything here follows from the moves of the game alone. So the same game
//! always gives the same reading, also after a move was taken back or the
//! program was started again.
use std::time::Duration;

use tk_protocol::{Move, Side};
use tk_search_api::StopToken;

use crate::{
    mate_distance,
    search::{Finish, Limits, Options, Searcher},
    watch::Watch,
    Line,
};

/// Nodes of each of the two searches a move is judged with.
const NODES: u64 = 6_000;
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
    /// The first of the two searches for the move where reading stopped: the plies
    /// before it, the best score there and the best move. On a slow machine every
    /// call then gets at least one search further.
    begun: Option<(usize, Best)>,
}

type Best = (i32, Move);

/// Time or patience ran out during a search. What it had found by then would be
/// something else the next time, so it is thrown away.
struct Cut;

/// Until when to read, and what else stops it.
struct Until<'a> {
    started: Watch,
    time: Option<Duration>,
    stop: &'a StopToken,
}

impl Until<'_> {
    fn over(&self) -> bool {
        self.stop.cancelled() || self.time.is_some_and(|time| self.started.passed(time))
    }

    fn left(&self) -> Option<Duration> {
        self.time
            .map(|time| time.saturating_sub(self.started.elapsed()))
    }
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
            begun: None,
        }
    }

    /// Reads the moves of `side` in the game so far. `false` when `time` or `stop`
    /// ended it early; the next call goes on from there, and comes to the same as
    /// reading at one go. `time` is kept also within a move. One search has to fit
    /// in it, or reading never gets any further.
    pub fn read(
        &mut self,
        line: &Line,
        side: Side,
        time: Option<Duration>,
        stop: &StopToken,
    ) -> bool {
        let until = Until {
            started: Watch::start(),
            time,
            stop,
        };
        let mut at = Line::new(line.start().clone());
        let known = match self.read.take() {
            Some((last, watched)) if watched == side && last.start() == line.start() => {
                let pairs = last.moves().iter().zip(line.moves());
                pairs.take_while(|(old, new)| old == new).count()
            }
            _ => 0,
        };
        // The first search asked about the position before the move, so it holds
        // also when another move was played there since.
        let mut begun = self.begun.take().filter(|&(plies, _)| plies <= known);
        let mut own = 0;
        for (ply, &mv) in line.moves().iter().enumerate() {
            if at.position().side_to_move() == side {
                if ply >= known {
                    self.slips.truncate(own);
                    let first = begun.take().filter(|&(plies, _)| plies == ply);
                    let Ok(slip) = self.weigh(&at, mv, first.map(|(_, best)| best), &until) else {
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

    /// `first` is the result of the first search when that one was done before.
    fn weigh(
        &mut self,
        line: &Line,
        played: Move,
        first: Option<Best>,
        until: &Until,
    ) -> Result<Option<Slip>, Cut> {
        if line.position().legal_moves().len() < 2 {
            return Ok(None);
        }
        let (before, best) = match first {
            Some(first) => first,
            None => self.score(line, None, until)?,
        };
        if before.abs() > DECIDED {
            return Ok(None);
        }
        let lost = if best == played {
            0
        } else {
            let Ok((after, _)) = self.score(line, Some(played), until) else {
                self.begun = Some((line.moves().len(), (before, best)));
                return Err(Cut);
            };
            (before - after).clamp(0, MOST)
        };
        Ok(Some(Slip { before, lost }))
    }

    fn score(&mut self, line: &Line, only: Option<Move>, until: &Until) -> Result<Best, Cut> {
        if until.over() {
            return Err(Cut);
        }
        let limits = Limits {
            nodes: NODES,
            time: until.left(),
            ..Limits::default()
        };
        self.searcher.new_game();
        let only = only.map(|mv| [mv]);
        let only = only.as_ref().map(<[_; 1]>::as_slice);
        let finish =
            self.searcher
                .search(line, only, limits, Options::default(), until.stop, |_| {});
        match finish {
            Finish::Best { mv, report, .. } if !until.over() => {
                let value = match mate_distance(report.value) {
                    Some(_) => report.value.signum() * 10_000,
                    None => report.value,
                };
                Ok((value, mv))
            }
            _ => Err(Cut),
        }
    }
}
