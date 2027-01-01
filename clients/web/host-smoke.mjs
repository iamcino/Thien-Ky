// Native wire entry-point test, NOT a browser Host nor a production transport.
// node clients/web/host-smoke.mjs target/debug/tk-host[.exe]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp,rm,readFile,writeFile,rename,unlink} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {MatchClient} from './match-client.mjs';
const bin=process.argv[2];if(!bin)throw Error('usage: node host-smoke.mjs path/to/tk-host');
const dir=await mkdtemp(join(tmpdir(),'tk-web-client-'));const db=join(dir,'test.sqlite');
class Program {
  constructor(){
    this.child=spawn(resolve(bin),['--db',db],{stdio:['pipe','pipe','pipe']});
    this.pending=new Map();
    this.closePromise=once(this.child,'close');
    this.closePromise.catch(()=>{});
    this.child.stderr.setEncoding('utf8');this.stderr='';
    this.child.stderr.on('data',s=>this.stderr+=s);
    const fail=e=>{for(const p of this.pending.values())p.reject(e);this.pending.clear();};
    this.child.on('error',fail);this.child.on('exit',()=>fail(Error('Host exited')));
    this.child.stdin.on('error',fail);
    createInterface({input:this.child.stdout}).on('line',line=>{
      const msg=JSON.parse(line),p=this.pending.get(msg.request_id);
      if(p){this.pending.delete(msg.request_id);p.resolve(msg);}
    });
  }
  call(req){
    return new Promise((resolve,reject)=>{
      const done=(fn,v)=>{clearTimeout(timer);fn(v);};
      const timer=setTimeout(()=>{this.pending.delete(req.request_id);reject(Error('Host timeout'));},10000);
      this.pending.set(req.request_id,{resolve:v=>done(resolve,v),reject:e=>done(reject,e)});
      this.child.stdin.write(JSON.stringify(req)+'\n');
    });
  }
  async close(){this.child.stdin.end();const [code]=await this.closePromise;assert.equal(code,0,this.stderr);}
}
// Test-only disk journal survives client and Host restart. Browser adapter
// must supply its own atomic, single-writer implementation (e.g. IndexedDB).
const path=join(dir,'outbox.json');
const journal={
  async load(){try{return JSON.parse(await readFile(path,'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}},
  async save(r){const old=await this.load();if(old){assert.deepEqual(old,r);return;}
    await writeFile(path+'.tmp',JSON.stringify(r));await rename(path+'.tmp',path);},
  async clear(id){assert.equal((await this.load()).request_id,id);await unlink(path);}
};
let host=new Program(),lose=false,lastRequest=null;
try {
  let c=new MatchClient(async req=>{const r=await host.call(req);if(lose){lose=false;lastRequest=req;throw Error('receipt lost after commit');}return r;},{journal});
  const settings={mode:{type:'local'},policy:{ruleset:'casual_v1',allow_undo:true,allow_pause:true,allow_hint:true},time_control:{initial_ms:300000,increment_ms:3000}};
  await c.create(settings);
  const id=c.matchId;assert.equal(c.snapshot.rev,0);assert.equal(c.snapshot.legal_moves.length,20);
  assert.deepEqual(c.targets('e2').sort(),['e2e3','e2e4']);
  lose=true;await assert.rejects(c.command('white',{type:'play',uci:'e2e4'}),/receipt lost/);
  assert.deepEqual(c.pending,lastRequest);assert.deepEqual(await journal.load(),lastRequest);
  await host.close();host=new Program();
  c=new MatchClient(req=>host.call(req),{journal});
  await c.restorePending();assert.deepEqual(c.pending,lastRequest);
  await c.poll();assert.equal(c.snapshot.rev,1);assert.equal(c.playable,false);
  const sample=c.snapshot.clock.sample_seq;const replay=await c.retry();
  assert.equal(replay.snapshot.rev,1);assert.equal(c.snapshot.clock.sample_seq,sample);assert.equal(c.snapshot.history.length,1);assert.equal(await journal.load(),null);
  assert.equal(c.playable,true);
  await c.command('black',{type:'play',uci:'e7e5'});assert.equal(c.snapshot.rev,2);
  const review=await c.readPly(0);assert.equal(review.fen,c.snapshot.initial_fen);
  await assert.rejects(c.command('white',{type:'play',uci:'g1f3'}));c.live();
  await c.command('white',{type:'pause'});assert.equal(c.snapshot.paused,true);assert.equal(c.clock().running,null);
  await c.command('white',{type:'resume'});assert.equal(c.snapshot.paused,false);
  const before=c.snapshot;
  await host.close();host=new Program();
  // New presenter, actual Host DB reopen (no client-side fake state).
  const reopened=new MatchClient(req=>host.call(req));
  await reopened.open(id);assert.equal(reopened.snapshot.rev,before.rev);
  assert.equal(reopened.snapshot.fen,before.fen);assert.equal(reopened.snapshot.history.length,2);
  assert.ok(reopened.snapshot.clock.sample_seq>before.clock.sample_seq);
  await reopened.command('white',{type:'undo'});assert.equal(reopened.snapshot.rev,before.rev+1);
  assert.equal(reopened.snapshot.history.length,1);
  // Main currently reports unavailable without engine. Allow the real
  // engine to land in a parallel PR without treating success as a failure.
  const hint=await reopened.requestHint();
  if(hint.type==='error')assert.equal(hint.code,'unavailable');
  else {assert.equal(hint.type,'hint');assert.equal(hint.match_id,id);assert.equal(hint.rev,reopened.snapshot.rev);assert.ok(reopened.snapshot.legal_moves.includes(hint.uci));}
  await reopened.command('black',{type:'resign'});assert.ok(reopened.snapshot.outcome);
  assert.equal(reopened.playable,false);
  // Regression: retry BEFORE any poll after the receipt was lost, not
  // after reopening/polling as above. Retried receipt has its old sample.
  const timed=new MatchClient(async req=>{
    const r=await host.call(req);
    if(lose){lose=false;lastRequest=req;throw Error('receipt lost after commit');}
    return r;
  },{journal});
  await timed.create({...settings,time_control:{initial_ms:60000,increment_ms:0}});
  lose=true;await assert.rejects(timed.command('white',{type:'play',uci:'e2e4'}),/receipt lost/);
  const frozen=timed.clock();
  await new Promise(resolve=>setTimeout(resolve,3000));
  const oldReceipt=await timed.retry();
  assert.equal(oldReceipt.snapshot.clock.black_ms,60000);
  assert.equal(timed.pending,null);assert.equal(await journal.load(),null);
  assert.equal(timed.connected,false);assert.equal(timed.playable,false);
  assert.deepEqual(timed.clock(),frozen);
  await timed.poll();
  assert.equal(timed.snapshot.rev,1);assert.equal(timed.snapshot.history.length,1);
  assert.ok(timed.snapshot.clock.black_ms<=57500,timed.snapshot.clock.black_ms);
  assert.equal(timed.connected,true);assert.equal(timed.playable,true);
  console.log('PASS replay-before-poll: old black='+oldReceipt.snapshot.clock.black_ms+
    ' ms, fresh black='+timed.snapshot.clock.black_ms+' ms; clock frozen until poll');
  const v=new MatchClient(req=>host.call(req));
  const un=await v.create({...settings,mode:{type:'machine',human_side:'white',level:'sovereign'}});
  if(un.type==='error'){assert.equal(un.code,'unavailable');assert.equal(v.snapshot,null);await v.abandonRetry();assert.equal(v.pending,null);}
  else {assert.equal(un.type,'receipt');assert.equal(v.snapshot.settings.mode.level,'sovereign');assert.deepEqual(v.snapshot.controlled_sides,['white']);}
  console.log('PASS real tk-host: create, legal moves, missed receipt/replay, poll ordering, review, pause/resume, reopen, undo, resign; hint='+hint.type+' machine='+un.type);
} finally {
  try {if(host.child.exitCode===null)await host.close();} finally {await rm(dir,{recursive:true,force:true});}
}
