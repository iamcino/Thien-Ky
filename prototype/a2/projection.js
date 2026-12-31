"use strict";
// Camera projection shared by board, piece coordinates, and evidence.
// tilt is degrees away from overhead; far edge is 93% of the near edge.
(function(root){
 const FAR=.93;
 const RATIO=tilt=>Math.cos(tilt*Math.PI/180)*(1+FAR)/2;
 function project(col,row){
   const t=row/8, scale=FAR/(1-(1-FAR)*t);
   return {x:.5+(col/8-.5)*scale,y:(scale*(t-.5)+FAR/2)/((1+FAR)/2),scale};
 }
 function cell(col,row){
   const corners=[project(col,row),project(col+1,row),project(col+1,row+1),project(col,row+1)];
   const left=Math.min(...corners.map(p=>p.x)),right=Math.max(...corners.map(p=>p.x));
   const top=corners[0].y,bottom=corners[2].y,center=project(col+.5,row+.5);
   const polygon=corners.map(p=>((p.x-left)/(right-left)*100).toFixed(6)+"% "+((p.y-top)/(bottom-top)*100).toFixed(6)+"%").join(",");
   return {left,right,top,bottom,center,polygon};
 }
 const api={FAR,RATIO,project,cell};
 if(typeof module!=="undefined")module.exports=api;else root.TKProjection=api;
})(globalThis);
