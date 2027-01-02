//! Answers the requests about puzzles. Each one is through at once: the solution is
//! in the catalogue, so nothing has to search.
use tk_protocol::Side;

use super::{
    attempt::{info, Ask, Attempt},
    catalogue::{BadCursor, Filter, Puzzles},
    table::{damaged, Event, Record},
};
use crate::{
    service::{refuse, Refusal},
    store::Store,
    wire::{Command, ErrorCode, PuzzleResult, Request, Response, ATTEMPT},
};

/// Whether a request belongs here and not to the ordinary matches.
pub(crate) fn is_for(request: &Request) -> bool {
    match request {
        Request::ListPuzzles { .. }
        | Request::SelectPuzzle { .. }
        | Request::PuzzleHint { .. }
        | Request::PuzzleSolution { .. }
        | Request::PuzzleRetry { .. } => true,
        Request::Command { match_id, .. }
        | Request::GetSnapshot { match_id }
        | Request::Review { match_id, .. }
        | Request::Hint { match_id, .. }
        | Request::CancelHint { match_id, .. }
        | Request::ExportPgn { match_id, .. } => match_id.starts_with(ATTEMPT),
        Request::CreateMatch { .. } | Request::ImportPgn { .. } | Request::GetStudy { .. } => false,
    }
}

pub(crate) struct Desk<'a> {
    pub store: &'a mut Store,
    pub puzzles: &'a Puzzles,
    pub actor: &'a str,
    pub request_id: &'a str,
}

/// The match, the revision that the player has seen, and the side they play.
type Sent<'a> = (&'a str, u64, Side);

