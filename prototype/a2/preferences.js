"use strict";
// Visual preferences only. Never serialize match state, commands, clocks, or data.
const TKPrefs=(()=>{
 const KEY="thien-ky.a2.appearance.v1";
 function defaults(contrast=false){return {version:1,lang:"vi",theme:"dark",board:"artisan",piece:"artisan",tilt:30,contrast:!!contrast}}
 function normalize(value,base=defaults()){
  if(!value||typeof value!=="object"||Array.isArray(value)||value.version!==1)return {...base};
  const pick=(key,allowed)=>allowed.includes(value[key])?value[key]:base[key];
  return {version:1,lang:pick("lang",["vi","en"]),theme:pick("theme",["dark","light"]),board:pick("board",["artisan","wood","marble","slate"]),piece:pick("piece",["artisan","boxwood","porcelain","metal","stone"]),tilt:pick("tilt",[30,40]),contrast:pick("contrast",[true,false])};
 }
 function decode(raw,base=defaults()){if(typeof raw!=="string"||raw.length>1024)return {...base};try{return normalize(JSON.parse(raw),base)}catch{return {...base}}}
 function read(storage,base=defaults()){try{return {value:decode(storage.getItem(KEY),base),available:true}}catch{return {value:{...base},available:false}}}
 function write(storage,value,base=defaults()){try{storage.setItem(KEY,JSON.stringify(normalize(value,base)));return true}catch{return false}}
 return Object.freeze({KEY,defaults,normalize,decode,read,write});
})();
if(typeof module!=="undefined")module.exports=TKPrefs;
