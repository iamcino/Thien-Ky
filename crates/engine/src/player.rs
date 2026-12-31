//! The seam to the Host: one engine behind `tk-search-api`.
use std::time::Duration;

use tk_protocol::Move;
use tk_rules::Game;
use tk_search_api::{Budget, Score, SearchEngine, SearchError, StopToken};

use crate::{has_clock, mate_distance, Finish, Limits, Line, Options, Searcher};

/// Names the evaluation and search in every report. Change it with either.
pub const MODEL: &str = "tk-classic-2";

/// `MateIn` counts moves of the side that mates: 1 is mate with the next move.
/// Negative when the side to move is the one being mated, and `MateIn(0)` when
/// it already is.
pub fn score(value: i32) -> Score {
    match mate_distance(value) {
        Some(plies) if value > 0 => Score::MateIn(plies.div_ceil(2) as i32),
        Some(plies) => Score::MateIn(-(plies as i32 / 2)),
        None => Score::Centipawns(value),
    }
}

/// Plays with full strength within its budget.
pub struct Player {
    searcher: Searcher,
    options: Options,
    threads: usize,
}

impl Player {
    /// `table_bytes` limits the transposition table.
    pub fn new(table_bytes: usize) -> Self {
        Self {
            searcher: Searcher::new(table_bytes),
            options: Options::default(),
            threads: 1,
        }
    }

    /// More than one thread makes results depend on timing.
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }
}

impl SearchEngine for Player {
    type Position = Game;
    type Move = Move;

    /// A finished game has no best move. `Cancelled` only when the token was set
    /// before the search began; later the best move so far comes back with
    /// `stopped` set. `Unavailable` for a budget in time where there is no clock,
    /// see [`crate::use_clock`].
    fn search(
        &mut self,
        game: &Game,
        budget: Budget,
        stop: &StopToken,
    ) -> Result<tk_search_api::Report<Move>, SearchError> {
        if stop.cancelled() {
            return Err(SearchError::Cancelled);
        }
        let mut limits = Limits {
            threads: self.threads,
            ..Limits::default()
        };
        match budget {
            Budget::Nodes(nodes) => limits.nodes = nodes.get(),
            Budget::Millis(_) if !has_clock() => return Err(SearchError::Unavailable),
            Budget::Millis(ms) => limits.time = Some(Duration::from_millis(ms.get())),
        }
        let empty = tk_search_api::Report {
            best: None,
            pv: Vec::new(),
            score: None,
            nodes: 0,
            depth: 0,
            stopped: false,
            model_id: MODEL.to_owned(),
        };
        // Empty once the game is over, one move when a claim made it binding.
        let roots = game.legal_moves();
        let line = Line::from(game);
        let finish = self
            .searcher
            .search(&line, Some(&roots), limits, self.options, stop, |_| {});
        Ok(match finish {
            Finish::NoMove => {
                let position = game.position();
                tk_search_api::Report {
                    score: if position.is_checkmate() {
                        Some(Score::MateIn(0))
                    } else if position.is_stalemate() {
                        Some(Score::Centipawns(0))
                    } else {
                        None
                    },
                    ..empty
                }
            }
            Finish::Best {
                mv,
                report,
                cancelled,
            } => tk_search_api::Report {
                best: Some(mv),
                pv: report.pv,
                score: Some(score(report.value)),
                nodes: report.nodes,
                depth: report.depth as u16,
                stopped: cancelled,
                ..empty
            },
        })
    }
}
