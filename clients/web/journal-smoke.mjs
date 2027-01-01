// Real browser storage test. Use isolated localhost origin/profile, no game.
import {openBrowserJournal} from './browser-journal.mjs';
import {MatchClient} from './match-client.mjs';
import {openLocalBrowserSession} from './browser-session.mjs';
const check=(ok,why)=>{if(!ok)throw Error(why)};
const rejects=async(fn,part)=>{try{await fn()}catch(e){check(e.message.includes(part),e.message);return;}throw Error('expected '+part)};
const actor='journal-smoke-actor';
const settings=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot.settings;
const request={version:1,type:'create_match',request_id:'journal-smoke-1',settings};
let first=null,second=null;
try {
  first=await openBrowserJournal(actor);
  check(await first.journal.load()===null,'test requires empty outbox');
  await rejects(()=>openBrowserJournal(actor),'another tab');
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
  document.querySelector('#result').textContent='PASS: strict IndexedDB transactions, exclusive lock, exact replay, actor isolation, clear guard, denied-save recovery, Host lifecycle';
} catch(e){document.querySelector('#result').textContent='FAIL: '+e.stack;throw e}
finally{await second?.close();await first?.close()}
