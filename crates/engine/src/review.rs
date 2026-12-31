//! What each move of a finished game was worth. Only reads: nothing here moves a
//! piece, and nothing here uses style.
//!
//! The way of judging comes from `review.rs` of Dịch Trận (d11c2b2).
use tk_protocol::{Move, Side};
use tk_search_api::{SearchError, StopToken};

use crate::{
    has_clock, mate_distance,
    scoring::{contested, grade, loss, mean_quality, move_quality, Grade},
    Limits, Line, Options, Report, Searcher,
};

/// Deeper changes few verdicts and takes much longer.
const DEPTH: u32 = 14;
/// Shallower than this is no ground for a grade.
const LEAST_DEPTH: u32 = 6;
/// A turning point goes from no worse than `EVEN` to at least `BEHIND` behind.
const EVEN: i32 = 120;
const BEHIND: i32 = 250;
/// Clearly winning, about a rook ahead.
const WINNING: i32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Note {
    /// The move led to a mate that could be forced.
    FoundMate,
    /// There was a forced mate, and it is gone.
    MissedMate,
    /// From an even game or better to a bad one.
    TurningPoint,
}

/// One line the search found, seen from the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub value: i32,
    pub pv: Vec<Move>,
    pub depth: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// 1 for the first move of the game.
    pub ply: usize,
    pub played: Move,
    pub grade: Grade,
    pub notes: Vec<Note>,
    /// Both to the same depth, unless a mate decides. `None` without a search.
    pub best: Option<Finding>,
    pub chosen: Option<Finding>,
    /// Centipawns lost. Only for moves that count towards the quality.
    pub loss: Option<u32>,
}

impl Verdict {
    pub fn quality(&self) -> Option<u8> {
        self.loss.map(move_quality)
    }
}

/// Moves that count, and what they lost together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub moves: u32,
    pub loss: u32,
}

impl Tally {
    pub fn quality(self) -> Option<u8> {
        mean_quality(self.moves, self.loss)
    }

