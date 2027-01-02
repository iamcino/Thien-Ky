//! Matches, studies and puzzles as a text that their player can keep somewhere else
//! and load back. The first line says what the file is and how much it holds; then
//! comes one line of JSON for each match, each study and each puzzle.
//!
//! Such a file has been out of the Host's hands. So every line is read strictly
//! and played through, and nothing in it can change or remove what is stored.
use std::{collections::HashSet, time::Duration};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use tk_engine::Rating;
use tk_protocol::{Clock, Move, Outcome, Side};

use crate::{
    game::{self, Cause, Change, Match},
    puzzle::{
        file::{self, SavedPuzzle},
        Puzzles,
    },
    service::{first_seats, judge, machine_declines, machine_plays, study_row},
    store::{self, int, Event, MatchRow, Seats, Store, StoreError, StudyRow},
    wire::{self, ClaimResult, ClockSample, Fields, Settings, MAX_SAFE},
};

const FORMAT: &str = "thien-ky-saved";
/// Since the second version there can be puzzles. A file without any is still written
/// as the first, which older Hosts can read.
const VERSION: u64 = 2;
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
    /// Puzzles that were opened, solved or not.
    pub puzzles: usize,
    /// How many are not in it: nobody could load them back, because they are
    /// damaged, somebody else has acted in them too, or the catalogue has the
    /// puzzle no more.
    pub left_out: usize,
}

/// What became of a file, by the IDs in it. Everything is in exactly one place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    pub matches: Sorted,
    /// A study never changes, so none is ever `continued`.
    pub studies: Sorted,
    /// By the IDs of their matches, not of the puzzles.
    pub puzzles: Sorted,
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

pub(crate) enum Fate {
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
    Puzzle(Box<SavedPuzzle>),
}

