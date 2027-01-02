// Turns a database of today into one that the first version of the Host left. Its
// tables have not changed since, only others were added.
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {DatabaseSync} from 'node:sqlite';

function within(file, log, action) {
  const folder = mkdtempSync(join(tmpdir(), 'tk-older-')), path = join(folder, 'a.sqlite');
  try {
    writeFileSync(path, file); writeFileSync(`${path}-wal`, log);
    const db = new DatabaseSync(path);
    try { return action(db, path); } finally { db.close(); }
  } finally { rmSync(folder, {recursive: true}); }
}

/// The file and the log beside it. With `crashed` the changes are only in the
/// log, as when nobody has closed the database.
export const older = (file, crashed = false) => within(file, '', (db, path) => {
  db.exec(`PRAGMA wal_autocheckpoint = 0; BEGIN;
    DROP TABLE puzzle_opens; DROP TABLE puzzle_events; DROP TABLE puzzles; PRAGMA user_version = 1; COMMIT`);
  if (!crashed) db.exec('PRAGMA wal_checkpoint(TRUNCATE)');
  return {file: readFileSync(path), log: readFileSync(`${path}-wal`)};
});

/// What is in the database, by table, and its version.
export const contents = (file, log = '') => within(file, log, (db) => {
  const names = db.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name").all();
  const rows = (name) => db.prepare(`SELECT * FROM ${name}`).all().map((row) => JSON.stringify(row));
  return {version: db.prepare('PRAGMA user_version').get().user_version, tables: Object.fromEntries(names.map(({name}) => [name, rows(name)]))};
});
