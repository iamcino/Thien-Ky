// What a page holds of the Host: the adapter that `openLocalBrowserSession` in
// `clients/web` asks for. Which tab may have the Host, and the journal of the
// client, are the session's; open it through that one.
/// No answer within this time: nobody knows what became of the request.
const TIMEOUT = 10_000;
/// The download may take as long as it needs on a slow line, but not stand still
/// for this long.
const STALLED = 15_000;

/// The Host cannot run here now. `why` is one of
/// `download_failed`: a file of the Host does not arrive, or is not what it should be;
/// `left`: the page was left meanwhile;
/// `not_started`: its Worker runs, but the Host in it does not get ready;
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
/// WebAssembly.Module. `onnote` gets what the Host has to say to developers.
export const browserHost = (wasm, options = {}) => (actorKey) => BrowserHost.open(wasm, actorKey, options);

class BrowserHost {
  #module; #actor; #onnote; #worker = null; #ready = null;
  #waiting = new Map(); #calls = 0; #notes = []; #closing = null; #giveUp = null; #running = false;

  static async open(wasm, actor, {onnote = (text) => console.warn('tk-host:', text)}) {
    if (!navigator.storage?.getDirectory) throw new HostRefused('storage_blocked');
    const self = new BrowserHost();
    self.#actor = actor; self.#onnote = onnote;
    // The session can close the Host only once it has it.
    const stop = new AbortController(), leave = () => { stop.abort(new HostRefused('left')); self.close(); };
    addEventListener('pagehide', leave);
    addEventListener('beforeunload', self.#save);
    try {
      self.#module = wasm instanceof WebAssembly.Module ? wasm : await download(wasm, stop);
      await self.#start();
      return self;
    } catch (e) {
      await self.close();
      throw stop.signal.aborted ? stop.signal.reason : e;
    } finally { removeEventListener('pagehide', leave); }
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
  /// up to now. The session calls it when the page is left, too. Takes a second
  /// at most and never fails; after it no Worker runs and nothing is left without
  /// an answer or a rejection.
  close() {
    return this.#closing ??= (async () => {
      const worker = this.#worker;
      if (this.#running) await new Promise((resolve) => {
        worker.addEventListener('message', ({data}) => { if (data.type === 'closed' || data.type === 'dead') resolve(); });
        worker.postMessage({type: 'close'});
        setTimeout(resolve, 1000);
      });
      removeEventListener('beforeunload', this.#save);
      this.#drop(Error('the Host is closed')); // which a failed start has done already
    })();
  }

  // Safari ends the Worker of a page that is left before it gets to `close`, and
  // the clock would get back up to five seconds. This event comes earlier. The
  // person may still stay, so nothing is closed yet.
  #save = () => this.#worker?.postMessage({type: 'save'});

  #start() {
    this.#notes = [];
    let loaded = false;
    return this.#ready = new Promise((resolve, reject) => {
      const worker = this.#worker = new Worker(new URL('./host-worker.mjs', import.meta.url), {type: 'module'});
      const gone = (e) => {
        if (this.#worker !== worker) return;
        if (this.#running || e instanceof HostRefused) return this.#drop(e);
        this.#drop(new HostRefused(loaded ? 'not_started' : 'download_failed', [...this.#notes, e.message]));
      };
      const timer = setTimeout(() => gone(Error('no sign of it in time')), TIMEOUT);
      this.#giveUp = (e) => { clearTimeout(timer); reject(e); };
      worker.onerror = (e) => gone(Error(`the Host stopped: ${e.message ?? 'its Worker cannot run'}`));
      worker.onmessage = ({data}) => {
        const {type, call, text, why} = data;
        if (type === 'loaded') loaded = true;
        if (type === 'ready') { clearTimeout(timer); this.#running = true; resolve(); }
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
    this.#running = false;
    this.#giveUp?.(e);
    for (const waiting of [...this.#waiting.values()]) waiting.reject(e);
  }

  /// Only for tests: as if the Host had panicked.
  crash() { this.#worker.postMessage({type: 'crash'}); }
}

/// Gets the program, unless it stands still, the page is left, or what comes is
/// something else. Not `compileStreaming`: that one cannot be watched, and wants
/// a server that knows the type of the file.
async function download(address, stop) {
  let timer;
  const watch = () => {
    clearTimeout(timer);
    timer = setTimeout(() => stop.abort(new HostRefused('download_failed', ['nothing came any more'])), STALLED);
  };
  const stopped = new Promise((_, reject) => stop.signal.addEventListener('abort', () => reject(stop.signal.reason)));
  stopped.catch(() => {});
  const arrives = (what) => { watch(); return Promise.race([what, stopped]); };
  try {
    const answer = await arrives(fetch(address, {signal: stop.signal}));
    if (!answer.ok) throw Error(`HTTP ${answer.status}`);
    const reader = answer.body.getReader(), parts = [];
    for (;;) {
      const {done, value} = await arrives(reader.read());
      if (done) break;
      parts.push(value);
    }
    return await arrives(WebAssembly.compile(await new Blob(parts).arrayBuffer()));
  } catch (e) {
    throw e instanceof HostRefused ? e : new HostRefused('download_failed', [String(e)]);
  } finally { clearTimeout(timer); }
}
