//! Checks a solution with the rules alone. Nothing here knows the solver, so a
//! mistake there cannot hide here.
use std::fmt;

use tk_protocol::{Move, Ruleset};
use tk_rules::{Game, Position};

use super::solution::{Solution, MOST_MOVES};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// Nothing to play for the side that mates.
    NoAnswer {
        fen: String,
    },
    Illegal {
        mv: Move,
        fen: String,
    },
    /// A legal reply is missing, or one is there twice or is not legal.
    Replies {
        fen: String,
    },
    /// The solution ends here, but it is not mate.
    NoMate {
        fen: String,
    },
    /// The other side could claim a draw, or the game is drawn by itself.
    Draw {
        fen: String,
    },
    /// Mates later than it says, or than any puzzle may.
    TooLong {
        fen: String,
    },
}

impl fmt::Display for Flaw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer { fen } => write!(f, "nothing to play in {fen}"),
            Self::Illegal { mv, fen } => write!(f, "{mv} is not legal in {fen}"),
            Self::Replies { fen } => write!(f, "not exactly the legal replies in {fen}"),
            Self::NoMate { fen } => write!(f, "no mate in {fen}"),
            Self::Draw { fen } => write!(f, "a draw in {fen}"),
            Self::TooLong { fen } => write!(f, "takes too many moves in {fen}"),
        }
    }
}

impl std::error::Error for Flaw {}

/// Plays through every line: each move must be legal, each legal reply must be
/// there, no draw may come in between, and each line must end in mate within `moves`
/// moves.
///
/// This proves that every move in the solution mates in time. It does not prove
/// that there is no faster mate and no further move that does; only trying
/// everything can, see [`super::Forcer`].
pub fn check(start: &Position, solution: &Solution, moves: u32) -> Result<(), Flaw> {
    // The stricter rules: both kinds of claims, and draws that come by themselves.
    let game = Game::from_position(Ruleset::Fide2023, start.clone());
    answers(&game, solution, &solution.keys, moves.min(MOST_MOVES))
}

fn answers(game: &Game, solution: &Solution, nodes: &[usize], moves: u32) -> Result<(), Flaw> {
    let fen = || game.position().to_fen();
    if nodes.is_empty() {
        return Err(Flaw::NoAnswer { fen: fen() });
    }
    if moves == 0 {
        return Err(Flaw::TooLong { fen: fen() });
    }
    for &node in nodes {
        let node = &solution.nodes[node];
        let mut after = game.clone();
        if after.play(node.mv).is_err() {
            let mv = node.mv;
            return Err(Flaw::Illegal { mv, fen: fen() });
        }
        let fen = || after.position().to_fen();
        let legal = after.position().legal_moves();
        if node.replies.is_empty() && !after.position().is_checkmate() {
            return Err(Flaw::NoMate { fen: fen() });
        }
        let answered = |mv| node.replies.iter().filter(|(reply, _)| reply == mv).count() == 1;
        if node.replies.len() != legal.len() || !legal.iter().all(answered) {
            return Err(Flaw::Replies { fen: fen() });
        }
        let claims = !after.claimable_now().is_empty() || !after.claimable_by_move().is_empty();
        for (reply, next) in &node.replies {
            let mut game = after.clone();
            // Refused when the game is over, and the replies are legal.
            if claims || !matches!(game.play(*reply), Ok(None)) {
                return Err(Flaw::Draw { fen: fen() });
            }
            answers(&game, solution, next, moves - 1)?;
        }
    }
    Ok(())
}
