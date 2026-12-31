// Trial. What the page holds: `exchange` for the MatchClient of PR 15, one
// writer over all tabs, and the client's journal.
const LOCK = 'thien-ky-host';
const TIMEOUT = 10_000;

export class HostRefused extends Error {
  constructor(why, notes) { super(`the Host cannot run here: ${why}`); this.why = why; this.notes = notes; }
}

export class BrowserHost {
  #module; #worker = null; #pending = new Map(); #release; #channel; #notes = []; #ready = null;
  onlost = () => {};

  /// `takeOver` asks the tab that has the Host now to let go of it.
  static async open(wasm, {takeOver = false, patience = 3000} = {}) {
    const self = new BrowserHost();
    self.#module = await WebAssembly.compileStreaming(fetch(wasm));
    self.#channel = new BroadcastChannel(LOCK);
    if (takeOver) self.#channel.postMessage('let go');
    try {
      await self.#lock(takeOver ? patience : 0);
      await self.#start();
    } catch (e) { self.#letGo(); throw e; }
    const leave = () => { removeEventListener('pagehide', leave); return self.close().then(() => self.onlost()); };
    self.#channel.onmessage = leave;
    // Without this, a reload gives back the clock time since the last checkpoint.
    addEventListener('pagehide', leave);
    return self;
  }

  get notes() { return this.#notes; }

  #lock(patience) {
    return new Promise((resolve, reject) => {
      const options = patience ? {signal: AbortSignal.timeout(patience)} : {ifAvailable: true};
      navigator.locks.request(LOCK, options, (lock) => {
        if (!lock) return reject(new HostRefused('in_use'));
        return new Promise((release) => { this.#release = release; resolve(); });
      }).catch(() => reject(new HostRefused('in_use')));
    });
  }

  #start() {
    this.#ready = new Promise((resolve, reject) => {
      const worker = new Worker(new URL('./host-worker.mjs', import.meta.url), {type: 'module'});
      this.#worker = worker;
      const gone = (e) => { if (this.#worker === worker) this.#drop(e); reject(e); };
      worker.onerror = () => gone(Error('the Host stopped'));
      worker.onmessage = ({data}) => {
        if (data.type === 'ready') resolve();
        if (data.type === 'refused') gone(new HostRefused(data.why, this.#notes));
        if (data.type === 'dead') gone(Error('the Host stopped'));
        if (data.type === 'note') this.#notes.push(data.text);
        if (data.type === 'answer') {
          const answer = JSON.parse(data.text);
          this.#pending.get(answer.request_id)?.resolve(answer);
        }
      };
      worker.postMessage({type: 'open', module: this.#module});
    });
    return this.#ready;
  }

  #drop(e) {
    this.#worker?.terminate(); // which also closes its files
    this.#worker = null;
    for (const waiting of [...this.#pending.values()]) waiting.reject(e);
  }

  #letGo() { this.#drop(Error('the Host is closed')); this.#channel?.close(); this.#release?.(); this.#release = null; }

  /// One request, one answer, or a rejection when nobody can know the outcome.
  exchange = async (request) => {
    if (!this.#release) throw Error('the Host is closed');
    if (!this.#worker) this.#start().catch(() => {}); // it had stopped
    await this.#ready;
    const id = request.request_id;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => finish(reject)(Error('no answer in time')), TIMEOUT);
      const finish = (how) => (value) => { clearTimeout(timer); this.#pending.delete(id); how(value); };
      this.#pending.set(id, {resolve: finish(resolve), reject: finish(reject)});
      this.#worker.postMessage({type: 'message', text: JSON.stringify(request)});
    });
  };

  /// Ends in good order: the clocks are written up to now.
  async close() {
    const worker = this.#worker;
    if (worker) await new Promise((resolve) => {
      worker.addEventListener('message', ({data}) => data.type === 'closed' && resolve());
      setTimeout(resolve, 1000);
      worker.postMessage({type: 'close'});
    });
    this.#letGo();
  }

  /// Only for tests: as if the Host had panicked.
  crash() { this.#worker.postMessage({type: 'crash'}); }
}

/// The journal that MatchClient asks for: one record, on disk before `save`
/// returns. Only the tab that has the Host may use it.
export async function openJournal() {
  const wait = (r) => new Promise((resolve, reject) => { r.onsuccess = () => resolve(r.result); r.onerror = () => reject(r.error); });
  const opening = indexedDB.open('thien-ky-client', 1);
  opening.onupgradeneeded = () => opening.result.createObjectStore('pending');
  const db = await wait(opening);
  const change = (action) => new Promise((resolve, reject) => {
    const tx = db.transaction('pending', 'readwrite', {durability: 'strict'});
    tx.oncomplete = () => resolve(); tx.onabort = () => reject(tx.error ?? Error('refused'));
    action(tx.objectStore('pending'), () => tx.abort());
  });
  return {
    load: async () => (await wait(db.transaction('pending').objectStore('pending').get('one'))) ?? null,
    save: (request) => change((store, refuse) => {
      store.get('one').onsuccess = ({target}) => {
        if (target.result && JSON.stringify(target.result) !== JSON.stringify(request)) return refuse();
        store.put(structuredClone(request), 'one');
      };
    }),
    clear: (id) => change((store, refuse) => {
      store.get('one').onsuccess = ({target}) => target.result?.request_id === id ? store.delete('one') : refuse();
    }),
  };
}
