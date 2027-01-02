//! Playing at the strength of a person, and choosing that strength.
//!
//! A weaker machine is still the whole engine. It thinks less, and now and then
//! it glances like a person does: a few plies, then it moves. A glanced move is
//! checked again by the engine and may lose only so much: never a piece for
//! nothing, and never all of a clear lead in one move. So a person gets chances,
//! not gifts.
//!
//! Strength is counted in practice points on this machine, measured by self-play.
//! 400 points are about ten wins to one loss. They are not Elo.
//!
//! The scheme and the shape of these numbers come from `gentle.rs` and `level.rs`
//! of Dịch Trận (d11c2b2). The scale is measured anew for chess, the limits on a
//! glanced move are tighter, and [`Auto`] adjusting during a game is new.
use tk_protocol::Move;
use tk_search_api::StopToken;

use crate::{
    mate_distance,
    search::{mix, Finish, Limits, Options, Report, Searcher},
    watch::Watch,
    Book, Line, Style,
};

/// How strong the machine plays, in practice points. [`Strength::FULL`] holds
/// nothing back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Strength(u16);

/// Practice points at notch 0, 200, 400 and so on, see [`Manner::at`]. Measured by
/// matches between neighbours up to 1600, the last two only continued from there.
const KNOTS: [u16; 11] = [0, 98, 176, 319, 516, 819, 1188, 1565, 1972, 2300, 2570];
const STEP: u32 = 200;

impl Strength {
    pub const FULL: Self = Self(KNOTS[KNOTS.len() - 1]);

    /// The nearest strength there is.
    pub fn new(points: i32) -> Self {
        Self(points.clamp(0, i32::from(Self::FULL.0)) as u16)
    }

    pub fn points(self) -> i32 {
        i32::from(self.0)
    }

    /// How to play at this strength, `None` with full strength.
    pub fn manner(self) -> Option<Manner> {
        let above = KNOTS.iter().position(|&knot| knot > self.0)?;
        let low = above.saturating_sub(1);
        let (from, to) = (u32::from(KNOTS[low]), u32::from(KNOTS[above]));
        let part = u32::from(self.0).saturating_sub(from) * STEP / (to - from).max(1);
        Some(Manner::at(low as u32 * STEP + part))
    }
}

/// How the machine plays at one strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manner {
    pub nodes: u64,
    /// Thousandths of the moves that are only glanced at.
    pub lapse: u32,
    /// A glance looks at most this many hundredths of a ply ahead, at least one ply.
    pub glance: u32,
    /// Thousandths of the glances that follow exchanges to their end.
    pub trades: u32,
    /// Thousandths of the glances that take any move that comes to mind.
    pub whim: u32,
    /// A glanced move may lose at most this many centipawns.
    pub slack: i32,
}

/// Below this notch the machine is for people who have just learnt the moves.
const LOW: u32 = 400;
/// Less than a knight or a bishop, so that no glance gives a piece away.
const MOST_SLACK: i32 = 220;
/// From here on a game counts as won,
const WON: i32 = 150;
/// and a glanced move must keep at least this much of it.
const KEPT: i32 = 60;
/// Nodes to check a move with, at least.
const CHECK: u64 = 4_000;
/// Nodes of one glance at most.
const GLANCE: u64 = 20_000;
/// Nodes for the score of a move from the book at most. Enough to read the last
/// move of the other side as well.
const RECALL: u64 = 100_000;
/// From this many nodes on the search gets deep enough for style.
const STYLED: u64 = 16_000;

impl Manner {
    /// The manner at a notch, in hundredths. From notch 400 on every hundred
    /// doubles the nodes.
    pub fn at(notch: u32) -> Self {
        let (x, low) = (notch.saturating_sub(LOW), LOW.saturating_sub(notch));
        let whole = 64u64 << (x / 100).min(20);
        Self {
            nodes: whole + whole * u64::from(x % 100) / 100,
            lapse: 700u32.saturating_sub(x * 6 / 10) + low * 5 / 8,
            glance: 100 + x / 3,
            trades: (x * 5 / 3).min(1_000),
            whim: low * 2,
            slack: (MOST_SLACK - x as i32 / 8).max(80),
        }
    }
}

/// Plays moves at a given strength.
pub struct Rival {
    searcher: Searcher,
    glancer: Searcher,
    style: Style,
}

impl Rival {
    /// `table_bytes` limits the transposition table of the main search.
    pub fn new(table_bytes: usize) -> Self {
        Self {
            searcher: Searcher::new(table_bytes),
            glancer: Searcher::new(1 << 20),
            style: Style::new(),
        }
    }

