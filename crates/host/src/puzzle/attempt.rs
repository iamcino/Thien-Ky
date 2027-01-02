//! One player at one puzzle, over all attempts: what may happen and what it is worth.
//! No storage here. The Host, receipts from long ago and files that are loaded all
//! go through the same few functions.
use serde_json::{json, Value};
use tk_engine::puzzle::{Difficulty, Puzzle, Solution, Stand};
use tk_protocol::{Move, Side};
use tk_rules::Position;

use super::catalogue::sources;
use crate::{
    game,
    wire::{
        self, Assistance, Command, ErrorCode, Fields, HintLevel, PuzzleHint, PuzzleInfo,
        PuzzleResult, PuzzleSnapshot, PuzzleStatus, Response, SourceRef, MAX_SAFE,
    },
};

/// Percent of the points after the help of this kind, or from the second try on.
const AFTER_PIECE: u32 = 85;
const AFTER_MOVE: u32 = 60;
const AFTER_RETRY: u32 = 60;

/// A player asks for this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ask {
    Play(Move),
    Hint(HintLevel),
    Solution,
    Retry,
}

/// What the Host made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Given {
    /// The move was right, and this is the reply.
    Correct(Move),
    Solved,
    Wrong,
    Hint(PuzzleHint),
    Solution(Shown),
    Retried,
}

/// A whole solution from the start, and where the puzzle is from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub line: Vec<Move>,
    pub refs: Vec<SourceRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub id: String,
    pub puzzle: PuzzleInfo,
    pub rev: u64,
    /// Which try this is, from 1.
    pub number: u64,
    pub status: PuzzleStatus,
    /// Moves that were right, and the replies to them.
    pub moves: Vec<Move>,
    pub assistance: Assistance,
    /// Percent of the points that solving it gives now, or gave.
    pub cap: u32,
    pub points: u32,
    pub best_points: u32,
    pub solved_before: bool,
    /// The solution, once it has been shown. Nothing takes that back.
    pub shown: Option<Shown>,
}

pub(crate) fn info(id: &str, puzzle: &Puzzle<'_>) -> PuzzleInfo {
    PuzzleInfo {
        puzzle_id: id.to_owned(),
        fen: puzzle.fen.to_owned(),
        solver_side: puzzle.start().side_to_move(),
        mate_in: puzzle.moves,
        difficulty: puzzle.difficulty,
        sources: sources(puzzle),
    }
}

impl Attempt {
    pub fn new(id: String, puzzle: PuzzleInfo) -> Self {
        Self {
            id,
            puzzle,
            rev: 0,
            number: 1,
            status: PuzzleStatus::Active,
            moves: Vec::new(),
            assistance: Assistance::None,
            cap: 100,
            points: 0,
            best_points: 0,
            solved_before: false,
            shown: None,
        }
    }

    fn position(&self) -> Option<Position> {
        let mut position = Position::from_fen(&self.puzzle.fen).ok()?;
        for &mv in &self.moves {
            let _ = position.play(mv).ok()?;
        }
        Some(position)
    }

    /// What `ask`, sent at `expected_rev` for `side`, leads to. `proof` is `None`
    /// if the puzzle is not in the catalogue any more.
    pub fn judge(
        &self,
        proof: Option<&(Solution, Vec<SourceRef>)>,
        (expected_rev, side): (u64, Side),
        ask: &Ask,
    ) -> Result<Given, ErrorCode> {
        self.stands_at(expected_rev, side)?;
        let active = self.status == PuzzleStatus::Active;
        let proof = proof.ok_or(ErrorCode::Unavailable);
        match ask {
            Ask::Play(_) | Ask::Hint(_) if !active => Err(ErrorCode::Finished),
            Ask::Play(mv) => self.play(proof, *mv),
            Ask::Hint(level) => {
                let (solution, _) = proof?;
                // The same one that the solution begins with from here.
                let answers = solution.answers(&self.moves);
                let &mv = answers.first().ok_or(ErrorCode::Unavailable)?;
                Ok(Given::Hint(match level {
                    HintLevel::Piece => PuzzleHint::Piece(mv.from),
                    HintLevel::Move => PuzzleHint::Move(mv),
                }))
            }
            Ask::Solution => match &self.shown {
                Some(shown) => Ok(Given::Solution(shown.clone())),
                None => {
                    let (solution, refs) = proof?;
                    let (line, refs) = (solution.line(), refs.clone());
                    Ok(Given::Solution(Shown { line, refs }))
                }
            },
            Ask::Retry => proof.map(|_| Given::Retried),
        }
    }