impl Desk<'_> {
    pub fn answer(&mut self, request: &Request) -> Result<Response, Refusal> {
        use tk_protocol::Command as Rules;
        match request {
            Request::ListPuzzles {
                difficulty,
                solved,
                page_size,
                cursor,
            } => {
                let filter = Filter {
                    difficulty: *difficulty,
                    solved: *solved,
                    page_size: *page_size,
                };
                self.list(filter, cursor.as_deref())
            }
            Request::SelectPuzzle { puzzle_id } => self.select(puzzle_id),
            Request::GetSnapshot { match_id } => {
                let now = self.enter(match_id)?.now()?;
                let snapshot = now.snapshot().ok_or_else(|| damaged(match_id))?;
                Ok(Response::PuzzleSnapshot(Box::new(snapshot)))
            }
            Request::Command {
                match_id,
                expected_rev,
                as_side,
                command,
            } => {
                let sent = (match_id.as_str(), *expected_rev, *as_side);
                match command {
                    Command::Rules(Rules::Play(mv)) => self.ask(sent, &Ask::Play(*mv)),
                    _ => self.no_such_command(sent),
                }
            }
            Request::PuzzleHint {
                match_id,
                expected_rev,
                as_side,
                level,
            } => self.ask((match_id, *expected_rev, *as_side), &Ask::Hint(*level)),
            Request::PuzzleSolution {
                match_id,
                expected_rev,
                as_side,
            } => self.ask((match_id, *expected_rev, *as_side), &Ask::Solution),
            Request::PuzzleRetry {
                match_id,
                expected_rev,
                as_side,
            } => self.ask((match_id, *expected_rev, *as_side), &Ask::Retry),
            Request::Hint {
                match_id,
                expected_rev,
                as_side,
            } => self.not_here(match_id, Some(*expected_rev), Some(*as_side)),
            Request::Review {
                match_id,
                expected_rev,
                ..
            }
            | Request::ExportPgn {
                match_id,
                expected_rev,
            } => self.not_here(match_id, Some(*expected_rev), None),
            Request::CancelHint { match_id, .. } => self.not_here(match_id, None, None),
            Request::CreateMatch { .. } | Request::ImportPgn { .. } | Request::GetStudy { .. } => {
                Err(refuse(ErrorCode::InvalidRequest, None))
            }
        }
    }

    fn list(&self, filter: Filter, cursor: Option<&str>) -> Result<Response, Refusal> {
        let progress = self.store.progress(self.actor)?;
        let page = self.puzzles.page(self.actor, filter, cursor, &progress);
        page.map(Response::PuzzlePage).map_err(|e| match e {
            BadCursor::Invalid => refuse(ErrorCode::InvalidRequest, None),
            BadCursor::Stale => refuse(ErrorCode::StaleRevision, None),
        })
    }

    /// Opens the puzzle where the player left it, or for the first time.
    fn select(&mut self, puzzle_id: &str) -> Result<Response, Refusal> {
        if let Some(earlier) = self.store.opened(self.actor, self.request_id)? {
            let record = self.enter(&earlier.match_id)?;
            if record.info.puzzle_id != puzzle_id {
                return Err(refuse(ErrorCode::RequestConflict, None));
            }
            return selected(&record.after(earlier.events as usize)?.0);
        }
        if let Some(record) = self.store.match_for(self.actor, puzzle_id)? {
            let response = selected(&record.now()?)?;
            let events = record.events.len() as u64;
            self.store
                .open_again(self.actor, self.request_id, &record.id, events)?;
            return Ok(response);
        }
        let puzzle = self
            .puzzles
            .get(puzzle_id)
            .ok_or(refuse(ErrorCode::NotFound, None))?;
        let id = self.store.new_id(ATTEMPT.trim_end_matches('-'))?;
        let attempt = Attempt::new(id, info(puzzle_id, puzzle));
        let response = selected(&attempt)?;
        self.store
            .create_puzzle(self.actor, self.request_id, &attempt)?;
        Ok(response)
    }

    /// Everything that happens to a puzzle: looks for a receipt, lets the rules of
    /// puzzles decide, and stores what they say before anyone sees it.
    fn ask(&mut self, (id, expected_rev, side): Sent<'_>, ask: &Ask) -> Result<Response, Refusal> {
        let at = (expected_rev, side);
        let record = self.enter(id)?;
        let mut attempt = record.now()?;
        let rev = Some(attempt.rev);
        let body = ask.body(at);
        if let Some(earlier) = self.find(&record) {
            if record.events[earlier].body != body {
                return Err(refuse(ErrorCode::RequestConflict, rev));
            }
            let (then, given) = record.after(earlier + 1)?;
            let response = given.and_then(|given| then.answer(&given));
            return Ok(response.ok_or_else(|| damaged(id))?);
        }
        let p = &attempt.puzzle;
        let proof = (self.puzzles).proof(&p.puzzle_id, &p.fen, p.mate_in, p.difficulty);
        let given = attempt
            .judge(proof.as_ref(), at, ask)
            .map_err(|code| refuse(code, rev))?;
        attempt.take(ask, &given);
        // Whatever cannot be shown must not be stored either.
        let response = attempt.answer(&given).ok_or_else(|| damaged(id))?;
        let event = Event {
            request_id: self.request_id.to_owned(),
            body,
            given: given.write(),
        };
        let n = record.events.len() as u64 + 1;
        let stored = self.store.commit_puzzle(n, &event, &attempt);
        stored
            .map(|()| response)
            .map_err(|e| Refusal::from(e).at(rev))
    }

    fn enter(&self, id: &str) -> Result<Record, Refusal> {
        let record = self.store.puzzle_match(self.actor, id)?;
        record.ok_or(refuse(ErrorCode::NotFound, None))
    }

    fn find(&self, record: &Record) -> Option<usize> {
        let mut events = record.events.iter();
        events.position(|e| e.request_id == self.request_id)
    }

    /// A command of ordinary matches, which would be a way around what help costs.
    /// So no receipt can be for it.
    fn no_such_command(&self, (id, expected_rev, side): Sent<'_>) -> Result<Response, Refusal> {
        let record = self.enter(id)?;
        if self.find(&record).is_some() {
            let rev = record.now()?.rev;
            return Err(refuse(ErrorCode::RequestConflict, Some(rev)));
        }
        self.not_here(id, Some(expected_rev), Some(side))
    }

    fn not_here(
        &self,
        id: &str,
        expected_rev: Option<u64>,
        side: Option<Side>,
    ) -> Result<Response, Refusal> {
        let now = self.enter(id)?.now()?;
        let at = (
            expected_rev.unwrap_or(now.rev),
            side.unwrap_or(now.puzzle.solver_side),
        );
        let stands = now.stands_at(at.0, at.1);
        let code = stands.err().unwrap_or(ErrorCode::NotApplicable);
        Err(refuse(code, Some(now.rev)))
    }
}

fn selected(attempt: &Attempt) -> Result<Response, Refusal> {
    let snapshot = attempt.snapshot().ok_or_else(|| damaged(&attempt.id))?;
    Ok(Response::PuzzleReceipt {
        result: PuzzleResult::Selected,
        snapshot: Box::new(snapshot),
    })
}

#[cfg(test)]
mod tests {
    use tk_engine::puzzle::{Puzzle, Stand};

    use super::*;
    use crate::{
        store::tests::Folder,
        wire::{encode, HintLevel},
    };

    fn answer(
        store: &mut Store,
        puzzles: &Puzzles,
        request_id: &str,
        request: &Request,
    ) -> Option<String> {
        let mut desk = Desk {
            store,
            puzzles,
            actor: "me",
            request_id,
        };
        let response = desk.answer(request).ok()?;
        Some(encode(request_id, &response))
    }

