//! Matches and studies as a text that their player can keep somewhere else and
//! load back. The first line says what the file is and how much it holds; then
//! comes one line of JSON for each match and each study.
//!
//! Such a file has been out of the Host's hands. So every line is read strictly
//! and played through, and nothing in it can change or remove what is stored.
use std::{collections::HashSet, time::Duration};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use tk_protocol::{Clock, Outcome, Side};

use crate::{
    game::Match,
    service::{first_seats, study_row},
    store::{self, int, Event, MatchRow, Seats, Store, StoreError, StudyRow},
    wire::{self, ClaimResult, ClockSample, Fields, MAX_SAFE},
};

const FORMAT: &str = "thien-ky-saved";
const VERSION: u64 = 1;
/// Far more than any clock shows, and far from where adding to it could go wrong.
const MAX_COUNT: u64 = 1 << 40;
/// No game is this long, and it fits a `usize` everywhere.
const MAX_UNDONE: u64 = 1 << 20;
/// What the Host writes into an event is much shorter.
const MAX_BODY: usize = 4096;

/// A file of saved matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saving {
    pub text: String,
    pub matches: usize,
    pub studies: usize,
    /// How many are not in it: nobody could load them back, because they are
    /// damaged or somebody else has acted in them too.
    pub left_out: usize,
}

/// What became of a file, by the IDs in it. Everything is in exactly one place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    pub matches: Sorted,
    /// A study never changes, so none is ever `continued`.
    pub studies: Sorted,
    /// How many were damaged or missing. The others are loaded all the same.
    pub unreadable: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sorted {
    /// Was not there and is now.
    pub added: Vec<String>,
    /// Was there up to some revision; the file knew how it went on.
    pub continued: Vec<String>,
    /// Was there already, just as far or farther. Nothing has changed.
    pub known: Vec<String>,
    /// Something else is stored under this ID. That stayed as it was, and what
    /// the file says is only in the file.
    pub different: Vec<String>,
}

enum Fate {
    Added,
    Continued,
    Known,
    Different,
}

impl Sorted {
    fn put(&mut self, id: String, fate: Fate) {
        let place = match fate {
            Fate::Added => &mut self.added,
            Fate::Continued => &mut self.continued,
            Fate::Known => &mut self.known,
            Fate::Different => &mut self.different,
        };
        place.push(id);
    }
}

struct SavedMatch {
    id: String,
    request_id: String,
    row: MatchRow,
    events: Vec<Event>,
}

struct SavedStudy {
    request_id: String,
    row: StudyRow,
}

enum Saved {
    Match(SavedMatch),
    Study(SavedStudy),
}

