"use strict";
// Independently composed vector review plans, NOT browser screenshots.
// Same board and pieces as interactive prototype's materials.js.
const fs=require("fs"),path=require("path");
const TK=require("./materials.js");let seq=0; const spriteDir=path.join(__dirname,"sprites");const spriteCache=new Map();
const out=path.join(__dirname,"evidence");fs.mkdirSync(out,{recursive:true});
const c={bg:"#202020",sidebar:"#1c1c1c",panel:"#2b2b2b",raised:"#323232",line:"#525252",ink:"#ffffff",sub:"#c5c5c5",orange:"#ffaa32",fill:"#ff9500"};
const esc=s=>String(s).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;");
function rect(x,y,w,h,fill,r=8,stroke="none",sw=1){return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${fill}" rx="${r}" stroke="${stroke}" stroke-width="${sw}"/>`;}
function t(x,y,value,size=14,fill=c.ink,weight=400,font="DejaVu Sans",anchor="start"){return `<text x="${x}" y="${y}" font-family="${font}" font-size="${size}" font-weight="${weight}" fill="${fill}" text-anchor="${anchor}">${esc(value)}</text>`}
function line(x,y,w){return `<path d="M${x} ${y}h${w}" stroke="#4a4a4a" stroke-width="1"/>`}
function button(x,y,w,label,{active=false,fill=false}={}){return rect(x,y,w,44,fill?c.fill:c.raised,8,active?c.fill:"#787878")+t(x+w/2,y+27,label,13,fill?"#111":c.ink,600,"DejaVu Sans","middle")}
function svg(w,h,body){return `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><title>Thiên Kỳ A2 vector design review, not runtime screenshot</title>${body}</svg>`}
function tile(x,y,w,h,kind,tone){const data=Buffer.from(TK.texture(kind,tone)).toString("base64");return `<image x="${x}" y="${y}" width="${w}" height="${h}" preserveAspectRatio="none" xlink:href="data:image/svg+xml;base64,${data}"/>`}
function spriteName(sym,mat){return mat+"-"+(sym===sym.toUpperCase()?"white":"black")+"-"+sym.toUpperCase()+".png"}
function piece(x,y,w,sym,mat,h=w*1.45){let k=spriteName(sym,mat);if(!spriteCache.has(k))spriteCache.set(k,fs.readFileSync(path.join(spriteDir,k)).toString("base64"));return `<image x="${x}" y="${y}" width="${w}" height="${h}" preserveAspectRatio="xMidYMid meet" xlink:href="data:image/png;base64,${spriteCache.get(k)}"/>`}
function pieceIcon(x,y,w,sym,mat){return piece(x,y,w,sym,mat,w)}
function logo(x,y,size){return `<g transform="translate(${x} ${y}) scale(${size/48})" stroke="${c.orange}" fill="none"><rect x="3" y="3" width="42" height="42" rx="7" stroke-width="1.5"/><path d="M24 8v32M8 24h32M13 13h22v22H13z" stroke-width="1.2"/><path fill="${c.orange}" d="M24 9l7 9-7 6-7-6zm0 15 7 6-7 9-7-9z"/></g>`}
function header(w,mobile=false){let s=rect(0,0,w,64,c.sidebar,0)+logo(12,12,40)+t(64,32,"Thiên Kỳ",22,c.ink,600,"DejaVu Serif");if(!mobile)s+=t(64,49,"HẮC BẠCH · TRANH VƯƠNG",12,c.sub,400)+t(w-365,39,"A2  ·  Mẫu duyệt hình",13,c.sub)+button(w-198,10,82,"Menu");return s+button(w-108,10,44,"EN")+button(w-56,10,44,"☼")+line(0,63,w)}
function panel(x,y,w,h,title){return rect(x,y,w,h,c.panel,12,"#3f3f3f")+t(x+12,y+24,title,14,c.ink,600)}
function materials(x,y,w,boardM="wood",pieceM="boxwood",mobile=false){let s=panel(x,y,w,190,"Chất liệu bàn");const names=[["wood","Gỗ óc chó"],["marble","Cẩm thạch"],["slate","Đá phiến"]];for(let j=0;j<3;j++){const [kind,name]=names[j],yy=y+36+j*48;s+=rect(x+10,yy,w-20,44,c.raised,8,kind===boardM?c.fill:"#686868")+tile(x+18,yy+8,29,28,kind,"light")+t(x+55,yy+28,name,mobile?12:13,c.ink,500);if(kind===boardM)s+=t(x+w-24,yy+28,"✓",14,c.orange,700,"DejaVu Sans","end")}return s}
function piecesPanel(x,y,w,pieceM="boxwood",mobile=false){let s=panel(x,y,w,238,"Chất liệu quân");const names=[["boxwood","Hoàng dương"],["porcelain","Sứ trắng / đen"],["metal","Bạc / đồng"],["stone","Đá chạm"]];for(let j=0;j<4;j++){const [kind,name]=names[j],yy=y+36+j*48;s+=rect(x+10,yy,w-20,44,c.raised,8,kind===pieceM?c.fill:"#686868")+pieceIcon(x+14,yy+2,37,j%2?"k":"K",kind)+t(x+55,yy+28,name,mobile?12:13,c.ink,500);if(kind===pieceM)s+=t(x+w-24,yy+28,"✓",14,c.orange,700,"DejaVu Sans","end")}return s}
function board(x,y,w,kind,mat,orientation="white",selected=false){
 const b=TK.boards[kind],frame=w<420?10:16,foot=w<420?19:24,depth=w<420?12:20,topInset=w*.025,inner=w-2*frame,plane=inner*.76,top=y+frame,near=top+plane,outerH=frame+plane+foot+depth,outerNear=near+foot;
 const pt=(col,row)=>{const a=row/8,iw=inner*(.95+.05*a);return [x+w/2-iw/2+col*iw/8,top+a*plane]};
 let s=`<path d="M${x+topInset} ${y+depth+8} L${x+w-topInset} ${y+depth+8} L${x+w+5} ${outerNear+depth+8} L${x+5} ${outerNear+depth+8}Z" fill="#111" opacity=".55"/>`;
 const front=`M${x} ${outerNear}H${x+w}V${outerNear+depth}H${x}Z`;
 s+=`<path d="${front}" fill="${b.edge}" stroke="#211c17" stroke-width="1"/><path d="M${x+2} ${outerNear+2}H${x+w-2}" stroke="${b.highlight}" stroke-width="1.5" opacity=".75"/>`;
 // Top plane, visible sloping edges and frame wood grain clipped to trapezoid.
 const topPath=`M${x+topInset} ${y}L${x+w-topInset} ${y}L${x+w} ${outerNear}L${x} ${outerNear}Z`,cl="frame"+(++seq);
 s+=`<defs><clipPath id="${cl}"><path d="${topPath}"/></clipPath></defs><path d="${topPath}" fill="${b.frame}" stroke="${b.highlight}" stroke-width="2"/><g clip-path="url(#${cl})">${tile(x,y,w,outerNear-y,kind,"frame")}</g><path d="${topPath}" fill="none" stroke="${b.highlight}" stroke-width="1.5"/>`;
 const [files,ranks]=TK.gridAxes(orientation),map=TK.positions("opening"),label=kind==="marble"?"#17221e":"#fff2d9",positions=[];
 for(let row=0;row<8;row++)for(let col=0;col<8;col++){
   const pos=files[col]+ranks[row],poly=[pt(col,row),pt(col+1,row),pt(col+1,row+1),pt(col,row+1)],points=poly.map(p=>p.join(",")).join(" "),tone=TK.darkSquare(pos)?"dark":"light",clip="cell"+(++seq);
   const xs=poly.map(p=>p[0]),ys=poly.map(p=>p[1]),xx=Math.min(...xs),yy=Math.min(...ys),ww=Math.max(...xs)-xx,hh=Math.max(...ys)-yy,cx=poly.reduce((z,p)=>z+p[0]/4,0),cy=poly.reduce((z,p)=>z+p[1]/4,0);
   s+=`<defs><clipPath id="${clip}"><polygon points="${points}"/></clipPath></defs><g clip-path="url(#${clip})">${tile(xx,yy,ww,hh,kind,tone)}</g>`;
   if(selected&&pos==="e2")s+=`<polygon points="${points}" fill="none" stroke="#ffd36c" stroke-width="2.5"/>`;
   if(selected&&["e3","e4"].includes(pos))s+=`<ellipse cx="${cx}" cy="${cy}" rx="${ww*.105}" ry="${hh*.105}" fill="#1f5936" stroke="#fff3cf" stroke-width="1.5"/>`;
   positions.push({pos,cx,cy,ww,hh});
 }
 // Paint from back row to front. Base center sits at 65% of each projected square.
 for(const q of positions){if(map[q.pos]){const pawn=map[q.pos].toUpperCase()==="P";let size=q.ww*(pawn?1.04:1.08),anchor=q.cy+q.hh*(pawn?.05:.17);s+=piece(q.cx-size/2,anchor-size*1.17-(selected&&q.pos==="e2"?3:0),size,map[q.pos],mat)}}
 for(let row=0;row<8;row++){const a=pt(0,row+.5);s+=t(a[0]-8,a[1]+4,ranks[row],12,label,600,"DejaVu Sans","middle")}
 for(let col=0;col<8;col++){const a=pt(col+.5,8);s+=t(a[0],near+15,files[col],12,label,600,"DejaVu Sans","middle")}
 return {s,h:outerH+9,cell:inner/8};
}
function player(x,y,w,side,active=false){let s=rect(x,y,w,52,c.panel,8,active?c.fill:"#4a4a4a")+rect(x+10,y+8,36,36,side==="Trắng"?"#e6deca":"#263331",18,"#a6a397")+pieceIcon(x+12,y+8,34,side==="Trắng"?"K":"k","boxwood")+t(x+56,y+22,side,14,c.ink,600)+t(x+56,y+39,active?"Lượt Trắng · minh họa":"Đồng hồ mẫu",12,c.sub)+t(x+w-12,y+34,"05:00",22,c.ink,600,"DejaVu Sans Mono","end");return s}
function rightPanels(x,y,w){return panel(x,y,w,176,"Kỳ phổ")+t(x+w/2,y+81,"◈",28,c.orange,400,"DejaVu Sans","middle")+t(x+w/2,y+109,"Chưa có nước đi",14,c.ink,600,"DejaVu Sans","middle")+t(x+w/2,y+130,"Chờ Host xác nhận",12,c.sub,400,"DejaVu Sans","middle")+panel(x,y+188,w,104,"Quân đã ăn")+t(x+12,y+236,"Trắng",13,c.sub)+t(x+w-12,y+236,"0",14,c.ink,600,"DejaVu Sans","end")+line(x+12,y+245,w-24)+t(x+12,y+269,"Đen",13,c.sub)+t(x+w-12,y+269,"0",14,c.ink,600,"DejaVu Sans","end")+panel(x,y+304,w,196,"Luật & trạng thái")+t(x+12,y+354,"Cờ vua thường",14,c.ink)+t(x+12,y+379,"Hai người cùng máy",14,c.ink)+t(x+12,y+405,"5 + 3",14,c.sub)+button(x+12,y+440,w-24,"ⓘ Xem luật hòa")}
function desktop(w){const h=w===1280?940:1420,margin=24;let s=rect(0,0,w,h,c.bg,0)+header(w)+t(margin,88,"KỲ ĐÀI / CỜ VUA",12,c.orange,600)+t(margin,129,"Tranh vương",36,c.ink,400,"DejaVu Serif")+t(margin,154,"Bàn cờ là trung tâm. Mỗi nước đi có sức nặng.",14,c.sub)+rect(w-275,94,250,34,c.panel,8,"#5c5c5c")+t(w-150,116,"Mẫu tương tác · Không có Host",12,c.sub,400,"DejaVu Sans","middle");
 const leftW=w===1280?220:184,rightW=228;const stageW=w===1280?568:Math.min(560,w-margin*2-leftW-16),stageX=w===1280?margin+leftW+16+(w-margin*2-leftW-rightW-32-stageW)/2:margin+leftW+16+(w-margin*2-leftW-16-stageW)/2;const y=176;
 s+=materials(margin,y,leftW)+piecesPanel(margin,y+202,leftW)+panel(margin,y+452,leftW,160,"Góc nhìn")+button(margin+10,y+488,leftW-20,"Đảo bàn")+button(margin+10,y+540,leftW-20,"Cảnh: Khai cuộc");
 s+=player(stageX,y,stageW,"Đen");
 const bo=board(stageX,y+82,stageW,"wood","boxwood","white",true);s+=bo.s+player(stageX,y+82+bo.h+8,stageW,"Trắng",true);
 const statusY=y+82+bo.h+84;s+=t(stageX,statusY,"●",14,c.orange)+t(stageX+20,statusY,"Chọn ô được đánh dấu. Chưa gửi Host.",13,c.sub);
 let btnY=statusY+12; if(btnY+44<h)s+=button(stageX,btnY,(stageW-16)/3,"Đảo bàn")+button(stageX+(stageW-16)/3+8,btnY,(stageW-16)/3,"Chất liệu")+button(stageX+2*(stageW-16)/3+16,btnY,(stageW-16)/3,"Dấu kết quả");
 if(w===1280)s+=rightPanels(w-margin-rightW,y,rightW);else s+=rightPanels(stageX,statusY+72,stageW);
 s+=t(margin,h-12,"A2 · Mesh 2.5D dựng vật liệu · Bản vẽ duyệt hình, không phải ảnh chạy app",12,c.sub);
 return svg(w,h,s)}
function mobile(w){const margin=8,content=w-16,h=1220+(w===320?200:0);let s=rect(0,0,w,h,c.bg,0)+header(w,true)+t(12,86,"KỲ ĐÀI / CỜ VUA",12,c.orange,600)+t(12,123,"Tranh vương",28,c.ink,400,"DejaVu Serif")+t(12,145,"Mẫu tương tác · Không có Host",12,c.sub)+player(margin,160,content,"Đen");
 const bo=board(margin,238,content,"wood","boxwood","white",true);s+=bo.s+player(margin,238+bo.h+8,content,"Trắng",true);let y=238+bo.h+82;
 s+=t(8,y,"Chọn ô được đánh dấu. Chưa gửi Host.",12,c.sub);y+=10;s+=button(8,y,(content-16)/3,"Đảo bàn")+button(8+(content-16)/3+8,y,(content-16)/3,"Chất liệu")+button(8+2*(content-16)/3+16,y,(content-16)/3,"Kết quả");y+=64;s+=t(8,y,"Chọn nước mẫu bằng danh sách",12,c.sub);y+=10;s+=button(8,y,content-102,"e2 → e4")+button(w-94,y,86,"Xem nước");y+=56;
 if(w===320){s+=materials(8,y,content)+piecesPanel(8,y+202,content);y+=452;}else{const pw=(content-8)/2;s+=materials(8,y,pw,"wood","boxwood",true)+piecesPanel(8+pw+8,y,pw,"boxwood",true);y+=250;}
 s+=panel(8,y,content,134,"Kỳ phổ")+t(w/2,y+74,"Chưa có nước đi",14,c.ink,600,"DejaVu Sans","middle")+t(w/2,y+96,"Chờ Host xác nhận",12,c.sub,400,"DejaVu Sans","middle")+t(8,y+164,"A2 · Bản vẽ vector, chưa chạy trên điện thoại",12,c.sub);
 return svg(w,Math.max(h,y+180),s)}
function matrix(){const w=1260,h=870,x0=180,y0=130,cw=255,ch=228;let s=rect(0,0,w,h,c.bg,0)+t(32,52,"Thiên Kỳ  /  Phòng vật liệu",30,c.ink,400,"DejaVu Serif")+t(32,80,"3 vật liệu bàn × 4 vật liệu quân. Không thay silhouette hay luật.",14,c.sub);
 const names=[["boxwood","Hoàng dương"],["porcelain","Sứ trắng / đen"],["metal","Bạc / đồng"],["stone","Đá chạm"]],rows=[["wood","Gỗ óc chó"],["marble","Cẩm thạch"],["slate","Đá phiến"]];
 for(let i=0;i<names.length;i++)s+=t(x0+i*cw+cw/2,115,names[i][1],15,c.ink,600,"DejaVu Sans","middle");
 for(let j=0;j<rows.length;j++){s+=t(30,y0+j*ch+92,rows[j][1],15,c.orange,600);for(let i=0;i<names.length;i++){const x=x0+i*cw+9,y=y0+j*ch+8,kind=rows[j][0],mat=names[i][0];s+=rect(x,y,cw-18,ch-22,TK.boards[kind].edge,10)+rect(x+3,y+3,cw-24,ch-28,TK.boards[kind].frame,7);const tw=(cw-38)/3,th=(ch-44)/2;for(let row=0;row<2;row++)for(let col=0;col<3;col++){const xx=x+10+col*tw,yy=y+12+row*th;s+=tile(xx,yy,tw,th,kind,(row+col)%2?"dark":"light")+piece(xx+(tw-68)/2,yy+th-98,68,(row?["n","b","p"]:["K","Q","R"])[col],mat)}}}
 return svg(w,h,s+t(30,h-16,"A2 · Mesh quay / đùn khối · Nguồn sáng trên trái, bóng đổ xuống phải · Không ảnh ngoài",13,c.sub))}
for(const w of [1280,844,390,320])fs.writeFileSync(path.join(out,"layout-"+w+".svg"),w>=641?desktop(w):mobile(w));
fs.writeFileSync(path.join(out,"material-matrix.svg"),matrix());
