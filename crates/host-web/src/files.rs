//! SQLite's files: three files of the browser's private file system (OPFS).
//! JavaScript opens them beforehand, because that takes a promise and SQLite
//! cannot wait for one. Everything after is synchronous, so a commit is on the
//! disk before the Host answers, as in the native program.
use sqlite_wasm_rs::{
    vfs::{
        AccessMode, LockLevel, OpenOptions, OpenRequest, OpenedFile, SQLiteIoMethods, SQLiteVfs,
        SyncOptions, VfsError, VfsErrorCode, VfsFile, VfsResult, VfsStore,
    },
    WasmOsCallback,
};

use crate::js::{self, File, Unwritten};

pub const DATABASE: &str = "thien-ky.sqlite";
/// A file's number is its place here. Must agree with `host-worker.mjs`.
const FILES: [&str; 3] = [DATABASE, "thien-ky.sqlite-wal", "thien-ky.sqlite-journal"];
/// The fourth one, `thien-ky.sqlite.bak`: the database as it was before the last
/// upgrade. SQLite does not know it.
const BACKUP: File = File(FILES.len());

/// Makes these files the ones that SQLite uses.
pub fn install() -> Result<(), String> {
    js::register::<Io, Opfs>("thien-ky-opfs")
}

/// Copies the database, all of which must be in its one file, over the older
/// backup. If that fails, no room stays taken and the database is as it was.
pub fn back_up() -> Result<(), Unwritten> {
    let copied = copy(File(0), BACKUP);
    if copied.is_err() {
        BACKUP.remove();
    }
    copied
}

fn copy(from: File, to: File) -> Result<(), Unwritten> {
    let well = |well: bool| if well { Ok(()) } else { Err(Unwritten::Failed) };
    well(to.remove())?;
    to.create();
    let size = from.size().ok_or(Unwritten::Failed)?;
    let mut part = vec![0; 1 << 20];
    let mut at = 0;
    while at < size {
        let read = from.read(&mut part, at).filter(|&read| read > 0);
        let read = read.ok_or(Unwritten::Failed)?;
        to.write(&part[..read], at)?;
        at += read as u64;
    }
    well(to.flush() && to.size() == Some(size))
}

fn failed(code: VfsErrorCode, what: &'static str) -> VfsError {
    VfsError::new(code, what.into())
}

fn done(well: bool, code: VfsErrorCode, what: &'static str) -> VfsResult<()> {
    if well {
        Ok(())
    } else {
        Err(failed(code, what))
    }
}

fn file(name: &str) -> VfsResult<File> {
    let number = FILES.iter().position(|known| *known == name);
    number
        .map(File)
        .ok_or_else(|| failed(VfsErrorCode::CantOpen, "a file the Host does not know"))
}

pub struct Handle(File);

impl VfsFile for Handle {
    fn read(&mut self, to: &mut [u8], at: u64) -> VfsResult<usize> {
        let read = self.0.read(to, at);
        read.ok_or_else(|| failed(VfsErrorCode::IoRead, "read"))
    }

    fn write(&mut self, from: &[u8], at: u64) -> VfsResult<()> {
        self.0.write(from, at).map_err(|e| match e {
            Unwritten::Full => failed(VfsErrorCode::Full, "no room"),
            Unwritten::Failed => failed(VfsErrorCode::IoWrite, "write"),
        })
    }

    fn truncate(&mut self, size: u64) -> VfsResult<()> {
        let well = self.0.truncate(size);
        done(well, VfsErrorCode::IoTruncate, "truncate")
    }

    fn sync(&mut self, _: SyncOptions) -> VfsResult<()> {
        done(self.0.flush(), VfsErrorCode::IoSync, "flush")
    }

    fn size(&self) -> VfsResult<u64> {
        let size = self.0.size();
        size.ok_or_else(|| failed(VfsErrorCode::IoStat, "size"))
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

pub struct Folder;

impl VfsStore for Folder {
    type File = Handle;
    type AppData = ();

    fn open_file(_: &(), request: OpenRequest<'_>) -> VfsResult<OpenedFile<Handle>> {
        // SQLite keeps temporary files in memory here, so each has a name.
        let name = request.filename.map(|name| name.path().to_owned());
        let file = file(name.as_deref().unwrap_or_default())?;
        let (there, options) = (file.exists(), request.options);
        if there && options.exclusive() || !there && !options.create() {
            return Err(failed(VfsErrorCode::CantOpen, "not as expected"));
        }
        if !there {
            file.create();
        }
        Ok(OpenedFile {
            file: Handle(file),
            access: options.access(),
        })
    }

    fn close_file(_: &(), name: Option<&str>, _: Handle, options: OpenOptions) -> VfsResult<()> {
        match name {
            Some(name) if options.delete_on_close() => Self::delete_file(&(), name, true),
            _ => Ok(()),
        }
    }

    fn access(_: &(), name: &str, _: AccessMode) -> VfsResult<bool> {
        Ok(file(name).is_ok_and(File::exists))
    }

    fn full_pathname(_: &(), name: &str) -> VfsResult<String> {
        Ok(name.to_owned())
    }

    fn delete_file(_: &(), name: &str, _: bool) -> VfsResult<()> {
        done(file(name)?.remove(), VfsErrorCode::IoDelete, "remove")
    }
}

pub struct Io;

impl SQLiteIoMethods for Io {
    type Store = Folder;
}

pub struct Opfs;

impl SQLiteVfs<Io> for Opfs {
    type Os = WasmOsCallback;

    fn os(_: &()) -> &WasmOsCallback {
        &WasmOsCallback
    }
}
