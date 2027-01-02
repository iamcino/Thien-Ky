// Local browser mutation outbox. This is NOT persistence for the Host itself.
// One origin-wide writer lease; one durable unresolved mutation. Host adapter
// must provide a stable non-secret local actor key and hold the lease until
// all its exchanges have settled. Do not use this for multi-device/online Host.
const DB = 'thien-ky-local-outbox-v1';
const LOCK = 'thien-ky-local-host-writer-v1';
const STORE = 'outbox', SLOT = 'pending';
const id = s => typeof s === 'string' && /^[A-Za-z0-9][A-Za-z0-9._~-]{0,127}$/.test(s);
const ensure = (ok,reason) => { if (!ok) throw Error(reason); };
const deferred = () => { let resolve,reject; const promise=new Promise((a,b)=>{resolve=a;reject=b});return {promise,resolve,reject}; };

// Canonical equality of JSON objects, not a wire-schema validator. Reject
// non-JSON values rather than losing them during serialization.
function canonical(value) {
  if(value===null || typeof value==='string' || typeof value==='boolean')return JSON.stringify(value);
  if(typeof value==='number'){ensure(Number.isFinite(value)&&!Object.is(value,-0),'non-JSON number');return JSON.stringify(value);}
  if(Array.isArray(value)){
    const parts=[];
    for(let i=0;i<value.length;i++){
      ensure(Object.hasOwn(value,i),'sparse JSON array');
      parts.push(canonical(value[i]));
    }
    return '['+parts.join(',')+']';
  }
  ensure(value && Object.getPrototypeOf(value)===Object.prototype,'non-JSON object');
  return '{'+Object.keys(value).sort().map(k=>JSON.stringify(k)+':'+canonical(value[k])).join(',')+'}';
}
function mutation(request) {
  ensure(request?.version===1&&id(request.request_id)&&
    ['create_match','command'].includes(request.type),'invalid journal mutation');
  return canonical(request);
}
function database() {
  return new Promise((resolve,reject)=>{
    const request=indexedDB.open(DB,1);
    let refused=false;
    request.onupgradeneeded=()=>request.result.createObjectStore(STORE);
    request.onblocked=()=>{refused=true;reject(Error('journal upgrade blocked'));};
    request.onerror=()=>reject(request.error??Error('journal open failed'));
    request.onsuccess=()=>{
      if(refused){request.result.close();return;}
      resolve(request.result);
    };
  });
}

// Local errors are not wire error codes. UI can distinguish contention from
// an invalidated session without inspecting localized text.
const localError=(code,message)=>Object.assign(Error(message),{code});

