//! Iterative deepening negamax with alpha-beta. Every score in here is seen from
//! the side to move.
use std::{
    mem,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        LazyLock,
    },
    thread,
    time::{Duration, Instant},
};

use tk_protocol::{Move, Promotion, Side};
use tk_rules::{Kind, Pass, Position, Undo};
use tk_search_api::StopToken;

use crate::{
    eval::{evaluate, placed, side_index, Pair, Pawns, Squares, LIMIT, PHASE, VALUE},
    exchange::{gain, is_en_passant, is_noisy, may_check, promoted, slot, victim, SLOTS},
    line::Line,
    table::{Bound, Entry, Table},
    tune::Tune,
};

/// A game won at this very node. A win after `n` plies scores `MATE - n`.
pub const MATE: i32 = 30_000;
/// The furthest ply from the root.
pub const MAX_PLY: usize = 96;
pub(crate) const MATE_BOUND: i32 = MATE - 1_000;
const INFINITY: i32 = MATE + 1;
/// Look at the clock once in this many nodes.
const CLOCK_PERIOD: u64 = 64;
/// Helper threads report their nodes in steps of this size.
const TALLY: u64 = 1_024;
/// Longest run of captures after the main depth. Evasions are not limited.
const MAX_CAPTURES: usize = 16;
/// From here on only the piece that moved last may be taken. A board with many
/// queens would otherwise never come to rest.
const RETAKE: usize = 6;
/// Plenty for [`MAX_PLY`], also in a debug build, which needs well under 1 MB.
pub const STACK: usize = 4 << 20;
/// Rounds that must confirm a mate before the search ends early.
const SURE: u32 = 4;

/// Plies until mate, `None` when the score is not a mate score.
pub fn mate_distance(value: i32) -> Option<u32> {
    (value.abs() >= MATE_BOUND).then(|| (MATE - value.abs()).unsigned_abs())
}

/// The search ends at the first limit it meets. By default only depth is limited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub depth: u32,
    /// Exact with one thread; never exceeded by more than the helpers' tally.
    pub nodes: u64,
    /// Stops dead at this time.
    pub time: Option<Duration>,
    /// Starts no new round after this time, a little earlier when the best move
    /// has long been settled and later when it has just changed.
    pub aim: Option<Duration>,
    /// A win within this many plies is enough.
    pub mate: Option<u32>,
    /// With more than one thread the same input may give different results.
    pub threads: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: MAX_PLY as u32 - 1,
            nodes: u64::MAX,
            time: None,
            aim: None,
            mate: None,
            threads: 1,
        }
    }
}

impl Limits {
    /// `percent` of the nodes and the time.
    fn part(self, percent: u32) -> Self {
        let part = |time: Duration| time * percent / 100;
        Self {
            nodes: match self.nodes {
                u64::MAX => u64::MAX,
                nodes => nodes / 100 * u64::from(percent) + nodes % 100 * u64::from(percent) / 100,
            },
            time: self.time.map(part),
            aim: self.aim.map(part),
            ..self
        }
    }
}

/// Switches for each part of the search, to measure and cross-check them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Follow captures and evasions when the depth runs out.
    pub quiescence: bool,
    pub ordering: bool,
    pub table: bool,
    /// Use a table score only at exactly the same depth.
    pub same_depth_only: bool,
    /// Try later moves with an empty window first.
    pub scout: bool,
    /// Search later moves less deeply. Needs `scout`.
    pub reductions: bool,
    /// Cut nodes and skip moves by static score.
    pub futility: bool,
    pub check_extension: bool,
    /// Score the first return to a position of this very line as a draw.
    pub cycles: bool,
    /// Pass, and cut if the other side still cannot recover.
    pub null_move: bool,
    pub aspiration: bool,
    /// Go on using what was found on the previous move of the same game.
    pub carry_over: bool,
    /// Skip scores that no line can improve on because a shorter mate is known.
    pub mate_window: bool,
    pub tune: Tune,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            quiescence: true,
            ordering: true,
            table: true,
            same_depth_only: false,
            scout: true,
            reductions: true,
            futility: true,
            check_extension: true,
            cycles: true,
            null_move: true,
            aspiration: true,
            carry_over: true,
            mate_window: true,
            tune: Tune::BEST,
        }
    }
}

impl Options {
    /// Returns the score of plain minimax at the same depth: nothing is pruned
    /// on suspicion, nothing is searched deeper, and table scores are used only
    /// for the same depth and fifty-move count.
    pub const EXACT: Self = Self {
        quiescence: false,
        ordering: true,
        table: true,
        same_depth_only: true,
        scout: true,
        reductions: false,
        futility: false,
        check_extension: false,
        cycles: false,
        null_move: false,
        aspiration: true,
        carry_over: false,
        mate_window: false,
        tune: Tune::OFF,
    };
}

impl Options {
    /// Whether scores found with the one hold with the other. How much a draw is
    /// disliked changes during a game, by too little to start all over.
    fn alike(&self, other: &Self) -> bool {
        let mut other = *other;
        other.tune.dislike_draw = self.tune.dislike_draw;
        *self == other
    }

    /// For finding a mate that begins with a sacrifice: nothing is skipped for
    /// losing material, and passing is not tried.
    pub(crate) fn daring() -> Self {
        let mut out = Self {
            null_move: false,
            ..Self::default()
        };
        let tune = &mut out.tune;
        tune.swap_take = 0;
        tune.swap_quiet = 0;
        tune.razor = 0;
        tune.late_take = 0;
        tune.late_worse = 0;
        tune.checks = 1;
        out
    }

    /// The search without any of its judgement: every move to the full depth,
    /// then captures. It sees what a person sees who looks a few plies ahead.
    pub const PLAIN: Self = Self {
        quiescence: true,
        same_depth_only: false,
        ..Self::EXACT
    };
}

/// What the deepest round found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Seen from the side to move at the root.
    pub value: i32,
    /// Starts with the best move.
    pub pv: Vec<Move>,
    /// Finished rounds. 0 when not even the first was finished.
    pub depth: u32,
    pub nodes: u64,
    pub elapsed: Duration,
    /// Thousandths of the table in use.
    pub full: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Also after a cancel: the best move known by then. `cancelled` tells.
    Best {
        mv: Move,
        report: Report,
        cancelled: bool,
    },
    /// No move to search: mate, stalemate, or nothing left of the root moves asked for.
    NoMove,
}

/// The score of a node.
#[derive(Clone, Copy)]
struct Value {
    score: i32,
    /// Rests on the history of the game (repetition, fifty moves), so it does not
    /// hold for the same board with another history and stays out of the table.
    historic: bool,
}

impl Value {
    fn board(score: i32) -> Self {
        Self {
            score,
            historic: false,
        }
    }

    fn historic(score: i32) -> Self {
        Self {
            score,
            historic: true,
        }
    }
}

#[derive(Clone, Copy)]
enum Step {
    Start,
    Move(Undo),
    Pass(Pass),
}

/// One position on the way from the start of the game to the current node.
#[derive(Clone, Copy)]
struct Frame {
    key: u64,
    placed: Pair,
    phase: i32,
    /// How this position came about, and how to go back.
    step: Step,
    /// [`slot`] of the piece that moved, by its kind before promotion.
    moved: Option<usize>,
    noisy: bool,
    /// Whether the side to move is in check, once somebody has asked.
    check: Option<bool>,
    /// How often this position has occurred, this time included.
    seen: u32,
    /// Where it occurred last.
    before: Option<usize>,
    /// Digest of the positions repeated since the last irreversible move.
    repeated: u64,
    /// Digests of all pawns, and of the other pieces of each side.
    parts: [u64; 3],
}

pub(crate) fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The digest of a piece in [`Frame::parts`] and the part it belongs to.
fn part(side: Side, kind: Kind, slot: usize) -> (usize, u64) {
    let which = match kind {
        Kind::Pawn => 0,
        _ => 1 + side_index(side),
    };
    (which, mix(slot as u64 + 1))
}

enum Entered {
    Leaf(Value),
    Inside { check: bool },
}

/// Places for remembered static scores, 1 MB per thread.
const SCORES: usize = 1 << 17;
/// Places for remembered pawn structures.
const STRUCTURES: usize = 1 << 13;
/// Places of each part of `fixes`.
const FIXES: usize = 1 << 14;
/// Bound of every history number.
const MOST: i32 = 16_384;

/// What was learnt about moves, kept for the next move of the same game.
#[derive(Default)]
struct Memory {
    /// How often a quiet move was good, by piece and target.
    history: Vec<i16>,
    /// The same, also by an earlier move.
    follow: Vec<i16>,
    /// The same for captures, also by the piece taken.
    taken: Vec<i16>,
    /// How far static scores were off in similar positions.
    fixes: Vec<i16>,
    /// Static scores: the upper 48 bits of the key, then the score. The value of
    /// a position never changes, so nothing has to be forgotten.
    scores: Vec<u64>,
    pawns: Vec<(u64, Pawns)>,
    /// The quiet move that refuted a move, by that move.
    answers: Vec<Option<Move>>,
}

impl Memory {
    fn forget(&mut self) {
        let clear = |table: &mut Vec<i16>, size: usize| {
            table.clear();
            table.resize(size, 0);
        };
        clear(&mut self.history, SLOTS);
        clear(&mut self.follow, SLOTS * SLOTS);
        clear(&mut self.taken, SLOTS * 6);
        clear(&mut self.fixes, 8 * FIXES);
        self.scores.resize(SCORES, 0);
        self.pawns.resize(STRUCTURES, (0, Pawns::default()));
        self.answers.clear();
        self.answers.resize(SLOTS, None);
    }

