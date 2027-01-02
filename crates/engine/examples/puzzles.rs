//! Finds, chooses and checks the puzzles that come with the engine.
//!
//! ```sh
//! cargo run --release -p tk-engine --example puzzles -- mine games=20000 [seed=1] > found.txt
//! cargo run --release -p tk-engine --example puzzles -- lichess most=2000 < puzzles.csv > found.txt
//! cargo run --release -p tk-engine --example puzzles -- pick 100,100,100 found.txt ... > puzzles.txt
//! cargo run --release -p tk-engine --example puzzles -- check puzzles.txt
//! cargo run --release -p tk-engine --example puzzles -- names puzzles.txt > released.txt
//! ```
//! Every limit counts nodes and nothing is left to chance but the seeds, so the same
//! command gives the same puzzles on every computer, however many cores it has.
//!
//! - `mine` lets the engine play against itself and prints the mates that come up.
//! - `lichess` reads rows of the Lichess open database, unpacked, and tries the best
//!   liked ones of each length. Only positions are taken from there; this program
//!   solves them itself.
//! - `pick` measures how hard each one is and takes so many easy, medium and hard
//!   ones, no two of them alike. A puzzle found in two places is one puzzle with two
//!   sources.
//! - `check` proves a file again from nothing: that every line mates, that there is
//!   no faster mate, and that no move that mates in time is left out. It says nothing
//!   about the difficulty, which stays as it is once a puzzle is out.
//! - `names` prints what must stay as it is once a puzzle is out, for `released.txt`.
use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fs,
    io::{self, Read},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    thread,
};

use tk_engine::{
    mate_distance,
    puzzle::{check, effort, line, rate, Difficulty, Forcer, Puzzle, Solution, Source, Tired},
    Finish, Limits, Line, Options, Searcher, STACK,
};
use tk_protocol::{Move, Side};
use tk_rules::{Kind, Position};
use tk_search_api::StopToken;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Moves of a puzzle, at least and at most.
const SHORT: u32 = 2;
const LONG: u32 = 5;
/// Plies by chance at the start of a game.
const OPENING: usize = 8;
const PLIES: usize = 200;
/// Nodes for a move in a game.
const PLAY: u64 = 3_000;
/// Nodes to look for a mate where the side to move stands well.
const LOOK: u64 = 40_000;
const WELL: i32 = 250;
/// Nodes to prove one.
const PROVE: u64 = 20_000_000;
/// The largest solution worth keeping, in branches and as text. Larger ones have
/// many ways to win and make the page slower to load.
const BRANCHES: usize = 400;
const TEXT: usize = 1_500;
/// The side that mates may not be further ahead than this, in pawns, or winning is
/// no puzzle.
const AHEAD: i32 = 3;
/// Nodes to order puzzles by effort.
const EFFORT: u64 = 2_000_000;

fn main() -> Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str, usual: u64| -> Result<u64> {
        let prefix = format!("{name}=");
        let given = words.iter().find_map(|word| word.strip_prefix(&prefix));
        Ok(given.map_or(Ok(usual), str::parse)?)
    };
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["mine", ..] => mine(number("seed", 1)?, number("games", 1_000)? as usize),
        ["lichess", ..] => return lichess(number("most", 1_000)? as usize),
        ["pick", numbers, ref files @ ..] => return pick(numbers, files),
        ["check", file] => return check_file(file),
        ["names", file] => {
            let text = fs::read_to_string(file)?;
            for puzzle in Puzzle::read(&text).ok_or("a malformed line")? {
                println!("{}", puzzle.pledge());
            }
        }
        _ => {
            return Err(
                "mine | lichess | pick EASY,MEDIUM,HARD FILE ... | check FILE | names FILE".into(),
            )
        }
    }
    Ok(())
}

