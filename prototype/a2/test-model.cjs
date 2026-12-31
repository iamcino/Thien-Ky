"use strict";
const assert=require("node:assert/strict"),TK=require("./materials.js");
let tests=0;function check(name,fn){fn();tests++;console.log("PASS",name);}
check("opening is complete",()=>{const p=TK.positions("opening");assert.equal(Object.keys(p).length,32);assert.equal(p.a8,"r");assert.equal(p.e1,"K");assert.equal(p.e2,"P")});
check("white and black axes are true 180-degree orientation",()=>{const [xf,yf]=TK.gridAxes("white"),[xb,yb]=TK.gridAxes("black");assert.equal(xf[0]+yf[0],"a8");assert.equal(xb[0]+yb[0],"h1");assert.deepEqual(xb,[...xf].reverse());assert.deepEqual(yb,[...yf].reverse());assert.equal(TK.darkSquare("a1"),true);assert.equal(TK.darkSquare("h1"),false)});
check("samples use UCI board-space coordinates not screen index",()=>{assert.equal(TK.fixtureUci("opening","e2","e4"),"e2e4");assert.equal(TK.fixtureUci("opening","e2","e3"),"e2e3");assert.equal(TK.fixtureUci("opening","e2","e5"),null);assert.equal(TK.fixtureUci("opening","e7","e5"),null)});
for(const p of ["q","r","b","n"])check("promotion "+p,()=>assert.equal(TK.fixtureUci("promotion","a7","a8",p),"a7a8"+p));
check("promotion rejects invalid or missing suffix",()=>{for(const p of ["","k","p","Q","qq"])assert.equal(TK.fixtureUci("promotion","a7","a8",p),null)});
check("three board materials and four piece materials, 12 independent combinations",()=>{assert.equal(Object.keys(TK.boards).length,3);assert.equal(Object.keys(TK.pieces).length,4);for(const board of Object.keys(TK.boards))for(const mat of Object.keys(TK.pieces)){const tex=TK.texture(board,"light");assert.equal(tex,TK.texture(board,"light"));assert.notEqual(tex,TK.texture(board,"dark"));for(const sym of "KQRBNPkqrbnp")assert.match(TK.pieceSvg(sym,mat,board+mat+sym),/<svg/)}});
check("knight capture visual plan",()=>{
 const p=TK.positions("capture"),plan=TK.fixturePlan("capture","c3d5");assert.equal(p.c3,"N");assert.equal(p.d5,"p");
 assert.deepEqual(plan.moves,[{from:"c3",to:"d5",piece:"N",promote:null}]);assert.deepEqual(plan.capture,{square:"d5",piece:"p"});assert.equal(TK.fixtureUci("capture","c3","e4"),null);assert.deepEqual(TK.positions("capture"),p);
});
check("both fixed castling choreographies",()=>{
 for(const [uci,kingTo,rookFrom,rookTo] of [["e1g1","g1","h1","f1"],["e1c1","c1","a1","d1"]]){
  const plan=TK.fixturePlan("castle",uci);assert.deepEqual(plan.moves,[{from:"e1",to:kingTo,piece:"K",promote:null},{from:rookFrom,to:rookTo,piece:"R",promote:null}]);assert.equal(plan.capture,null)
 }
 assert.equal(TK.fixturePlan("castle","e1f1"),null);
});
check("en passant visual capture is on a different square",()=>{
 const plan=TK.fixturePlan("enpassant","e5d6");assert.deepEqual(plan.moves,[{from:"e5",to:"d6",piece:"P",promote:null}]);assert.deepEqual(plan.capture,{square:"d5",piece:"p"});assert.equal(TK.positions("enpassant").d6,undefined);
});
check("all four promotion overlay kinds",()=>{for(const suffix of "qrbn"){const p=TK.fixturePlan("promotion","a7a8"+suffix);assert.equal(p.moves[0].promote,suffix.toUpperCase());assert.equal(TK.positions("promotion").a7,"P");assert.equal(TK.positions("promotion").a8,undefined)}});
check("plans never mutate immutable source or accept other commands",()=>{const p=TK.fixturePlan("castle","e1g1");p.moves[0].to="e8";assert.equal(TK.fixturePlan("castle","e1g1").moves[0].to,"g1");assert(Object.isFrozen(TK.fens));assert(Object.isFrozen(TK.fens.castle.to));for(const [scene,uci] of [["unknown","e2e4"],["opening","e2e4q"],["promotion","a7a8"],["capture","c3d5x"],["__proto__","e2e4"]])assert.equal(TK.fixturePlan(scene,uci),null)});
console.log(tests+" model checks passed; not a chess rules engine.");
