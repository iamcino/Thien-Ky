import assert from "node:assert/strict";import {createRequire} from "node:module";import {pathToFileURL} from "node:url";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);
try {
 for(const [width,height] of [[1280,720],[844,768]]){
  const page=await browser.newPage({viewport:{width,height},reducedMotion:"reduce"});await page.goto(pathToFileURL(process.cwd()+"/index.html").href,{waitUntil:"load"});
  const before=await page.evaluate(()=>({board:document.querySelector("#board").getBoundingClientRect().top,scrollY,side:document.querySelector("#materialsPanel").scrollHeight,client:document.querySelector("#materialsPanel").clientHeight}));assert(before.side>before.client);
  await page.locator("#resetAppearance").click();
  const after=await page.evaluate(()=>({board:document.querySelector("#board").getBoundingClientRect().top,scrollY,panel:document.querySelector("#materialsPanel").scrollTop,focus:document.activeElement.id}));
  assert(after.panel>0,JSON.stringify(after));assert(Math.abs(after.board-before.board)<1.1&&Math.abs(after.scrollY-before.scrollY)<1.1,JSON.stringify({before,after}));assert.equal(after.focus,"resetAppearance");
  console.log("PASS",width,height,"independent settings scroll",Math.round(after.panel),"board top unchanged");await page.close();
 }
}finally{await browser.close()}
