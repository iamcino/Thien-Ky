import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {MatchClient} from './match-client.mjs';
import {V16Presenter,describeConfirmedMove,capturedThrough} from './v16-presenter.mjs';

const fixture=JSON.parse(readFileSync(new URL('../../contracts/v1/positive.json',import.meta.url)));
const base=fixture.snapshot_black_after_white.snapshot;
const clone=x=>structuredClone(x);
const initial=base.initial_fen;
const e4=base.fen;
const e5='rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2';
const record=(ply,uci,san,fen_after)=>({ply,uci,san,fen_after});
const snap=(change={})=>({...clone(base),...change});
const after=()=>snap({rev:2,fen:e5,side_to_move:'white',legal_moves:['g1f3'],
  history:[...base.history,record(2,'e7e5','e5',e5)],
  clock:{...base.clock,running:'white',sample_seq:11}});
const error=(r,code)=>({version:1,type:'error',request_id:r.request_id,code,current_rev:null});
const envelope=(r,s,type='snapshot')=>({version:1,type,request_id:r.request_id,
  snapshot:s,...(type==='receipt'?{claim_result:null}:{})});

function harness() {
 let seq=0,now=0;const calls=[],views=[];
 const client=new MatchClient(r=>new Promise((resolve,reject)=>calls.push({r,resolve,reject})),
   {makeId:()=>`request-${++seq}`,now:()=>now});
 const p=new V16Presenter(client,{publish:v=>views.push(v)});
 const last=()=>calls.at(-1);
 const reply=(s,type='snapshot')=>last().resolve(envelope(last().r,s,type));
 const open=async(s=base)=>{const work=p.open(s.match_id);reply(s);await work;return p.view;};
 return {p,client,calls,views,last,reply,open,tick:ms=>{now+=ms;p.refresh();}};
}
test('initial empty, actual MatchClient snapshot, machine black orientation and gated targets',async()=>{
 const h=harness();assert.equal(h.p.refresh().playable,false);assert.deepEqual(h.p.view.board,{});
 const open=h.p.open(base.match_id);assert.equal(h.p.view.connected,false);
 h.reply(base);await open;
 const v=h.p.view;
 assert.equal(v.orientation,'black');assert.equal(v.board.e4,'P');assert.equal(v.board.e7,'p');
 assert.equal(v.displayedPly,1);assert.deepEqual(v.history,base.history);assert.deepEqual(v.draggable,['e7','c7','g8']);
 assert.equal(h.p.select('e4'),false);assert.equal(h.p.select('e7'),true);assert.deepEqual(h.p.view.targets,['e5']);
 assert.throws(()=>h.p.view.board.e7='Q');assert.throws(()=>h.p.view.history.push({}));
 assert.equal(h.calls.length,1);
});
test('click dispatch sends real MatchClient command with exact seat/rev; animation only after accepted history',async()=>{
 const h=harness();await h.open();h.p.select('e7');const old=h.p.view.boardKey;
 const pending=h.p.activate('e5');assert.equal(h.p.view.pending,true);assert.equal(h.p.view.playable,false);
 assert.equal(h.p.view.boardKey,old);assert.equal(h.p.view.board.e7,'p');assert.equal(h.p.view.transition,null);
 assert.equal(h.last().r.expected_rev,1);assert.equal(h.last().r.as_side,'black');
 assert.deepEqual(h.last().r.command,{type:'play',uci:'e7e5'});
 const count=h.calls.length;await h.p.activate('e5');assert.equal(h.calls.length,count);
 h.reply(after(),'receipt');await pending;
 const v=h.p.view;assert.equal(v.board.e5,'p');assert.equal(v.board.e7,undefined);
 assert.equal(v.transition.uci,'e7e5');assert.deepEqual(v.transition.moving,[{from:'e7',to:'e5',piece:'p',landed:'p'}]);
 assert.equal(v.transition.toFen,e5);assert.equal(v.playable,false);assert.equal(v.history.length,2);
 assert.equal(h.p.refresh().transition,null);assert.equal(h.p.view.boardKey,v.boardKey);
});
test('clock-only refresh, orientation flip, equal rev polls do not replay animation or change UCI',async()=>{
 const h=harness();await h.open();h.p.select('e7');const key=h.p.view.boardKey;
 h.tick(300);assert.equal(h.p.view.clock.black_ms,299700);assert.equal(h.p.view.boardKey,key);
 h.p.flip();assert.equal(h.p.view.orientation,'white');assert.equal(h.p.view.selected,'e7');assert.notEqual(h.p.view.boardKey,key);
 const p=h.p.poll();h.reply(snap({clock:{...base.clock,sample_seq:11}}));await p;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.selected,'e7');
 const move=h.p.activate('e5');assert.equal(h.last().r.command.uci,'e7e5');h.reply(after(),'receipt');await move;
 assert.equal(h.p.view.orientation,'white');
});
test('stale promotion id, invalid suffix, disconnect and same-rev lost seat cannot send moves',async()=>{
 const h=harness(),start='4k3/P7/8/8/8/8/8/4K3 w - - 0 1';
 const queen='Q3k3/8/8/8/8/8/8/4K3 b - - 0 1';
 const s=snap({history:[],initial_fen:start,fen:start,side_to_move:'white',rev:0,
   controlled_sides:['white'],legal_moves:['a7a8q','a7a8r','a7a8b','a7a8n'],
   settings:{...base.settings,mode:{type:'local'}},clock:{...base.clock,running:'white'}});
 await h.open(s);h.p.select('a7');await h.p.activate('a8');
 const first=h.p.view.promotion;assert.deepEqual(first.choices,s.legal_moves);assert.equal(h.calls.length,1);
 await h.p.confirmPromotion(first.id,'a7a8');await h.p.confirmPromotion(first.id,'a7a8k');assert.equal(h.calls.length,1);
 h.p.cancelPromotion(first.id);h.p.select('a7');await h.p.activate('a8');
 const second=h.p.view.promotion;assert.notEqual(second.id,first.id);
 await h.p.confirmPromotion(first.id,'a7a8q');assert.equal(h.calls.length,1);
 const poll=h.p.poll();h.reply({...s,controlled_sides:[],clock:{...s.clock,sample_seq:11}});await poll;
 assert.equal(h.p.view.promotion,null);assert.equal(h.p.view.playable,false);
 await h.p.confirmPromotion(second.id,'a7a8q');assert.equal(h.calls.length,2);
 const regained=h.p.poll();h.reply({...s,clock:{...s.clock,sample_seq:12}});await regained;
 h.p.select('a7');await h.p.activate('a8');const promotion=h.p.view.promotion;
 const move=h.p.confirmPromotion(promotion.id,'a7a8q');
 assert.equal(h.last().r.command.uci,'a7a8q');assert.equal(h.p.view.board.a7,'P');
 h.reply({...s,rev:1,fen:queen,side_to_move:'black',legal_moves:[],
   history:[record(1,'a7a8q','a8=Q+',queen)],clock:{...s.clock,sample_seq:13,running:'black'}},'receipt');await move;
 assert.equal(h.p.view.board.a8,'Q');assert.deepEqual(h.p.view.transition.moving,[{from:'a7',to:'a8',piece:'P',landed:'Q'}]);
 assert.deepEqual(h.p.view.captured,{white:[],black:[]});
});
test('review loading and selected ply are read only; late read after Live ignored',async()=>{
 const h=harness();await h.open();h.p.select('e7');
 const read=h.p.readPly(0),q=h.last();assert.equal(h.p.view.mode,'review-loading');
 assert.equal(h.p.view.playable,false);assert.equal(h.p.view.selected,null);await h.p.activate('e7');
 assert.equal(h.calls.length,2);
 q.resolve({version:1,type:'review',request_id:q.r.request_id,match_id:base.match_id,rev:1,ply:0,fen:initial});await read;
 assert.equal(h.p.view.mode,'review');assert.equal(h.p.view.board.e2,'P');assert.equal(h.p.view.board.e4,undefined);
 assert.equal(h.p.view.displayedPly,0);assert.deepEqual(h.p.view.history,base.history);
 assert.equal(h.p.live().board.e4,'P');assert.equal(h.p.view.transition,null);
 const late=h.p.readPly(0),l=h.last();h.p.live();
 l.resolve({version:1,type:'review',request_id:l.r.request_id,match_id:base.match_id,rev:1,ply:0,fen:initial});
 await late;assert.equal(h.p.view.mode,'live');assert.equal(h.p.view.board.e4,'P');
});
test('disconnect freezes clock and input; exact retry is MatchClient-owned, reconnect snap has no animation',async()=>{
 const h=harness();await h.open();h.p.select('e7');
 const work=h.p.activate('e5'),request=h.last().r;h.last().reject(Error('disconnect'));await assert.rejects(work);
 assert.equal(h.p.view.connected,false);assert.equal(h.p.view.pending,true);assert.equal(h.p.view.playable,false);
 const frozen=h.p.view.clock.black_ms;h.tick(5000);assert.equal(h.p.view.clock.black_ms,frozen);
 const retry=h.p.retry();assert.deepEqual(h.last().r,request);h.reply(after(),'receipt');await retry;
 assert.equal(h.p.view.connected,false);assert.equal(h.p.view.transition,null);
 const poll=h.p.poll();h.reply({...after(),clock:{...after().clock,sample_seq:12}});await poll;
 assert.equal(h.p.view.board.e5,'p');assert.equal(h.p.view.transition,null);
});
test('stale reply and permission error cannot display old legal moves or promotion',async()=>{
 const h=harness();await h.open();h.p.select('e7');const p=h.p.activate('e5');
 h.last().resolve(error(h.last().r,'forbidden'));await p;
 assert.equal(h.p.view.connected,false);assert.deepEqual(h.p.view.board,{});assert.deepEqual(h.p.view.draggable,[]);
 assert.equal(h.p.view.promotion,null);assert.equal(h.p.view.error,'forbidden');
 const count=h.calls.length;await h.p.activate('e5');assert.equal(h.calls.length,count);
});
test('drag object token cannot be replayed, cloned or used across revisions',async()=>{
 const h=harness();await h.open();const drag=h.p.beginDrag('e7');
 assert(drag);await h.p.drop(clone(drag),'e5');assert.equal(h.calls.length,1);
 const poll=h.p.poll();h.reply(snap({rev:2,clock:{...base.clock,sample_seq:11}}));await poll;
 await h.p.drop(drag,'e5');assert.equal(h.calls.length,2);
 const fresh=h.p.beginDrag('e7'),move=h.p.drop(fresh,'e5');
 assert.equal(h.last().r.command.uci,'e7e5');h.reply({...after(),rev:3},'receipt');await move;
 await h.p.drop(fresh,'e5');assert.equal(h.calls.length,3);
});
test('undo, skipped plies, divergent history and match change snap, clock zero not terminal',async()=>{
 const h=harness();await h.open();const p=h.p.poll();h.reply(after());await p;
 assert(h.p.view.transition);const undo=h.p.poll();h.reply(snap({rev:3,clock:{...base.clock,sample_seq:12}}));await undo;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.board.e7,'p');
 h.tick(400000);assert.equal(h.p.view.clock.black_ms,0);assert.equal(h.p.view.outcome,null);
 const terminal=h.p.poll();h.reply(snap({rev:4,outcome:{type:'win',winner:'white',reason:'timeout'},legal_moves:[],
  clock:{...base.clock,sample_seq:13,black_ms:0,running:null}}));await terminal;
 assert.equal(h.p.view.outcome.reason,'timeout');assert.equal(h.p.view.playable,false);
 const newRoute=h.p.open('m-002');h.reply(snap({match_id:'m-002'}));await newRoute;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.orientation,'black');
});
test('confirmed difference describes capture, en passant, castle, underpromotion; mismatch snaps',()=>{
 const e=describeConfirmedMove('4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1',
  record(1,'e5d6','exd6','4k3/8/3P4/8/8/8/8/4K3 b - - 0 1'));
 assert.deepEqual(e.captured,[{square:'d5',piece:'p'}]);
 const castle=describeConfirmedMove('4k3/8/8/8/8/8/8/4K2R w K - 0 1',record(1,'e1g1','O-O','4k3/8/8/8/8/8/8/5RK1 b - - 1 1'));
 assert.deepEqual(castle.moving,[{from:'e1',to:'g1',piece:'K',landed:'K'},{from:'h1',to:'f1',piece:'R',landed:'R'}]);
 const f='4k3/8/8/3p4/2N5/8/8/4K3 w - - 0 1',r=record(1,'c4d5','Nxd5','4k3/8/8/3N4/8/8/8/4K3 b - - 0 1');
 assert.deepEqual(describeConfirmedMove(f,r).captured,[{square:'d5',piece:'p'}]);
 assert.deepEqual(capturedThrough(f,[r]),{white:[],black:['p']});
 const promotion=describeConfirmedMove('1r2k3/P7/8/8/8/8/8/4K3 w - - 0 1',
  record(1,'a7b8n','axb8=N','1N2k3/8/8/8/8/8/8/4K3 b - - 0 1'));
 assert.deepEqual(promotion.captured,[{square:'b8',piece:'r'}]);
 assert.equal(promotion.moving[0].landed,'N');
 assert.equal(describeConfirmedMove(f,{...r,fen_after:'4k3/8/8/3N4/8/8/8/3K4 b - - 0 1'}),null);
 assert.equal(capturedThrough(f,[{...r,ply:2}]),null);
});
test('nonplay commands retain explicit seat and mutate through MatchClient only',async()=>{
 const h=harness();await h.open();await assert.rejects(h.p.command('black',{type:'play',uci:'e7e5'}));
 const pause=h.p.command('black',{type:'pause'});assert.equal(h.last().r.as_side,'black');assert.deepEqual(h.last().r.command,{type:'pause'});
 h.reply(snap({rev:2,paused:true,clock:{...base.clock,sample_seq:11,running:null}}),'receipt');await pause;
 assert.equal(h.p.view.paused,true);assert.equal(h.p.view.playable,false);assert.equal(h.p.view.transition,null);
});
test('clock samples reuse decoded board; loss and reacquisition of seat preserve manual orientation',async()=>{
 const h=harness();await h.open();h.p.flip();const b=h.p.view.board;
 h.tick(50);assert.equal(h.p.view.board,b);
 const poll=h.p.poll();h.last().resolve(error(h.last().r,'forbidden'));await poll;
 const fresh=h.p.poll();h.reply(snap({clock:{...base.clock,sample_seq:11}}));await fresh;
 assert.equal(h.p.view.orientation,'white');
});
test('renderer exception does not replace real Host receipt or leave pending operation',async()=>{
 let n=0;
 const c=new MatchClient(async r=>envelope(r,r.type==='command'?after():base,r.type==='command'?'receipt':'snapshot'),{makeId:()=>`r-${++n}`});
 let failing=true;const p=new V16Presenter(c,{publish(){if(failing)throw Error('renderer broken')}});
 await p.open(base.match_id);assert.match(p.renderError.message,/renderer broken/);
 p.select('e7');const receipt=await p.activate('e5');assert.equal(receipt.type,'receipt');
 assert.equal(c.pending,null);assert.equal(p.view.board.e5,'p');
 failing=false;p.refresh();assert.equal(p.renderError,null);
});
test('multi-ply jumps and changed prefix never animate; malformed history suppresses capture/motion only',async()=>{
 const h=harness();await h.open();
 const f3='rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2';
 const jumped={...after(),rev:3,fen:f3,side_to_move:'black',
  history:[...after().history,record(3,'g1f3','Nf3',f3)],
  legal_moves:['g8f6'],clock:{...base.clock,sample_seq:12}};
 const p=h.p.poll();h.reply(jumped);await p;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.board.f3,'N');
 const divergent={...jumped,rev:4,history:[{...jumped.history[0],san:'changed'},...jumped.history.slice(1),
  record(4,'g8f6','Nf6','bad')],clock:{...base.clock,sample_seq:13}};
 const q=h.p.poll();h.reply(divergent);await q;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.captured,null);assert.equal(h.p.view.board.f3,'N');
});

test('one appended move across multiple revisions snaps, even if FEN difference can animate',async()=>{
 const h=harness();await h.open();
 const poll=h.p.poll();h.reply({...after(),rev:4});await poll;
 assert.equal(h.p.view.history.length,2);assert.equal(h.p.view.board.e5,'p');
 assert.equal(h.p.view.transition,null);
});
test('flip, review, disconnect never re-emit transition from previously confirmed move',async()=>{
 const h=harness();await h.open();
 let poll=h.p.poll();h.reply(after());await poll;assert(h.p.view.transition);
 assert.equal(h.p.flip().transition,null);
 const read=h.p.readPly(0),r=h.last();r.resolve({version:1,type:'review',request_id:r.r.request_id,match_id:base.match_id,rev:2,ply:0,fen:initial});await read;
 assert.equal(h.p.view.transition,null);assert.equal(h.p.live().transition,null);
 poll=h.p.poll();h.last().reject(Error('offline'));await assert.rejects(poll);
 assert.equal(h.p.view.transition,null);assert.equal(h.p.view.canCommand,false);
});
