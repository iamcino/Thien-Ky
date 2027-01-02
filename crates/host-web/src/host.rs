//! The Host's Worker calls these, see `web/host-worker.mjs`.
use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use rusqlite::{ffi, ErrorCode};
use serde_json::{json, Value};
use tk_host::{Backup, Host, Loaded, Pump, Puzzles, Saving, Setup, Sorted, StoreError, Time};

use crate::{
    files,
    js::{self, Unwritten},
    searches::Workers,
};

struct Performance;

impl Time for Performance {
    fn now(&self) -> Duration {
        Duration::from_secs_f64(js::now_ms().max(0.0) / 1000.0)
    }
}

thread_local! {
    /// The Host, and the one who plays in this browser profile. The page names
    /// them when it opens the Host; no message can.
    static HOST: RefCell<Option<(Host, String)>> = const { RefCell::new(None) };
    static PUMP: RefCell<Option<Pump>> = const { RefCell::new(None) };
}

/// Opens the database for the player named in `room`. 0 if the Host is ready;
/// the other numbers must agree with `REFUSED` in `host-worker.mjs`. `complain`
/// gets the details.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn open() -> u32 {
    std::panic::set_hook(Box::new(|info| js::complain(&info.to_string())));
    let actor = String::from_utf8_lossy(&js::take_message()).into_owned();
    if let Err(e) = files::install() {
        js::complain(&e);
        return 1;
    }
    let setup = Setup {
        time: Arc::new(Performance),
        searches: Some(Arc::new(Workers)),
        log: Box::new(|e| js::complain(&e.to_string())),
        backup: Some(Backup {
            begins: Box::new(js::upgrading),
            copy: Box::new(|| {
                files::back_up().map_err(|e| {
                    let (code, why) = match e {
                        Unwritten::Full => (ffi::SQLITE_FULL, "no room for a backup"),
                        Unwritten::Failed => (ffi::SQLITE_IOERR, "no backup"),
                    };
                    let why = Some(why.into());
                    rusqlite::Error::SqliteFailure(ffi::Error::new(code), why).into()
                })
            }),
        }),
        puzzles: Puzzles::bundled(),
    };
    match Host::without_thread(Path::new(files::DATABASE), setup) {
        Ok((host, pump)) => {
            HOST.set(Some((host, actor)));
            PUMP.set(Some(pump));
            0
        }
        Err(e) => {
            js::complain(&e.to_string());
            match e {
                StoreError::TooNew(_) => 2,
                e if is_full(&e) => 3,
                _ => 1,
            }
        }
    }
}

/// Queues the message in `room`. Its answer comes with the same number. `false`
/// if it is not wire v1 at all: then nothing happens and no answer comes.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn message(call: u32) -> bool {
    let message = js::take_message();
    let reply = move |answer: String| js::answer(call, &answer);
    HOST.with_borrow(|host| {
        let host = host.as_ref();
        host.is_some_and(|(host, actor)| host.submit_wire(actor, &message, reply).is_ok())
    })
}

/// Queues the saving of all matches as a text. The answer comes with this
/// number and says how much is in it, or has an `error`.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn save_matches(call: u32) {
    HOST.with_borrow(|host| {
        if let Some((host, actor)) = host {
            host.submit_save(
                actor,
                Box::new(move |result| answer(call, result.map(saving))),
            );
        }
    });
}

/// Queues the loading of such a text, which is in `room`. The answer comes with
/// this number and says what became of it, or has an `error`: then nothing has
/// changed.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn load_matches(call: u32) {
    let text = String::from_utf8_lossy(&js::take_message()).into_owned();
    HOST.with_borrow(|host| {
        if let Some((host, actor)) = host {
            let reply = move |result: Result<Loaded, _>| answer(call, result.map(loaded));
            host.submit_load(actor, text, Box::new(reply));
        }
    });
}

fn answer(call: u32, result: Result<Value, StoreError>) {
    let answer = result.unwrap_or_else(|e| {
        js::complain(&e.to_string());
        json!({"error": match e {
            StoreError::NotSaved => "not_saved",
            StoreError::SavedByNewer => "too_new",
            StoreError::Busy => "busy",
            e if is_full(&e) => "storage_full",
            _ => "database",
        }})
    });
    js::answer(call, &answer.to_string());
}

fn saving(s: Saving) -> Value {
    json!({
        "text": s.text,
        "matches": s.matches,
        "studies": s.studies,
        "puzzles": s.puzzles,
        "left_out": s.left_out,
    })
}

fn loaded(l: Loaded) -> Value {
    let sorted = |s: Sorted| {
        json!({
            "added": s.added,
            "continued": s.continued,
            "known": s.known,
            "different": s.different,
        })
    };
    json!({
        "matches": sorted(l.matches),
        "studies": sorted(l.studies),
        "puzzles": sorted(l.puzzles),
        "unreadable": l.unreadable,
    })
}

fn is_full(e: &StoreError) -> bool {
    matches!(e, StoreError::Sqlite(e) if e.sqlite_error_code() == Some(ErrorCode::DiskFull))
}

/// Does everything that waits. Returns the milliseconds until it wants to be
/// called again even if no message comes, or -1 once the Host is closed.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn pump() -> f64 {
    let wait = PUMP.with_borrow_mut(|pump| pump.as_mut().and_then(Pump::run));
    wait.map_or(-1.0, |wait| wait.as_secs_f64() * 1000.0)
}

/// Writes the clocks, in case no `close` comes any more. Call `pump` after it.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn save_clocks() {
    PUMP.with_borrow_mut(|pump| pump.iter_mut().for_each(Pump::save_clocks));
}

/// Answers what waits, writes the clocks and closes the database.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn close() {
    HOST.set(None);
    pump();
}
