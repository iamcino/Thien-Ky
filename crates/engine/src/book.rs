//! The engine's own opening book: for positions early in a game, moves that lead
//! the other side to where it errs easily while the machine stays sound.
//!
//! `examples/book.rs` builds it from searches of this engine and nothing else. No
//! game, book or other engine went into it. Every move has a share and the machine
//! draws by these shares, so games do not open alike.
//!
//! The book is a text that people can read and compare: a tree of moves from the
//! start of the game, one move to a line.
//!
//! ```text
//! 0 e2e4 60
//! 1 e7e5
//! 2 g1f3 100
//! 1 c7c5 35
//! ```
//!
//! First the number of plies before the move, then the move, then its share when
//! the machine may play it. Without a share it is only a move the other side may
//! play. A line goes on from the nearest line above it that is one ply earlier.
//!
//! The idea and the way to build it come from `plan.rs` of Dịch Trận (d11c2b2).
//! There the book is kept by the keys of positions; this one holds moves, so it
//! stays right when the keys of `tk-rules` change.
use std::sync::OnceLock;

use tk_protocol::Move;
use tk_rules::Position;

use crate::Line;

/// Moves with their shares.
type Choices = Vec<(Move, u8)>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    /// By key and number of plies, ascending.
    spots: Vec<((u64, usize), Choices)>,
}

impl Book {
    /// The book that comes with the engine.
    pub fn bundled() -> &'static Self {
        static BOOK: OnceLock<Book> = OnceLock::new();
        // A test reads it, so it is never empty by mistake.
        BOOK.get_or_init(|| Self::read(include_str!("../book/book.txt")).unwrap_or_default())
    }

    /// `None` when a line is malformed or holds an illegal move.
    pub fn read(text: &str) -> Option<Self> {
        let mut spots = Vec::new();
        // The position before each ply of the line read last.
        let mut before = vec![Position::start()];
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let mut words = line.split(' ');
            let ply: usize = words.next()?.parse().ok()?;
            let mv: Move = words.next()?.parse().ok()?;
            let share = words.next().map(|share| share.parse().ok());
            if words.next().is_some() {
                return None;
            }
            before.truncate(ply.checked_add(1)?);
            let mut position = before.get(ply)?.clone();
            if let Some(share) = share {
                spots.push(((position.key(), ply), vec![(mv, share?)]));
            }
            let _ = position.play(mv).ok()?;
            before.push(position);
        }
        // Keeps the order of the text among the moves of one position.
        spots.sort_by_key(|spot| spot.0);
        spots.dedup_by(|later, spot| {
            let same = later.0 == spot.0;
            if same {
                spot.1.append(&mut later.1);
            }
            same
        });
        Some(Self { spots })
    }

    /// The number of positions it has a move for.
    pub fn len(&self) -> usize {
        self.spots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spots.is_empty()
    }

    /// The moves for the side to move with their shares, none when the position is
    /// not in the book. Only for games from the usual start.
    ///
    /// A position counts only as many plies into the game as the book has it, so
    /// the machine cannot go round in circles by the book.
    pub fn moves(&self, line: &Line) -> &[(Move, u8)] {
        let spot = (line.position().key(), line.moves().len());
        let found = self.spots.binary_search_by_key(&spot, |spot| spot.0);
        match found {
            Ok(index) if *line.start() == Position::start() => &self.spots[index].1,
            _ => &[],
        }
    }

    /// Draws a move by the shares with the random number `luck`, among `only` when
    /// it is given.
    pub(crate) fn pick(&self, line: &Line, only: Option<&[Move]>, luck: u64) -> Option<Move> {
        let may =
            |mv: &Move| only.is_none_or(|only| only.contains(mv)) && line.position().is_legal(*mv);
        let moves = || self.moves(line).iter().filter(|(mv, _)| may(mv));
        let total: u64 = moves().map(|(_, share)| u64::from(*share)).sum();
        let mut left = luck.checked_rem(total)?;
        for &(mv, share) in moves() {
            match left.checked_sub(u64::from(share)) {
                Some(less) => left = less,
                None => return Some(mv),
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(moves: &str) -> Line {
        let mut line = Line::new(Position::start());
        for mv in moves.split_whitespace() {
            line.play(mv.parse().unwrap()).unwrap();
        }
        line
    }

    const SMALL: &str = "# A comment.\n0 e2e4 60\n1 e7e5 100\n2 g1f3 30\n2 f1c4 10\n\
                         0 d2d4 20\n0 g1f3\n1 g8f6 9\n";

    #[test]
    fn reads_a_tree_of_moves() {
        let book = Book::read(SMALL).unwrap();
        let shares = |moves: &str| {
            let moves = book.moves(&line(moves)).iter();
            moves.map(|(mv, n)| format!("{mv} {n}")).collect::<Vec<_>>()
        };
        assert_eq!(book.len(), 4);
        assert_eq!(shares(""), ["e2e4 60", "d2d4 20"]);
        assert_eq!(shares("e2e4"), ["e7e5 100"]);
        assert_eq!(shares("e2e4 e7e5"), ["g1f3 30", "f1c4 10"]);
        assert_eq!(shares("g1f3"), ["g8f6 9"]);
        assert!(shares("d2d4").is_empty());
        // The start once more, four plies later.
        assert!(shares("g1f3 g8f6 f3g1 f6g8").is_empty());
    }

    #[test]
    fn refuses_what_is_no_book() {
        for text in [
            "0 e2e5 60",
            "0 e2e4 300",
            "0 e2e4 1 1",
            "1 e7e5",
            "0 e2e4\n2 g1f3",
            "0",
            "x",
            "0 e2e4 x",
            "18446744073709551615 e2e4",
        ] {
            assert_eq!(Book::read(text), None, "{text}");
        }
        assert!(Book::read("").unwrap().is_empty());
    }

    #[test]
    fn draws_by_the_shares() {
        let book = Book::read(SMALL).unwrap();
        let start = line("");
        let (king, queen): (Move, Move) = ("e2e4".parse().unwrap(), "d2d4".parse().unwrap());
        let drawn = |only: Option<&[Move]>| {
            let all: Vec<_> = (0..80).map(|luck| book.pick(&start, only, luck)).collect();
            let count = |mv| all.iter().filter(|drawn| **drawn == Some(mv)).count();
            (count(king), count(queen))
        };
        assert_eq!(drawn(None), (60, 20));
        assert_eq!(drawn(Some(&[queen])), (0, 80));
        assert_eq!(drawn(Some(&[])), (0, 0));
        assert_eq!(book.pick(&line("d2d4"), None, 1), None);
    }

    #[test]
    fn only_from_the_usual_start() {
        let book = Book::read(SMALL).unwrap();
        // The same board and key, but another move counter.
        let other = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 4 9";
        let line = Line::new(Position::from_fen(other).unwrap());
        assert_eq!(line.position().key(), Position::start().key());
        assert!(book.moves(&line).is_empty());
    }
}
