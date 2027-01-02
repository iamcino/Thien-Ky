//! Builds the opening book of the engine from its own searches.
//!
//! ```sh
//! cargo run --release -p tk-engine --example book -- build FILE [spots=N] [nodes=N] [check=N]
//! cargo run --release -p tk-engine --example book -- check FILE [nodes=N]
//! ```
//! `build` writes the same file whatever the number of processors, because it
//! counts nodes and never looks at a clock. `check` searches every move of a book
//! more deeply and tells how much they lose.
//!
//! The tree starts at the first position and grows where games are most likely to
//! go. At our own moves it takes the one with the best prospects. The other side
//! does not always play well: part of the time it picks among the good moves that
//! the engine sees, otherwise it plays what somebody who looks one to six plies
//! ahead would play, more often as the game goes on. So a line that is a little worse against perfect play is
//! chosen when many will go wrong there. In the end every move is searched once
//! more, and those that lose too much are thrown out.
//!
//! The method comes from `tools/teach/src/plan.rs` of Dịch Trận (d11c2b2). New
//! here: rounds of a fixed size, so that the result repeats itself, and the last
//! check.
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt::Write as _,
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex, PoisonError,
    },
    thread,
};

use tk_engine::{Book, Finish, Limits, Line, Options, Searcher, STACK};
use tk_protocol::{Move, Side};
use tk_rules::Position;
use tk_search_api::StopToken;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// From this ply on the engine thinks for itself.
const LAST: usize = 24;
/// Moves worse than the best by more than this are not looked at, and no more than
/// so many of ours and of theirs.
const NEAR: i32 = 60;
const MOST: [usize; 2] = [8, 9];
/// The first look at a move takes one in so many nodes of a whole one. With much
/// fewer the usual first moves are missed.
const ROUGH: u64 = 16;
/// The part of their moves that the other side plays like somebody who looks only
/// a few plies ahead, once the game is `SETTLED` plies old. It grows up to there,
/// for nobody has to look ahead to begin a game.
const HASTY: f64 = 0.5;
const SETTLED: usize = 8;
/// The first move of each side is there for games to differ. The tree looks at all
/// good ones about as often, and their shares fall half as fast.
const FIRST: usize = 2;
/// Positions seen less often than this are not known well enough.
const TRUSTED: u32 = 6;
/// How much the tree also looks at moves of ours that seem a little worse. More of
/// it gives more ways to open, each known less far.
const CURIOUS: f64 = 0.08;
/// A share falls to a third for every such step down in prospects.
const STEP: f64 = 0.025;
/// A move may lose this much at most in the last check. Two searches of the same
/// position differ by about as much.
const LOSS: i32 = 30;
/// And the share of one that loses this much falls to a third.
const FADE: f64 = 20.0;
/// The last check takes the mean of so many rounds, which odd and even depths and
/// luck disturb less than a single one.
const ROUNDS: usize = 4;
/// Positions opened in one round. Part of the recipe: another number gives
/// another book.
const ROUND: usize = 16;
/// How far ahead the other side looks when it does not play well.
const GLANCES: u32 = 6;

struct Edge {
    mv: Move,
    /// How often the other side plays it. Of no use for our own moves.
    share: f64,
    /// Our prospects after it, from 0 to 1.
    value: f64,
    visits: u32,
}

struct Spot {
    edges: Vec<Edge>,
    value: f64,
}

/// A position and the number of plies before it, so the tree never goes round.
type Key = (u64, usize);
type Tree = HashMap<Key, Spot>;
/// Our moves with their shares.
type Kept = HashMap<Key, Vec<(Move, u8)>>;

/// The points to expect from a score of the engine.
fn expect(score: i32) -> f64 {
    1.0 / (1.0 + (-f64::from(score) / 250.0).exp())
}

fn key(line: &Line) -> Key {
    (line.position().key(), line.moves().len())
}

fn after(line: &Line, mv: Move) -> Line {
    let mut next = line.clone();
    next.play(mv).expect("a legal move");
    next
}

struct Thinker {
    searcher: Searcher,
}

impl Thinker {
    fn new() -> Self {
        Self {
            searcher: Searcher::new(16 << 20),
        }
    }

    /// The best move among `only` with its score. Always the same for the same
    /// question.
    fn look(
        &mut self,
        line: &Line,
        only: Option<&[Move]>,
        limits: Limits,
        each: impl FnMut(&tk_engine::Report),
    ) -> Option<(Move, i32, u32)> {
        self.searcher.new_game();
        let stop = StopToken::default();
        match self
            .searcher
            .search(line, only, limits, Options::default(), &stop, each)
        {
            Finish::Best { mv, report, .. } => Some((mv, report.value, report.depth)),
            Finish::NoMove => None,
        }
    }

