import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import fs from "node:fs/promises";
import path from "node:path";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);const url=pathToFileURL(path.join(process.cwd(),"index.html")).href;
const out=process.env.TK_MOTION_EVIDENCE||"evidence-v13";await fs.mkdir(out,{recursive:true});
const pos=async(page,s)=>page.evaluate(s=>{const e=document.querySelector('.square[data-square="'+s+'"]'),r=e.getBoundingClientRect();return{x:r.left+r.width*parseFloat(e.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(e.style.getPropertyValue("--center-y"))/100}},s);
async function hit(page,s,touch=false){const p=await pos(page,s);if(touch)await page.touchscreen.tap(p.x,p.y);else await page.mouse.click(p.x,p.y)}
async function view(page){
 return page.evaluate(()=>({pieces:[...document.querySelectorAll(".projected-piece[data-pos]")].map(x=>[x.dataset.pos,x.src]).sort(),clocks:[document.querySelector("#topTime").textContent,document.querySelector("#bottomTime").textContent],history:document.querySelector("#gamePanel .section-header .badge").textContent,capture:[...document.querySelectorAll(".captured")].map(x=>x.textContent),squares:document.querySelectorAll(".square").length}))
}
async function clean(page){await page.waitForFunction(()=>!document.querySelector("#board").dataset.motionPhase);const v=await page.evaluate(()=>({overlays:document.querySelectorAll(".flight,.flight-shadow,.captured-flight,.captured-shadow").length,hidden:[...document.querySelectorAll(".projected-piece[data-pos],.projected-shadow[data-pos],.piece-hit[data-pos]")].filter(n=>n.style.visibility==="hidden"||n.style.pointerEvents==="none").length}));assert.equal(v.overlays,0);assert.equal(v.hidden,0)}
async function hold(page,expected,filename,captured=null){
 await page.waitForFunction(()=>document.querySelector("#board").dataset.motionPhase==="settled",{},{timeout:10000});
 await page.evaluate(()=>{for(const a of document.getElementById("board").getAnimations({subtree:true}))a.pause()});
 const actual=await page.evaluate(()=>[...document.querySelectorAll(".projected-piece.flight")].filter(n=>parseFloat(getComputedStyle(n).opacity)>.98).map(n=>{
  const r=n.getBoundingClientRect(),tile=document.querySelector('.square[data-square="'+n.dataset.motionTo+'"]'),b=tile.getBoundingClientRect();
  const x=b.left+b.width*parseFloat(tile.style.getPropertyValue("--center-x"))/100,y=b.top+b.height*parseFloat(tile.style.getPropertyValue("--center-y"))/100;
  return {from:n.dataset.motionFrom,to:n.dataset.motionTo,kind:n.dataset.motionKind,dx:Math.abs(r.left+r.width/2-x),dy:Math.abs(r.top+r.height*.8074648-y),src:n.src,decoded:n.complete&&n.naturalWidth===280}
 }));
 assert.deepEqual(actual.map(x=>[x.from,x.to,x.kind]),expected,JSON.stringify(actual));
 assert(actual.every(x=>x.decoded&&x.dx<1.1&&x.dy<1.1),JSON.stringify(actual));
 if(captured)assert(await page.locator('.captured-flight[data-motion-from="'+captured+'"]').evaluate(x=>parseFloat(getComputedStyle(x).opacity)<.01));
 if(filename&&process.argv.includes("--screenshot")){
  const r=await page.locator("#boardWrap").boundingBox();
  await page.screenshot({path:path.join(out,filename),clip:{x:Math.max(0,Math.floor(r.x-3)),y:Math.max(0,Math.floor(r.y-25)),width:Math.ceil(r.width+6),height:Math.ceil(r.height+30)},timeout:120000});
 }
 await page.evaluate(()=>{for(const a of document.getElementById("board").getAnimations({subtree:true}))if(a.playState==="paused")a.play()});
 console.log("PASS held",JSON.stringify(actual.map(x=>({from:x.from,to:x.to,kind:x.kind,dx:x.dx.toFixed(2),dy:x.dy.toFixed(2)}))));
 await clean(page);
}
try{
 const p=await browser.newPage({viewport:{width:1440,height:1050},reducedMotion:"no-preference"});const errors=[];p.on("pageerror",e=>errors.push(String(e)));await p.goto(url,{waitUntil:"load"});
 for(const [scene,from,to,expected,captured,filename] of [
  ["capture","c3","d5",[["c3","d5","N"]],"d5","capture-settled.png"],
  ["castle","e1","g1",[["e1","g1","K"],["h1","f1","R"]],null,"castle-kingside-settled.png"],
  ["castle","e1","c1",[["e1","c1","K"],["a1","d1","R"]],null,"castle-queenside-settled.png"],
  ["enpassant","e5","d6",[["e5","d6","P"]],"d5","en-passant-settled.png"]
 ]){
  await p.locator("#scene").selectOption(scene);const base=await view(p);
  await hit(p,from);await hit(p,to);assert((await p.locator("#selection").textContent()).includes(from+to));
  assert.deepEqual(await view(p),base);
  await hold(p,expected,filename,captured);assert.deepEqual(await view(p),base);
 }
 for(const [mat,kind,suffix] of [["porcelain","Q","q"],["metal","R","r"],["stone","B","b"],["boxwood","N","n"]]){
  await p.locator('#pieces [data-value="'+mat+'"]').click();await p.locator("#scene").selectOption("promotion");const base=await view(p);
  await hit(p,"a7");await hit(p,"a8");await p.locator('#promotionChoices button').nth("QRBN".indexOf(kind)).click();
  assert((await p.locator("#selection").textContent()).includes("a7a8"+suffix));
  await hold(p,[["a7","a8",kind]],"promotion-"+kind+".png");assert.deepEqual(await view(p),base);
 }
 // Real 40-degree reversed-board castling.
 await p.locator("#tilt").selectOption("40");await p.locator("#flipQuick").click();await p.locator("#scene").selectOption("castle");
 let base=await view(p);await hit(p,"e1");await hit(p,"g1");await hold(p,[["e1","g1","K"],["h1","f1","R"]],"castle-40-flipped.png");assert.deepEqual(await view(p),base);
 // Cancel in mid-flight, while UI rerenders or theme changes.
 for(const [name,action] of [["theme",()=>p.locator("#theme").click()],["flip",()=>p.locator("#flipQuick").click()],["material",()=>p.locator('#pieces [data-value="metal"]').click()],["angle",()=>p.locator("#tilt").selectOption("30")],["escape",()=>p.keyboard.press("Escape")],["menu",()=>p.locator(".top-actions a").click()]]){
  await p.locator("#scene").selectOption("castle");await hit(p,"e1");await hit(p,"c1");
  assert(await p.locator("#board").getAttribute("data-motion-phase"));
  await action();await clean(p);if(name==="menu"){await p.locator('.menu-card[data-kind="quick"]').click();await p.locator("#match").waitFor({state:"visible"})}
  console.log("PASS canceled",name);
 }
 // Material-specific duration and actual HTML drag motion (not just reduced motion).
 await p.locator("#scene").selectOption("opening");
 const duration=async mat=>{await p.locator('#pieces [data-value="'+mat+'"]').click();await hit(p,"e2");await hit(p,"e4");const d=await p.locator(".flight").evaluate(n=>n.getAnimations()[0].effect.getTiming().duration);await clean(p);return d};
 const wood=await duration("boxwood"),stone=await duration("stone");assert(stone>wood+80,[wood,stone]);console.log("PASS material timings",Math.round(wood),Math.round(stone));
 const a=await pos(p,"e2"),z=await pos(p,"e4");await p.mouse.move(a.x,a.y);await p.mouse.down();await p.mouse.move(a.x,a.y-12,{steps:2});await p.mouse.move(z.x,z.y,{steps:10});await p.mouse.move(z.x+1,z.y);await p.mouse.up();
 assert((await p.locator("#selection").textContent()).includes("e2e4"));assert(await p.locator("#board").getAttribute("data-motion-phase"));await clean(p);console.log("PASS actual drag preserves flight after dragend");
 await hit(p,"e2");await hit(p,"e3");assert(await p.locator("#board").getAttribute("data-motion-phase"));await p.emulateMedia({reducedMotion:"reduce"});await clean(p);console.log("PASS media reduced-motion change cancels active flight");
 assert.equal(errors.length,0,errors.join("\n"));await p.close();
 const mobile=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,reducedMotion:"reduce"});await mobile.goto(url,{waitUntil:"load"});
 await mobile.locator("#materialsJump").click();await mobile.locator("#scene").selectOption("castle");await mobile.locator("#closeMaterials").click();
 const mbase=await view(mobile);await hit(mobile,"e1",true);await hit(mobile,"g1",true);assert((await mobile.locator("#selection").textContent()).includes("e1g1"));assert.equal(await mobile.locator(".flight").count(),0);assert.deepEqual(await view(mobile),mbase);
 console.log("PASS 390 touch casting fixture, reduced-motion command only; state unchanged");await mobile.close();
}finally{await browser.close()}
