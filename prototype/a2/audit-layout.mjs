import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url); const {chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);
const out=process.env.TK_AUDIT_OUT||"evidence-v12";await fs.mkdir(out,{recursive:true});
try {for(const [width,height] of [[1280,720],[844,768],[320,640],[390,844],[1440,1050]]){
 const page=await browser.newPage({viewport:{width,height},isMobile:width<=640,hasTouch:width<=640,reducedMotion:"reduce"});
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const measure=()=>page.evaluate(()=>{const box=id=>document.getElementById(id).getBoundingClientRect().toJSON();return{scroll:document.documentElement.scrollWidth,width:innerWidth,height:innerHeight,board:box("board"),clock:box("bottomPlayer"),top:box("topPlayer"),stage:document.querySelector(".stage").getBoundingClientRect().toJSON()}});
 const geom=await measure();console.log(width,height,JSON.stringify({width:geom.width,scroll:geom.scroll,boardW:Math.round(geom.board.width),boardTop:Math.round(geom.board.top),boardBottom:Math.round(geom.board.bottom),clockBottom:Math.round(geom.clock.bottom),stageTop:Math.round(geom.stage.top)}));
 if([1280,844].includes(width))await page.screenshot({path:path.join(out,"match-"+width+".png"),fullPage:true});
 await page.locator(".top-actions a").click();await page.locator("#menu").waitFor({state:"visible"});
 if([320,1440].includes(width))await page.screenshot({path:path.join(out,"menu-"+width+".png"),fullPage:true});
 await page.locator(".menu-card").nth(1).click();await page.locator("#setupDialog").waitFor({state:"visible"});
 const dialog=await page.evaluate(()=>{const d=document.getElementById("setupDialog"),r=d.getBoundingClientRect();return {top:r.top,bottom:r.bottom,width:r.width,scroll:d.scrollHeight,client:d.clientHeight,focus:document.activeElement?.name||document.activeElement?.id,level:document.querySelectorAll('input[name="level"]').length}});
 console.log("setup",width,JSON.stringify(dialog));
 if([320,1440].includes(width))await page.screenshot({path:path.join(out,"setup-"+width+".png"),fullPage:true});
 await page.close()
}}finally{await browser.close()}
