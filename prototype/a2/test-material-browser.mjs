import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import fs from "node:fs/promises";
import path from "node:path";
const require=createRequire(import.meta.url);
const {chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};
if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args};}
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width:1280,height:1000},reducedMotion:"reduce"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 // Verify every static local map can be decoded.
 const assets=await page.evaluate(async()=>Promise.all(["artisan","wood","marble","slate"].flatMap(b=>["light","dark","frame"].map(t=>new Promise(resolve=>{const im=new Image;im.onload=()=>resolve({b,t,w:im.naturalWidth,h:im.naturalHeight});im.onerror=()=>resolve({b,t,w:0,h:0});im.src="assets/materials/"+b+"-"+t+".jpg"})))));
 assert.equal(assets.length,12);assert(assets.every(a=>a.w===768&&a.h===768),JSON.stringify(assets));
 const spriteAssets=await page.evaluate(async()=>{
  const paths=[];
  for(const tilt of [30,40])for(const mat of ["artisan","boxwood","porcelain","metal","stone"])for(const side of ["white","black"])for(const k of "KQRBNP")paths.push((mat==="artisan"?"artisan/":"")+"sprites/tilt"+tilt+"/"+mat+"-"+side+"-"+k+".webp");
  for(const side of ["white","black"])for(const k of "KQRBNP")paths.push("artisan/sprites/mobile40/artisan-"+side+"-"+k+".webp");
  return Promise.all(paths.map(async src=>{const img=new Image();img.src=src;try{await img.decode();return {src,w:img.naturalWidth,h:img.naturalHeight}}catch(e){return {src,error:String(e)}}}));
 });
 assert.equal(spriteAssets.length,132);assert(spriteAssets.every(a=>a.w===280&&a.h===406),JSON.stringify(spriteAssets.filter(a=>a.w!==280||a.h!==406)));
 console.log("PASS all 132 local lossless WebP assets decoded at both angles");

 await fs.mkdir("material-browser-evidence",{recursive:true});
 for(const board of ["artisan","wood","marble","slate"])for(const material of ["artisan","boxwood","porcelain","metal","stone"]){
  await page.evaluate(({board,material})=>{document.querySelector('#boards [data-value="'+board+'"]').click();document.querySelector('#pieces [data-value="'+material+'"]').click()},{board,material});
  await page.waitForFunction(()=>[...document.querySelectorAll(".projected-piece")].every(i=>i.complete&&i.naturalWidth===280));
  const data=await page.evaluate(()=>{const b=document.querySelector("#boardWrap"),sq=[...document.querySelectorAll(".square")],p=[...document.querySelectorAll(".projected-piece")];return {board:b.dataset.board,piece:b.dataset.piece,count:sq.length,pieces:p.length,light:getComputedStyle(sq.find(x=>!x.classList.contains("dark"))).backgroundImage,dark:getComputedStyle(sq.find(x=>x.classList.contains("dark"))).backgroundImage,size:getComputedStyle(sq[0]).backgroundSize,src:p[0].src,clip:b.getBoundingClientRect().toJSON()}});
  assert.equal(data.board,board);assert.equal(data.piece,material);assert.equal(data.count,64);assert.equal(data.pieces,32);assert(data.light.includes(board+"-light.jpg")&&data.dark.includes(board+"-dark.jpg")&&data.size.includes("800%"));assert(data.src.includes(material+"-")&&data.src.endsWith(".webp"));
  console.log("PASS",board,material);
  if(process.argv.includes("--screenshot")){
   const c=data.clip;
   await page.screenshot({path:"material-browser-evidence/"+board+"-"+material+".png",clip:{x:Math.max(0,Math.floor(c.x-2)),y:Math.max(0,Math.floor(c.y-23)),width:Math.ceil(c.width+4),height:Math.ceil(c.height+27)},timeout:120000});
  }
 }
 // Explicit high-contrast contour is optional; no changes to anchors or masks.
 await page.evaluate(()=>{document.querySelector('#boards [data-value="slate"]').click();document.querySelector('#pieces [data-value="stone"]').click()});
 const pre=await page.locator('.projected-piece[data-pos="e8"]').evaluate(e=>({left:e.style.left,top:e.style.top,filter:getComputedStyle(e).filter}));
 assert.equal(pre.filter,"none");
 await page.locator("#pieceContrast").click();
 const contrast=await page.evaluate(()=>{const p=document.querySelector('.projected-piece[data-pos="e8"]'),w=document.querySelector('.projected-piece[data-pos="e1"]');return {state:document.querySelector("#pieceContrast").getAttribute("aria-pressed"),left:p.style.left,top:p.style.top,black:getComputedStyle(p).filter,white:getComputedStyle(w).filter}});
 assert.equal(contrast.state,"true");assert.equal(contrast.left,pre.left);assert.equal(contrast.top,pre.top);assert(contrast.black.includes("drop-shadow")&&contrast.white.includes("drop-shadow"));
 if(process.argv.includes("--screenshot")){const c=await page.locator("#boardWrap").boundingBox();await page.screenshot({path:"material-browser-evidence/slate-stone-contrast.png",clip:{x:Math.max(0,Math.floor(c.x-2)),y:Math.max(0,Math.floor(c.y-23)),width:Math.ceil(c.width+4),height:Math.ceil(c.height+27)},timeout:120000});}
 await page.locator("#pieceContrast").click();
 assert.equal(await page.locator('.projected-piece[data-pos="e8"]').evaluate(e=>getComputedStyle(e).filter),"none");
 const pref=await browser.newPage({viewport:{width:1000,height:900},contrast:"more"});
 await pref.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 assert.equal(await pref.locator("#pieceContrast").getAttribute("aria-pressed"),"true");await pref.close();
 console.log("PASS contrast default off, toggle, system preference, unchanged anchors");
 assert.equal(errors.length,0,errors.join("\n"));
 console.log("PASS 12 real atlases + 20 combinations");
}finally{await browser.close();}