    /// Forgets the game before.
    pub fn new_game(&mut self) {
        self.searcher.new_game();
        self.glancer.new_game();
        self.style.new_game();
    }

    /// One move. `seed` belongs to the game and decides which moves are glanced
    /// at, so the same game with the same seed and strengths repeats itself as
    /// long as `limits` holds no time that runs out.
    #[allow(clippy::too_many_arguments)]
    pub fn choose(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        strength: Strength,
        seed: u64,
        limits: Limits,
        options: Options,
        stop: &StopToken,
        on_depth: impl FnMut(&Report),
    ) -> Finish {
        let luck = Luck::new(seed, line);
        // A search without an end is somebody looking into the position, who wants
        // to know more than what the book says.
        let ends = limits.nodes < u64::MAX || limits.time.is_some();
        let booked = (options.tune.book > 0 && ends)
            .then(|| Book::bundled().pick(line, only, luck.number(5)))
            .flatten();
        let Some(manner) = strength.manner() else {
            return match booked {
                Some(mv) => self.recall(line, mv, limits, options, stop, on_depth),
                None => self.think(line, only, limits, options, stop, on_depth),
            };
        };
        let mut options = options;
        if manner.nodes < STYLED {
            // Style needs a deep search first and would only take nodes from it.
            options.tune.style = 0;
        }
        // Who does not know the openings well also leaves the book more often.
        let glances = luck.part(0, 1_000) < manner.lapse;
        if let Some(mv) = booked.filter(|_| !glances) {
            let limits = Limits {
                nodes: limits.nodes.min(manner.nodes),
                threads: 1,
                ..limits
            };
            return self.recall(line, mv, limits, options, stop, on_depth);
        }
        let started = Watch::start();
        let mut spent = 0;
        // What is left for all that comes after the search.
        let rest = |spent: u64, most: u64| Limits {
            nodes: limits.nodes.saturating_sub(spent).min(most),
            time: limits
                .time
                .map(|time| time.saturating_sub(started.elapsed())),
            threads: 1,
            ..limits
        };
        let finish = self.think(line, only, rest(0, manner.nodes), options, stop, on_depth);
        let Finish::Best {
            mv,
            report,
            cancelled: false,
        } = &finish
        else {
            return finish;
        };
        let first = *mv;
        spent += report.nodes;
        if mate_distance(report.value).is_some() || !glances && manner.nodes >= CHECK {
            return finish;
        }
        let mut wanted = first;
        if glances {
            let look = whole(rest(spent, GLANCE));
            let (glanced, nodes) = self.glance(line, only, manner, luck, look, stop);
            spent += nodes;
            wanted = glanced.unwrap_or(first);
            if wanted == first && manner.nodes >= CHECK {
                return together(finish, spent, started, stop);
            }
        }
        // The best move and the one wanted, both weighed to the same depth. A few
        // nodes find a poor move often enough, so that one is checked as well.
        let mut plain = options;
        plain.tune.style = 0;
        plain.tune.dislike_draw = 0;
        let check = manner.nodes.max(CHECK);
        let mut weigh = |only: Option<&[Move]>, look: Limits, spent: &mut u64| {
            self.glancer.new_game();
            // The last round that was finished: its depth and score.
            let mut round = None;
            let finish = self
                .glancer
                .search(line, only, whole(look), plain, stop, |report| {
                    round = Some((report.depth, report.value));
                });
            let Finish::Best {
                mv,
                report,
                cancelled,
            } = finish
            else {
                return None;
            };
            *spent += report.nodes;
            // What the clock cut short is not weighed with the same care.
            let late = limits.time.is_some_and(|time| started.passed(time));
            let whole = !cancelled && !late;
            round.map(|round| (mv, report, round, whole))
        };
        let seen = report.depth;
        let (best, top, (depth, value), sound) = match weigh(only, rest(spent, check), &mut spent) {
            // Cut short it still beats a first look that saw no further.
            Some(found) if found.3 || found.2 .0 > seen => found,
            _ => return together(finish, spent, started, stop),
        };
        let mut chosen = (best, top);
        if sound && wanted != best {
            let look = Limits {
                depth,
                ..rest(spent, check)
            };
            if let Some((_, after, (reached, kept), true)) =
                weigh(Some(&[wanted]), look, &mut spent)
            {
                // A mate that was found holds at any depth.
                let same = reached == depth || kept > 0 && mate_distance(kept).is_some();
                if same && kept >= least(value, manner.slack) {
                    chosen = (wanted, after);
                }
            }
        }
        let (mv, report) = chosen;
        if mv != first && options.tune.style > 0 {
            self.style.played(line, mv, value);
        }
        let finish = Finish::Best {
            mv,
            report,
            cancelled: false,
        };
        together(finish, spent, started, stop)
    }

