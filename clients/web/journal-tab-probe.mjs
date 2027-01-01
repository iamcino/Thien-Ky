// Test-only real browser runner, following A2's optional Playwright tooling.
// Serve the repo on an isolated localhost port; never run on a game origin.
import {createRequire} from 'node:module';
const require=createRequire(import.meta.url);
const browserName=process.env.TK_BROWSER || 'chromium';
if(!['chromium','webkit'].includes(browserName))throw Error('unsupported journal test browser');
const browserType=require(process.env.TK_PLAYWRIGHT || 'playwright')[browserName];
let launch={headless:true};
if(process.env.TK_CHROMIUM_PACKAGE){
 if(browserName!=='chromium')throw Error('custom Chromium package requires Chromium');
 const {default:pack}=await import(process.env.TK_CHROMIUM_PACKAGE);
 launch={...launch,executablePath:await pack.executablePath(),args:pack.args};
}
const origin=new URL(process.argv[2]||'http://127.0.0.1:8772');
if(!['127.0.0.1','localhost','[::1]'].includes(origin.hostname))throw Error('isolated localhost test required');
const browser=await browserType.launch(launch),path='/clients/web/';
try {
 const context=await browser.newContext();
 const page=await context.newPage();page.on('pageerror',e=>console.error('pageerror:',e));
 await page.goto(origin.origin+path+'journal-smoke.html');
 await page.waitForFunction(()=>/^(PASS|FAIL)/.test(document.querySelector('#result').textContent));
 const result=await page.locator('#result').innerText();console.log(browserName,browser.version(),result);
 if(!result.startsWith('PASS'))throw Error(result);
 const one=await context.newPage(),two=await context.newPage();
 await one.goto(origin.origin+path);await two.goto(origin.origin+path);
 const saved=await one.evaluate(async()=>{
   const {openBrowserJournal}=await import('./browser-journal.mjs');
   window.lease=await openBrowserJournal('tab-actor');
   const fixture=(await fetch('../../contracts/v1/positive.json').then(r=>r.json())).snapshot_black_after_white.snapshot;
   await window.lease.journal.save({version:1,type:'create_match',request_id:'tab-1',settings:fixture.settings});
   return (await window.lease.journal.load()).request_id;
 });if(saved!=='tab-1')throw Error('save failed');
 const busy=await two.evaluate(async()=>{
   const {openBrowserJournal}=await import('./browser-journal.mjs');
   try{const l=await openBrowserJournal('tab-actor');await l.close();return 'unexpected lease';}catch(e){return e.message;}
 });
 if(!busy.includes('another tab'))throw Error(busy);
 await one.close(); // abrupt page close: no close() call, no cleanup
 // A closed document's lock is released asynchronously by Chromium.
 // Use the same fail-closed ifAvailable acquisition and only retry the
 // explicit busy result, with a short deadline. Never steal the lease.
 const acquireAfterRelease = page=>page.evaluate(async()=>{
   const {openBrowserJournal}=await import('./browser-journal.mjs');
   const deadline=performance.now()+5000;
   while(true){
     try{return await (window.lease=await openBrowserJournal('tab-actor')).journal.load();}
     catch(e){
       if(e.message!=='local Host already open in another tab'||performance.now()>=deadline)throw e;
       await new Promise(resolve=>setTimeout(resolve,25));
     }
   }
 });
 const reopened=await acquireAfterRelease(two);
 if(reopened.request_id!=='tab-1')throw Error('lost after tab close');
 await two.reload(); // no close, browser releases Web Lock
 const after=await acquireAfterRelease(two);
 if(after.request_id!=='tab-1')throw Error('lost after reload');
 await two.evaluate(async id=>{await window.lease.journal.clear(id);await window.lease.close();},after.request_id);
 console.log('PASS: independent tabs denied concurrent lease; abrupt close and reload retained exact outbox.');
 await context.close();
}finally{await browser.close()}
