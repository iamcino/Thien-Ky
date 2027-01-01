//! `tk-host` in a browser. This is the same Host as everywhere, not a second
//! one: here is only what carries messages in and out of its Worker and gives
//! SQLite its files. `web/` has the JavaScript around it.
#![cfg(all(target_family = "wasm", target_os = "unknown"))]
mod files;
mod js;

use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use rusqlite::ErrorCode;
use tk_host::{Host, Pump, Setup, StoreError, Time};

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
        // The engine comes with its own Worker, in a later step.
        searches: None,
        log: Box::new(|e| js::complain(&e.to_string())),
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
                StoreError::Sqlite(e) if e.sqlite_error_code() == Some(ErrorCode::DiskFull) => 3,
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
