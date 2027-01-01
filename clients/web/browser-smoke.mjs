// Test-only page, not the game UI. Run via localhost in a real browser.
// Uses real Worker with synchronous work (no engine or fake chess).
import {LatestWorker} from './latest-worker.mjs';
import {MatchClient} from './match-client.mjs';
const check=(ok,why)=>{if(!ok)throw Error(why)};
const wait=ms=>new Promise(r=>setTimeout(r,ms));
try {
  const context={match_id:'fixture',rev:1};
  const blob=new Blob([`onmessage=({data})=>{
    const started=performance.now();
    while(performance.now()-started<data.payload.ms){}
    postMessage({...data,value:data.payload.label});
  }`],{type:'text/javascript'}),url=URL.createObjectURL(blob);
  let ticks=0;const timer=setInterval(()=>ticks++,10);
  try {
    const w=new LatestWorker(()=>new Worker(url),()=>context);
    const old=w.run(context,{ms:1800,label:'old'});
    await wait(100);
    const start=performance.now();w.stop();
    check((await old).status==='cancelled','Stop did not settle');
    check(performance.now()-start<500,'Stop waited for synchronous worker');
    const next=await w.run(context,{ms:50,label:'new'});
    check(next.status==='result'&&next.value==='new','wrong Worker response after Retry');
    check(ticks>=2,'UI event loop stalled');
    const fixtures=await fetch('../../contracts/v1/positive.json').then(r=>r.json());
    const snapshot=fixtures.snapshot_black_after_white.snapshot;
    const c=new MatchClient(async r=>({version:1,type:'snapshot',request_id:r.request_id,snapshot}));
    await c.open(snapshot.match_id);const before=c.clock().black_ms;await wait(40);
    check(c.clock().black_ms<before&&c.snapshot.rev===1,'clock presentation does not advance');
    // Replay is a receipt, not a new monotonic clock sample. The browser
    // uses the same client module as the native-entry-point smoke.
    let lost=true,reads=0;
    const replayed={...snapshot,rev:snapshot.rev+1,clock:{...snapshot.clock,
      sample_seq:snapshot.clock.sample_seq+1,black_ms:60000}};
    const replayClient=new MatchClient(async r=>{
      if(r.type==='get_snapshot')return {version:1,type:'snapshot',request_id:r.request_id,
        snapshot:reads++===0?snapshot:{...replayed,clock:{...replayed.clock,
          sample_seq:replayed.clock.sample_seq+1,black_ms:57000}}};
      if(lost){lost=false;throw Error('lost receipt');}
      return {version:1,type:'receipt',request_id:r.request_id,snapshot:replayed};
    });
    await replayClient.open(snapshot.match_id);
    try{await replayClient.command('black',{type:'play',uci:'e7e5'});}catch(e){check(e.message==='lost receipt','unexpected lost response error');}
    await replayClient.retry();
    check(!replayClient.connected&&!replayClient.playable,'replay refreshed stale clock');
    await replayClient.poll();
    check(replayClient.connected&&replayClient.snapshot.rev===replayed.rev,'poll failed to reconnect');
    let sent=0;
    const denied=()=>{throw new DOMException('storage blocked','SecurityError')};
    const storageClient=new MatchClient(async r=>{sent++;return {version:1,type:'snapshot',request_id:r.request_id,snapshot}},
      {journal:{load:denied,save:denied,clear:denied}});
    try{await storageClient.create(snapshot.settings);}catch(e){check(e.name==='SecurityError','unexpected storage error');}
    check(sent===0&&storageClient.pending!==null,'sent mutation despite failed save');
    await storageClient.abandonRetry();await storageClient.open(snapshot.match_id);
    check(sent===1&&storageClient.pending===null,'storage failure wedged client');
    document.getElementById('result').textContent='PASS: actual Worker Stop/Retry, responsive UI, browser monotonic clock, replay freshness, storage recovery. ticks='+ticks;
  } finally {clearInterval(timer);URL.revokeObjectURL(url);}
} catch(e) {document.getElementById('result').textContent='FAIL: '+e.stack;throw e;}
