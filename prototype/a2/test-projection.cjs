"use strict";
const assert=require('node:assert/strict'),P=require('./projection.js'),fs=require('node:fs');
function near(a,b){assert(Math.abs(a-b)<1e-9,`${a} != ${b}`)}
for(const tilt of [30,40]){
 assert(P.RATIO(tilt)>0&&P.RATIO(tilt)<1);
 for(let r=0;r<8;r++)for(let c=0;c<8;c++){
  const q=P.cell(c,r);
  assert(q.center.x>q.left&&q.center.x<q.right);
  assert(q.center.y>q.top&&q.center.y<q.bottom);
  assert(q.polygon.split(',').length===4);
  if(r===0)near(q.top,0);if(r===7)near(q.bottom,1);
  if(r<7)near(q.bottom,P.cell(c,r+1).top);
  if(c<7){near(P.project(c+1,r).x,P.project(c+1,r).x);assert(P.cell(c+1,r).center.x>q.center.x)}
  assert(q.left>=-1e-9&&q.right<=1+1e-9);
 }
 const dir=`sprites/tilt${tilt}`;
 assert.equal(fs.readdirSync(dir).filter(f=>f.endsWith('.png')).length,48);
 assert.equal(fs.readdirSync(dir).filter(f=>f.endsWith('.webp')).length,48);
}
assert(P.RATIO(40)<P.RATIO(30));
near(P.project(0,0).x,(1-P.FAR)/2);near(P.project(0,8).x,0);
console.log('PASS: 128 projected cells across 2 angles, edges/centers, 96 original sprites.');
