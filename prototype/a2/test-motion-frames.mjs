// Real Chromium evidence of isolated samples at deterministic WAAPI phase times.
import assert from "node:assert/strict";
import {createRequire} from "node:module";import {pathToFileURL} from "node:url";import fs from "node:fs/promises";import path from "node:path";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);const out=process.env.TK_MOTION_EVIDENCE||"evidence-v13";await fs.mkdir(out,{recursive:true});
try {
 const p=await browser.newPage({viewport:{width:1280,height:900},reducedMotion:"no-preference"});await p.goto(pathToFileURL(process.cwd()+"/index.html").href,{waitUntil:"load"});
 const center=async(s)=>p.evaluate(s=>{const el=document.querySelector('[data-square="'+s+'"]'),r=el.getBoundingClientRect();return{x:r.left+r.width*parseFloat(el.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(el.style.getPropertyValue("--center-y"))/100}},s);
 const hit=async(s)=>{const q=await center(s);await p.mouse.click(q.x,q.y)};
 const clip=async(name)=>{const r=await p.locator("#boardWrap").boundingBox();await p.screenshot({path:path.join(out,name),clip:{x:Math.max(0,Math.floor(r.x-3)),y:Math.max(0,Math.floor(r.y-25)),width:Math.ceil(r.width+6),height:Math.ceil(r.height+30)},timeout:120000})};
 await p.locator("#scene").selectOption("capture");await clip("capture-frame-1-original.png");
 // Suspend exactly at the half-flight instant. No synthetic screenshot
 // composition: this is the actual CSS/Web Animations output.
 await hit("c3");await hit("d5");
 const mid=await p.evaluate(()=>{
  const b=document.querySelector("#board"),body=b.querySelector(".flight"),shadow=b.querySelector(".flight-shadow"),a=body.getAnimations()[0],t=a.effect.getTiming().duration*.48;
  for(const x of b.getAnimations({subtree:true})){x.pause();x.currentTime=t}
  const br=b.getBoundingClientRect(),r=body.getBoundingClientRect(),ground=br.top+parseFloat(getComputedStyle(body).top),lift=ground-(r.top+r.height*.8074648);
  return {lift,shadow:parseFloat(getComputedStyle(shadow).opacity),target:parseFloat(getComputedStyle(b.querySelector(".captured-flight")).opacity),duration:a.effect.getTiming().duration}
 });
 assert(mid.lift>4,JSON.stringify(mid));assert(mid.shadow<.75&&mid.target>.95,JSON.stringify(mid));console.log("PASS actual mid-flight lift",mid.lift.toFixed(2),"px; shadow",mid.shadow.toFixed(2),"; target remains visible");
 await clip("capture-frame-2-midflight.png");
 // At impact target fades, while main body finishes its landing.
 await p.evaluate(()=>{const b=document.querySelector("#board"),body=b.querySelector(".flight"),t=body.getAnimations()[0].effect.getTiming().duration*.83;for(const a of b.getAnimations({subtree:true}))a.currentTime=t});
 const impact=await p.locator(".captured-flight").evaluate(n=>parseFloat(getComputedStyle(n).opacity));assert(impact<.95&&impact>0,impact);console.log("PASS actual impact fade opacity",impact.toFixed(2));
 await clip("capture-frame-3-impact.png");
 await p.evaluate(()=>{for(const a of document.getElementById("board").getAnimations({subtree:true}))if(a.playState==="paused")a.play()});
 await p.waitForFunction(()=>document.getElementById("board").dataset.motionPhase==="settled");
 await p.evaluate(()=>{for(const a of document.getElementById("board").getAnimations({subtree:true}))a.pause()});
 await clip("capture-frame-4-landed.png");
 // Cancel the paused motion with normal scene navigation.
 await p.locator("#scene").selectOption("castle");assert.equal(await p.locator(".flight").count(),0);
 await hit("e1");await hit("g1");
 const two=await p.evaluate(()=>{const b=document.querySelector("#board"),flights=[...b.querySelectorAll(".flight")];const t=flights[0].getAnimations()[0].effect.getTiming().duration*.52;for(const a of b.getAnimations({subtree:true})){a.pause();a.currentTime=t}return flights.map(n=>({kind:n.dataset.motionKind,delay:n.getAnimations()[0].effect.getTiming().delay,transform:getComputedStyle(n).transform}))});assert.equal(two.length,2);assert.equal(two[0].delay,0);assert(two[1].delay>0);console.log("PASS castle staged flight king then rook",JSON.stringify(two));
 await clip("castle-frame-midflight.png");
 await p.evaluate(()=>{for(const a of document.getElementById("board").getAnimations({subtree:true}))if(a.playState==="paused")a.play()});
 await p.waitForFunction(()=>!document.getElementById("board").dataset.motionPhase);
}finally{await browser.close()}