    fn score(&mut self, line: &Line, nodes: u64) -> Option<(Move, i32)> {
        let found = self.look(line, None, within(nodes), |_| {})?;
        Some((found.0, found.1))
    }

    /// The score of `mv` for the side that plays it. A move that ends the game
    /// counts as a draw here, a mate this early is found by the search itself.
    fn below(&mut self, line: &Line, mv: Move, nodes: u64) -> i32 {
        self.score(&after(line, mv), nodes)
            .map_or(0, |(_, score)| -score)
    }

    /// The moves worth looking at.
    fn open(&mut self, line: &Line, ours: bool, nodes: u64) -> Option<Spot> {
        let (best, top) = self.score(line, nodes)?;
        let mut rough: Vec<(Move, i32)> = line
            .position()
            .legal_moves()
            .to_vec()
            .into_iter()
            .filter(|&mv| mv != best)
            .map(|mv| (mv, self.below(line, mv, nodes / ROUGH)))
            .collect();
        rough.sort_by_key(|&(_, score)| -score);
        let mut scored = vec![(best, top)];
        for (mv, score) in rough.into_iter().take(MOST[usize::from(!ours)] - 1) {
            if score >= top - NEAR {
                scored.push((mv, self.below(line, mv, nodes / 3).min(top)));
            }
        }
        scored.retain(|&(_, score)| score >= top - NEAR);
        let weight = |score: i32| (f64::from(score - top) / 30.0).exp();
        let total: f64 = scored.iter().map(|&(_, score)| weight(score)).sum();
        // Of the good moves half by their score and half evenly, because people like
        // other moves than the engine.
        let even = 1.0 / scored.len() as f64;
        let hasty = HASTY * line.moves().len().min(SETTLED) as f64 / SETTLED as f64;
        let mut edges: Vec<Edge> = scored
            .iter()
            .map(|&(mv, score)| Edge {
                mv,
                share: (1.0 - hasty) * (weight(score) / total + even) / 2.0,
                value: if ours {
                    expect(score)
                } else {
                    1.0 - expect(score)
                },
                visits: 0,
            })
            .collect();
        if !ours {
            for mv in self.glances(line) {
                let share = hasty / f64::from(GLANCES);
                if let Some(edge) = edges.iter_mut().find(|edge| edge.mv == mv) {
                    edge.share += share;
                    continue;
                }
                let score = self.below(line, mv, nodes / 3).min(top);
                edges.push(Edge {
                    mv,
                    share,
                    value: 1.0 - expect(score),
                    visits: 0,
                });
            }
        }
        let mut spot = Spot { edges, value: 0.0 };
        spot.settle(ours);
        Some(spot)
    }

    /// What people who look one to six plies ahead would play.
    fn glances(&mut self, line: &Line) -> Vec<Move> {
        let mut found: Vec<Move> = Vec::new();
        let limits = Limits {
            depth: GLANCES,
            ..Limits::default()
        };
        self.look(line, None, limits, |report| found.push(report.pv[0]));
        found
    }
}

fn within(nodes: u64) -> Limits {
    Limits {
        nodes: nodes.max(1),
        ..Limits::default()
    }
}

impl Spot {
    fn settle(&mut self, ours: bool) {
        self.value = if ours {
            self.edges.iter().map(|edge| edge.value).fold(0.0, f64::max)
        } else {
            let total: f64 = self.edges.iter().map(|edge| edge.share).sum();
            let sum: f64 = self.edges.iter().map(|edge| edge.share * edge.value).sum();
            sum / total
        };
    }

    /// Where to go on when the tree grows: in `search` of the best move, or by the
    /// shares.
    fn next(&mut self, search: bool) -> Option<Move> {
        let visits = f64::from(self.visits() + 1);
        let want = |edge: &Edge| {
            let seen = f64::from(edge.visits);
            if search {
                edge.value + CURIOUS * visits.sqrt() / (1.0 + seen)
            } else {
                edge.share * visits - seen
            }
        };
        let edge = self
            .edges
            .iter_mut()
            .max_by(|a, b| want(a).total_cmp(&want(b)))?;
        edge.visits += 1;
        Some(edge.mv)
    }

    fn visits(&self) -> u32 {
        self.edges.iter().map(|edge| edge.visits).sum()
    }

