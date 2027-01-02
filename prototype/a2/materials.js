"use strict";
/* Original, deterministic chess-specific material renderer. Cino-UI supplies
   shell tokens; it does not supply these chess shapes or textures. */
(function(root){
const boards={
 artisan:{light:"#c9c0ae",dark:"#494746",frame:"#6c4830",edge:"#2c1b12",highlight:"#b68b48"},
 wood:{light:"#d9b785",dark:"#8c684d",frame:"#4e3122",edge:"#25170f",highlight:"#b38758"},
 marble:{light:"#dfddd1",dark:"#647e72",frame:"#949e92",edge:"#40554e",highlight:"#e8eadf"},
 slate:{light:"#bdc0b6",dark:"#48534f",frame:"#4d5753",edge:"#202927",highlight:"#909b94"}
};
const pieces={
 artisan:{white:["#e4d9c2","#d4c8b2","#b1a48f","#55472f"],black:["#757170","#302e2d","#171617","#e4d9c2"],lift:3,decay:200},
 boxwood:{white:["#f6e1ba","#d0aa71","#8e603a","#493020"],black:["#a4805d","#5b3f2d","#241b17","#e5c8a5"],lift:4,decay:160},
 porcelain:{white:["#fffdf2","#e0e4dc","#8f9c99","#374743"],black:["#7d8e89","#263531","#0d1718","#dce1d9"],lift:4,decay:160},
 metal:{white:["#ffffff","#afb7bb","#4f595d","#30383d"],black:["#ffd991","#b1743d","#573b25","#fff0c9"],lift:3,decay:200},
 stone:{white:["#f1efe1","#b8bbae","#777d75","#373f38"],black:["#909c91","#46534b","#1b2522","#e0e5d8"],lift:3,decay:200}
};
const shapes={
 P:'M29 12C29 6 24 3 20 7C16 10 17 17 21 19L19 23C19 29 15 32 11 35L37 35C33 32 29 29 29 23L27 19C30 17 30 14 29 12Z',
 R:'M12 8H18V14H22V8H27V14H31V8H36V20L31 25H29C29 29 32 32 35 35H13C16 32 19 29 19 25H17L12 20Z',
 N:'M12 35C13 27 17 24 23 19L24 14L18 17L12 22L7 19L10 11L16 7L18 3L22 7C37 9 42 24 35 35Z',
 B:'M24 3C22 7 13 13 14 21C14 25 17 28 21 29L21 30L13 35H35L27 30V29C31 28 34 25 34 21C35 13 26 7 24 3Z',
 Q:'M9 14L16 27L18 14L24 26L30 14L32 27L39 14L34 31L35 35H13L14 31Z M9 8a3 3 0 1 0 0 6 3 3 0 0 0 0-6M18 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6M24 3a3.4 3.4 0 1 0 0 6.8 3.4 3.4 0 0 0 0-6.8M30 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6M39 8a3 3 0 1 0 0 6 3 3 0 0 0 0-6',
 K:'M22 3H26V8H31V12H26V18H22V12H17V8H22Z M12 19Q6 19 9 27L14 34H34L39 27Q42 19 36 19L27 23L24 18L21 23Z'
};
const profile={
 P:'M19 23Q24 26 29 23M15 33Q24 36 33 33',
 R:'M13 20H35M19 25H29M16 33H32',
 N:'M17 15L21 13M14 11L19 10M25 15Q32 19 32 29',
 B:'M26 10L20 21M16 26Q24 30 32 26',
 Q:'M15 30Q24 34 33 30',
 K:'M12 28L24 32L36 28M14 34H34'
};
// Board-only, immutable visual fixtures. Not a move generator or a rules engine.
const fens=Object.freeze({
 opening:Object.freeze({fen:"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR",from:"e2",to:Object.freeze(["e3","e4"])}),
 capture:Object.freeze({fen:"7k/8/8/3p4/8/2N5/8/7K",from:"c3",to:Object.freeze(["d5"])}),
 castle:Object.freeze({fen:"r3k2r/8/8/8/8/8/8/R3K2R",from:"e1",to:Object.freeze(["g1","c1"])}),
 enpassant:Object.freeze({fen:"7k/8/8/3pP3/8/8/8/7K",from:"e5",to:Object.freeze(["d6"])}),
 promotion:Object.freeze({fen:"7k/P7/8/8/8/8/8/7K",from:"a7",to:Object.freeze(["a8"])})
});
const files="abcdefgh",ranks="12345678";
function gridAxes(o){return o==="white"?[[...files],[...ranks].reverse()]:[[...files].reverse(),[...ranks]]}
function positions(scene){const map={};fens[scene].fen.split("/").forEach((rank,iy)=>{let x=0;for(const c of rank){if(/\d/.test(c))x+=Number(c);else map[files[x++]+(8-iy)]=c;}if(x!==8)throw Error("Malformed fixture")});return map}
function darkSquare(pos){return (files.indexOf(pos[0])+Number(pos[1])-1)%2===0}
function fixtureUci(scene,from,to,promotion=""){if(!Object.hasOwn(fens,scene))return null;const f=fens[scene];if(from!==f.from||!f.to.includes(to))return null;if(scene==="promotion")return /^[qrbn]$/.test(promotion)?from+to+promotion:null;return promotion===""?from+to:null}
// Explicit choreography for the fixture only. This plan never updates board state.
function fixturePlan(scene,uci){
 if(typeof uci!=="string")return null;
 const from=uci.slice(0,2),to=uci.slice(2,4),suffix=uci.slice(4);
 if(fixtureUci(scene,from,to,suffix)!==uci)return null;
 const p=positions(scene),moves=[{from,to,piece:p[from],promote:scene==="promotion"?suffix.toUpperCase():null}];
 if(scene==="castle"){const rook=to==="g1"?["h1","f1"]:["a1","d1"];moves.push({from:rook[0],to:rook[1],piece:p[rook[0]],promote:null})}
 const captured=scene==="capture"?to:scene==="enpassant"?"d5":null;
 return {moves,capture:captured?{square:captured,piece:p[captured]}:null};
}
function noise(seed){let n=seed>>>0;return ()=>{n=(1664525*n+1013904223)>>>0;return n/4294967296}}
function texture(kind,tone){const b=boards[kind],color=b[tone],rnd=noise({artisan:661,wood:31,marble:89,slate:71}[kind]+(tone==="light"?1:5));let lines="";
 if(kind==="wood"){
   for(let j=0;j<64;j++){const y=j*2.2-8,amp=1.7+rnd()*4,offset=rnd()*26;const d=`M-16 ${y} C 12 ${y+Math.sin(offset)*amp}, 21 ${y-amp}, 46 ${y+amp} S 90 ${y-amp*1.8}, 144 ${y+amp}`;lines+=`<path d="${d}" fill="none" stroke="${j%3===0?"#fff5d8":"#36201a"}" opacity="${(0.03+rnd()*.15).toFixed(2)}" stroke-width="${(.25+rnd()*.7).toFixed(2)}"/>`}
 }else if(kind==="marble"){
   for(let j=0;j<11;j++){const x=rnd()*180-30,d=`M${x} -10 Q${x+10} 16 ${x-2} 32 T${x-35} 72 Q${x-33} 94 ${x-68} 142`;lines+=`<path d="${d}" fill="none" stroke="#f6f0dc" opacity=".13" stroke-width="${2+rnd()*4}"/><path d="${d}" fill="none" stroke="#233d37" opacity="${(.07+rnd()*.11).toFixed(2)}" stroke-width=".7"/>`}
 }else{
   for(let j=0;j<230;j++){const x=rnd()*132,y=rnd()*132;lines+=`<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(.3+rnd()*1.15).toFixed(2)}" fill="${j%3?"#d7e1d8":"#0c1c19"}" opacity="${(.025+rnd()*.12).toFixed(2)}"/>`}
   for(let j=0;j<10;j++){const y=j*12+rnd()*9;lines+=`<path d="M-5 ${y}L36 ${y+2} 70 ${y-3} 135 ${y+5}" fill="none" stroke="#f2f6ee" stroke-width=".5" opacity=".1"/>`}
 }
 return `<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128"><rect width="128" height="128" fill="${color}"/>${lines}</svg>`
}
function textureUrl(kind,tone){if(!boards[kind]||!["light","dark","frame"].includes(tone))throw Error("Unknown material texture");return "url('assets/materials/"+kind+"-"+tone+".jpg')"}
function pieceSvg(symbol,material,id){const kind=symbol.toUpperCase(),side=symbol===kind?"white":"black",[hi,mid,lo,stroke]=pieces[material][side],shape=shapes[kind];let sheen="";
 if(material==="metal")sheen='<path d="M7 4L33 0L41 11L13 39L7 34Z" fill="#fff" opacity=".22"/><path d="M11 12L31 5L37 12L13 34Z" fill="#fff" opacity=".12"/>';
 if(material==="boxwood")for(let n=0;n<9;n++)sheen+=`<path d="M${7+n*4} 0 Q${11+n*4} 17 ${6+n*4} 48" fill="none" stroke="#51270c" stroke-width=".55" opacity=".18"/>`;
 if(material==="porcelain")sheen='<ellipse cx="19" cy="11" rx="4" ry="7" transform="rotate(20 19 11)" fill="#fff" opacity=".36"/><path d="M14 23Q17 21 20 19" stroke="#ffffff" stroke-width="1.3" opacity=".48" fill="none"/>';
 if(material==="stone"){let rnd=noise(symbol.charCodeAt(0)+81);for(let n=0;n<90;n++)sheen+=`<circle cx="${(rnd()*48).toFixed(1)}" cy="${(rnd()*44).toFixed(1)}" r="${(.25+rnd()*.45).toFixed(1)}" fill="#f9f4e4" opacity=".15"/>`}
 return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" class="piece" aria-hidden="true"><defs><linearGradient id="${id}g" x1="0%" x2="100%" y1="8%" y2="72%"><stop stop-color="${hi}"/><stop offset="${material==="metal"?".28":".38"}" stop-color="${mid}"/><stop offset=".7" stop-color="${lo}"/><stop offset=".89" stop-color="${mid}"/><stop offset="1" stop-color="${lo}"/></linearGradient><radialGradient id="${id}s"><stop stop-color="#0a0a08" stop-opacity=".46"/><stop offset="1" stop-color="#0a0a08" stop-opacity="0"/></radialGradient><clipPath id="${id}c"><path d="${shape}"/></clipPath></defs><ellipse cx="26" cy="43" rx="20" ry="4" fill="url(#${id}s)"/><path d="${shape}" fill="url(#${id}g)" stroke="${stroke}" stroke-width="1.1" stroke-linejoin="round"/><g clip-path="url(#${id}c)">${sheen}</g><path d="${profile[kind]}" fill="none" stroke="${stroke}" opacity=".78" stroke-width=".85" stroke-linecap="round"/><path d="M13 35Q24 33 35 35L37 38L40 40V43H8V40L11 38Z" fill="url(#${id}g)" stroke="${stroke}" stroke-width="1.1" stroke-linejoin="round"/><ellipse cx="24" cy="37" rx="12" ry="1.3" fill="${hi}" opacity=".66"/><path d="M10 41H38" stroke="${lo}" stroke-width=".7" opacity=".8"/></svg>`
}
const api={boards,pieces,files,ranks,fens,gridAxes,positions,darkSquare,fixtureUci,fixturePlan,texture,textureUrl,pieceSvg};
if(typeof module!=="undefined")module.exports=api;else root.TK=api;
})(globalThis);
