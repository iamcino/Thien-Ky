//! SQLite's files: a few files of the browser's private file system (OPFS),
//! which JavaScript has opened beforehand, because opening one takes a
//! promise and SQLite cannot wait for that. Everything after is synchronous.
use sqlite_wasm_rs::{
    vfs::{
        register_vfs, AccessMode, LockLevel, OpenOptions, OpenRequest, OpenedFile, SQLiteIoMethods,
        SQLiteVfs, SyncOptions, VfsError, VfsErrorCode, VfsFile, VfsResult, VfsStore,
    },
    WasmOsCallback,
};

/// Must agree with `host-worker.mjs`, where a file's number is its place.
const FILES: [&str; 3] = [DATABASE, "thien-ky.sqlite-wal", "thien-ky.sqlite-journal"];
pub const DATABASE: &str = "thien-ky.sqlite";

mod js {
    #[link(wasm_import_module = "files")]
    extern "C" {
        pub fn exists(file: usize) -> i32;
        pub fn create(file: usize);
        pub fn remove(file: usize) -> i32;
        /// Bytes read, or -1.
        pub fn read(file: usize, to: *mut u8, len: usize, at: f64) -> f64;
        /// Bytes written, -1 for any error, -2 when the browser gives no more room.
        pub fn write(file: usize, from: *const u8, len: usize, at: f64) -> f64;
        pub fn truncate(file: usize, size: f64) -> i32;
        pub fn flush(file: usize) -> i32;
        pub fn size(file: usize) -> f64;
    }
}

fn failed(code: VfsErrorCode, what: &'static str) -> VfsError {
    VfsError::new(code, what.into())
}

/// 0 is success for everything that returns an `i32`.
fn done(result: i32, code: VfsErrorCode, what: &'static str) -> VfsResult<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(failed(code, what))
    }
}

struct File(usize);

impl VfsFile for File {
    fn read(&mut self, to: &mut [u8], at: u64) -> VfsResult<usize> {
        let read = unsafe { js::read(self.0, to.as_mut_ptr(), to.len(), at as f64) };
        if read < 0.0 {
            return Err(failed(VfsErrorCode::IoRead, "read"));
        }
        Ok(read as usize)
    }

    fn write(&mut self, from: &[u8], at: u64) -> VfsResult<()> {
        let written = unsafe { js::write(self.0, from.as_ptr(), from.len(), at as f64) };
        if written == from.len() as f64 {
            Ok(())
        } else if written == -1.0 {
            Err(failed(VfsErrorCode::IoWrite, "write"))
        } else {
            Err(failed(VfsErrorCode::Full, "no room"))
        }
    }

    fn truncate(&mut self, size: u64) -> VfsResult<()> {
        let result = unsafe { js::truncate(self.0, size as f64) };
        done(result, VfsErrorCode::IoTruncate, "truncate")
    }

    fn sync(&mut self, _: SyncOptions) -> VfsResult<()> {
        done(unsafe { js::flush(self.0) }, VfsErrorCode::IoSync, "flush")
    }

    fn size(&self) -> VfsResult<u64> {
        let size = unsafe { js::size(self.0) };
        if size < 0.0 {
            return Err(failed(VfsErrorCode::IoStat, "size"));
        }
        Ok(size as u64)
    }

    // The browser gives a file to one Worker at a time, and the Host opens the
    // database once.
    fn lock(&mut self, _: LockLevel) -> VfsResult<()> {
        Ok(())
    }

    fn unlock(&mut self, _: LockLevel) -> VfsResult<()> {
        Ok(())
    }

    fn check_reserved_lock(&self) -> VfsResult<bool> {
        Ok(false)
    }
}

struct Store;

fn number(name: &str) -> VfsResult<usize> {
    let known = FILES.iter().position(|known| *known == name);
    known.ok_or_else(|| failed(VfsErrorCode::CantOpen, "a file the Host does not know"))
}

impl VfsStore for Store {
    type File = File;
    type AppData = ();

    fn open_file(_: &(), request: OpenRequest<'_>) -> VfsResult<OpenedFile<File>> {
        // SQLite keeps temporary files in memory here, so each has a name.
        let name = request.filename.map(|name| name.path().to_owned());
        let file = number(name.as_deref().unwrap_or_default())?;
        let there = unsafe { js::exists(file) } == 1;
        if there && request.options.exclusive() || !there && !request.options.create() {
            return Err(failed(VfsErrorCode::CantOpen, "not as expected"));
        }
        if !there {
            unsafe { js::create(file) };
        }
        Ok(OpenedFile {
            file: File(file),
            access: request.options.access(),
        })
    }

    fn close_file(_: &(), name: Option<&str>, _: File, options: OpenOptions) -> VfsResult<()> {
        match name {
            Some(name) if options.delete_on_close() => Self::delete_file(&(), name, true),
            _ => Ok(()),
        }
    }

    fn access(_: &(), name: &str, _: AccessMode) -> VfsResult<bool> {
        Ok(number(name).is_ok_and(|file| unsafe { js::exists(file) } == 1))
    }

    fn full_pathname(_: &(), name: &str) -> VfsResult<String> {
        Ok(name.to_owned())
    }

    fn delete_file(_: &(), name: &str, _: bool) -> VfsResult<()> {
        let result = unsafe { js::remove(number(name)?) };
        done(result, VfsErrorCode::IoDelete, "remove")
    }
}

struct Io;

impl SQLiteIoMethods for Io {
    type Store = Store;
}

struct Opfs;

impl SQLiteVfs<Io> for Opfs {
    type Os = WasmOsCallback;

    fn os(_: &()) -> &WasmOsCallback {
        &WasmOsCallback
    }
}

pub fn install() -> Result<(), String> {
    // SAFETY: one thread, default callbacks, and the registration is never freed.
    match unsafe { register_vfs::<Io, Opfs>("thien-ky-opfs", (), true) } {
        Ok(registration) => {
            registration.into_raw();
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}
