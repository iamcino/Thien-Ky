//! Finds forced mates by trying everything: every move of the side that mates and
//! every reply. No evaluation and no pruning by scores, so "no" means no.
//!
//! The way to search comes from `puzzle/force.rs` of Dịch Trận (d11c2b2), written
//! anew for chess: having no move left is a win only in check.
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hash, Hasher},
};

use tk_protocol::Move;
use tk_rules::{Position, RepetitionKey};

/// Out of budget. Says nothing about the position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tired;

/// A position, compared in full and hashed by its key. Two positions with the same
/// key are never taken for each other, so what has been ruled out stays ruled out.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Spot(RepetitionKey, u64);

impl Spot {
    fn of(position: &Position) -> Self {
        Self(position.repetition_key(), position.key())
    }
}

impl Hash for Spot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.1);
    }
}

/// The keys are random already.
#[derive(Default)]
struct AsItIs(u64);

impl Hasher for AsItIs {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only keys are hashed");
    }
    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }
}

type Memory<T> = HashMap<Spot, T, BuildHasherDefault<AsItIs>>;

#[derive(Clone, Copy, Default)]
struct Known {
    /// Mates within this many moves. 0 when not known.
    mates: u32,
    /// Does not mate within this many moves.
    fails: u32,
}

/// Remembers what it has seen, so ask the same one about positions of one game.
pub struct Forcer {
    left: u64,
    known: Memory<Known>,
    /// The reply that saved the other side here before.
    saves: Memory<Move>,
}

impl Forcer {
    /// `nodes` bounds all questions together, and so the memory it takes.
    pub fn new(nodes: u64) -> Self {
        Self {
            left: nodes,
            known: Memory::default(),
            saves: Memory::default(),
        }
    }

    /// In how many of its own moves the side to move mates whatever the other side
    /// does, if that is possible in `limit` or fewer.
    pub fn shortest(&mut self, position: &Position, limit: u32) -> Result<Option<u32>, Tired> {
        let mut position = position.clone();
        for moves in 1..=limit {
            if self.mates(&mut position, moves)? {
                return Ok(Some(moves));
            }
        }
        Ok(None)
    }

    /// Every move that still mates within `limit` moves, this one included, in the
    /// order of [`Position::legal_moves`].
    pub fn keys(&mut self, position: &Position, limit: u32) -> Result<Vec<Move>, Tired> {
        let mut position = position.clone();
        let mut keys = Vec::new();
        for &mv in &position.legal_moves() {
            if limit > 0 && self.leads_to_mate(&mut position, mv, limit)? {
                keys.push(mv);
            }
        }
        Ok(keys)
    }

    fn leads_to_mate(
        &mut self,
        position: &mut Position,
        mv: Move,
        moves: u32,
    ) -> Result<bool, Tired> {
        let undo = position.make(mv);
        let lost = self.lost(position, moves - 1);
        position.unmake(undo);
        lost
    }

