//! The seam to the Host: one engine behind `tk-search-api`.
use std::time::Duration;

use tk_protocol::Move;
use tk_rules::{opponent, Game};
use tk_search_api::{Budget, Score, SearchEngine, SearchError, StopToken};

use crate::{
    has_clock, mate_distance, search::mix, watch::Watch, Finish, Judge, Level, Limits, Line,
    Options, Rating, Rival, Searcher, Strength,
};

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
        // Empty once the game is over, one move when a claim made it binding.
        let roots = game.legal_moves();
        let line = Line::from(game);
        let limits = limits(budget, self.threads)?;
        let finish = self
            .searcher
            .search(&line, Some(&roots), limits, self.options, stop, |_| {});
        Ok(report(game, finish))
    }
}

/// Nodes for a move when the cancel came before the search.
const OWED: u64 = 2_000;

/// Plays against a person: at the strength of its level, with style, and as Auto
/// following the player through the game.
///
/// Keep one for each game. Its strength follows from the game, the level and the
/// rating. A new one made later has to read the whole game again for that, so give
/// it the strength stored last with [`Self::resume`], or Auto may start over for a
/// few moves. Its style then has to get to know the other side again.
pub struct Machine {
    rival: Rival,
    judge: Judge,
    level: Level,
    rating: Rating,
    seed: u64,
    threads: usize,
    used: Option<Strength>,
}

impl Machine {
    /// `table_bytes` limits the transposition table. `rating` is the player's as
    /// the game began, and `seed` belongs to the game.
    pub fn new(table_bytes: usize, level: Level, rating: Rating, seed: u64) -> Self {
        Self {
            rival: Rival::new(table_bytes),
            judge: Judge::new(),
            level,
            rating,
            seed,
            threads: 1,
            used: None,
        }
    }

    /// Only full strength uses more than one thread, and then results depend on
    /// timing.
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }

    /// Goes on with a game after a restart. `used` is the strength stored with the
    /// last move of the machine. It holds until the game has been read again.
    #[must_use]
    pub fn resume(mut self, used: Strength) -> Self {
        self.used = Some(used);
        self
    }

    /// The strength of the last move, to be stored with it. With too little time
    /// the machine may play worse than this.
    pub fn used(&self) -> Option<Strength> {
        self.used
    }
}

impl SearchEngine for Machine {
    type Position = Game;
    type Move = Move;

    /// As [`Player`]. The strength may end the search long before the budget does.
    /// Nodes spent on reading the player do not count against a budget in nodes.
    fn search(
        &mut self,
        game: &Game,
        budget: Budget,
        stop: &StopToken,
    ) -> Result<tk_search_api::Report<Move>, SearchError> {
        if stop.cancelled() {
            return Err(SearchError::Cancelled);
        }
        let started = Watch::start();
        let mut limits = limits(budget, self.threads)?;
        let line = Line::from(game);
        let roots = game.legal_moves();
        if roots.is_empty() {
            return Ok(report(game, Finish::NoMove));
        }
        let mut strength = self.level.strength(self.rating);
        if self.level == Level::Auto {
            let player = opponent(line.position().side_to_move());
            // A long game that is new to this machine takes a while to read. Most of
            // the time belongs to the move.
            let time = limits.time.map(|time| time / 3);
            let whole = self.judge.read(&line, player, time, stop);
            if whole {
                strength = self.level.next(self.rating, &self.judge.slips());
            } else if let Some(used) = self.used {
                strength = used;
            }
        }
        self.used = Some(strength);
        let options = with_style(self.seed);
        // Reading the player also took time from this move.
        limits.time = limits
            .time
            .map(|time| time.saturating_sub(started.elapsed()));
        if stop.cancelled() {
            // Nothing was searched yet, but a move is owed. This takes a few
            // milliseconds and nothing that waits for the cancel notices. Starting
            // threads would take longer than that.
            let owed = Limits {
                nodes: limits.nodes.min(OWED),
                threads: 1,
                ..limits
            };
            let finish = self.rival.quick(&line, &roots, owed);
            let mut report = report(game, finish);
            report.stopped = true;
            return Ok(report);
        }
        let finish = self.rival.choose(
            &line,
            Some(&roots),
            strength,
            self.seed,
            limits,
            options,
            stop,
            |_| {},
        );
        Ok(report(game, finish))
    }
}

/// How the machine searches in the game of this seed.
fn with_style(seed: u64) -> Options {
    let mut options = Options::default();
    options.tune = options.tune.cunning();
    options.tune.luck = (mix(seed) % 1_000_000) as i32;
    options
}

fn limits(budget: Budget, threads: usize) -> Result<Limits, SearchError> {
    let mut limits = Limits {
        threads,
        ..Limits::default()
    };
    match budget {
        Budget::Nodes(nodes) => limits.nodes = nodes.get(),
        Budget::Millis(_) if !has_clock() => return Err(SearchError::Unavailable),
        Budget::Millis(ms) => limits.time = Some(Duration::from_millis(ms.get())),
    }
    Ok(limits)
}

fn report(game: &Game, finish: Finish) -> tk_search_api::Report<Move> {
    let empty = tk_search_api::Report {
        best: None,
        pv: Vec::new(),
        score: None,
        nodes: 0,
        depth: 0,
        stopped: false,
        model_id: MODEL.to_owned(),
    };
    match finish {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_machine_has_style() {
        assert_eq!(Player::new(1 << 20).options.tune.style, 0);
        let (one, other) = (with_style(1).tune, with_style(2).tune);
        assert!(one.style > 0 && one.luck != other.luck);
    }
}