    pub fn stands_at(&self, expected_rev: u64, side: Side) -> Result<(), ErrorCode> {
        if expected_rev != self.rev {
            return Err(ErrorCode::StaleRevision);
        }
        if side != self.puzzle.solver_side {
            return Err(ErrorCode::Forbidden);
        }
        Ok(())
    }

    fn play(
        &self,
        proof: Result<&(Solution, Vec<SourceRef>), ErrorCode>,
        mv: Move,
    ) -> Result<Given, ErrorCode> {
        let mut position = self.position().ok_or(ErrorCode::Unavailable)?;
        let _ = position.play(mv).map_err(|_| ErrorCode::IllegalMove)?;
        let (solution, _) = proof?;
        let mut played = self.moves.clone();
        played.push(mv);
        // The rules have a word in everything that the solution says.
        let given = match solution.stand(&played) {
            Some(Stand::Missed) => Some(Given::Wrong),
            Some(Stand::Solved) => position.is_checkmate().then_some(Given::Solved),
            Some(Stand::Reply) => solution
                .reply(&played)
                .filter(|&reply| {
                    let legal = position.play(reply).is_ok();
                    played.push(reply);
                    let moves = self.remaining() - 1;
                    legal && solution.stand(&played) == Some(Stand::Solve { moves })
                })
                .map(Given::Correct),
            Some(Stand::Solve { .. }) | None => None,
        };
        given.ok_or(ErrorCode::Unavailable)
    }

    /// Moves that the solver still has in this try.
    fn remaining(&self) -> u32 {
        if self.status == PuzzleStatus::Solved {
            return 0;
        }
        self.puzzle
            .mate_in
            .saturating_sub(self.moves.len() as u32 / 2)
    }

    /// Carries out what [`Self::judge`] has found.
    pub fn take(&mut self, ask: &Ask, given: &Given) {
        // Only looking at a solution again changes nothing.
        let mut new = true;
        match given {
            Given::Correct(reply) => {
                self.moves.extend(ask.mv());
                self.moves.push(*reply);
            }
            Given::Solved => {
                self.moves.extend(ask.mv());
                self.status = PuzzleStatus::Solved;
                self.points = worth(self.puzzle.difficulty) * self.cap / 100;
                self.best_points = self.best_points.max(self.points);
                self.solved_before = true;
            }
            Given::Wrong => self.status = PuzzleStatus::Failed,
            Given::Hint(hint) => {
                let (help, cap) = match hint {
                    PuzzleHint::Piece(_) => (Assistance::Piece, AFTER_PIECE),
                    PuzzleHint::Move(_) => (Assistance::Move, AFTER_MOVE),
                };
                self.assistance = self.assistance.max(help);
                self.cap = self.cap.min(cap);
            }
            Given::Solution(shown) => {
                match self.status {
                    PuzzleStatus::Solved => new = self.shown.is_none(),
                    PuzzleStatus::Revealed => new = false,
                    PuzzleStatus::Active | PuzzleStatus::Failed => {
                        self.status = PuzzleStatus::Revealed;
                        self.assistance = Assistance::Solution;
                        self.cap = 0;
                    }
                }
                self.shown = Some(shown.clone());
            }
            Given::Retried => {
                self.number += 1;
                self.status = PuzzleStatus::Active;
                self.moves.clear();
                self.assistance = Assistance::None;
                self.cap = if self.shown.is_some() { 0 } else { AFTER_RETRY };
                self.points = 0;
            }
        }
        self.rev += u64::from(new);
    }