    /// The disk fills up at each of the writes that a request makes. Then nothing has
    /// happened, no hint has been given, and the same request goes through later.
    #[test]
    fn what_cannot_be_stored_has_not_happened() {
        let folder = Folder::new("puzzle-full");
        let mut store = Store::open(&folder.db(), None).unwrap();
        let puzzles = Puzzles::bundled();
        let puzzle = &tk_engine::puzzle::Puzzle::bundled()[0];
        let solution = puzzle.solution().unwrap();
        let side = puzzle.start().side_to_move();
        let select = Request::SelectPuzzle {
            puzzle_id: puzzle.id(),
        };
        let mut match_id = String::new();
        // The match is made with the first request and opened again with the second.
        for n in 0..2 {
            let id = format!("r-{n}");
            for table in ["puzzle_opens", "puzzles"] {
                store.sql(&format!(
                    "CREATE TEMP TRIGGER stop BEFORE INSERT ON main.{table}
                     BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
                ));
                let failed = answer(&mut store, &puzzles, &id, &select).is_none();
                store.sql("DROP TRIGGER stop");
                assert!(failed || (table, n) == ("puzzles", 1), "{table} {n}");
            }
            let given = answer(&mut store, &puzzles, &id, &select).unwrap();
            assert_eq!(answer(&mut store, &puzzles, &id, &select).unwrap(), given);
            if match_id.is_empty() {
                let opened = store.opened("me", &id).unwrap().unwrap();
                match_id = opened.match_id;
            }
        }
        let steps = [
            Ask::Hint(HintLevel::Piece),
            Ask::Hint(HintLevel::Move),
            Ask::Play(solution.line()[0]),
            Ask::Play(solution.line()[2]),
            Ask::Solution,
            Ask::Solution,
            Ask::Retry,
        ];
        for (n, ask) in (10..).zip(steps) {
            let id = format!("r-{n}");
            let now = store.puzzle_match("me", &match_id).unwrap().unwrap();
            let now = now.now().unwrap();
            let sent = (match_id.as_str(), now.rev, side);
            let send = |store: &mut Store| {
                let mut desk = Desk {
                    store,
                    puzzles: &puzzles,
                    actor: "me",
                    request_id: &id,
                };
                let response = desk.ask(sent, &ask).ok()?;
                Some(encode(&id, &response))
            };
            for write in ["INSERT ON main.puzzle_events", "UPDATE ON main.puzzles"] {
                store.sql(&format!(
                    "CREATE TEMP TRIGGER stop BEFORE {write}
                     BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
                ));
                assert_eq!(send(&mut store), None, "{write}");
                store.sql("DROP TRIGGER stop");
                let after = store.puzzle_match("me", &match_id).unwrap().unwrap();
                assert_eq!(after.now().unwrap(), now);
                assert_eq!(store.progress("me").unwrap()[0].rev, now.rev);
            }
            let given = send(&mut store).unwrap();
            assert_eq!(send(&mut store).unwrap(), given, "once");
        }
        let now = store.puzzle_match("me", &match_id).unwrap().unwrap();
        assert_eq!((now.events.len(), now.now().unwrap().rev), (7, 6));
    }