impl Store {
    /// Everything that `actor` has created, as last written.
    pub fn save(&self, actor: &str, puzzles: &Puzzles) -> Result<Saving, StoreError> {
        let mut lines = String::new();
        let mut counts = [0, 0, 0, 0];
        // What does not come back from its line as it was would be lost in the file.
        let mut put = |kind: usize, line: Option<String>| {
            let good = line.filter(|line| read(line, actor, Some(puzzles)).is_some());
            counts[if good.is_some() { kind } else { 3 }] += 1;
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
        let mut query = self
            .0
            .prepare("SELECT id FROM puzzles WHERE actor = ?1 ORDER BY rowid")?;
        let ids = query.query_map([actor], |r| r.get::<_, String>(0))?;
        for id in ids {
            put(2, file::write(&self.0, &id?).ok().flatten());
        }
        let [matches, studies, opened, left_out] = counts;
        let mut first = json!({
            "format": FORMAT, "version": 1, "matches": matches, "studies": studies,
        });
        if opened > 0 {
            first["version"] = json!(VERSION);
            first["puzzles"] = json!(opened);
            first["catalog"] = json!(puzzles.version());
        }
        Ok(Saving {
            text: format!("{first}\n{lines}"),
            matches,
            studies,
            puzzles: opened,
            left_out,
        })
    }

    /// Adds what is missing here, for `actor`, in one transaction.
    pub fn load_saved(
        &mut self,
        actor: &str,
        text: &str,
        puzzles: &Puzzles,
    ) -> Result<Loaded, StoreError> {
        let mut lines = text.lines();
        let (promised, version) = read_first(lines.next().unwrap_or_default())?;
        let puzzles = (version >= 2).then_some(puzzles);
        let tx = self.0.transaction()?;
        let mut loaded = Loaded::default();
        let mut seen = 0;
        for line in lines.filter(|line| !line.trim().is_empty()) {
            seen += 1;
            match read(line, actor, puzzles) {
                Some(Saved::Match(m)) => {
                    let fate = load_match(&tx, actor, &m)?;
                    loaded.matches.put(m.id, fate);
                }
                Some(Saved::Study(s)) => {
                    let fate = load_study(&tx, actor, &s)?;
                    loaded.studies.put(s.row.id, fate);
                }
                Some(Saved::Puzzle(p)) => {
                    let fate = file::load(&tx, actor, &p)?;
                    loaded.puzzles.put(p.id().to_owned(), fate);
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

/// How many lines should follow, and the version.
fn read_first(line: &str) -> Result<(u64, u64), StoreError> {
    let first = wire::strict::parse(line.as_bytes()).and_then(Fields::of);
    let mut f = first.ok_or(StoreError::NotSaved)?;
    if f.text("format").as_deref() != Some(FORMAT) {
        return Err(StoreError::NotSaved);
    }
    // Whatever a newer version says besides, it has to say that it is newer.
    let version = match f.uint("version", MAX_SAFE) {
        Some(version @ 1..=VERSION) => version,
        Some(version) if version > VERSION => return Err(StoreError::SavedByNewer),
        _ => return Err(StoreError::NotSaved),
    };
    let count = f
        .uint("matches", MAX_COUNT)
        .zip(f.uint("studies", MAX_COUNT));
    let (matches, studies) = count.ok_or(StoreError::NotSaved)?;
    let mut puzzles = 0;
    if version >= 2 {
        let count = f.uint("puzzles", MAX_COUNT).zip(f.id("catalog"));
        puzzles = count.ok_or(StoreError::NotSaved)?.0;
    }
    f.end().ok_or(StoreError::NotSaved)?;
    Ok((matches + studies + puzzles, version))
}

/// Without `puzzles` there cannot be any.
fn read(line: &str, actor: &str, puzzles: Option<&Puzzles>) -> Option<Saved> {
    let mut line = Fields::of(wire::strict::parse(line.as_bytes())?)?;
    let saved = if let Some(mut f) = line.object("match") {
        let m = read_match(&mut f, actor)?;
        f.end()?;
        Saved::Match(m)
    } else if let Some(mut f) = line.object("puzzle") {
        let p = file::read(&mut f, puzzles?)?;
        f.end()?;
        Saved::Puzzle(Box::new(p))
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
    let id = f.id("id").filter(|id| !id.starts_with(wire::ATTEMPT))?;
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
    // The Host will read it like this, and it has to be what was played.
    let m = Match::restore(&id, &row, &events, Duration::ZERO)?;
    let played = play_again(&id, &row, &events)?;
    (m.game() == played.game()).then_some(SavedMatch {
        id,
        request_id,
        row,
        events,
    })
}

/// Plays the match once more from its first event, every command under the
/// rules that the Host goes by, also what was taken back later. `None` unless
/// that gives exactly these events. Then each request has its receipt, too.
fn play_again(id: &str, row: &MatchRow, events: &[Event]) -> Option<Match> {
    let (first, later) = events.split_first()?;
    let mut m = Match::new(id.to_owned(), row.settings, Duration::ZERO);
    if !creates(&row.settings, &first.body)? {
        return None;
    }
    let expected = m.event(cause(first), Change::default());
    if !same_but_number(&expected, first) {
        return None;
    }
    let mut now = Duration::ZERO;
    let mut number = first.clock.map(|c| c.seq);
    for event in later {
        // When it happened is not written down, only what the clock showed after
        // it. At no cost in time it would have shown this much more.
        let running = m.running();
        let mut next = step(&m, event, now)?;
        let left = |e: &Event| {
            let clock = e.clock.map(|c| c.clock)?;
            Some(match running? {
                Side::White => clock.white_ms,
                Side::Black => clock.black_ms,
            })
        };
        let spent = match left(&next.1).zip(left(event)) {
            Some((most, left)) => Duration::from_millis(most.checked_sub(left)?),
            None => Duration::ZERO,
        };
        if spent > Duration::ZERO {
            now += spent;
            next = step(&m, event, now)?;
        }
        if !same_but_number(&next.1, event) {
            return None;
        }
        let last = number;
        number = event.clock.map(|c| c.seq);
        if last >= number && number.is_some() {
            return None;
        }
        m = next.0;
    }
    // The match goes on from `left`, which is the last clock or a later look at it.
    let last = events.last()?.clock;
    if number.is_some_and(|n| n >= row.seq_reserved) || number.is_none() && row.seq_reserved > 0 {
        return None;
    }
    let goes_on = match (last, row.left) {
        (None, None) => true,
        (Some(ClockSample { clock, .. }), Some((white, black))) => {
            let fits = |side, now: u64, then: u64| {
                now == then || now < then && clock.running == Some(side)
            };
            fits(Side::White, white, clock.white_ms) && fits(Side::Black, black, clock.black_ms)
        }
        _ => false,
    };
    goes_on.then_some(m)
}

/// The match after `event`, if that came at `now`, and what would be stored.
fn step(m: &Match, event: &Event, now: Duration) -> Option<(Match, Event)> {
    let body = wire::strict::parse(event.body.as_bytes()).and_then(Fields::of)?;
    let (mut next, change) = match event.actor {
        Some(_) => sent(m, body, &event.body, now)?,
        None => done_by_host(m, body, event.mv, now)?,
    };
    let expected = next.next_event(cause(event), change);
    Some((next, expected))
}

fn sent(m: &Match, mut body: Fields, text: &str, now: Duration) -> Option<(Match, Change)> {
    let rev = body.uint("expected_rev", MAX_SAFE)?;
    let side = body.side("as_side")?;
    let command = wire::command_from(body.object("command")?)?;
    body.end()?;
    // A request sent again is compared with the text.
    let written = wire::command_payload(rev, side, &command).to_string();
    if written != text {
        return None;
    }
    judge(m, first_seats(&m.settings), (rev, side, &command), now).ok()
}

fn done_by_host(
    m: &Match,
    mut body: Fields,
    mv: Option<Move>,
    now: Duration,
) -> Option<(Match, Change)> {
    let next = match body.text("type")?.as_str() {
        "flag_fall" => {
            let mut next = m.clone();
            next.charge(now);
            let _ = next.flag()?;
            (next, Change::default())
        }
        "machine_declines_draw" => machine_declines(m, now)?,
        "machine_move" => {
            let _ = body.text("model_id")?;
            let _ = body.uint("nodes", u64::MAX)?;
            let _ = body.uint("depth", u64::from(u16::MAX))?;
            match body.take("strength")? {
                Value::Null => {}
                points => drop(store::strength(points.as_i64()?)?),
            }
            machine_plays(m, mv?, now)?
        }
        _ => return None,
    };
    body.end()?;
    Some(next)
}

/// Whether the Host can have written this body of a first event. Not by its
/// text: reading a number with decimals and writing it again can change the last
/// of them.
fn creates(settings: &Settings, body: &str) -> Option<bool> {
    let rating = match settings.machine_side() {
        None => Rating::default(),
        Some(_) => game::created_with(body)?,
    };
    let body: Value = serde_json::from_str(body).ok()?;
    let mut expected: Value = serde_json::from_str(&game::creation(settings, rating)).ok()?;
    if settings.machine_side().is_some() {
        let points = &body["rating"]["points"];
        if points.as_f64() != Some(rating.exact()) {
            return None;
        }
        expected["rating"]["points"] = points.clone();
    }
    Some(body == expected)
}

fn cause(event: &Event) -> Cause<'_> {
    Cause {
        actor: event.actor.as_deref(),
        request_id: event.request_id.as_deref(),
        body: event.body.clone(),
        seats: event.seats,
    }
}

/// Looking at the clock takes a number as well, and nobody knows how often
/// somebody looked.
fn same_but_number(expected: &Event, event: &Event) -> bool {
    let mut expected = expected.clone();
    if let Some((clock, real)) = expected.clock.as_mut().zip(event.clock) {
        clock.seq = real.seq;
    }
    expected == *event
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
