import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
import fs from "node:fs/promises";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const {default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch), url=pathToFileURL(path.resolve(process.env.TK_RUNTIME||".","index.html")).href;
const out=path.resolve(process.env.TK_BROWSER_EVIDENCE||"evidence-v16");await fs.mkdir(out,{recursive:true});
const errors=[];
const setup=async(w,h,touch=false)=>{const p=await browser.newPage({viewport:{width:w,height:h},hasTouch:touch,isMobile:touch,reducedMotion:"reduce"});p.on("pageerror",e=>errors.push(String(e)));await p.goto(url,{waitUntil:"load"});return p;};
const visible=(p,s)=>p.locator(s).isVisible(), click=(p,s)=>p.locator(s).click();
const open=p=>click(p,"#materialsJump");
const waitRestored=p=>p.waitForFunction(()=>!document.querySelector("#appearanceDialog").open&&(location.hash==="#menu"?document.activeElement.dataset.kind==="settings":document.activeElement.id==="materialsJump"),{},{timeout:5000});
const close=async p=>{await click(p,"#closeAppearance");await waitRestored(p)};
const state=p=>p.evaluate(()=>({board:document.querySelector("#boardWrap").dataset.board,piece:document.querySelector("#boardWrap").dataset.piece,contrast:document.querySelector("#boardWrap").dataset.contrast,theme:document.documentElement.dataset.theme,lang:document.documentElement.lang,tilt:document.querySelector("#tilt").value,scene:document.querySelector("#scene").value,clocks:[document.querySelector("#topTime").textContent,document.querySelector("#bottomTime").textContent],history:document.querySelector("#gamePanel .section-header .badge").textContent,selected:document.querySelector(".square[aria-selected=true]")?.dataset.square,targets:document.querySelectorAll(".target").length,orientation:document.querySelector("#fileLabels").textContent}));
const focus=p=>p.evaluate(()=>document.activeElement.id||document.activeElement.dataset.kind);
async function screen(p,name){await p.screenshot({path:path.join(out,name+".png"),fullPage:false});}
try {
 console.log("Chromium",browser.version(),url);
 for(const [w,h] of process.env.TK_SKIP_MATRIX?[]:[[256,540],[320,640],[390,844],[844,1100],[768,600],[960,540],[1280,720],[1920,1080]]){
  const p=await setup(w,h);
  for(const lang of ["vi","en"]){
   assert.equal(await visible(p,"#appearanceDialog"),false);
   assert.equal(await p.locator("#match #boards,#match #pieces,#match #tilt,#match #theme,#match #language").count(),0);
   assert.equal(await p.locator("#materialsPanel").count(),0);
   assert.equal(await p.locator("#board .square").count(),64);assert.equal(await p.locator(".projected-piece").count(),32);
   const page=await p.evaluate(()=>({scroll:document.documentElement.scrollWidth,W:innerWidth,board:document.querySelector("#board").getBoundingClientRect().width,top:document.querySelector("#topPlayer").getBoundingClientRect().bottom,bottom:document.querySelector("#bottomPlayer").getBoundingClientRect().bottom,actions:document.querySelector(".stage-actions").getBoundingClientRect().bottom}));
   assert(page.scroll<=w+1,JSON.stringify({w,h,lang,page}));
   if(h<=600&&w>=641)assert(page.top<=h+1&&page.bottom<=h+1&&page.actions<=h+1,JSON.stringify(page));
   if([390,1280].includes(w)&&lang==="vi")await screen(p,"match-"+w);
   await open(p);assert(await visible(p,"#appearanceDialog"));assert.equal(await focus(p),"closeAppearance");
   assert.equal(await p.locator("#appearanceDialog").evaluate(d=>d.matches(":modal")),true);
   const d=await p.locator("#appearanceDialog").evaluate(el=>({r:el.getBoundingClientRect().toJSON(),scroll:el.scrollWidth,client:el.clientWidth,W:innerWidth,H:innerHeight}));assert(d.r.left>=0&&d.r.right<=w+1&&d.r.bottom<=h+1&&d.scroll<=d.client+1,JSON.stringify(d));
   for(const s of ["#boards button","#pieces button","#tilt","#pieceContrast","#theme","#language","#resetAppearance"]){
    for(const el of await p.locator(s).all()){assert(await el.isVisible());const r=await el.boundingBox();assert(r.width>0&&r.height>=44&&r.x>=0&&r.x+r.width<=w+1,JSON.stringify({w,s,r}));}
   }
   // Tab remains in actual modal; native Escape closes and restores opener.
   for(let n=0;n<19;n++){await p.keyboard.press("Tab");assert(await p.evaluate(()=>document.activeElement.closest("#appearanceDialog")!==null||document.activeElement===document.body));}
   await p.keyboard.press("Escape");await waitRestored(p);assert(!await visible(p,"#appearanceDialog"));assert.equal(await focus(p),"materialsJump");
   if(lang==="vi"){await open(p);await click(p,"#language");assert.equal(await p.locator("html").getAttribute("lang"),"en");await close(p);}
  }
  console.log("PASS settings dialog VI/EN, viewport",w,h,"board",Math.round((await p.locator("#board").boundingBox()).width));
  if(w===390||w===1280){await open(p);await click(p,"#language");await screen(p,"appearance-"+w);await close(p);}
  await p.close();
 }
 const p=await setup(1280,720);
 await p.locator('.square[data-square="e2"]').focus();await p.keyboard.press("Enter");
 assert.equal((await state(p)).selected,"e2");await open(p);
 const initial=await state(p);
 for(const b of ["artisan","wood","marble","slate"])for(const piece of ["artisan","boxwood","porcelain","metal","stone"]){
   await click(p,'#boards [data-value="'+b+'"]');await click(p,'#pieces [data-value="'+piece+'"]');
   const s=await state(p);assert.equal(s.board,b);assert.equal(s.piece,piece);assert.equal(s.selected,"e2");assert.equal(s.targets,2);assert.deepEqual(s.clocks,initial.clocks);assert.equal(s.history,"0");
 }
 await p.locator("#tilt").selectOption("40");await click(p,"#pieceContrast");await click(p,"#theme");await click(p,"#language");const changed=await state(p);assert.equal(changed.tilt,"40");assert.equal(changed.contrast,"true");assert.equal(changed.theme,"light");assert.equal(changed.lang,"en");
 await close(p);assert.equal(await focus(p),"materialsJump");assert((await state(p)).selected==="e2");await p.reload();
 const reloaded=await state(p);for(const key of ["board","piece","tilt","contrast","theme","lang"])assert.equal(reloaded[key],changed[key]);
 await click(p,'.top-actions a');await p.locator("#menu").waitFor({state:"visible"});assert(!await visible(p,"#materialsJump"));await click(p,'.menu-card[data-kind="settings"]');assert(await visible(p,"#appearanceDialog"));assert(await visible(p,"#menu"));await click(p,"#language");await p.keyboard.press("Escape");await waitRestored(p);assert.equal(await focus(p),"settings");assert(await visible(p,"#menu"));await click(p,'.menu-card[data-kind="settings"]');await click(p,"#resetAppearance");await close(p);const reset=await state(p);assert.equal(reset.board,"artisan");assert.equal(reset.piece,"artisan");assert.equal(reset.tilt,"30");assert.equal(reset.lang,"vi");assert.equal(reset.theme,"dark");
 await click(p,'.menu-card[data-kind="quick"]');await p.locator("#match").waitFor({state:"visible"});
 await click(p,"#flipQuick");assert.equal((await state(p)).orientation,"hgfedcba");await click(p,"#flipQuick");
 await p.locator("#scene").selectOption("promotion");await p.locator('.square[data-square="a7"]').focus();await p.keyboard.press("Enter");await p.keyboard.press("ArrowUp");await p.keyboard.press("Enter");assert(await visible(p,"#promotion"));assert.equal(await p.locator("#promotionChoices button").count(),4);await click(p,"#cancelPromotion");
 await p.locator("#scene").selectOption("opening");
 const center=s=>p.evaluate(s=>{const e=document.querySelector('[data-square="'+s+'"]'),r=e.getBoundingClientRect();return{x:r.left+r.width*parseFloat(e.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(e.style.getPropertyValue("--center-y"))/100}},s);
 const a=await center("e2"),z=await center("e4");await p.mouse.move(a.x,a.y);await p.mouse.down();await p.mouse.move(a.x,a.y-10,{steps:2});await p.mouse.move(z.x,z.y,{steps:10});await p.mouse.move(z.x+1,z.y);await p.mouse.up();assert.match(await p.locator("#selection").textContent(),/e2e4/);
 assert.equal((await state(p)).history,"0");
 console.log("PASS material 20 combos, applied tilt/contrast/theme/language, persistence/reset, selection retained, menu route and rebuilt opener, flip, promotion and native drag");
 await p.close();
 const mobile=await setup(390,844,true);await mobile.locator("#gamePanelToggle").tap();assert(await visible(mobile,"#gamePanel"));await mobile.locator("#scene").selectOption("castle");await mobile.locator("#closeGamePanel").tap();assert.equal(await focus(mobile),"gamePanelToggle");await mobile.evaluate(()=>scrollTo(0,0));await mobile.locator("#materialsJump").tap();await mobile.locator("#pieceContrast").tap();await mobile.locator("#closeAppearance").tap();
 const tapCoord=async s=>{const c=await mobile.evaluate(s=>{const e=document.querySelector('[data-square="'+s+'"]'),r=e.getBoundingClientRect();return{x:r.left+r.width*parseFloat(e.style.getPropertyValue("--center-x"))/100,y:r.top+r.height*parseFloat(e.style.getPropertyValue("--center-y"))/100}},s);await mobile.touchscreen.tap(c.x,c.y)};
 await tapCoord("e1");await tapCoord("g1");assert.match(await mobile.locator("#selection").textContent(),/e1g1/);assert.equal((await state(mobile)).history,"0");assert.equal(await mobile.locator(".flight").count(),0);
 console.log("PASS mobile disclosure/close, settings tap and real emulated touch castle; reduced motion preserved");
 const ax=await setup(390,844);await ax.emulateMedia({forcedColors:"active"});await open(ax);
 const snapshot=await ax.locator("#appearanceDialog").ariaSnapshot();assert(snapshot.includes('dialog "Giao diện"'));assert(snapshot.includes("Đóng"));
 await ax.locator('#boards [data-value="marble"]').click();assert.equal(await ax.locator('#boards [data-value="marble"]').getAttribute("aria-pressed"),"true");
 await ax.keyboard.press("Escape");const cdp=await ax.context().newCDPSession(ax);const tree=await cdp.send("Accessibility.getFullAXTree");const grid=tree.nodes.find(n=>n.role.value==="grid"&&!n.ignored);assert(grid.description?.value?.includes("Ctrl+Home/End"));await ax.close();
 console.log("PASS forced colors modal, semantic selected options and AX grid keyboard description");
 assert.equal(errors.length,0,errors.join("\n"));
}finally{await browser.close()}
