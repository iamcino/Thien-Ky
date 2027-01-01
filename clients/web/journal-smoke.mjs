// Real browser storage test. Use isolated localhost origin/profile, no game.
import {openBrowserJournal} from './browser-journal.mjs';
import {MatchClient} from './match-client.mjs';
import {openLocalBrowserSession} from './browser-session.mjs';
const check=(ok,why)=>{if(!ok)throw Error(why)};
const rejects=async(fn,part)=>{try{await fn()}catch(e){check(e.message.includes(part),e.message);return;}throw Error('expected '+part)};
const actor='journal-smoke-actor';
// Wait for asynchronous lock-rejection delivery, not an arbitrary fixed delay.
const waitLoss=async lease=>{
  const until=performance.now()+2000;
  while(!lease.signal?.aborted && performance.now()<until)
    await new Promise(resolve=>setTimeout(resolve,10));
};
// Bound hangs explicitly and emulate Safari dropping transaction callbacks,
// while the actual IDB transaction/commit/abort still runs in a real browser.
const within=async(promise,why)=>{
  let timer;
  try{return await Promise.race([promise,new Promise((_,reject)=>{
    timer=setTimeout(()=>reject(Error(why)),3000);
  })]);}finally{clearTimeout(timer);}
};
const suppressNextWriteEvent=eventName=>{
  const proto=IDBDatabase.prototype,original=proto.transaction;
  let observe,captured=false;
  const observed=new Promise(resolve=>{observe=resolve;});
  const restore=()=>{proto.transaction=original;};
  proto.transaction=function(...args){
    const tx=original.apply(this,args);
    if(tx.mode==='readwrite'){
      captured=true;restore();
      tx.addEventListener(eventName,event=>{event.stopImmediatePropagation();observe();},{once:true});
    }
    return tx;
  };
  return {observed,restore,get captured(){return captured;}};
};
const settings=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot.settings;
const request={version:1,type:'create_match',request_id:'journal-smoke-1',settings};
let first=null,second=null;
try {
  first=await openBrowserJournal(actor);
  check(await first.journal.load()===null,'test requires empty outbox');
  const contention=await openBrowserJournal(actor).catch(e=>e);
  check(contention.message.includes('another tab'),'missing busy error');
  await rejects(()=>first.journal.save({...request,settings:{...settings,invalid:Array(1)}}),'sparse JSON array');
  check(await first.journal.load()===null,'invalid payload stored');
  await first.journal.save(request);
  await first.journal.save({...request,settings:structuredClone(settings)});
  await rejects(()=>first.journal.save({...request,request_id:'different'}),'unresolved');
  await rejects(()=>first.journal.save({...request,settings:{...settings,time_control:null}}),'unresolved');
  await rejects(()=>first.journal.clear('different'),'mismatch');
  check((await first.journal.load()).request_id===request.request_id,'invalid transaction modified record');
  await first.close();
  await rejects(()=>first.journal.save(request),'closed');
  await rejects(()=>openBrowserJournal('wrong-actor'),'another local actor');
  second=await openBrowserJournal(actor);
  check((await second.journal.load()).request_id===request.request_id,'durable record lost');
  // Restore and send same id; fixture only for UI seam, not Host.
  let sent=0;
  const client=new MatchClient(async req=>{
    sent++;check(req.request_id===request.request_id,'restored ID changed');
    throw Error('network dropped');
  },{journal:second.journal});
  await client.restorePending();await rejects(()=>client.retry(),'network dropped');
  check(sent===1,'wrong exchange count');
  await rejects(()=>client.abandonRetry(),'cannot abandon');
  await second.journal.clear(request.request_id); // test cleanup; real caller must never clear ambiguous mutation
  await second.journal.clear(request.request_id);
  check(await second.journal.load()===null,'clear not durable');
  await second.close();
  const deniedClient=new MatchClient(async()=>{sent++;throw Error('must not send')},{journal:second.journal});
  await rejects(()=>deniedClient.create(settings),'closed');
  check(sent===1,'sent after failed save');
  await deniedClient.abandonRetry();check(deniedClient.pending===null,'unsent mutation wedged');
  // Browser session owns lock before starting Host adapter, and retains it
  // until adapter close succeeds. Test adapter is only lifecycle instrumentation.
  let starts=0,closed=false,failClose=true;
  const factory=async key=>{check(key===actor,'wrong actor');starts++;return {
    exchange:async()=>{throw Error('not a Host')},
    close:async()=>{if(failClose)throw Error('close failed');closed=true}
  }};
  const session=await openLocalBrowserSession(actor,factory);
  await rejects(()=>openLocalBrowserSession(actor,factory),'another tab');
  check(starts===1,'second Host initialized');
  await rejects(()=>session.close(),'close failed');
  await rejects(()=>openLocalBrowserSession(actor,factory),'another tab');
  failClose=false;await session.close();check(closed,'Host not closed');
  const next=await openLocalBrowserSession(actor,factory);await next.close();
  check(starts===2,'lock not released after Host shutdown');
  // Regression 1: actual Web Locks revocation. `steal` is used ONLY by this
  // isolated test to produce the browser's AbortError; production never steals.
  const revoked=await openBrowserJournal(actor);
  await revoked.journal.save(request);
  let unlock,entered;
  const stolen=new Promise(resolve=>{entered=resolve;});
  const stolenLock=navigator.locks.request('thien-ky-local-host-writer-v1',{steal:true},()=>{
    entered();return new Promise(resolve=>{unlock=resolve;});
  });
  await stolen;
  try {
    // Lock rejection is delivered asynchronously to the previous holder.
    await waitLoss(revoked);
    await rejects(()=>revoked.journal.clear(request.request_id),'closed');
    await rejects(()=>revoked.journal.save(request),'closed');
    await rejects(()=>revoked.journal.load(),'closed');
    check(revoked.signal.aborted && revoked.signal.reason.code==='local_session_lost','no lock-loss signal');
    await revoked.close();await revoked.close();
  }finally{unlock();await stolenLock;}
  check(contention.code==='local_host_busy','missing local contention code');
  const recovered=await openBrowserJournal(actor);
  check((await recovered.journal.load()).request_id===request.request_id,'revocation lost saved mutation');
  await recovered.journal.clear(request.request_id);await recovered.close();

  // Regression 2: same JS heap after pagehide/bfcache. Test event is synthetic
  // (real Safari reload/back is a separate manual gate). Abort a concurrent
  // transaction before it can create a record, then reopen with the same actor.
  const hidden=await openBrowserJournal(actor);
  const missingAbort=suppressNextWriteEvent('abort');
  const saving=hidden.journal.save(request);
  const outcome=saving.then(()=> 'saved',e=>e.code);
  missingAbort.restore();check(missingAbort.captured,'test did not intercept write transaction');
  dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  check(await within(outcome,'transaction promise hung without onabort')==='local_session_lost','pagehide did not reject pending transaction');
  await rejects(()=>hidden.journal.save(request),'closed');
  await rejects(()=>hidden.journal.load(),'closed');
  check(hidden.signal.aborted,'no pagehide signal');
  await within(hidden.close(),'close hung without onabort');await hidden.close();
  const visible=await openBrowserJournal(actor);
  check(await visible.journal.load()===null,'aborted save wrote a record');
  await visible.close();

  // Regression 3: the session must retire on pagehide before its Host can
  // receive another request, freeze the client, reject stale replies, and
  // retain the lease until Host close succeeds (when browser still holds it).
  const snapshot=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot;
  let finishClose,finishPoll,beginPoll,hostCalls=0,hostCloses=0;
  const polled=new Promise(resolve=>{beginPoll=resolve;});
  const closingHost=new Promise(resolve=>{finishClose=resolve;});
  const fixtureHost=async()=>({
    exchange:async req=>{
      hostCalls++;
      if(req.type==='create_match')return {version:1,type:'receipt',request_id:req.request_id,snapshot};
      beginPoll();return new Promise(resolve=>{finishPoll=()=>resolve({version:1,type:'snapshot',request_id:req.request_id,snapshot});});
    },
    close:async()=>{hostCloses++;await closingHost;finishPoll?.();}
  });
  const old=await openLocalBrowserSession(actor,fixtureHost);
  await old.client.create(settings);check(old.client.connected,'fixture was not connected');
  const poll=old.client.poll().then(()=> 'answered',()=> 'rejected');await polled;
  dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  check(!old.client.connected&&!old.client.playable,'hidden client still playable');
  check(old.signal.aborted,'session did not expose invalidation');
  await rejects(()=>old.client.poll(),'lease lost');
  check(hostCalls===2,'old session made an exchange');
  await rejects(()=>openLocalBrowserSession(actor,fixtureHost),'another tab');
  finishClose();await old.close();await old.close();
  check(hostCloses===1 && await poll==='rejected','old Host reply or close wrong');
  check(!old.client.connected,'late reply revived hidden client');
  const fresh=await openLocalBrowserSession(actor,factory);await fresh.close();

  // Regression 4: unexpected release without pagehide also stops the Host.
  let revokedCloses=0,revokedCalls=0;
  const oldSession=await openLocalBrowserSession(actor,async()=>({
    exchange:async req=>{revokedCalls++;return {version:1,type:'receipt',request_id:req.request_id,snapshot};},
    close:async()=>{revokedCloses++;}
  }));
  await oldSession.client.create(settings);
  let releaseStolen,gotStolen;
  const acquiredStolen=new Promise(resolve=>{gotStolen=resolve;});
  const forced=navigator.locks.request('thien-ky-local-host-writer-v1',{steal:true},()=>{
    gotStolen();return new Promise(resolve=>{releaseStolen=resolve;});
  });
  await acquiredStolen;
  try {
    await waitLoss(oldSession);
    check(oldSession.signal.aborted && !oldSession.client.connected,'revoked session still connected');
    await rejects(()=>oldSession.client.poll(),'lease lost');
    await oldSession.close();await oldSession.close();
    check(revokedCloses===1 && revokedCalls===1,'revoked Host not retired');
  }finally{releaseStolen();await forced;}

  // Regression 5: pagehide while B is still opening the Host, before the
  // session is exposed. The returning adapter must be closed exactly once.
  let beginOpen,finishOpen,startupCloses=0;
  const opening=new Promise(resolve=>{beginOpen=resolve;});
  const startup=openLocalBrowserSession(actor,()=>{beginOpen();return new Promise(resolve=>{finishOpen=resolve;});});
  const startupResult=startup.then(()=> 'opened',e=>e.code);
  await opening;dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  await rejects(()=>openBrowserJournal(actor),'another tab');
  finishOpen({exchange:async()=>{throw Error('must not exchange')},close:async()=>{startupCloses++;}});
  check(await startupResult==='local_session_lost'&&startupCloses===1,'hidden startup survived');
  // Regression 6: lost onabort while the session is saving a mutation. The
  // rejected write cannot reach Host; close/reopen must finish and may play.
  let lateCalls=0,lateCloses=0,lastRequest=null;
  const mutationHost=async()=>({
    exchange:async req=>{lateCalls++;lastRequest=req;return {version:1,type:'receipt',request_id:req.request_id,snapshot};},
    close:async()=>{lateCloses++;}
  });
  const writing=await openLocalBrowserSession(actor,mutationHost);
  const suppressed=suppressNextWriteEvent('abort');
  const writeResult=writing.client.create(settings).then(()=> 'sent',e=>e.code);
  suppressed.restore();check(suppressed.captured,'session did not start write');
  dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  check(await within(writeResult,'session command hung without onabort')==='local_session_lost','session write not rejected');
  await within(writing.close(),'session close hung without onabort');
  check(lateCalls===0 && lateCloses===1,'aborted write reached Host or Host not closed');
  const afterAbort=await openLocalBrowserSession(actor,mutationHost);
  check(afterAbort.client.pending===null,'aborted write created record');
  await afterAbort.client.create(settings);await afterAbort.close();
  check(lateCalls===1 && lateCloses===2,'reopened session could not play');

  // Regression 7: the opposite race, commit succeeds but its oncomplete is
  // not delivered to the journal before pagehide. Preserve that exact saved
  // command and never send it from the lost session; the new session retries.
  const committing=await openLocalBrowserSession(actor,mutationHost);
  const missingComplete=suppressNextWriteEvent('complete');
  const commitResult=committing.client.create(settings).then(()=> 'sent',e=>e.code);
  const pending=committing.client.pending;
  missingComplete.restore();check(missingComplete.captured,'test did not intercept commit');
  await within(missingComplete.observed,'IDB did not commit');
  dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  check(await within(commitResult,'committed write hung without oncomplete')==='local_session_lost','uncertain commit did not retire');
  await within(committing.close(),'close hung without oncomplete');
  check(lateCalls===1 && lateCloses===3,'old session sent committed record');
  const afterCommit=await openLocalBrowserSession(actor,mutationHost);
  check(afterCommit.client.pending?.request_id===pending.request_id,'committed record lost');
  const canonical=value=>JSON.stringify(value,(_,v)=>v&&typeof v==='object'&&!Array.isArray(v)?Object.fromEntries(Object.entries(v).sort(([a],[b])=>a.localeCompare(b))):v);
  check(canonical(afterCommit.client.pending)===canonical(pending),'committed payload changed');
  await afterCommit.client.retry();await afterCommit.close();
  check(lateCalls===2 && lateCloses===4 && lastRequest.request_id===pending.request_id,'recovered mutation not sent exactly once');
  // Ordinary close must still drain a valid save, not reject it as lost.
  const draining=await openBrowserJournal(actor);
  const drainSave=draining.journal.save(request);
  await within(Promise.all([drainSave,draining.close()]),'normal close hung');
  const final=await openBrowserJournal(actor);
  check((await final.journal.load())?.request_id===request.request_id,'normal close lost durable save');
  await final.journal.clear(request.request_id);await final.close();
  document.querySelector('#result').textContent='PASS: strict IndexedDB, exclusive lock, exact replay, actor isolation, clear guard, denied-save recovery, Host lifecycle, actual lock revocation, pagehide abort, stale session and startup retirement, suppressed IDB abort/complete and exact recovery';
} catch(e){document.querySelector('#result').textContent='FAIL: '+e.stack;throw e}
finally{await second?.close();await first?.close()}
