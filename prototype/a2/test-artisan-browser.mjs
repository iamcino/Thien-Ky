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
       const node=document.elementFromPoint(x,y),hit=node?.closest(".square-center-hit")?.dataset.pos||node?.closest(".piece-hit")?.dataset.pos||node?.closest(".square")?.dataset.square;
       hits.push({pos:b.dataset.square,hit});
      }
     }
     const plane=document.querySelector("#board").getBoundingClientRect(),frame=document.querySelector(".board-frame").getBoundingClientRect();
     const ranks=[...document.querySelectorAll("#rankLabels span")].map((e,i)=>{const r=e.getBoundingClientRect(),q=TKProjection.project(0,i+.5);return {gap:plane.left+plane.width*q.x-r.right,alignment:Math.abs(r.top+r.height/2-(plane.top+plane.height*q.y)),edge:r.left-(frame.left+frame.width*.035*(1-(i+.5)/8))}});
     const coordFiles=[...document.querySelectorAll("#fileLabels span")].map((e,i)=>{const r=e.getBoundingClientRect(),q=TKProjection.project(i+.5,8);return {gap:r.top-plane.bottom,edge:frame.bottom-r.bottom,alignment:Math.abs(r.left+r.width/2-(plane.left+plane.width*q.x))}});
     return {hits,anchors,ranks,coordFiles,board:document.querySelector("#boardWrap").dataset.board,piece:document.querySelector("#boardWrap").dataset.piece,files:document.querySelector("#fileLabels").textContent,scroll:document.documentElement.scrollWidth,centerCount:document.querySelectorAll(".square-center-hit").length,path:[...document.querySelectorAll(".projected-piece")].map(i=>i.getAttribute("src")),width:parseFloat(document.querySelector(".projected-piece").style.width),pieces:document.querySelectorAll(".projected-piece").length};
    });
    assert.equal(q.board,"artisan");assert.equal(q.piece,"artisan");assert.equal(q.pieces,32);assert.equal(q.files,flip?"hgfedcba":"abcdefgh");assert(q.scroll<=width+1);
    const compact=width<=640&&tilt===40;assert(q.path.every(v=>v.includes("/tilt"+tilt+"/")));assert.equal(q.centerCount,compact?64:0);
    assert(q.hits.length>=48&&q.hits.every(o=>o.pos===o.hit),JSON.stringify({width,tilt,flip,failed:q.hits.filter(o=>o.pos!==o.hit)}));
    assert(Math.max(...q.anchors)<1.1,JSON.stringify({width,tilt,flip,anchors:q.anchors}));
    assert(q.ranks.every(o=>o.gap>=2&&o.edge>=1&&o.alignment<1.1),JSON.stringify({width,tilt,flip,ranks:q.ranks}));
    assert(q.coordFiles.every(o=>o.gap>=2&&o.edge>=2&&o.alignment<1.1),JSON.stringify({width,tilt,flip,files:q.coordFiles}));
    if((width===1440||width===390)&&!flip)await p.screenshot({path:path.join(out,"artisan-"+width+"-"+tilt+".png"),fullPage:true});
    if(flip)await p.locator("#flipQuick").click();
   }
  }
  const center=pos=>p.evaluate(pos=>{const b=document.querySelector('[data-square="'+pos+'"]'),r=b.getBoundingClientRect();return{x:r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100}},pos);
  await p.locator("#board").scrollIntoViewIfNeeded();
  for(const sq of ["e2","e4"]){const c=await center(sq);if(width<=640)await p.touchscreen.tap(c.x,c.y);else await p.mouse.click(c.x,c.y)}
  assert.match(await p.locator("#selection").textContent(),/e2e4/);
  if(width<=640){
   if(await p.locator('.square[data-square="e2"]').getAttribute("aria-selected")==="true"){const c=await center("e2");await p.touchscreen.tap(c.x,c.y);}
   // At deep mobile tilt a tall silhouette can overlap the neighboring cell.
   // Its exposed head outside the center-priority area must still select it.
   const head=await p.evaluate(()=>{
    const b=document.querySelector('[data-square="e2"]'),h=document.querySelector('.piece-hit[data-pos="e2"]'),r=h.getBoundingClientRect(),cell=b.getBoundingClientRect();
    const owns=(x,y)=>document.elementFromPoint(x,y)?.closest(".piece-hit")?.dataset.pos==="e2";
    for(let y=Math.max(2,Math.ceil(r.top));y<cell.top;y++)for(let dx=0;dx<r.width/2;dx++)for(const x of [r.left+r.width/2-dx,r.left+r.width/2+dx])if([[0,0],[-2,0],[2,0],[0,-2],[0,2]].every(([a,b])=>owns(x+a,y+b)))return {x,y};
    return null;
   });
   assert(head,"raised pawn head must still be selectable outside its own tile");
   await p.touchscreen.tap(head.x,head.y);
   assert.equal(await p.locator('.square[data-square="e2"]').getAttribute("aria-selected"),"true");
   const dest=await center("e3");await p.touchscreen.tap(dest.x,dest.y);
   assert.match(await p.locator("#selection").textContent(),/e2e3/);
   // Return to the first preview for the resize preservation assertion.
   const from=await center("e2"),next=await center("e4");if(await p.locator('.square[data-square="e2"]').getAttribute("aria-selected")!=="true")await p.touchscreen.tap(from.x,from.y);await p.touchscreen.tap(next.x,next.y);
  }
  assert.equal(errors.length,0,errors.join("\n"));
  if(width===390){await p.setViewportSize({width:844,height:620});await p.waitForFunction(()=>document.querySelectorAll(".square-center-hit").length===0);await p.setViewportSize({width,height});await p.waitForFunction(()=>document.querySelectorAll(".square-center-hit").length===64);assert.match(await p.locator("#selection").textContent(),/e2e4/);}
  await p.close();
  console.log("PASS",width,height,"both tilts, both sides, Artisan decode, centered origin, all visible square center hits, engraved coordinate clearances, sample move");
 }
}finally{await browser.close()}
