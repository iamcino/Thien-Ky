// Which Worker does which search. The Host's Worker uses it.
//
// Every match against the machine has a Worker of its own, because the engine
// gets to know the match it plays, and hints share one. A search cannot be
// stopped from outside, so cancelling one ends its Worker; the next search for
// that match starts a new one.
//
// Nothing that goes wrong with such a Worker may reach the Host: the search has
// failed then, and that is all. So nothing is thrown from here, and `found` is
// never called from within `search`, where the Host is still at work.
/// Each takes some 35 MB once it has searched.
const MOST = 3;
/// A Worker that is silent for so long is broken, and gives up its place. First
/// its file may never come.
const OPENING = 8_000;
/// A hint thinks for one second. The page waits ten for an answer, however long
/// the Worker took to open, so this counts from the moment it was asked for.
const HINT = 9_000;
/// The machine thinks for five at most, which counts from when it is told to.
const MACHINE = 10_000;
/// Must agree with `searches.rs`.
const HINTS = 'hints';

export class Engines {
  #workers = new Map(); #start; #found; #complain;
  /// `start` makes a Worker. `found(id, text)` gets every result, once, unless
  /// the search was cancelled; the text is empty if the search failed.
  /// `complain` hears why.
  constructor(start, found, complain = () => {}) { this.#start = start; this.#found = found; this.#complain = complain; }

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
    known.send = () => {
      const late_ms = performance.now() - asked;
      this.#expect(key, known, key === HINTS ? HINT - late_ms : MACHINE, 'no result of it in time');
      this.#attempt(key, known, () => known.worker.postMessage({type: 'think', ask, late_ms}));
    };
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
    const known = {worker: null, id: null, ready: false};
    this.#workers.set(key, known);
    this.#expect(key, known, OPENING, 'no sign of it in time');
    this.#attempt(key, known, () => {
      const worker = known.worker = this.#start();
      worker.onmessage = ({data}) => {
        if (this.#workers.get(key) !== known) return; // ended meanwhile
        clearTimeout(known.timer);
        if (data === null) return this.#broken(key, known, 'it cannot go on');
        if (data !== 'ready') return this.#done(known, data);
        known.ready = true; known.send();
      };
      // Unless it is prevented, an error goes on to the page, as the Host's own.
      worker.onerror = (e) => { e.preventDefault?.(); this.#broken(key, known, e.message || 'it cannot run'); };
      worker.onmessageerror = () => this.#broken(key, known, 'nobody can read what it says');
    });
    return known;
  }
  /// If this fails the Worker is broken, but the Host hears of it only later.
  #attempt(key, known, action) {
    try { action(); } catch (e) { this.#expect(key, known, 0, e); }
  }
  /// Broken, unless it says something by then. Nobody waits for an idle one.
  #expect(key, known, ms, why) {
    clearTimeout(known.timer);
    known.timer = setTimeout(() => this.#broken(key, known, why), ms);
  }
  #broken(key, known, why) {
    if (this.#workers.get(key) !== known) return; // ended meanwhile
    this.#complain(`tk-engine: ${why}`);
    this.#end(key);
    this.#done(known, '');
  }
  #done(known, text) {
    const {id} = known;
    known.id = null;
    if (id !== null) this.#found(id, text);
  }
  #end(key) {
    const known = this.#workers.get(key);
    clearTimeout(known?.timer); known?.worker?.terminate();
    this.#workers.delete(key);
  }
}
