//! Trial: the real `tk-host` in a Worker, driven by `web/host-worker.mjs`.
//!
//! The Host is shared source, not a copy. This file only carries messages in
//! and out and gives SQLite its files, see `files.rs`.
mod files;
mod searches;

use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use tk_host::{Host, Pump, Setup, Time};

/// Whoever may use this browser profile holds both seats of a local match.
const ACTOR: &str = "local";

mod js {
    #[link(wasm_import_module = "host")]
    extern "C" {
        /// `performance.now()`.
        pub fn now_ms() -> f64;
        pub fn search(id: f64, text: *const u8, len: usize);
        pub fn cancel(id: f64);
        pub fn found(text: *const u8, len: usize);
        pub fn answer(text: *const u8, len: usize);
        pub fn complain(text: *const u8, len: usize);
        /// `crypto.getRandomValues()`.
        pub fn random(to: *mut u8, len: usize);
        /// `Date.now()`.
        pub fn date_ms() -> f64;
    }
}

/// What SQLite asks of the system here. Its random numbers make the match IDs.
mod system {
    use super::js;

    #[no_mangle]
    unsafe extern "C" fn sqlite_wasm_random(to: *mut u8, len: usize) -> i32 {
        js::random(to, len);
        0
    }

    #[no_mangle]
    unsafe extern "C" fn sqlite_wasm_now_ms(out: *mut i64) -> i32 {
        *out = js::date_ms() as i64;
        0
    }

    /// Everything is in UTC.
    #[no_mangle]
    unsafe extern "C" fn sqlite_wasm_tz_offset(_: i64, out: *mut i32) -> i32 {
        *out = 0;
        0
    }

    /// Only for a busy database, and nobody else can have this one.
    #[no_mangle]
    extern "C" fn sqlite_wasm_sleep(_: u32) {}
}

struct Performance;

impl Time for Performance {
    fn now(&self) -> Duration {
        Duration::from_secs_f64(unsafe { js::now_ms() }.max(0.0) / 1000.0)
    }
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static PUMP: RefCell<Option<Pump>> = const { RefCell::new(None) };
}

fn complain(text: &str) {
    unsafe { js::complain(text.as_ptr(), text.len()) }
}

/// Room for a message that JavaScript writes and [`message`] takes back.
#[no_mangle]
pub extern "C" fn room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// 1 when the Host is ready. Otherwise `complain` has said why.
#[no_mangle]
pub extern "C" fn open() -> u32 {
    std::panic::set_hook(Box::new(|info| complain(&info.to_string())));
    if let Err(e) = files::install() {
        complain(&e);
        return 0;
    }
    let setup = Setup {
        time: Arc::new(Performance),
        searches: Some(Arc::new(searches::Elsewhere)),
        log: Box::new(|e| complain(&format!("log: {e}"))),
    };
    match Host::without_thread(Path::new(files::DATABASE), setup) {
        Ok((host, pump)) => {
            HOST.set(Some(host));
            PUMP.set(Some(pump));
            1
        }
        Err(e) => {
            complain(&e.to_string());
            0
        }
    }
}

/// Queues one wire message. 0 if it cannot be answered on the wire at all.
///
/// # Safety
/// `text` and `len` must come from [`room`], once.
#[no_mangle]
pub unsafe extern "C" fn message(text: *mut u8, len: usize) -> u32 {
    let text = Box::from_raw(std::ptr::slice_from_raw_parts_mut(text, len));
    let reply = |answer: String| js::answer(answer.as_ptr(), answer.len());
    HOST.with_borrow(|host| {
        let host = host.as_ref();
        host.is_some_and(|h| h.submit_wire(ACTOR, &text, reply).is_ok()) as u32
    })
}

/// Works off what waits. Returns the milliseconds until it wants to be called
/// again without a message, or -1 once the Host has stopped.
#[no_mangle]
pub extern "C" fn pump() -> f64 {
    PUMP.with_borrow_mut(|pump| match pump.as_mut().and_then(Pump::run) {
        Some(wait) => wait.as_secs_f64() * 1000.0,
        None => {
            *pump = None;
            -1.0
        }
    })
}

/// Writes the clocks and closes the database.
#[no_mangle]
pub extern "C" fn close() {
    HOST.set(None);
    pump();
}
