// Integration lifecycle: A owns the browser outbox + session, B supplies an
// authoritative Host adapter. No alternate Host, protocol, engine or rules.
import {openBrowserJournal,openMemoryJournal} from './browser-journal.mjs';
import {MatchClient} from './match-client.mjs';

export async function openLocalBrowserSession(actorKey,openHost,{stored=true}={}) {
  if(typeof openHost!=='function')throw Error('Host adapter factory required');
  if(typeof stored!=='boolean')throw Error('invalid storage mode');
  const lease=stored?await openBrowserJournal(actorKey,{holdOnPageHide:true}):openMemoryJournal(actorKey);
  let stopping=false,closing=null;
  const active=new Set();
  const assertRunning=()=>{
    lease.signal.throwIfAborted();
    if(stopping)throw Error('local session closing');
  };
  // Bind actor and initialize persistence only while the lease is valid.
  // A factory that rejects must stop its worker before rejecting.
  const ready=Promise.resolve().then(()=>{assertRunning();return openHost(actorKey);});
  const close=()=>{
    stopping=true;
    if(!closing){
      // If loss occurs during startup, stop the adapter as soon as it arrives.
      // Do not voluntarily release the lock before Host shutdown succeeds.
      closing=(async()=>{
        const host=await ready.catch(()=>null);
        if(host!==null){
          if(typeof host?.close!=='function')throw Error('invalid Host adapter; writer retained');
          await host.close();
        }
        await Promise.allSettled([...active]);
        await lease.close();
      })();
      closing.catch(()=>{closing=null;});
    }
    return closing;
  };
  const lost=()=>{close().catch(()=>{/* invalidated; explicit close can retry */});};
  lease.signal.addEventListener('abort',lost,{once:true});
  if(lease.signal.aborted)lost();
  try {
    const host=await ready;
    assertRunning();
    if(typeof host?.exchange!=='function'||typeof host?.close!=='function')
      throw Error('invalid Host adapter');
    // A memory journal must never be paired with durable storage. For the
    // legacy durable seam, adapters may omit the flag but cannot declare false.
    if(stored?host.stored===false:host.stored!==false)throw Error('Host storage mode mismatch');
    const exchange=request=>{
      const result=Promise.resolve().then(async()=>{
        assertRunning();
        const response=await host.exchange(request);
        assertRunning(); // old reply must not revive a lost session
        return response;
      });
      active.add(result);
      result.then(()=>active.delete(result),()=>active.delete(result));
      return result;
    };
    const client=new MatchClient(exchange,{journal:lease.journal,signal:lease.signal});
    await client.restorePending();
    assertRunning();
    return Object.freeze({client,signal:lease.signal,close,stored});
  }catch(e){
    await close();
    throw e;
  }
}