    fn add(&mut self, loss: u32) {
        self.moves += 1;
        self.loss += loss;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Review {
    pub moves: Vec<Verdict>,
    pub opening: Tally,
    pub middlegame: Tally,
    pub endgame: Tally,
}

impl Review {
    pub fn total(&self) -> Tally {
        let stages = [self.opening, self.middlegame, self.endgame];
        Tally {
            moves: stages.iter().map(|stage| stage.moves).sum(),
            loss: stages.iter().map(|stage| stage.loss).sum(),
        }
    }
}

/// Judges every move of `side`. `limits` holds for each search, and a move takes
/// two at most; an aim counts as a limit in time, whichever is less. With one
/// thread and limits in nodes or depth only, the same game gives the same review.
/// `on_move` gets the moves done and their number.
///
/// `Cancelled` when `stop` came first: half a review would mislead. `Unavailable`
/// for a limit in time where there is no clock, see [`crate::use_clock`].
pub fn review(
    game: &Line,
    side: Side,
    limits: Limits,
    stop: &StopToken,
    mut on_move: impl FnMut(usize, usize),
) -> Result<Review, SearchError> {
    let limits = each_search(limits, has_clock())?;
    let mut searcher = Searcher::new(16 << 20);
    let mut out = Review::default();
    let mut line = Line::new(game.start().clone());
    // The sides take turns, so half of the moves, one more for who began.
    let begins = line.position().side_to_move() == side;
    let all = (game.moves().len() + usize::from(begins)) / 2;
    for (ply, &played) in game.moves().iter().enumerate() {
        if stop.cancelled() {
            return Err(SearchError::Cancelled);
        }
        if line.position().side_to_move() != side {
            line.play(played)
                .map_err(|_| SearchError::InvalidPosition)?;
            continue;
        }
        on_move(out.moves.len(), all);
        let mut verdict = Verdict {
            ply: ply + 1,
            played,
            grade: Grade::Forced,
            notes: Vec::new(),
            best: None,
            chosen: None,
            loss: None,
        };
        if line.position().legal_moves().len() > 1 {
            let found = compare(&mut searcher, &line, played, limits, stop);
            if stop.cancelled() {
                return Err(SearchError::Cancelled);
            }
            verdict.grade = Grade::Unclear;
            if let Some((best, chosen)) = found {
                let (grade, notes, loss) = judge(best.value, chosen.value, chosen.depth);
                verdict = Verdict {
                    grade,
                    notes,
                    loss,
                    best: Some(finding(best)),
                    chosen: Some(finding(chosen)),
                    ..verdict
                };
            }
        }
        if let Some(loss) = verdict.loss {
            stage(&mut out, &line, ply).add(loss);
        }
        out.moves.push(verdict);
        line.play(played)
            .map_err(|_| SearchError::InvalidPosition)?;
    }
    on_move(all, all);
    if stop.cancelled() {
        return Err(SearchError::Cancelled);
    }
    Ok(out)
}

/// What ends one search of a review. A search for a move to play may stop early,
/// at a soft aim or at the first win that will do, and at once when it has only one
/// move to look at. A move that is to be judged needs its score, so none of that
/// is left here.
fn each_search(limits: Limits, clock: bool) -> Result<Limits, SearchError> {
    let time = match (limits.time, limits.aim) {
        (Some(time), Some(aim)) => Some(time.min(aim)),
        (time, aim) => time.or(aim),
    };
    if time.is_some() && !clock {
        return Err(SearchError::Unavailable);
    }
    Ok(Limits {
        depth: limits.depth.min(DEPTH),
        time,
        aim: None,
        mate: None,
        ..limits
    })
}

fn finding(report: Report) -> Finding {
    Finding {
        value: report.value,
        pv: report.pv,
        depth: report.depth,
    }
}

/// The ending begins when what is left besides kings and pawns weighs no more than
/// two queens or four rooks, a knight or bishop counting half a rook. The opening is
/// the first twenty plies before that, in a game from the start position.
fn stage<'a>(review: &'a mut Review, line: &Line, ply: usize) -> &'a mut Tally {
    use tk_rules::{Kind, Position};
    let position = line.position();
    let mut force = 0;
    for (kind, worth) in [
        (Kind::Knight, 1),
        (Kind::Bishop, 1),
        (Kind::Rook, 2),
        (Kind::Queen, 4),
    ] {
        for side in [Side::White, Side::Black] {
            force += worth * position.pieces(side, kind).count_ones();
        }
    }
    if force <= 8 {
        &mut review.endgame
    } else if ply < 20 && *line.start() == Position::start() {
        &mut review.opening
    } else {
        &mut review.middlegame
    }
}

/// The best move and the one played, searched to the same depth unless one of them
/// leads to a mate, which holds at any depth.
fn compare(
    searcher: &mut Searcher,
    line: &Line,
    played: Move,
    limits: Limits,
    stop: &StopToken,
) -> Option<(Report, Report)> {
    let options = Options::default();
    let mut rounds = Vec::new();
    searcher.new_game();
    searcher.search(line, None, limits, options, stop, |report| {
        rounds.push(report.clone());
    });
    let top = rounds.last()?.clone();
    if top.pv.first() == Some(&played) {
        return Some((top.clone(), top));
    }
    // A mate holds at any depth. Then the move played may win by a longer way.
    let ended = mate_distance(top.value).is_some();
    let limits = Limits {
        depth: if ended { limits.depth } else { top.depth },
        ..limits
    };
    let mut chosen = None;
    searcher.new_game();
    searcher.search(line, Some(&[played]), limits, options, stop, |report| {
        chosen = Some(report.clone());
    });
    let chosen = chosen?;
    if ended || mate_distance(chosen.value).is_some() {
        return Some((top, chosen));
    }
    let best = rounds
        .into_iter()
        .find(|report| report.depth == chosen.depth)?;
    Some((best, chosen))
}

