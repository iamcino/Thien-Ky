"use strict";
const assert=require("node:assert/strict"),TK=require("./materials.js");
let tests=0;function check(name,fn){fn();tests++;console.log("PASS",name);}
check("opening is complete",()=>{const p=TK.positions("opening");assert.equal(Object.keys(p).length,32);assert.equal(p.a8,"r");assert.equal(p.e1,"K");assert.equal(p.e2,"P")});
check("white and black axes are true 180-degree orientation",()=>{const [xf,yf]=TK.gridAxes("white"),[xb,yb]=TK.gridAxes("black");assert.equal(xf[0]+yf[0],"a8");assert.equal(xb[0]+yb[0],"h1");assert.deepEqual(xb,[...xf].reverse());assert.deepEqual(yb,[...yf].reverse());assert.equal(TK.darkSquare("a1"),true);assert.equal(TK.darkSquare("h1"),false)});
check("samples use UCI board-space coordinates not screen index",()=>{assert.equal(TK.fixtureUci("opening","e2","e4"),"e2e4");assert.equal(TK.fixtureUci("opening","e2","e3"),"e2e3");assert.equal(TK.fixtureUci("opening","e2","e5"),null);assert.equal(TK.fixtureUci("opening","e7","e5"),null)});
for(const p of ["q","r","b","n"])check("promotion "+p,()=>assert.equal(TK.fixtureUci("promotion","a7","a8",p),"a7a8"+p));
check("promotion rejects invalid or missing suffix",()=>{for(const p of ["","k","p","Q","qq"])assert.equal(TK.fixtureUci("promotion","a7","a8",p),null)});
check("three board materials and four piece materials, 12 independent combinations",()=>{assert.equal(Object.keys(TK.boards).length,3);assert.equal(Object.keys(TK.pieces).length,4);for(const board of Object.keys(TK.boards))for(const mat of Object.keys(TK.pieces)){const tex=TK.texture(board,"light");assert.equal(tex,TK.texture(board,"light"));assert.notEqual(tex,TK.texture(board,"dark"));for(const sym of "KQRBNPkqrbnp")assert.match(TK.pieceSvg(sym,mat,board+mat+sym),/<svg/)}});
console.log(tests+" model checks passed; not a chess rules engine.");