// Exported acquisition returns immediately with a busy error if another
// context owns the writer. No localStorage timeouts, lease stealing, or fallback
// to an in-memory outbox. Secure context + Web Locks + IndexedDB are required.
// Session wrapper holds on pagehide until its Host has stopped; standalone
// journal callers have no Host and release automatically.
export async function openBrowserJournal(actorKey,{holdOnPageHide=false}={}) {
  ensure(id(actorKey),'invalid local actor key');
  ensure(globalThis.isSecureContext && globalThis.navigator?.locks && globalThis.indexedDB,
    'durable browser journal unavailable');
  const acquired=deferred(), release=deferred(), lifetime=new AbortController();
  let db=null, closed=false, obsolete=false, closing=null, releasing=false;
  const active=new Map();
  const finishRelease=()=>{releasing=true;release.resolve();};
  const invalidate=()=>{
    if(lifetime.signal.aborted)return;
    closed=true;
    const reason=localError('local_session_lost','journal closed: local writer lease lost');
    // Invalidate before notifying the session, even if the browser restores
    // this exact JavaScript heap from bfcache. No old transaction may write.
    // Safari can omit onabort if db.close() follows abort. Also a commit
    // may already be durable without oncomplete reaching this page. Retire
    // every unsettled promise now; the next lease reads the actual record.
    for(const [tx,{reject}] of active){
      try{tx.abort();}catch{/* already committed or aborted */}
      reject(reason);
    }
    db?.close();
    lifetime.abort(reason);
    acquired.reject(reason);
  };
  const pagehide=()=>{
    invalidate();
    if(!holdOnPageHide)finishRelease();
  };
  globalThis.addEventListener('pagehide',pagehide);
  const held=navigator.locks.request(LOCK,{mode:'exclusive',ifAvailable:true},async lock=>{
    if(!lock)throw localError('local_host_busy','local Host already open in another tab');
    if(closed)return;
    db=await database();
    if(closed){db.close();return;}
    db.onversionchange=()=>{obsolete=true;db.close();};
    const run=(mode,update)=>{
      lifetime.signal.throwIfAborted();
      ensure(!closed&&!obsolete,'journal closed');
      let tx, rejectOnLoss;
      const promise=new Promise((resolve,reject)=>{
        rejectOnLoss=reject;
        let failure, result;
        try {
          tx=mode==='readwrite'?db.transaction(STORE,mode,{durability:'strict'}):db.transaction(STORE,mode);
          if(mode==='readwrite'&&tx.durability!=='strict'){
            tx.abort();throw Error('strict journal durability unavailable');
          }
        }catch(e){reject(e);return;}
        tx.onabort=()=>reject(failure??tx.error??Error('journal transaction aborted'));
        // A request failure bubbles to the transaction and aborts by default.
        // Resolve only on transaction complete, never on put/get success.
        tx.oncomplete=()=>resolve(result);
        const store=tx.objectStore(STORE), read=store.get(SLOT);
        read.onsuccess=()=>{
          try{
            ensure(!lifetime.signal.aborted,'journal closed');
            const record=read.result;
            if(record!==undefined){
              ensure(record.actorKey===actorKey,'journal belongs to another local actor');
              ensure(record.fingerprint===mutation(record.request),'invalid journal record');
            }
            result=update(store,record);
          }catch(e){failure=e;try{tx.abort();}catch{/* already settled */}}
        };
      });
      if(tx){
        active.set(tx,{promise,reject:rejectOnLoss});
        promise.then(()=>active.delete(tx),()=>active.delete(tx));
      }
      return promise;
    };
    const journal=Object.freeze({
      async load(){return run('readonly',(_,old)=>old===undefined?null:structuredClone(old.request));},
      async save(request){
        const fingerprint=mutation(request), value=JSON.parse(fingerprint);
        return run('readwrite',(store,old)=>{
          if(old!==undefined){ensure(old.fingerprint===fingerprint,'unresolved journal mutation');return;}
          store.add({actorKey,request:value,fingerprint},SLOT);
        });
      },
      async clear(requestId){
        ensure(id(requestId),'invalid journal request id');
        return run('readwrite',(store,old)=>{
          if(old===undefined)return;
          ensure(old.request.request_id===requestId,'journal request mismatch');
          store.delete(SLOT);
        });
      }
    });
    // Refuse even acquiring a foreign actor's existing outbox. No details leak.
    try { await journal.load(); }
    catch(e){db.close();throw e;}
    if(closed)return;
    acquired.resolve(Object.freeze({journal,signal:lifetime.signal,close(){
      if(!closing){
        closed=true;
        closing=(async()=>{
          await Promise.allSettled([...active.values()].map(({promise})=>promise));
          db.close();
          finishRelease();
          // A revoked lock can reject with AbortError. Once invalidated the
          // journal is already closed; cleanup must be idempotent.
          await settled;
        })();
      }
      return closing;
    }}));
    await release.promise;
  });
  // Observe both unexpected resolution and rejection. Even a previously
  // acquired lease loses authority when the browser ends its lock request.
  const settled=held.then(()=>{
    if(!releasing)invalidate();
    release.resolve();
  },e=>{
    acquired.reject(e);
    if(!releasing)invalidate();
    release.resolve();
  }).finally(()=>globalThis.removeEventListener('pagehide',pagehide));
  return acquired.promise;
}

// An explicitly non-persistent Host gets a private outbox with exactly the
// same single-mutation identity rules, without touching any browser storage.
// There is no shared writer to lock: each memory Host is a separate database.
// Never use this as a fallback for a persistent Host.
export function openMemoryJournal(actorKey) {
  ensure(id(actorKey),'invalid local actor key');
  const lifetime=new AbortController();
  let record=null,closed=false;
  const running=()=>{lifetime.signal.throwIfAborted();ensure(!closed,'journal closed');};
  const invalidate=()=>{
    if(closed)return;
    closed=true;record=null;
    globalThis.removeEventListener('pagehide',invalidate);
    lifetime.abort(localError('local_session_lost','memory session ended'));
  };
  globalThis.addEventListener('pagehide',invalidate);
  const journal=Object.freeze({
    async load(){running();return record===null?null:JSON.parse(record.fingerprint);},
    async save(request){
      running();const fingerprint=mutation(request);
      if(record!==null){ensure(record.fingerprint===fingerprint,'unresolved journal mutation');return;}
      record={requestId:request.request_id,fingerprint};
    },
    async clear(requestId){
      running();ensure(id(requestId),'invalid journal request id');
      if(record!==null){ensure(record.requestId===requestId,'journal request mismatch');record=null;}
    }
  });
  return Object.freeze({journal,signal:lifetime.signal,async close(){invalidate();}});
}
