// A3 real native Host entry-point smoke, not a browser Host or renderer.
// node clients/web/presenter-host-smoke.mjs target/debug/tk-host[.exe]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {MatchClient} from './match-client.mjs';
import {V16Presenter} from './v16-presenter.mjs';
const bin=process.argv[2];if(!bin)throw Error('usage: presenter-host-smoke.mjs path/to/tk-host');
const dir=await mkdtemp(join(tmpdir(),'tk-presenter-'));
const db=join(dir,'test.sqlite');
const child=spawn(resolve(bin),['--db',db],{stdio:['pipe','pipe','pipe']});
const closed=once(child,'close');closed.catch(()=>{});
const waiting=new Map();let stderr='';
child.stderr.setEncoding('utf8');child.stderr.on('data',s=>stderr+=s);
const fail=e=>{for(const p of waiting.values())p.reject(e);waiting.clear();};
child.on('error',fail);child.on('exit',()=>fail(Error('Host exited')));child.stdin.on('error',fail);
createInterface({input:child.stdout}).on('line',line=>{
  let response;try{response=JSON.parse(line);}catch(e){fail(e);return;}
  const p=waiting.get(response.request_id);if(p){waiting.delete(response.request_id);p.resolve(response);}
});
let lose=false,lastRequest=null,lastReceipt=null;
const exchange=req=>new Promise((resolve,reject)=>{
 const done=(fn,v)=>{clearTimeout(timer);fn(v);};
 const timer=setTimeout(()=>{waiting.delete(req.request_id);reject(Error('Host timeout'));},10000);
 waiting.set(req.request_id,{resolve:r=>done(resolve,r),reject:e=>done(reject,e)});
 child.stdin.write(JSON.stringify(req)+'\n');
}).then(r=>{if(lose){lose=false;lastRequest=req;lastReceipt=r;throw Error('receipt lost after commit');}return r;});
const settings={mode:{type:'local'},policy:{ruleset:'casual_v1',allow_undo:true,allow_pause:true,allow_hint:true},
  time_control:{initial_ms:300000,increment_ms:3000}};
