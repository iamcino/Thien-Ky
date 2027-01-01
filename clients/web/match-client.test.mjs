import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {MatchClient,position} from './match-client.mjs';
import {LatestWorker} from './latest-worker.mjs';
const fixtures=JSON.parse(await readFile(new URL('../../contracts/v1/positive.json',import.meta.url)));
const base=fixtures.snapshot_black_after_white.snapshot;
const clone=structuredClone;
const snap=(over={})=>({...clone(base),...clone(over)});
const response=(req, snapshot, type='snapshot')=>({version:1,type,request_id:req.request_id,snapshot,...type==='receipt'?{claim_result:null}:{}});
const error=(req,code,current_rev=null)=>({version:1,type:'error',request_id:req.request_id,code,current_rev});
const defer=()=>{let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b});return {promise,resolve,reject};};
const harness=()=>{let n=0,now=0;const calls=[];const c=new MatchClient(r=>{const d=defer();calls.push({r,...d});return d.promise;},{makeId:()=>`id-${++n}`,now:()=>now});return {c,calls,tick:n=>now+=n,last:()=>calls.at(-1)};};
async function open(h,s=base) {const p=h.c.open(s.match_id);const {r,resolve}=h.last();resolve(response(r,s));await p;}
function settle(h,s,type='snapshot'){const {r,resolve}=h.last();resolve(response(r,s,type));}