    /// `keep` when the last search belonged to the same game.
    fn renew(&mut self, keep: bool) {
        if keep && !self.history.is_empty() {
            self.history.iter_mut().for_each(|score| *score /= 2);
        } else {
            self.forget();
        }
    }
}

/// Owns everything that outlives one search.
pub struct Searcher {
    table: Table,
    /// The previous search, to tell whether the next one goes on with that game.
    last: Option<(Line, Options)>,
    memory: Memory,
    others: Vec<Memory>,
}

impl Searcher {
    /// `table_bytes` limits the transposition table. All of it is claimed here,
    /// which takes a moment for a large table; do it before a clock starts.
    /// Every thread needs another 3 MB for what it learns about moves.
    pub fn new(table_bytes: usize) -> Self {
        let mut memory = Memory::default();
        memory.forget();
        Self {
            table: Table::new(table_bytes),
            last: None,
            memory,
            others: Vec::new(),
        }
    }

    /// The memory the table really takes.
    pub fn table_bytes(&self) -> usize {
        self.table.bytes()
    }

    /// Forgets the game before.
    pub fn new_game(&mut self) {
        self.last = None;
    }

    /// Finds a move for the side to move. `on_depth` gets the result of every
    /// finished round. `only` limits the moves tried at the root; illegal ones
    /// are ignored.
    ///
    /// With one thread and a limit in nodes or depth, the same calls on a new
    /// `Searcher`, or after [`Self::new_game`], always give the same results.
    pub fn search(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        limits: Limits,
        options: Options,
        stop: &StopToken,
        on_depth: impl FnMut(&Report),
    ) -> Finish {
        self.search_then(line, only, limits, 0, options, stop, on_depth, |_, _| true)
    }

    /// The same, but `after` may still look around with the last `share` percent
    /// of the nodes and time, and change the result. When it answers `false` the
    /// search goes on with what is left.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn search_then(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        whole: Limits,
        share: u32,
        options: Options,
        stop: &StopToken,
        mut on_depth: impl FnMut(&Report),
        after: impl FnOnce(&mut Run, &mut Report) -> bool,
    ) -> Finish {
        let started = Instant::now();
        let limits = whole.part(100 - share.min(90));
        let mut roots = line.position().legal_moves().to_vec();
        if let Some(only) = only {
            roots.retain(|mv| only.contains(mv));
        }
        if roots.is_empty() {
            return Finish::NoMove;
        }
        let last = self.last.take();
        let keep = options.carry_over
            && last.is_some_and(|(last, same)| same.alike(&options) && line.continues(&last));
        self.table.start_search(keep);
        self.memory.renew(keep);
        let helpers = limits.threads.saturating_sub(1);
        self.others.resize_with(helpers, Memory::default);

        let table = &self.table;
        let team = Team::default();
        let begin = |memory| {
            Run::new(
                table, line, &roots, limits, options, stop, started, memory, &team,
            )
        };
        let memory = mem::take(&mut self.memory);
        let others = &mut self.others;
        let (report, mut run) = thread::scope(|scope| {
            // Helpers must stop even if the main thread panics.
            let _done = Done(&team);
            for (index, memory) in others.iter_mut().enumerate() {
                let begin = &begin;
                // Where no thread can be started, the main thread searches alone.
                let _ = thread::Builder::new()
                    .name("tk-engine-helper".into())
                    .stack_size(STACK)
                    .spawn_scoped(scope, move || {
                        memory.renew(keep);
                        let mut run = begin(mem::take(memory));
                        run.helper = Some(index);
                        run.deepen(None, &mut |_| {});
                        *memory = run.memory;
                    });
            }
            let mut run = begin(memory);
            (run.deepen(None, &mut on_depth), run)
        });
        let mut report = report;
        if let Some(report) = report.as_mut().filter(|_| share > 0) {
            run.reopen(whole, share.min(90));
            if !after(&mut run, report) && !run.stopped {
                if let Some(better) = run.deepen(Some(report.clone()), &mut on_depth) {
                    *report = better;
                }
            }
            report.nodes = run.total();
            report.elapsed = started.elapsed();
        }
        let report = report.unwrap_or_else(|| run.fallback());
        self.memory = run.memory;
        if options.carry_over {
            self.last = Some((line.clone(), options));
        }
        Finish::Best {
            mv: report.pv[0],
            report,
            cancelled: stop.cancelled(),
        }
    }
}

/// What the threads of one search share besides the table.
#[derive(Default)]
struct Team {
    done: AtomicBool,
    /// Nodes searched by the helpers.
    nodes: AtomicU64,
}

struct Done<'a>(&'a Team);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.done.store(true, Ordering::Relaxed);
    }
}

/// Buffers of one ply.
#[derive(Default)]
struct Ply {
    pv: Vec<Move>,
    moves: Vec<(i32, Move)>,
    /// Quiet moves tried so far.
    tried: Vec<Move>,
    killers: [Option<Move>; 2],
    /// Static score, to tell whether the position improves.
    calm: Option<i32>,
    /// A move left out while asking whether the others are clearly worse.
    without: Option<Move>,
    /// Cuts since the grandparent was last entered.
    cuts: u32,
    /// Double extensions on the way here.
    doubled: u8,
}

pub(crate) struct Run<'a> {
    table: &'a Table,
    team: &'a Team,
    /// `None` for the main thread.
    helper: Option<usize>,
    roots: &'a [Move],
    /// `roots` holds every legal move.
    whole: bool,
    limits: Limits,
    options: Options,
    stop: &'a StopToken,
    started: Instant,
    nodes: u64,
    stopped: bool,
    /// Depth of the round under way.
    depth: u32,
    /// Halfmove clock at which the game is drawn.
    quiet_limit: u16,
    position: Position,
    frames: Vec<Frame>,
    /// Index of the root in `frames`.
    root: usize,
    plies: Vec<Ply>,
    memory: Memory,
    /// Best root move of the unfinished round.
    partial: Option<(i32, Vec<Move>)>,
    /// Best root move of the last finished round. The table may have lost it.
    lead: Option<Move>,
}

