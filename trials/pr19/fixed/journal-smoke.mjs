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
const settings=(await fetch('../../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot.settings;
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
  const saving=hidden.journal.save(request);
  const outcome=saving.then(()=> 'saved',()=> 'aborted');
  dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  check(await outcome==='aborted','pagehide did not abort pending transaction');
  await rejects(()=>hidden.journal.save(request),'closed');
  await rejects(()=>hidden.journal.load(),'closed');
  check(hidden.signal.aborted,'no pagehide signal');
  await hidden.close();await hidden.close();
  const visible=await openBrowserJournal(actor);
  check(await visible.journal.load()===null,'aborted save wrote a record');
  await visible.close();

  // Regression 3: the session must retire on pagehide before its Host can
  // receive another request, freeze the client, reject stale replies, and
  // retain the lease until Host close succeeds (when browser still holds it).
  const snapshot=(await fetch('../../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot;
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
  const final=await openBrowserJournal(actor);await final.close();
  document.querySelector('#result').textContent='PASS: strict IndexedDB, exclusive lock, exact replay, actor isolation, clear guard, denied-save recovery, Host lifecycle, actual lock revocation, pagehide abort, stale session and startup retirement';
} catch(e){document.querySelector('#result').textContent='FAIL: '+e.stack;throw e}
finally{await second?.close();await first?.close()}
