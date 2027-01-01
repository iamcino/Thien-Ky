// What a page holds of the Host: `exchange` and `journal`, as the MatchClient in
// `clients/web` asks for them. Over all tabs of this site only one page has the
// Host at a time.
const LOCK = 'thien-ky-host';
/// How long a page that is just going, or the other tab, gets to let go.
const PATIENCE = {open: 1000, takeOver: 4000};
/// No answer within this time: nobody knows what became of the request.
const TIMEOUT = 10_000;

/// The Host cannot run here now. `why` is one of
/// `in_use`: another tab has it, see `takeOver`;
/// `storage_blocked`: the browser keeps no files for this site;
/// `storage_full`: there is no room for the first file;
/// `too_new`: a newer version of the site has written the matches, so reload;
/// `database`: the stored matches cannot be read.
export class HostRefused extends Error {
  constructor(why, notes = []) {
    super(`the Host cannot run here: ${[why, ...notes].join('; ')}`);
    this.name = 'HostRefused';
    this.why = why;
  }
}

export class BrowserHost {
  #module; #worker = null; #ready = null; #release = null; #channel = null; #journal = null;
  #waiting = new Map(); #calls = 0; #notes = []; #closing = false; #giveUp = null;

  /// Called once if this page loses the Host without having closed it:
  /// `taken` by another tab, or `left` when the browser brings back a page
  /// that had been left. Open it again if the person wants to go on here.
  onlost = (_why) => {};
  /// Gets what the Host has to say to developers.
  onnote = (text) => console.warn('tk-host:', text);

