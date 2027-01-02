//! Everything that JavaScript does for the Host, and the only `unsafe` code.
//! `web/host-worker.mjs` has the other side.
#![allow(unsafe_code)]
use std::cell::RefCell;

use sqlite_wasm_rs::vfs::{register_vfs, SQLiteIoMethods, SQLiteVfs, VfsStore};

/// SAFETY of every call below: JavaScript only reads from `from` or only writes
/// to `to`, at most `len` bytes, and is done with the pointer when it returns.
mod host {
    #[link(wasm_import_module = "host")]
    extern "C" {
        pub fn now_ms() -> f64;
        pub fn date_ms() -> f64;
        pub fn random(to: *mut u8, len: usize);
        pub fn answer(call: u32, from: *const u8, len: usize);
        pub fn complain(from: *const u8, len: usize);
        pub fn search(id: u32, key: *const u8, key_len: usize, from: *const u8, len: usize) -> i32;
        pub fn cancel(id: u32);
        pub fn forget(key: *const u8, key_len: usize);
        pub fn found(from: *const u8, len: usize);
        pub fn upgrading();
    }
}

mod files {
    #[link(wasm_import_module = "files")]
    extern "C" {
        pub fn exists(file: usize) -> i32;
        pub fn create(file: usize);
        pub fn remove(file: usize) -> i32;
        pub fn read(file: usize, to: *mut u8, len: usize, at: f64) -> f64;
        pub fn write(file: usize, from: *const u8, len: usize, at: f64) -> f64;
        pub fn truncate(file: usize, size: f64) -> i32;
        pub fn flush(file: usize) -> i32;
        pub fn size(file: usize) -> f64;
    }
}

/// `performance.now()`.
pub fn now_ms() -> f64 {
    unsafe { host::now_ms() }
}

/// The answer to the call with this number.
pub fn answer(call: u32, text: &str) {
    unsafe { host::answer(call, text.as_ptr(), text.len()) }
}

/// Something for the console.
pub fn complain(text: &str) {
    unsafe { host::complain(text.as_ptr(), text.len()) }
}

/// What comes now may take long, and the Worker cannot say anything meanwhile.
pub fn upgrading() {
    unsafe { host::upgrading() }
}

/// Hands a search to the engine's Worker for `key`. `false` if none is free.
pub fn search(id: u32, key: &str, ask: &str) -> bool {
    unsafe { host::search(id, key.as_ptr(), key.len(), ask.as_ptr(), ask.len()) == 1 }
}

/// Ends this search at once.
pub fn cancel(id: u32) {
    unsafe { host::cancel(id) }
}

/// The engine's Worker for `key` is of no use any more.
pub fn forget(key: &str) {
    unsafe { host::forget(key.as_ptr(), key.len()) }
}

/// In the engine's Worker: the result of the search it was asked for.
pub fn found(text: &str) {
    unsafe { host::found(text.as_ptr(), text.len()) }
}

/// Why a file could not be written.
pub enum Unwritten {
    /// The browser gives no more room.
    Full,
    Failed,
}

/// One of the files that JavaScript holds open. Sizes and places are `f64`
/// there, which is exact far beyond what a browser stores.
#[derive(Clone, Copy)]
pub struct File(pub usize);

impl File {
    pub fn exists(self) -> bool {
        unsafe { files::exists(self.0) == 1 }
    }

    pub fn create(self) {
        unsafe { files::create(self.0) }
    }

    pub fn remove(self) -> bool {
        unsafe { files::remove(self.0) == 0 }
    }

    /// How many bytes there were to read.
    pub fn read(self, to: &mut [u8], at: u64) -> Option<usize> {
        let read = unsafe { files::read(self.0, to.as_mut_ptr(), to.len(), at as f64) };
        (read >= 0.0).then_some(read as usize)
    }

    pub fn write(self, from: &[u8], at: u64) -> Result<(), Unwritten> {
        let written = unsafe { files::write(self.0, from.as_ptr(), from.len(), at as f64) };
        if written == from.len() as f64 {
            Ok(())
        } else if written == -1.0 {
            Err(Unwritten::Failed)
        } else {
            // Said so, or wrote only a part, which means the same.
            Err(Unwritten::Full)
        }
    }

    pub fn truncate(self, size: u64) -> bool {
        unsafe { files::truncate(self.0, size as f64) == 0 }
    }

    pub fn flush(self) -> bool {
        unsafe { files::flush(self.0) == 0 }
    }

    pub fn size(self) -> Option<u64> {
        let size = unsafe { files::size(self.0) };
        (size >= 0.0).then_some(size as u64)
    }
}

/// Makes `V` the place where SQLite keeps its files.
pub fn register<IO, V>(name: &str) -> Result<(), String>
where
    IO: SQLiteIoMethods + 'static,
    IO::Store: VfsStore<AppData = ()>,
    V: SQLiteVfs<IO> + 'static,
{
    // SAFETY: there is one thread, and the registration is never taken back.
    match unsafe { register_vfs::<IO, V>(name, (), true) } {
        Ok(registration) => {
            registration.into_raw();
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

thread_local! {
    static MESSAGE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Room for the next message. JavaScript writes it there and then calls
/// `message`, with nothing else in between.
#[no_mangle]
pub extern "C" fn room(len: usize) -> *mut u8 {
    MESSAGE.with_borrow_mut(|message| {
        *message = vec![0; len];
        message.as_mut_ptr()
    })
}

pub fn take_message() -> Vec<u8> {
    MESSAGE.take()
}

/// What SQLite asks of the system. Its random numbers become the IDs of
/// matches, so they have to be good ones.
#[no_mangle]
unsafe extern "C" fn sqlite_wasm_random(to: *mut u8, len: usize) -> i32 {
    // SAFETY: SQLite has `len` bytes of room there.
    unsafe { host::random(to, len) };
    0
}

#[no_mangle]
unsafe extern "C" fn sqlite_wasm_now_ms(to: *mut i64) -> i32 {
    // SAFETY: SQLite has room for one number there.
    unsafe { to.write(host::date_ms() as i64) };
    0
}

/// Everything is in UTC.
#[no_mangle]
unsafe extern "C" fn sqlite_wasm_tz_offset(_: i64, to: *mut i32) -> i32 {
    // SAFETY: as above.
    unsafe { to.write(0) };
    0
}

/// Only for a database that is busy, and nobody else can have this one.
#[no_mangle]
extern "C" fn sqlite_wasm_sleep(_: u32) {}
