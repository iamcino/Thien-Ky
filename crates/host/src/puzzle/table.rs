//! What is stored about puzzles, see `schema_v2.sql`.
use rusqlite::{params, Connection, OptionalExtension};

use super::attempt::{Ask, Attempt, Given};
use crate::{
    store::{self, int, Store, StoreError},
    wire::{self, PuzzleInfo, Source},
};

type Result<T> = std::result::Result<T, StoreError>;

/// What one player has reached at one puzzle.
pub(crate) struct Progress {
    pub match_id: String,
    pub puzzle_id: String,
    pub rev: u64,
    pub attempts: u64,
    pub solved: bool,
    pub best_points: u32,
    pub revealed: bool,
}

/// A request that was carried out, as it is written down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub request_id: String,
    pub body: String,
    pub given: String,
}

/// Everything that has happened at one puzzle.
pub(crate) struct Record {
    pub info: PuzzleInfo,
    pub id: String,
    pub events: Vec<Event>,
}

/// An earlier request that opened a puzzle.
pub(crate) struct Opened {
    pub match_id: String,
    /// How many events there were then.
    pub events: u64,
}

impl Record {
    /// As it was after that many events.
    pub fn after(&self, events: usize) -> Result<(Attempt, Option<Given>)> {
        self.replay(events).ok_or_else(|| damaged(&self.id))
    }

    pub fn now(&self) -> Result<Attempt> {
        Ok(self.after(self.events.len())?.0)
    }

    /// The last thing given comes with it.
    fn replay(&self, events: usize) -> Option<(Attempt, Option<Given>)> {
        let mut attempt = Attempt::new(self.id.clone(), self.info.clone());
        let mut last = None;
        for event in self.events.get(..events)? {
            let (_, ask) = Ask::read(&event.body)?;
            let given = Given::read(&event.given)?;
            attempt.take(&ask, &given);
            last = Some(given);
        }
        Some((attempt, last))
    }
}

pub(crate) fn damaged(id: &str) -> StoreError {
    StoreError::Damaged(format!("{id} cannot be replayed"))
}

