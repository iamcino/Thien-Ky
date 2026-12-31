import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import fs from "node:fs/promises";
import path from "node:path";
const require=createRequire(import.meta.url);
const {chromium:pw}=require(process.env.TK_PLAYWRIGHT || "playwright");
let launch={headless:true};
if(process.env.TK_CHROMIUM_PACKAGE){
 const {default:chromium}=await import(process.env.TK_CHROMIUM_PACKAGE);
 launch={headless:true,executablePath:await chromium.executablePath(),args:chromium.args}
}
const width=Number(process.argv[2]||1440),height=Number(process.argv[3]||1050);
const runMotion=process.argv.includes("--motion");
const out=process.env.TK_BROWSER_EVIDENCE||path.join(process.cwd(),"browser-evidence");
await fs.mkdir(out,{recursive:true});
const browser=await pw.launch(launch);
console.log("Chromium",browser.version());
try{
 const page=await browser.newPage({viewport:{width,height},reducedMotion:runMotion?"no-preference":"reduce"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const geometry=await page.evaluate(()=>{
  const board=document.getElementById("board").getBoundingClientRect();
  const sq=[...document.querySelectorAll(".square")].map(b=>{
   const r=b.getBoundingClientRect(),x=r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y=r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100;
   const visible=x>=0&&x<innerWidth&&y>=0&&y<innerHeight;
   return {pos:b.dataset.square,x,y,hit:visible?(document.elementFromPoint(x,y)?.closest(".piece-hit")?.dataset.pos||document.elementFromPoint(x,y)?.closest(".square")?.dataset.square):null,visible}
  });
  const img=[...document.querySelectorAll(".projected-piece")].map(i=>{const r=i.getBoundingClientRect(),p=sq.find(q=>q.pos===i.dataset.pos);return [i.complete,i.naturalWidth,r.width,Math.abs(r.left+r.width/2-p.x),Math.abs(r.top+r.height*.8074648-p.y)]});
  return {pageWidth:document.documentElement.scrollWidth,width:innerWidth,boardWidth:board.width,boardHeight:board.height,sq,img,labels:document.getElementById("fileLabels").textContent};
 });
 assert.equal(geometry.sq.length,64);assert.equal(geometry.img.length,32);
 assert(geometry.pageWidth<=width+1,JSON.stringify({width,scroll:geometry.pageWidth}));assert.equal(geometry.labels,"abcdefgh");
 assert(geometry.img.every(([done,natural,render,ex,ey])=>done&&natural===280&&render>0&&ex<1.1&&ey<1.1),JSON.stringify(geometry.img));
 assert(geometry.sq.filter(q=>q.visible).every(q=>q.hit===q.pos),JSON.stringify(geometry.sq.filter(q=>q.visible&&q.hit!==q.pos)));
 assert(Math.abs(geometry.boardHeight/geometry.boardWidth-Math.cos(Math.PI/6)*.965)<.005);
 console.log("PASS initial size",width,height,"board",Math.round(geometry.boardWidth),Math.round(geometry.boardHeight),"visible centers",geometry.sq.filter(q=>q.visible).length,"all anchor errors <1.1px");
 if(process.argv.includes("--screenshot"))await page.screenshot({path:path.join(out,`view-${width}.png`),fullPage:true,timeout:120000});
 async function clickCell(pos){
  const coords=await page.evaluate(pos=>{const b=document.querySelector('[data-square="'+pos+'"]');b.scrollIntoView({block:"center"});const r=b.getBoundingClientRect();return{x:r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100}},pos);
  await page.mouse.click(coords.x,coords.y);
 }
 const raisedHead=await page.evaluate(()=>{
   const h=document.querySelector('.piece-hit[data-pos="e2"]'),b=document.querySelector('.square[data-square="e2"]');b.scrollIntoView({block:"center"});
   const r=h.getBoundingClientRect(),cell=b.getBoundingClientRect();
   for(let y=Math.max(1,Math.ceil(r.top));y<cell.top;y++)for(let dx=-6;dx<=6;dx++){
    const x=r.left+r.width/2+dx;
    if(document.elementFromPoint(x,y)?.closest(".piece-hit")?.dataset.pos==="e2")return {x,y}
   }
   return null;
  });
  assert(raisedHead,"e2 visible body must be selectable above its tile");
  await page.mouse.click(raisedHead.x,raisedHead.y);
  console.log("PASS clicked raised head outside physical e2 tile");
 assert.equal(await page.locator(".target").count(),2);
 await clickCell("e4");
 assert((await page.locator("#selection").textContent()).includes("e2e4"));
 if(runMotion){
  assert.equal(await page.locator(".projected-piece.flight").count(),1);
  assert.equal(await page.locator(".projected-shadow.flight-shadow").count(),1);
  await page.waitForFunction(()=>!document.querySelector(".projected-piece.flight"),{},{timeout:10000});
  assert.equal(await page.locator(".projected-piece").count(),32);assert.equal(await page.locator('.projected-piece[data-pos="e4"]').count(),0);
  console.log("PASS real motion animation/ground shadow; no fixture move committed");
 }else{assert.equal(await page.locator(".projected-piece.flight").count(),0);}
 // Subsequent selectors use native DOM click because each window has already
 // tested pointer hits at the correct projected centers.
 await page.evaluate(()=>document.getElementById("flipQuick").click());
 assert.equal(await page.locator("#fileLabels").textContent(),"hgfedcba");
 await page.evaluate(()=>{const t=document.getElementById("tilt");t.value="40";t.dispatchEvent(new Event("change"));});
 assert((await page.locator(".projected-piece").first().getAttribute("src")).includes("tilt40"));
 await page.evaluate(()=>document.getElementById("theme").click());
 if(process.argv.includes("--screenshot"))await page.screenshot({path:path.join(out,`light-40-${width}.png`),fullPage:true,timeout:120000});
 assert.equal(errors.length,0,errors.join("\n"));
 console.log("PASS real pointer, flip, alternate angle, theme, reduced motion",!runMotion)
}finally{await browser.close();}
