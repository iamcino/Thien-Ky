// A3 client-side presentation state. Host alone decides/commits chess, clock,
// seats and result. exchange() is a trusted, decoded wire-v1 transport seam;
// it MUST validate wire messages, bind actor and reject disconnects/timeouts.
// This file does not implement a Host, transport protocol, or engine.
const side = s => s === 'white' || s === 'black';
const uint = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const id = s => typeof s === 'string' && /^[A-Za-z0-9][A-Za-z0-9._~-]{0,127}$/.test(s) && !/\s/.test(s);
const uci = s => typeof s === 'string' && /^[a-h][1-8][a-h][1-8][qrbn]?$/.test(s) && !/\s/.test(s) && s.slice(0,2) !== s.slice(2,4);
const freeze = o => { if (o && typeof o === 'object') { for (const v of Object.values(o)) freeze(v); Object.freeze(o); } return o; };
const copy = o => freeze(structuredClone(o));
const require = (ok, message) => { if (!ok) throw new Error(message); };

export function position(fen) {
  // Presentation decoding only. Do not infer legality or terminal state.
  const fields = typeof fen === 'string' ? fen.split(' ') : [];
  require(fields.length === 6 && ['w','b'].includes(fields[1]), 'invalid FEN');
  const rows = fields[0].split('/'), board = {};
  require(rows.length === 8, 'invalid FEN ranks');
  for (const [i,row] of rows.entries()) {
    let file = 0;
    for (const p of row) {
      if (/^[1-8]$/.test(p)) file += Number(p);
      else {
        require(/^[prnbqkPRNBQK]$/.test(p) && file < 8, 'invalid FEN square');
        board['abcdefgh'[file++] + (8-i)] = p;
      }
    }
    require(file === 8, 'invalid FEN width');
  }
  return freeze(board);
}

function validateSnapshot(s) {
  // Guard the fields this presenter relies on. Full JSON schema/token
  // validation is the transport's job, not a second wire contract.
  require(s && id(s.match_id) && uint(s.rev) && side(s.side_to_move) &&
    typeof s.paused === 'boolean' && (s.outcome === null || typeof s.outcome === 'object') &&
    s.settings?.policy && Array.isArray(s.history) && Array.isArray(s.legal_moves) &&
    s.legal_moves.every(uci) && Array.isArray(s.controlled_sides) &&
    s.controlled_sides.every(side), 'invalid snapshot');
  position(s.fen);
  const c = s.clock;
  require(c === null || c && uint(c.sample_seq) && uint(c.white_ms) && uint(c.black_ms) &&
    (c.running === null || side(c.running)), 'invalid clock');
}

