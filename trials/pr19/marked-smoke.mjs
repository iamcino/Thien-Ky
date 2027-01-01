// Real browser storage test. Use isolated localhost origin/profile, no game.
const tell=()=>fetch('/report',{method:'POST',body:JSON.stringify({top:document.querySelector('#result').textContent})});
if(top===self)setTimeout(tell,15000);
addEventListener('unhandledrejection',(e)=>{document.querySelector('#result').textContent+=` UNHANDLED ${e.reason}`;});
import {openBrowserJournal} from '../../clients/web/browser-journal.mjs';
import {MatchClient} from '../../clients/web/match-client.mjs';
import {openLocalBrowserSession} from '../../clients/web/browser-session.mjs';
const check=(ok,why)=>{if(!ok)throw Error(why)};
const note=(t)=>{document.querySelector('#result').textContent+=' > '+t;};
const rejects=async(fn,part)=>{let p;try{p=fn();note('called');await p}catch(e){note(`caught ${e.name}: ${e.message}`);check(e.message.includes(part),e.message);return;}note('no error');throw Error('expected '+part)};
const actor='journal-smoke-actor';
// Wait for asynchronous lock-rejection delivery, not an arbitrary fixed delay.
const waitLoss=async lease=>{
  mark(10);const until=performance.now()+2000;
  while(!lease.signal?.aborted && performance.now()<until)
    mark(12);await new Promise(resolve=>setTimeout(resolve,10));
};
const settings=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot.settings;
const request={version:1,type:'create_match',request_id:'journal-smoke-1',settings};
let first=null,second=null;
const mark=(n)=>{document.querySelector('#result').textContent=`at line ${n}`;};
try {
  first=await openBrowserJournal(actor);
  mark(19);check(await first.journal.load()===null,'test requires empty outbox');
  mark(20);const contention=await openBrowserJournal(actor).catch(e=>e);
  mark(21);check(contention.message.includes('another tab'),'missing busy error');
  mark(22);await rejects(()=>first.journal.save({...request,settings:{...settings,invalid:Array(1)}}),'sparse JSON array');
  mark(23);check(await first.journal.load()===null,'invalid payload stored');
  mark(24);await first.journal.save(request);
  mark(25);await first.journal.save({...request,settings:structuredClone(settings)});
  mark(26);await rejects(()=>first.journal.save({...request,request_id:'different'}),'unresolved');
  mark(27);await rejects(()=>first.journal.save({...request,settings:{...settings,time_control:null}}),'unresolved');
  mark(28);await rejects(()=>first.journal.clear('different'),'mismatch');
  mark(29);check((await first.journal.load()).request_id===request.request_id,'invalid transaction modified record');
  mark(30);await first.close();
  mark(31);await rejects(()=>first.journal.save(request),'closed');
  mark(32);await rejects(()=>openBrowserJournal('wrong-actor'),'another local actor');
  second=await openBrowserJournal(actor);
  mark(34);check((await second.journal.load()).request_id===request.request_id,'durable record lost');
  // Restore and send same id; fixture only for UI seam, not Host.
  mark(36);let sent=0;
  mark(37);const client=new MatchClient(async req=>{
    sent++;check(req.request_id===request.request_id,'restored ID changed');
    throw Error('network dropped');
  },{journal:second.journal});
  await client.restorePending();await rejects(()=>client.retry(),'network dropped');
  mark(42);check(sent===1,'wrong exchange count');
  await rejects(()=>client.abandonRetry(),'cannot abandon');
  mark(44);await second.journal.clear(request.request_id); // test cleanup; real caller must never clear ambiguous mutation
  mark(45);await second.journal.clear(request.request_id);
  mark(46);check(await second.journal.load()===null,'clear not durable');
  mark(47);await second.close();
  mark(48);const deniedClient=new MatchClient(async()=>{sent++;throw Error('must not send')},{journal:second.journal});
  mark(49);await rejects(()=>deniedClient.create(settings),'closed');
  mark(50);check(sent===1,'sent after failed save');
  await deniedClient.abandonRetry();check(deniedClient.pending===null,'unsent mutation wedged');
  // Browser session owns lock before starting Host adapter, and retains it
  // until adapter close succeeds. Test adapter is only lifecycle instrumentation.
  mark(54);let starts=0,closed=false,failClose=true;
  mark(55);const factory=async key=>{check(key===actor,'wrong actor');starts++;return {
    exchange:async()=>{throw Error('not a Host')},
    close:async()=>{if(failClose)throw Error('close failed');closed=true}
  }};
  mark(59);const session=await openLocalBrowserSession(actor,factory);
  mark(60);await rejects(()=>openLocalBrowserSession(actor,factory),'another tab');
  mark(61);check(starts===1,'second Host initialized');
  mark(62);await rejects(()=>session.close(),'close failed');
  mark(63);await rejects(()=>openLocalBrowserSession(actor,factory),'another tab');
  mark(64);failClose=false;await session.close();check(closed,'Host not closed');
  mark(65);const next=await openLocalBrowserSession(actor,factory);await next.close();
  mark(66);check(starts===2,'lock not released after Host shutdown');
  // Regression 1: actual Web Locks revocation. `steal` is used ONLY by this
  // isolated test to produce the browser's AbortError; production never steals.
  mark(69);const revoked=await openBrowserJournal(actor);
  mark(70);await revoked.journal.save(request);
  mark(71);let unlock,entered;
  mark(72);const stolen=new Promise(resolve=>{entered=resolve;});
  mark(73);const stolenLock=navigator.locks.request('thien-ky-local-host-writer-v1',{steal:true},()=>{
    entered();return new Promise(resolve=>{unlock=resolve;});
  });
  mark(76);await stolen;
  try {
    // Lock rejection is delivered asynchronously to the previous holder.
    mark(79);await waitLoss(revoked);
    mark(80);await rejects(()=>revoked.journal.clear(request.request_id),'closed');
    mark(81);await rejects(()=>revoked.journal.save(request),'closed');
    mark(82);await rejects(()=>revoked.journal.load(),'closed');
    mark(83);check(revoked.signal.aborted && revoked.signal.reason.code==='local_session_lost','no lock-loss signal');
    mark(84);await revoked.close();await revoked.close();
  }finally{unlock();await stolenLock;}
  mark(86);check(contention.code==='local_host_busy','missing local contention code');
  mark(87);const recovered=await openBrowserJournal(actor);
  mark(88);check((await recovered.journal.load()).request_id===request.request_id,'revocation lost saved mutation');
  mark(89);await recovered.journal.clear(request.request_id);await recovered.close();

  // Regression 2: same JS heap after pagehide/bfcache. Test event is synthetic
  // (real Safari reload/back is a separate manual gate). Abort a concurrent
  // transaction before it can create a record, then reopen with the same actor.
  mark(94);const hidden=await openBrowserJournal(actor);
  mark(95);const saving=hidden.journal.save(request);
  mark(96);const outcome=saving.then(()=> 'saved',()=> 'aborted');
  mark(97);dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  mark(98);check(await outcome==='aborted','pagehide did not abort pending transaction');
  mark(99);await rejects(()=>hidden.journal.save(request),'closed');
  mark(100);await rejects(()=>hidden.journal.load(),'closed');
  mark(101);check(hidden.signal.aborted,'no pagehide signal');
  mark(102);await hidden.close();await hidden.close();
  mark(103);const visible=await openBrowserJournal(actor);
  mark(104);check(await visible.journal.load()===null,'aborted save wrote a record');
  mark(105);await visible.close();

  // Regression 3: the session must retire on pagehide before its Host can
  // receive another request, freeze the client, reject stale replies, and
  // retain the lease until Host close succeeds (when browser still holds it).
  mark(110);const snapshot=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot;
  mark(111);let finishClose,finishPoll,beginPoll,hostCalls=0,hostCloses=0;
  mark(112);const polled=new Promise(resolve=>{beginPoll=resolve;});
  mark(113);const closingHost=new Promise(resolve=>{finishClose=resolve;});
  mark(114);const fixtureHost=async()=>({
    exchange:async req=>{
      hostCalls++;
      if(req.type==='create_match')return {version:1,type:'receipt',request_id:req.request_id,snapshot};
      beginPoll();return new Promise(resolve=>{finishPoll=()=>resolve({version:1,type:'snapshot',request_id:req.request_id,snapshot});});
    },
    close:async()=>{hostCloses++;await closingHost;finishPoll?.();}
  });
  mark(122);const old=await openLocalBrowserSession(actor,fixtureHost);
  mark(123);await old.client.create(settings);check(old.client.connected,'fixture was not connected');
  mark(124);const poll=old.client.poll().then(()=> 'answered',()=> 'rejected');await polled;
  mark(125);dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  mark(126);check(!old.client.connected&&!old.client.playable,'hidden client still playable');
  mark(127);check(old.signal.aborted,'session did not expose invalidation');
  mark(128);await rejects(()=>old.client.poll(),'lease lost');
  mark(129);check(hostCalls===2,'old session made an exchange');
  mark(130);await rejects(()=>openLocalBrowserSession(actor,fixtureHost),'another tab');
  mark(131);finishClose();await old.close();await old.close();
  mark(132);check(hostCloses===1 && await poll==='rejected','old Host reply or close wrong');
  mark(133);check(!old.client.connected,'late reply revived hidden client');
  mark(134);const fresh=await openLocalBrowserSession(actor,factory);await fresh.close();

  // Regression 4: unexpected release without pagehide also stops the Host.
  mark(137);let revokedCloses=0,revokedCalls=0;
  mark(138);const oldSession=await openLocalBrowserSession(actor,async()=>({
    exchange:async req=>{revokedCalls++;return {version:1,type:'receipt',request_id:req.request_id,snapshot};},
    close:async()=>{revokedCloses++;}
  }));
  mark(142);await oldSession.client.create(settings);
  mark(143);let releaseStolen,gotStolen;
  mark(144);const acquiredStolen=new Promise(resolve=>{gotStolen=resolve;});
  mark(145);const forced=navigator.locks.request('thien-ky-local-host-writer-v1',{steal:true},()=>{
    gotStolen();return new Promise(resolve=>{releaseStolen=resolve;});
  });
  mark(148);await acquiredStolen;
  try {
    mark(150);await waitLoss(oldSession);
    mark(151);check(oldSession.signal.aborted && !oldSession.client.connected,'revoked session still connected');
    mark(152);await rejects(()=>oldSession.client.poll(),'lease lost');
    mark(153);await oldSession.close();await oldSession.close();
    mark(154);check(revokedCloses===1 && revokedCalls===1,'revoked Host not retired');
  }finally{releaseStolen();await forced;}

  // Regression 5: pagehide while B is still opening the Host, before the
  // session is exposed. The returning adapter must be closed exactly once.
  mark(159);let beginOpen,finishOpen,startupCloses=0;
  mark(160);const opening=new Promise(resolve=>{beginOpen=resolve;});
  mark(161);const startup=openLocalBrowserSession(actor,()=>{beginOpen();return new Promise(resolve=>{finishOpen=resolve;});});
  mark(162);const startupResult=startup.then(()=> 'opened',e=>e.code);
  mark(163);await opening;dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
  mark(164);await rejects(()=>openBrowserJournal(actor),'another tab');
  mark(165);finishOpen({exchange:async()=>{throw Error('must not exchange')},close:async()=>{startupCloses++;}});
  mark(166);check(await startupResult==='local_session_lost'&&startupCloses===1,'hidden startup survived');
  mark(167);const final=await openBrowserJournal(actor);await final.close();
  document.querySelector('#result').textContent='PASS: strict IndexedDB, exclusive lock, exact replay, actor isolation, clear guard, denied-save recovery, Host lifecycle, actual lock revocation, pagehide abort, stale session and startup retirement';
} catch(e){document.querySelector('#result').textContent+=' FAIL: '+e.message+e.stack;throw e}
finally{await second?.close();await first?.close()}
