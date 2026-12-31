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
 for(const lang of ["vi","en"]){
 const page=await browser.newPage({viewport:{width:256,height:540},reducedMotion:"reduce"});
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 if(lang==="en")await page.locator("#language").click();
 await page.locator(".top-actions a").click();await page.locator("#menu").waitFor({state:"visible"});
 await page.locator('.menu-card[data-kind="machine"]').click();
 await page.locator('label.sovereign-level').click();
 await page.keyboard.press("Tab");assert.equal(await page.evaluate(()=>document.activeElement.id),"clock");
 await page.keyboard.press("ArrowDown");await page.keyboard.press("Enter");
 // Focus entry or scrolling must expose the control above action row.
 await page.locator("#clock").scrollIntoViewIfNeeded();
 const rect=await page.evaluate(()=>{let c=document.getElementById("clock").getBoundingClientRect(),b=document.querySelector(".setup-actions").getBoundingClientRect();return {clockBottom:c.bottom,actionsTop:b.top,value:document.getElementById("clock").value,hit:document.elementFromPoint(c.left+c.width/2,c.top+c.height/2)?.id}});
 assert.equal(rect.value,"10 + 0");assert.equal(rect.hit,"clock");assert(rect.clockBottom<=rect.actionsTop+1,JSON.stringify(rect));
 await page.screenshot({path:path.join(out,`narrow-clock-${lang}.png`),fullPage:true});await page.locator('#setupForm button[type="submit"]').click();
 assert.equal(await page.locator("#bottomTime").textContent(),"10:00");assert((await page.locator("#matchMode").textContent()).includes(lang==="vi"?"Thiên Vương":"Sovereign"));
 console.log("PASS 256x540",lang,"Sovereign, Tab/clock selection, clock visible above action row, preview fixture");await page.close()
 }
}finally{await browser.close()}
