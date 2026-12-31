import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const{default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width:1280,height:720},reducedMotion:"reduce"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const result=await page.evaluate(()=>{
   const board=document.querySelector("#board"),query=s=>board.querySelector('[data-square="'+s+'"]');
   const original=[...board.querySelectorAll(".square,.projected-piece,.projected-shadow,.piece-hit")];
   let added=0,removed=0,attr=0,records=0;
   const observer=new MutationObserver(()=>{});
   const times=[];
   function act(fn){const start=performance.now();fn();times.push(performance.now()-start);}
   function cycle(){
     act(()=>query("e2").click());
     act(()=>query("e2").dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowUp",bubbles:true})));
     act(()=>query("e3").dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true})));
     act(()=>query("e2").click());
     act(()=>query("e4").click());
     act(()=>query("e2").click());
     act(()=>query("e2").click());
   }
   for(let i=0;i<5;i++)cycle();times.length=0;
   const preserved=[...board.querySelectorAll(".square,.projected-piece,.projected-shadow,.piece-hit")];
   observer.observe(board,{childList:true,subtree:true,attributes:true});
   for(let i=0;i<40;i++)cycle();
   for(const m of observer.takeRecords()){records++;if(m.type==="attributes")attr++;else{added+=m.addedNodes.length;removed+=m.removedNodes.length;}}
   observer.disconnect();
   times.sort((a,b)=>a-b);
   return {actions:times.length,p50_ms:times[Math.floor(times.length*.5)],p95_ms:times[Math.floor(times.length*.95)],mean_ms:times.reduce((a,b)=>a+b,0)/times.length,added,removed,attr,records,totalNodes:original.length,retained:preserved.filter(n=>n.isConnected).length,focus:document.activeElement.dataset.square,targets:board.querySelectorAll(".target").length,selected:board.querySelectorAll('[aria-selected="true"]').length,tabStops:board.querySelectorAll('.square[tabindex="0"]').length};
 });
 console.log(JSON.stringify({browser:browser.version(),...result},null,2));
 assert.equal(result.focus,"e2");assert.equal(result.targets,0);assert.equal(result.selected,0);assert.equal(result.tabStops,1);assert.equal(errors.length,0);
 if(process.argv.includes("--optimized")){assert.equal(result.added,0);assert.equal(result.removed,0);assert.equal(result.retained,result.totalNodes)}
}finally{await browser.close()}
