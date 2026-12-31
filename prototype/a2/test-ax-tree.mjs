import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";
const require=createRequire(import.meta.url),{chromium:pw}=require(process.env.TK_PLAYWRIGHT||"playwright");
let launch={headless:true};if(process.env.TK_CHROMIUM_PACKAGE){const{default:c}=await import(process.env.TK_CHROMIUM_PACKAGE);launch={...launch,executablePath:await c.executablePath(),args:c.args}}
const browser=await pw.launch(launch);
try{
 const page=await browser.newPage({viewport:{width:1280,height:720},reducedMotion:"reduce"});
 await page.goto(pathToFileURL(path.join(process.cwd(),"index.html")).href,{waitUntil:"load"});
 const cdp=await page.context().newCDPSession(page);
 const tree=async()=>{
  const {nodes}=await cdp.send("Accessibility.getFullAXTree");
  const map=new Map(nodes.map(n=>[n.nodeId,n]));
  const grid=nodes.find(n=>n.role.value==="grid"&&!n.ignored);
  assert(grid,"grid exposed in accessibility tree");
  const rows=grid.childIds.map(id=>map.get(id)).filter(n=>n.role.value==="row");
  assert.equal(rows.length,8);
  const cells=rows.flatMap(row=>{const a=row.childIds.map(id=>map.get(id)).filter(n=>n.role.value==="gridcell");assert.equal(a.length,8);return a});
  assert.equal(cells.length,64);assert(cells.every(c=>!c.ignored&&/^[a-h][1-8], /.test(c.name.value)));
  return {grid,cells,nodes,selected:cells.filter(n=>n.properties?.find(p=>p.name==="selected")?.value.value===true)};
 };
 let t=await tree();assert.equal(t.grid.name.value,"Bàn cờ mẫu");assert.equal(t.selected.length,0);
 await page.locator('.square[data-square="e2"]').focus();await page.keyboard.press("Enter");
 t=await tree();assert.equal(t.selected.length,1);assert.match(t.selected[0].name.value,/^e2, Trắng Tốt/);
 assert(t.cells.filter(n=>n.name.value.includes("Nước mẫu")).length===2);
 const live=t.nodes.find(n=>n.role.value==="status"&&n.properties?.some(p=>p.name==="live"&&p.value.value==="polite"));assert(live,"status polite in AX tree");
 await page.keyboard.press("ArrowUp");await page.keyboard.press("Enter");t=await tree();assert.equal(t.selected.length,0);
 await page.locator("#language").click();t=await tree();assert.equal(t.grid.name.value,"Sample chessboard");
 assert(t.cells.some(n=>n.name.value==="e2, White Pawn"));
 console.log("PASS native Chromium accessibility tree: 8 rows x 8 named gridcells, selection and available target names, polite status, localized names. Not physical screen-reader verification.");
}finally{await browser.close()}
