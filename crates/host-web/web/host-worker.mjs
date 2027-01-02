// The Host's Worker: tk-host as WebAssembly, with SQLite on files of the
// browser's private file system (OPFS). Only a dedicated Worker may open those
// for synchronous use, and each only once at a time. `browser-host.mjs` starts
// it; nothing else should.
import {Engines} from './engines.mjs';
import {MemoryFile} from './memory-file.mjs';

const FOLDER = 'thien-ky-host';
// Must agree with `files.rs`, where a file's number is its place. The last one is
// the database before it was upgraded.
const FILES = ['thien-ky.sqlite', 'thien-ky.sqlite-wal', 'thien-ky.sqlite-journal', 'thien-ky.sqlite.bak'];
// Must agree with `open` in `lib.rs`.
const REFUSED = [null, 'database', 'too_new', 'storage_full'];
// A Worker that has just been ended may hold its files for a moment longer.
const PATIENCE = 2000;
// What browsers say when somebody else holds the file; the second is Safari.
const HELD = ['NoModificationAllowedError', 'InvalidStateError'];

let host = null, handles = [], there = [], timer, program, engines = null;
const note = (e) => postMessage({type: 'note', text: String(e)});
const memory = (at, len) => new Uint8Array(host.memory.buffer, at, len);
const text = (at, len) => new TextDecoder().decode(memory(at, len));
const attempt = (action) => { try { action(); return 0; } catch (e) { note(e); return 1; } };

// The other side is `js.rs`.
const imports = {
  host: {
    now_ms: () => performance.now(),
    date_ms: () => Date.now(),
    random: (at, len) => { crypto.getRandomValues(memory(at, len)); },
    answer: (call, at, len) => postMessage({type: 'answer', call, text: text(at, len)}),
    complain: (at, len) => note(text(at, len)),
    search: (id, key, keyLen, at, len) => engines.search(id, text(key, keyLen), text(at, len)) ? 1 : 0,
    cancel: (id) => engines.cancel(id),
    forget: (key, len) => engines.forget(text(key, len)),
    found: () => { throw Error('only the engine does this'); },
    upgrading: () => postMessage({type: 'upgrading'}),
  },
  files: {
    // OPFS cannot create or delete a file without a promise. So all of them
    // exist all the time, and an empty one counts as missing.
    exists: (file) => there[file] ? 1 : 0,
    create: (file) => { there[file] = true; },
    remove: (file) => attempt(() => {
      handles[file].truncate(0); handles[file].flush(); there[file] = false;
    }),
    read: (file, at, len, from) => {
      try { return handles[file].read(memory(at, len), {at: from}); } catch (e) { note(e); return -1; }
    },
    write: (file, at, len, to) => {
      try { return handles[file].write(memory(at, len), {at: to}); }
      catch (e) { note(e); return e.name === 'QuotaExceededError' ? -2 : -1; }
    },
    truncate: (file, size) => attempt(() => handles[file].truncate(size)),
    flush: (file) => attempt(() => handles[file].flush()),
    size: (file) => { try { return handles[file].getSize(); } catch (e) { note(e); return -1; } },
  },
};

async function openFiles(stored) {
  if (!stored) {
    handles = FILES.map(() => new MemoryFile());
    there = FILES.map(() => false);
    return;
  }
  const root = await navigator.storage.getDirectory();
  const folder = await root.getDirectoryHandle(FOLDER, {create: true});
  for (const name of FILES) {
    const file = await folder.getFileHandle(name, {create: true});
    const handle = await openFile(file);
    handles.push(handle);
    // Browsers of 2022 and before answer with a promise, which SQLite cannot use.
    if (typeof handle.getSize() !== 'number') throw Error('this browser is too old');
  }
  there = handles.map((handle) => handle.getSize() > 0);
}

async function openFile(file) {
  for (const end = performance.now() + PATIENCE; ;) {
    try { return await file.createSyncAccessHandle(); } catch (e) {
      if (!HELD.includes(e?.name) || performance.now() > end) throw e;
    }
    await new Promise((later) => setTimeout(later, 50));
  }
}

// A Worker may start others. They end with it.
function startEngine() {
  const worker = new Worker(new URL('./engine-worker.mjs', import.meta.url), {type: 'module'});
  try { worker.postMessage({type: 'open', module: program}); } catch (e) { worker.terminate(); throw e; }
  return worker;
}

const found = guarded((id, text) => { give(text); host.searched(id); pump(); });

function closeFiles() {
  for (const handle of handles) attempt(() => handle.close());
  handles = [];
}

function why(e) {
  if (HELD.includes(e?.name)) return 'in_use';
  if (e?.name === 'QuotaExceededError') return 'storage_full';
  return 'storage_blocked'; // SecurityError, or a browser without OPFS
}

async function open({module, actor, stored}) {
  program = module;
  engines = new Engines(startEngine, found, note);
  const refuse = (reason) => { host = null; closeFiles(); postMessage({type: 'refused', why: reason}); };
  try { await openFiles(stored); } catch (e) { note(e); return refuse(why(e)); }
  const {exports} = await WebAssembly.instantiate(module, imports);
  host = exports;
  give(actor);
  const refused = REFUSED[host.open()];
  if (refused) return refuse(refused);
  postMessage({type: 'ready'});
  pump();
}

// Runs the Host until it has nothing to do, and again when it wants to.
function pump() {
  clearTimeout(timer);
  const wait = host.pump();
  if (wait >= 0) timer = setTimeout(guarded(pump), Math.ceil(wait));
}

// A panic in Rust ends the instance, and nothing may call it again. The
// database is as the last commit left it, so a new Worker can go on from there.
function guarded(action) {
  return (...args) => { try { return action(...args); } catch (e) { dead(e); } };
}

function dead(e) {
  clearTimeout(timer);
  host = null;
  engines?.close();
  closeFiles();
  note(e);
  postMessage({type: 'dead'});
}

/// Puts a text where the next call into the Host looks for it.
function give(text) {
  const bytes = new TextEncoder().encode(text), at = host.room(bytes.length);
  memory(at, bytes.length).set(bytes);
}

const actions = {
  message({call, text}) {
    give(text);
    if (!host.message(call)) postMessage({type: 'rejected', call});
    pump();
  },
  save_matches({call}) { host.save_matches(call); pump(); },
  load_matches({call, text}) { give(text); host.load_matches(call); pump(); },
  save() { host.save_clocks(); pump(); },
  close() {
    clearTimeout(timer);
    host.close();
    host = null;
    engines.close();
    closeFiles();
    postMessage({type: 'closed'});
  },
  crash() { throw Error('a crash for the tests'); },
};

globalThis.onmessage = ({data}) => {
  if (data.type === 'open') open(data).catch(dead);
  else if (host) guarded(actions[data.type])(data);
};
postMessage({type: 'loaded'});
