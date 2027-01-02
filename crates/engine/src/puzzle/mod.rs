//! Puzzles: the side to move mates in a given number of moves.
//!
//! Each one comes with its whole solution: every reply, and wherever the machine may
//! bring the solver, every move that still mates in time. So whoever runs a puzzle
//! knows at once and without searching whether a move was right, what the machine
//! replies, and what to hint.
//!
//! - [`Forcer`] finds mates by trying everything.
//! - [`check`] goes through a solution with the rules alone.
//! - [`Puzzle::bundled`] are the puzzles that come with the engine, built and checked
//!   by `examples/puzzles.rs`.
//!
//! The idea and the way to build them come from `puzzle/` of Dịch Trận (d11c2b2).
//! None of its puzzles are here.
mod check;
mod force;
mod pack;
mod rate;
mod solution;

use std::{fmt, sync::OnceLock};

use tk_rules::Position;

pub use check::{check, Flaw};
pub use force::{Forcer, Tired};
pub use rate::{effort, rate};
pub use solution::{Solution, Stand, MOST_MOVES};

/// How hard a puzzle is for the engine, set once when it is chosen. Nobody has
/// measured it with people yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    fn letter(self) -> char {
        match self {
            Self::Easy => 'e',
            Self::Medium => 'm',
            Self::Hard => 'h',
        }
    }
}

/// Who found a puzzle. It may be both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source<'a> {
    /// This engine, in a game against itself.
    pub own: bool,
    /// The name it has in the Lichess open database. It leads to the solution there,
    /// so it is part of the answer.
    pub lichess: Option<&'a str>,
}

impl<'a> Source<'a> {
    pub const OWN: Self = Self {
        own: true,
        lichess: None,
    };

    fn parse(text: &'a str) -> Option<Self> {
        let (own, rest) = match text.strip_prefix("tk") {
            Some("") => return Some(Self::OWN),
            Some(rest) => (true, rest.strip_prefix('+')?),
            None => (false, text),
        };
        let name = rest
            .strip_prefix("lichess:")
            .filter(|name| !name.is_empty())?;
        Some(Self {
            own,
            lichess: Some(name),
        })
    }
}

impl fmt::Display for Source<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.own, self.lichess) {
            (true, Some(name)) => write!(f, "tk+lichess:{name}"),
            (false, Some(name)) => write!(f, "lichess:{name}"),
            (_, None) => f.write_str("tk"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Puzzle<'a> {
    /// The side to move mates in this many of its moves, and no faster.
    pub moves: u32,
    pub difficulty: Difficulty,
    pub source: Source<'a>,
    /// The position to start from, with the counters it had where it was found.
    pub fen: &'a str,
    solution: &'a str,
}

impl Puzzle<'static> {
    /// Those that come with the engine. Their solutions are not read before somebody
    /// asks for them.
    pub fn bundled() -> &'static [Self] {
        static PUZZLES: OnceLock<Vec<Puzzle<'static>>> = OnceLock::new();
        // A test reads them all, so none is lost by mistake.
        PUZZLES.get_or_init(|| {
            let text = include_str!("../../puzzles/puzzles.txt");
            Self::read(text).unwrap_or_default()
        })
    }
}

impl<'a> Puzzle<'a> {
    /// `None` when a line is malformed. Lines that start with `#` are comments.
    pub fn read(text: &'a str) -> Option<Vec<Self>> {
        let lines = text.lines().filter(|line| !line.starts_with('#'));
        lines.map(Self::parse).collect()
    }

    fn parse(line: &'a str) -> Option<Self> {
        let mut words = line.split('\t');
        let puzzle = Self {
            moves: words.next()?.parse().ok()?,
            difficulty: match words.next()? {
                "e" => Difficulty::Easy,
                "m" => Difficulty::Medium,
                "h" => Difficulty::Hard,
                _ => return None,
            },
            fen: words.next()?,
            source: Source::parse(words.next()?)?,
            solution: words.next()?,
        };
        let whole = words.next().is_none() && Position::from_fen(puzzle.fen).is_ok();
        whole.then_some(puzzle)
    }

    pub fn start(&self) -> Position {
        Position::from_fen(self.fen).expect("read before")
    }

    /// Names the puzzle by what is on the board, who is to move, the castling rights,
    /// and a square for en passant only if that capture is legal. The counters do not
    /// matter, nor does it tell where the puzzle is from. Once a puzzle is out, its
    /// position and its difficulty must stay as they are: people have points for it.
    pub fn id(&self) -> String {
        let legal = self.start().legal_en_passant();
        let passing = legal.map_or("-".into(), |square| square.to_string());
        let fields = self.fen.split(' ').take(3).chain([passing.as_str()]);
        // FNV-1a.
        let hash = fields.fold(0xcbf2_9ce4_8422_2325_u64, |hash, field| {
            field.bytes().chain(*b" ").fold(hash, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
        });
        format!("pz-{hash:016x}")
    }

    /// What must stay as it is once the puzzle is out, in one line: its name, its
    /// length, its difficulty, and the two counters, which its name leaves out.
    pub fn pledge(&self) -> String {
        let counters: Vec<&str> = self.fen.split(' ').skip(4).collect();
        let (moves, difficulty) = (self.moves, self.difficulty.letter());
        format!("{} {moves} {difficulty} {}", self.id(), counters.join(" "))
    }

    /// `None` when it is malformed, which [`Self::read`] does not notice.
    pub fn solution(&self) -> Option<Solution> {
        pack::read(self.solution)
    }
}

/// As [`Puzzle::read`] reads it.
impl fmt::Display for Puzzle<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (moves, source) = (self.moves, self.source);
        let difficulty = self.difficulty.letter();
        let (fen, solution) = (self.fen, self.solution);
        write!(f, "{moves}\t{difficulty}\t{fen}\t{source}\t{solution}")
    }
}

/// One line for a new puzzle.
pub fn line(
    start: &Position,
    solution: &Solution,
    difficulty: Difficulty,
    source: Source,
) -> String {
    let puzzle = Puzzle {
        moves: solution.moves(),
        difficulty,
        source,
        fen: &start.to_fen(),
        solution: &pack::write(solution),
    };
    puzzle.to_string()
}
