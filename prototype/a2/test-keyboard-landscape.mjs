import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const{default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch),out=process.env.TK_BROWSER_EVIDENCE||"evidence-v15";
await fs.mkdir(out,{recursive:true});
try {
 const page=await browser.newPage({viewport:{width:960,height:540},reducedMotion:"reduce"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const sq=s=>page.locator('.square[data-square="'+s+'"]'),focus=()=>page.evaluate(()=>document.activeElement.dataset.square);
 await page.evaluate(()=>window.__nodes=[...document.querySelectorAll(".square,.projected-piece[data-pos],.projected-shadow[data-pos],.piece-hit")]);
 await sq("e2").focus();await page.keyboard.press("Enter");assert.equal(await page.locator(".target").count(),2);
 for(const [key,target] of [["Home","a2"],["End","h2"],["Control+Home","a8"],["Control+End","h1"]]){
  await page.keyboard.press(key);assert.equal(await focus(),target);assert.equal(await page.locator('.square[aria-selected="true"]').getAttribute("data-square"),"e2");assert.equal(await page.locator(".target").count(),2);
 }
 assert(await page.evaluate(()=>window.__nodes.every(n=>n.isConnected)));
 await page.keyboard.press("Escape");assert.equal(await page.locator(".target").count(),0);
 await page.locator("#flipQuick").click();await sq("e2").focus();
 for(const [key,target] of [["Home","h2"],["End","a2"],["Control+Home","h1"],["Control+End","a8"]]){
  await page.keyboard.press(key);assert.equal(await focus(),target);
 }
 await page.locator("#flipQuick").click();
 const ax=await page.locator("#board").ariaSnapshot();assert(ax.includes('grid "Bàn cờ mẫu"'));
 const cdp=await page.context().newCDPSession(page);
 const verifyGuide=async()=>{const {nodes}=await cdp.send("Accessibility.getFullAXTree");const grid=nodes.find(n=>n.role.value==="grid"&&!n.ignored);assert(grid.description?.value?.includes("Ctrl+Home/End"),"keyboard guide in actual AX grid even when panel closed");};
 await verifyGuide();

 assert.equal(await page.locator("#board").getAttribute("aria-describedby"),"boardKeys");
 console.log("PASS Home/End/Ctrl+Home/End in both orientations, selection/targets retained, Escape, original nodes unchanged");
 const verifyLayout=async(w,h,minWidth)=>{
  await page.setViewportSize({width:w,height:h});
  await page.waitForTimeout(100);
  const data=await page.evaluate(()=>{
   const rect=s=>document.querySelector(s).getBoundingClientRect().toJSON();
   return {board:rect("#board"),wrap:rect("#boardWrap"),top:rect("#topPlayer"),bottom:rect("#bottomPlayer"),action:rect(".stage-actions"),width:innerWidth,height:innerHeight,scroll:document.documentElement.scrollWidth,settingsHidden:getComputedStyle(document.querySelector("#materialsPanel")).display==="none"};
  });
  assert(data.board.width>=minWidth,JSON.stringify(data));assert(data.scroll<=w+1);assert(data.wrap.bottom<=h+2,JSON.stringify(data));assert(data.top.bottom<=h+2&&data.bottom.bottom<=h+2&&data.action.bottom<=h+2,JSON.stringify(data));assert(data.settingsHidden);
  console.log("PASS landscape",w,h,"board",Math.round(data.board.width),Math.round(data.board.height),"board bottom",Math.round(data.wrap.bottom),"clocks and actions fit");
 };
 await verifyLayout(960,540,400);await page.screenshot({path:path.join(out,"landscape-960.png"),fullPage:true});
 await verifyLayout(768,600,350);await page.screenshot({path:path.join(out,"landscape-768.png"),fullPage:true});
 await verifyLayout(1280,600,450);
 await page.locator("#materialsJump").click();assert.equal(await page.locator("#materialsJump").getAttribute("aria-expanded"),"true");assert(await page.locator("#materialsPanel").isVisible());assert.equal(await page.locator("#closeMaterials").evaluate(x=>x===document.activeElement),true);
 await page.locator("#closeMaterials").click();assert.equal(await page.locator("#materialsJump").evaluate(x=>x===document.activeElement),true);assert(!await page.locator("#materialsPanel").isVisible());
 await page.locator("#gamePanelToggle").click();assert(await page.locator("#gamePanel").isVisible());await page.locator("#closeGamePanel").click();assert(!await page.locator("#gamePanel").isVisible());
 await page.setViewportSize({width:1280,height:720});await page.waitForTimeout(80);assert(await page.locator("#materialsPanel").isVisible());assert(await page.locator("#gamePanel").isVisible());assert.equal(await page.locator("#materialsJump").getAttribute("aria-expanded"),null);
 await page.setViewportSize({width:390,height:844});await page.waitForTimeout(80);assert(!await page.locator("#materialsPanel").isVisible());assert(!await page.locator("#gamePanel").isVisible());await verifyGuide();
 await page.locator("#language").click();assert.match(await page.locator("#boardKeys").textContent(),/Ctrl\+Home\/End/);assert.equal(await page.locator("#board").getAttribute("aria-label"),"Sample chessboard");
 console.log("PASS landscape disclosures, close/focus, breakpoint transitions desktop/mobile, bilingual guide");assert.equal(errors.length,0);
}finally{await browser.close()}
