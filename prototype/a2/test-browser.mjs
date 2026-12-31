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
const out=process.env.TK_BROWSER_EVIDENCE||path.join(process.cwd(),"browser-evidence");
await fs.mkdir(out,{recursive:true});
const browser=await pw.launch(launch);
console.log("Chromium",browser.version());
const errors=[];
const root=pathToFileURL(path.join(process.cwd(),"index.html")).href;
const page=await browser.newPage({viewport:{width:1440,height:1050},reducedMotion:"reduce"});
page.on("pageerror",e=>errors.push(String(e)));
for(const [width,height] of [[1440,1050],[1280,900],[844,1100],[390,844],[320,720]]){
 await page.setViewportSize({width,height});
 await page.goto(root,{waitUntil:"load"});
 assert.equal(await page.locator(".square").count(),64);
 assert.equal(await page.locator(".projected-piece").count(),32);
 const geometry=await page.evaluate(()=>{
  const board=document.getElementById("board").getBoundingClientRect();
  const hit=[...document.querySelectorAll(".square")].map(b=>{
   const r=b.getBoundingClientRect(),x=r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y=r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100;
   const visible=x>=0&&x<innerWidth&&y>=0&&y<innerHeight;
   return {pos:b.dataset.square,hit:visible?(document.elementFromPoint(x,y)?.closest(".piece-hit")?.dataset.pos||document.elementFromPoint(x,y)?.closest(".square")?.dataset.square):null,visible}
  });
  const img=[...document.querySelectorAll(".projected-piece")].map(i=>[i.complete,i.naturalWidth,i.getBoundingClientRect().width])
  return {pageWidth:document.documentElement.scrollWidth,width:innerWidth,boardWidth:board.width,boardHeight:board.height,hit,img,labels:document.getElementById("fileLabels").textContent};
 });
 assert(geometry.pageWidth<=width+1,JSON.stringify({width,scroll:geometry.pageWidth}));
 assert.equal(geometry.labels,"abcdefgh");
 assert(geometry.img.every(([done,natural,render])=>done&&natural===280&&render>0));
 assert(geometry.hit.filter(q=>q.visible).every(q=>q.hit===q.pos),JSON.stringify(geometry.hit.filter(q=>q.visible&&q.hit!==q.pos)));
 assert(Math.abs(geometry.boardHeight/geometry.boardWidth-Math.cos(Math.PI/6)*.965)<.005);
 if(process.env.TK_SCREENSHOTS==="1"&&[1440,390].includes(width))await page.screenshot({path:path.join(out,`desktop-${width}.png`),fullPage:true,timeout:120000});
 await page.locator('[data-square="e2"]').click();
 assert.equal(await page.locator(".target").count(),2);
 await page.locator('[data-square="e4"]').click();
 assert((await page.locator("#selection").textContent()).includes("e2e4"));
 await page.locator("#flipQuick").click();
 assert.equal(await page.locator("#fileLabels").textContent(),"hgfedcba");
 await page.locator("#tilt").selectOption("40");
 assert.equal(await page.locator(".projected-piece").count(),32);
 assert((await page.locator(".projected-piece").first().getAttribute("src")).includes("tilt40"));
 await page.locator("#theme").click();
 if(process.env.TK_SCREENSHOTS==="1"&&width===1440)await page.screenshot({path:path.join(out,`light-${width}-tilt40.png`),fullPage:true,timeout:120000});
 console.log("PASS size",width,height,"board",Math.round(geometry.boardWidth),Math.round(geometry.boardHeight),"visible hit centers",geometry.hit.filter(q=>q.visible).length);
 if(width===1440){
  for(const b of ["wood","marble","slate"])for(const p of ["boxwood","porcelain","metal","stone"]){
    await page.locator(`#boards [data-value="${b}"]`).click();
    await page.locator(`#pieces [data-value="${p}"]`).click();
    assert.equal(await page.locator("#boardWrap").getAttribute("data-board"),b);
    assert.equal(await page.locator("#boardWrap").getAttribute("data-piece"),p);
    await page.waitForFunction(()=>[...document.querySelectorAll(".projected-piece")].every(i=>i.complete&&i.naturalWidth===280));

  }
  console.log("PASS all 12 material combinations")
 }
}
await page.setViewportSize({width:1440,height:1050});await page.emulateMedia({reducedMotion:"no-preference"});
await page.goto(root,{waitUntil:"load"});
await page.locator('[data-square="e2"]').click();
await page.locator('[data-square="e4"]').click();
assert.equal(await page.locator(".projected-piece.flight").count(),1);
assert.equal(await page.locator(".projected-shadow.flight-shadow").count(),1);
await page.waitForFunction(()=>!document.querySelector(".projected-piece.flight"));
assert.equal(await page.locator(".projected-piece").count(),32);
assert((await page.locator("#selection").textContent()).includes("e2e4"));
assert.equal(await page.locator('.projected-piece[data-pos="e4"]').count(),0);
console.log("PASS motion preview with real Web Animations, fixture unchanged");
await browser.close();
assert.equal(errors.length,0,errors.join("\n"));
console.log("PASS no uncaught page error");