    fn mates(&mut self, position: &mut Position, moves: u32) -> Result<bool, Tired> {
        self.left = self.left.checked_sub(1).ok_or(Tired)?;
        if moves == 1 {
            // Not worth remembering, and no order is worth its time.
            for &mv in &position.legal_moves() {
                if self.leads_to_mate(position, mv, 1)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let spot = Spot::of(position);
        let known = self.known.get(&spot).copied().unwrap_or_default();
        if known.mates != 0 && known.mates <= moves {
            return Ok(true);
        }
        if known.fails >= moves {
            return Ok(false);
        }
        for mv in by_force(position) {
            if self.leads_to_mate(position, mv, moves)? {
                self.known.entry(spot).or_default().mates = moves;
                return Ok(true);
            }
        }
        self.known.entry(spot).or_default().fails = moves;
        Ok(false)
    }

    /// The other side is to move: is it mated within `moves` more moves against it,
    /// whatever it plays?
    fn lost(&mut self, position: &mut Position, moves: u32) -> Result<bool, Tired> {
        if moves == 0 {
            return Ok(position.is_checkmate());
        }
        let replies = position.legal_moves();
        if replies.is_empty() {
            return Ok(position.in_check());
        }
        let spot = Spot::of(position);
        let first = self.saves.get(&spot).copied();
        let others = replies.iter().copied().filter(|&mv| Some(mv) != first);
        for reply in first.into_iter().chain(others) {
            let undo = position.make(reply);
            let mated = self.mates(position, moves);
            position.unmake(undo);
            if !mated? {
                // At the last move there are too many to remember them all.
                if moves > 1 {
                    self.saves.insert(spot, reply);
                }
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Checks first, then captures, then the rest.
fn by_force(position: &mut Position) -> Vec<Move> {
    let mut moves = position.legal_moves().to_vec();
    moves.sort_by_cached_key(|&mv| {
        let takes = position.piece_at(mv.to).is_some();
        let undo = position.make(mv);
        let checks = position.in_check();
        position.unmake(undo);
        (!checks, !takes)
    });
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solve(fen: &str, limit: u32) -> (Option<u32>, Vec<String>) {
        let position = Position::from_fen(fen).unwrap();
        let mut forcer = Forcer::new(5_000_000);
        let moves = forcer.shortest(&position, limit).unwrap();
        let keys = moves.map_or(vec![], |moves| forcer.keys(&position, moves).unwrap());
        (moves, keys.iter().map(ToString::to_string).collect())
    }

    /// Without memory, order or budget.
    fn simply(position: &mut Position, moves: u32) -> bool {
        moves > 0
            && position.legal_moves().iter().any(|&mv| {
                let undo = position.make(mv);
                let replies = position.legal_moves();
                let mated = if replies.is_empty() {
                    position.in_check()
                } else {
                    replies.iter().all(|&reply| {
                        let undo = position.make(reply);
                        let mated = simply(position, moves - 1);
                        position.unmake(undo);
                        mated
                    })
                };
                position.unmake(undo);
                mated
            })
    }

    #[test]
    fn finds_the_shortest_mate_and_all_its_first_moves() {
        // Either rook cuts off the king and the other mates, along a rank or a file.
        assert_eq!(solve("7k/8/8/8/8/8/R7/1R5K w - - 0 1", 1).0, None);
        let (moves, keys) = solve("7k/8/8/8/8/8/R7/1R5K w - - 0 1", 3);
        let all = ["b1g1", "b1b7", "a2a7"].map(String::from);
        assert_eq!((moves, keys), (Some(2), all.to_vec()));
        let black = solve("6k1/8/8/8/8/8/r4PPP/6K1 b - - 0 1", 3);
        assert_eq!(black, (Some(1), vec!["a2a1".into()]));
    }

    #[test]
    fn stalemate_is_no_mate_and_an_underpromotion_may_be_one() {
        let (moves, keys) = solve("8/5P1k/5K2/8/8/8/8/8 w - - 0 1", 3);
        assert_eq!((moves, keys), (Some(2), vec!["f7f8r".into()]));
    }

    #[test]
    fn agrees_with_a_solver_that_does_nothing_clever() {
        for fen in [
            "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            "6k1/5ppp/8/8/8/8/8/R3K3 w Q - 0 1",
            "8/8/8/8/8/5k2/7q/5K2 b - - 0 1",
            "3r2k1/5ppp/8/8/8/1Q6/5PPP/3R2K1 w - - 0 1",
            "7k/5Q2/8/6K1/8/8/8/8 b - - 0 1",
        ] {
            let mut position = Position::from_fen(fen).unwrap();
            let clever = Forcer::new(u64::MAX).shortest(&position, 2).unwrap();
            let simple = (1..=2).find(|&moves| simply(&mut position, moves));
            assert_eq!(clever, simple, "{fen}");
        }
    }

    #[test]
    fn says_when_it_gives_up() {
        let position = Position::start();
        assert_eq!(Forcer::new(50).shortest(&position, 3), Err(Tired));
    }
}