    /// The moves nearly as good as the best and looked at closely, with shares.
    fn choices(&self, ply: usize) -> Vec<(Move, u8)> {
        let step = if ply < FIRST { 2.0 * STEP } else { STEP };
        let mut kept: Vec<(Move, u8)> = Vec::new();
        for edge in &self.edges {
            let share = 100.0 * ((edge.value - self.value) / step).exp();
            if edge.visits >= 2 && share >= 10.0 {
                kept.push((edge.mv, share as u8));
            }
        }
        kept.sort_by_key(|&(_, share)| std::cmp::Reverse(share));
        kept
    }
}

/// One for each processor.
fn crew() -> Vec<Thinker> {
    let jobs = thread::available_parallelism().map_or(1, usize::from);
    (0..jobs).map(|_| Thinker::new()).collect()
}

/// Runs `work` on every item, each thinker on its own thread. The answers keep
/// the order of the items.
fn everywhere<T: Sync, A: Send>(
    crew: &mut [Thinker],
    items: &[T],
    work: impl Fn(&mut Thinker, &T) -> A + Sync,
) -> Result<Vec<A>> {
    let next = AtomicUsize::new(0);
    let answers: Vec<Mutex<Option<A>>> = items.iter().map(|_| Mutex::new(None)).collect();
    thread::scope(|scope| -> Result<()> {
        for thinker in crew {
            let run = || loop {
                let place = next.fetch_add(1, Ordering::Relaxed);
                let (Some(item), Some(answer)) = (items.get(place), answers.get(place)) else {
                    break;
                };
                let found = work(thinker, item);
                *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
            };
            thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, run)?;
        }
        Ok(())
    })?;
    let found = answers
        .into_iter()
        .map(|answer| answer.into_inner().unwrap_or_else(PoisonError::into_inner));
    Ok(found.collect::<Option<_>>().ok_or("no answer")?)
}

fn grow(crew: &mut [Thinker], ours: Side, spots: usize, nodes: u64) -> Result<Tree> {
    let mine = |line: &Line| line.position().side_to_move() == ours;
    let mut tree = Tree::new();
    let mut idle = 0;
    while tree.len() < spots && idle < 1_000 {
        let mut leaves: Vec<(Line, Vec<(Key, Move)>)> = Vec::new();
        for _ in 0..ROUND {
            let mut line = Line::new(Position::start());
            let mut path = Vec::new();
            while let Some(spot) = tree.get_mut(&key(&line)) {
                let Some(mv) = spot.next(mine(&line) && line.moves().len() >= FIRST) else {
                    break;
                };
                path.push((key(&line), mv));
                line = after(&line, mv);
            }
            let known = |(leaf, _): &(Line, _)| key(leaf) == key(&line);
            let over = line.position().legal_moves().is_empty();
            if line.moves().len() < LAST && !over && !leaves.iter().any(known) {
                leaves.push((line, path));
            }
        }
        idle = if leaves.is_empty() { idle + 1 } else { 0 };
        let opened = everywhere(crew, &leaves, |thinker, (line, _)| {
            thinker.open(line, mine(line), nodes)
        })?;
        for ((line, path), spot) in leaves.iter().zip(opened) {
            let Some(spot) = spot else { continue };
            let mut value = spot.value;
            tree.insert(key(line), spot);
            for (at, mv) in path.iter().rev() {
                let spot = tree.get_mut(at).ok_or("a path outside the tree")?;
                let ours = (at.1 % 2 == 0) == (ours == Side::White);
                if let Some(edge) = spot.edges.iter_mut().find(|edge| edge.mv == *mv) {
                    edge.value = value;
                }
                spot.settle(ours);
                value = spot.value;
            }
        }
        if tree.len() % 1_000 < ROUND {
            eprintln!("{ours:?}: {} positions", tree.len());
        }
    }
    Ok(tree)
}

/// Every position with a move of ours that the machine can get to by playing only
/// such moves, in the order of the tree.
fn walk(trees: &[(Side, Tree)], kept: &Kept) -> Vec<Line> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for (side, tree) in trees {
        let mut open = vec![Line::new(Position::start())];
        while let Some(line) = open.pop() {
            let at = key(&line);
            let ours = line.position().side_to_move() == *side;
            if ours && !kept.contains_key(&at) || !seen.insert((*side == Side::White, at)) {
                continue;
            }
            let moves: Vec<Move> = if ours {
                found.push(line.clone());
                kept[&at].iter().map(|(mv, _)| *mv).collect()
            } else {
                let edges = tree.get(&at).into_iter().flat_map(|spot| &spot.edges);
                edges.map(|edge| edge.mv).collect()
            };
            open.extend(moves.iter().rev().map(|&mv| after(&line, mv)));
        }
    }
    found
}

