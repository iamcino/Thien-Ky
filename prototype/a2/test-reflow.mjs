import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import fs from "node:fs/promises";
import path from "node:path";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const{default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch),out=process.env.TK_BROWSER_EVIDENCE||"evidence-v15";
await fs.mkdir(out,{recursive:true});let failures=[];
try{
 for(const [width,height] of [[256,540],[320,640],[360,640],[640,720],[768,600],[960,540],[1920,1080]]){
  const page=await browser.newPage({viewport:{width,height},reducedMotion:"reduce"});
  await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
  for(const lang of ["vi","en"]){
   if(lang==="en")await page.locator("#language").click();
   const measure=async(name)=>{
    const data=await page.evaluate(()=>{
     const vw=innerWidth,root=document.documentElement,clip=document.querySelector(".board")?.getBoundingClientRect();
     const outside=[...document.querySelectorAll("button,a,select,input")].filter(e=>{let r=e.getBoundingClientRect();return r.width>0&&r.height>0&&(r.left<-.5||r.right>vw+.5)}).map(e=>(e.id||e.textContent.trim().slice(0,30)));
     return {width:vw,scroll:root.scrollWidth,outside,boardWidth:Math.round(clip?.width||0)};
    });
    if(data.scroll>width+1||data.outside.length){failures.push({width,height,lang,name,...data})}
    console.log(JSON.stringify({width,height,lang,name,...data}));
   };
   await measure("board");
   if(width<=640||height<=600){
    await page.locator("#materialsJump").click();await measure("settings");await page.locator("#closeMaterials").click();
    await page.locator("#gamePanelToggle").click();await measure("info");await page.locator("#closeGamePanel").click();
   }
   await page.locator(".top-actions a").click();await page.locator("#menu").waitFor({state:"visible"});await measure("menu");
   await page.locator('.menu-card[data-kind="machine"]').click();await page.locator("#setupDialog").waitFor({state:"visible"});
   await page.locator('label.sovereign-level').click();await measure("setup-sovereign");
   const ok=await page.locator('#setupForm button[type="submit"]').isVisible();assert(ok);
   if(process.argv.includes("--screenshot")&&[256,320,960].includes(width))await page.screenshot({path:path.join(out,`reflow-${width}-${lang}-setup.png`),fullPage:true});
   await page.locator("#cancelSetup").click();
   await page.locator('.menu-card[data-kind="quick"]').click();await page.locator("#match").waitFor({state:"visible"});
   if(process.argv.includes("--screenshot")&&[256,320,960].includes(width))await page.screenshot({path:path.join(out,`reflow-${width}-${lang}-board.png`),fullPage:true});
  }
  await page.close();
 }
 console.log("overflow findings",JSON.stringify(failures));
 if(process.argv.includes("--strict"))assert.equal(failures.length,0);
}finally{await browser.close()}
