import assert from 'node:assert/strict';import {createRequire} from 'node:module';import {pathToFileURL} from 'node:url';
const require=createRequire(import.meta.url);const {chromium:pw}=require(process.env.TK_PLAYWRIGHT||'playwright');
const p=process.env.TK_CHROMIUM_PACKAGE;let launch={headless:true};if(p){const {default:c}=await import(p);launch={...launch,executablePath:await c.executablePath(),args:c.args};}
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width:1440,height:1050},reducedMotion:'reduce'});
 await page.goto(pathToFileURL(process.cwd()+'/index.html').href,{waitUntil:"load"});
 const pt=async pos=>page.evaluate(pos=>{let b=document.querySelector('.square[data-square="'+pos+'"]'),r=b.getBoundingClientRect();return{x:r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100}},pos);
 const a=await pt("e2"),z=await pt("e4");await page.mouse.move(a.x,a.y);await page.mouse.down();
 await page.mouse.move(a.x,a.y-12,{steps:2});await page.mouse.move(z.x,z.y,{steps:10});await page.mouse.move(z.x+1,z.y);await page.mouse.up();
 assert((await page.locator("#selection").textContent()).includes("e2e4"));assert.equal(await page.locator('.projected-piece[data-pos="e2"]').count(),1);
 console.log("PASS native drag/drop from actual e2 piece to projected e4 tile; fixture unchanged");
}finally{await browser.close()}