test('FEN display only and malformed ranks rejected',()=>{
  assert.equal(position(base.fen).e4,'P'); assert.equal(position(base.fen).e2,undefined);
  assert.throws(()=>position('9/8/8/8/8/8/8/8 w - - 0 1'));
  assert.throws(()=>position('8/8/8/8/8/8/8/7 w - - 0 1'));
});
test('no optimistic move, targets from Host, immutable snapshots',async()=>{
  const h=harness();await open(h);
  assert.deepEqual(h.c.targets('e7'),['e7e5']);assert.deepEqual(h.c.targets(''),[]);
  await assert.rejects(h.c.command('black',{type:'play',uci:'e7e6'}));assert.equal(h.calls.length,1);
  await assert.rejects(h.c.command('white',{type:'play',uci:'e7e5'}));
  const p=h.c.command('black',{type:'play',uci:'e7e5'});
  assert.equal(h.c.snapshot.rev,1);assert.equal(h.c.playable,false);
  await assert.rejects(h.c.command('black',{type:'play',uci:'e7e5'}));
  settle(h,snap({rev:2,legal_moves:[],side_to_move:'white',clock:{...base.clock,sample_seq:11}}),'receipt');
  await p;assert.equal(h.c.snapshot.rev,2);assert.equal(h.c.pending,null);assert.equal(h.c.playable,false);
  assert.throws(()=>{h.c.snapshot.controlled_sides.push('white')});
});
test('poll newer than a receipt; late response cannot roll back rev',async()=>{
  const h=harness();await open(h);
  const move=h.c.command('black',{type:'play',uci:'e7e5'}), old=h.last();
  const poll=h.c.poll();settle(h,snap({rev:3,clock:{...base.clock,sample_seq:12}}));await poll;
  old.resolve(response(old.r,snap({rev:2,clock:{...base.clock,sample_seq:11}}),'receipt'));await move;
  assert.equal(h.c.snapshot.rev,3);assert.equal(h.c.pending,null);
});
test('same-rev clock sample ordered, frozen while disconnected and no synthetic result',async()=>{
  const h=harness();await open(h);h.tick(1000);assert.equal(h.c.clock().black_ms,299000);
  const a=h.c.poll(),old=h.last(),b=h.c.poll();settle(h,snap({clock:{...base.clock,sample_seq:12,black_ms:200}}));await b;
  h.tick(300);assert.equal(h.c.clock().black_ms,0);assert.equal(h.c.snapshot.outcome,null);
  old.resolve(response(old.r,snap({clock:{...base.clock,sample_seq:11,black_ms:500}})));await a;
  assert.equal(h.c.clock().black_ms,0);assert.equal(h.c.snapshot.clock.sample_seq,12);
  const failed=h.c.poll();h.last().reject(Error('disconnect'));await assert.rejects(failed);
  h.tick(1000);assert.equal(h.c.clock().connected,false);assert.equal(h.c.playable,false);
  const resumed=h.c.poll();settle(h,snap({clock:{...base.clock,sample_seq:13,black_ms:120}}));await resumed;
  assert.equal(h.c.clock().black_ms,120);assert.equal(h.c.connected,true);
});
test('ambiguous delivery retains exact immutable id/payload and busy retry same id',async()=>{
  const h=harness();await open(h);let p=h.c.command('black',{type:'play',uci:'e7e5'}),a=h.last();
  a.reject(Error('lost receipt'));await assert.rejects(p);assert.deepEqual(h.c.pending,a.r);
  await assert.rejects(h.c.open('another'));await assert.rejects(h.c.create(base.settings));
  p=h.c.retry();let b=h.last();assert.deepEqual(b.r,a.r);b.resolve(error(b.r,'busy'));await p;
  await assert.rejects(h.c.abandonRetry()); // previous unknown delivery
  p=h.c.retry();b=h.last();assert.deepEqual(b.r,a.r);settle(h,snap({rev:2,clock:{...base.clock,sample_seq:11}}),'receipt');await p;
  assert.equal(h.c.pending,null);
});
test('same-rev untimed stale poll/receipt cannot restore a removed seat',async()=>{
  const h=harness(),untimed=snap({clock:null,settings:{...base.settings,time_control:null}});await open(h,untimed);
  const move=h.c.command('black',{type:'play',uci:'e7e5'}),oldMove=h.last();
  const old=h.c.poll(),oldPoll=h.last(),fresh=h.c.poll();
  settle(h,{...untimed,rev:2,controlled_sides:[]});await fresh;
  oldPoll.resolve(response(oldPoll.r,{...untimed,rev:2}));await old;
  oldMove.resolve(response(oldMove.r,{...untimed,rev:2},'receipt'));await move;
  assert.deepEqual(h.c.snapshot.controlled_sides,[]);assert.equal(h.c.playable,false);
});
test('permission error invalidates already-pending polls; fresh read required',async()=>{
  const h=harness();await open(h);
  const pending=h.c.poll(),old=h.last(),move=h.c.command('black',{type:'play',uci:'e7e5'}),m=h.last();
  m.resolve(error(m.r,'forbidden'));await move;
  old.resolve(response(old.r,base));await pending;
  assert.equal(h.c.snapshot,null);assert.equal(h.c.playable,false);
  const newer=h.c.poll();settle(h,snap({controlled_sides:[],clock:{...base.clock,sample_seq:11}}));await newer;
  assert.deepEqual(h.c.snapshot.controlled_sides,[]);
});
test('route change drops late snapshots, response wrong match fails closed',async()=>{
  const h=harness(),p=h.c.open('m-001'),old=h.last(),q=h.c.open('m-002');
  settle(h,snap({match_id:'m-002'}));await q;old.resolve(response(old.r,base));await p;
  assert.equal(h.c.matchId,'m-002');
  const poll=h.c.poll();settle(h,base);await assert.rejects(poll);assert.equal(h.c.playable,false);
});
test('review read-only; late review after return to live ignored',async()=>{
  const h=harness();await open(h);
  const p=h.c.readPly(0),{r,resolve}=h.last();
  await assert.rejects(h.c.command('black',{type:'play',uci:'e7e5'}));h.c.live();
  resolve({version:1,type:'review',request_id:r.request_id,match_id:r.match_id,rev:r.expected_rev,ply:0,fen:base.initial_fen});
  assert.equal(await p,null);assert.equal(h.c.review,null);assert.equal(h.c.playable,true);
});
test('hint Stop then Retry same revision discards old result even before cancel ACK',async()=>{
  const h=harness();await open(h);
  const first=h.c.requestHint(),old=h.last(),stop=h.c.cancelHint(),cancel=h.last();
  assert.equal(cancel.r.target_request_id,old.r.request_id);
  const second=h.c.requestHint(),fresh=h.last();assert.notEqual(fresh.r.request_id,old.r.request_id);
  const result=(r,uci)=>({version:1,type:'hint',request_id:r.request_id,match_id:r.match_id,rev:r.expected_rev,uci});
  old.resolve(result(old.r,'e7e5'));assert.equal(await first,null);
  fresh.resolve(result(fresh.r,'c7c5'));assert.equal((await second).uci,'c7c5');
  cancel.resolve({version:1,type:'hint_cancelled',request_id:cancel.r.request_id,match_id:cancel.r.match_id,target_request_id:old.r.request_id,status:'already_finished'});
  await stop;assert.equal(h.c.hint.uci,'c7c5');assert.equal(h.c.snapshot.rev,1);
});
test('promotion choices supplied by Host; never infer promotion',async()=>{
  const h=harness(),s=snap({legal_moves:['a2a1q','a2a1r','a2a1b','a2a1n']});await open(h,s);
  assert.deepEqual(h.c.targets('a2'),s.legal_moves);
  await assert.rejects(h.c.command('black',{type:'play',uci:'a2a1'}));
});
test('Worker Stop/Retry terminates old worker and ignores late callbacks even at same rev',async()=>{
  let current={match_id:'one',rev:3};const workers=[];
  const latest=new LatestWorker(()=>{const w={terminated:false,postMessage(msg){this.context=msg},terminate(){this.terminated=true}};workers.push(w);return w},()=>current);
  const first=latest.run(current,{nodes:100}),old=workers[0];latest.stop();assert.equal((await first).status,'cancelled');assert.equal(old.terminated,true);
  const second=latest.run(current,{nodes:100}),fresh=workers[1];
  old.onmessage({data:{...old.context,value:'old'}});fresh.onmessage({data:{...fresh.context,search_id:old.context.search_id,value:'old'}});assert.equal(fresh.terminated,false);
  fresh.onmessage({data:{...fresh.context,value:'fresh'}});assert.equal((await second).value,'fresh');
  const third=latest.run(current,{}),w=workers[2];current={...current,rev:4};
  w.onmessage({data:{...w.context,value:'old'}});assert.equal((await third).status,'stale');
});

