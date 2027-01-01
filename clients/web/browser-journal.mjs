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

// Exported acquisition returns immediately with a busy error if another
// context owns the writer. No localStorage timeouts, lease stealing, or fallback
// to an in-memory outbox. Secure context + Web Locks + IndexedDB are required.
export async function openBrowserJournal(actorKey) {
  ensure(id(actorKey),'invalid local actor key');
  ensure(globalThis.isSecureContext && globalThis.navigator?.locks && globalThis.indexedDB,
    'durable browser journal unavailable');
  const acquired=deferred(), release=deferred();
  const held=navigator.locks.request(LOCK,{mode:'exclusive',ifAvailable:true},async lock=>{
    if(!lock)throw Error('local Host already open in another tab');
    const db=await database();
    let closed=false, obsolete=false;
    const active=new Set();
    db.onversionchange=()=>{obsolete=true;db.close();};
    const run=(mode,update)=>{
      ensure(!closed&&!obsolete,'journal closed');
      const promise=new Promise((resolve,reject)=>{
        let tx, failure, result;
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
            const record=read.result;
            if(record!==undefined){
              ensure(record.actorKey===actorKey,'journal belongs to another local actor');
              ensure(record.fingerprint===mutation(record.request),'invalid journal record');
            }
            result=update(store,record);
          }catch(e){failure=e;tx.abort();}
        };
      });
      active.add(promise);
      promise.then(()=>active.delete(promise),()=>active.delete(promise));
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
    let closing=null;
    acquired.resolve(Object.freeze({journal,close(){
      if(!closing){
        closed=true;
        closing=(async()=>{
          await Promise.allSettled([...active]);
          db.close();
          release.resolve();
        })();
      }
      return closing.then(()=>held);
    }}));
    await release.promise;
  });
  held.catch(e=>acquired.reject(e));
  return acquired.promise;
}
