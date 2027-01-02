//! Puzzles in a file of saved matches, see `saved.rs`. One line for each puzzle that
//! the player has opened, with everything that happened to it. Points are not in it:
//! they follow from that.
use std::collections::HashSet;

use rusqlite::Connection;
use serde_json::{json, Value};

use super::{
    attempt::{info, Ask, Attempt, Given},
    catalogue::Puzzles,
    table::{self, Event},
};
use crate::{
    saved::Fate,
    store::StoreError,
    wire::{self, Fields, Source, ATTEMPT},
};

/// What the Host writes into an event is shorter, also a whole solution.
const MAX_TEXT: usize = 1024;

pub(crate) struct SavedPuzzle {
    /// As it stands after all events.
    attempt: Attempt,
    events: Vec<Event>,
    opens: Vec<(String, u64)>,
}

impl SavedPuzzle {
    pub fn id(&self) -> &str {
        &self.attempt.id
    }
}

/// `None` if it cannot be read, or has no beginning.
pub(crate) fn write(db: &Connection, id: &str) -> Result<Option<String>, StoreError> {
    let Some((_, record)) = table::record(db, id)? else {
        return Ok(None);
    };
    let puzzle = &record.info;
    let events = record
        .events
        .iter()
        .map(|e| json!([e.request_id, e.body, e.given]));
    let line = json!({"puzzle": {
        "id": id,
        "puzzle_id": puzzle.puzzle_id,
        "fen": puzzle.fen,
        "mate_in": puzzle.mate_in,
        "difficulty": wire::difficulty(puzzle.difficulty),
        "sources": puzzle.sources.iter().map(|&s| wire::source(s)).collect::<Vec<_>>(),
        "opened": table::opens(db, id)?.iter().map(|(r, n)| json!([r, n])).collect::<Vec<_>>(),
        "events": events.collect::<Vec<_>>(),
    }});
    Ok(Some(line.to_string()))
}

/// Plays it through once more, every request under the rules that the Host goes by.
/// `None` unless that puzzle is in the catalogue and all of this can have happened.
pub(crate) fn read(f: &mut Fields, puzzles: &Puzzles) -> Option<SavedPuzzle> {
    let id = f.text("id").filter(|id| wire::is_id_after(ATTEMPT, id))?;
    let puzzle_id = f.text("puzzle_id")?;
    let mut puzzle = info(&puzzle_id, puzzles.get(&puzzle_id)?);
    let same = f.text("fen")? == puzzle.fen
        && f.uint("mate_in", 9)? == u64::from(puzzle.mate_in)
        && f.text("difficulty")? == wire::difficulty(puzzle.difficulty);
    // Since then somebody else may have found it, too.
    let sources = f.take("sources")?;
    let sources: Vec<Source> = sources
        .as_array()?
        .iter()
        .map(|s| wire::source_from(s.as_str()?))
        .collect::<Option<_>>()?;
    let known = puzzle.sources.iter().filter(|s| sources.contains(s));
    if !same || sources.is_empty() || !known.eq(&sources) {
        return None;
    }
    puzzle.sources = sources;
    let proof = puzzles.proof(&puzzle_id, &puzzle.fen, puzzle.mate_in, puzzle.difficulty)?;
    let mut attempt = Attempt::new(id, puzzle);
    let mut requests = HashSet::new();
    let mut events = Vec::new();
    for event in f.take("events")?.as_array()? {
        let event = read_event(event)?;
        let (at, ask) = Ask::read(&event.body)?;
        let given = Given::read(&event.given)?;
        if !requests.insert(event.request_id.clone()) || !attempt.may_give(&proof, at, &ask, &given)
        {
            return None;
        }
        attempt.take(&ask, &given);
        events.push(event);
    }
    // All of it has to be fit to be seen.
    let _ = attempt.snapshot()?;
    let mut requests = HashSet::new();
    let mut opens: Vec<(String, u64)> = Vec::new();
    for open in f.take("opened")?.as_array()? {
        let [request_id, after] = &open.as_array()?[..] else {
            return None;
        };
        let request_id = request_id.as_str().filter(|id| wire::is_id(id))?;
        let after = after.as_u64().filter(|&n| n <= events.len() as u64)?;
        let before = opens.last().map_or(0, |(_, n)| *n);
        // The first request made the match, so nothing can have happened by then.
        if !requests.insert(request_id.to_owned())
            || after < before
            || opens.is_empty() && after > 0
        {
            return None;
        }
        opens.push((request_id.to_owned(), after));
    }
    (!opens.is_empty()).then_some(SavedPuzzle {
        attempt,
        events,
        opens,
    })
}

fn read_event(event: &Value) -> Option<Event> {
    let [request_id, body, given] = &event.as_array()?[..] else {
        return None;
    };
    let text = |value: &Value| {
        let text = value.as_str().filter(|text| text.len() <= MAX_TEXT)?;
        Some(text.to_owned())
    };
    Some(Event {
        request_id: text(request_id).filter(|id| wire::is_id(id))?,
        body: text(body)?,
        given: text(given)?,
    })
}

/// Like a match: this only ever adds.
pub(crate) fn load(db: &Connection, actor: &str, p: &SavedPuzzle) -> Result<Fate, StoreError> {
    let id = p.id();
    let mut missing = Vec::new();
    for (request_id, after) in &p.opens {
        match table::opened(db, actor, request_id)? {
            None => missing.push((request_id, *after)),
            Some(known) if known.match_id == id && known.events == *after => {}
            Some(_) => return Ok(Fate::Different),
        }
    }
    let (known, fate) = match table::id_for(db, actor, &p.attempt.puzzle.puzzle_id)? {
        // Two histories of one puzzle are not put together: no points twice, and no
        // solution that was never seen.
        Some(other) if other != id => return Ok(Fate::Different),
        Some(_) => {
            // What cannot be read here is no reason to write over it.
            let Ok(Some((_, here))) = table::record(db, id) else {
                return Ok(Fate::Different);
            };
            if here.events.iter().zip(&p.events).any(|(a, b)| a != b) {
                return Ok(Fate::Different);
            }
            if p.events.len() <= here.events.len() {
                return Ok(Fate::Known);
            }
            (here.events.len(), Fate::Continued)
        }
        None if table::exists(db, id)? => return Ok(Fate::Different),
        None => {
            table::insert(db, actor, &p.attempt, 0)?;
            (0, Fate::Added)
        }
    };
    for (event, n) in p.events.iter().zip(1..).skip(known) {
        table::insert_event(db, id, n, event)?;
    }
    table::sum_up(db, &p.attempt, known as u64, p.events.len() as u64)?;
    for (request_id, after) in missing {
        table::insert_open(db, actor, request_id, id, after)?;
    }
    Ok(fate)
}