impl Store {
    pub(crate) fn progress(&self, actor: &str) -> Result<Vec<Progress>> {
        let mut rows = self.0.prepare(
            "SELECT id, puzzle_id, rev, attempts, solved, best_points, revealed
             FROM puzzles WHERE actor = ?1",
        )?;
        let rows = rows.query_map([actor], |r| {
            Ok(Progress {
                match_id: r.get(0)?,
                puzzle_id: r.get(1)?,
                rev: store::uint(r, 2)?,
                attempts: store::uint(r, 3)?,
                solved: r.get(4)?,
                best_points: r.get(5)?,
                revealed: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Somebody else's answers like one that is not there.
    pub(crate) fn puzzle_match(&self, actor: &str, id: &str) -> Result<Option<Record>> {
        Ok(record(&self.0, id)?
            .filter(|(owner, _)| owner == actor)
            .map(|(_, record)| record))
    }

    /// The player's match for this puzzle. There is at most one.
    pub(crate) fn match_for(&self, actor: &str, puzzle_id: &str) -> Result<Option<Record>> {
        match id_for(&self.0, actor, puzzle_id)? {
            Some(id) => self.puzzle_match(actor, &id),
            None => Ok(None),
        }
    }

    pub(crate) fn opened(&self, actor: &str, request_id: &str) -> Result<Option<Opened>> {
        opened(&self.0, actor, request_id)
    }

    pub(crate) fn create_puzzle(
        &mut self,
        actor: &str,
        request_id: &str,
        attempt: &Attempt,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        insert(&tx, actor, attempt, 0)?;
        insert_open(&tx, actor, request_id, &attempt.id, 0)?;
        Ok(tx.commit()?)
    }

    pub(crate) fn open_again(
        &mut self,
        actor: &str,
        request_id: &str,
        id: &str,
        events: u64,
    ) -> Result<()> {
        insert_open(&self.0, actor, request_id, id, events)
    }

    /// The event, where it led and the receipt in one transaction. Fails without a
    /// trace unless there are exactly `n - 1` events.
    pub(crate) fn commit_puzzle(&mut self, n: u64, event: &Event, after: &Attempt) -> Result<()> {
        let tx = self.0.transaction()?;
        insert_event(&tx, &after.id, n, event)?;
        sum_up(&tx, after, n - 1, n)?;
        Ok(tx.commit()?)
    }
}

pub(crate) fn id_for(db: &Connection, actor: &str, puzzle_id: &str) -> Result<Option<String>> {
    let id = "SELECT id FROM puzzles WHERE actor = ?1 AND puzzle_id = ?2";
    let id = db.query_row(id, [actor, puzzle_id], |r| r.get(0));
    Ok(id.optional()?)
}

/// Whoever it belongs to.
pub(crate) fn exists(db: &Connection, id: &str) -> Result<bool> {
    let mut query = db.prepare("SELECT 1 FROM puzzles WHERE id = ?1")?;
    Ok(query.exists([id])?)
}

pub(crate) fn opened(db: &Connection, actor: &str, request_id: &str) -> Result<Option<Opened>> {
    let row = db.query_row(
        "SELECT match_id, events FROM puzzle_opens WHERE actor = ?1 AND request_id = ?2",
        [actor, request_id],
        |r| {
            Ok(Opened {
                match_id: r.get(0)?,
                events: store::uint(r, 1)?,
            })
        },
    );
    Ok(row.optional()?)
}

/// All requests that opened this match, and after how many events.
pub(crate) fn opens(db: &Connection, id: &str) -> Result<Vec<(String, u64)>> {
    let mut rows = db.prepare(
        "SELECT request_id, events FROM puzzle_opens WHERE match_id = ?1 ORDER BY events, request_id",
    )?;
    let rows = rows.query_map([id], |r| Ok((r.get(0)?, store::uint(r, 1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The match and whose it is.
pub(crate) fn record(db: &Connection, id: &str) -> Result<Option<(String, Record)>> {
    let row = db
        .query_row(
            "SELECT actor, puzzle_id, fen, mate_in, difficulty, sources, events
             FROM puzzles WHERE id = ?1",
            [id],
            |r| {
                let fen: String = r.get(2)?;
                let side = store::parsed(r, 2, |fen| {
                    Some(tk_rules::Position::from_fen(fen).ok()?.side_to_move())
                })?;
                let info = PuzzleInfo {
                    puzzle_id: r.get(1)?,
                    fen,
                    solver_side: side,
                    mate_in: r.get(3)?,
                    difficulty: store::parsed(r, 4, wire::difficulty_from)?,
                    sources: store::parsed(r, 5, read_sources)?,
                };
                Ok((r.get::<_, String>(0)?, info, store::uint(r, 6)?))
            },
        )
        .optional()?;
    let Some((actor, info, count)) = row else {
        return Ok(None);
    };
    let mut rows = db.prepare(
        "SELECT n, request_id, body, given FROM puzzle_events WHERE match_id = ?1 ORDER BY n",
    )?;
    let rows = rows.query_map([id], |r| {
        let event = Event {
            request_id: r.get(1)?,
            body: r.get(2)?,
            given: r.get(3)?,
        };
        Ok((store::uint(r, 0)?, event))
    })?;
    let rows: Vec<(u64, Event)> = rows.collect::<rusqlite::Result<_>>()?;
    let whole = rows.len() as u64 == count && rows.iter().zip(1..).all(|((n, _), at)| *n == at);
    if !whole {
        return Err(damaged(id));
    }
    let record = Record {
        info,
        id: id.to_owned(),
        events: rows.into_iter().map(|(_, event)| event).collect(),
    };
    Ok(Some((actor, record)))
}

pub(crate) fn insert(db: &Connection, actor: &str, a: &Attempt, events: u64) -> Result<()> {
    let sources: Vec<&str> = a.puzzle.sources.iter().map(|&s| wire::source(s)).collect();
    db.execute(
        "INSERT INTO puzzles VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            a.id,
            actor,
            a.puzzle.puzzle_id,
            a.puzzle.fen,
            a.puzzle.mate_in,
            wire::difficulty(a.puzzle.difficulty),
            sources.join(" "),
            int(a.rev),
            int(events),
            int(a.number),
            a.solved_before,
            a.best_points,
            a.shown.is_some(),
        ],
    )?;
    Ok(())
}

/// Writes where `a` stands now, after `events` and no longer after `before`.
pub(crate) fn sum_up(db: &Connection, a: &Attempt, before: u64, events: u64) -> Result<()> {
    let updated = db.execute(
        "UPDATE puzzles SET rev = ?2, events = ?3, attempts = ?4, solved = ?5,
                best_points = ?6, revealed = ?7 WHERE id = ?1 AND events = ?8",
        params![
            a.id,
            int(a.rev),
            int(events),
            int(a.number),
            a.solved_before,
            a.best_points,
            a.shown.is_some(),
            int(before),
        ],
    )?;
    if updated != 1 {
        let what = format!("{} does not have {before} events", a.id);
        return Err(StoreError::Damaged(what));
    }
    Ok(())
}

pub(crate) fn insert_event(db: &Connection, id: &str, n: u64, e: &Event) -> Result<()> {
    db.execute(
        "INSERT INTO puzzle_events VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, int(n), e.request_id, e.body, e.given],
    )?;
    Ok(())
}

pub(crate) fn insert_open(
    db: &Connection,
    actor: &str,
    request_id: &str,
    id: &str,
    events: u64,
) -> Result<()> {
    db.execute(
        "INSERT INTO puzzle_opens VALUES (?1, ?2, ?3, ?4)",
        params![actor, request_id, id, int(events)],
    )?;
    Ok(())
}

fn read_sources(text: &str) -> Option<Vec<Source>> {
    text.split(' ').map(wire::source_from).collect()
}
