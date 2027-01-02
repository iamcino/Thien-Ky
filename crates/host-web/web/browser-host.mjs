// What a page holds of the Host: the adapter that `openLocalBrowserSession` in
// `clients/web` asks for. Which tab may have the Host, and the journal of the
// client, are the session's; open it through that one.
/// No answer within this time: nobody knows what became of the request.
const TIMEOUT = 10_000;
/// The same for all matches at once. Thousands of them take seconds.
const TIMEOUT_MATCHES = 300_000;
/// An upgrade of the database copies it and replays every match twice.
const TIMEOUT_UPGRADE = 300_000;
/// Nobody plays that much; a file of this size is something else, and reading it
/// could take all the memory there is.
const MAX_FILE = 256 * 1024 * 1024;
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
/// `database`: the stored matches cannot be read;
/// `lost`: only without storage: the Host has stopped, and its matches are gone.
export class HostRefused extends Error {
  constructor(why, notes = []) {
    super(`the Host cannot run here: ${[why, ...notes].join('; ')}`);
    this.name = 'HostRefused';
    this.why = why;
  }
}

/// Saving or loading did not happen, and nothing has changed. `why` is one of
/// `not_saved`: the file is no file of saved matches;
/// `too_new`: a newer version of the site has saved it, so reload;
/// `too_large`: no file of saved matches is that large;
/// `storage_full`: there is no room for what is in it;
/// `busy`: too much is waiting, so try again;
/// `database`: the stored matches cannot be read or written.
export class MatchesRefused extends Error {
  constructor(why) {
    super(`the matches cannot be saved or loaded: ${why}`);
    this.name = 'MatchesRefused';
    this.why = why;
  }
}

/// The `openHost` of a session. `wasm` is the address of tk_host_web.wasm or a
/// WebAssembly.Module. `onnote` gets what the Host has to say to developers.
/// `onupgrade` is called if the matches are of an older version and are being
/// upgraded, which can take some seconds; then opening goes on as usual.
/// With `stored: false` all matches are only in memory: they are gone when the
/// page is left or reloaded, or when the Host stops. Do that only if the person
/// has chosen it, and say so for as long as it lasts.
export const browserHost = (wasm, options = {}) => (actorKey) => BrowserHost.open(wasm, actorKey, options);

class BrowserHost {
  #module; #actor; #onnote; #onupgrade; #stored; #worker = null; #ready = null;
  #waiting = new Map(); #calls = 0; #notes = []; #closing = null; #giveUp = null; #running = false; #ran = false;

  static async open(wasm, actor, {stored = true, onnote = (text) => console.warn('tk-host:', text), onupgrade = () => {}}) {
    if (stored && !navigator.storage?.getDirectory) throw new HostRefused('storage_blocked');
    const self = new BrowserHost();
    self.#actor = actor; self.#onnote = onnote; self.#onupgrade = onupgrade; self.#stored = stored;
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
  exchange = (request) => this.#ask('message', JSON.stringify(request), TIMEOUT);

  /// `false` if the matches are only in memory.
  get stored() { return this.#stored; }

  /// Everything this player has created, as a File to keep somewhere else: all
  /// matches with their whole history, also unfinished ones, the studies, and the
  /// puzzles that were opened.
  /// Nothing changes here. `leftOut` counts what nobody could load back.
  async saveMatches() {
    const {text, matches, studies, puzzles, left_out} = checked(await this.#ask('save_matches', '', TIMEOUT_MATCHES));
    const name = `thien-ky-${new Date().toISOString().slice(0, 10)}.jsonl`;
    return {file: new File([text], name, {type: 'application/octet-stream'}), matches, studies, puzzles, leftOut: left_out};
  }

  /// Takes up what such a file (or Blob) holds. This only ever adds; nothing that
  /// is here gets replaced or deleted. Returns the IDs in the file by what became
  /// of them: `{matches, studies, puzzles, unreadable}`, the first three with `added`,
  /// `continued` (the file knew how a match here went on), `known` (is here
  /// already) and `different` (went on otherwise here, which stayed). The snapshot
  /// of a match that is `continued` is out of date, so ask for it again. Puzzles are
  /// there by the IDs of their matches, which begin with `puz-`.
  async loadMatches(file) {
    if (file.size > MAX_FILE) throw new MatchesRefused('too_large');
    return checked(await this.#ask('load_matches', await file.text(), TIMEOUT_MATCHES));
  }

  async #ask(type, text, patience) {
    if (this.#closing) throw Error('the Host is closed');
    await (this.#ready ?? this.#start());
    if (!this.#worker || this.#closing) throw Error('the Host stopped');
    return new Promise((resolve, reject) => {
      const call = this.#calls = (this.#calls + 1) >>> 0;
      const timer = setTimeout(() => settle(reject)(Error('no answer in time')), patience);
      const settle = (how) => (value) => { clearTimeout(timer); this.#waiting.delete(call); how(value); };
      this.#waiting.set(call, {resolve: settle(resolve), reject: settle(reject)});
      this.#worker.postMessage({type, call, text});
    });
  }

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
    // A new Host would know none of the matches and say that they never were.
    if (!this.#stored && this.#ran) throw new HostRefused('lost');
    this.#notes = [];
    let loaded = false;
    return this.#ready = new Promise((resolve, reject) => {
      const worker = this.#worker = new Worker(new URL('./host-worker.mjs', import.meta.url), {type: 'module'});
      const gone = (e) => {
        if (this.#worker !== worker) return;
        if (this.#running || e instanceof HostRefused) return this.#drop(e);
        this.#drop(new HostRefused(loaded ? 'not_started' : 'download_failed', [...this.#notes, e.message]));
      };
      let timer;
      const wait = (ms) => { clearTimeout(timer); timer = setTimeout(() => gone(Error('no sign of it in time')), ms); };
      wait(TIMEOUT);
      this.#giveUp = (e) => { clearTimeout(timer); reject(e); };
      worker.onerror = (e) => gone(Error(`the Host stopped: ${e.message ?? 'its Worker cannot run'}`));
      worker.onmessage = ({data}) => {
        const {type, call, text, why} = data;
        if (type === 'loaded') loaded = true;
        if (type === 'upgrading') { wait(TIMEOUT_UPGRADE); this.#onupgrade(); }
        if (type === 'ready') { clearTimeout(timer); this.#running = this.#ran = true; resolve(); }
        if (type === 'answer') this.#waiting.get(call)?.resolve(JSON.parse(text));
        if (type === 'rejected') this.#waiting.get(call)?.reject(TypeError('not a wire v1 request'));
        if (type === 'note') { this.#notes.push(text); this.#onnote(text); }
        if (type === 'refused') gone(new HostRefused(why, this.#notes));
        if (type === 'dead') gone(Error('the Host stopped'));
      };
      worker.postMessage({type: 'open', module: this.#module, actor: this.#actor, stored: this.#stored});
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

function checked(answer) {
  if (answer.error) throw new MatchesRefused(answer.error);
  return answer;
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
