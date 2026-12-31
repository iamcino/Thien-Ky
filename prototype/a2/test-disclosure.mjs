import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import fs from "node:fs/promises";
import path from "node:path";
const require=createRequire(import.meta.url);
const {chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};
if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args};}
const width=Number(process.argv[2]||390),height=Number(process.argv[3]||844);
const mobile=width<=640;
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width,height},hasTouch:mobile,isMobile:mobile,reducedMotion:"reduce"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const layout=await page.evaluate(()=>({scroll:document.documentElement.scrollWidth,width:innerWidth,board:document.querySelector("#board").getBoundingClientRect().toJSON(),clock:document.querySelector("#bottomPlayer").getBoundingClientRect().toJSON(),controls:[...document.querySelectorAll(".stage-actions button")].filter(e=>getComputedStyle(e).display!=="none").map(e=>({id:e.id,w:e.getBoundingClientRect().width,h:e.getBoundingClientRect().height})),menu:document.querySelector(".top-actions>a").getBoundingClientRect().toJSON()}));
 assert(layout.scroll<=width+1,JSON.stringify(layout));
 assert(layout.controls.every(c=>c.w>=44&&c.h>=44),JSON.stringify(layout.controls));
 assert(layout.menu.width>=44&&layout.menu.height>=44,JSON.stringify(layout.menu));
 assert.equal(await page.locator(".square").count(),64);assert.equal(await page.locator(".projected-piece").count(),32);
 assert.equal(await page.locator(".real-board-swatch .tile-chip").count(),6);
 assert.equal(await page.locator(".real-piece-swatch img").count(),8);
 if(mobile){assert.equal(await page.locator("#materialsPanel").isVisible(),false);assert.equal(await page.locator("#gamePanel").isVisible(),false)}
 else{assert(await page.locator("#materialsPanel").isVisible());assert(await page.locator("#gamePanel").isVisible())}
 console.log("PASS initial layout",width,height,"board top",Math.round(layout.board.top),"bottom clock",Math.round(layout.clock.bottom));
 const tap=async selector=>{const pt=await page.evaluate(selector=>{const e=document.querySelector(selector);e.scrollIntoView({block:"center"});const r=e.getBoundingClientRect();return{x:r.left+r.width/2,y:r.top+r.height/2}},selector);if(mobile)await page.touchscreen.tap(pt.x,pt.y);else await page.mouse.click(pt.x,pt.y)};
 if(mobile){
  await tap("#materialsJump");assert(await page.locator("#materialsPanel").isVisible());assert.equal(await page.locator("#materialsJump").getAttribute("aria-expanded"),"true");
  await tap('#boards [data-value="marble"]');await tap('#pieces [data-value="metal"]');
  assert.equal(await page.locator("#boardWrap").getAttribute("data-board"),"marble");assert.equal(await page.locator("#boardWrap").getAttribute("data-piece"),"metal");
  await tap("#closeMaterials");assert.equal(await page.locator("#materialsPanel").isVisible(),false);assert.equal(await page.locator("#materialsJump").getAttribute("aria-expanded"),"false");assert.equal(await page.evaluate(()=>document.activeElement.id),"materialsJump");
  await tap("#gamePanelToggle");assert(await page.locator("#gamePanel").isVisible());assert.equal(await page.locator("#materialsPanel").isVisible(),false);
  await tap("#resultDemoMobile");assert(await page.locator("#resultDialog").isVisible());await tap("#closeResult");
  await tap("#closeGamePanel");assert.equal(await page.locator("#gamePanel").isVisible(),false);
  console.log("PASS mobile disclosure, material selection, result dialog, focus restoration");
 }
 await page.evaluate(()=>{window.scrollTo(0,0);});
 if(process.argv.includes("--screenshot"))await page.screenshot({path:`browser-v8-${width}.png`,fullPage:true,timeout:120000});
 assert.equal(errors.length,0,errors.join("\n"));
}finally{await browser.close();}