    /// A record that does not fit the solution, or a solution that nobody can read, is
    /// not a mistake of the player: no try is lost and nothing is taken off.
    #[test]
    fn a_fault_of_the_data_costs_the_player_nothing() {
        let folder = Folder::new("puzzle-fault");
        let mut store = Store::open(&folder.db(), None).unwrap();
        let long = Puzzle::bundled().iter().filter(|p| p.moves > 2);
        // One where the first move and the reply to it could have been others.
        let (puzzle, right, reply, wrong, other) = long
            .filter_map(|puzzle| {
                let solution = puzzle.solution()?;
                let (right, reply) = (solution.line()[0], solution.line()[1]);
                let mut after = puzzle.start();
                let _ = after.play(right).ok()?;
                let other = *after.legal_moves().iter().find(|&&mv| mv != reply)?;
                let wrong = puzzle.start().legal_moves().iter().copied().find(|&mv| {
                    let mut after = puzzle.start();
                    let _ = after.play(mv);
                    solution.stand(&[mv]) == Some(Stand::Missed) && after.play(reply).is_ok()
                })?;
                Some((puzzle, right, reply, wrong, other))
            })
            .next()
            .unwrap();
        let side = puzzle.start().side_to_move();
        let puzzles = Puzzles::bundled();
        let broken = Puzzles::new(|| {
            let mut text = String::new();
            for puzzle in Puzzle::bundled() {
                let line = puzzle.to_string();
                let (most, _) = line.rsplit_once('\t').unwrap();
                text += &format!("{most}\t?\n");
            }
            Puzzle::read(text.leak()).unwrap()
        });
        let select = Request::SelectPuzzle {
            puzzle_id: puzzle.id(),
        };
        let _ = answer(&mut store, &puzzles, "s", &select).unwrap();
        let match_id = store.opened("me", "s").unwrap().unwrap().match_id;
        let code = |store: &mut Store, puzzles: &Puzzles, rev, ask: &Ask| {
            let mut desk = Desk {
                store,
                puzzles,
                actor: "me",
                request_id: "q",
            };
            desk.ask((&match_id, rev, side), ask).err().map(|r| r.code)
        };
        let now = |store: &Store| {
            let record = store.puzzle_match("me", &match_id).unwrap().unwrap();
            record.now().unwrap()
        };
        let hints = [HintLevel::Piece, HintLevel::Move].map(Ask::Hint);

        let before = now(&store);
        for ask in hints
            .iter()
            .chain(&[Ask::Play(right), Ask::Play(wrong), Ask::Solution])
        {
            let refused = code(&mut store, &broken, 0, ask);
            assert_eq!(refused, Some(ErrorCode::Unavailable), "{ask:?}");
            assert_eq!(now(&store), before, "{ask:?}");
        }

        let mut desk = Desk {
            store: &mut store,
            puzzles: &puzzles,
            actor: "me",
            request_id: "first",
        };
        assert!(desk.ask((&match_id, 0, side), &Ask::Play(right)).is_ok());
        for (column, is, was) in [("given", other, reply), ("body", wrong, right)] {
            let replace = |from, to| {
                format!("UPDATE puzzle_events SET {column} = replace({column}, '{from}', '{to}')")
            };
            store.sql(&replace(was, is));
            let before = now(&store);
            assert_eq!((before.rev, before.cap), (1, 100));
            let position = before.snapshot().unwrap();
            let plays = position.legal_moves.iter().copied().map(Ask::Play);
            for ask in plays.chain(hints.clone()) {
                let refused = code(&mut store, &puzzles, 1, &ask);
                assert_eq!(refused, Some(ErrorCode::Unavailable), "{column} {ask:?}");
                assert_eq!(now(&store), before, "{column} {ask:?}");
            }
            store.sql(&replace(is, was));
        }
        // Starting over is the way out.
        store.sql(&format!(
            "UPDATE puzzle_events SET given = replace(given, '{reply}', '{other}')"
        ));
        assert_eq!(code(&mut store, &puzzles, 1, &Ask::Retry), None);
        assert_eq!(now(&store).moves, []);
    }

    /// What is damaged says so, and no other puzzle suffers from it.
    #[test]
    fn damage_stays_where_it_is() {
        let folder = Folder::new("puzzle-damage");
        let puzzles = Puzzles::bundled();
        for damage in [
            "UPDATE puzzle_events SET given = '{}'",
            "UPDATE puzzle_events SET body = 'x'",
            "DELETE FROM puzzle_events",
            "UPDATE puzzle_events SET n = 2",
            "UPDATE puzzles SET fen = 'x' WHERE events = 1",
            "UPDATE puzzles SET difficulty = 'x' WHERE events = 1",
        ] {
            let _ = std::fs::remove_file(folder.db());
            let mut store = Store::open(&folder.db(), None).unwrap();
            for (n, puzzle) in tk_engine::puzzle::Puzzle::bundled()[..2].iter().enumerate() {
                let select = Request::SelectPuzzle {
                    puzzle_id: puzzle.id(),
                };
                let id = format!("s-{n}");
                let _ = answer(&mut store, &puzzles, &id, &select).unwrap();
            }
            let first = store.opened("me", "s-0").unwrap().unwrap().match_id;
            let second = store.opened("me", "s-1").unwrap().unwrap().match_id;
            let side = tk_engine::puzzle::Puzzle::bundled()[0]
                .start()
                .side_to_move();
            let hint = Request::PuzzleHint {
                match_id: first.clone(),
                expected_rev: 0,
                as_side: side,
                level: HintLevel::Piece,
            };
            let _ = answer(&mut store, &puzzles, "h", &hint).unwrap();
            store.sql(damage);
            let read = |match_id: &str| Request::GetSnapshot {
                match_id: match_id.to_owned(),
            };
            assert_eq!(
                answer(&mut store, &puzzles, "g", &read(&first)),
                None,
                "{damage}"
            );
            assert_eq!(answer(&mut store, &puzzles, "h", &hint), None);
            assert!(answer(&mut store, &puzzles, "g", &read(&second)).is_some());
            let saved = store.save("me", &puzzles).unwrap();
            assert_eq!((saved.puzzles, saved.left_out), (1, 1), "{damage}");
        }
    }
}
