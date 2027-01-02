//! The SQLite file. One Host process owns it at a time.
use std::{
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{
    params, types::ValueRef, Connection, ErrorCode as Sqlite, OpenFlags, OptionalExtension, Row,
    Rows, Transaction,
};
use tk_engine::{Rating, Strength};
use tk_protocol::{Clock, Move, Outcome, Side};

use crate::{
    game::Match,
    wire::{self, ClaimResult, ClockSample, Settings},
};

/// Seats held in one match, White's and Black's. No entry at all means the
/// match does not exist as far as that actor can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seats {
    pub white: bool,
    pub black: bool,
}

impl Seats {
    pub const BOTH: Self = Self {
        white: true,
        black: true,
    };

    pub fn only(side: Side) -> Self {
        Self {
            white: side == Side::White,
            black: side == Side::Black,
        }
    }

    /// All of these seats except `side`.
    pub(crate) fn without(self, side: Option<Side>) -> Self {
        Self {
            white: self.white && side != Some(Side::White),
            black: self.black && side != Some(Side::Black),
        }
    }

    /// Whether `other` holds no seat that `self` does not hold.
    pub(crate) fn covers(self, other: Self) -> bool {
        (self.white || !other.white) && (self.black || !other.black)
    }

    pub fn holds(self, side: Side) -> bool {
        match side {
            Side::White => self.white,
            Side::Black => self.black,
        }
    }
}

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    /// Another process has this file open.
    InUse,
    /// The file is an SQLite database of some other program.
    NotOurs,
    /// Written by a newer version of the Host.
    TooNew(usize),
    /// SQLite would keep this "file" in memory or delete it on closing.
    NotAFile,
    /// The machine's seat cannot be given to anyone.
    MachineSeat,
    /// Too many changes wait for the Host already. Nothing has happened.
    Busy,
    /// SQLite reports damage, or a stored match cannot be replayed.
    Damaged(String),
    /// The text to load is not a file of saved matches.
    NotSaved,
    /// The file of saved matches comes from a newer version.
    SavedByNewer,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "database: {e}"),
            Self::InUse => f.write_str("another Host has this database open"),
            Self::NotOurs => f.write_str("this file is not a Thiên Kỳ database"),
            Self::TooNew(v) => write!(f, "database version {v} needs a newer Host"),
            Self::NotAFile => f.write_str("the database needs a file name"),
            Self::MachineSeat => f.write_str("this seat belongs to the machine"),
            Self::Busy => f.write_str("too many changes are waiting; try again"),
            Self::Damaged(what) => write!(f, "damaged data: {what}"),
            Self::NotSaved => f.write_str("this is not a file of saved matches"),
            Self::SavedByNewer => f.write_str("these saved matches need a newer Host"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(Sqlite::DatabaseBusy | Sqlite::DatabaseLocked) => Self::InUse,
            Some(Sqlite::NotADatabase) => Self::NotOurs,
            _ => Self::Sqlite(e),
        }
    }
}

type Result<T> = std::result::Result<T, StoreError>;

/// One revision of a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub rev: u64,
    pub actor: Option<String>,
    pub request_id: Option<String>,
    pub body: String,
    pub claim: Option<ClaimResult>,
    pub undone: usize,
    pub mv: Option<Move>,
    pub draw_offer: Option<Side>,
    pub paused: bool,
    pub outcome: Option<Outcome>,
    pub clock: Option<ClockSample>,
    pub seats: Seats,
}

pub struct MatchRow {
    pub settings: Settings,
    pub rev: u64,
    /// White's and Black's time when last written.
    pub left: Option<(u64, u64)>,
    pub seq_reserved: u64,
}

pub struct StudyRow {
    pub id: String,
    pub pgn: String,
    pub start_fen: String,
    pub moves: Vec<Move>,
    pub result: String,
    pub variations: bool,
}

/// A shorter game says nothing about how well anybody plays.
const LEAST_PLIES: usize = 10;

/// Entry `n` upgrades version `n` to `n + 1`. Never edit a released entry.
const MIGRATIONS: &[&str] = &[include_str!("schema_v1.sql"), include_str!("schema_v2.sql")];
/// "TkHo", stored in the file header.
const APPLICATION_ID: i64 = 0x546b_486f;

pub struct Store(pub(crate) Connection);

/// For a place without a file system: what it does when an older database is
/// about to be upgraded.
pub struct Backup {
    /// Comes before the first write, because any write from then on may take long.
    pub begins: Box<dyn Fn() + Send>,
    /// Keeps a copy of the database as it is now, in its one file. An error stops
    /// the upgrade before anything has changed.
    pub copy: Box<dyn Fn() -> Result<()> + Send>,
}

impl Store {
    /// Without a `backup` the copy goes beside the file, which takes a file system.
    pub fn open(path: &Path, backup: Option<&Backup>) -> Result<Self> {
        Self::open_with(path, MIGRATIONS, backup)
    }