export class MatchClient {
  #exchange; #makeId; #now; #journal; #snapshot = null; #match = null; #generation = 0;
  #serial = 0; #applied = 0; #receivedAt = 0; #frozenAt = null; #pending = null;
  #blocked = false; #hint = null; #review = null; #hintResult = null;
  #error = null; #fresh = false; #floor = 0;
  constructor(exchange, {makeId = () => crypto.randomUUID(), now = () => performance.now(), journal = null, signal = null} = {}) {
    require(typeof exchange === 'function', 'transport required');
    if (journal !== null) require(['load','save','clear'].every(k => typeof journal[k] === 'function'), 'invalid journal');
    this.#exchange = exchange; this.#makeId = makeId; this.#now = now; this.#journal = journal;
    // A retired browser session may not keep a playable clock or board.
    if(signal){
      const lost=()=>this.#disconnect();
      signal.addEventListener('abort',lost,{once:true});
      if(signal.aborted)lost();
    }
  }
  get snapshot() { return this.#snapshot; }
  get pending() { return this.#pending?.request ?? null; }
  get matchId() { return this.#match; }
  get review() { return this.#review; }
  get hint() { return this.#hintResult; }
  get error() { return this.#error; }
  get connected() { return this.#fresh; }

  #request(type, payload) {
    const request_id = this.#makeId();
    require(id(request_id), 'invalid request id');
    return copy({version:1, type, request_id, ...payload});
  }
  async #call(request, wanted) {
    const response = await this.#exchange(request);
    require(response && response.version === 1 && response.request_id === request.request_id &&
      (response.type === wanted || response.type === 'error'), 'unmatched wire response');
    if (response.type === 'error') require(typeof response.code === 'string' &&
      (response.current_rev === null || uint(response.current_rev)), 'invalid error');
    return copy(response);
  }
  #disconnect() {
    this.#generation++; // old transport replies may not reconnect this client
    this.#fresh = false;
    this.#frozenAt ??= this.#now();
    this.#hint = null; this.#hintResult = null;
  }
  #reset(match) {
    this.#match = match; this.#snapshot = null; this.#floor = 0;
    this.#applied = 0; this.#blocked = false; this.#review = null; this.#frozenAt = null;
    this.#hint = null; this.#hintResult = null; this.#error = null; this.#disconnect();
  }
  #invalidate(code, clearSnapshot = false) {
    // In-flight responses issued before a permission/revision failure must
    // not re-enable input. Keep pending receipt identity for explicit retry.
    this.#blocked = true; this.#review = null;
    this.#error = code; this.#disconnect();
    if (clearSnapshot) this.#snapshot = null;
  }
  #apply(s, serial, receipt = false) {
    validateSnapshot(s);
    require(s.match_id === this.#match, 'response for another match');
    if (s.rev < this.#floor) return false;
    const old = this.#snapshot;
    if (old && s.rev === old.rev) {
      if (s.clock !== null && old.clock !== null && s.clock.sample_seq <= old.clock.sample_seq) return false;
      // Untimed snapshots can change seats without incrementing rev.
      // Never let a replay receipt replace current same-revision permissions.
      if (receipt || serial < this.#applied && (s.clock === null || old.clock === null)) return false;
    }
    if (!old || s.rev !== old.rev) {
      this.#review = null; this.#hint = null; this.#hintResult = null;
    } else if (!s.controlled_sides.includes(s.side_to_move)) {
      this.#hint = null; this.#hintResult = null;
    }
    this.#snapshot = s; this.#floor = s.rev; this.#applied = Math.max(this.#applied,serial);
    this.#receivedAt = this.#now(); this.#frozenAt = null;
    this.#fresh = true; this.#blocked = false; this.#error = null;
    return true;
  }
  async open(matchId) {
    require(id(matchId) && !this.#pending, 'invalid match or unresolved mutation');
    this.#reset(matchId);
    return this.poll();
  }
  async poll() {
    require(this.#match, 'no match');
    const generation = this.#generation, serial = ++this.#serial;
    const request = this.#request('get_snapshot', {match_id:this.#match});
    try {
      const r = await this.#call(request,'snapshot');
      if (generation !== this.#generation) return false;
      if (r.type === 'error') {
        if (serial < this.#applied) return false;
        this.#invalidate(r.code, r.code === 'not_found' || r.code === 'forbidden');
        return false;
      }
      return this.#apply(r.snapshot, serial);
    } catch (e) {
      if (generation === this.#generation && serial >= this.#applied) this.#disconnect();
      throw e;
    }
  }
  // The optional single-writer journal belongs to the local Host adapter's
  // session/actor. save must complete durably before exchange (reject atomically); clear must
  // delete only the matching request. Browser storage/locking is not a Host.
  async restorePending() {
    require(this.#journal && !this.#pending && !this.#match,'restore before opening a match');
    // Reserve the mutation lane while storage is being read.
    const sentinel={request:null,inFlight:true}; this.#pending=sentinel;
    try {
      const request = await this.#journal.load();
      if (request === null) {this.#pending=null;return null;}
      require(request?.version === 1 && id(request.request_id) &&
        (request.type === 'create_match' && request.settings ||
          request.type === 'command' && id(request.match_id) && uint(request.expected_rev) &&
          side(request.as_side) && request.command), 'invalid saved mutation');
      this.#reset(request.type === 'command' ? request.match_id : null);
      this.#pending={request:copy(request),inFlight:false,attempted:true,uncertain:true,retryable:false};
      return this.#pending.request;
    } catch(e) {this.#pending=null;throw e;}
  }
  async create(settings) {
    require(!this.#pending, 'unresolved mutation');
    this.#reset(null);
    return this.#mutate(this.#request('create_match',{settings}));
  }
  get playable() {
    const s = this.#snapshot;
    return !!(s && this.#fresh && !this.#blocked && !this.#pending && !this.#review && !s.paused &&
      s.outcome === null && s.controlled_sides.includes(s.side_to_move));
  }
  targets(from) {
    return this.playable && typeof from === 'string' && /^[a-h][1-8]$/.test(from) ? this.#snapshot.legal_moves.filter(m => m.slice(0,2) === from) : [];
  }
  async command(asSide, command) {
    const s = this.#snapshot;
    require(s && this.#fresh && !this.#blocked && !this.#pending && !this.#review &&
      s.outcome === null && s.controlled_sides.includes(asSide), 'command currently disabled');
    if (command.type === 'play') require(this.playable && s.side_to_move === asSide &&
      s.legal_moves.includes(command.uci), 'move not supplied by Host');
    return this.#mutate(this.#request('command',{
      match_id:s.match_id, expected_rev:s.rev, as_side:asSide, command
    }));
  }
  async #mutate(request) {
    this.#pending = {request, inFlight:false,attempted:false,uncertain:false,retryable:false};
    return this.retry();
  }
  async retry() {
    const pending = this.#pending;
    require(pending && !pending.inFlight, 'no retryable mutation');
    pending.inFlight = true;
    let exchanged=false;
    const generation = this.#generation, serial = ++this.#serial, request = pending.request;
    try {
      if (this.#journal) await this.#journal.save(request);
      exchanged=true; pending.attempted=true; pending.retryable=false;
      const r = await this.#call(request,'receipt');
      if (r.type === 'error') {
        // Busy/unavailable: exact retry is safe, never create a new command ID.
        if (['forbidden','not_found','stale_revision','request_conflict'].includes(r.code)) {
          this.#invalidate(r.code, ['not_found','forbidden'].includes(r.code));
        } else { this.#error = r.code; if (['busy','unavailable'].includes(r.code)) {pending.retryable=true;this.#disconnect();} }
        if (!['busy','unavailable'].includes(r.code)) {
          if (this.#journal) await this.#journal.clear(request.request_id);
          this.#pending = null;
        }
        return r;
      }
      validateSnapshot(r.snapshot);
      if (request.type === 'create_match') {
        require(!this.#match || this.#match === r.snapshot.match_id, 'create receipt match mismatch');
        this.#match = r.snapshot.match_id;
      } else require(r.snapshot.match_id === request.match_id, 'receipt match mismatch');
      // A replay might already be behind current rev/sample, or predate a
      // permission failure. Retire its pending ID without restoring its state.
      if (pending.uncertain) {
        // An exact retry can return the original receipt, not a new clock
        // sample. Confirm its revision but never refresh from that receipt.
        // Preserve a sufficiently recent authoritative poll, if already read.
        this.#floor = Math.max(this.#floor,r.snapshot.rev);
        const current = this.#snapshot;
        const caughtUp = current && (current.rev > r.snapshot.rev ||
          current.rev === r.snapshot.rev &&
          (r.snapshot.clock === null || current.clock !== null &&
            current.clock.sample_seq >= r.snapshot.clock.sample_seq));
        if (!this.#fresh || !caughtUp) this.#disconnect();
      } else if (generation === this.#generation && !this.#blocked) {
        this.#apply(r.snapshot,serial,true);
      }
      if (this.#journal) await this.#journal.clear(request.request_id);
      this.#pending = null;
      return r;
    } catch (e) {
      if(exchanged)pending.uncertain=true;
      this.#disconnect();
      throw e;
    } finally { pending.inFlight = false; }
  }
  async abandonRetry() {
    const p=this.#pending;
    // Busy/unavailable proves THIS attempt did not commit, not that an
    // earlier lost attempt did not. Never discard an ambiguous mutation.
    require(p && !p.inFlight && !p.uncertain && (!p.attempted || p.retryable),'cannot abandon unresolved mutation');
    p.inFlight=true;
    try {
      // A rejected atomic save before the first exchange created no
      // durable record. In particular, storage may refuse clear as well.
      if(this.#journal && p.attempted)await this.#journal.clear(p.request.request_id);
      this.#pending=null;
    } finally {p.inFlight=false;}
  }
  #readError(code) {
    if (['not_found','forbidden','stale_revision'].includes(code)) this.#invalidate(code, code !== 'stale_revision');
    else this.#error = code;
  }
  // Read-only history; return to live before sending any command.
  async readPly(ply) {
    const s = this.#snapshot;
    require(s && this.#fresh && uint(ply) && ply <= s.history.length && !this.#pending,'invalid review');
    const gen = this.#generation, serial = ++this.#serial;
    const request = this.#request('review',{match_id:s.match_id,expected_rev:s.rev,ply});
    const token = {serial, match: s.match_id, rev:s.rev, ply};
    this.#review = token; this.#hintResult = null;
    try {
      const r = await this.#call(request,'review');
      if (this.#review !== token || gen !== this.#generation || this.#snapshot?.rev !== s.rev) return null;
      if (r.type === 'error') {this.#review = null; this.#readError(r.code);return r;}
      require(r.match_id === s.match_id && r.rev === s.rev && r.ply === ply, 'review mismatch');
      position(r.fen);
      this.#review = r; return r;
    } catch (e) {if (this.#review === token) {this.#review=null;this.#disconnect();}throw e;}
  }
  live() { this.#review = null; }
  async requestHint() {
    const s = this.#snapshot;
    require(this.playable && s.settings.policy.allow_hint && !this.#hint, 'hint disabled');
    const request = this.#request('hint',{match_id:s.match_id,expected_rev:s.rev,as_side:s.side_to_move});
    const token = {request, generation:this.#generation};
    this.#hintResult = null; this.#hint = token;
    try {
      const r = await this.#call(request,'hint');
      if (this.#hint !== token || token.generation !== this.#generation || this.#snapshot?.rev !== s.rev || this.#review) return null;
      if (r.type === 'error') {this.#readError(r.code);return r;}
      require(r.match_id === s.match_id && r.rev === s.rev && this.#snapshot.legal_moves.includes(r.uci),'hint mismatch');
      this.#hintResult = r; return r;
    } catch(e) {if(this.#hint === token)this.#disconnect();throw e;} finally { if (this.#hint === token) this.#hint = null; }
  }
  async cancelHint() {
    const token = this.#hint; this.#hint=null; this.#hintResult=null;
    if (!token) return null;
    const request = this.#request('cancel_hint',{match_id:token.request.match_id,target_request_id:token.request.request_id});
    const r = await this.#call(request,'hint_cancelled');
    if (r.type !== 'error') require(r.match_id === request.match_id && r.target_request_id === request.target_request_id,'cancel mismatch');
    return r;
  }
  clock() {
    const c = this.#snapshot?.clock;
    if (!c) return null;
    const elapsed = Math.max(0,(this.#frozenAt ?? this.#now())-this.#receivedAt);
    return freeze({white_ms:Math.max(0,c.white_ms-(c.running === 'white'? elapsed:0)),
      black_ms:Math.max(0,c.black_ms-(c.running === 'black'? elapsed:0)),running:c.running,
      sample_seq:c.sample_seq, connected:this.#fresh});
  }
}