/// Does `job` for every number below `count` on all cores and returns what it gives,
/// in order.
fn each<T: Send>(count: usize, job: impl Fn(usize) -> Option<T> + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(BTreeMap::new());
    thread::scope(|scope| {
        for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
            let work = || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    return;
                }
                if let Some(given) = job(i) {
                    done.lock().expect("no job panics").insert(i, given);
                }
            };
            let thread = thread::Builder::new().stack_size(STACK);
            thread.spawn_scoped(scope, work).expect("a thread");
        }
    });
    let done = done.into_inner().expect("no job panics");
    done.into_values().collect()
}

fn mine(first: u64, games: usize) {
    let found = each(games, |i| {
        let puzzles = candidates(first + i as u64).into_iter();
        // The longest of a game, as most of its mates are the ends of that one.
        let puzzles = puzzles.filter_map(|start| puzzle(&start, LONG, Source::OWN));
        puzzles
            .rev()
            .max_by_key(|(moves, _)| *moves)
            .map(|(_, line)| line)
    });
    for line in &found {
        println!("{line}");
    }
    eprintln!("{} of {games} games gave one", found.len());
}

/// Positions of one game in which the side to move seems to mate.
fn candidates(seed: u64) -> Vec<Position> {
    let mut random = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut searcher = Searcher::new(16 << 20);
    let mut game = Line::new(Position::start());
    let mut found = Vec::new();
    for ply in 0..PLIES {
        let position = game.position().clone();
        let moves = position.legal_moves();
        if moves.is_empty() || position.halfmove_clock() >= 100 {
            break;
        }
        let mv = if ply < OPENING {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            moves[(random % moves.len() as u64) as usize]
        } else {
            let (mv, value) = look(&mut searcher, &game, PLAY);
            if value >= WELL && worth_a_look(&position) {
                // Without the game before it, as the puzzle will be.
                let alone = Line::new(position);
                let (_, value) = look(&mut searcher, &alone, LOOK);
                let plies = mate_distance(value).filter(|_| value > 0);
                if plies.is_some_and(|plies| plies.div_ceil(2) <= LONG + 1) {
                    found.push(alone.position().clone());
                }
            }
            mv
        };
        game.play(mv).expect("a legal move");
    }
    found
}

fn look(searcher: &mut Searcher, line: &Line, nodes: u64) -> (Move, i32) {
    let limits = Limits {
        nodes,
        ..Limits::default()
    };
    let stop = StopToken::default();
    match searcher.search(line, None, limits, Options::default(), &stop, |_| {}) {
        Finish::Best { mv, report, .. } => (mv, report.value),
        Finish::NoMove => unreachable!("there are moves"),
    }
}

fn other(side: Side) -> Side {
    match side {
        Side::White => Side::Black,
        Side::Black => Side::White,
    }
}

fn worth_a_look(position: &Position) -> bool {
    let (us, them) = (position.side_to_move(), other(position.side_to_move()));
    let count = |side, kind| position.pieces(side, kind).count_ones() as i32;
    let pieces = [
        (Kind::Knight, 3),
        (Kind::Bishop, 3),
        (Kind::Rook, 5),
        (Kind::Queen, 9),
    ];
    let worth = |side| -> i32 {
        pieces
            .iter()
            .map(|&(kind, worth)| worth * count(side, kind))
            .sum()
    };
    let ahead = worth(us) + count(us, Kind::Pawn) - worth(them) - count(them, Kind::Pawn);
    // Nobody can see from a position that the last move allows en passant.
    ahead <= AHEAD && worth(them) > 0 && position.legal_en_passant().is_none()
}

/// The solution, if this is a puzzle: a mate of the right length with one first move.
fn solve(start: &Position, limit: u32) -> std::result::Result<Option<Solution>, Tired> {
    let mut forcer = Forcer::new(PROVE);
    let Some(moves) = forcer
        .shortest(start, limit)?
        .filter(|&moves| moves >= SHORT)
    else {
        return Ok(None);
    };
    // Fifty moves without a capture or a pawn move must be out of reach.
    let plies = u32::from(start.halfmove_clock()) + 2 * moves - 1;
    if plies >= 100 || forcer.keys(start, moves)?.len() != 1 {
        return Ok(None);
    }
    Solution::of(&mut forcer, start, moves, BRANCHES)
}