    fn open_with(path: &Path, migrations: &[&str], backup: Option<&Backup>) -> Result<Self> {
        let old = |version| version > 0 && version < migrations.len();
        let mut db = connect(path)?;
        // Taking hold of the file writes to it already, and with a long log that
        // can move all of it into the database.
        if let (Some(backup), true) = (backup, old(version(&db)?)) {
            (backup.begins)();
        }
        hold(&db)?;
        let version = version(&db)?;
        if version > migrations.len() {
            return Err(StoreError::TooNew(version));
        }
        if old(version) {
            match backup {
                Some(backup) => {
                    whole(&db)?;
                    (backup.copy)()?;
                }
                None => rehearse(&db, path, version, migrations)?,
            }
        }
        if version < migrations.len() {
            migrate(&mut db, version, migrations)?;
        }
        Ok(Self(db))
    }

    /// 128 random bits from SQLite's generator, which the system seeds.
    pub fn new_id(&self, prefix: &str) -> Result<String> {
        let random: String = self
            .0
            .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        Ok(format!("{prefix}-{random}"))
    }

    pub fn create_match(
        &mut self,
        (id, creator, request_id): (&str, &str, &str),
        settings: &Settings,
        first: &Event,
        left: Option<Clock>,
        seq_reserved: u64,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                creator,
                request_id,
                wire::settings(settings).to_string(),
                int(first.rev),
                left.map(|c| int(c.white_ms)),
                left.map(|c| int(c.black_ms)),
                int(seq_reserved),
            ],
        )?;
        set_seats(&tx, id, creator, first.seats)?;
        insert_event(&tx, id, first)?;
        Ok(tx.commit()?)
    }

    /// Event, state, clock and receipt in one transaction. Fails without a
    /// trace unless the match stands exactly one revision earlier.
    ///
    /// `event.clock` is what the receipt shows; `left` is where the clock goes
    /// on if the match is loaded again.
    pub fn commit(
        &mut self,
        id: &str,
        event: &Event,
        left: Option<Clock>,
        seq_reserved: u64,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        insert_event(&tx, id, event)?;
        let updated = tx.execute(
            "UPDATE matches SET rev = ?2, white_ms = ?3, black_ms = ?4, seq_reserved = ?5
             WHERE id = ?1 AND rev = ?2 - 1",
            params![
                id,
                int(event.rev),
                left.map(|c| int(c.white_ms)),
                left.map(|c| int(c.black_ms)),
                int(seq_reserved),
            ],
        )?;
        if updated != 1 {
            return Err(StoreError::Damaged(format!("{id} is not at this revision")));
        }
        Ok(tx.commit()?)
    }

    /// Time used so far and sample numbers handed out, without a revision.
    /// One transaction for all, because each one waits for the disk.
    pub fn checkpoint(&mut self, clocks: &[(&str, Clock, u64)]) -> Result<()> {
        if clocks.is_empty() {
            return Ok(());
        }
        let tx = self.0.transaction()?;
        for (id, left, seq_reserved) in clocks {
            tx.execute(
                "UPDATE matches SET white_ms = ?2, black_ms = ?3, seq_reserved = ?4 WHERE id = ?1",
                params![
                    id,
                    int(left.white_ms),
                    int(left.black_ms),
                    int(*seq_reserved)
                ],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn load(&self, id: &str) -> Result<Option<MatchRow>> {
        load(&self.0, id)
    }

    /// The match this actor created with this request.
    pub fn created(&self, creator: &str, request_id: &str) -> Result<Option<String>> {
        self.0
            .query_row(
                "SELECT id FROM matches WHERE creator = ?1 AND request_id = ?2",
                [creator, request_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    /// The practice points of `creator`, from all their finished matches against
    /// the machine in the order in which these began. A deleted match does not
    /// count any more, nor does one that cannot be read.
    pub fn rating(&self, creator: &str) -> Result<Rating> {
        let mut finished = self.0.prepare(
            "SELECT m.id, m.settings, last.winner
             FROM matches m JOIN events last ON last.match_id = m.id AND last.rev = m.rev
             WHERE m.creator = ?1 AND last.reason IS NOT NULL
             ORDER BY m.rowid",
        )?;
        let matches = finished.query_map([creator], |r| {
            let id: String = r.get(0)?;
            let settings: String = r.get(1)?;
            let settings = serde_json::from_str(&settings).ok();
            let machine = settings
                .and_then(wire::settings_from)
                .and_then(|s| s.machine_side());
            let winner = match r.get::<_, Option<String>>(2)? {
                None => Some(None),
                Some(name) => wire::side_from(&name).map(Some),
            };
            Ok((id, machine.zip(winner)))
        })?;
        // A machine's strength is in the body of the event that made its move.
        let mut events = self.0.prepare(
            "SELECT undone, move IS NOT NULL,
                    iif(actor IS NULL AND json_valid(body), json_extract(body, '$.strength'), NULL)
             FROM events WHERE match_id = ?1 AND (undone > 0 OR move IS NOT NULL)
             ORDER BY rev",
        )?;
        let mut rating = Rating::default();
        for row in matches {
            let (id, Some((machine, winner))) = row? else {
                continue;
            };
            let Some(strength) = strength_met(events.query([&id])?)? else {
                continue;
            };
            let half = match winner {
                None => 1,
                Some(winner) if winner == machine => 0,
                Some(_) => 2,
            };
            rating = rating.after(strength, half);
        }
        Ok(rating)
    }

    /// Events up to and including `rev`, oldest first.
    pub fn events(&self, id: &str, rev: u64) -> Result<Vec<Event>> {
        events(&self.0, id, rev)
    }

    /// Revision, payload and seats shown of an earlier command.
    pub fn receipt(
        &self,
        id: &str,
        actor: &str,
        request_id: &str,
    ) -> Result<Option<(u64, String, Seats)>> {
        self.0
            .query_row(
                "SELECT rev, body, white_seat, black_seat FROM events
                 WHERE match_id = ?1 AND actor = ?2 AND request_id = ?3",
                [id, actor, request_id],
                |r| {
                    let seats = Seats {
                        white: r.get(2)?,
                        black: r.get(3)?,
                    };
                    Ok((uint(r, 0)?, r.get(1)?, seats))
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn seats(&self, id: &str, actor: &str) -> Result<Option<Seats>> {
        self.0
            .query_row(
                "SELECT white, black FROM access WHERE match_id = ?1 AND actor = ?2",
                [id, actor],
                |r| {
                    Ok(Seats {
                        white: r.get(0)?,
                        black: r.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// `None` takes away even the right to look. Returns whether the match exists.
    pub fn set_seats(&mut self, id: &str, actor: &str, seats: Option<Seats>) -> Result<bool> {
        let tx = self.0.transaction()?;
        let Some(row) = load(&tx, id)? else {
            return Ok(false);
        };
        match seats {
            Some(seats) if seats != seats.without(row.settings.machine_side()) => {
                return Err(StoreError::MachineSeat);
            }
            Some(seats) => set_seats(&tx, id, actor, seats)?,
            None => {
                tx.execute(
                    "DELETE FROM access WHERE match_id = ?1 AND actor = ?2",
                    [id, actor],
                )?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// Also forgets the receipts. Returns whether there was one.
    pub fn delete_match(&mut self, id: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM matches WHERE id = ?1", [id])? == 1)
    }

    pub fn add_study(&mut self, actor: &str, request_id: &str, study: &StudyRow) -> Result<()> {
        add_study(&self.0, actor, request_id, study)
    }

    pub fn study(&self, actor: &str, id: &str) -> Result<Option<StudyRow>> {
        self.find_study("actor = ?1 AND id = ?2", actor, id)
    }

    pub fn imported(&self, actor: &str, request_id: &str) -> Result<Option<StudyRow>> {
        self.find_study("actor = ?1 AND request_id = ?2", actor, request_id)
    }

    fn find_study(&self, which: &str, actor: &str, key: &str) -> Result<Option<StudyRow>> {
        self.0
            .query_row(
                &format!(
                    "SELECT id, pgn, start_fen, moves, result, variations FROM studies WHERE {which}"
                ),
                [actor, key],
                |r| {
                    Ok(StudyRow {
                        id: r.get(0)?,
                        pgn: r.get(1)?,
                        start_fen: r.get(2)?,
                        moves: parsed(r, 3, |s| {
                            s.split_whitespace().map(|m| m.parse().ok()).collect()
                        })?,
                        result: r.get(4)?,
                        variations: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn delete_study(&mut self, id: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM studies WHERE id = ?1", [id])? == 1)
    }
}

/// The mean strength of the machine's moves that still stood when the match ended,
/// from what each event undid, whether it made a move, and at what strength. `None`
/// if there are too few moves to say anything, or if something there is no such
/// thing: one damaged match must not keep the next one from beginning.
fn strength_met(mut events: Rows<'_>) -> Result<Option<Strength>> {
    // One for each move on the board, `None` where it was not the machine's. An undo
    // takes the strength away together with the move.
    let mut standing: Vec<Option<i32>> = Vec::new();
    while let Some(r) = events.next()? {
        let undone = usize::try_from(r.get::<_, i64>(0)?).ok();
        let Some(kept) = undone.and_then(|n| standing.len().checked_sub(n)) else {
            return Ok(None);
        };
        standing.truncate(kept);
        if r.get(1)? {
            standing.push(match r.get_ref(2)? {
                ValueRef::Null => None,
                ValueRef::Integer(points) => match strength(points) {
                    None => return Ok(None),
                    strength => strength,
                },
                _ => return Ok(None),
            });
        }
    }
    if standing.len() < LEAST_PLIES {
        return Ok(None);
    }
    let met: Vec<i32> = standing.into_iter().flatten().collect();
    let mean = met.iter().map(|&n| f64::from(n)).sum::<f64>() / met.len() as f64;
    Ok((!met.is_empty()).then(|| Strength::new(mean.round() as i32)))
}

/// `None` if no machine has this strength.
pub(crate) fn strength(points: i64) -> Option<i32> {
    let points = i32::try_from(points).ok()?;
    (Strength::new(points).points() == points).then_some(points)
}

/// Opens the file and makes sure that it is ours, without writing to it.
fn connect(path: &Path) -> Result<Connection> {
    if path.as_os_str().is_empty() || path.as_os_str() == ":memory:" {
        return Err(StoreError::NotAFile);
    }
    // Without URI names, which could also ask for a database in memory.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::ZERO)?;
    // Exclusive before WAL: the first write, in `hold`, then keeps every other
    // process out.
    db.execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA foreign_keys = ON;")?;
    let (id, tables): (i64, i64) = db.query_row(
        "SELECT (SELECT application_id FROM pragma_application_id),
                (SELECT count(*) FROM sqlite_schema)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if id != APPLICATION_ID && (id != 0 || tables != 0) {
        return Err(StoreError::NotOurs);
    }
    Ok(db)
}

/// Keeps every other process out from now on.
fn hold(db: &Connection) -> Result<()> {
    let _: String = db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    db.execute_batch(&format!(
        "PRAGMA synchronous = FULL;
         BEGIN IMMEDIATE; PRAGMA application_id = {APPLICATION_ID}; COMMIT;"
    ))?;
    Ok(())
}

fn version(db: &Connection) -> Result<usize> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    usize::try_from(version).map_err(|_| StoreError::NotOurs)
}

/// Upgrades a copy, keeps a second copy, and leaves the file itself alone.
fn rehearse(db: &Connection, path: &Path, version: usize, migrations: &[&str]) -> Result<()> {
    let trial = beside(path, "migrating");
    remove(&trial)?;
    copy(db, &trial)?;
    let rehearsal = connect(&trial).and_then(|mut db| {
        hold(&db)?;
        migrate(&mut db, version, migrations)
    });
    remove(&trial)?;
    rehearsal?;
    // Under its real name only once it is whole.
    copy(db, &trial)?;
    std::fs::rename(&trial, free_backup_name(path, version))
        .map_err(|e| StoreError::Damaged(format!("no backup: {e}")))
}

/// Moves everything from the log into the database file.
fn whole(db: &Connection) -> Result<()> {
    let blocked: bool = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    if blocked {
        return Err(StoreError::InUse);
    }
    Ok(())
}

/// All steps and the check of their result commit together or not at all.
fn migrate(db: &mut Connection, from: usize, migrations: &[&str]) -> Result<()> {
    let tx = db.transaction()?;
    // One match that is damaged already must not keep the player from all others.
    let good = if from > 0 {
        good_matches(&tx)?
    } else {
        Vec::new()
    };
    for step in &migrations[from..] {
        tx.execute_batch(step)?;
    }
    tx.execute_batch(&format!("PRAGMA user_version = {}", migrations.len()))?;
    verify(&tx, &good)?;
    Ok(tx.commit()?)
}

/// The matches that can be replayed. Before an upgrade this reads the older
/// tables, so a step that changes those of matches has to bring its own reader.
fn good_matches(tx: &Transaction<'_>) -> Result<Vec<String>> {
    let mut good: Vec<String> = tx
        .prepare("SELECT id FROM matches")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut failed = Ok(());
    good.retain(|id| {
        replays(tx, id).unwrap_or_else(|e| {
            failed = Err(e);
            false
        })
    });
    failed.map(|()| good)
}

fn replays(db: &Connection, id: &str) -> Result<bool> {
    let read = || -> Result<bool> {
        let Some(row) = load(db, id)? else {
            return Ok(false);
        };
        let events = events(db, id, row.rev)?;
        Ok(Match::restore(id, &row, &events, Duration::ZERO).is_some())
    };
    match read() {
        // SQLite is fine, but what it holds cannot be read.
        Err(StoreError::Sqlite(e)) if e.sqlite_error_code().is_none() => Ok(false),
        other => other,
    }
}

/// `good` are the matches that could be replayed before.
fn verify(tx: &Transaction<'_>, good: &[String]) -> Result<()> {
    let report: String = tx.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if report != "ok" {
        return Err(StoreError::Damaged(report));
    }
    if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(StoreError::Damaged("dangling reference".to_owned()));
    }
    for id in good {
        if !replays(tx, id)? {
            return Err(StoreError::Damaged(format!("{id} cannot be replayed")));
        }
    }
    Ok(())
}

pub(crate) fn load(db: &Connection, id: &str) -> Result<Option<MatchRow>> {
    db.query_row(
        "SELECT settings, rev, white_ms, black_ms, seq_reserved FROM matches WHERE id = ?1",
        [id],
        |r| {
            let white: Option<u64> = opt_uint(r, 2)?;
            let black: Option<u64> = opt_uint(r, 3)?;
            Ok(MatchRow {
                settings: parsed(r, 0, |s| wire::settings_from(serde_json::from_str(s).ok()?))?,
                rev: uint(r, 1)?,
                left: white.zip(black),
                seq_reserved: uint(r, 4)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub(crate) fn events(db: &Connection, id: &str, rev: u64) -> Result<Vec<Event>> {
    let mut query = db.prepare(
        "SELECT rev, actor, request_id, body, claim, undone, move, draw_offer, paused,
                    winner, reason, white_ms, black_ms, running, sample_seq, white_seat, black_seat
             FROM events WHERE match_id = ?1 AND rev <= ?2 ORDER BY rev",
    )?;
    let rows = query.query_map(params![id, int(rev)], read_event)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    name.into()
}

fn free_backup_name(path: &Path, version: usize) -> PathBuf {
    let first = beside(path, &format!("v{version}.bak"));
    std::iter::once(first)
        .chain((2..).map(|n| beside(path, &format!("v{version}.{n}.bak"))))
        .find(|p| !p.exists())
        .expect("the names never run out")
}

fn copy(db: &Connection, to: &Path) -> Result<()> {
    let to = to
        .to_str()
        .ok_or_else(|| StoreError::Damaged("the path is not UTF-8".to_owned()))?;
    db.execute("VACUUM INTO ?1", [to])?;
    Ok(())
}

/// Removes the rehearsal copy, never anything else.
fn remove(trial: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut path = trial.as_os_str().to_owned();
        path.push(suffix);
        let path = PathBuf::from(path);
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(StoreError::Damaged(format!("{}: {e}", path.display())));
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn set_seats(db: &Connection, id: &str, actor: &str, seats: Seats) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO access VALUES (?1, ?2, ?3, ?4)",
        params![id, actor, seats.white, seats.black],
    )?;
    Ok(())
}

pub(crate) fn add_study(
    db: &Connection,
    actor: &str,
    request_id: &str,
    study: &StudyRow,
) -> Result<()> {
    let moves: Vec<String> = study.moves.iter().map(Move::to_string).collect();
    db.execute(
        "INSERT INTO studies VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            study.id,
            actor,
            request_id,
            study.pgn,
            study.start_fen,
            moves.join(" "),
            study.result,
            study.variations,
        ],
    )?;
    Ok(())
}

pub(crate) fn insert_event(db: &Connection, id: &str, e: &Event) -> Result<()> {
    let (winner, reason) = match e.outcome {
        None => (None, None),
        Some(Outcome::Draw { reason }) => (None, Some(reason)),
        Some(Outcome::Win { winner, reason }) => (Some(winner), Some(reason)),
    };
    let clock = e.clock.map(|c| c.clock);
    db.execute(
        "INSERT INTO events VALUES
         (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            id,
            int(e.rev),
            e.actor,
            e.request_id,
            e.body,
            e.claim.map(wire::claim_result),
            int(e.undone as u64),
            e.mv.map(|m| m.to_string()),
            e.draw_offer.map(wire::side),
            e.paused,
            winner.map(wire::side),
            reason.map(wire::reason),
            clock.map(|c| int(c.white_ms)),
            clock.map(|c| int(c.black_ms)),
            clock.and_then(|c| c.running).map(wire::side),
            e.clock.map(|c| int(c.seq)),
            e.seats.white,
            e.seats.black,
        ],
    )?;
    Ok(())
}

fn read_event(r: &Row<'_>) -> rusqlite::Result<Event> {
    let winner = opt_parsed(r, 9, wire::side_from)?;
    let reason = opt_parsed(r, 10, wire::reason_from)?;
    let running = opt_parsed(r, 13, wire::side_from)?;
    let clock = match (opt_uint(r, 11)?, opt_uint(r, 12)?, opt_uint(r, 14)?) {
        (Some(white_ms), Some(black_ms), Some(seq)) => Some(ClockSample {
            clock: Clock {
                white_ms,
                black_ms,
                running,
            },
            seq,
        }),
        _ => None,
    };
    Ok(Event {
        rev: uint(r, 0)?,
        actor: r.get(1)?,
        request_id: r.get(2)?,
        body: r.get(3)?,
        claim: opt_parsed(r, 4, |s| {
            [ClaimResult::Accepted, ClaimResult::Rejected]
                .into_iter()
                .find(|&c| wire::claim_result(c) == s)
        })?,
        undone: uint(r, 5)? as usize,
        mv: opt_parsed(r, 6, |s| s.parse().ok())?,
        draw_offer: opt_parsed(r, 7, wire::side_from)?,
        paused: r.get(8)?,
        outcome: reason.map(|reason| match winner {
            Some(winner) => Outcome::Win { winner, reason },
            None => Outcome::Draw { reason },
        }),
        clock,
        seats: Seats {
            white: r.get(15)?,
            black: r.get(16)?,
        },
    })
}

/// Every number here is a revision, a count or milliseconds, far below 2^63.
pub(crate) fn int(n: u64) -> i64 {
    i64::try_from(n).expect("the wire limits numbers to 2^53")
}

pub(crate) fn uint(r: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    opt_uint(r, column)?.ok_or(rusqlite::Error::IntegralValueOutOfRange(column, 0))
}

fn opt_uint(r: &Row<'_>, column: usize) -> rusqlite::Result<Option<u64>> {
    r.get::<_, Option<i64>>(column)?
        .map(|n| u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, n)))
        .transpose()
}

pub(crate) fn parsed<T>(
    r: &Row<'_>,
    column: usize,
    parse: impl Fn(&str) -> Option<T>,
) -> rusqlite::Result<T> {
    let text: String = r.get(column)?;
    parse(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("unreadable value {text:?}").into(),
        )
    })
}

fn opt_parsed<T>(
    r: &Row<'_>,
    column: usize,
    parse: impl Fn(&str) -> Option<T>,
) -> rusqlite::Result<Option<T>> {
    match r.get::<_, Option<String>>(column)? {
        None => Ok(None),
        Some(_) => parsed(r, column, parse).map(Some),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    use tk_protocol::{Ruleset, START_FEN};

    use super::*;
    use crate::{
        game::{self, Cause, Change},
        puzzle::Puzzles,
        wire::{Command, Mode, Policy, TimeControl},
    };

    pub(crate) struct Folder(PathBuf);

    impl Folder {
        pub(crate) fn new(name: &str) -> Self {
            let name = format!("tk-host-store-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        pub(crate) fn db(&self) -> PathBuf {
            self.0.join("a.sqlite")
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .filter(|n| !n.ends_with("-wal") && !n.ends_with("-shm"))
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Store {
        /// Lets a test break the database on purpose.
        pub(crate) fn sql(&self, sql: &str) {
            self.0.execute_batch(sql).unwrap();
        }

        /// Takes what a test had noted down in its own table `written`.
        pub(crate) fn written(&self) -> Vec<(i64, i64)> {
            let mut rows = self.0.prepare("SELECT * FROM written").unwrap();
            let times = rows
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(|row| row.unwrap())
                .collect();
            self.sql("DELETE FROM written");
            times
        }
    }

    fn left(event: &Event) -> Option<Clock> {
        event.clock.map(|c| c.clock)
    }

    fn cause(request_id: Option<&str>, body: String) -> Cause<'_> {
        Cause {
            actor: Some("me"),
            request_id,
            body,
            seats: Seats::BOTH,
        }
    }

    fn play(m: &mut Match, uci: &str) -> Event {
        let side = m.game().position().side_to_move();
        let mv = Command::Rules(tk_protocol::Command::Play(uci.parse().unwrap()));
        let body = wire::command_payload(m.rev, side, &mv).to_string();
        let change = m.apply(side, &mv).unwrap();
        m.next_event(cause(Some(uci), body), change)
    }

    /// A database with one match after `e2e4 e7e5`.
    fn filled(path: &Path) -> (Store, Match) {
        fill(Store::open(path, None).unwrap())
    }

    /// The same as the first version of the Host would have written it.
    fn filled_v1(path: &Path) -> (Store, Match) {
        fill(Store::open_with(path, &MIGRATIONS[..1], None).unwrap())
    }

    fn fill(mut store: Store) -> (Store, Match) {
        let settings = Settings {
            mode: Mode::Local,
            policy: Policy {
                ruleset: Ruleset::CasualV1,
                undo: true,
                pause: true,
                hint: true,
            },
            time: Some(TimeControl {
                initial_ms: 60_000,
                increment_ms: 0,
            }),
        };
        let mut m = Match::new("m-1".to_owned(), settings, Duration::ZERO);
        let body = game::creation(&settings, Rating::default());
        let first = m.event(cause(None, body), Change::default());
        store
            .create_match(
                ("m-1", "me", "r"),
                &settings,
                &first,
                left(&first),
                m.seq_reserved(),
            )
            .unwrap();
        for uci in ["e2e4", "e7e5"] {
            let event = play(&mut m, uci);
            store
                .commit("m-1", &event, left(&event), m.seq_reserved())
                .unwrap();
        }
        (store, m)
    }

    fn read(store: &Store) -> Match {
        let row = store.load("m-1").unwrap().unwrap();
        let events = store.events("m-1", row.rev).unwrap();
        Match::restore("m-1", &row, &events, Duration::ZERO).unwrap()
    }

    /// Today's steps and one more.
    fn and(step: &str) -> Vec<&str> {
        [MIGRATIONS, &[step]].concat()
    }

    /// All that a table holds, as text.
    fn rows(store: &Store, table: &str) -> Vec<String> {
        let mut query = store.0.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = query.column_count();
        let row = |r: &Row<'_>| {
            (0..columns)
                .map(|c| r.get_ref(c).map(|v| format!("{v:?}")))
                .collect()
        };
        let rows = query.query_map([], row).unwrap();
        rows.map(|r: rusqlite::Result<Vec<String>>| r.unwrap().join(" "))
            .collect()
    }

    #[test]
    fn a_failed_commit_leaves_no_trace() {
        let folder = Folder::new("atomic");
        let (mut store, m) = filled(&folder.db());
        // The event is written first, so this fails halfway through.
        store
            .0
            .execute_batch(
                "CREATE TEMP TRIGGER stop BEFORE UPDATE ON main.matches
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )
            .unwrap();
        let mut next = m.clone();
        let event = play(&mut next, "g1f3");
        assert!(store
            .commit("m-1", &event, left(&event), next.seq_reserved())
            .is_err());
        assert_eq!(store.load("m-1").unwrap().unwrap().rev, 2);
        assert_eq!(store.events("m-1", 9).unwrap().len(), 3);
        assert_eq!(store.receipt("m-1", "me", "g1f3").unwrap(), None);
        store.0.execute_batch("DROP TRIGGER stop").unwrap();
        store
            .commit("m-1", &event, left(&event), next.seq_reserved())
            .unwrap();
        assert_eq!(read(&store).rev, 3);
        // A second event for one revision, or a gap, is refused as well.
        assert!(store.commit("m-1", &event, left(&event), 0).is_err());
        let _ = play(&mut next, "b8c6");
        let gap = play(&mut next, "f1c4");
        assert!(store.commit("m-1", &gap, left(&gap), 0).is_err());
        assert_eq!(store.events("m-1", 9).unwrap().len(), 4);
    }

    /// Half a file would be worse than none: nobody could tell what is missing.
    #[test]
    fn loading_fails_as_a_whole() {
        let folder = Folder::new("load");
        let (store, m) = filled(&folder.db());
        let good = store.save("me", &Puzzles::bundled()).unwrap();
        let first = good.text.lines().nth(1).unwrap();
        let other = first
            .replace("m-1", "m-2")
            .replace(r#""request_id":"r""#, r#""request_id":"q""#);
        let text = format!("{}{other}\n", good.text);
        let empty = Folder::new("load-into");
        let mut there = Store::open(&empty.db(), None).unwrap();
        there.sql(
            "CREATE TEMP TRIGGER stop BEFORE INSERT ON main.events WHEN new.match_id = 'm-2'
             AND new.rev = 2 BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        );
        assert!(there.load_saved("me", &text, &Puzzles::bundled()).is_err());
        assert_eq!(there.save("me", &Puzzles::bundled()).unwrap().matches, 0);
        there.sql("DROP TRIGGER stop");
        let loaded = there.load_saved("me", &text, &Puzzles::bundled()).unwrap();
        assert_eq!(loaded.matches.added, ["m-1", "m-2"]);
        assert_eq!(read(&there).game(), m.game());

        // One that is damaged here is neither saved nor written over.
        there.sql("UPDATE events SET move = 'e7e6e' WHERE match_id = 'm-1' AND rev = 2");
        let saved = there.save("me", &Puzzles::bundled()).unwrap();
        assert_eq!((saved.matches, saved.left_out), (1, 1));
        let loaded = there.load_saved("me", &text, &Puzzles::bundled()).unwrap();
        assert_eq!(loaded.matches.different, ["m-1"]);
        assert_eq!(loaded.matches.known, ["m-2"]);
    }

    const OLD_TABLES: [&str; 4] = ["matches", "access", "events", "studies"];

    #[test]
    fn an_upgrade_keeps_a_copy_and_everything_in_it() {
        let folder = Folder::new("migrate");
        let (mut store, m) = filled_v1(&folder.db());
        let study = crate::service::study_row("s-1".to_owned(), "1. e4 e5 *".to_owned());
        store.add_study("me", "q", &study.unwrap()).unwrap();
        let before = OLD_TABLES.map(|table| rows(&store, table));
        assert!(before.iter().all(|rows| !rows.is_empty()));
        drop(store);
        for _ in 0..2 {
            let store = Store::open(&folder.db(), None).unwrap();
            assert_eq!(version(&store.0).unwrap(), MIGRATIONS.len());
            assert_eq!(OLD_TABLES.map(|table| rows(&store, table)), before);
            assert_eq!(read(&store).game(), m.game());
            assert!(rows(&store, "puzzles").is_empty());
        }
        assert_eq!(folder.files(), ["a.sqlite", "a.sqlite.v1.bak"]);
        // The copy is what the older Host left, and that one can go on with it.
        let backup = folder.0.join("a.sqlite.v1.bak");
        let backup = Store::open_with(&backup, &MIGRATIONS[..1], None).unwrap();
        assert_eq!(OLD_TABLES.map(|table| rows(&backup, table)), before);
        // It does not touch what a newer one wrote.
        let result = Store::open_with(&folder.db(), &MIGRATIONS[..1], None);
        assert!(matches!(result, Err(StoreError::TooNew(2))));
    }

    #[test]
    fn somebody_else_can_keep_the_copy() {
        let folder = Folder::new("kept-elsewhere");
        let (store, m) = filled_v1(&folder.db());
        drop(store);
        let (from, to) = (folder.db(), folder.0.join("elsewhere"));
        let full = || {
            StoreError::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
                None,
            ))
        };
        let said = Arc::new(AtomicUsize::new(0));
        let backup = |copy: Box<dyn Fn() -> Result<()> + Send>| {
            let said = said.clone();
            let begins = Box::new(move || _ = said.fetch_add(1, Relaxed));
            Backup { begins, copy }
        };
        let fails = backup(Box::new(move || Err(full())));
        assert!(Store::open(&folder.db(), Some(&fails)).is_err());
        assert_eq!(folder.files(), ["a.sqlite"]);
        // While the Host has the file open, so all of it must be in there.
        let copies = backup(Box::new(move || {
            std::fs::copy(&from, &to).unwrap();
            Ok(())
        }));
        let store = Store::open(&folder.db(), Some(&copies)).unwrap();
        assert_eq!(read(&store).game(), m.game());
        assert_eq!(folder.files(), ["a.sqlite", "elsewhere"]);
        let copy = folder.0.join("elsewhere");
        let copy = Store::open_with(&copy, &MIGRATIONS[..1], None).unwrap();
        assert_eq!(read(&copy).game(), m.game());
        // Nothing to upgrade, nothing to keep.
        drop(store);
        let never = backup(Box::new(|| panic!("no upgrade")));
        assert!(Store::open(&folder.db(), Some(&never)).is_ok());
        assert!(Store::open(&folder.0.join("new"), Some(&never)).is_ok());
        assert_eq!(said.load(Relaxed), 2, "once for each upgrade");
    }

    #[test]
    fn a_bad_migration_changes_nothing() {
        let folder = Folder::new("bad");
        let (store, m) = filled(&folder.db());
        drop(store);
        for bad in [
            "ALTER TABLE matches ADD COLUMN note TEXT; SELECT nonsense;",
            "UPDATE events SET move = 'e7e6e' WHERE rev = 2;",
            // Every row still reads well, but the game is not legal any more.
            "UPDATE events SET move = 'e2e5' WHERE rev = 1;",
            "PRAGMA defer_foreign_keys = ON; UPDATE matches SET id = 'm-2';",
            "DELETE FROM matches;",
        ] {
            assert!(Store::open_with(&folder.db(), &and(bad), None).is_err());
            assert_eq!(folder.files(), ["a.sqlite"], "{bad}");
            let store = Store::open(&folder.db(), None).unwrap();
            assert_eq!(read(&store).game(), m.game());
        }
        // Even past the rehearsal, the file itself rolls back.
        let mut store = Store::open(&folder.db(), None).unwrap();
        let bad = "UPDATE events SET move = 'e2e5' WHERE rev = 1;";
        let now = MIGRATIONS.len();
        assert!(migrate(&mut store.0, now, &and(bad)).is_err());
        assert_eq!(version(&store.0).unwrap(), now);
        assert_eq!(read(&store).game(), m.game());
    }

    /// It was no reason to refuse the file before either.
    #[test]
    fn a_match_that_is_damaged_already_does_not_stop_an_upgrade() {
        for damage in [
            "UPDATE events SET move = 'e7e6e' WHERE match_id = 'm-2' AND rev = 2",
            "UPDATE events SET move = 'e2e5' WHERE match_id = 'm-2' AND rev = 1",
            "UPDATE matches SET settings = '{}' WHERE id = 'm-2'",
            "DELETE FROM events WHERE match_id = 'm-2' AND rev = 1",
        ] {
            let folder = Folder::new("damaged-before");
            let (store, m) = filled_v1(&folder.db());
            store.sql(
                "INSERT INTO matches SELECT 'm-2', creator, 'r-2', settings, rev, white_ms,
                     black_ms, seq_reserved FROM matches;
                 INSERT INTO events SELECT 'm-2', rev, actor, request_id, body, claim, undone,
                     move, draw_offer, paused, winner, reason, white_ms, black_ms, running,
                     sample_seq, white_seat, black_seat FROM events;",
            );
            store.sql(damage);
            let before = OLD_TABLES.map(|table| rows(&store, table));
            drop(store);
            let store = Store::open(&folder.db(), None).expect(damage);
            assert_eq!(read(&store).game(), m.game());
            assert_eq!(OLD_TABLES.map(|table| rows(&store, table)), before);
        }
    }

    #[test]
    fn refuses_files_it_does_not_own() {
        let folder = Folder::new("foreign");
        let store = Store::open(&folder.db(), None).unwrap();
        assert!(matches!(
            Store::open(&folder.db(), None),
            Err(StoreError::InUse)
        ));
        drop(store);
        assert!(Store::open(&folder.db(), None).is_ok());

        let other = folder.0.join("other.sqlite");
        let db = Connection::open(&other).unwrap();
        db.execute_batch("CREATE TABLE theirs (x)").unwrap();
        drop(db);
        assert!(matches!(
            Store::open(&other, None),
            Err(StoreError::NotOurs)
        ));
        for path in ["", ":memory:"] {
            let result = Store::open(Path::new(path), None);
            assert!(matches!(result, Err(StoreError::NotAFile)), "{path:?}");
        }
        let text = folder.0.join("notes.txt");
        std::fs::write(&text, START_FEN.repeat(100)).unwrap();
        assert!(matches!(Store::open(&text, None), Err(StoreError::NotOurs)));
        assert_eq!(
            std::fs::read_to_string(&text).unwrap(),
            START_FEN.repeat(100)
        );
    }

    #[test]
    fn stored_events_must_fit_together() {
        let folder = Folder::new("damage");
        let (store, _) = filled(&folder.db());
        let row = store.load("m-1").unwrap().unwrap();
        let events = store.events("m-1", 2).unwrap();
        let fits = |events: &[Event]| Match::restore("m-1", &row, events, Duration::ZERO).is_some();
        assert!(fits(&events));
        assert!(!fits(&events[..2]) && !fits(&events[1..]) && !fits(&[]));
        for damage in [
            |e: &mut Event| e.undone = 9,
            |e: &mut Event| e.clock = None,
            |e: &mut Event| e.mv = "e2e4".parse().ok(),
        ] {
            let mut events = events.clone();
            damage(&mut events[2]);
            assert!(!fits(&events));
        }
    }
}
