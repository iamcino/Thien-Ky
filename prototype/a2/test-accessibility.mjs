import assert from 'node:assert/strict';import {createRequire} from 'node:module';import {pathToFileURL} from 'node:url';
const require=createRequire(import.meta.url);const {chromium:pw}=require(process.env.TK_PLAYWRIGHT||'playwright');
const p=process.env.TK_CHROMIUM_PACKAGE;let launch={headless:true};if(p){const {default:c}=await import(p);launch={...launch,executablePath:await c.executablePath(),args:c.args};}
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,reducedMotion:'reduce'});
 await page.goto(pathToFileURL(process.cwd()+'/index.html').href,{waitUntil:'load'});
 const pt=async pos=>page.evaluate(pos=>{let b=document.querySelector('.square[data-square="'+pos+'"]');b.scrollIntoView({block:"center"});let r=b.getBoundingClientRect();return{x:r.left+r.width*parseFloat(b.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(b.style.getPropertyValue("--center-y"))/100}},pos);
 for(let pos of ['e2','e4']){const q=await pt(pos);await page.touchscreen.tap(q.x,q.y)}
 assert((await page.locator("#selection").textContent()).includes("e2e4"));assert.equal(await page.locator('.projected-piece.flight').count(),0);
 console.log("PASS emulated touch: e2/e4, reduced motion");
 await page.evaluate(()=>document.querySelector('.square[data-square="e2"]').focus());
 await page.keyboard.press("ArrowUp");
 assert.equal(await page.evaluate(()=>document.activeElement.dataset.square),"e3");
 await page.keyboard.press("ArrowDown");
 await page.keyboard.press("Enter");
 assert.equal(await page.locator(".target").count(),2);
 await page.keyboard.press("ArrowUp");
 await page.keyboard.press("Enter");
 assert((await page.locator("#selection").textContent()).includes("e2e3"));
 assert.equal(await page.locator('.square[tabindex="0"]').count(),1);
 assert.equal(await page.locator('#board').getAttribute('role'),'grid');
 assert.equal(await page.locator('.piece-hits').getAttribute('aria-hidden'),'true');
 console.log("PASS real keyboard roving focus, Enter command preview, ARIA grid/hit overlays");
}finally{await browser.close()}