    /// `None` if the moves are not legal, which only damaged data can bring about.
    pub fn snapshot(&self) -> Option<PuzzleSnapshot> {
        let position = self.position()?;
        let start = Position::from_fen(&self.puzzle.fen).ok()?;
        let legal = || position.legal_moves().iter().copied().collect();
        Some(PuzzleSnapshot {
            match_id: self.id.clone(),
            rev: self.rev,
            puzzle: self.puzzle.clone(),
            attempt: self.number,
            status: self.status,
            fen: position.to_fen(),
            side_to_move: position.side_to_move(),
            history: game::history(&start, &self.moves),
            legal_moves: if self.status == PuzzleStatus::Active {
                legal()
            } else {
                Vec::new()
            },
            remaining_mate: self.remaining(),
            assistance: self.assistance,
            revealed_ever: self.shown.is_some(),
            score_cap_percent: self.cap,
            attempt_points: self.points,
            best_points: self.best_points,
            solved_before: self.solved_before,
        })
    }

    /// The answer to what has just been taken. `None` as for [`Self::snapshot`].
    pub fn answer(&self, given: &Given) -> Option<Response> {
        let snapshot = Box::new(self.snapshot()?);
        let result = match given {
            Given::Correct(_) => PuzzleResult::Correct,
            Given::Solved => PuzzleResult::Solved,
            Given::Wrong => PuzzleResult::Wrong,
            Given::Retried => PuzzleResult::Retried,
            Given::Hint(hint) => {
                let hint = *hint;
                return Some(Response::PuzzleHint { snapshot, hint });
            }
            Given::Solution(Shown { line, refs }) => {
                let start = Position::from_fen(&self.puzzle.fen).ok()?;
                let mut position = start.clone();
                for &mv in line {
                    let _ = position.play(mv).ok()?;
                }
                return Some(Response::PuzzleSolution {
                    snapshot,
                    line: game::history(&start, line),
                    source_refs: refs.clone(),
                });
            }
        };
        Some(Response::PuzzleReceipt { result, snapshot })
    }

    /// Whether the Host of today or of any other day can have given this. It need
    /// not be what this one would give: there may be several right hints and
    /// solutions.
    pub fn may_give(
        &self,
        proof: &(Solution, Vec<SourceRef>),
        at: (u64, Side),
        ask: &Ask,
        given: &Given,
    ) -> bool {
        let Ok(ours) = self.judge(Some(proof), at, ask) else {
            return false;
        };
        let (solution, refs) = proof;
        match (&ours, given) {
            (Given::Hint(PuzzleHint::Piece(_)), Given::Hint(PuzzleHint::Piece(from))) => {
                let answers = solution.answers(&self.moves);
                answers.iter().any(|mv| mv.from == *from)
            }
            (Given::Hint(PuzzleHint::Move(_)), Given::Hint(PuzzleHint::Move(mv))) => {
                solution.answers(&self.moves).contains(mv)
            }
            (Given::Solution(_), Given::Solution(given)) if self.shown.is_none() => {
                given.line.len() as u32 == 2 * self.puzzle.mate_in - 1
                    && solution.stand(&given.line) == Some(Stand::Solved)
                    && !given.refs.is_empty()
                    && given
                        .refs
                        .iter()
                        .enumerate()
                        .all(|(n, r)| refs.contains(r) && !given.refs[..n].contains(r))
            }
            _ => ours == *given,
        }
    }
}

fn worth(difficulty: Difficulty) -> u32 {
    match difficulty {
        Difficulty::Easy => 100,
        Difficulty::Medium => 200,
        Difficulty::Hard => 300,
    }
}

impl Ask {
    fn mv(&self) -> Option<Move> {
        match self {
            Self::Play(mv) => Some(*mv),
            _ => None,
        }
    }