    /// A move found within a few nodes, whatever the strength and the cancel.
    pub(crate) fn quick(&mut self, line: &Line, only: &[Move], limits: Limits) -> Finish {
        let (options, stop) = (Options::default(), StopToken::default());
        self.glancer.new_game();
        self.glancer
            .search(line, Some(only), limits, options, &stop, |_| {})
    }

    fn think(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        limits: Limits,
        options: Options,
        stop: &StopToken,
        on_depth: impl FnMut(&Report),
    ) -> Finish {
        self.style
            .search(
                &mut self.searcher,
                line,
                only,
                limits,
                options,
                stop,
                on_depth,
            )
            .0
    }

    /// A move from the book, searched only as far as its score is needed.
    fn recall(
        &mut self,
        line: &Line,
        mv: Move,
        limits: Limits,
        options: Options,
        stop: &StopToken,
        on_depth: impl FnMut(&Report),
    ) -> Finish {
        let limits = Limits {
            nodes: limits.nodes.min(RECALL),
            ..whole(limits)
        };
        self.think(line, Some(&[mv]), limits, options, stop, on_depth)
    }

    /// The move that comes to mind first, and the nodes it took.
    fn glance(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        manner: Manner,
        luck: Luck,
        limits: Limits,
        stop: &StopToken,
    ) -> (Option<Move>, u64) {
        if luck.part(1, 1_000) < manner.whim {
            let mut moves = line.position().legal_moves().to_vec();
            moves.retain(|mv| only.is_none_or(|only| only.contains(mv)));
            let place = luck.part(2, moves.len().max(1) as u32);
            return (moves.get(place as usize).copied(), 0);
        }
        let look = Limits {
            depth: 1 + luck.part(3, manner.glance) / 100,
            ..limits
        };
        let options = Options {
            quiescence: luck.part(4, 1_000) < manner.trades,
            ..Options::PLAIN
        };
        self.glancer.new_game();
        match self.glancer.search(line, only, look, options, stop, |_| {}) {
            Finish::Best { mv, report, .. } => (Some(mv), report.nodes),
            Finish::NoMove => (None, 0),
        }
    }
}

/// The same limits without what ends a search early once its move is clear. With a
/// single move to look at that would be after one round, and here its score counts.
fn whole(limits: Limits) -> Limits {
    Limits {
        aim: None,
        mate: None,
        ..limits
    }
}

/// The least score a glanced move may lead to when the best leads to `top`.
fn least(top: i32, slack: i32) -> i32 {
    if top >= WON {
        (top - slack).max(KEPT)
    } else {
        top - slack
    }
}

/// The result of several searches together.
fn together(finish: Finish, nodes: u64, started: Watch, stop: &StopToken) -> Finish {
    match finish {
        Finish::Best { mv, report, .. } => Finish::Best {
            mv,
            report: Report {
                nodes,
                elapsed: started.elapsed(),
                ..report
            },
            cancelled: stop.cancelled(),
        },
        Finish::NoMove => Finish::NoMove,
    }
}

/// Numbers that look random and are the same for the same game.
#[derive(Clone, Copy)]
struct Luck(u64);

impl Luck {
    fn new(seed: u64, line: &Line) -> Self {
        Self(mix(mix(seed) ^ line.position().key()) ^ line.moves().len() as u64)
    }

    /// The number called `which`, from 0 to below `most`.
    fn part(self, which: u64, most: u32) -> u32 {
        (self.number(which) % u64::from(most.max(1))) as u32
    }

    fn number(self, which: u64) -> u64 {
        mix(self
            .0
            .wrapping_add(which.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_lead_is_never_lost_at_once() {
        let all = [-300, 0, 149, 150, 200, 900].map(|top| least(top, MOST_SLACK));
        assert_eq!(all, [-520, -220, -71, 60, 60, 680]);
    }

    #[test]
    fn the_scale_ascends_and_finds_its_notches() {
        assert!(KNOTS.windows(2).all(|pair| pair[0] < pair[1]));
        for (index, &knot) in KNOTS[..KNOTS.len() - 1].iter().enumerate() {
            let manner = Strength(knot).manner().unwrap();
            assert_eq!(manner, Manner::at(index as u32 * STEP));
        }
        assert_eq!(Strength::FULL.manner(), None);
    }
}
