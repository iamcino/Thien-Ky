import assert from 'node:assert/strict';
import {test} from 'node:test';
import {openMemoryJournal} from './browser-journal.mjs';
import {openLocalBrowserSession} from './browser-session.mjs';

const target=new EventTarget();
Object.defineProperty(globalThis,'addEventListener',{value:target.addEventListener.bind(target),configurable:true});
Object.defineProperty(globalThis,'removeEventListener',{value:target.removeEventListener.bind(target),configurable:true});
// The environment is intentionally storage-blocked. Unlike the durable mode,
// the memory path must never read either API.
Object.defineProperty(globalThis,'indexedDB',{get(){throw Error('IndexedDB denied');},configurable:true});
Object.defineProperty(globalThis,'navigator',{get(){throw Error('navigator denied');},configurable:true});

const request={version:1,type:'create_match',request_id:'a',settings:{mode:'local'}};
test('memory journal enforces exact one pending mutation and clones it',async()=>{
  const lease=openMemoryJournal('actor');
  assert.equal(await lease.journal.load(),null);
  await lease.journal.save(request);await lease.journal.save({...request});
  await assert.rejects(lease.journal.save({...request,request_id:'b'}),/unresolved/);
  await assert.rejects(lease.journal.clear('b'),/mismatch/);
  const r=await lease.journal.load();r.settings.mode='changed';
  assert.deepEqual(await lease.journal.load(),request);
  await lease.journal.clear('a');assert.equal(await lease.journal.load(),null);
  await lease.close();await lease.close();await assert.rejects(lease.journal.save(request),/ended/);
  const fresh=openMemoryJournal('actor');assert.equal(await fresh.journal.load(),null);await fresh.close();
});

test('nonpersistent requests work when storage access throws; exact retry stays in memory',async()=>{
  let calls=[],closes=0;
  const session=await openLocalBrowserSession('actor',async()=>({
    stored:false,async exchange(req){calls.push(req);if(calls.length===1)throw Error('lost receipt');return {version:1,request_id:req.request_id,type:'error',code:'invalid_request',current_rev:null};},
    async close(){closes++;}
  }),{stored:false});
  assert.equal(session.stored,false);
  await assert.rejects(session.client.create({mode:{type:'local'}}),/lost receipt/);
  assert.ok(session.client.pending);
  await session.client.retry();assert.deepEqual(calls[0],calls[1]);assert.equal(session.client.pending,null);
  await session.close();assert.equal(closes,1);
});

test('explicit memory option cannot use a persistent or unidentified Host',async()=>{
  for(const value of [undefined,true]){
    let closed=0,exchanges=0;
    await assert.rejects(openLocalBrowserSession('actor',async()=>({stored:value,exchange(){exchanges++;},async close(){closed++;}}),{stored:false}),/storage mode mismatch/);
    assert.equal(closed,1);assert.equal(exchanges,0);
  }
  let opened=0;
  await assert.rejects(openLocalBrowserSession('actor',async()=>{opened++;}));
  assert.equal(opened,0,'stored mode never falls back to volatile journal');
});

test('pagehide invalidates memory journal before delayed receipt can revive session',async()=>{
  let resolve,closed=0;
  const received=new Promise(r=>resolve=r);
  const session=await openLocalBrowserSession('actor',()=>({
    stored:false,exchange:()=>received,async close(){closed++;resolve({version:1,request_id:'late',type:'error',code:'unavailable',current_rev:null});}
  }),{stored:false});
  const p=session.client.create({mode:{type:'local'}});
  await new Promise(r=>setTimeout(r,0));
  target.dispatchEvent(new Event('pagehide'));
  await assert.rejects(p,/ended/);
  await session.close();assert.equal(closed,1);assert.equal(session.signal.aborted,true);
  assert.equal(session.client.playable,false);
});