/// The same as a line, with its length in moves.
fn puzzle(start: &Position, limit: u32, source: Source) -> Option<(u32, String)> {
    let solution = solve(start, limit).ok()??;
    let moves = solution.moves();
    let line = line(start, &solution, rate(start, &solution), source);
    (line.len() <= TEXT).then_some((moves, line))
}

/// A row: the name of the puzzle, the position before the last move of the other
/// side, the moves beginning with that one, its rating and how sure that is, how
/// people like it, how often it was played, and its themes.
struct Row<'a> {
    name: &'a str,
    start: Position,
    moves: u32,
    liked: i32,
    played: u32,
}

impl<'a> Row<'a> {
    /// `None` also for the head of the file and for what is no mate.
    fn parse(text: &'a str) -> Option<Self> {
        let fields: Vec<&str> = text.split(',').collect();
        let [name, fen, moves, _, _, liked, played, themes, ..] = fields[..] else {
            return None;
        };
        let length = |theme: &str| theme.strip_prefix("mateIn")?.parse().ok();
        let mut start = Position::from_fen(fen).ok()?;
        let _ = start.play(moves.split(' ').next()?.parse().ok()?).ok()?;
        Some(Self {
            name,
            start,
            moves: themes.split(' ').find_map(length)?,
            liked: liked.parse().ok()?,
            played: played.parse().ok()?,
        })
    }
}

fn lichess(most: usize) -> Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let mut rows: Vec<Row> = text.lines().filter_map(Row::parse).collect();
    rows.retain(|row| worth_a_look(&row.start));
    rows.sort_by_key(|row| (std::cmp::Reverse((row.liked, row.played)), row.name));
    for moves in SHORT..=LONG {
        let chosen = rows.iter().filter(|row| row.moves == moves);
        let chosen: Vec<&Row> = chosen.take(most).collect();
        let found = each(chosen.len(), |i| {
            let source = Source {
                own: false,
                lichess: Some(chosen[i].name),
            };
            puzzle(&chosen[i].start, moves, source).map(|(_, line)| line)
        });
        for line in &found {
            println!("{line}");
        }
        eprintln!("mate in {moves}: {} of {} rows", found.len(), chosen.len());
    }
    Ok(())
}

/// What makes two puzzles look alike: the same piece makes the same first move
/// against a king on the same square. Seen by the side that mates, left and right
/// are the same.
fn likeness(puzzle: &Puzzle) -> (u32, Option<Kind>, [u8; 3]) {
    let start = puzzle.start();
    let side = start.side_to_move();
    let key = puzzle.solution().expect("a good line").answers(&[])[0];
    let mut squares = [key.from, key.to, start.king(other(side))].map(|square| square.index());
    if side == Side::Black {
        squares = squares.map(|square| square ^ 56);
    }
    let mirrored = squares.map(|square| square ^ 7);
    let kind = start.piece_at(key.from).map(|piece| piece.kind);
    (puzzle.moves, kind, squares.min(mirrored))
}