impl Store {
    /// Everything that `actor` has created, as last written.
    pub fn save(&self, actor: &str) -> Result<Saving, StoreError> {
        let mut lines = String::new();
        let mut counts = [0, 0, 0];
        // What does not come back from its line as it was would be lost in the file.
        let mut put = |kind: usize, line: Option<String>| {
            let good = line.filter(|line| read(line, actor).is_some());
            counts[if good.is_some() { kind } else { 2 }] += 1;
            if let Some(line) = good {
                lines.push_str(&line);
                lines.push('\n');
            }
        };
        let mut query = self.0.prepare(
            "SELECT id, request_id, EXISTS
                 (SELECT 1 FROM events WHERE match_id = id AND actor <> ?1)
             FROM matches WHERE creator = ?1 ORDER BY rowid",
        )?;
        let matches = query.query_map([actor], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for row in matches {
            let (id, request_id, others): (String, String, bool) = row?;
            let row = store::load(&self.0, &id).ok().flatten().filter(|_| !others);
            put(
                0,
                row.and_then(|row| {
                    let events = store::events(&self.0, &id, row.rev).ok()?;
                    Some(write_match(&id, &request_id, &row, &events))
                }),
            );
        }
        let mut query = self
            .0
            .prepare("SELECT id, request_id, pgn FROM studies WHERE actor = ?1 ORDER BY rowid")?;
        let studies = query.query_map([actor], |r| {
            let (id, request_id, pgn): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(json!({"study": {"id": id, "request_id": request_id, "pgn": pgn}}))
        })?;
        for study in studies {
            put(1, Some(study?.to_string()));
        }
        let [matches, studies, left_out] = counts;
        let first = json!({
            "format": FORMAT, "version": VERSION, "matches": matches, "studies": studies,
        });
        Ok(Saving {
            text: format!("{first}\n{lines}"),
            matches,
            studies,
            left_out,
        })
    }

    /// Adds what is missing here, for `actor`, in one transaction.
    pub fn load_saved(&mut self, actor: &str, text: &str) -> Result<Loaded, StoreError> {
        let mut lines = text.lines();
        let promised = read_first(lines.next().unwrap_or_default())?;
        let tx = self.0.transaction()?;
        let mut loaded = Loaded::default();
        let mut seen = 0;
        for line in lines.filter(|line| !line.trim().is_empty()) {
            seen += 1;
            match read(line, actor) {
                Some(Saved::Match(m)) => {
                    let fate = load_match(&tx, actor, &m)?;
                    loaded.matches.put(m.id, fate);
                }
                Some(Saved::Study(s)) => {
                    let fate = load_study(&tx, actor, &s)?;
                    loaded.studies.put(s.row.id, fate);
                }
                None => loaded.unreadable += 1,
            }
        }
        loaded.unreadable += promised.saturating_sub(seen);
        tx.commit()?;
        Ok(loaded)
    }
}

fn load_match(db: &Connection, actor: &str, m: &SavedMatch) -> Result<Fate, StoreError> {
    let left = m.row.left.unzip();
    let owner: Option<String> = db
        .query_row("SELECT creator FROM matches WHERE id = ?1", [&m.id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(owner) = owner else {
        let request = "SELECT 1 FROM matches WHERE creator = ?1 AND request_id = ?2";
        if db.prepare(request)?.exists([actor, &m.request_id])? {
            return Ok(Fate::Different);
        }
        db.execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                m.id,
                actor,
                m.request_id,
                wire::settings(&m.row.settings).to_string(),
                int(m.row.rev),
                left.0.map(int),
                left.1.map(int),
                int(m.row.seq_reserved),
            ],
        )?;
        store::set_seats(db, &m.id, actor, first_seats(&m.row.settings))?;
        for event in &m.events {
            store::insert_event(db, &m.id, event)?;
        }
        return Ok(Fate::Added);
    };
    if owner != actor {
        return Ok(Fate::Different);
    }
    // What cannot be read here is no reason to write over it.
    let Ok(Some(row)) = store::load(db, &m.id) else {
        return Ok(Fate::Different);
    };
    let Ok(stored) = store::events(db, &m.id, row.rev) else {
        return Ok(Fate::Different);
    };
    let same = stored.iter().zip(&m.events).all(|(a, b)| same(a, b));
    if row.settings != m.row.settings || !same || stored.len() as u64 != row.rev + 1 {
        return Ok(Fate::Different);
    }
    let more = m.events.get(stored.len()..).unwrap_or_default();
    if more.is_empty() {
        return Ok(Fate::Known);
    }
    for event in more {
        store::insert_event(db, &m.id, event)?;
    }
    // Numbers of clock samples only ever grow, whichever side gave out more.
    db.execute(
        "UPDATE matches SET rev = ?2, white_ms = ?3, black_ms = ?4,
                seq_reserved = max(seq_reserved, ?5) WHERE id = ?1",
        params![
            m.id,
            int(m.row.rev),
            left.0.map(int),
            left.1.map(int),
            int(m.row.seq_reserved),
        ],
    )?;
    Ok(Fate::Continued)
}

/// Seats can change afterwards, and a file does not tell them.
fn same(a: &Event, b: &Event) -> bool {
    let b = Event {
        seats: a.seats,
        ..b.clone()
    };
    *a == b
}

fn load_study(db: &Connection, actor: &str, s: &SavedStudy) -> Result<Fate, StoreError> {
    let stored: Option<(String, String)> = db
        .query_row(
            "SELECT actor, pgn FROM studies WHERE id = ?1 OR (actor = ?2 AND request_id = ?3)
             ORDER BY id <> ?1",
            params![s.row.id, actor, s.request_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match stored {
        None => {
            store::add_study(db, actor, &s.request_id, &s.row)?;
            Ok(Fate::Added)
        }
        Some((owner, pgn)) if owner == actor && pgn == s.row.pgn => Ok(Fate::Known),
        Some(_) => Ok(Fate::Different),
    }
}

fn write_match(id: &str, request_id: &str, row: &MatchRow, events: &[Event]) -> String {
    json!({"match": {
        "id": id,
        "request_id": request_id,
        "settings": wire::settings(&row.settings),
        "left": row.left.map(|(white, black)| json!([white, black])),
        "samples": row.seq_reserved,
        "events": events.iter().map(write_event).collect::<Vec<_>>(),
    }})
    .to_string()
}

/// Only what is not as usual, because most events are a move and nothing else.
/// The revision is the place in the list.
fn write_event(e: &Event) -> Value {
    let mut out = Map::new();
    let mut put = |name: &str, value: Value| out.insert(name.to_owned(), value);
    put("body", json!(e.body));
    if e.actor.is_none() {
        put("by_host", json!(true));
    }
    if let Some(request_id) = &e.request_id {
        put("request_id", json!(request_id));
    }
    if let Some(claim) = e.claim {
        put("claim", json!(wire::claim_result(claim)));
    }
    if e.undone > 0 {
        put("undone", json!(e.undone));
    }
    if let Some(mv) = e.mv {
        put("move", json!(mv.to_string()));
    }
    if let Some(side) = e.draw_offer {
        put("draw_offer", json!(wire::side(side)));
    }
    if e.paused {
        put("paused", json!(true));
    }
    match e.outcome {
        None => {}
        Some(Outcome::Draw { reason }) => {
            put("reason", json!(wire::reason(reason)));
        }
        Some(Outcome::Win { winner, reason }) => {
            put("reason", json!(wire::reason(reason)));
            put("winner", json!(wire::side(winner)));
        }
    }
    if let Some(ClockSample { clock: c, seq }) = e.clock {
        let running = c.running.map(wire::side);
        put("clock", json!([c.white_ms, c.black_ms, running, seq]));
    }
    Value::Object(out)
}

/// How many lines should follow.
fn read_first(line: &str) -> Result<u64, StoreError> {
    let first = wire::strict::parse(line.as_bytes()).and_then(Fields::of);
    let mut f = first.ok_or(StoreError::NotSaved)?;
    if f.text("format").as_deref() != Some(FORMAT) {
        return Err(StoreError::NotSaved);
    }
    // Whatever a newer version says besides, it has to say that it is newer.
    match f.uint("version", MAX_SAFE) {
        Some(VERSION) => {}
        Some(version) if version > VERSION => return Err(StoreError::SavedByNewer),
        _ => return Err(StoreError::NotSaved),
    }
    let count = f
        .uint("matches", MAX_COUNT)
        .zip(f.uint("studies", MAX_COUNT));
    let (matches, studies) = count.ok_or(StoreError::NotSaved)?;
    f.end().ok_or(StoreError::NotSaved)?;
    Ok(matches + studies)
}

fn read(line: &str, actor: &str) -> Option<Saved> {
    let mut line = Fields::of(wire::strict::parse(line.as_bytes())?)?;
    let saved = if let Some(mut f) = line.object("match") {
        let m = read_match(&mut f, actor)?;
        f.end()?;
        Saved::Match(m)
    } else {
        let mut f = line.object("study")?;
        let id = f.id("id")?;
        let request_id = f.id("request_id")?;
        let row = study_row(id, f.text("pgn").filter(|pgn| wire::pgn_fits(pgn))?)?;
        f.end()?;
        Saved::Study(SavedStudy { request_id, row })
    };
    line.end()?;
    Some(saved)
}

fn read_match(f: &mut Fields, actor: &str) -> Option<SavedMatch> {
    let id = f.id("id")?;
    let request_id = f.id("request_id")?;
    let settings = wire::settings_from(f.take("settings")?)?;
    let left = match f.take("left")? {
        Value::Null => None,
        left => {
            let [white, black] = &left.as_array()?[..] else {
                return None;
            };
            Some((count(white)?, count(black)?))
        }
    };
    let seq_reserved = f.uint("samples", MAX_COUNT)?;
    let Value::Array(list) = f.take("events")? else {
        return None;
    };
    let seats = first_seats(&settings);
    let events: Vec<Event> = (0..)
        .zip(list)
        .map(|(rev, event)| read_event(rev, event, actor, seats))
        .collect::<Option<_>>()?;
    let mut requests = HashSet::new();
    let fresh = |id: &String| requests.insert(id.clone());
    if !events
        .iter()
        .filter_map(|e| e.request_id.as_ref())
        .all(fresh)
    {
        return None;
    }
    let row = MatchRow {
        settings,
        rev: events.last()?.rev,
        left,
        seq_reserved,
    };
    let m = Match::restore(&id, &row, &events, Duration::ZERO)?;
    // The moves say whose clock runs. Nothing else checks that, because the
    // Host never writes anything else.
    let on_turn = m.game().position().side_to_move();
    let running = (!m.paused() && !m.finished()).then_some(on_turn);
    let clock = events.last()?.clock;
    clock
        .is_none_or(|c| c.clock.running == running)
        .then_some(SavedMatch {
            id,
            request_id,
            row,
            events,
        })
}

fn read_event(rev: u64, event: Value, actor: &str, seats: Seats) -> Option<Event> {
    let mut f = Fields::of(event)?;
    let by_host = f.flag("by_host")?;
    let request_id = f.maybe("request_id", |f, name| f.id(name))?;
    // The Host never asks itself, and whoever creates a match has their
    // request in the match.
    if request_id.is_some() == (by_host || rev == 0) || by_host && rev == 0 {
        return None;
    }
    let body = f.text("body").filter(|body| body.len() <= MAX_BODY)?;
    let _: Map<String, Value> = serde_json::from_str(&body).ok()?;
    let winner = f.maybe("winner", Fields::side)?;
    let reason = f.maybe("reason", |f, name| wire::reason_from(&f.text(name)?))?;
    let outcome = match (winner, reason) {
        (None, None) => None,
        (None, Some(reason)) => Some(Outcome::Draw { reason }),
        (Some(winner), Some(reason)) => Some(Outcome::Win { winner, reason }),
        (Some(_), None) => return None,
    };
    let event = Event {
        rev,
        actor: (!by_host).then(|| actor.to_owned()),
        request_id,
        body,
        claim: f.maybe("claim", |f, name| {
            let name = f.text(name)?;
            [ClaimResult::Accepted, ClaimResult::Rejected]
                .into_iter()
                .find(|&c| wire::claim_result(c) == name)
        })?,
        undone: f
            .maybe("undone", |f, name| f.uint(name, MAX_UNDONE))?
            .unwrap_or(0) as usize,
        mv: f.maybe("move", |f, name| f.text(name)?.parse().ok())?,
        draw_offer: f.maybe("draw_offer", Fields::side)?,
        paused: f.flag("paused")?,
        outcome,
        clock: f.maybe("clock", |f, name| read_clock(&f.take(name)?))?,
        seats: if by_host { Seats::default() } else { seats },
    };
    f.end()?;
    Some(event)
}

fn read_clock(clock: &Value) -> Option<ClockSample> {
    let [white, black, running, seq] = &clock.as_array()?[..] else {
        return None;
    };
    let running: Option<Side> = match running {
        Value::Null => None,
        side => Some(wire::side_from(side.as_str()?)?),
    };
    Some(ClockSample {
        clock: Clock {
            white_ms: count(white)?,
            black_ms: count(black)?,
            running,
        },
        seq: count(seq)?,
    })
}

fn count(n: &Value) -> Option<u64> {
    n.as_u64().filter(|&n| n <= MAX_COUNT)
}
