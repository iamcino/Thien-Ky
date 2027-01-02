"use strict";
// Linkedom is test-only. The shipped prototype uses no npm packages.
// DOM emulation proves event wiring; no native browser layout/paint/accessibility claim.
const {parseHTML}=require("linkedom"),fs=require("node:fs"),vm=require("node:vm"),assert=require("node:assert/strict"),path=require("node:path");
const base=__dirname,html=fs.readFileSync(path.join(base,"index.html"),"utf8");
const {window,document}=parseHTML(html);let count=0,focus=null;
const location={hash:""};
for(const el of document.querySelectorAll("dialog")){el.showModal=function(){this.setAttribute("open","");this.open=true};el.close=function(){this.removeAttribute("open");this.open=false;this.dispatchEvent(new window.Event("close"))}}
window.HTMLElement.prototype.focus=function(){focus=this};
const context=vm.createContext({window,document,location,console,Map,Set,FormData:class{constructor(form){this.form=form}get(name){return [...this.form.querySelectorAll("input")].find(x=>x.getAttribute("name")===name&&x.hasAttribute("checked"))?.getAttribute("value")??null}}});
for(const src of [...document.querySelectorAll("script[src]")].map(x=>x.getAttribute("src")))vm.runInContext(fs.readFileSync(path.join(base,src),"utf8"),context,{filename:src});
const $=id=>document.getElementById(id),sq=pos=>document.querySelector('[data-square="'+pos+'"]'),click=el=>el.onclick({preventDefault(){}});
function check(name,fn){fn();count++;console.log("PASS",name)}
check("entry view opens 64 squares and white orientation",()=>{assert.equal(document.querySelectorAll(".square").length,64);assert.equal(document.querySelector(".square").dataset.square,"a8");assert.equal($("bottomName").textContent,"Trắng")});
check("select e2 and emit e2e4 preview only",()=>{click(sq("e2"));assert.equal(document.querySelectorAll(".target").length,2);click(sq("e4"));assert.match($("selection").textContent,/e2e4/);assert.match($("selection").textContent,/Chưa gửi Host/);assert.equal(document.querySelectorAll(".square").length,64);assert(document.querySelector('.projected-piece[data-pos="e2"]'));assert(!document.querySelector('.projected-piece[data-pos="e4"]'))});
check("flip and identical UCI after reselect",()=>{click($("flipQuick"));assert.equal(document.querySelector(".square").dataset.square,"h1");assert.equal($("bottomName").textContent,"Đen");click(sq("e2"));click(sq("e3"));assert.match($("selection").textContent,/e2e3/)});
check("two incline presets keep 32 projected pieces and 64 targets",()=>{for(const angle of ["30","40"]){for(const opt of $("tilt").querySelectorAll("option")){if(opt.getAttribute("value")===angle)opt.setAttribute("selected","");else opt.removeAttribute("selected");}$("tilt").onchange();assert.equal(document.querySelectorAll(".square").length,64);assert.equal(document.querySelectorAll(".projected-piece").length,32);assert.equal(document.querySelectorAll(".projected-shadow").length,32);assert.equal(document.querySelectorAll(".piece-hit").length,32);assert(document.querySelector(".projected-piece").getAttribute("src").includes("tilt"+angle));assert.equal($("fileLabels").textContent,"hgfedcba");}});
check("keyboard roving focus in displayed orientation",()=>{const previous=sq("e3");previous.onkeydown({key:"ArrowRight",preventDefault(){}});assert.equal(focus.dataset.square,"d3");assert.equal(document.querySelectorAll(".square[tabindex='0']").length,1)});
check("independent selectors across all 20 combos",()=>{for(const b of ["artisan","wood","marble","slate"])for(const p of ["artisan","boxwood","porcelain","metal","stone"]){click($("boards").querySelector('[data-value="'+b+'"]'));click($("pieces").querySelector('[data-value="'+p+'"]'));assert.equal($("boardWrap").dataset.board,b);assert.equal($("boardWrap").dataset.piece,p);assert.equal(document.querySelectorAll(".square").length,64)}});
check("language switches display name and visible translations",()=>{click($("language"));assert.equal(document.documentElement.lang,"en");assert.equal(document.querySelector(".brand b").textContent,"Celestial Chess");assert.equal($("bottomName").textContent,"Black");click($("language"));assert.equal(document.querySelector(".brand b").textContent,"Thiên Kỳ")});
check("light/dark switch only shell, not board selection",()=>{const board=$("boardWrap").dataset.board;click($("theme"));assert.equal(document.documentElement.dataset.theme,"light");assert.equal($("boardWrap").dataset.board,board)});
check("choose four promotion choices, underpromotion and cancel",()=>{Object.defineProperty($("scene"),"value",{value:"promotion",configurable:true,writable:true});$("scene").onchange();click(sq("a7"));click(sq("a8"));assert($("promotion").open);assert.equal($("promotionChoices").querySelectorAll("button").length,4);click($("promotionChoices").querySelectorAll("button")[3]);assert.match($("selection").textContent,/a7a8n/);assert(!$("promotion").open);click(sq("a7"));click(sq("a8"));click($("cancelPromotion"));assert(!$("promotion").open)});
check("result seal explicitly sample; close and reopen dialogs",()=>{click($("resultDemo"));assert($("resultDialog").open);click($("closeResult"));assert(!$("resultDialog").open);click($("info"));assert($("ruleDialog").open);click($("closeRules"));assert(!$("ruleDialog").open)});
check("menu has exactly six items and no game quick-play action",()=>{assert.equal($("menuGrid").querySelectorAll("button").length,6);assert(!document.querySelector("#match .menu-card"));location.hash="#menu";vm.runInContext("route()",context);assert($("match").hidden);click($("menuGrid").querySelectorAll("button")[1]);assert($("setupDialog").open);click($("cancelSetup"));assert(!$("setupDialog").open)});
check("five machine levels, exact Sovereign wire and localized menu",()=>{
 const inputs=[...document.querySelectorAll('#levelField input[name="level"]')];
 assert.deepEqual(inputs.map(i=>i.getAttribute("value")),["easy","medium","hard","auto","sovereign"]);
 assert.equal(document.querySelector('[data-i="sovereign"]').textContent,"Thiên Vương");
 assert.match($("sovereignNote").textContent,/không nhường/);
 click($("language"));
 assert.equal(document.querySelector('[data-i="sovereign"]').textContent,"Sovereign");
 assert.match($("sovereignNote").textContent,/Celestial Sovereign/);
 click($("language"));
 for(const i of inputs)i.removeAttribute("checked");inputs[4].setAttribute("checked","");
 Object.defineProperty($("clock"),"value",{value:"5 + 3",configurable:true,writable:true});
 vm.runInContext('state.setupMode="machine"',context);
 $("setupForm").onsubmit({preventDefault(){},currentTarget:$("setupForm")});
 assert.match($("matchMode").textContent,/Thiên Vương/);
 assert.equal(vm.runInContext("state.level",context),"sovereign");
});
check("fixed capture-castle-en-passant scenes never commit",()=>{
 for(const [scene,from,target,uci,count,other] of [["capture","c3","d5","c3d5",4,"d5"],["castle","e1","g1","e1g1",6,"h1"],["castle","e1","c1","e1c1",6,"a1"],["enpassant","e5","d6","e5d6",4,"d5"]]){
  Object.defineProperty($("scene"),"value",{value:scene,writable:true,configurable:true});$("scene").onchange();click(sq(from));click(sq(target));
  assert.match($("selection").textContent,new RegExp(uci));assert.match($("selection").textContent,/Chưa gửi Host/);
  assert.equal(document.querySelectorAll(".projected-piece[data-pos]").length,count);assert(document.querySelector('.projected-piece[data-pos="'+from+'"]'));assert(document.querySelector('.projected-piece[data-pos="'+other+'"]'));
 }
});
check("appearance is isolated in native modal, fixture remains game info",()=>{
 assert.equal(document.querySelector("#match #boards,#match #pieces,#match #theme,#match #language"),null);
 assert($("appearanceDialog").contains($("tilt")));assert($("appearanceDialog").contains($("pieceContrast")));assert($("gamePanel").contains($("scene")));assert($("gamePanel").contains($("boardKeys")));
 location.hash="#match";vm.runInContext("route()",context);click($("materialsJump"));assert($("appearanceDialog").open);assert.equal(focus.id,"closeAppearance");
 click($("closeAppearance"));assert(!$("appearanceDialog").open);assert.equal(focus.id,"materialsJump");
 location.hash="#menu";vm.runInContext("route()",context);assert($("materialsJump").hidden);click(document.querySelector('[data-kind="settings"]'));assert($("appearanceDialog").open);assert.equal(location.hash,"#menu");click($("language"));click($("closeAppearance"));assert.equal(focus.dataset.kind,"settings");assert(!$("menu").hidden);
});
console.log(count+" DOM emulation checks passed.");