impl<'a> Run<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        table: &'a Table,
        line: &Line,
        roots: &'a [Move],
        limits: Limits,
        options: Options,
        stop: &'a StopToken,
        started: Instant,
        memory: Memory,
        team: &'a Team,
    ) -> Self {
        let start = line.start().clone();
        let mut first = Frame {
            key: start.key(),
            placed: Pair::default(),
            phase: 0,
            step: Step::Start,
            moved: None,
            noisy: false,
            check: None,
            seen: 1,
            before: None,
            repeated: 0,
            parts: [0; 3],
        };
        for square in Squares(start.occupied()) {
            if let Some(piece) = start.piece_at(square) {
                first.placed += placed(piece, square);
                first.phase += PHASE[piece.kind as usize];
                let (which, digest) =
                    part(piece.side, piece.kind, slot(piece.side, piece.kind, square));
                first.parts[which] ^= digest;
            }
        }
        // Nobody claimed the draw at a hundred, so only the automatic one is left.
        let quiet_limit = if line.position().halfmove_clock() >= 100 {
            150
        } else {
            100
        };
        let mut plies = Vec::new();
        plies.resize_with(MAX_PLY + 4, Ply::default);
        let mut run = Self {
            table,
            team,
            helper: None,
            roots,
            whole: roots.len() == line.position().legal_moves().len(),
            limits,
            options,
            stop,
            started,
            nodes: 0,
            stopped: false,
            depth: 0,
            quiet_limit,
            position: start,
            frames: vec![first],
            root: line.moves().len(),
            plies,
            memory,
            partial: None,
            lead: None,
        };
        for &mv in line.moves() {
            run.make(mv);
        }
        run
    }

    /// Goes on after the main search, which used all but `share` percent of
    /// `whole`, or less when it was done early.
    fn reopen(&mut self, whole: Limits, share: u32) {
        let spent = self.started.elapsed();
        // The part of the time that belongs to what was really used.
        let fair = spent * 100 / (100 - share).max(10);
        self.limits = Limits {
            time: match (whole.time, whole.aim) {
                (Some(time), Some(_)) => Some(time.min(fair)),
                (time, _) => time,
            },
            ..whole
        };
        self.stopped = self.stop.cancelled();
    }

    pub(crate) fn options(&self) -> &Options {
        &self.options
    }

    /// The position on the board.
    pub(crate) fn board(&self) -> &Position {
        &self.position
    }

    pub(crate) fn roots(&self) -> &'a [Move] {
        self.roots
    }

    /// Plies played before the search.
    pub(crate) fn played(&self) -> usize {
        self.root
    }

    pub(crate) fn out_of_budget(&self) -> bool {
        self.stopped
    }

    /// What is left for one more search beside this one, and what stops it.
    pub(crate) fn left(&self) -> (Limits, &'a StopToken) {
        let left = Limits {
            nodes: self.limits.nodes.saturating_sub(self.total()),
            time: self
                .limits
                .time
                .map(|time| time.saturating_sub(self.started.elapsed())),
            ..Limits::default()
        };
        (left, self.stop)
    }

    /// Counts nodes that another search spent on our budget.
    pub(crate) fn spend(&mut self, nodes: u64) {
        self.nodes += nodes;
    }

    /// Whether this position, `mv` played, is there for at least the second time.
    pub(crate) fn repeats(&mut self, mv: Move) -> bool {
        self.make(mv);
        let seen = self.top().seen;
        self.unmake();
        seen > 1
    }

    /// The score for the side to move on the board once `moves` were played, by
    /// a search that is `depth` plies deep counted from the board. Exact only
    /// between `alpha` and `beta`. `None` when the budget ran out.
    pub(crate) fn after(
        &mut self,
        moves: &[Move],
        depth: i32,
        alpha: i32,
        beta: i32,
    ) -> Option<i32> {
        if self.stopped {
            return None;
        }
        for &mv in moves {
            self.make(mv);
        }
        let ours = moves.len().is_multiple_of(2);
        let (low, high) = if ours { (alpha, beta) } else { (-beta, -alpha) };
        let depth = (depth - moves.len() as i32).max(1);
        let score = self.node(depth, low, high, moves.len(), false).score;
        for _ in moves {
            self.unmake();
        }
        (!self.stopped).then_some(if ours { score } else { -score })
    }

    /// Nodes of all threads.
    fn total(&self) -> u64 {
        self.nodes + self.team.nodes.load(Ordering::Relaxed)
    }

    fn report(&self, value: i32, pv: Vec<Move>, depth: u32) -> Report {
        Report {
            value,
            pv,
            depth,
            nodes: self.total(),
            elapsed: self.started.elapsed(),
            full: self.table.full(),
        }
    }

    /// Searches round after round, from where `done` ended.
    fn deepen(
        &mut self,
        mut done: Option<Report>,
        on_depth: &mut impl FnMut(&Report),
    ) -> Option<Report> {
        let first = done.as_ref().map_or(1, |done| done.depth + 1);
        // Rounds since the best move last changed.
        let mut settled = 0;
        for depth in first..=self.limits.depth.clamp(1, MAX_PLY as u32 - 1) {
            // Half of the helpers run one ply ahead, so as not to repeat the work.
            let depth = depth + self.helper.map_or(0, |index| index as u32 % 2);
            self.depth = depth;
            self.partial = None;
            let value = self.look(depth as i32, done.as_ref().map(|r| r.value));
            if self.stopped {
                done = self.with_unfinished(done);
                break;
            }
            let report = self.report(value.score, self.plies[0].pv.clone(), depth);
            on_depth(&report);
            self.lead = report.pv.first().copied();
            let same = done.as_ref().is_some_and(|r| r.pv[0] == report.pv[0]);
            settled = if same { settled + 1 } else { 0 };
            done = Some(report);
            // Selective search may miss a shorter mate, but rarely for long.
            if let Some(plies) = mate_distance(value.score) {
                let enough = value.score > 0 && self.limits.mate.is_some_and(|most| plies <= most);
                if plies + SURE <= depth || enough {
                    break;
                }
            }
            if let Some(aim) = self.limits.aim {
                let aim = match settled {
                    0 => aim * 3 / 2,
                    1..=3 => aim,
                    _ => aim * 3 / 4,
                };
                if self.roots.len() == 1 || self.started.elapsed() >= aim {
                    break;
                }
            }
        }
        // Nodes and time include the unfinished round.
        if let Some(report) = &mut done {
            report.nodes = self.total();
            report.elapsed = self.started.elapsed();
        }
        done
    }

    /// The last finished result, improved by what the round that was cut short had
    /// found. That round began with the best move of the last one, so another
    /// move on top has beaten it.
    fn with_unfinished(&mut self, done: Option<Report>) -> Option<Report> {
        let Some((value, pv)) = self.partial.take() else {
            return done;
        };
        // Moves not yet tried may still escape, so being mated is no result.
        let doomed = value <= -MATE_BOUND;
        match done {
            Some(done) if pv.first() == done.pv.first() => Some(if value > done.value {
                self.report(value, pv, done.depth)
            } else {
                done
            }),
            Some(done) => {
                let value = if doomed { done.value } else { value };
                Some(self.report(value, pv, done.depth))
            }
            None if doomed => None,
            None => Some(self.report(value, pv, 0)),
        }
    }

    /// One round at the root. The window is widened until the score lies inside.
    fn look(&mut self, depth: i32, last: Option<i32>) -> Value {
        let (mut alpha, mut beta) = (-INFINITY, INFINITY);
        let mut width = self.options.tune.window.max(10);
        if let Some(last) = last {
            if self.options.aspiration && depth >= 4 && last.abs() < MATE_BOUND {
                (alpha, beta) = (last - width, last + width);
            }
        }
        loop {
            let value = self.node(depth, alpha, beta, 0, false);
            let low = value.score <= alpha && alpha > -INFINITY;
            let high = value.score >= beta && beta < INFINITY;
            if self.stopped || !(low || high) {
                return value;
            }
            if high {
                // This move is better than the last best one. Should the search end
                // before it has its score, it must be the one that was tried first.
                self.lead = self.plies[0].pv.first().copied();
            }
            width *= 3;
            let wide = width > 1_000 || value.score.abs() >= MATE_BOUND;
            if low {
                alpha = if wide { -INFINITY } else { value.score - width };
            } else {
                beta = if wide { INFINITY } else { value.score + width };
            }
        }
    }

    /// The move when the first round found nothing in time: the best by static
    /// score one ply ahead, less what the moved piece may lose.
    fn fallback(&mut self) -> Report {
        let mut best = (-INFINITY, self.roots[0]);
        for &mv in self.roots {
            let risk = gain(&self.position, mv).min(0);
            self.make(mv);
            let score = if !self.position.has_legal_move() {
                if self.check() {
                    MATE - 1
                } else {
                    0
                }
            } else if self.by_history().is_some() || dead(&self.position) {
                0
            } else {
                risk - self.static_score()
            };
            self.unmake();
            if score > best.0 {
                best = (score, mv);
            }
        }
        self.report(best.0, vec![best.1], 0)
    }

    fn top(&self) -> &Frame {
        self.frames.last().expect("the start of the game is there")
    }

    /// Whether the side to move is in check.
    fn check(&mut self) -> bool {
        let position = &self.position;
        let frame = self.frames.last_mut().expect("the start is there");
        *frame.check.get_or_insert_with(|| position.in_check())
    }

    fn static_score(&mut self) -> i32 {
        const LOW: u64 = u16::MAX as u64;
        let frame = *self.top();
        // The score also depends on the fifty-move count.
        let key = frame.key ^ mix(u64::from(self.position.halfmove_clock()) + 1);
        let place = (key >> 16) as usize % SCORES;
        let known = self.memory.scores[place];
        if (known ^ key) & !LOW == 0 {
            return i32::from(known as i16);
        }
        let structure = &mut self.memory.pawns[frame.parts[0] as usize % STRUCTURES];
        if structure.0 != frame.parts[0] {
            *structure = (frame.parts[0], Pawns::new(&self.position));
        }
        let score = evaluate(&self.position, frame.placed, frame.phase, &structure.1);
        self.memory.scores[place] = key & !LOW | u64::from(score as i16 as u16);
        score
    }

    fn make(&mut self, mv: Move) {
        let last = *self.top();
        let noisy = is_noisy(&self.position, mv);
        let side = self.position.side_to_move();
        let piece = self.position.piece_at(mv.from).expect("a legal move");
        let taken = if is_en_passant(&self.position, mv) {
            tk_protocol::Square::new(mv.to.index() % 8, mv.from.index() / 8)
        } else {
            Some(mv.to)
        }
        .and_then(|square| Some((self.position.piece_at(square)?, square)));

        let mut frame = Frame {
            moved: Some(slot(side, piece.kind, mv.to)),
            noisy,
            check: None,
            before: None,
            ..last
        };
        let mut change = |piece: tk_rules::Piece, square, add: bool| {
            let (which, digest) =
                part(piece.side, piece.kind, slot(piece.side, piece.kind, square));
            frame.parts[which] ^= digest;
            if add {
                frame.placed += placed(piece, square);
                frame.phase += PHASE[piece.kind as usize];
            } else {
                frame.placed -= placed(piece, square);
                frame.phase -= PHASE[piece.kind as usize];
            }
        };
        change(piece, mv.from, false);
        let mut landed = piece;
        if let Some(to) = mv.promotion {
            landed.kind = to.into();
        }
        if let Some((piece, square)) = taken {
            change(piece, square, false);
        }
        change(landed, mv.to, true);
        if piece.kind == Kind::King && mv.from.index().abs_diff(mv.to.index()) == 2 {
            let rank = mv.to.index() / 8;
            let (from, to) = if mv.to.index() % 8 == 6 {
                (7, 5)
            } else {
                (0, 3)
            };
            let rook = tk_rules::Piece {
                side,
                kind: Kind::Rook,
            };
            for (file, add) in [(from, false), (to, true)] {
                if let Some(square) = tk_protocol::Square::new(file, rank) {
                    change(rook, square, add);
                }
            }
        }

        frame.step = Step::Move(self.position.make(mv));
        frame.key = self.position.key();
        // The same side is to move an even number of plies apart, and coming back
        // takes at least four. No game goes on past a hundred and fifty quiet
        // plies, so looking back further would only waste time.
        let now = self.frames.len();
        let quiet = usize::from(self.position.halfmove_clock());
        let oldest = now.saturating_sub(quiet.min(150));
        frame.before = (oldest..(now + 1).saturating_sub(4))
            .rev()
            .filter(|i| (now - i).is_multiple_of(2))
            .find(|&i| self.frames[i].key == frame.key);
        frame.seen = 1 + frame.before.map_or(0, |i| self.frames[i].seen);
        frame.repeated = if quiet == 0 { 0 } else { last.repeated };
        if frame.seen > 1 {
            frame.repeated ^= mix(frame.key.wrapping_add(u64::from(frame.seen)));
        }
        self.frames.push(frame);
    }

    fn pass(&mut self) {
        let last = *self.top();
        let step = Step::Pass(self.position.pass());
        self.frames.push(Frame {
            key: self.position.key(),
            step,
            moved: None,
            noisy: false,
            check: Some(false),
            seen: 1,
            before: None,
            repeated: 0,
            ..last
        });
    }

    fn unmake(&mut self) {
        match self.frames.pop().map(|frame| frame.step) {
            Some(Step::Move(undo)) => self.position.unmake(undo),
            Some(Step::Pass(undo)) => self.position.unpass(undo),
            Some(Step::Start) | None => unreachable!("nothing was played"),
        }
    }

    /// Counts a node and checks every limit. `true` when the search must end.
    fn halt(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        if self.helper.is_some() {
            self.stopped = self.team.done.load(Ordering::Relaxed);
            if !self.stopped && self.nodes > 0 && self.nodes.is_multiple_of(TALLY) {
                self.team.nodes.fetch_add(TALLY, Ordering::Relaxed);
            }
        }
        let late = |limit: Duration| self.started.elapsed() >= limit;
        self.stopped = self.stopped
            || self.total() >= self.limits.nodes
            || self.stop.cancelled()
            || self.nodes.is_multiple_of(CLOCK_PERIOD) && self.limits.time.is_some_and(late);
        if !self.stopped {
            self.nodes += 1;
        }
        self.stopped
    }

    fn enter(&mut self, ply: usize) -> Entered {
        self.plies[ply].pv.clear();
        if self.halt() {
            return Entered::Leaf(Value::board(0));
        }
        let check = self.check();
        if ply > 0 {
            if let Some(value) = self.adjudicate(ply, check) {
                return Entered::Leaf(value);
            }
        }
        if ply >= MAX_PLY {
            return Entered::Leaf(Value::board(self.static_score()));
        }
        Entered::Inside { check }
    }

    /// The end of the game at this node, except for mate and stalemate.
    fn adjudicate(&mut self, ply: usize, check: bool) -> Option<Value> {
        if self.by_history().is_some() {
            // Mate on the last move comes before the fifty-move draw.
            if check && !self.position.has_legal_move() {
                return Some(Value::board(ply as i32 - MATE));
            }
            return Some(Value::historic(self.draw(ply)));
        }
        dead(&self.position).then(|| Value::board(self.draw(ply)))
    }

    /// The score of a draw. The side at the root may want more than that.
    fn draw(&self, ply: usize) -> i32 {
        let dislike = self.options.tune.dislike_draw;
        if ply.is_multiple_of(2) {
            -dislike
        } else {
            dislike
        }
    }

    /// Drawn by repetition or by the fifty-move count, unless it is mate.
    fn by_history(&self) -> Option<()> {
        let frame = self.top();
        let cycle = self.options.cycles && frame.before.is_some_and(|i| i >= self.root);
        (self.position.halfmove_clock() >= self.quiet_limit || frame.seen >= 3 || cycle)
            .then_some(())
    }

    fn table_key(&self, depth: i32) -> u64 {
        let frame = self.top();
        let quiet = i32::from(self.position.halfmove_clock());
        // Close to the draw the count itself changes the result.
        let near = quiet + depth.max(0) + 16 >= i32::from(self.quiet_limit)
            || self.options.same_depth_only;
        let quiet = if near { mix(quiet as u64 + 1) } else { 0 };
        frame.key ^ frame.repeated ^ quiet
    }

    /// The table score when it settles this window at once. A mate that would come
    /// after the fifty-move draw is none: scores of deeper searches lengthen it a
    /// little each time they are used, and the key does not hold the count.
    fn usable(&self, known: &Entry, alpha: i32, beta: i32, ply: usize) -> Option<i32> {
        let left = self
            .quiet_limit
            .saturating_sub(self.position.halfmove_clock());
        let fits = mate_distance(known.score.into()).is_none_or(|plies| plies <= left.into());
        usable(known, alpha, beta, ply).filter(|_| fits)
    }

    fn node(&mut self, depth: i32, alpha: i32, beta: i32, ply: usize, cut: bool) -> Value {
        let check = match self.enter(ply) {
            Entered::Leaf(value) => return value,
            Entered::Inside { check } => check,
        };
        let depth = depth + i32::from(check && self.options.check_extension);
        if depth > 0 {
            return self.inside(depth, alpha, beta, ply, check, cut);
        }
        if self.options.quiescence {
            return self.captures(alpha, beta, ply, 0, check);
        }
        Value::board(if self.position.has_legal_move() {
            self.static_score()
        } else if check {
            ply as i32 - MATE
        } else {
            0
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn inside(
        &mut self,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        check: bool,
        cut: bool,
    ) -> Value {
        let options = self.options;
        let tune = options.tune;
        if options.mate_window && ply > 0 {
            alpha = alpha.max(ply as i32 - MATE);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return Value::board(alpha);
            }
        }
        let first_alpha = alpha;
        let narrow = beta - alpha == 1;
        let without = self.plies[ply].without;
        let whole = without.is_none();
        let key = self.table_key(depth);
        let known = if options.table {
            self.table.get(key)
        } else {
            None
        };
        if let Some(known) = known {
            let deep = i32::from(known.depth) == depth
                || i32::from(known.depth) > depth && !options.same_depth_only;
            if ply > 0 && whole && deep && (narrow || !options.scout) {
                if let Some(score) = self.usable(&known, alpha, beta, ply) {
                    return Value::board(score);
                }
            }
        }
        self.plies[ply + 2].cuts = 0;
        self.plies[ply + 1].doubled = self.plies[ply].doubled;

        let selective = options.null_move || options.reductions || options.futility;
        let calm = (selective && !check).then(|| self.fixed_score());
        self.plies[ply].calm = calm;
        // The last quiet move made things better or worse for the other side.
        if tune.praise_gain > 0 && ply >= 1 && whole && !self.top().noisy {
            if let (Some(now), Some(before)) = (calm, self.plies[ply - 1].calm) {
                self.credit_last((-(now + before) * tune.praise_gain / 16).clamp(-1_500, 1_500));
            }
        }
        let improving = calm.is_some_and(|now| {
            ply >= 2 && self.plies[ply - 2].calm.is_some_and(|before| now > before)
        });
        let guess = calm.map(|score| known.map_or(score, |known| closer(&known, score, ply)));
        let decided = beta.abs() >= MATE_BOUND;

        if options.futility && narrow && whole && !decided && depth <= tune.margin_depth {
            if let Some(score) = guess {
                let less = if improving { tune.margin_better } else { 0 };
                if score - tune.margin * depth + less >= beta
                    && score >= beta
                    && self.position.has_legal_move()
                {
                    return Value::board(score.min(LIMIT));
                }
            }
        }

        if tune.razor > 0
            && narrow
            && whole
            && depth <= 3
            && alpha.abs() < MATE_BOUND
            && guess.is_some_and(|score| score + tune.razor * depth <= alpha)
        {
            let value = self.captures(alpha, beta, ply, 0, false);
            if self.stopped || value.score <= alpha {
                return value;
            }
        }

        // With kings and pawns alone, having to move is often the problem.
        let us = self.position.side_to_move();
        let simple = self.position.pieces(us, Kind::Pawn) | self.position.pieces(us, Kind::King);
        if options.null_move
            && narrow
            && whole
            && depth >= 3
            && ply > 0
            && !decided
            && self.top().moved.is_some()
            && self.position.side_pieces(us) != simple
            && guess.is_some_and(|score| score >= beta)
            && self.position.has_legal_move()
        {
            let over = guess.map_or(0, |score| score - beta);
            let less = tune.pass_base
                + depth / tune.pass_slope.max(1)
                + (over / tune.pass_score.max(1)).min(3);
            self.pass();
            let value = self.child(depth - less, beta - 1, beta, ply, !cut);
            self.unmake();
            if self.stopped {
                return Value::board(0);
            }
            if value.score >= beta {
                // A win seen after passing is no proven win.
                return Value {
                    score: beta,
                    ..value
                };
            }
        }

        let hint = if ply == 0 { self.lead } else { None };
        let hint = hint.or_else(|| known?.mv());
        if tune.no_hint > 0 && depth >= tune.no_hint && ply > 0 && whole && hint.is_none() {
            depth -= 1;
        }

        if tune.probe > 0 && narrow && whole && depth >= 5 && !decided {
            if let Some(guess) = guess {
                let high = beta + tune.probe;
                let hopeless = known.is_some_and(|known| {
                    i32::from(known.depth) >= depth - 3
                        && known.bound != Bound::Order
                        && from_table(known.score, ply) < high
                });
                if !hopeless {
                    if let Some(value) = self.probe(depth, high, guess, ply, cut) {
                        return value;
                    }
                }
            }
        }

        // A table move far better than all others deserves a closer look.
        let mut extra = 0;
        if let (Some(known), Some(hint)) = (known, hint) {
            if tune.single > 0
                && depth >= tune.single
                && ply > 0
                && whole
                && ply < 2 * self.depth as usize
                && matches!(known.bound, Bound::Lower | Bound::Exact)
                && i32::from(known.depth) >= depth - 3
                && self.position.is_legal(hint)
            {
                let score = from_table(known.score, ply);
                if score.abs() < MATE_BOUND {
                    let target = score - tune.single_gap * depth / 16;
                    self.plies[ply].without = Some(hint);
                    let value = self.inside((depth - 1) / 2, target - 1, target, ply, check, cut);
                    self.plies[ply].without = None;
                    self.plies[ply].pv.clear();
                    if self.stopped {
                        return Value::board(0);
                    }
                    if value.score < target {
                        extra = 1;
                        if tune.single_twice > 0
                            && narrow
                            && value.score < target - tune.single_twice
                            && self.plies[ply].doubled < 8
                        {
                            extra = 2;
                            self.plies[ply + 1].doubled = self.plies[ply].doubled + 1;
                        }
                    } else if narrow && target >= beta {
                        return Value {
                            score: target,
                            ..value
                        };
                    } else if score >= beta {
                        extra = -1;
                    }
                }
            }
        }

        let mut moves = mem::take(&mut self.plies[ply].moves);
        moves.clear();
        if ply == 0 {
            self.rank(self.roots, hint, ply, &mut moves);
        } else {
            let legal = self.position.legal_moves();
            if legal.is_empty() {
                self.plies[ply].moves = moves;
                return Value::board(if check {
                    ply as i32 - MATE
                } else {
                    self.draw(ply)
                });
            }
            self.rank(&legal, hint, ply, &mut moves);
        }

        let mut best = -INFINITY;
        let mut best_move = None;
        let mut historic = false;
        self.plies[ply].tried.clear();
        let enough = (3 + tune.quiet_count * depth * depth / 16) / if improving { 1 } else { 2 };
        let hint_takes = hint.is_some_and(|mv| is_noisy(&self.position, mv));
        for index in 0..moves.len() {
            if options.ordering {
                pull_best(&mut moves[index..]);
            }
            let (rank, mv) = moves[index];
            if Some(mv) == without {
                continue;
            }
            let quiet = !is_noisy(&self.position, mv);
            // Skipping is safe only while some move is known not to lose.
            if options.futility && narrow && !check && index > 0 && best > -MATE_BOUND {
                let hopeless = quiet && depth <= tune.quiet_depth && rank < KILLER && {
                    let gap = tune.quiet_base + tune.quiet_slope * depth;
                    guess.is_some_and(|score| score + gap <= alpha) || index as i32 > enough
                };
                let loses = || {
                    depth <= 8
                        && if quiet {
                            tune.swap_quiet > 0
                                && gain(&self.position, mv) < -tune.swap_quiet * depth * depth
                        } else {
                            tune.swap_take > 0
                                && rank < 0
                                && gain(&self.position, mv) < -tune.swap_take * depth
                        }
                };
                if (hopeless || loses()) && !may_check(&self.position, mv) {
                    continue;
                }
            }
            self.make(mv);
            let next = depth - 1 + if Some(mv) == hint { extra } else { 0 };
            let mut value;
            if index == 0 || !options.scout || best == -INFINITY {
                value = self.child(next, alpha, beta, ply, narrow && !cut);
            } else {
                let less = if options.reductions && depth >= 3 && index >= 2 {
                    let late = Late {
                        depth,
                        index,
                        rank,
                        quiet,
                        improving,
                        narrow,
                        cut,
                        hint_takes,
                    };
                    self.lateness(ply, late).clamp(0, (next - 1).max(0))
                } else {
                    0
                };
                value = self.child(next - less, alpha, alpha + 1, ply, less > 0 || !cut);
                if less > 0 && value.score > alpha && !self.stopped {
                    let deeper = tune.deeper > 0 && value.score > best + tune.deeper;
                    value = self.child(next + i32::from(deeper), alpha, alpha + 1, ply, !cut);
                    if tune.praise_late > 0 && quiet && !self.stopped {
                        let bonus = self.praise(depth) * tune.praise_late / 1_024;
                        self.credit_last(if value.score > alpha { bonus } else { -bonus });
                    }
                }
                if value.score > alpha && value.score < beta && !self.stopped {
                    value = self.child(next, alpha, beta, ply, false);
                }
            }
            self.unmake();
            if self.stopped {
                break;
            }
            historic |= value.historic;
            if value.score > best {
                best = value.score;
                best_move = Some(mv);
                if best > alpha {
                    alpha = best;
                    self.extend_pv(ply, mv);
                    if ply == 0 {
                        self.partial = Some((best, self.plies[0].pv.clone()));
                    }
                }
                if best >= beta {
                    // This move alone carries the bound.
                    historic = value.historic;
                    self.plies[ply].cuts += 1;
                    if quiet {
                        self.remember_quiet(mv, depth, ply);
                    }
                    self.remember_takes(mv, depth, &moves[..index]);
                    break;
                }
            }
            if quiet {
                self.plies[ply].tried.push(mv);
            }
        }
        self.plies[ply].moves = moves;
        if self.stopped {
            return Value::board(0);
        }
        if best == -INFINITY {
            // Only the move left out was there.
            return Value::board(alpha);
        }
        if !whole {
            return Value {
                score: best,
                historic,
            };
        }
        // No move recovers, so the quiet move before was a good one.
        if tune.blame > 0 && best <= first_alpha && !self.top().noisy {
            self.credit_last(self.praise(depth) * tune.blame / 1_024);
        }
        if let Some(score) = calm {
            let quiet = best_move.is_none_or(|mv| !is_noisy(&self.position, mv));
            if tune.fixing()
                && !historic
                && quiet
                && best.abs() < MATE_BOUND
                && !(best >= beta && best <= score)
                && !(best <= first_alpha && best >= score)
            {
                self.learn_fix((best - score) * depth * 2);
            }
        }
        // The score of some root moves is not the score of the root.
        let all = ply > 0 || self.whole;
        if options.table && all {
            let bound = bound(best, first_alpha, beta, historic);
            let depth = depth.min(255) as u8;
            self.table
                .put(key, depth, bound, to_table(best, ply), best_move);
        }
        Value {
            score: best,
            historic,
        }
    }

    /// Plies to take off the search of a late move. It has been played already.
    fn lateness(&mut self, ply: usize, late: Late) -> i32 {
        let tune = self.options.tune;
        if !late.quiet && tune.late_captures == 0 {
            return 0;
        }
        let logs = log2(late.depth as usize) * log2(late.index) / 1_024;
        let mut less = tune.late_base + logs * tune.late_slope / 1_024;
        if !late.improving {
            less += tune.late_worse;
        }
        if !late.narrow {
            less -= tune.late_main;
        }
        if late.cut {
            less += tune.late_cut;
        }
        if late.hint_takes {
            less += tune.late_take;
        }
        if self.plies[ply + 1].cuts > 2 {
            less += tune.late_hopeless;
        }
        if !late.quiet {
            less = less * tune.late_captures / 1_024;
        } else if late.rank >= KILLER {
            less -= 1_024;
        } else {
            less -= late.rank.clamp(-50_000, 50_000) * 1_024 / tune.late_history.max(1_000);
        }
        if self.check() {
            less -= 1_024;
        }
        less / 1_024
    }

    /// If some capture beats the window by far even at low depth, this node will
    /// almost surely be cut.
    fn probe(&mut self, depth: i32, high: i32, guess: i32, ply: usize, cut: bool) -> Option<Value> {
        let mut moves = mem::take(&mut self.plies[ply].moves);
        moves.clear();
        self.rank(&self.position.legal_captures(), None, ply, &mut moves);
        let mut found = None;
        for index in 0..moves.len() {
            pull_best(&mut moves[index..]);
            let (rank, mv) = moves[index];
            if rank < 0 {
                break;
            }
            if gain(&self.position, mv) < high - guess {
                continue;
            }
            self.make(mv);
            let value = match self.enter(ply + 1) {
                Entered::Leaf(value) => value,
                Entered::Inside { check } => self.captures(-high, 1 - high, ply + 1, 0, check),
            };
            let mut value = Value {
                score: -value.score,
                ..value
            };
            if value.score >= high && !self.stopped {
                value = self.child(depth - 4, high - 1, high, ply, !cut);
            }
            self.unmake();
            if self.stopped || value.score >= high {
                found = Some(value);
                break;
            }
        }
        self.plies[ply].moves = moves;
        found
    }

    fn child(&mut self, depth: i32, alpha: i32, beta: i32, ply: usize, cut: bool) -> Value {
        let value = self.node(depth, -beta, -alpha, ply + 1, cut);
        Value {
            score: -value.score,
            ..value
        }
    }

    /// Quiescence: captures and queen promotions only, but every evasion.
    fn captures(
        &mut self,
        mut alpha: i32,
        beta: i32,
        ply: usize,
        run: usize,
        check: bool,
    ) -> Value {
        let tune = self.options.tune;
        let first_alpha = alpha;
        let key = self.table_key(0);
        let known = if self.options.table {
            self.table.get(key)
        } else {
            None
        };
        if let Some(known) = known {
            if beta - alpha == 1 {
                if let Some(score) = self.usable(&known, alpha, beta, ply) {
                    return Value::board(score);
                }
            }
        }
        let hint = known.and_then(|known| known.mv());
        let mut best = -INFINITY;
        let mut stand = 0;
        let mut moves = mem::take(&mut self.plies[ply].moves);
        moves.clear();
        if check {
            let legal = self.position.legal_moves();
            self.rank(&legal, hint, ply, &mut moves);
            if moves.is_empty() {
                best = ply as i32 - MATE;
            }
        } else if self.position.has_legal_move() {
            stand = self.fixed_score();
            best = known.map_or(stand, |known| closer(&known, stand, ply));
            alpha = alpha.max(best);
            if best < beta && run < MAX_CAPTURES {
                self.rank_leaf(hint, run, &mut moves);
            }
        } else {
            best = self.draw(ply);
        }
        if moves.is_empty() {
            self.plies[ply].moves = moves;
            return Value::board(best);
        }
        let mut historic = false;
        let mut best_move = None;
        for index in 0..moves.len() {
            if self.options.ordering {
                pull_best(&mut moves[index..]);
            }
            let (_, mv) = moves[index];
            if self.options.futility && !check && alpha.abs() < MATE_BOUND {
                if let Some(kind) = victim(&self.position, mv) {
                    let most = stand + VALUE[kind as usize] + promoted(mv) + tune.take_margin;
                    if most <= alpha {
                        best = best.max(most);
                        continue;
                    }
                }
            }
            self.make(mv);
            let value = match self.enter(ply + 1) {
                Entered::Leaf(value) => value,
                Entered::Inside { check } => self.captures(-beta, -alpha, ply + 1, run + 1, check),
            };
            self.unmake();
            if self.stopped {
                break;
            }
            let score = -value.score;
            historic |= value.historic;
            if score > best {
                best = score;
                if best > alpha {
                    alpha = best;
                    best_move = Some(mv);
                    self.extend_pv(ply, mv);
                }
                if best >= beta {
                    historic = value.historic;
                    break;
                }
            }
        }
        self.plies[ply].moves = moves;
        if self.options.table && !self.stopped {
            let bound = bound(best, first_alpha, beta, historic);
            self.table
                .put(key, 0, bound, to_table(best, ply), best_move);
        }
        Value {
            score: best,
            historic,
        }
    }

    /// The moves worth trying at a leaf that is not in check.
    fn rank_leaf(&self, hint: Option<Move>, run: usize, moves: &mut Vec<(i32, Move)>) {
        let last = self.top().moved.filter(|_| run >= RETAKE);
        for &mv in &self.position.legal_captures() {
            if last.is_some_and(|slot| slot % 64 != usize::from(mv.to.index())) {
                continue;
            }
            let rank = self.capture_rank(mv, hint);
            if rank >= 0 {
                moves.push((rank, mv));
            }
        }
        if self.options.tune.checks > 0 && run == 0 {
            for &mv in &self.position.legal_moves() {
                if !is_noisy(&self.position, mv)
                    && mv.promotion.is_none()
                    && may_check(&self.position, mv)
                    && gain(&self.position, mv) >= 0
                {
                    moves.push((0, mv));
                }
            }
        }
    }

    fn extend_pv(&mut self, ply: usize, mv: Move) {
        let (head, tail) = self.plies.split_at_mut(ply + 1);
        let line = &mut head[ply].pv;
        line.clear();
        line.push(mv);
        line.extend_from_slice(&tail[0].pv);
    }

    /// The static score, corrected by what it usually misses in such positions.
    fn fixed_score(&mut self) -> i32 {
        let score = self.static_score();
        let tune = self.options.tune;
        if !tune.fixing() {
            return score;
        }
        let [pawns, white, black, follow] = self
            .fix_slots()
            .map(|slot| i32::from(self.memory.fixes[slot]));
        let fix =
            pawns * tune.fix_pawns + (white + black) * tune.fix_sides + follow * tune.fix_follow;
        (score + fix / (1 << 17)).clamp(1 - LIMIT, LIMIT - 1)
    }

    fn fix_slots(&self) -> [usize; 4] {
        let turn = side_index(self.position.side_to_move());
        let frame = self.top();
        let key = |part: usize| frame.parts[part] as usize % FIXES;
        // The last place of the fourth part stands for "no move".
        let parts = [key(0), key(1), key(2), frame.moved.unwrap_or(FIXES - 1)];
        std::array::from_fn(|i| (i * 2 + turn) * FIXES + parts[i])
    }

    fn learn_fix(&mut self, bonus: i32) {
        let bonus = bonus.clamp(-MOST / 4, MOST / 4);
        for slot in self.fix_slots() {
            pull(&mut self.memory.fixes[slot], bonus);
        }
    }

    fn praise(&self, depth: i32) -> i32 {
        (self.options.tune.praise * depth).min(self.options.tune.praise_most)
    }

    /// The moves one, two and four plies before frame `at` was left.
    fn befores(&self, at: usize) -> [Option<usize>; 3] {
        [0, 1, 3].map(|back| self.frames.get(at.checked_sub(back)?)?.moved)
    }

    /// Moves the numbers of a quiet move played from frame `at` towards `bonus`.
    fn credit(&mut self, at: usize, now: usize, bonus: i32) {
        pull(&mut self.memory.history[now], bonus);
        for before in self.befores(at).into_iter().flatten() {
            pull(&mut self.memory.follow[before * SLOTS + now], bonus);
        }
    }

    fn credit_last(&mut self, bonus: i32) {
        let at = self.frames.len() - 1;
        if let Some(moved) = self.frames[at].moved {
            self.credit(at - 1, moved, bonus);
        }
    }

    fn slot_of(&self, mv: Move) -> usize {
        let piece = self.position.piece_at(mv.from).expect("a legal move");
        slot(piece.side, piece.kind, mv.to)
    }

    fn remember_quiet(&mut self, mv: Move, depth: i32, ply: usize) {
        let killers = &mut self.plies[ply].killers;
        if killers[0] != Some(mv) {
            *killers = [Some(mv), killers[0]];
        }
        if let Some(moved) = self.top().moved {
            self.memory.answers[moved] = Some(mv);
        }
        let bonus = self.praise(depth);
        let at = self.frames.len() - 1;
        self.credit(at, self.slot_of(mv), bonus);
        let tried = mem::take(&mut self.plies[ply].tried);
        for &other in &tried {
            self.credit(at, self.slot_of(other), -bonus);
        }
        self.plies[ply].tried = tried;
    }

    /// `best` caused a cut: reward it if it is a capture, punish the captures
    /// tried before it.
    fn remember_takes(&mut self, best: Move, depth: i32, tried: &[(i32, Move)]) {
        let bonus = self.praise(depth);
        let tried = tried.iter().map(|&(_, mv)| (mv, -bonus));
        for (mv, bonus) in tried.chain([(best, bonus)]) {
            if let Some(kind) = victim(&self.position, mv) {
                let place = self.slot_of(mv) * 6 + kind as usize;
                pull(&mut self.memory.taken[place], bonus);
            }
        }
    }

    /// Adds `list` to `moves` with a number to sort by, best first.
    fn rank(&self, list: &[Move], hint: Option<Move>, ply: usize, moves: &mut Vec<(i32, Move)>) {
        if !self.options.ordering {
            moves.extend(list.iter().map(|&mv| (0, mv)));
            return;
        }
        let killers = self.plies[ply].killers;
        let answer = self.top().moved.and_then(|to| self.memory.answers[to]);
        let befores = self.befores(self.frames.len() - 1);
        let far = self.options.tune.follow_far;
        moves.extend(list.iter().map(|&mv| {
            let rank = if Some(mv) == hint {
                HINT
            } else if is_noisy(&self.position, mv) {
                self.capture_rank(mv, None)
            } else if mv.promotion.is_some() {
                UNDER
            } else if killers[0] == Some(mv) {
                KILLER + 2
            } else if killers[1] == Some(mv) {
                KILLER + 1
            } else if answer == Some(mv) {
                KILLER
            } else {
                let now = self.slot_of(mv);
                let follow = |before: Option<usize>| {
                    before.map_or(0, |before| {
                        i32::from(self.memory.follow[before * SLOTS + now])
                    })
                };
                i32::from(self.memory.history[now])
                    + follow(befores[0])
                    + follow(befores[1])
                    + follow(befores[2]) * far / 1_024
            };
            (rank, mv)
        }));
    }

    /// The more valuable the victim and the cheaper the attacker, the earlier.
    /// Below 0 when the exchange loses material.
    fn capture_rank(&self, mv: Move, hint: Option<Move>) -> i32 {
        if Some(mv) == hint {
            return HINT;
        }
        let taken = victim(&self.position, mv);
        let piece = self.position.piece_at(mv.from).expect("a legal move");
        let won = taken.map_or(0, |kind| VALUE[kind as usize]);
        let mut rank = (won + promoted(mv)) * 16 - VALUE[piece.kind as usize];
        if let Some(kind) = taken {
            let place = self.slot_of(mv) * 6 + kind as usize;
            rank += i32::from(self.memory.taken[place]) * self.options.tune.taken / 1_024;
        }
        let under = mv.promotion.is_some_and(|to| to != Promotion::Queen);
        let risky = VALUE[piece.kind as usize] > won || mv.promotion.is_some();
        if under || risky && gain(&self.position, mv) < -20 {
            rank - 1_000_000
        } else {
            GOOD + rank
        }
    }
}

/// Everything [`Run::lateness`] weighs.
struct Late {
    depth: i32,
    index: usize,
    rank: i32,
    quiet: bool,
    improving: bool,
    narrow: bool,
    cut: bool,
    hint_takes: bool,
}

/// Ranks: the table move, winning captures, killers, quiet moves by history,
/// promotions to less than a queen, losing captures.
const HINT: i32 = 4_000_000;
const GOOD: i32 = 2_000_000;
const KILLER: i32 = 1_000_000;
const UNDER: i32 = -200_000;

/// No sequence of moves can lead to mate, judged by material alone. The rules
/// know more such positions; these are the ones a search meets all the time.
fn dead(position: &Position) -> bool {
    let of = |kind| position.pieces(Side::White, kind) | position.pieces(Side::Black, kind);
    let occupied = position.occupied();
    if occupied.count_ones() > 4 || of(Kind::Pawn) | of(Kind::Rook) | of(Kind::Queen) != 0 {
        return false;
    }
    let bishops = of(Kind::Bishop);
    let light = 0x55AA_55AA_55AA_55AA;
    occupied.count_ones() <= 3
        || of(Kind::Knight) == 0 && (bishops & light == 0 || bishops & !light == 0)
}

/// Base two logarithm in 1024ths. Integers only, so every machine agrees.
fn log2(x: usize) -> i32 {
    static TABLE: LazyLock<[i32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|x| {
            let mut value = (x.max(1) as u64) << 32;
            let whole = value.ilog2() - 32;
            value >>= whole;
            let mut log = whole as i32;
            for _ in 0..10 {
                value = ((u128::from(value) * u128::from(value)) >> 32) as u64;
                log *= 2;
                if value >= 2 << 32 {
                    value >>= 1;
                    log += 1;
                }
            }
            log
        })
    });
    TABLE[x.min(255)]
}

