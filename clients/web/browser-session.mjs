// Integration lifecycle: A owns the browser outbox + session, B supplies an
// authoritative Host adapter. No alternate Host, protocol, engine or rules.
import {openBrowserJournal} from './browser-journal.mjs';
import {MatchClient} from './match-client.mjs';

export async function openLocalBrowserSession(actorKey,openHost) {
  if(typeof openHost!=='function')throw Error('Host adapter factory required');
  const lease=await openBrowserJournal(actorKey);
  let host=null;
  try {
    // Factory binds the same non-secret actorKey to the appropriate Host
    // principal, initializes persistence, validates full wire v1 on exchange,
    // and guarantees bounded timeout. If it rejects, it must stop its worker.
    host=await openHost(actorKey);
    if(typeof host?.exchange!=='function'||typeof host?.close!=='function')
      throw Error('invalid Host adapter');
    let stopping=false,closing=null;
    const active=new Set();
    const exchange=request=>{
      if(stopping)return Promise.reject(Error('local session closing'));
      const result=Promise.resolve().then(()=>{
        if(stopping)throw Error('local session closing');
        return host.exchange(request);
      });
      active.add(result);
      result.then(()=>active.delete(result),()=>active.delete(result));
      return result;
    };
    const client=new MatchClient(exchange,{journal:lease.journal});
    await client.restorePending();
    return Object.freeze({client,close(){
      stopping=true;
      if(!closing){
        // close must terminate/stop the Host and settle outstanding calls.
        // If it fails, keep the writer lease rather than start a second Host.
        closing=(async()=>{
          await host.close();
          await Promise.allSettled([...active]);
          await lease.close();
        })();
        closing.catch(()=>{closing=null;});
      }
      return closing;
    }});
  }catch(e){
    // If Host started but cannot close, intentionally keep lease held until
    // the tab dies. An adapter that fails initialization must clean itself up.
    if(host!==null){
      if(typeof host.close!=='function')throw Error('invalid Host adapter; writer retained');
      await host.close();
    }
    await lease.close();
    throw e;
  }
}