    /// The payload in one fixed spelling. Two requests are the same request exactly
    /// when these are equal. A move is spelled as in any other match.
    pub fn body(&self, (expected_rev, side): (u64, Side)) -> String {
        let operation = match self {
            Self::Play(mv) => {
                let play = Command::Rules(tk_protocol::Command::Play(*mv));
                return wire::command_payload(expected_rev, side, &play).to_string();
            }
            Self::Hint(level) => {
                return json!({
                    "operation": "puzzle_hint",
                    "expected_rev": expected_rev,
                    "as_side": wire::side(side),
                    "level": wire::level(*level),
                })
                .to_string();
            }
            Self::Solution => "puzzle_solution",
            Self::Retry => "puzzle_retry",
        };
        json!({
            "operation": operation,
            "expected_rev": expected_rev,
            "as_side": wire::side(side),
        })
        .to_string()
    }

    /// Reads back what [`Self::body`] has written, and nothing else.
    pub fn read(body: &str) -> Option<((u64, Side), Self)> {
        let mut f = Fields::of(wire::strict::parse(body.as_bytes())?)?;
        let at = (f.uint("expected_rev", MAX_SAFE)?, f.side("as_side")?);
        let ask = match f.maybe("operation", Fields::text)?.as_deref() {
            None => match wire::command_from(f.object("command")?)? {
                Command::Rules(tk_protocol::Command::Play(mv)) => Self::Play(mv),
                _ => return None,
            },
            Some("puzzle_hint") => Self::Hint(wire::level_from(&f.text("level")?)?),
            Some("puzzle_solution") => Self::Solution,
            Some("puzzle_retry") => Self::Retry,
            Some(_) => return None,
        };
        f.end()?;
        (ask.body(at) == body).then_some((at, ask))
    }
}

impl Given {
    pub fn write(&self) -> String {
        match self {
            Self::Correct(reply) => json!({"result": "correct", "reply": reply.to_string()}),
            Self::Solved => json!({"result": "solved"}),
            Self::Wrong => json!({"result": "wrong"}),
            Self::Retried => json!({"result": "retried"}),
            Self::Hint(PuzzleHint::Piece(from)) => json!({"from": from.to_string()}),
            Self::Hint(PuzzleHint::Move(mv)) => json!({"uci": mv.to_string()}),
            Self::Solution(Shown { line, refs }) => json!({
                "line": line.iter().map(Move::to_string).collect::<Vec<_>>(),
                "sources": refs.iter()
                    .map(|r| json!([wire::source(r.kind), r.upstream_id]))
                    .collect::<Vec<_>>(),
            }),
        }
        .to_string()
    }

    /// Reads back what [`Self::write`] has written, and nothing else.
    pub fn read(text: &str) -> Option<Self> {
        let mut f = Fields::of(wire::strict::parse(text.as_bytes())?)?;
        let given = if let Some(result) = f.maybe("result", Fields::text)? {
            match result.as_str() {
                "correct" => Self::Correct(f.text("reply")?.parse().ok()?),
                "solved" => Self::Solved,
                "wrong" => Self::Wrong,
                "retried" => Self::Retried,
                _ => return None,
            }
        } else if let Some(from) = f.maybe("from", Fields::text)? {
            Self::Hint(PuzzleHint::Piece(from.parse().ok()?))
        } else if let Some(uci) = f.maybe("uci", Fields::text)? {
            Self::Hint(PuzzleHint::Move(uci.parse().ok()?))
        } else {
            let line = f.take("line")?;
            let line = line.as_array()?.iter();
            let refs = f.take("sources")?;
            let refs = refs.as_array()?.iter();
            Self::Solution(Shown {
                line: line
                    .map(|mv| mv.as_str()?.parse().ok())
                    .collect::<Option<_>>()?,
                refs: refs.map(read_ref).collect::<Option<_>>()?,
            })
        };
        f.end()?;
        (given.write() == text).then_some(given)
    }
}

fn read_ref(value: &Value) -> Option<SourceRef> {
    let [kind, name] = &value.as_array()?[..] else {
        return None;
    };
    Some(SourceRef {
        kind: wire::source_from(kind.as_str()?)?,
        upstream_id: match name {
            Value::Null => None,
            name => Some(name.as_str().filter(|s| wire::is_id(s))?.to_owned()),
        },
    })
}