/// Throws out what the machine never gets to.
fn prune(trees: &[(Side, Tree)], kept: &mut Kept) {
    let found: HashSet<Key> = walk(trees, kept).iter().map(key).collect();
    kept.retain(|at, _| found.contains(at));
}

/// The moves that lead on from a position: ours with their shares, and those of
/// the other side after which there is more to say.
fn children(trees: &[(Side, Tree)], kept: &Kept, line: &Line) -> Vec<(Move, Option<u8>)> {
    let at = key(line);
    let mut moves: Vec<(Move, Option<u8>)> = Vec::new();
    for &(mv, share) in kept.get(&at).into_iter().flatten() {
        moves.push((mv, Some(share)));
    }
    for (side, tree) in trees {
        if *side == line.position().side_to_move() {
            continue;
        }
        for edge in tree.get(&at).into_iter().flat_map(|spot| &spot.edges) {
            let next = key(&after(line, edge.mv));
            if kept.contains_key(&next) && moves.iter().all(|(mv, _)| *mv != edge.mv) {
                moves.push((edge.mv, None));
            }
        }
    }
    moves
}

fn write(trees: &[(Side, Tree)], kept: &Kept) -> String {
    let mut text = String::new();
    let mut seen = HashSet::new();
    let mut open = vec![(Line::new(Position::start()), None)];
    while let Some((line, share)) = open.pop() {
        if let Some(mv) = line.moves().last() {
            let _ = write!(text, "{} {mv}", line.moves().len() - 1);
            if let Some(share) = share {
                let _ = write!(text, " {share}");
            }
            text.push('\n');
        }
        if !seen.insert(key(&line)) {
            continue;
        }
        let moves = children(trees, kept, &line);
        open.extend(
            moves
                .iter()
                .rev()
                .map(|&(mv, share)| (after(&line, mv), share)),
        );
    }
    text
}

/// What each of the moves loses against the best, as far as `nodes` can tell.
fn losses(thinker: &mut Thinker, line: &Line, moves: &[(Move, u8)], nodes: u64) -> Vec<i32> {
    let mut deep = |only: Option<&[Move]>, depth: Option<u32>| {
        let limits = Limits {
            depth: depth.unwrap_or(Limits::default().depth),
            ..within(nodes)
        };
        let mut rounds = Vec::new();
        let (mv, _, _) = thinker.look(line, only, limits, |report| {
            rounds.push((report.depth, report.value));
        })?;
        let last = &rounds[rounds.len().saturating_sub(ROUNDS)..];
        let sum: i32 = last.iter().map(|round| round.1).sum();
        Some((mv, sum / last.len().max(1) as i32, last.last()?.0))
    };
    let Some((best, top, depth)) = deep(None, None) else {
        return vec![0; moves.len()];
    };
    let mut loss = |mv: Move| {
        if mv == best {
            return 0;
        }
        let found = deep(Some(&[mv]), Some(depth));
        found.map_or(0, |(_, score, _)| (top - score).max(0))
    };
    moves.iter().map(|&(mv, _)| loss(mv)).collect()
}

/// The share of a move that loses so much.
fn faded(share: u8, lost: i32) -> u8 {
    let left = f64::from(share) * (-f64::from(lost) / FADE).exp();
    left.round().max(1.0) as u8
}

