//! A position together with the moves that led to it, because repetition and the
//! fifty-move count need them.
use tk_protocol::Move;
use tk_rules::{Game, IllegalMove, Position};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    start: Position,
    moves: Vec<Move>,
    position: Position,
}

impl Line {
    pub fn new(start: Position) -> Self {
        Self {
            position: start.clone(),
            start,
            moves: Vec::new(),
        }
    }

    /// Checks legality, then plays. Unlike [`Game`] this goes on after a draw by
    /// rule, because some programs do.
    pub fn play(&mut self, mv: Move) -> Result<(), IllegalMove> {
        let _ = self.position.play(mv)?;
        self.moves.push(mv);
        Ok(())
    }

    pub fn start(&self) -> &Position {
        &self.start
    }

    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    pub fn position(&self) -> &Position {
        &self.position
    }

    /// Whether this is `earlier` with a few more moves played.
    pub(crate) fn continues(&self, earlier: &Self) -> bool {
        self.start == earlier.start
            && self.moves.starts_with(&earlier.moves)
            && self.moves.len() - earlier.moves.len() <= 4
    }
}

impl From<&Game> for Line {
    fn from(game: &Game) -> Self {
        Self {
            start: game.start().clone(),
            moves: game.moves().to_vec(),
            position: game.position().clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whether_a_game_goes_on() {
        let read = |moves: &str| {
            let mut line = Line::new(Position::start());
            for mv in moves.split_whitespace() {
                line.play(mv.parse().unwrap()).unwrap();
            }
            line
        };
        let long = read("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6");
        assert!(long.continues(&long));
        assert!(long.continues(&read("e2e4 e7e5")));
        assert!(!long.continues(&read("e2e4")), "too long ago");
        assert!(!read("e2e4 e7e5").continues(&long), "a move taken back");
        assert!(!long.continues(&read("d2d4 e7e5")));
        // The same board by another road has another history.
        assert!(!read("g1f3 b8c6 e2e4 e7e5").continues(&read("e2e4 e7e5 g1f3 b8c6")));
    }
}
