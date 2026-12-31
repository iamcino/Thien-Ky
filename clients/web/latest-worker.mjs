// Cancellation primitive for the future browser Host/engine adapter.
// This is an internal Worker envelope, NOT a new wire-v1 operation.
// The caller supplies the current authoritative match/rev and must never
// commit machine moves on the UI's authority. A result is only a candidate.
export class LatestWorker {
  #spawn; #current; #active = null; #sequence = 0;
  constructor(spawn, current) {
    if (typeof spawn !== 'function' || typeof current !== 'function') throw Error('worker factory and current context required');
    this.#spawn=spawn; this.#current=current;
  }
  stop() {
    const active = this.#active;
    if (!active) return;
    this.#active = null; // invalidate before terminate, even if a reply is queued
    try { active.worker.terminate(); } finally { active.resolve({status:'cancelled'}); }
  }
  run({match_id, rev}, payload) {
    this.stop();
    const search_id = ++this.#sequence;
    if (!Number.isSafeInteger(search_id)) throw Error('search id exhausted');
    const context = {match_id,rev,search_id};
    if (typeof match_id !== 'string' || !Number.isSafeInteger(rev) || rev < 0) throw Error('invalid context');
    const current=this.#current();
    if (current?.match_id !== match_id || current.rev !== rev) return Promise.resolve({status:'stale'});
    return new Promise((resolve,reject) => {
      const worker=this.#spawn();
      const active={worker,resolve,context};
      this.#active=active;
      const finish=(value,error) => {
        if (this.#active !== active) return;
        this.#active=null;
        try { worker.terminate(); } finally { error ? reject(error) : resolve(value); }
      };
      worker.onmessage = ({data}) => {
        if (this.#active !== active || data?.match_id !== match_id || data.rev !== rev || data.search_id !== search_id) return;
        const latest = this.#current();
        finish(latest?.match_id === match_id && latest.rev === rev ?
          {status:'result', context, value:data.value} : {status:'stale'});
      };
      worker.onerror = () => finish(null, new Error('search worker failed'));
      worker.onmessageerror = () => finish(null, new Error('invalid search worker message'));
      try {worker.postMessage({...context,payload});}
      catch(e) {finish(null,e);}
    });
  }
}