fn build(file: &str, spots: usize, nodes: u64, check: u64) -> Result<()> {
    let mut crew = crew();
    let mut trees = Vec::new();
    let mut kept = Kept::new();
    for side in [Side::White, Side::Black] {
        let tree = grow(&mut crew, side, spots, nodes)?;
        for (at, spot) in &tree {
            let ours = (at.1 % 2 == 0) == (side == Side::White);
            let choices = spot.choices(at.1);
            if ours && spot.visits() >= TRUSTED && !choices.is_empty() {
                kept.insert(*at, choices);
            }
        }
        trees.push((side, tree));
    }
    prune(&trees, &mut kept);
    let before = kept.len();
    let places: Vec<(Line, Vec<(Move, u8)>)> = walk(&trees, &kept)
        .into_iter()
        .map(|line| {
            let moves = kept[&key(&line)].clone();
            (line, moves)
        })
        .collect();
    eprintln!("checking {} positions", places.len());
    let lost = everywhere(&mut crew, &places, |thinker, (line, moves)| {
        losses(thinker, line, moves, check)
    })?;
    let mut thrown = 0;
    for ((line, moves), lost) in places.iter().zip(lost) {
        let good: Vec<(Move, u8)> = moves
            .iter()
            .zip(lost)
            .filter(|(_, lost)| *lost <= LOSS)
            .map(|(&(mv, share), lost)| (mv, faded(share, lost)))
            .collect();
        thrown += moves.len() - good.len();
        if good.is_empty() {
            kept.remove(&key(line));
        } else {
            kept.insert(key(line), good);
        }
    }
    // Moves thrown out cut off what only they lead to.
    prune(&trees, &mut kept);
    let mut text = format!(
        "# {} spots={spots} nodes={nodes} check={check} last={LAST} near={NEAR} hasty={HASTY} settled={SETTLED} first={FIRST} \
         trusted={TRUSTED} curious={CURIOUS} step={STEP} loss={LOSS} fade={FADE} round={ROUND}\n",
        tk_engine::MODEL
    );
    text += &write(&trees, &kept);
    let book = Book::read(&text).ok_or("the book cannot be read again")?;
    println!(
        "{} of {before} positions, {thrown} moves thrown out, {} bytes",
        book.len(),
        text.len()
    );
    fs::write(file, text)?;
    Ok(())
}

/// Searches every move of a book again.
fn check(file: &str, nodes: u64) -> Result<()> {
    let text = fs::read_to_string(file)?;
    let book = Book::read(&text).ok_or("not a book")?;
    let mut crew = crew();
    let mut places: Vec<(Line, Vec<(Move, u8)>)> = Vec::new();
    let mut lines = vec![Line::new(Position::start())];
    let mut seen = HashSet::new();
    for row in text.lines().filter(|row| !row.starts_with('#')) {
        let mut words = row.split(' ');
        let (ply, mv) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let ply: usize = ply.parse()?;
        lines.truncate(ply + 1);
        let line = lines[ply].clone();
        if !book.moves(&line).is_empty() && seen.insert(key(&line)) {
            places.push((line.clone(), book.moves(&line).to_vec()));
        }
        lines.push(after(&line, mv.parse().map_err(|_| "a bad move")?));
    }
    let lost = everywhere(&mut crew, &places, |thinker, (line, moves)| {
        losses(thinker, line, moves, nodes)
    })?;
    let mut all: Vec<(i32, usize, usize)> = lost
        .iter()
        .enumerate()
        .flat_map(|(at, lost)| lost.iter().enumerate().map(move |(i, &l)| (l, at, i)))
        .collect();
    all.sort_by_key(|&(lost, ..)| -lost);
    let sum: i64 = all.iter().map(|&(lost, ..)| i64::from(lost)).sum();
    // By the shares, as the machine would play them.
    let played: f64 = places
        .iter()
        .zip(&lost)
        .map(|((_, moves), lost)| {
            let shares = || moves.iter().map(|&(_, share)| f64::from(share));
            let sum: f64 = shares().zip(lost).map(|(x, &l)| x * f64::from(l)).sum();
            sum / shares().sum::<f64>()
        })
        .sum();
    let over = |most| all.iter().filter(|&&(lost, ..)| lost > most).count();
    println!(
        "{} positions, {} moves, {:.1} lost per move, {:.1} by the shares, {} over 15, {} over 30, \
         {} over 50",
        places.len(),
        all.len(),
        sum as f64 / all.len().max(1) as f64,
        played / places.len().max(1) as f64,
        over(15),
        over(30),
        over(50)
    );
    for &(lost, at, i) in all.iter().take(5) {
        let moves: Vec<String> = places[at].0.moves().iter().map(Move::to_string).collect();
        println!("{lost}: {} then {}", moves.join(" "), places[at].1[i].0);
    }
    Ok(())
}

fn main() -> Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str, usual: u64| -> Result<u64> {
        let prefix = format!("{name}=");
        let given = words.iter().find_map(|word| word.strip_prefix(&prefix));
        Ok(given.map_or(Ok(usual), str::parse)?)
    };
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["build", file, ..] => build(
            file,
            number("spots", 30_000)? as usize,
            number("nodes", 25_000)?,
            number("check", 600_000)?,
        ),
        ["check", file, ..] => check(file, number("nodes", 1_000_000)?),
        _ => Err("build FILE or check FILE, see the top of this example".into()),
    }
}
