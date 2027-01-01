// Trial. The Host's Worker: tk-host as WebAssembly, SQLite on files of the
// browser's private file system (OPFS). Only a dedicated Worker may open those
// files for synchronous use, and each only once at a time.
const FILES = ['thien-ky.sqlite', 'thien-ky.sqlite-wal', 'thien-ky.sqlite-journal'];
const FOLDER = 'thien-ky-host';

let host, handles, there, timer, wasm;
// One Worker for the engine; ending it is how a search is cancelled.
let engine = null, thinking = 0;
const memory = (at, len) => new Uint8Array(host.memory.buffer, at, len);
const text = (at, len) => new TextDecoder().decode(memory(at, len));
const attempt = (action) => { try { action(); return 0; } catch (e) { note(e); return 1; } };
const note = (e) => postMessage({type: 'note', text: String(e)});

const imports = {
  host: {
    now_ms: () => performance.now(),
    date_ms: () => Date.now(),
    random: (at, len) => crypto.getRandomValues(memory(at, len)),
    answer: (at, len) => postMessage({type: 'answer', text: text(at, len)}),
    complain: (at, len) => note(text(at, len)),
    search: (id, at, len) => {
      engine ??= startEngine();
      thinking++;
      engine.postMessage({type: 'think', id, ask: text(at, len)});
    },
    cancel: () => { engine?.terminate(); engine = null; thinking = 0; },
    found: () => { throw Error('not here'); },
  },
  files: {
    // An empty file counts as missing: OPFS cannot create or delete one without
    // a promise, so all of them always exist.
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

async function openFiles() {
  const root = await navigator.storage.getDirectory();
  const folder = await root.getDirectoryHandle(FOLDER, {create: true});
  const opened = [];
  try {
    for (const name of FILES) {
      const file = await folder.getFileHandle(name, {create: true});
      opened.push(await file.createSyncAccessHandle());
    }
  } catch (e) { for (const handle of opened) handle.close(); throw e; }
  return opened;
}

function why(e) {
  if (e?.name === 'NoModificationAllowedError') return 'in_use';
  if (e?.name === 'QuotaExceededError') return 'storage_full';
  return 'storage_blocked'; // SecurityError, or a browser without OPFS
}

function startEngine() {
  const worker = new Worker(new URL('./engine-worker.mjs', import.meta.url), {type: 'module'});
  worker.postMessage({type: 'open', module: wasm});
  worker.onmessage = guarded(({data}) => {
    if (data.type === 'note') return note(data.text);
    if (worker !== engine || !host) return;
    thinking--;
    const bytes = new TextEncoder().encode(data.found), at = host.room(bytes.length);
    memory(at, bytes.length).set(bytes);
    host.searched(data.id, at, bytes.length);
    pump();
  });
  return worker;
}

async function open(module) {
  wasm = module;
  try { handles = await openFiles(); }
  catch (e) { note(e); return postMessage({type: 'refused', why: why(e)}); }
  there = handles.map((handle) => handle.getSize() > 0);
  host = (await WebAssembly.instantiate(module, imports)).exports;
  if (host.open() !== 1) return postMessage({type: 'refused', why: 'database'});
  postMessage({type: 'ready'});
  pump();
}

function pump() {
  clearTimeout(timer);
  const wait = host.pump();
  if (wait >= 0) timer = setTimeout(guarded(pump), Math.ceil(wait));
}

// A panic in Rust ends the instance. The database is as the last commit left
// it, so a new Worker can go on from there.
const guarded = (action) => (...args) => {
  try { return action(...args); }
  catch (e) { clearTimeout(timer); note(e); postMessage({type: 'dead'}); host = null; }
};

onmessage = ({data}) => {
  if (data.type === 'open') open(data.module).catch((e) => { note(e); postMessage({type: 'dead'}); });
  if (!host) return;
  if (data.type === 'message') guarded(() => {
    const bytes = new TextEncoder().encode(data.text);
    const at = host.room(bytes.length);
    memory(at, bytes.length).set(bytes);
    if (host.message(at, bytes.length) !== 1) note('dropped a message that is not wire v1');
    pump();
  })();
  if (data.type === 'close') {
    guarded(() => host.close())();
    clearTimeout(timer);
    for (const handle of handles) handle.close();
    engine?.terminate(); engine = null;
    host = null;
    postMessage({type: 'closed'});
  }
  if (data.type === 'crash') guarded(() => { throw Error('crash for the test'); })();
};
