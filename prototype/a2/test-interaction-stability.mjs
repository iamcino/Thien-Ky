import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const{default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch),out=process.env.TK_BROWSER_EVIDENCE||"evidence-v14";
await fs.mkdir(out,{recursive:true});
try{
 const page=await browser.newPage({viewport:{width:1280,height:720},reducedMotion:"no-preference"});
 const errors=[];page.on("pageerror",e=>errors.push(String(e)));
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const sq=s=>page.locator('.square[data-square="'+s+'"]');
 const assertCurrent=async(selected,active,targets)=>{
  const info=await page.evaluate(()=>({sel:[...document.querySelectorAll('.square[aria-selected="true"]')].map(e=>e.dataset.square),tab:[...document.querySelectorAll('.square[tabindex="0"]')].map(e=>e.dataset.square),focus:document.activeElement.dataset.square,targets:[...document.querySelectorAll('.target')].map(e=>[e.dataset.square,e.getAttribute('aria-label')]),selectedNodes:[...document.querySelectorAll('.projected-piece.selected,.projected-shadow.selected,.piece-hit.selected')].map(e=>e.dataset.pos)}));
  assert.deepEqual(info.sel,selected?[selected]:[]);assert.deepEqual(info.tab,[active]);assert.equal(info.focus,active);assert.deepEqual(info.targets.map(x=>x[0]).sort(),targets.sort());assert(info.targets.every(x=>x[1].includes("Nước mẫu")));assert.deepEqual(info.selectedNodes,selected?[selected,selected,selected]:[]);
 };
 await page.evaluate(()=>window.__original=[...document.querySelectorAll(".square,.projected-piece[data-pos],.projected-shadow[data-pos],.piece-hit")]);
 await sq("e2").focus();await page.keyboard.press("Enter");await assertCurrent("e2","e2",["e3","e4"]);
 await page.keyboard.press("ArrowUp");await assertCurrent("e2","e3",["e3","e4"]);
 await page.keyboard.press("Enter");await page.waitForFunction(()=>document.querySelector('.flight'));
 await assertCurrent(null,"e3",[]);
 await page.keyboard.press("ArrowDown");await page.keyboard.press("Enter");await assertCurrent("e2","e2",["e3","e4"]);
 assert.equal(await page.locator('.flight,.flight-shadow').count(),0);
 await page.keyboard.press("Escape");await assertCurrent(null,"e2",[]);
 assert.equal(await page.evaluate(()=>window.__original.every(n=>n.isConnected)),true);
 assert.equal(await page.locator('.board [style*="visibility: hidden"]').count(),0);
 console.log("PASS real arrow/Enter/Escape; correct ARIA labels, focus, lift; rapid flight cancellation retains all original nodes");
 await page.emulateMedia({forcedColors:"active",reducedMotion:"reduce"});
 await sq("e2").focus();await page.keyboard.press("Enter");await page.keyboard.press("ArrowUp");await assertCurrent("e2","e3",["e3","e4"]);
 const colors=await page.evaluate(()=>{
   const a=document.querySelector('.square[data-square="e2"]'),b=document.querySelector('.square[data-square="e3"]'),c=document.querySelector('.square[data-square="e4"]');
   return {forced:matchMedia("(forced-colors: active)").matches,selectedOutline:getComputedStyle(a).outlineStyle,focusOutline:getComputedStyle(b).outlineStyle,focusWidth:getComputedStyle(b).outlineWidth,targetBorder:getComputedStyle(c,"::after").borderTopWidth,targetBg:getComputedStyle(c,"::after").backgroundColor,boardImage:getComputedStyle(a).backgroundImage};
 });
 assert(colors.forced);assert.equal(colors.selectedOutline,"dashed");assert.equal(colors.focusOutline,"solid");assert.equal(colors.focusWidth,"3px");assert.equal(colors.targetBorder,"3px");assert.notEqual(colors.targetBg,"rgba(0, 0, 0, 0)");assert.notEqual(colors.boardImage,"none");
 await page.screenshot({path:path.join(out,"forced-colors-1280.png"),fullPage:true}); console.log("PASS forced-colors computed indicators and texture; screenshot",colors);
 await page.keyboard.press("Escape");
 await page.locator("#scene").selectOption("promotion");
 await sq("a7").focus();await page.keyboard.press("Enter");await page.keyboard.press("ArrowUp");await page.keyboard.press("Enter");assert(await page.locator("#promotion").isVisible());
 await page.keyboard.press("Escape");assert(!await page.locator("#promotion").isVisible());await assertCurrent("a7","a8",["a8"]);
 await page.keyboard.press("Enter");await page.locator("#promotionChoices button").last().click();
 assert((await page.locator("#selection").textContent()).includes("a7a8n"));await assertCurrent(null,"a8",[]);
 assert.equal(await page.locator(".flight").count(),0);
 console.log("PASS promotion keyboard cancel restores target focus; reduced-motion underpromotion; no overlay");
 assert.equal(errors.length,0,errors.join("\n"));
}finally{await browser.close()}