test('journal saved before exchange, restored after reload, same request then cleared',async()=>{
  let stored=null,allowSave=defer(),calls=0,n=0;
  const journal={load:async()=>stored, save:async r=>{await allowSave.promise;stored=clone(r)},clear:async k=>{assert.equal(stored.request_id,k);stored=null;}};
  const c=new MatchClient(async r=>{calls++;throw Error('lost receipt')},{journal,makeId:()=>`a-${++n}`});
  const p=c.create(base.settings);
  assert.equal(calls,0);assert.equal(c.pending.type,'create_match');
  allowSave.resolve();await assert.rejects(p);assert.equal(calls,1);assert.deepEqual(stored,c.pending);
  const previous=clone(stored);
  const reopened=new MatchClient(async r=>{assert.deepEqual(r,previous);return response(r,base,'receipt')},{journal});
  await reopened.restorePending();await reopened.retry();
  assert.equal(reopened.matchId,base.match_id);assert.equal(stored,null);assert.equal(reopened.pending,null);
});
test('journal write failure means zero transport calls, clear failure keeps exact request',async()=>{
  let stored=null,failWrite=true,failClear=true,calls=0;
  const journal={load:async()=>stored,save:async r=>{if(failWrite)throw Error('storage');stored=clone(r)},clear:async()=>{if(failClear)throw Error('storage');stored=null}};
  const c=new MatchClient(async r=>{calls++;return response(r,base,'receipt')},{journal});
  await assert.rejects(c.create(base.settings));assert.equal(calls,0);const req=c.pending;
  failWrite=false;await assert.rejects(c.retry());assert.equal(calls,1);assert.deepEqual(c.pending,req);assert.deepEqual(stored,req);
  failClear=false;await c.retry();assert.equal(calls,2);assert.equal(stored,null);assert.equal(c.pending,null);
});

test('older in-flight read cannot reconnect after newer read fails',async()=>{
  const h=harness();await open(h);
  const old=h.c.poll(),a=h.last(),failed=h.c.poll();h.last().reject(Error('disconnect'));await assert.rejects(failed);
  a.resolve(response(a.r,snap({clock:{...base.clock,sample_seq:11}})));await old;
  assert.equal(h.c.connected,false);
  const fresh=h.c.poll();settle(h,snap({clock:{...base.clock,sample_seq:12}}));await fresh;
  assert.equal(h.c.connected,true);
});


test('explicit busy/unavailable on first attempt can be abandoned; new action needs new id',async()=>{
  const h=harness();const p=h.c.create(base.settings),a=h.last();
  a.resolve(error(a.r,'unavailable'));await p;
  await h.c.abandonRetry();assert.equal(h.c.pending,null);
  const next=h.c.create(base.settings),b=h.last();
  assert.notEqual(b.r.request_id,a.r.request_id);
  b.resolve(response(b.r,base,'receipt'));await next;
  assert.equal(h.c.matchId,base.match_id);
});

