// What a page holds of the Host: the adapter that `openLocalBrowserSession` in
// `clients/web` asks for. Which tab may have the Host, and the journal of the
// client, are the session's; open it through that one.
/// No answer within this time: nobody knows what became of the request.
const TIMEOUT = 10_000;

/// The Host cannot run here now. `why` is one of
/// `in_use`: something else has its files open, which the session should not let happen;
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

/// The `openHost` of a session. `wasm` is the address of tk_host_web.wasm or a
/// WebAssembly.Module. `onleft` is called if the browser brings back a page that
/// had been left, and whose Host is closed since: open a new session. `onnote`
/// gets what the Host has to say to developers.
export const browserHost = (wasm, options = {}) => (actorKey) => BrowserHost.open(wasm, actorKey, options);

class BrowserHost {
  #module; #actor; #onleft; #onnote; #worker = null; #ready = null;
  #waiting = new Map(); #calls = 0; #notes = []; #closing = null; #giveUp = null;

  static async open(wasm, actor, {onleft = () => {}, onnote = (text) => console.warn('tk-host:', text)}) {
    if (!navigator.storage?.getDirectory) throw new HostRefused('storage_blocked');
    const self = new BrowserHost();
    self.#actor = actor; self.#onleft = onleft; self.#onnote = onnote;
    self.#module = wasm instanceof WebAssembly.Module ? wasm : await WebAssembly.compileStreaming(fetch(wasm));
    addEventListener('pagehide', self.#leave);
    try { await self.#start(); } catch (e) { await self.close(); throw e; }
    return self;
  }

  /// One wire v1 request, one answer. Rejects if nobody can know what became of
  /// it: send the very same request again. After a crash that starts the Host
  /// anew, from what it had stored.
  exchange = async (request) => {
    const text = JSON.stringify(request);
    if (this.#closing) throw Error('the Host is closed');
    await (this.#ready ?? this.#start());
    if (!this.#worker || this.#closing) throw Error('the Host stopped');
    return new Promise((resolve, reject) => {
      const call = this.#calls = (this.#calls + 1) >>> 0;
      const timer = setTimeout(() => settle(reject)(Error('no answer in time')), TIMEOUT);
      const settle = (how) => (value) => { clearTimeout(timer); this.#waiting.delete(call); how(value); };
      this.#waiting.set(call, {resolve: settle(resolve), reject: settle(reject)});
      this.#worker.postMessage({type: 'message', call, text});
    });
  };

  /// Ends in good order: what has been sent is done and the clocks are written
  /// up to now. Takes a second at most and never fails; after it no Worker runs
  /// and nothing is left without an answer or a rejection.
  close() {
    return this.#closing ??= (async () => {
      const worker = this.#worker;
      if (worker) await new Promise((resolve) => {
        worker.addEventListener('message', ({data}) => { if (data.type === 'closed' || data.type === 'dead') resolve(); });
        worker.postMessage({type: 'close'});
        setTimeout(resolve, 1000);
      });
      removeEventListener('pagehide', this.#leave);
      this.#drop(Error('the Host is closed')); // which a failed start has done already
    })();
  }

  // Without this the clock would get back the time since it was last written.
  #leave = ({persisted}) => {
    if (persisted) addEventListener('pageshow', () => this.#onleft(), {once: true});
    this.close();
  };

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
        if (type === 'note') { this.#notes.push(text); this.#onnote(text); }
        if (type === 'refused') gone(new HostRefused(why, this.#notes));
        if (type === 'dead') gone(Error('the Host stopped'));
      };
      worker.postMessage({type: 'open', module: this.#module, actor: this.#actor});
    });
  }

  #drop(e) {
    this.#worker?.terminate(); // which also closes its files
    this.#worker = this.#ready = null;
    this.#giveUp?.(e);
    for (const waiting of [...this.#waiting.values()]) waiting.reject(e);
  }

  /// Only for tests: as if the Host had panicked.
  crash() { this.#worker.postMessage({type: 'crash'}); }
}
