// Stands in for the browser around `host-worker.mjs` under Node: its globals,
// and OPFS as a disk that can fill up, and lose power at any moment. Whatever
// was not flushed by then may be there, or not, or in part, in any order.
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {Worker as Thread} from 'node:worker_threads';

const wasm = process.env.TK_HOST_WEB_WASM ?? fileURLToPath(new URL('../../../target/wasm32-unknown-unknown/web/tk_host_web.wasm', import.meta.url));
const module = new WebAssembly.Module(readFileSync(wasm));

class File {
  flushed = Buffer.alloc(0); now = Buffer.alloc(0); since = [];
  change(action) { this.now = action(this.now); this.since.push(action); }
  flush() { this.flushed = this.now; this.since = []; }
  losePower(roll) {
    let left = this.flushed;
    for (const action of this.since) if (roll(2)) left = action(left);
    this.now = this.flushed = left; this.since = [];
  }
}

const exception = (name) => Object.assign(Error(name), {name});
const grow = (data, size) => size <= data.length ? data : Buffer.concat([data, Buffer.alloc(size - data.length)]);

export class Disk {
  files = new Map(); held = new Set(); full = false; blocked = false;
  /// Every write, flush and truncation is a step. Power fails at this one.
  steps = 0; end = Infinity;
  #step() { if (++this.steps >= this.end) throw exception('PowerFailure'); }
  losePower(roll) { for (const file of this.files.values()) file.losePower(roll); this.held.clear(); this.end = Infinity; this.steps = 0; }

  async getDirectory() {
    if (this.blocked) throw exception('SecurityError');
    return {getDirectoryHandle: async () => ({getFileHandle: async (name) => ({createSyncAccessHandle: async () => this.#open(name)})})};
  }
  #open(name) {
    if (this.held.has(name)) throw exception('NoModificationAllowedError');
    if (!this.files.has(name)) this.files.set(name, new File());
    this.held.add(name);
    const file = this.files.get(name), step = () => this.#step();
    return {
      getSize: () => file.now.length,
      read: (to, {at}) => file.now.copy(to, 0, at),
      write: (from, {at}) => {
        step();
        if (this.full && at + from.length > file.now.length) throw exception('QuotaExceededError');
        const data = Buffer.from(from);
        // A disk writes sectors, not whole requests.
        for (let n = 0; n < data.length; n += 512) {
          const part = data.subarray(n, n + 512), to = at + n;
          file.change((old) => { const now = Buffer.from(grow(old, to + part.length)); part.copy(now, to); return now; });
        }
        return data.length;
      },
      truncate: (size) => { step(); file.change((old) => Buffer.from(grow(old, size).subarray(0, size))); },
      flush: () => { step(); file.flush(); },
      close: () => this.held.delete(name),
    };
  }
}

let instances = 0;

/// The engine's Worker as a thread of Node. Only what `engines.mjs` uses.
export class EngineWorker {
  /// `fault` says what goes wrong with all that start from now on.
  static all = []; static ahead_ms = 0; static fault = null; static tries = 0;
  constructor(url) {
    EngineWorker.tries++;
    if (EngineWorker.fault === 'start') throw exception('SecurityError');
    this.ended = false; this.asked = 0; this.fault = EngineWorker.fault;
    if (this.fault === 'load') url = new URL('./missing.mjs', url);
    this.thread = new Thread(new URL('./engine-thread.mjs', import.meta.url), {workerData: {url: String(url), ahead_ms: EngineWorker.ahead_ms}});
    this.thread.on('message', (data) => {
      if (this.ended) return;
      if (this.fault === 'silent' && data !== 'ready') return;
      if (this.fault === 'messageerror') this.onmessageerror?.({}); else this.onmessage({data});
    });
    this.thread.on('error', ({message}) => { if (!this.ended) this.onerror({message}); });
    EngineWorker.all.push(this);
  }
  postMessage(data) {
    if (data.type === this.fault) throw exception('DataCloneError');
    if (data.type === 'think') this.asked++;
    this.thread.postMessage(this.fault === 'run' && data.type === 'think' ? {...data, ask: null, late_ms: 0n} : data);
  }
  terminate() { this.ended = true; this.thread.terminate(); }
}
globalThis.Worker = EngineWorker;

/// One Worker. Only the newest one is alive.
export class HostWorker {
  #waiting = new Map(); #calls = 0; #ids = 0; notes = []; state = 'opening';
  static async open(disk, actor = 'local', stored = true) {
    const self = new HostWorker();
    Object.defineProperty(globalThis.navigator, 'storage', {value: disk, configurable: true});
    globalThis.postMessage = (data) => self.#hear(data);
    await import(`../web/host-worker.mjs?${++instances}`);
    self.#tell = globalThis.onmessage;
    await new Promise((settled) => { self.settled = settled; self.#tell({data: {type: 'open', module, actor, stored}}); });
    return self;
  }
  #tell;
  #hear({type, call, text, why}) {
    if (type === 'loaded') return;
    if (type === 'note') return this.notes.push(text);
    if (type === 'answer') return this.#settle(call, JSON.parse(text));
    if (type === 'rejected') return this.#settle(call, 'rejected');
    this.state = type === 'refused' ? why : type;
    this.settled();
    if (type === 'dead') for (const call of [...this.#waiting.keys()]) this.#settle(call, null);
  }
  #settle(call, answer) { this.#waiting.get(call)(answer); this.#waiting.delete(call); }

  /// Resolves to the answer, or to `null` if the Worker died first.
  send(message, type = 'message') {
    const call = ++this.#calls, text = typeof message === 'string' ? message : JSON.stringify(message);
    return new Promise((resolve) => {
      if (this.state !== 'ready') return resolve(null);
      this.#waiting.set(call, resolve);
      this.#tell({data: {type, call, text}});
    });
  }
  ask(type, body = {}) { return this.send({version: 1, type, request_id: `r${++this.#ids}-${instances}`, ...body}); }
  async create(initial_ms = 300_000, mode = {type: 'local'}) {
    const policy = {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true};
    return this.ask('create_match', {settings: {mode, policy, time_control: initial_ms && {initial_ms, increment_ms: 0}}});
  }
  play(match_id, rev, uci, request_id = `m${rev}`) { return this.send(move(match_id, rev, uci, request_id)); }
  async read(match_id) { return (await this.ask('get_snapshot', {match_id}))?.snapshot; }
  saveMatches() { return this.send('', 'save_matches'); }
  loadMatches(text) { return this.send(text, 'load_matches'); }
  close() { this.#tell({data: {type: 'close'}}); }
  save() { this.#tell({data: {type: 'save'}}); }
  crash() { this.#tell({data: {type: 'crash'}}); }
}

export const move = (match_id, rev, uci, request_id = `m${rev}`) => ({
  version: 1, type: 'command', request_id, match_id, expected_rev: rev, as_side: rev % 2 ? 'black' : 'white', command: {type: 'play', uci},
});