test('lost timed receipt replay before poll cannot refresh clock or enable input',async()=>{
  const h=harness();await open(h);
  const p=h.c.command('black',{type:'play',uci:'e7e5'}), original=h.last();
  original.reject(Error('receipt lost'));await assert.rejects(p);
  h.tick(3000);
  const replay=h.c.retry();
  assert.deepEqual(h.last().r,original.r);
  const stale=snap({rev:2,side_to_move:'white',controlled_sides:['white','black'],
    clock:{...base.clock,sample_seq:11,running:'white',white_ms:60000}});
  settle(h,stale,'receipt');await replay;
  assert.equal(h.c.pending,null);assert.equal(h.c.connected,false);
  assert.equal(h.c.clock().connected,false);assert.equal(h.c.playable,false);
  // A late read below the confirmed revision cannot restore input.
  const old=h.c.poll();settle(h,snap({clock:{...base.clock,sample_seq:12}}));assert.equal(await old,false);
  assert.equal(h.c.connected,false);
  const fresh=h.c.poll();settle(h,{...stale,clock:{...stale.clock,sample_seq:13,white_ms:57000}});
  assert.equal(await fresh,true);assert.equal(h.c.clock().white_ms,57000);
  assert.equal(h.c.playable,true);
});

test('unsent mutation can be abandoned even when journal storage is denied',async()=>{
  let deny=true,calls=0,clears=0,n=0;
  const journal={load:async()=>null,save:async()=>{if(deny)throw Error('storage denied')},
    clear:async()=>{clears++;if(deny)throw Error('storage denied')}};
  const c=new MatchClient(async r=>{calls++;return response(r,base,r.type==='get_snapshot'?'snapshot':'receipt')},
    {journal,makeId:()=>`storage-${++n}`});
  await assert.rejects(c.create(base.settings),/storage denied/);
  const first=c.pending;assert.equal(calls,0);
  await c.abandonRetry();assert.equal(c.pending,null);assert.equal(clears,0);
  await c.open(base.match_id);assert.equal(c.playable,true);
  await assert.rejects(c.command('black',{type:'play',uci:'e7e5'}),/storage denied/);
  assert.equal(calls,1);await c.abandonRetry();assert.equal(c.pending,null);assert.equal(clears,0);
  deny=false;await c.create(base.settings);assert.equal(calls,2);
  assert.notEqual(c.snapshot,null);assert.notEqual(first.request_id,`storage-${n}`);
});

test('journal failure during retry must not make a previously sent mutation abandonable',async()=>{
  let deny=false,calls=0;
  const journal={load:async()=>null,save:async()=>{if(deny)throw Error('storage denied')},clear:async()=>{}};
  const c=new MatchClient(async()=>{calls++;throw Error('lost receipt')},{journal});
  await assert.rejects(c.create(base.settings),/lost receipt/);
  deny=true;await assert.rejects(c.retry(),/storage denied/);
  assert.equal(calls,1);await assert.rejects(c.abandonRetry(),/cannot abandon/);
  assert.notEqual(c.pending,null);
});

test('fresh poll before retry stays current; replay never resets sample or clock',async()=>{
  const h=harness();await open(h);
  const move=h.c.command('black',{type:'play',uci:'e7e5'});h.last().reject(Error('lost receipt'));await assert.rejects(move);
  const replayed=snap({rev:2,clock:{...base.clock,sample_seq:11,black_ms:60000}});
  const poll=h.c.poll();settle(h,{...replayed,clock:{...replayed.clock,sample_seq:12,black_ms:57000}});await poll;
  h.tick(100);
  const retry=h.c.retry();settle(h,replayed,'receipt');await retry;
  assert.equal(h.c.connected,true);assert.equal(h.c.clock().black_ms,56900);
  assert.equal(h.c.snapshot.clock.sample_seq,12);assert.equal(h.c.pending,null);
});

test('save failing after confirmed busy preserves safe abandon but clears saved record',async()=>{
  let deny=false,stored=null,calls=0;
  const journal={load:async()=>stored,save:async r=>{if(deny)throw Error('storage denied');stored=r},
    clear:async id=>{assert.equal(id,stored.request_id);stored=null}};
  const c=new MatchClient(async r=>{calls++;return error(r,'busy')},{journal});
  await c.create(base.settings);assert.equal(calls,1);assert.deepEqual(stored,c.pending);
  deny=true;await assert.rejects(c.retry(),/storage denied/);assert.equal(calls,1);
  await c.abandonRetry();assert.equal(stored,null);assert.equal(c.pending,null);
});