const p=new V16Presenter(new MatchClient(exchange));
const play=async(from,to)=>{assert(p.select(from));return p.activate(to);};
try {
 await p.create(settings);assert.equal(p.view.revision,0);assert.equal(p.view.orientation,'white');
 assert.equal(Object.keys(p.view.board).length,32);assert(p.select('e2'));
 assert.deepEqual([...p.view.targets].sort(),['e3','e4']);
 const pending=p.activate('e4');
 assert.equal(p.view.board.e2,'P');assert.equal(p.view.pending,true);assert.equal(p.view.transition,null);
 await pending;assert.equal(p.view.board.e4,'P');assert.equal(p.view.transition.uci,'e2e4');
 assert.equal(p.refresh().transition,null);
 await play('e7','e5');assert.equal(p.view.transition.uci,'e7e5');
 await p.readPly(0);assert.equal(p.view.mode,'review');assert.equal(p.view.board.e2,'P');assert.equal(p.view.playable,false);
 p.live();assert.equal(p.view.board.e4,'P');assert.equal(p.view.transition,null);
 await p.command('white',{type:'pause'});assert.equal(p.view.playable,false);assert.equal(p.view.clock.running,null);
 await p.command('white',{type:'resume'});assert.equal(p.view.playable,true);
 await p.command('white',{type:'undo'});assert.equal(p.view.history.length,1);
 assert.equal(p.view.transition,null);assert.equal(p.view.board.e7,'p');
 lose=true;await assert.rejects(play('e7','e5'),/receipt lost/);
 assert.equal(p.view.connected,false);assert.equal(p.view.playable,false);assert.equal(p.view.board.e7,'p');
 assert.equal(lastReceipt.type,'receipt');assert.equal(lastRequest.command.uci,'e7e5');
 await p.retry();assert.equal(p.view.connected,false);assert.equal(p.view.transition,null);
 await p.poll();assert.equal(p.view.board.e5,'p');assert.equal(p.view.history.length,2);assert.equal(p.view.transition,null);
 // Actual native Host rejects any move not offered by MatchClient targets.
 assert.equal(p.select('a8'),false);await p.activate('a7');assert.equal(p.view.history.length,2);
 await p.command('white',{type:'resign'});assert.deepEqual(p.view.outcome,{type:'win',winner:'black',reason:'resignation'});
 assert.equal(p.view.playable,false);assert.equal(p.view.transition,null);
 console.log('PASS actual native tk-host -> MatchClient -> V16Presenter: confirmed motion, read-only history, pause/resume, undo, dropped receipt exact retry+poll, terminal outcome');
 // Special moves from ordinary real Host games, no injected FEN or fake Host.
 const scenario=async moves=>{
   const v=new V16Presenter(new MatchClient(exchange));
   await v.create({...settings,time_control:null});
   for(const uci of moves){assert(v.select(uci.slice(0,2)),uci);await v.activate(uci.slice(2,4));}
   return v;
 };
 const ep=await scenario(['e2e4','a7a6','e4e5','d7d5','e5d6']);
 assert.equal(ep.view.transition.uci,'e5d6');
 assert.deepEqual(ep.view.transition.captured,[{square:'d5',piece:'p'}]);
 assert.deepEqual(ep.view.captured.black,['p']);
 assert.equal(ep.view.board.d5,undefined);
 const castle=await scenario(['e2e4','e7e5','g1f3','b8c6','f1b5','a7a6','e1g1']);
 assert.deepEqual(castle.view.transition.moving,[
   {from:'e1',to:'g1',piece:'K',landed:'K'},
   {from:'h1',to:'f1',piece:'R',landed:'R'}]);
 assert.equal(castle.view.board.g1,'K');assert.equal(castle.view.board.f1,'R');
 const promotion=await scenario(['a2a4','h7h5','a4a5','h5h4','a5a6','h4h3','a6b7','h3g2']);
 assert(promotion.select('b7'));await promotion.activate('a8');
 assert.deepEqual([...promotion.view.promotion.choices].sort(),['b7a8b','b7a8n','b7a8q','b7a8r']);
 assert.equal(promotion.view.board.b7,'P');
 await promotion.confirmPromotion(promotion.view.promotion.id,'b7a8n');
 assert.equal(promotion.view.board.a8,'N');assert.equal(promotion.view.transition.uci,'b7a8n');
 assert.deepEqual(promotion.view.transition.captured,[{square:'a8',piece:'r'}]);
 assert.deepEqual(promotion.view.captured.black,['p','r']);
 console.log('PASS real native Host special moves: EP capture, castling two-piece transition, four offered promotions and chosen underpromotion capture');
 // Real engine is connected at this main revision. Exercise each chosen
 // human color / level, not a fabricated machine move or strength benchmark.
 const sleep=ms=>new Promise(r=>setTimeout(r,ms));
 for(const side of ['white','black'])for(const level of ['easy','medium','hard','auto','sovereign']){
   const v=new V16Presenter(new MatchClient(exchange));
   await v.create({...settings,mode:{type:'machine',human_side:side,level},
     time_control:{initial_ms:60000,increment_ms:0}});
   assert.equal(v.view.orientation,side);assert.deepEqual(v.view.controlledSides,[side]);
   assert.equal(v.view.settings.mode.level,level);
   if(side==='white'){
     assert.equal(v.view.playable,true);
     assert(v.select('e2'));await v.activate('e4');
     assert.equal(v.view.transition.uci,'e2e4');assert.equal(v.view.playable,false);
   }else assert.equal(v.view.playable,false);
   const expires=Date.now()+10000;
   let engineTransition=null;
   while(!v.view.playable && Date.now()<expires){
     await sleep(75);await v.poll();
     engineTransition=v.view.transition??engineTransition;
     assert.equal(v.view.outcome,null);
   }
   assert.equal(v.view.playable,true,side+' '+level+' no confirmed machine move');
   const n=side==='white'?2:1;
   assert.equal(v.view.history.length,n);assert.equal(v.view.sideToMove,side);
   assert.equal(engineTransition?.uci,v.view.history.at(-1).uci);
   assert.equal(v.view.fen,v.view.history.at(-1).fen_after);
   // Resign once the machine move is confirmed; do not leave searches alive.
   await v.command(side,{type:'resign'});assert.equal(v.view.outcome?.type,'win');
   assert.equal(v.view.playable,false);
   console.log('PASS real native engine presenter',side,level,'machine move',engineTransition.uci);
 }
}finally{
 child.stdin.end();try{const [code]=await closed;assert.equal(code,0,stderr);}
 finally {await rm(dir,{recursive:true,force:true});}
}
