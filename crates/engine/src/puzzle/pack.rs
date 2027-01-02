//! How puzzles are written down: a text that people can read and compare.
//!
//! ```text
//! 2  e  6k1/5ppp/8/8/8/8/8/R3K3 w - - 3 31  tk  a1a8(...)
//! ```
//!
//! One puzzle to a line, with a tab between: moves to mate, `e`, `m` or `h` for how
//! hard it is, the position as a FEN, where it comes from, and the solution. It comes
//! from `tk` when this engine found it, from `lichess:` and its name there, or from
//! `tk+lichess:`.
//!
//! In the solution a move is followed by all replies in brackets, each with a colon
//! and what to play then: `d1d8(e8d8:b1b8,e8f7:a1a7/c4d5)`. A slash stands between
//! moves that are equally good. A branch that was there before is only `=` and its
//! number: branches with brackets count from 0 in the order in which they end.
use std::{collections::HashMap, fmt::Write};

use tk_protocol::Move;

use super::solution::{Node, Solution, MOST_MOVES};

pub(super) fn write(solution: &Solution) -> String {
    let mut text = String::new();
    let mut numbers = HashMap::new();
    write_answers(solution, &solution.keys, &mut text, &mut numbers);
    text
}

fn write_answers(
    solution: &Solution,
    answers: &[usize],
    text: &mut String,
    numbers: &mut HashMap<usize, usize>,
) {
    for (i, &index) in answers.iter().enumerate() {
        if i > 0 {
            text.push('/');
        }
        if let Some(number) = numbers.get(&index) {
            let _ = write!(text, "={number}");
            continue;
        }
        let node = &solution.nodes[index];
        let _ = write!(text, "{}", node.mv);
        if node.replies.is_empty() {
            continue;
        }
        for (i, (reply, next)) in node.replies.iter().enumerate() {
            text.push(if i == 0 { '(' } else { ',' });
            let _ = write!(text, "{reply}:");
            write_answers(solution, next, text, numbers);
        }
        text.push(')');
        numbers.insert(index, numbers.len());
    }
}

/// `None` when the text is malformed. Whether it is right, [`super::check`] tells.
pub(super) fn read(text: &str) -> Option<Solution> {
    let mut reader = Reader {
        rest: text,
        solution: Solution::default(),
        numbers: Vec::new(),
    };
    let keys = reader.answers(MOST_MOVES)?;
    let whole = reader.rest.is_empty();
    whole.then_some(Solution {
        keys,
        ..reader.solution
    })
}

struct Reader<'a> {
    rest: &'a str,
    solution: Solution,
    numbers: Vec<usize>,
}

impl Reader<'_> {
    fn eat(&mut self, sign: char) -> bool {
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn word(&mut self) -> &str {
        let end = self.rest.find(|c: char| !c.is_ascii_alphanumeric());
        let (word, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        self.rest = rest;
        word
    }

    fn mv(&mut self) -> Option<Move> {
        self.word().parse().ok()
    }

    fn answers(&mut self, moves: u32) -> Option<Vec<usize>> {
        let mut answers = Vec::new();
        loop {
            let node = self.node(moves)?;
            let fits = self.solution.nodes[node].moves <= moves;
            answers.push(fits.then_some(node)?);
            if !self.eat('/') {
                return Some(answers);
            }
        }
    }

    fn node(&mut self, moves: u32) -> Option<usize> {
        if self.eat('=') {
            let number: usize = self.word().parse().ok()?;
            return self.numbers.get(number).copied();
        }
        let mut node = Node {
            mv: self.mv()?,
            replies: Vec::new(),
            moves: 0,
        };
        if self.eat('(') {
            loop {
                let reply = self.mv()?;
                let next = self.eat(':').then(|| self.answers(moves.checked_sub(1)?))?;
                node.replies.push((reply, next?));
                if !self.eat(',') {
                    break;
                }
            }
            self.eat(')').then_some(())?;
            self.numbers.push(self.solution.nodes.len());
        }
        let node = self.solution.measured(node);
        self.solution.nodes.push(node);
        Some(self.solution.nodes.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_that_repeats_is_written_once() {
        let long = "a1a2(b1b2:c1c2(d1d2:e1e2),b1b3:c1c2(d1d2:e1e2),b1b4:c1c3/c1c4)";
        let short = "a1a2(b1b2:c1c2(d1d2:e1e2),b1b3:=0,b1b4:c1c3/c1c4)";
        let solution = read(short).unwrap();
        assert_eq!(solution.moves(), 3);
        assert_eq!(write(&solution), short);
        // Read at full length, the branches are kept twice and written so.
        assert_eq!(write(&read(long).unwrap()), long);
    }

    #[test]
    fn nonsense_is_turned_away() {
        let deep = "a1a2(b1b2:".repeat(50_000);
        for text in [
            "",
            "a1",
            "a1a2(",
            "a1a2()",
            "a1a2(b1b2)",
            "a1a2(b1b2:)",
            "a1a2(b1b2:c1c2",
            "a1a2(b1b2:c1c2,)",
            "a1a2/",
            "a1a2)",
            "=0",
            "a1a2(b1b2:=0)",
            "a1a2 ",
            "e7e8k",
            &deep,
        ] {
            assert_eq!(read(text), None, "{:.40}", text);
        }
    }
}