  /// `wasm` is the address of tk_host_web.wasm or a WebAssembly.Module.
  /// `takeOver` asks the tab that has the Host to let go of it.
  static async open(wasm, {takeOver = false} = {}) {
    if (!navigator.locks || !navigator.storage?.getDirectory) throw new HostRefused('storage_blocked');
    const self = new BrowserHost();
    self.#module = wasm instanceof WebAssembly.Module ? wasm : await WebAssembly.compileStreaming(fetch(wasm));
    self.#channel = new BroadcastChannel(LOCK);
    if (takeOver) self.#channel.postMessage('let go');
    try {
      await self.#lock(takeOver ? PATIENCE.takeOver : PATIENCE.open);
      await self.#start();
      self.#journal = await openJournal(() => self.#release !== null);
    } catch (e) { self.#letGo(); throw e; }
    self.#channel.onmessage = async () => { if (await self.close()) self.onlost('taken'); };
    addEventListener('pagehide', self.#leave);
    return self;
  }

  get journal() { return this.#journal; }

  /// One wire v1 request, one answer. Rejects if nobody can know what became of
  /// it: send the very same request again. After a crash that starts the Host
  /// anew, from what it had stored.
  exchange = async (request) => {
    const text = JSON.stringify(request);
    if (!this.#release) throw Error('the Host is closed');
    await (this.#ready ?? this.#start());
    if (!this.#worker) throw Error('the Host stopped');
    return new Promise((resolve, reject) => {
      const call = this.#calls = (this.#calls + 1) >>> 0;
      const timer = setTimeout(() => settle(reject)(Error('no answer in time')), TIMEOUT);
      const settle = (how) => (value) => { clearTimeout(timer); this.#waiting.delete(call); how(value); };
      this.#waiting.set(call, {resolve: settle(resolve), reject: settle(reject)});
      this.#worker.postMessage({type: 'message', call, text});
    });
  };

  /// Ends in good order: what has been sent is done, the clocks are written up
  /// to now, and another tab may open the Host. `false` if it was closed before.
  async close() {
    if (!this.#release || this.#closing) return false;
    this.#closing = true;
    const worker = this.#worker;
    if (worker) await new Promise((resolve) => {
      worker.addEventListener('message', ({data}) => { if (data.type === 'closed') resolve(); });
      worker.postMessage({type: 'close'});
      setTimeout(resolve, 1000);
    });
    this.#letGo();
    return true;
  }

  // Without this the clock would get back the time since it was last written.
  #leave = ({persisted}) => {
    if (persisted) addEventListener('pageshow', () => this.onlost('left'), {once: true});
    this.close();
  };

  #lock(patience) {
    return new Promise((resolve, reject) => {
      navigator.locks.request(LOCK, {signal: AbortSignal.timeout(patience)}, () =>
        new Promise((release) => { this.#release = release; resolve(); })
      ).catch(() => reject(new HostRefused('in_use')));
    });
  }

  #start() {
    this.#notes = [];
    return this.#ready = new Promise((resolve, reject) => {
      const worker = this.#worker = new Worker(new URL('./host-worker.mjs', import.meta.url), {type: 'module'});
      const gone = (e) => { if (this.#worker === worker) this.#drop(e); };
      const timer = setTimeout(() => gone(Error('the Host does not start')), TIMEOUT);
      this.#giveUp = (e) => { clearTimeout(timer); reject(e); };
      worker.onerror = (e) => gone(Error(`the Host stopped: ${e.message ?? 'its Worker cannot run'}`));
      worker.onmessage = ({data}) => {
        const {type, call, text, why} = data;
        if (type === 'ready') { clearTimeout(timer); resolve(); }
        if (type === 'answer') this.#waiting.get(call)?.resolve(JSON.parse(text));
        if (type === 'rejected') this.#waiting.get(call)?.reject(TypeError('not a wire v1 request'));
        if (type === 'note') { this.#notes.push(text); this.onnote(text); }
        if (type === 'refused') gone(new HostRefused(why, this.#notes));
        if (type === 'dead') gone(Error('the Host stopped'));
      };
      worker.postMessage({type: 'open', module: this.#module});
    });
  }

  #drop(e) {
    this.#worker?.terminate(); // which also closes its files
    this.#worker = this.#ready = null;
    this.#giveUp?.(e);
    for (const waiting of [...this.#waiting.values()]) waiting.reject(e);
  }

  #letGo() {
    removeEventListener('pagehide', this.#leave);
    this.#drop(Error('the Host is closed'));
    this.#channel?.close();
    this.#release?.();
    this.#release = null;
  }

  /// Only for tests: as if the Host had panicked.
  crash() { this.#worker.postMessage({type: 'crash'}); }
}

// The one request whose outcome the client does not know yet, on the disk
// before `save` returns. It is apart from the Host's own database because it has
// to be written before the Host hears of the request.
async function openJournal(mine) {
  const wait = (r) => new Promise((resolve, reject) => { r.onsuccess = () => resolve(r.result); r.onerror = () => reject(r.error); });
  let db;
  try {
    const opening = indexedDB.open('thien-ky-client', 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore('pending');
    db = await wait(opening);
  } catch (e) { throw new HostRefused(e?.name === 'QuotaExceededError' ? 'storage_full' : 'storage_blocked', [String(e)]); }
  const check = () => { if (!mine()) throw Error('the Host is closed'); };
  /// `action` gets the saved text and the store. What it throws undoes all.
  const change = (action) => new Promise((resolve, reject) => {
    const tx = db.transaction('pending', 'readwrite', {durability: 'strict'}), store = tx.objectStore('pending');
    let refused = null;
    tx.oncomplete = () => resolve();
    tx.onabort = () => reject(refused ?? tx.error ?? Error('the journal cannot be written'));
    store.get('one').onsuccess = ({target}) => {
      try { check(); action(target.result, store); } catch (e) { refused = e; tx.abort(); }
    };
  });
  return {
    async load() {
      check();
      const saved = await wait(db.transaction('pending').objectStore('pending').get('one'));
      return saved === undefined ? null : JSON.parse(saved);
    },
    save(request) {
      const text = JSON.stringify(request);
      return change((saved, store) => {
        if (saved !== undefined && saved !== text) throw Error('the journal holds another request');
        store.put(text, 'one');
      });
    },
    clear(id) {
      return change((saved, store) => {
        if (saved === undefined) return;
        if (JSON.parse(saved).request_id !== id) throw Error('the journal holds another request');
        store.delete('one');
      });
    },
  };
}
