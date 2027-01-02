//! The solution of a puzzle: what the side that mates plays against every reply.
use std::collections::HashMap;

use tk_protocol::Move;
use tk_rules::Position;

use super::force::{Forcer, Tired};

/// The longest mate that is read, written or checked.
pub const MOST_MOVES: u32 = 9;

/// A move of the side that mates, and every reply with what may be played next.
/// Without replies it is mate.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Node {
    pub mv: Move,
    pub replies: Vec<(Move, Vec<usize>)>,
    /// Moves of the side that mates from here on, this one included.
    pub moves: u32,
}

/// Branches that are alike are kept once, so this is not quite a tree.
///
/// Where the machine has played its own replies so far, see [`Self::reply`], **all**
/// moves that still mate in time are there. After any other reply there is only one
/// of them, enough to prove the mate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Solution {
    pub(super) nodes: Vec<Node>,
    /// The first moves.
    pub(super) keys: Vec<usize>,
}

/// How an attempt stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// The solver is to move and can still mate within `moves` moves.
    Solve {
        moves: u32,
    },
    /// The machine is to move, see [`Solution::reply`].
    Reply,
    Solved,
    /// The solver's last move no longer mates in time, or not at all.
    Missed,
}

impl Solution {
    /// Solves `position` in `moves` moves, which must be the shortest. `None` when
    /// it takes more than `most` nodes to write down.
    pub fn of(
        forcer: &mut Forcer,
        position: &Position,
        moves: u32,
        most: usize,
    ) -> Result<Option<Self>, Tired> {
        let mut maker = Maker {
            forcer,
            most,
            seen: HashMap::new(),
            solution: Self::default(),
        };
        let keys = maker.answers(position, moves, true)?;
        Ok(keys.map(|keys| Self {
            keys,
            ..maker.solution
        }))
    }

    /// The moves of the longest line, all by the side that mates.
    pub fn moves(&self) -> u32 {
        self.longest(&self.keys)
    }

    fn longest(&self, answers: &[usize]) -> u32 {
        let moves = answers.iter().map(|&node| self.nodes[node].moves);
        moves.max().unwrap_or(0)
    }

    /// How things stand after `played`, which goes on from the start of the puzzle
    /// and holds the moves of both sides. `None` when they cannot come from this
    /// puzzle: something was played after the end, or the machine played another
    /// move than [`Self::reply`]. Then the record is at fault and not the solver.
    pub fn stand(&self, played: &[Move]) -> Option<Stand> {
        let mut answers = self.keys.as_slice();
        let mut played = played.iter();
        loop {
            let Some(mv) = played.next() else {
                let moves = self.longest(answers);
                return Some(Stand::Solve { moves });
            };
            let Some(node) = self.find(answers, *mv) else {
                return played.next().is_none().then_some(Stand::Missed);
            };
            if node.replies.is_empty() {
                return played.next().is_none().then_some(Stand::Solved);
            }
            let Some(reply) = played.next() else {
                return Some(Stand::Reply);
            };
            let (_, next) = self.chosen(node).filter(|(mv, _)| mv == reply)?;
            answers = next;
        }
    }

    /// The moves that still mate in time. Empty when the solver is not to move.
    /// This is the answer, so it may only be shown to somebody who asks for it.
    pub fn answers(&self, played: &[Move]) -> Vec<Move> {
        let answers = self.walk(played).unwrap_or_default();
        answers.iter().map(|&node| self.nodes[node].mv).collect()
    }

    /// What the machine plays: the reply that puts the mate off for longest, and of
    /// several the one that comes first as text. `None` when it is not to move.
    pub fn reply(&self, played: &[Move]) -> Option<Move> {
        let (last, before) = played.split_last()?;
        let node = self.find(self.walk(before)?, *last)?;
        self.chosen(node).map(|(mv, _)| *mv)
    }

    /// One way from the start to the mate against the replies of the machine, the
    /// moves of both sides.
    pub fn line(&self) -> Vec<Move> {
        let mut played = Vec::new();
        while let Some(&mv) = self.answers(&played).first() {
            played.push(mv);
            played.extend(self.reply(&played));
        }
        played
    }

    /// What the solver may play after `played`.
    fn walk(&self, played: &[Move]) -> Option<&[usize]> {
        let mut answers = self.keys.as_slice();
        for pair in played.chunks(2) {
            let [mv, reply] = pair else { return None };
            let node = self.find(answers, *mv)?;
            let (_, next) = self.chosen(node).filter(|(mv, _)| mv == reply)?;
            answers = next;
        }
        Some(answers)
    }

    fn find(&self, answers: &[usize], mv: Move) -> Option<&Node> {
        let mut nodes = answers.iter().map(|&node| &self.nodes[node]);
        nodes.find(|node| node.mv == mv)
    }

    fn chosen<'a>(&'a self, node: &'a Node) -> Option<&'a (Move, Vec<usize>)> {
        let replies = node.replies.iter();
        let longest = replies.filter(|(_, answers)| self.longest(answers) + 1 == node.moves);
        longest.min_by_key(|(mv, _)| mv.to_string())
    }
}

struct Maker<'a> {
    forcer: &'a mut Forcer,
    most: usize,
    seen: HashMap<Node, usize>,
    solution: Solution,
}

impl Maker<'_> {
    /// Mates in exactly `moves`. Every way to do it when `all`, otherwise the first.
    fn answers(
        &mut self,
        position: &Position,
        moves: u32,
        all: bool,
    ) -> Result<Option<Vec<usize>>, Tired> {
        let mut keys = self.forcer.keys(position, moves)?;
        if !all {
            keys.truncate(1);
        }
        let mut answers = Vec::new();
        for mv in keys {
            let mut after = position.clone();
            let _ = after.make(mv);
            let mut lengths = Vec::new();
            for &reply in &after.legal_moves() {
                let mut next = after.clone();
                let _ = next.make(reply);
                let left = self.forcer.shortest(&next, moves - 1)?;
                let left = left.expect("a key mates in time after every reply");
                lengths.push((reply, next, left));
            }
            // As `Solution::chosen` will find it.
            let longest = lengths.iter().filter(|(_, _, left)| *left == moves - 1);
            let chosen = longest
                .map(|(reply, _, _)| *reply)
                .min_by_key(Move::to_string);
            let mut replies = Vec::new();
            for (reply, next, left) in lengths {
                let all = all && chosen == Some(reply);
                let Some(answers) = self.answers(&next, left, all)? else {
                    return Ok(None);
                };
                replies.push((reply, answers));
            }
            let node = Node {
                mv,
                replies,
                moves: 0,
            };
            let Some(node) = self.keep(node) else {
                return Ok(None);
            };
            answers.push(node);
        }
        Ok(Some(answers))
    }

    /// `None` when there are too many.
    fn keep(&mut self, node: Node) -> Option<usize> {
        let node = self.solution.measured(node);
        let next = self.solution.nodes.len();
        let index = *self.seen.entry(node.clone()).or_insert(next);
        if index == next {
            self.solution.nodes.push(node);
        }
        (self.solution.nodes.len() <= self.most).then_some(index)
    }
}

impl Solution {
    /// With its number of moves, once all that follows has one.
    pub(super) fn measured(&self, node: Node) -> Node {
        let after = node.replies.iter().map(|(_, next)| self.longest(next));
        let moves = 1 + after.max().unwrap_or(0);
        Node { moves, ..node }
    }
}