fn pick(numbers: &str, files: &[&str]) -> Result<()> {
    let wanted = numbers
        .split(',')
        .map(str::parse)
        .collect::<std::result::Result<Vec<usize>, _>>()?;
    let texts = files.iter().map(fs::read_to_string);
    let texts = texts.collect::<io::Result<Vec<_>>>()?;
    let mut by_id: BTreeMap<String, Puzzle> = BTreeMap::new();
    for text in &texts {
        for puzzle in Puzzle::read(text).ok_or("a malformed line")? {
            let known = by_id.entry(puzzle.id()).or_insert_with(|| puzzle.clone());
            known.source.own |= puzzle.source.own;
            known.source.lichess = known.source.lichess.or(puzzle.source.lichess);
        }
    }
    let puzzles: Vec<Puzzle> = by_id.into_values().collect();
    // Measured here, so that files found before the levels changed are still good.
    let measured = each(puzzles.len(), |i| {
        let (start, solution) = (puzzles[i].start(), puzzles[i].solution()?);
        let nodes = effort(&start, &solution, EFFORT).unwrap_or(EFFORT);
        Some((nodes, rate(&start, &solution)))
    });
    if measured.len() != puzzles.len() {
        return Err("a malformed solution".into());
    }
    let mut puzzles: Vec<(u64, Puzzle)> = measured
        .into_iter()
        .zip(puzzles)
        .map(|((nodes, difficulty), mut puzzle)| {
            puzzle.difficulty = difficulty;
            (nodes, puzzle)
        })
        .collect();
    // Of two that are alike the harder one stays, and the longest come first.
    puzzles.sort_by_key(|(nodes, puzzle)| (u32::MAX - puzzle.moves, u64::MAX - nodes, puzzle.id()));
    let mut seen = HashSet::new();
    puzzles.retain(|(_, puzzle)| seen.insert(likeness(puzzle)));
    eprintln!("{} are not alike", puzzles.len());
    let levels = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];
    for (difficulty, wanted) in levels.into_iter().zip(wanted) {
        // By turns from each length and each source, so that none is missing.
        let mut groups: BTreeMap<(u32, bool), Vec<&(u64, Puzzle)>> = BTreeMap::new();
        for puzzle in puzzles
            .iter()
            .filter(|(_, puzzle)| puzzle.difficulty == difficulty)
        {
            let group = (puzzle.1.moves, puzzle.1.source.own);
            groups.entry(group).or_default().push(puzzle);
        }
        let mut chosen = Vec::new();
        while chosen.len() < wanted && groups.values().any(|left| !left.is_empty()) {
            for left in groups.values_mut().rev() {
                if chosen.len() < wanted && !left.is_empty() {
                    chosen.push(left.remove(0));
                }
            }
        }
        chosen.sort_by_key(|(nodes, puzzle)| (*nodes, puzzle.id()));
        for (_, puzzle) in &chosen {
            println!("{puzzle}");
        }
        eprintln!("{difficulty:?}: {} of {wanted}", chosen.len());
    }
    Ok(())
}

fn check_file(file: &str) -> Result<()> {
    let text = fs::read_to_string(file)?;
    let puzzles = Puzzle::read(&text).ok_or("a malformed line")?;
    let flaws = each(puzzles.len(), |i| {
        let puzzle = &puzzles[i];
        let wrong = flaw(puzzle).err()?;
        Some(format!("{} {}: {wrong}", puzzle.id(), puzzle.fen))
    });
    for flaw in &flaws {
        println!("{flaw}");
    }
    let ids: HashSet<String> = puzzles.iter().map(Puzzle::id).collect();
    if !flaws.is_empty() || ids.len() != puzzles.len() {
        return Err(format!("{} wrong, {} different", flaws.len(), ids.len()).into());
    }
    let mut counts: BTreeMap<_, usize> = BTreeMap::new();
    for puzzle in &puzzles {
        *counts.entry((puzzle.difficulty, puzzle.moves)).or_default() += 1;
    }
    println!("{} puzzles, all proved: {counts:?}", puzzles.len());
    Ok(())
}

fn flaw(puzzle: &Puzzle) -> std::result::Result<(), String> {
    let start = puzzle.start();
    let solution = puzzle.solution().ok_or("malformed")?;
    check(&start, &solution, puzzle.moves).map_err(|flaw| flaw.to_string())?;
    // The same again from nothing says that it is the shortest mate, and that no
    // move that mates in time is missing.
    let again = solve(&start, puzzle.moves).map_err(|Tired| "too hard to prove")?;
    let again = again.ok_or("a faster mate, or not just one first move")?;
    let again = line(&start, &again, puzzle.difficulty, puzzle.source);
    if again != puzzle.to_string() {
        return Err("another solution".into());
    }
    Ok(())
}