/// `best` and `played` seen from the player, at the same depth. A mate is never
/// subtracted from an ordinary score: then there is a grade but no loss. The same
/// goes for a game that is settled.
fn judge(best: i32, played: i32, depth: u32) -> (Grade, Vec<Note>, Option<u32>) {
    let end = |value: i32| mate_distance(value).map(|_| value > 0);
    let mut notes = Vec::new();
    if end(played) == Some(true) {
        let grade = if played >= best {
            Grade::Best
        } else {
            Grade::Good
        };
        return (grade, vec![Note::FoundMate], None);
    }
    if end(best) == Some(false) {
        // Lost either way: holding out longest is best.
        let grade = if played >= best {
            Grade::Best
        } else {
            Grade::Inaccuracy
        };
        return (grade, notes, None);
    }
    // Only a mate against the player is sure without a deep search.
    if depth < LEAST_DEPTH && end(played).is_none() {
        return (Grade::Unclear, notes, None);
    }
    if end(best) == Some(true) {
        notes.push(Note::MissedMate);
    }
    if best > -EVEN && played <= -BEHIND {
        notes.push(Note::TurningPoint);
    }
    // Nothing turns while the game stays as good as won or as good as lost.
    let settled = best <= -WINNING || played >= WINNING;
    if end(best).is_some() || end(played).is_some() {
        let grade = if settled {
            Grade::Inaccuracy
        } else {
            Grade::Blunder
        };
        return (grade, notes, None);
    }
    let lost = loss(best, played);
    let grade = match grade(lost) {
        Grade::Mistake | Grade::Blunder if settled => Grade::Inaccuracy,
        grade => grade,
    };
    (grade, notes, contested(best).then_some(lost.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::MATE;

    #[test]
    fn mates_are_named_and_never_subtracted() {
        use Grade::*;
        let class = |best, played| {
            let (grade, notes, loss) = judge(best, played, 10);
            let mate = mate_distance(best).or(mate_distance(played)).is_some();
            assert_eq!(loss.is_none(), mate || !contested(best));
            (grade, notes)
        };
        let (win, slow, lost, sooner) = (MATE - 3, MATE - 7, 4 - MATE, 2 - MATE);
        assert_eq!(class(win, win), (Best, vec![Note::FoundMate]));
        assert_eq!(class(win, slow), (Good, vec![Note::FoundMate]));
        assert_eq!(class(win, 900), (Inaccuracy, vec![Note::MissedMate]));
        assert_eq!(class(win, 100), (Blunder, vec![Note::MissedMate]));
        assert_eq!(class(win, -5), (Blunder, vec![Note::MissedMate]));
        let both = vec![Note::MissedMate, Note::TurningPoint];
        assert_eq!(class(win, lost), (Blunder, both.clone()));
        assert_eq!(class(win, -400), (Blunder, both));
        assert_eq!(class(20, lost), (Blunder, vec![Note::TurningPoint]));
        assert_eq!(class(-400, lost), (Blunder, vec![]), "it had turned before");
        assert_eq!(class(-600, lost), (Inaccuracy, vec![]));
        assert_eq!(class(-600, -950), (Inaccuracy, vec![]));
        assert_eq!(class(900, 610), (Inaccuracy, vec![]));
        assert_eq!(class(900, 100), (Blunder, vec![]));
        assert_eq!(class(-119, -250), (Mistake, vec![Note::TurningPoint]));
        assert_eq!(class(-120, -250).1, vec![]);
        assert_eq!(class(0, -249).1, vec![]);
        assert_eq!(class(lost, lost), (Best, vec![]));
        assert_eq!(class(lost, sooner), (Inaccuracy, vec![]));
        assert_eq!(class(20, -400), (Blunder, vec![Note::TurningPoint]));
        assert_eq!(class(20, 15), (Best, vec![]));
        assert_eq!(judge(50, 0, LEAST_DEPTH - 1), (Unclear, vec![], None));
        assert_eq!(judge(win, 600, LEAST_DEPTH - 1).0, Unclear);
        assert_eq!(judge(win, 600, LEAST_DEPTH).0, Inaccuracy);
    }

    fn read(fen: Option<&str>, moves: &str) -> Line {
        let start = fen.map_or_else(tk_rules::Position::start, |fen| {
            tk_rules::Position::from_fen(fen).unwrap()
        });
        let mut line = Line::new(start);
        for mv in moves.split_whitespace() {
            line.play(mv.parse().unwrap()).unwrap();
        }
        line
    }

    fn ask(line: &Line, side: Side) -> Review {
        let limits = Limits {
            nodes: 60_000,
            ..Limits::default()
        };
        review(line, side, limits, &StopToken::default(), |_, _| {}).unwrap()
    }

    #[test]
    fn a_hung_queen_is_a_blunder_and_its_capture_is_best() {
        let game = read(None, "e2e4 e7e5 d1h5 b8c6 h5f7 e8f7 g1f3 g8f6");
        let white = ask(&game, Side::White);
        let plies: Vec<_> = white.moves.iter().map(|verdict| verdict.ply).collect();
        assert_eq!(plies, [1, 3, 5, 7]);
        let queen = &white.moves[2];
        assert_eq!(queen.grade, Grade::Blunder);
        assert_eq!(queen.notes, [Note::TurningPoint]);
        assert!(queen.loss.unwrap() > 500, "{queen:?}");
        assert_eq!(queen.chosen.as_ref().unwrap().pv[0], queen.played);
        let depths = [&queen.best, &queen.chosen].map(|f| f.as_ref().unwrap().depth);
        assert_eq!(depths[0], depths[1]);
        // After it the game is settled, and further moves do not count.
        assert_eq!(white.moves[3].loss, None);
        assert_eq!(white.opening, white.total());
        assert_eq!(white.total().moves, 3);
        assert!(white.total().quality().unwrap() < 20);

        let black = ask(&game, Side::Black);
        assert_eq!(black.moves[2].grade, Grade::Forced);
        assert_eq!(black.moves[2].quality(), None);
        assert!(black.total().quality().unwrap() > 80, "{black:?}");
        assert_eq!(ask(&game, Side::Black), black);
    }

    #[test]
    fn mates_found_and_missed() {
        let start = "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1";
        let found = ask(&read(Some(start), "a1a8"), Side::White);
        assert_eq!(found.moves[0].grade, Grade::Best);
        assert_eq!(found.moves[0].notes, [Note::FoundMate]);
        let missed = ask(&read(Some(start), "g2g3"), Side::White);
        assert_eq!(missed.moves[0].notes, [Note::MissedMate]);
        assert_eq!(missed.endgame, Tally::default());
    }

    #[test]
    fn stages_of_a_game() {
        let at = |fen: &str, ply| {
            let mut review = Review::default();
            stage(&mut review, &read(Some(fen), ""), ply).add(7);
            let found = [review.opening, review.middlegame, review.endgame];
            found.iter().position(|tally| tally.moves == 1).unwrap()
        };
        let full = tk_rules::Position::start().to_fen();
        assert_eq!([at(&full, 0), at(&full, 19), at(&full, 20)], [0, 0, 1]);
        // A game set up in the middle has no opening.
        let middle = "r4rk1/1bq2ppp/p2p1n2/1p2pN2/4P3/1PNQ4/P1P2PPP/2KR3R w - - 0 30";
        assert_eq!(at(middle, 0), 1);
        // Two queens end the middle game, two queens and a knight do not.
        assert_eq!(at("q3k3/8/8/8/8/8/8/Q3K3 w - - 0 1", 3), 2);
        assert_eq!(at("q3k3/8/8/8/8/8/8/QN2K3 w - - 0 1", 30), 1);
    }

    /// The search of a move that gets mated ends early. The best move is then not to
    /// be taken from an equally early round.
    #[test]
    fn a_move_into_mate_is_held_against_the_deepest_round() {
        let start = "1r6/5pkp/6p1/8/2PP4/2n1PBP1/5P1P/5K2 w - - 3 43";
        let review = ask(&read(Some(start), "f3g2"), Side::White);
        let verdict = &review.moves[0];
        let (best, chosen) = (
            verdict.best.as_ref().unwrap(),
            verdict.chosen.as_ref().unwrap(),
        );
        assert!(mate_distance(chosen.value).is_some_and(|_| chosen.value < 0));
        assert!(best.depth > chosen.depth, "{verdict:?}");
    }

    #[test]
    fn a_stopped_review_gives_nothing() {
        // Also when there was nothing to search.
        let forced = read(Some("k7/8/1K6/8/8/8/8/1R6 b - - 0 1"), "a8b8");
        for game in [forced, read(None, "")] {
            let stop = StopToken::default();
            stop.cancel();
            let out = review(&game, Side::Black, Limits::default(), &stop, |_, _| {});
            assert_eq!(out, Err(SearchError::Cancelled));
        }
        let stop = StopToken::default();
        let game = read(None, "e2e4 e7e5 g1f3 b8c6");
        let mut seen = Vec::new();
        let out = review(&game, Side::White, Limits::default(), &stop, |done, all| {
            seen.push((done, all));
            stop.cancel();
        });
        assert_eq!((out, seen), (Err(SearchError::Cancelled), vec![(0, 2)]));
        let empty = read(None, "");
        let out = review(
            &empty,
            Side::White,
            Limits::default(),
            &StopToken::default(),
            |_, _| {},
        );
        assert_eq!(out, Ok(Review::default()));
    }

    /// Found by team A: an aim ended the search of the move played after one round,
    /// so the lost queen was neither graded nor counted.
    #[test]
    fn a_limit_in_time_does_not_hide_a_blunder() {
        let game = read(None, "e2e4 e7e5 d1h5 b8c6 h5f7 e8f7 g1f3 g8f6");
        let plain = ask(&game, Side::White);
        let long = Some(Duration::from_secs(600));
        for (aim, time) in [(long, None), (None, long), (long, long)] {
            let limits = Limits {
                nodes: 60_000,
                aim,
                time,
                ..Limits::default()
            };
            let stop = StopToken::default();
            let timed = review(&game, Side::White, limits, &stop, |_, _| {}).unwrap();
            assert_eq!(timed, plain, "aim {aim:?}, time {time:?}");
        }
    }

    /// A win that is good enough to play is not enough to compare with.
    #[test]
    fn a_mate_wanted_does_not_change_the_review() {
        let game = read(Some("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1"), "a1a8");
        let limits = Limits {
            nodes: 60_000,
            mate: Some(50),
            ..Limits::default()
        };
        let stop = StopToken::default();
        let asked = review(&game, Side::White, limits, &stop, |_, _| {});
        assert_eq!(asked, Ok(ask(&game, Side::White)));
    }

    #[test]
    fn the_limits_of_each_search() {
        let [short, long] = [25, 70].map(|ms| Some(Duration::from_millis(ms)));
        for (aim, time, least) in [
            (None, None, None),
            (short, None, short),
            (None, long, long),
            (short, long, short),
            (long, short, short),
            (Some(Duration::ZERO), long, Some(Duration::ZERO)),
        ] {
            let asked = Limits {
                nodes: 123,
                threads: 2,
                mate: Some(3),
                aim,
                time,
                ..Limits::default()
            };
            let each = Limits {
                depth: DEPTH,
                nodes: 123,
                threads: 2,
                time: least,
                ..Limits::default()
            };
            assert_eq!(each_search(asked, true), Ok(each));
            let blind = match least {
                Some(_) => Err(SearchError::Unavailable),
                None => Ok(each),
            };
            assert_eq!(each_search(asked, false), blind);
        }
        let shallow = Limits {
            depth: 3,
            ..Limits::default()
        };
        assert_eq!(each_search(shallow, true), Ok(shallow));
    }
}
