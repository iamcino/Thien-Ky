// Which Worker does which search. The Host's Worker uses it.
//
// Every match against the machine has a Worker of its own, because the engine
// gets to know the match it plays, and hints share one. A search cannot be
// stopped from outside, so cancelling one ends its Worker; the next search for
// that match starts a new one.
/// Each takes some 35 MB once it has searched.
const MOST = 3;
/// A Worker that gives no sign of itself by then is broken: its file may never
/// have come. How long it thinks after that is the search's own affair.
const TIMEOUT = 10_000;

export class Engines {
  #workers = new Map(); #start; #found;
  /// `start` makes a Worker. `found(id, text)` gets every result, once, unless
  /// the search was cancelled; the text is empty if the search failed.
  constructor(start, found) { this.#start = start; this.#found = found; }

  /// `false` if all Workers are busy. The Host then tries again a second later.
  search(id, key, ask) {
    if (this.#workers.get(key)?.id != null) return false;
    const known = this.#workers.get(key) ?? this.#make(key);
    if (!known) return false;
    this.#workers.delete(key); this.#workers.set(key, known); // the latest last
    known.id = id;
    // A new Worker takes a while to come, and the player's clock does not wait.
    // Only this clock can tell how long: no two Workers need agree on the time.
    const asked = performance.now();
    known.send = () => known.worker.postMessage({type: 'think', ask, late_ms: performance.now() - asked});
    if (known.ready) known.send();
    return true;
  }
  cancel(id) {
    for (const [key, known] of this.#workers) if (known.id === id) this.#end(key);
  }
  /// The match is over or deleted. Its search is cancelled before, if any.
  forget(key) { this.#end(key); }
  close() { for (const key of [...this.#workers.keys()]) this.#end(key); }

  #make(key) {
    if (this.#workers.size >= MOST) {
      const idle = [...this.#workers].find(([, known]) => known.id === null);
      if (!idle) return null;
      this.#end(idle[0]);
    }
    const known = {worker: this.#start(), id: null, ready: false};
    known.timer = setTimeout(() => this.#done(key, known, null), TIMEOUT);
    known.worker.onmessage = ({data}) => {
      if (this.#workers.get(key) !== known) return; // ended meanwhile
      clearTimeout(known.timer);
      if (data !== 'ready') return this.#done(key, known, data);
      known.ready = true; known.send();
    };
    known.worker.onerror = (e) => { e.preventDefault?.(); this.#done(key, known, null); };
    this.#workers.set(key, known);
    return known;
  }
  /// `null` says that the Worker is broken.
  #done(key, known, text) {
    if (this.#workers.get(key) !== known) return; // ended meanwhile
    const {id} = known;
    known.id = null;
    if (text === null) this.#end(key);
    if (id !== null) this.#found(id, text ?? '');
  }
  #end(key) {
    const known = this.#workers.get(key);
    clearTimeout(known?.timer); known?.worker.terminate();
    this.#workers.delete(key);
  }
}