/// Moves the highest rank to the front and keeps the order of equals.
fn pull_best(moves: &mut [(i32, Move)]) {
    let mut best = 0;
    for i in 1..moves.len() {
        if moves[i].0 > moves[best].0 {
            best = i;
        }
    }
    moves[..=best].rotate_right(1);
}

fn bound(best: i32, first_alpha: i32, beta: i32, historic: bool) -> Bound {
    // A line may touch a repetition and still be scored by the board. Only the
    // draw itself, and mates that hinge on it, must not leave this history.
    if historic && (best == 0 || best.abs() >= MATE_BOUND) {
        Bound::Order
    } else if best >= beta {
        Bound::Lower
    } else if best > first_alpha {
        Bound::Exact
    } else {
        Bound::Upper
    }
}

/// The table score when it settles this window at once.
fn usable(known: &Entry, alpha: i32, beta: i32, ply: usize) -> Option<i32> {
    let score = from_table(known.score, ply);
    let usable = match known.bound {
        Bound::Order => false,
        Bound::Exact => true,
        Bound::Lower => score >= beta,
        Bound::Upper => score <= alpha,
    };
    usable.then_some(score)
}

/// The table score in place of the static one, when it says more.
fn closer(known: &Entry, score: i32, ply: usize) -> i32 {
    let found = from_table(known.score, ply);
    let better = match known.bound {
        Bound::Order => false,
        Bound::Exact => true,
        Bound::Lower => found > score,
        Bound::Upper => found < score,
    };
    if better && found.abs() < MATE_BOUND {
        found
    } else {
        score
    }
}

