import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url),{chromium}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await chromium.launch(launch);
const url=pathToFileURL(path.join(process.cwd(),"index.html")).href;
const out=process.env.TK_ARTISAN_EVIDENCE||"artisan-evidence";
await fs.mkdir(out,{recursive:true});
try{
 for(const [width,height] of [[320,640],[390,844],[844,1100],[1280,720],[1440,1050]]){
  const p=await browser.newPage({viewport:{width,height},deviceScaleFactor:width===1440?2:1,isMobile:width<=640,hasTouch:width<=640,reducedMotion:"reduce"});
  const errors=[];p.on("pageerror",e=>errors.push(String(e)));
  await p.goto(url,{waitUntil:"load"});
  const select=async(tilt)=>{
   await p.locator("#materialsJump").click();await p.locator("#tilt").selectOption(String(tilt));
   await p.locator("#closeAppearance").click();
   await p.waitForFunction(()=>[...document.querySelectorAll(".projected-piece")].every(i=>i.complete&&i.naturalWidth===280&&i.naturalHeight===406));
  };
  for(const tilt of [30,40]){
   await select(tilt);
   for(const flip of [false,true]){
    if(flip)await p.locator("#flipQuick").click();
    await p.locator("#board").scrollIntoViewIfNeeded();
    const q=await p.evaluate(()=>{
     const hits=[],anchors=[];
     for(const b of document.querySelectorAll(".square")){
      const r=b.getBoundingClientRect(),x=r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y=r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100;
      const i=document.querySelector('.projected-piece[data-pos="'+b.dataset.square+'"]');
      if(i){const a=i.getBoundingClientRect();anchors.push(Math.abs(a.left+a.width/2-x),Math.abs(a.top+a.height*328/406-y))}
      if(x>=0&&x<innerWidth&&y>=0&&y<innerHeight){
       const node=document.elementFromPoint(x,y),hit=node?.closest(".piece-hit")?.dataset.pos||node?.closest(".square")?.dataset.square;
       hits.push({pos:b.dataset.square,hit});
      }
     }
     return {hits,anchors,board:document.querySelector("#boardWrap").dataset.board,piece:document.querySelector("#boardWrap").dataset.piece,files:document.querySelector("#fileLabels").textContent,scroll:document.documentElement.scrollWidth,pieces:document.querySelectorAll(".projected-piece").length};
    });
    assert.equal(q.board,"artisan");assert.equal(q.piece,"artisan");assert.equal(q.pieces,32);assert.equal(q.files,flip?"hgfedcba":"abcdefgh");assert(q.scroll<=width+1);
    assert(q.hits.length>=48&&q.hits.every(o=>o.pos===o.hit),JSON.stringify({width,tilt,flip,failed:q.hits.filter(o=>o.pos!==o.hit)}));
    assert(Math.max(...q.anchors)<1.1,JSON.stringify({width,tilt,flip,anchors:q.anchors}));
    if((width===1440||width===390)&&!flip)await p.screenshot({path:path.join(out,"artisan-"+width+"-"+tilt+".png"),fullPage:true});
    if(flip)await p.locator("#flipQuick").click();
   }
  }
  const center=pos=>p.evaluate(pos=>{const b=document.querySelector('[data-square="'+pos+'"]'),r=b.getBoundingClientRect();return{x:r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100}},pos);
  await p.locator("#board").scrollIntoViewIfNeeded();
  for(const sq of ["e2","e4"]){const c=await center(sq);if(width<=640)await p.touchscreen.tap(c.x,c.y);else await p.mouse.click(c.x,c.y)}
  assert.match(await p.locator("#selection").textContent(),/e2e4/);
  assert.equal(errors.length,0,errors.join("\n"));
  await p.close();
  console.log("PASS",width,height,"both tilts, both sides, Artisan decode, centered origin, all visible square center hits, sample move");
 }
}finally{await browser.close()}