/// Moves `value` towards `bonus`, never beyond [`MOST`].
fn pull(value: &mut i16, bonus: i32) {
    let bonus = bonus.clamp(-MOST, MOST);
    let old = i32::from(*value);
    *value = (old + bonus - old * bonus.abs() / MOST) as i16;
}

/// In the table, the distance to mate counts from the node, not from the root.
fn to_table(score: i32, ply: usize) -> i16 {
    let ply = ply as i32;
    let score = match score {
        s if s >= MATE_BOUND => s + ply,
        s if s <= -MATE_BOUND => s - ply,
        s => s,
    };
    score as i16
}

fn from_table(score: i16, ply: usize) -> i32 {
    let ply = ply as i32;
    match i32::from(score) {
        s if s >= MATE_BOUND => s - ply,
        s if s <= -MATE_BOUND => s + ply,
        s => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluate_position;

    fn run_on(line: &Line, test: impl FnOnce(&mut Run)) {
        let mut table = Table::new(1 << 16);
        table.start_search(false);
        let mut memory = Memory::default();
        memory.forget();
        let roots = line.position().legal_moves().to_vec();
        let (stop, team) = (StopToken::default(), Team::default());
        test(&mut Run::new(
            &table,
            line,
            &roots,
            Limits::default(),
            Options::default(),
            &stop,
            Instant::now(),
            memory,
            &team,
        ));
    }

    /// What is carried from move to move equals what a fresh start computes, on
    /// the way out and on the way back.
    #[test]
    fn frames_equal_a_fresh_start() {
        for (seed, fen) in [
            (1, tk_protocol::START_FEN),
            (
                2,
                "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            ),
            (
                3,
                "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            ),
            (4, "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1"),
        ] {
            let start = Line::new(Position::from_fen(fen).unwrap());
            let mut seed: u64 = seed;
            run_on(&start, |run| {
                let mut fens = Vec::new();
                for _ in 0..150 {
                    let moves = run.position.legal_moves();
                    if moves.is_empty() || run.position.halfmove_clock() > 90 {
                        break;
                    }
                    fens.push(run.position.to_fen());
                    seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
                    run.make(moves[(seed >> 33) as usize % moves.len()]);
                    run_on(&Line::new(run.position.clone()), |fresh| {
                        let (ours, theirs) = (run.top(), fresh.top());
                        assert_eq!(ours.placed, theirs.placed);
                        assert_eq!((ours.phase, ours.key), (theirs.phase, theirs.key));
                        assert_eq!(ours.parts, theirs.parts);
                    });
                    assert_eq!(run.static_score(), evaluate_position(&run.position));
                    if !run.check() {
                        run.pass();
                        assert_eq!(run.position.key(), run.position.computed_key());
                        assert_eq!(run.static_score(), evaluate_position(&run.position));
                        run.unmake();
                    }
                }
                assert!(fens.len() > 20);
                while let Some(fen) = fens.pop() {
                    run.unmake();
                    assert_eq!(run.position.to_fen(), fen);
                }
                assert_eq!(run.frames.len(), 1);
            });
        }
    }

    #[test]
    fn mate_scores_count_from_the_node_in_the_table() {
        for ply in [0, 1, 17, MAX_PLY] {
            for score in [0, 55, -700, MATE - 100, 100 - MATE, MATE - 97, 97 - MATE] {
                assert_eq!(from_table(to_table(score, ply), ply), score);
            }
        }
        // Mate three plies below a node at ply 10, found again at ply 4.
        assert_eq!(from_table(to_table(MATE - 13, 10), 4), MATE - 7);
        assert_eq!(from_table(to_table(13 - MATE, 10), 4), 7 - MATE);
    }

    /// Runs `test` where `fen` leads by the moves of `game`, played before the
    /// search, and then by those of `inside`, played within it.
    fn after(fen: &str, game: &str, inside: &str, test: impl FnOnce(&mut Run)) {
        let mut line = Line::new(Position::from_fen(fen).unwrap());
        for mv in game.split_whitespace() {
            line.play(mv.parse().unwrap()).unwrap();
        }
        run_on(&line, |run| {
            for mv in inside.split_whitespace() {
                run.make(mv.parse().unwrap());
            }
            test(run);
        });
    }

    const ROOKS: &str = "6k1/8/8/8/8/8/8/R5K1 w - - 0 1";

    #[test]
    fn what_counts_as_a_repetition() {
        let drawn = |game: &str, inside: &str| {
            let mut found = false;
            after(ROOKS, game, inside, |run| {
                found = run.by_history().is_some()
            });
            found
        };
        let back = "a1a2 g8h8 a2a1 h8g8";
        // Once back to a position of this very line is enough.
        assert!(drawn("", back));
        assert!(drawn("a1b1 g8h8 b1a1 h8g8", back), "the root counts too");
        // A position from before the root needs a third time.
        assert!(!drawn("a1a2 g8h8", "a2a1 h8g8"));
        assert!(drawn("a1a2 g8h8 a2a1 h8g8 a1a2 g8h8", "a2a1 h8g8"));
        // Another side to move, or another right to castle, is another position.
        assert!(!drawn("", "a1a2 g8h8 a2a1"));
        let mut found = true;
        let castle = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1";
        after(castle, "", "a1a2 e8d8 a2a1 d8e8", |run| {
            found = run.by_history().is_some();
        });
        assert!(!found);
    }

    #[test]
    fn a_hundred_quiet_plies_are_a_draw_and_ninety_nine_are_not() {
        for (count, drawn) in [
            (97, false),
            (98, false),
            (99, true),
            (120, false),
            (149, true),
        ] {
            let fen = format!("6k1/8/8/8/8/8/8/R5K1 w - - {count} 90");
            after(&fen, "", "a1a2", |run| {
                assert_eq!(run.by_history().is_some(), drawn, "{count}");
            });
        }
    }

    #[test]
    fn the_table_tells_histories_apart() {
        let key = |fen: &str, game: &str, inside: &str, depth| {
            let mut key = 0;
            after(fen, game, inside, |run| key = run.table_key(depth));
            key
        };
        let back = "a1a2 g8h8 a2a1 h8g8";
        assert_ne!(key(ROOKS, "", "", 1), key(ROOKS, "", back, 1));
        assert_eq!(
            key(ROOKS, "", "a1b1 g8h8", 1),
            key(ROOKS, "", "a1a2 g8h8 a2b2 h8g8 b2b1 g8h8", 1)
        );
        // Near the fifty-move draw the count matters, far from it it does not.
        let at = |count| {
            let fen = format!("6k1/8/8/8/8/8/8/R5K1 w - - {count} 90");
            key(&fen, "", "", 10)
        };
        assert_eq!(at(10), at(11));
        assert_ne!(at(80), at(81));
    }

    #[test]
    fn what_may_be_kept_in_the_table() {
        let kept = |best, historic| bound(best, 0, 100, historic);
        assert_eq!(kept(150, false), Bound::Lower);
        assert_eq!(kept(50, false), Bound::Exact);
        assert_eq!(kept(-10, false), Bound::Upper);
        assert_eq!(kept(0, false), Bound::Upper);
        assert_eq!(kept(50, true), Bound::Exact);
        // Draws and mates that depend on this history hold for no other.
        assert_eq!(kept(0, true), Bound::Order);
        assert_eq!(kept(MATE - 5, true), Bound::Order);
        assert_eq!(kept(5 - MATE, true), Bound::Order);
    }

    #[test]
    fn what_a_table_score_settles() {
        let entry = |bound, score| {
            let mut table = Table::new(1 << 10);
            table.start_search(false);
            table.put(1, 5, bound, score, None);
            table.get(1).unwrap()
        };
        let settles = |bound, score| usable(&entry(bound, score), 10, 20, 0);
        assert_eq!(settles(Bound::Exact, 15), Some(15));
        assert_eq!(settles(Bound::Order, 15), None);
        assert_eq!(settles(Bound::Lower, 20), Some(20));
        assert_eq!(settles(Bound::Lower, 19), None);
        assert_eq!(settles(Bound::Upper, 10), Some(10));
        assert_eq!(settles(Bound::Upper, 11), None);
        let nearer = |bound, score| closer(&entry(bound, score), 50, 0);
        assert_eq!(nearer(Bound::Exact, 40), 40);
        assert_eq!(nearer(Bound::Lower, 60), 60);
        assert_eq!(nearer(Bound::Lower, 40), 50);
        assert_eq!(nearer(Bound::Upper, 40), 40);
        assert_eq!(nearer(Bound::Upper, 60), 50);
        assert_eq!(nearer(Bound::Order, 40), 50);
        assert_eq!(
            nearer(Bound::Exact, 29_990),
            50,
            "a mate is no static score"
        );
    }

    /// Black is not in check and cannot move: the knight is pinned.
    const STALEMATE: &str = "R5nk/8/5P2/8/4B3/8/8/K7 b - - 0 1";

    #[test]
    fn stalemate_is_a_draw_at_every_kind_of_node() {
        after(STALEMATE, "", "", |run| {
            assert!(!run.check() && !run.position.has_legal_move());
            assert_eq!(run.captures(-INFINITY, INFINITY, 1, 0, false).score, 0);
            // Far above the window, where nodes are cut without looking further.
            for depth in [1, 3, 8] {
                let value = run.inside(depth, -6_001, -6_000, 1, false, true);
                assert_eq!(value.score, 0, "depth {depth}");
            }
        });
    }

    /// The same, reached by a move, so that passing would be allowed.
    #[test]
    fn nobody_passes_out_of_stalemate_or_zugzwang() {
        let before = "R5nk/8/8/5P2/4B3/8/8/K7 w - - 0 1";
        after(before, "", "f5f6", |run| {
            run.options.futility = false;
            let value = run.inside(8, -6_001, -6_000, 1, false, true);
            assert_eq!(value.score, 0);
        });
        // Whoever has to move loses the pawn and the game.
        let before = "8/8/8/4pK2/4P3/3k4/8/8 b - - 0 1";
        after(before, "", "d3d4", |run| {
            run.options.futility = false;
            let value = run.inside(12, -101, -100, 1, false, true);
            assert!(value.score < -100, "{}", value.score);
        });
    }

    /// A draw by going back rests on the way here, so no score that uses it may be
    /// found in the table for the same position without that way.
    #[test]
    fn scores_in_the_table_hold_without_the_way_there() {
        let options = Options {
            cycles: true,
            ..Options::EXACT
        };
        let mut checked = 0;
        for (fen, depth) in [
            ("6k1/8/8/8/8/8/8/R5K1 w - - 0 1", 5),
            ("8/8/4k3/8/3RK3/8/6b1/8 w - - 0 1", 5),
            // Black is lost but for checks on e1 and h4 that come back to the root.
            ("6k1/1Q3ppp/8/1R6/8/8/R5PK/4q3 b - - 0 1", 5),
        ] {
            let line = Line::new(Position::from_fen(fen).unwrap());
            run_on(&line, |run| {
                run.options = options;
                run.limits.depth = depth;
                run.deepen(None, &mut |_| {}).unwrap();
                for first in line.position().legal_moves().to_vec() {
                    run.make(first);
                    for second in run.position.legal_moves().to_vec() {
                        run.make(second);
                        let known = run.table.get(run.table_key(depth as i32 - 2));
                        if let Some(known) =
                            known.filter(|known| u32::from(known.depth) == depth - 2)
                        {
                            let score = from_table(known.score, 0);
                            run_on(&Line::new(run.position.clone()), |fresh| {
                                // The count of quiet moves goes into the score.
                                let clock = run.position.halfmove_clock();
                                assert_eq!(fresh.position.halfmove_clock(), clock);
                                fresh.options = options;
                                fresh.limits.depth = depth - 2;
                                let real = fresh.deepen(None, &mut |_| {}).unwrap().value;
                                let holds = match known.bound {
                                    Bound::Exact => score == real,
                                    Bound::Lower => score <= real,
                                    Bound::Upper => score >= real,
                                    Bound::Order => return,
                                };
                                assert!(holds, "{first} {second}: {score} against {real}");
                                checked += 1;
                            });
                        }
                        run.unmake();
                    }
                    run.unmake();
                }
            });
        }
        assert!(checked > 50, "{checked}");
    }

    #[test]
    fn a_win_seen_after_passing_is_only_a_bound() {
        // White mates next move even after giving one away.
        after("7k/8/5K2/8/8/8/8/R5Q1 w - - 0 1", "", "f6f7 h8h7", |run| {
            run.options.futility = false;
            let value = run.inside(4, 99, 100, 2, false, true);
            assert_eq!(value.score, 100);
        });
    }

    /// Mates stored on the way count from their own node.
    #[test]
    fn stored_mates_are_right_for_their_node() {
        let mut checked = 0;
        for (fen, plies) in [
            ("7k/8/8/8/8/8/R7/1R4K1 w - - 0 1", 3),
            ("7k/R7/8/8/8/8/8/1R4K1 b - - 0 1", 2),
            ("5rk1/5ppp/8/8/8/8/3R1PPP/3R2K1 w - - 0 1", 0),
        ] {
            let line = Line::new(Position::from_fen(fen).unwrap());
            run_on(&line, |run| {
                run.limits.depth = 8;
                let report = run.deepen(None, &mut |_| {}).unwrap();
                if plies > 0 {
                    assert_eq!(mate_distance(report.value), Some(plies));
                }
                for (gone, &mv) in report.pv.iter().enumerate() {
                    for depth in 0..12 {
                        let Some(entry) = run.table.get(run.table_key(depth)) else {
                            continue;
                        };
                        let known = matches!(entry.bound, Bound::Exact);
                        if let Some(left) = mate_distance(entry.score.into()).filter(|_| known) {
                            assert_eq!(left, plies - gone as u32, "{fen} after {gone}");
                            checked += 1;
                        }
                    }
                    run.make(mv);
                }
            });
        }
        assert!(checked > 0);
        // A leaf reached at ply 7: Black must take, then White mates by capture.
        let leaf = "5r1k/6pp/8/8/8/8/8/K4R1Q w - - 0 1";
        after(leaf, "", "", |run| {
            let value = run.captures(-INFINITY, INFINITY, 7, 0, false);
            if let Some(entry) = run.table.get(run.table_key(0)) {
                assert_eq!(from_table(entry.score, 7), value.score);
            }
        });
    }

    #[test]
    fn mated_at_a_leaf_counts_the_plies() {
        after("R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1", "", "", |run| {
            assert!(run.check());
            let value = run.captures(-INFINITY, INFINITY, 7, 0, true);
            assert_eq!(value.score, 7 - MATE);
        });
    }

    #[test]
    fn a_search_of_some_root_moves_leaves_no_score_for_the_root() {
        let line = Line::new(Position::start());
        let only = ["a2a3".parse().unwrap()];
        let mut searcher = Searcher::new(1 << 16);
        let limits = Limits {
            depth: 4,
            ..Limits::default()
        };
        let stop = StopToken::default();
        searcher.search(
            &line,
            Some(&only),
            limits,
            Options::default(),
            &stop,
            |_| {},
        );
        assert!(searcher.table.get(line.position().key()).is_none());
        searcher.search(&line, None, limits, Options::default(), &stop, |_| {});
        assert!(searcher.table.get(line.position().key()).is_some());
    }

    #[test]
    fn logarithm() {
        assert_eq!((log2(0), log2(1), log2(2), log2(64)), (0, 0, 1_024, 6_144));
        assert!((1_622..=1_624).contains(&log2(3)));
        assert!((1..255).all(|x| log2(x) <= log2(x + 1)));
    }

    #[test]
    fn history_stays_in_bounds() {
        let mut value = 0;
        for _ in 0..1_000 {
            pull(&mut value, MOST);
        }
        assert!(i32::from(value) <= MOST && value > 16_000);
        for _ in 0..1_000 {
            pull(&mut value, -MOST);
        }
        assert!(i32::from(value) >= -MOST && value < -16_000);
    }
}
