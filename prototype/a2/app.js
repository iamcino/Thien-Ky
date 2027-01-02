"use strict";
// No rules engine, no network, no match persistence. Only visual fixtures.
const VI={brand:"Thiên Kỳ",tagline:"HẮC BẠCH · TRANH VƯƠNG",eyebrow:"KỲ ĐÀI / CỜ VUA",heading:"Tranh vương",subtitle:"Bàn cờ là trung tâm. Mỗi nước đi có sức nặng.",demo:"Mẫu tương tác · Không có Host",boardMat:"Chất liệu bàn",pieceMat:"Chất liệu quân",view:"Góc nhìn",flip:"Đảo bàn",fixture:"Cảnh kiểm tra",opening:"Khai cuộc",promotion:"Phong cấp",fixtureNote:"Nước gợi ý chỉ là fixture A2; không phải nước do Host xác nhận.",clockDemo:"Đồng hồ mẫu",turn:"Lượt Trắng · minh họa",history:"Kỳ phổ",empty:"Chưa có nước đi",emptyDetail:"Khi Host kết nối, nước đã xác nhận sẽ hiện tại đây.",capture:"Quân đã ăn",white:"Trắng",black:"Đen",rules:"Luật & trạng thái",variant:"Thể thức",standard:"Cờ vua thường",mode:"Chế độ",local:"Hai người cùng máy",time:"Thời gian",rulesInfo:"ⓘ Xem luật hòa",next:"Bước tiếp theo",hostNote:"Kết nối giao ước A1 sau khi B duyệt. Không tự đi máy, không tự chấm thắng thua.",menuHeading:"Chọn kỳ cuộc",menuSub:"Một bàn cờ, nhiều cách rèn thế.",menuNote:"Các mục chỉ trình bày bố cục. Chơi nhanh mở lại mẫu bàn cờ, không tạo ván thật.",pickPromotion:"Chọn quân phong cấp",notCommitted:"Chỉ xem lệnh UCI mẫu, chưa commit nước.",cancel:"Hủy",close:"Đóng",ruleDetail:"Ba lần lặp hoặc 50 nước là quyền yêu cầu hòa; năm lần lặp hoặc 75 nước là hòa tự động. Host quyết định kết quả hợp lệ.",alternative:"Chọn nước mẫu bằng danh sách",choose:"Xem nước",wood:"Gỗ óc chó",marble:"Cẩm thạch",slate:"Đá phiến",boxwood:"Gỗ hoàng dương",porcelain:"Sứ trắng / đen",metal:"Bạc / đồng",stone:"Đá chạm",K:"Vua",Q:"Hậu",R:"Xe",B:"Tượng",N:"Mã",P:"Tốt",selectOpening:"Chọn quân e2 để xem nước mẫu.",selectPromotion:"Chọn quân a7 để xem bốn lựa chọn phong cấp.",chooseTarget:"Chọn ô được đánh dấu. Chưa gửi Host.",invalid:"Chỉ có nước được đánh dấu trong mẫu này.",candidate:"Lệnh UCI mẫu",notSent:"Chưa gửi Host.",quick:"Chơi nhanh",machine:"Đấu với máy",localMode:"Hai người cùng máy",puzzle:"Cờ thế",profile:"Hồ sơ",settings:"Cài đặt",quickDesc:"Mở mẫu bàn cờ hiện tại",machineDesc:"Chọn màu và cấp độ",localDesc:"Hai ghế tại một máy",puzzleDesc:"Khám phá thế cờ",profileDesc:"Tiến bộ của bạn",settingsDesc:"Giao diện và âm thanh"};
const EN={brand:"Celestial Chess",tagline:"BLACK & WHITE · CONTEST FOR THE CROWN",eyebrow:"CHESS HALL / CHESS",heading:"Contest for the crown",subtitle:"The board comes first. Every move has weight.",demo:"Interaction preview · No Host",boardMat:"Board material",pieceMat:"Piece material",view:"View",flip:"Flip board",fixture:"Test scene",opening:"Opening",promotion:"Promotion",fixtureNote:"Highlighted moves are A2 fixtures, not Host-confirmed legal moves.",clockDemo:"Sample clock",turn:"White to move · sample",history:"Move history",empty:"No moves yet",emptyDetail:"Confirmed moves will appear when the Host is connected.",capture:"Captured pieces",white:"White",black:"Black",rules:"Rules & status",variant:"Variant",standard:"Standard chess",mode:"Mode",local:"Two players on one device",time:"Time",rulesInfo:"ⓘ Draw rules",next:"Next step",hostNote:"Connect the A1 contract after Team B review. No simulated engine moves or results.",menuHeading:"Choose a game",menuSub:"One board, many ways to practise.",menuNote:"These are layout samples. Quick play reopens the board preview, not a real match.",pickPromotion:"Choose promotion piece",notCommitted:"Preview a UCI command; no move is committed.",cancel:"Cancel",close:"Close",ruleDetail:"Threefold repetition and 50 moves can be claimed; fivefold and 75 moves are automatic draws. The Host adjudicates legal results.",alternative:"Select fixture move from list",choose:"Preview move",wood:"Walnut",marble:"Marble",slate:"Slate",boxwood:"Boxwood",porcelain:"Porcelain",metal:"Silver / bronze",stone:"Carved stone",K:"King",Q:"Queen",R:"Rook",B:"Bishop",N:"Knight",P:"Pawn",selectOpening:"Select e2 to see the sample moves.",selectPromotion:"Select a7 to preview four promotion choices.",chooseTarget:"Choose a marked square. Nothing sent to Host.",invalid:"Only marked moves exist in this preview.",candidate:"Sample UCI command",notSent:"Not sent to Host.",quick:"Quick play",machine:"Play vs computer",localMode:"Two players on one device",puzzle:"Puzzles",profile:"Profile",settings:"Settings",quickDesc:"Open the current board preview",machineDesc:"Choose side and level",localDesc:"Two seats on one device",puzzleDesc:"Explore positions",profileDesc:"Your progress",settingsDesc:"Appearance and sound"};
Object.assign(VI,{menu:"Menu",materials:"Chất liệu",resultDemo:"Dấu kết quả",resultNote:"Mẫu hình ảnh, chưa phải kết quả ván.",resultType:"Trạng thái mẫu",win:"Thắng",loss:"Thua",draw:"Hòa",winReason:"Lý do mẫu: chiếu hết.",lossReason:"Lý do mẫu: hết giờ.",drawReason:"Lý do mẫu: hòa do thỏa thuận.",setupNote:"Chỉ duyệt bố cục và lựa chọn. Không khởi động ván thật.",side:"Màu quân",difficulty:"Độ khó",easy:"Dễ",medium:"Vừa",hard:"Khó",autoNote:"Auto: Đang làm quen, chưa có điểm.",noClock:"Không đồng hồ",previewBoard:"Duyệt bàn cờ",emptySquare:"Ô trống",available:"Nước mẫu",ai:"Máy",you:"Bạn",machineFirst:"Máy Trắng đi trước · chờ Host",learn:"Đang làm quen",waiting:"Chờ Host",puzzleNote:"Danh mục cờ thế sẽ dùng giao ước riêng; chưa nhập thế thật.",profileNote:"Chưa có ván thật hoặc dữ liệu hồ sơ. Không tính Elo.",settingsNote:"Chọn chất liệu bàn và quân trong bản duyệt. Âm thanh chưa có."});
Object.assign(EN,{menu:"Menu",materials:"Materials",resultDemo:"Result seal",resultNote:"Visual example, not a game result.",resultType:"Sample state",win:"Win",loss:"Loss",draw:"Draw",winReason:"Sample reason: checkmate.",lossReason:"Sample reason: flag fall.",drawReason:"Sample reason: draw by agreement.",setupNote:"Review layout and selections only. No real match is started.",side:"Side",difficulty:"Difficulty",easy:"Easy",medium:"Medium",hard:"Hard",autoNote:"Auto: Getting acquainted; no rating yet.",noClock:"No clock",previewBoard:"Preview board",emptySquare:"Empty square",available:"Sample move",ai:"Computer",you:"You",machineFirst:"Computer plays White first · waiting for Host",learn:"Getting acquainted",waiting:"Waiting for Host",puzzleNote:"Puzzles use a separate contract; no real position has been imported.",profileNote:"No real games or player data. No Elo calculated.",settingsNote:"Choose board and pieces in the design preview. Audio is not included."});
Object.assign(VI,{tilt:"Độ nghiêng",tilt30:"30° · tự nhiên",tilt40:"40° · sâu hơn"});
Object.assign(EN,{tilt:"Board tilt",tilt30:"30° · natural",tilt40:"40° · deeper"});
Object.assign(VI,{sovereign:"Thiên Vương",sovereignNote:"Thiên Vương: máy chơi hết sức, không nhường và không điều chỉnh theo sức người chơi."});
Object.assign(EN,{sovereign:"Sovereign",sovereignNote:"Celestial Sovereign: plays at full strength, without deliberately holding back or adjusting to the player’s strength."});
Object.assign(VI,{gameInfo:"Thông tin ván"});Object.assign(EN,{gameInfo:"Game info"});
Object.assign(VI,{pieceContrast:"Tăng tương phản viền quân",contrastNote:"Viền nhẹ giúp nhìn rõ quân khi màu gần giống bàn."});
Object.assign(EN,{pieceContrast:"Enhance piece edges",contrastNote:"A subtle edge improves visibility against similarly coloured squares."});
Object.assign(VI,{resetAppearance:"Khôi phục giao diện",prefsStored:"Lưu tùy chọn trên trình duyệt này.",prefsSession:"Tùy chọn chỉ có hiệu lực trong phiên này.",quickDesc:"Mở mẫu bàn cờ hiện tại",settingsDesc:"Chất liệu, góc nhìn và giao diện"});
Object.assign(EN,{resetAppearance:"Reset appearance",prefsStored:"Appearance saved in this browser.",prefsSession:"Appearance applies to this session only.",quickDesc:"Open the current board preview",settingsDesc:"Materials, camera and appearance"});
Object.assign(VI,{captureScene:"Mã bắt quân",castleScene:"Nhập thành",enpassantScene:"Bắt tốt qua đường",selectCapture:"Chọn mã c3 để xem chuyển động bắt quân.",selectCastle:"Chọn vua e1 rồi g1 hoặc c1 để xem nhập thành.",selectEnpassant:"Chọn tốt e5 rồi d6 để xem bắt tốt qua đường.",motionSample:"Chuyển động mẫu, không phải nước đã xác nhận.",motionReduced:"Giảm chuyển động: chỉ hiện lệnh mẫu."});
Object.assign(EN,{captureScene:"Knight capture",castleScene:"Castling",enpassantScene:"En passant",selectCapture:"Select the knight on c3 to preview a capture.",selectCastle:"Select the king on e1, then g1 or c1, to preview castling.",selectEnpassant:"Select the pawn on e5, then d6, to preview en passant.",motionSample:"Sample animation, not a confirmed move.",motionReduced:"Reduced motion: command preview only."});
Object.assign(VI,{keyboardGuide:"Bàn phím: phím mũi tên di chuyển; Home/End tới đầu/cuối hàng; Ctrl+Home/End tới góc đầu/cuối bàn; Enter hoặc Space chọn; Esc hủy."});
Object.assign(EN,{keyboardGuide:"Keyboard: arrows navigate; Home/End jump to row start/end; Ctrl+Home/End jump to board corners; Enter or Space selects; Esc cancels."});
Object.assign(VI,{appearance:"Giao diện",appearanceNote:"Thay đổi áp dụng ngay, không thay đổi ván mẫu.",shell:"Hiển thị",themeLabel:"Chủ đề",languageLabel:"Ngôn ngữ",themeDark:"Tối",themeLight:"Sáng",themeSwitch:"Đổi chủ đề",languageSwitch:"Đổi ngôn ngữ",fixtureSelect:"Chọn cảnh mẫu",settingsDesc:"Chất liệu, góc nhìn, chủ đề và ngôn ngữ"});
Object.assign(EN,{appearance:"Appearance",appearanceNote:"Changes apply immediately without changing the sample game.",shell:"Display",themeLabel:"Theme",languageLabel:"Language",themeDark:"Dark",themeLight:"Light",themeSwitch:"Change theme",languageSwitch:"Change language",fixtureSelect:"Choose sample scene",settingsDesc:"Materials, view, theme and language"});
Object.assign(VI,{artisan:"Nghệ nhân · Artisan"});Object.assign(EN,{artisan:"Artisan"});
const $=id=>document.getElementById(id);
const prefDefaults=()=>TKPrefs.defaults(!!window.matchMedia?.("(prefers-contrast: more)")?.matches);
let prefStorage=null;try{prefStorage=window.localStorage}catch{}
const prefRead=TKPrefs.read(prefStorage,prefDefaults());let prefsAvailable=prefRead.available;

const state={...prefRead.value,orientation:"white",scene:"opening",selected:null,active:"e2",candidate:null,mode:"local",side:"white",level:"medium",clock:"5 + 3",setupMode:"local"};
const tr=k=>(state.lang==="vi"?VI:EN)[k]||k;
function prefMessage(){$("prefsStatus").textContent=tr(prefsAvailable?"prefsStored":"prefsSession")}
function savePrefs(){prefsAvailable=TKPrefs.write(prefStorage,{version:1,lang:state.lang,theme:state.theme,board:state.board,piece:state.piece,tilt:state.tilt,contrast:state.contrast},prefDefaults());prefMessage()}
function applyTheme(){
 document.documentElement.dataset.theme=state.theme;
 $("theme").textContent=tr(state.theme==="dark"?"themeDark":"themeLight");
 $("theme").setAttribute("aria-label",tr("themeSwitch")+": "+$("theme").textContent);
}
function syncTilt(){for(const o of $("tilt").querySelectorAll("option")){o.selected=Number(o.value)===state.tilt;if(o.selected)o.setAttribute("selected","");else o.removeAttribute("selected")}}

const {files,ranks,fens:fixture,boards,pieces,fixtureUci,darkSquare}=TK;
const artisanNarrow=window.matchMedia?.("(max-width: 640px)");
const mobileArtisan=(tilt,material)=>material==="artisan"&&tilt===40&&!!artisanNarrow?.matches;
function spriteUrl(tilt,material,side,kind){return (material==="artisan"?"artisan/":"")+"sprites/tilt"+tilt+"/"+material+"-"+side+"-"+kind+".webp";}
function pieceSvg(symbol){const side=symbol===symbol.toUpperCase()?"white":"black";return '<img class="piece" data-piece="'+symbol.toUpperCase()+'" aria-hidden="true" alt="" draggable="false" src="'+spriteUrl(state.tilt,state.piece,side,symbol.toUpperCase())+'">';}
function positions(){return TK.positions(state.scene);}
function gridAxes(){return TK.gridAxes(state.orientation);}
const materialCache=new Map();
function texture(kind,tone){const key=kind+":"+tone;if(!materialCache.has(key))materialCache.set(key,TK.textureUrl(kind,tone));return materialCache.get(key)}
function setMaterials(){
 for(const [id,items,key] of [["boards",Object.keys(boards),"board"],["pieces",Object.keys(pieces),"piece"]]){
  const parent=$(id);parent.replaceChildren();
  for(const name of items){const b=document.createElement("button");b.type="button";b.className="material";b.dataset.value=name;b.setAttribute("aria-pressed",String(state[key]===name));
   b.innerHTML=`<span class="swatch ${name}" aria-hidden="true"></span><span></span>`;
   const sw=b.firstChild;
   if(key==="board"){
     sw.classList.add("real-board-swatch");for(const tone of ["light","dark"]){const tile=document.createElement("span");tile.className="tile-chip";tile.style.backgroundColor=boards[name][tone];tile.style.backgroundImage=texture(name,tone);sw.append(tile);}
   }else{
     sw.classList.add("real-piece-swatch");for(const side of ["white","black"]){const sample=document.createElement("span");sample.className="sample-chip "+side;const img=document.createElement("img");img.alt="";img.src=spriteUrl(30,name,side,"K");img.loading="lazy";sample.append(img);sw.append(sample);}
   }
   b.lastChild.textContent=tr(name);
   b.onclick=()=>{state[key]=name;savePrefs();setMaterials();renderBoard();parent.querySelector('[data-value="'+name+'"]').focus();};parent.append(b);}
 }
 const board=$("boardWrap"),m=boards[state.board];board.dataset.board=state.board;board.dataset.piece=state.piece;board.dataset.contrast=String(state.contrast);$("pieceContrast").setAttribute("aria-pressed",String(state.contrast));
 for(const [k,v] of Object.entries({"--frame":m.frame,"--frame-hi":m.highlight,"--frame-low":m.edge,"--light":m.light,"--dark":m.dark,"--lift":"-"+pieces[state.piece].lift+"%","--light-texture":texture(state.board,"light"),"--dark-texture":texture(state.board,"dark"),"--frame-texture":texture(state.board,"frame")}))board.style.setProperty(k,v);
}

const baseFractions={K:.53,Q:.48,R:.39,B:.43,N:.45,P:.315};
const spriteWidth=kind=>state.piece==="artisan"?TKArtisan.width*(mobileArtisan(state.tilt,state.piece)?1:TKArtisan.viewScale[state.tilt]):TKSpriteSizes[state.tilt][kind];
const baseFraction=kind=>state.piece==="artisan"?TKArtisan.baseFraction:baseFractions[kind];
const hitMask=(side,kind)=>(state.piece==="artisan"?TKArtisan.masks:TKHitMasks)[state.tilt+"-"+side+"-"+kind];
const motionProfiles={artisan:{duration:390,lift:3.5,glide:"cubic-bezier(.22,.65,.25,1)",bounce:.5},boxwood:{duration:330,lift:5,glide:"cubic-bezier(.25,.75,.3,1)",bounce:1.5},porcelain:{duration:380,lift:4,glide:"cubic-bezier(.22,.72,.25,1)",bounce:.8},metal:{duration:400,lift:3,glide:"cubic-bezier(.2,.62,.22,1)",bounce:.5},stone:{duration:440,lift:2.5,glide:"cubic-bezier(.22,.55,.22,1)",bounce:.25}};
let boardGeneration=0,activeMotion=null;
// Persistent nodes for the current scene/apparent geometry. Only a structural
// render replaces them; selection, keyboard focus and commands patch in place.
const boardCells=new Map();
function syncSelection(focus=false){
 cancelMotion();
 const f=fixture[state.scene];
 for(const [pos,{button,body,hit,shadow,label}] of boardCells){
  const selected=state.selected===pos,target=state.selected===f.from&&f.to.includes(pos);
  const available=label+(target?", "+tr("available"):"");
  if(button.getAttribute("aria-label")!==available)button.setAttribute("aria-label",available);
  if(button.getAttribute("aria-selected")!==String(selected))button.setAttribute("aria-selected",String(selected));
  if(button.classList.contains("target")!==target)button.classList.toggle("target",target);
  const tab=state.active===pos?0:-1;
  if(button.getAttribute("tabindex")!==String(tab))button.tabIndex=tab;
  for(const el of [body,hit,shadow])if(el&&el.classList.contains("selected")!==selected)el.classList.toggle("selected",selected);
 }
 if(focus)boardCells.get(state.active)?.button.focus();
}
function renderBoard(focus=false){
 cancelMotion();++boardGeneration;
 const [x,y]=gridAxes(),p=positions(),f=fixture[state.scene];
 $("rankLabels").innerHTML=y.map((r,i)=>{const edge=TKProjection.project(0,i+.5);return '<span style="top:'+edge.y*100+'%;left:calc('+edge.x*100+'% - var(--rank-offset))">'+r+'</span>';}).join("");$("fileLabels").innerHTML=x.map(c=>"<span>"+c+"</span>").join("");
 const b=$("board");boardCells.clear();b.replaceChildren();b.style.setProperty("--plane-ratio",String(TKProjection.RATIO(state.tilt)));
 const shadows=document.createElement("div");shadows.className="projected-shadows";shadows.setAttribute("aria-hidden","true");
 const layer=document.createElement("div");layer.className="projected-pieces";layer.setAttribute("aria-hidden","true");
 const hits=document.createElement("div");hits.className="piece-hits";hits.setAttribute("aria-hidden","true");
 // At mobile/deep tilt, retain the exact original sculpt and scale it
 // uniformly. A narrow center-priority region ensures that a tall piece's
 // overhang cannot steal a tap aimed at the neighboring physical square.
 // Outside that region the silhouette layer continues to own piece hits.
 const deepTouch=mobileArtisan(state.tilt,state.piece),centers=deepTouch?document.createElement("div"):null;
 if(centers){centers.className="square-center-hits";centers.setAttribute("aria-hidden","true");}
 for(const r of y){const ri=y.indexOf(r),row=document.createElement("div");row.className="board-row";row.setAttribute("role","row");for(const c of x){const ci=x.indexOf(c),pos=c+r,symbol=p[pos],btn=document.createElement("button");btn.type="button";btn.className="square"+(darkSquare(pos)?" dark":"");
  const q=TKProjection.cell(ci,ri);btn.style.left=q.left*100+"%";btn.style.top=q.top*100+"%";btn.style.width=(q.right-q.left)*100+"%";btn.style.height=(q.bottom-q.top)*100+"%";btn.style.clipPath="polygon("+q.polygon+")";btn.style.setProperty("--center-x",(q.center.x-q.left)/(q.right-q.left)*100+"%");btn.style.setProperty("--center-y",(q.center.y-q.top)/(q.bottom-q.top)*100+"%");btn.style.setProperty("--tile-x",ci*100/7+"%");btn.style.setProperty("--tile-y",ri*100/7+"%");
  btn.dataset.square=pos;btn.style.zIndex=String(y.indexOf(r)+1);btn.setAttribute("role","gridcell");const label=pos+", "+(symbol?tr(symbol===symbol.toUpperCase()?"white":"black")+" "+tr(symbol.toUpperCase()):tr("emptySquare"));btn.setAttribute("aria-label",label+(state.selected===f.from&&f.to.includes(pos)?", "+tr("available"):""));btn.setAttribute("aria-selected",String(state.selected===pos));btn.tabIndex=state.active===pos?0:-1;
  let hit=null,body=null,shadow=null;
  if(symbol){
   btn.dataset.kind=symbol.toUpperCase()==="P"?"pawn":"officer";
   const side=symbol===symbol.toUpperCase()?"white":"black",kind=symbol.toUpperCase(),img=document.createElement("img");
   img.className="projected-piece"+(state.selected===pos?" selected":"");img.dataset.pos=pos;img.dataset.side=side;img.alt="";img.draggable=false;
   body=img;img.src=spriteUrl(state.tilt,state.piece,side,kind);
   img.style.left=q.center.x*100+"%";img.style.top=q.center.y*100+"%";img.style.width=q.center.scale/8*spriteWidth(kind)+"%";
   img.style.zIndex=String(ri+1);layer.append(img);
   hit=document.createElement("span");hit.className="piece-hit"+(state.selected===pos?" selected":"");
   hit.dataset.pos=pos;hit.style.left=img.style.left;hit.style.top=img.style.top;hit.style.width=img.style.width;
   hit.style.zIndex=String(ri+1);hit.style.clipPath=hitMask(side,kind);hits.append(hit);
   const shade=document.createElement("span");shade.className="projected-shadow"+(state.selected===pos?" selected":"");shade.dataset.pos=pos;
   shade.style.left=img.style.left;shade.style.top=img.style.top;
   const base=q.center.scale/8*spriteWidth(kind)*baseFraction(kind);
   shade.style.width=base*1.72+"%";
   shade.style.height=base*.88/TKProjection.RATIO(state.tilt)*Math.cos(state.tilt*Math.PI/180)+"%";
   shadow=shade;shadows.append(shade);
  }if(state.selected===f.from&&f.to.includes(pos))btn.classList.add("target");
  btn.onclick=()=>{state.active=pos;choose(pos);};btn.onkeydown=e=>navigate(e,c,r);btn.draggable=pos===f.from;
  btn.ondragstart=e=>{e.dataTransfer.setData("text/plain",pos);e.dataTransfer.effectAllowed="move";state.selected=pos;state.active=pos;state.candidate=null;syncSelection();updateSelection();};btn.ondragend=()=>{if(!state.candidate&&!$("promotion").open){syncSelection(true);updateSelection()}};btn.ondragover=e=>{if(f.to.includes(pos))e.preventDefault();};btn.ondrop=e=>{e.preventDefault();if(e.dataTransfer.getData("text/plain")===f.from){state.selected=f.from;state.active=pos;choose(pos);}};
  const wirePointer=el=>{
   el.onclick=btn.onclick;el.draggable=btn.draggable;el.ondragstart=btn.ondragstart;el.ondragend=btn.ondragend;
   el.ondragover=btn.ondragover;el.ondrop=btn.ondrop;
   el.onpointerenter=()=>btn.classList.add("piece-hover");el.onpointerleave=()=>btn.classList.remove("piece-hover");
  };
  if(hit)wirePointer(hit);
  if(centers){
   const center=document.createElement("span");center.className="square-center-hit";center.dataset.pos=pos;
   center.style.left=q.center.x*100+"%";center.style.top=q.center.y*100+"%";
   center.style.width=(q.right-q.left)*32+"%";center.style.height=(q.bottom-q.top)*32+"%";
   wirePointer(center);centers.append(center);
  }
  boardCells.set(pos,{button:btn,body,hit,shadow,label});row.append(btn);
 }b.append(row);}
 b.append(shadows,layer,hits);if(centers)b.append(centers);
 const top=state.orientation==="white"?"black":"white",bottom=state.orientation;
 for(const [prefix,side] of [["top",top],["bottom",bottom]]){
   $(prefix+"Name").textContent=tr(side)+(state.mode==="machine"?" · "+tr(side===state.side?"you":"ai"):"");
   $(prefix+"Avatar").className="avatar "+side+"-avatar";$(prefix+"Avatar").innerHTML='<span aria-hidden="true" class="avatar-piece"><img alt="" src="'+spriteUrl(30,state.piece,side,"K")+'"></span>';
   $(prefix+"Turn").textContent=side==="white"?(state.mode==="machine"&&state.side==="black"?tr("machineFirst"):tr("turn")):tr("clockDemo");$(prefix+"Player").classList.toggle("turn-active",side==="white");
   $(prefix+"Time").textContent=state.clock==="none"?"∅":state.clock==="10 + 0"?"10:00":"05:00";
 }
 $("matchMode").textContent=tr(state.mode==="machine"?"machine":"local")+(state.mode==="machine"?" · "+(state.level==="auto"?"Auto · "+tr("learn"):tr(state.level)):"");
 $("matchClock").textContent=state.clock==="none"?tr("noClock"):state.clock;
 if(focus)b.querySelector('[data-square="'+state.active+'"]')?.focus();
}
function navigate(e,c,r){
 const [x,y]=gridAxes(),dx=e.key==="ArrowLeft"?-1:e.key==="ArrowRight"?1:0,dy=e.key==="ArrowUp"?-1:e.key==="ArrowDown"?1:0;
 if(e.key==="Escape"){e.preventDefault();state.selected=null;state.candidate=null;syncSelection(true);updateSelection();return;}
 if(e.altKey||e.metaKey||e.shiftKey)return;
 if(e.key==="Home"||e.key==="End"){e.preventDefault();const edge=e.key==="Home"?0:7;state.active=x[edge]+(e.ctrlKey?y[edge]:r);syncSelection(true);return}
 if(!dx&&!dy||e.ctrlKey)return;e.preventDefault();const f=x[x.indexOf(c)+dx],rank=y[y.indexOf(r)+dy];if(f&&rank){state.active=f+rank;syncSelection(true);}
}
function candidate(move){const validated=fixtureUci(state.scene,move.slice(0,2),move.slice(2,4),move.slice(4));if(!validated)return;state.candidate=validated;state.selected=null;syncSelection(true);updateSelection();animateFixture(validated);}
// Purely visual, cancellable choreography over an immutable fixture. All
// transient nodes live outside the semantic squares and never get data-pos.
const LAND="translate(-50%,-80.74648%)";
function cancelMotion(){
 const m=activeMotion;if(!m)return;activeMotion=null;
 m.ended=true;for(const a of m.animations){try{a.cancel()}catch{}}
 for(const n of m.clones)n.remove();
 for(const [n,visibility,pointer] of m.originals){n.style.visibility=visibility;n.style.pointerEvents=pointer}
 if(m.board.dataset.motionPhase)m.board.removeAttribute("data-motion-phase");
}
function animateFixture(uci){
 const plan=TK.fixturePlan(state.scene,uci),b=$("board");
 if(!plan||window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches)return;
 const find=(cls,pos)=>b.querySelector("."+cls+'[data-pos="'+pos+'"]');
 if(!plan.moves.every(x=>find("projected-piece",x.from)&&find("projected-shadow",x.from))||typeof find("projected-piece",plan.moves[0].from).animate!=="function")return;
 cancelMotion();
 const m={board:b,animations:[],clones:[],originals:[],ended:false,gen:boardGeneration};
 activeMotion=m;b.dataset.motionPhase="flight";
 const alive=()=>activeMotion===m&&!m.ended&&boardGeneration===m.gen;
 const [files,ranks]=gridAxes(),mat=motionProfiles[state.piece];
 const point=sq=>TKProjection.project(files.indexOf(sq[0])+.5,ranks.indexOf(sq[1])+.5);
 const hide=n=>{if(!n)return;m.originals.push([n,n.style.visibility,n.style.pointerEvents]);n.style.visibility="hidden";n.style.pointerEvents="none"};
 const clone=(n,cls,from,to)=>{const c=n.cloneNode(true);c.className=cls;c.removeAttribute("data-pos");c.dataset.motionFrom=from;c.dataset.motionTo=to;n.parentNode.append(c);m.clones.push(c);return c};
 const run=(node,frames,options)=>{const a=node.animate(frames,{fill:"both",...options});m.animations.push(a);return a};
 const phase=(s)=>{if(alive())b.dataset.motionPhase=s};
 const mark=(node,x,y,w,h)=>{node.style.left=x;node.style.top=y;node.style.width=w;if(h)node.style.height=h};
 const flights=[],transits=[];
 for(const [i,move] of plan.moves.entries()){
  const src=find("projected-piece",move.from),shade=find("projected-shadow",move.from),hit=find("piece-hit",move.from);
  const orig=point(move.from),dest=point(move.to),ratio=dest.scale/orig.scale;
  const body=clone(src,"projected-piece flight",move.from,move.to),shadow=clone(shade,"projected-shadow flight-shadow",move.from,move.to);
  body.dataset.motionKind=move.piece.toUpperCase();
  if(i>0)body.classList.add("flight-secondary");
  hide(src);hide(shade);hide(hit);
  const sx=src.style.left,sy=src.style.top,sw=parseFloat(src.style.width),dx=dest.x*100+"%",dy=dest.y*100+"%",dw=sw*ratio+"%";
  const lift=mat.lift+(move.piece.toUpperCase()==="N"?2.8:0)+(i>0?2:0);
  const lifted="translate(-50%,-"+(80.74648+lift)+"%) scale(1.035)";
  const apex="translate(-50%,-"+(80.74648+lift*1.18)+"%) scale(1.045)";
  const frame=(left,top,width,transform,offset,easing)=>({left,top,width,transform,offset,easing});
  const mx=(orig.x+dest.x)*50+"%",my=(orig.y+dest.y)*50+"%",mw=sw*(1+ratio)/2+"%";
  const duration=mat.duration+Math.hypot(dest.x-orig.x,dest.y-orig.y)*180,delay=i>0?Math.round(mat.duration*.22):0;
  const a=run(body,[
   frame(sx,sy,sw+"%",LAND,0,mat.glide),frame(sx,sy,sw+"%",lifted,.14,mat.glide),
   frame(mx,my,mw,apex,.48,"ease-in-out"),frame(dx,dy,dw,lifted,.76,"ease-in"),
   frame(dx,dy,dw,LAND,.90,"ease-out"),frame(dx,dy,dw,"translate(-50%,-"+(80.74648+mat.bounce)+"%)",.95,"ease-in-out"),frame(dx,dy,dw,LAND,1,"linear")
  ],{duration,delay});
  const shadeW=parseFloat(shade.style.width),shadeH=parseFloat(shade.style.height);
  const sa=run(shadow,[
   {left:sx,top:sy,width:shadeW+"%",height:shadeH+"%",opacity:1,offset:0},
   {left:sx,top:sy,width:shadeW*1.15+"%",height:shadeH*1.15+"%",opacity:.48,offset:.14},
   {left:dx,top:dy,width:shadeW*ratio*1.15+"%",height:shadeH*ratio*1.15+"%",opacity:.48,offset:.76},
   {left:dx,top:dy,width:shadeW*ratio+"%",height:shadeH*ratio+"%",opacity:1,offset:1}
  ],{duration,delay});
  flights.push({move,body,shadow,dest,dx,dy,dw,duration,delay});transits.push(a,sa);
 }
 if(plan.capture){
  const sq=plan.capture.square,src=find("projected-piece",sq),shade=find("projected-shadow",sq),hit=find("piece-hit",sq);
  if(src&&shade){const body=clone(src,"projected-piece captured-flight",sq,sq),shadow=clone(shade,"projected-shadow captured-shadow",sq,sq);
   body.dataset.motionKind=plan.capture.piece.toUpperCase();
   hide(src);hide(shade);hide(hit);
   const delay=Math.round(flights[0].duration*.69);
   transits.push(run(body,[{opacity:1,transform:LAND},{opacity:1,offset:.15,transform:LAND},{opacity:0,transform:"translate(-50%,-85%) scale(.93)"}],{duration:Math.round(mat.duration*.44),delay,easing:"ease-in-out"}),run(shadow,[{opacity:1},{opacity:0}],{duration:Math.round(mat.duration*.42),delay,easing:"ease-out"}));
  }
 }
 const wait=animations=>Promise.all(animations.map(a=>a.finished));
 (async()=>{
  try{
   await wait(transits);if(!alive())return;
   // Promotion replaces only the landed visual overlay. The fixture's pawn
   // remains the semantic piece and is restored at the end.
   const cross=[];
   for(const f of flights){
    if(!f.move.promote)continue;
    const kind=f.move.promote,side=f.move.piece===f.move.piece.toUpperCase()?"white":"black";
    const promoted=clone(f.body,"projected-piece flight promotion-flight",f.move.from,f.move.to);
    promoted.dataset.motionKind=kind;promoted.src=spriteUrl(state.tilt,state.piece,side,kind);
    const size=f.dest.scale/8*spriteWidth(kind);
    mark(promoted,f.dx,f.dy,size+"%");
    const base=size*baseFraction(kind),newShade=clone(f.shadow,"projected-shadow flight-shadow promotion-shadow",f.move.from,f.move.to);
    mark(newShade,f.dx,f.dy,base*1.72+"%",base*.88/TKProjection.RATIO(state.tilt)*Math.cos(state.tilt*Math.PI/180)+"%");
    cross.push(run(f.body,[{opacity:1},{opacity:0}],{duration:150}),run(f.shadow,[{opacity:1},{opacity:0}],{duration:150}),run(promoted,[{opacity:0},{opacity:1}],{duration:150}),run(newShade,[{opacity:0},{opacity:1}],{duration:150}));
    // Only the promotion overlay participates in the held final pose.
    f.previous=[f.body,f.shadow];f.body=promoted;f.shadow=newShade;
   }
   if(cross.length){phase("promotion");await wait(cross);if(!alive())return}
   phase("settled");
   const landed=flights.flatMap(f=>[f.body,f.shadow]);
   const hold=landed.map(n=>run(n,[{opacity:1},{opacity:1}],{duration:390}));
   await wait(hold);if(!alive())return;
   phase("return");
   // Restore originals by crossfade rather than snapping a real-looking
   // board into a different state. No move, receipt, timer or history write.
   const fades=landed.map(n=>run(n,[{opacity:1},{opacity:0}],{duration:170,easing:"ease-in-out"}));
   for(const [node,visibility,pointer] of m.originals){
    if(!node.classList.contains("piece-hit")){node.style.visibility=visibility;fades.push(run(node,[{opacity:0},{opacity:1}],{duration:170,easing:"ease-in-out"}))}
   }
   await wait(fades);
  }catch{ /* redraw/route/escape may cancel Web Animations */ }
  finally{if(alive())cancelMotion()}
 })();
}
function updateSelection(){
 $("selection").textContent=state.candidate?tr("candidate")+": "+state.candidate+". "+tr("notSent"):state.selected?tr("chooseTarget"):tr(({opening:"selectOpening",capture:"selectCapture",castle:"selectCastle",enpassant:"selectEnpassant",promotion:"selectPromotion"})[state.scene]);
}
function choose(pos){
 const f=fixture[state.scene];
 if(pos===f.from){state.selected=state.selected===pos?null:pos;state.candidate=null;syncSelection(true);updateSelection();return}
 if(state.selected===f.from&&f.to.includes(pos)){if(state.scene==="promotion"){syncSelection(true);showPromotion(f.from+pos);}else candidate(f.from+pos);return;}
 syncSelection(true);$("selection").textContent=tr("invalid");
}
function showPromotion(prefix){
 const container=$("promotionChoices");container.replaceChildren();
 for(const piece of ["Q","R","B","N"]){const button=document.createElement("button");button.type="button";button.innerHTML=pieceSvg(piece)+"<span></span>";button.lastChild.textContent=tr(piece);button.onclick=()=>{$("promotion").close();candidate(prefix+piece.toLowerCase());};container.append(button);}
 $("promotion").showModal();container.firstChild.focus();
}
function moveList(){const f=fixture[state.scene];$("moveList").replaceChildren();for(const dest of f.to){const o=document.createElement("option");o.value=dest;o.textContent=f.from+" → "+dest;$("moveList").append(o)}}
const menuIcons=Object.freeze({
 quick:'<path d="M6 5h24v24H6zM6 17h24M18 5v24" opacity=".6"/><path d="m14 11 10 6-10 6z" fill="currentColor" stroke="none"/>',
 machine:'<path d="M10 28h17l-1-5c4-7 2-14-5-17l-2 4-5 2-5 7 4 3 5-4 2 5-8 2zM10 28l-1 3h19l-1-3"/><path d="M19 14h.1" stroke-width="3" stroke-linecap="round"/>',
 localMode:'<path d="M6 17h10v4l-2 6H8l-2-6zm14 0h10v4l-2 6h-6l-2-6zM5 29h12m2 0h12"/><circle cx="11" cy="12" r="4"/><circle cx="25" cy="12" r="4"/>',
 puzzle:'<rect x="6" y="6" width="24" height="24" rx="2"/><path d="M6 18h24M18 6v24"/><path d="m18 11 7 7-7 7-7-7z" fill="currentColor" stroke="none"/>',
 profile:'<circle cx="18" cy="12" r="5"/><path d="M7 30v-3a11 11 0 0 1 22 0v3zM14 25h8"/>',
 settings:'<path d="M6 10h24M6 18h24M6 26h24"/><circle cx="12" cy="10" r="3" fill="var(--surface-raised)"/><circle cx="24" cy="18" r="3" fill="var(--surface-raised)"/><circle cx="15" cy="26" r="3" fill="var(--surface-raised)"/>'
});
function choiceNote(){const selected=$("levelField").querySelector('input[name="level"]:checked');$("autoNote").hidden=selected?.value!=="auto";$("sovereignNote").hidden=selected?.value!=="sovereign"}
function menu(){
 const grid=$("menuGrid");grid.replaceChildren();for(const name of ["quick","machine","localMode","puzzle","profile","settings"]){
  const b=document.createElement("button");b.className="menu-card";b.dataset.kind=name;b.innerHTML='<span class="symbol" aria-hidden="true"></span><b></b><small></small>';b.children[0].innerHTML='<svg viewBox="0 0 36 36" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" focusable="false">'+menuIcons[name]+'</svg>';b.children[1].textContent=tr(name);b.children[2].textContent=tr(name==="localMode"?"localDesc":name+"Desc");if(["quick","machine","localMode"].includes(name)){const art=document.createElement("span");art.className="menu-art";art.setAttribute("aria-hidden","true");for(const [side,k] of name==="quick"?[["black","N"],["white","K"]]:name==="machine"?[["black","N"]]:[["black","K"],["white","K"]]){const im=document.createElement("img");im.alt="";im.draggable=false;im.src=spriteUrl(30,state.piece,side,k);art.append(im)}b.append(art)}b.onclick=()=>{if(name==="quick"){location.hash="match";}else if(name==="machine"||name==="localMode"){state.setupMode=name==="machine"?"machine":"local";$("setupTitle").textContent=tr(name);$("sideField").hidden=state.setupMode==="local";$("levelField").hidden=state.setupMode==="local";choiceNote();$("setupDialog").showModal();}else if(name==="settings"){openAppearance();}else{$("placeholderTitle").textContent=tr(name);$("placeholderNote").textContent=tr(name+"Note");$("placeholderDialog").showModal();}};grid.append(b);
 }
}
function translate(){
 document.documentElement.lang=state.lang;document.title=tr("brand")+" | A2";
 document.querySelector(".brand b").textContent=tr("brand");document.querySelector(".brand small").textContent=tr("tagline");document.querySelector(".brand").setAttribute("aria-label",tr("brand")+" "+tr("menuHeading"));
 document.querySelectorAll("[data-i]").forEach(e=>e.textContent=tr(e.dataset.i));$("language").textContent=state.lang==="vi"?"Tiếng Việt":"English";$("language").setAttribute("aria-label",tr("languageSwitch")+": "+$("language").textContent);
 document.querySelector(".preview-tag").textContent=state.lang==="vi"?"A2 · Mẫu duyệt hình":"A2 · Design preview";$("board").setAttribute("aria-label",state.lang==="vi"?"Bàn cờ mẫu":"Sample chessboard");document.querySelector(".stage").setAttribute("aria-label",state.lang==="vi"?"Bàn cờ":"Chessboard");setMaterials();renderBoard();moveList();updateSelection();menu();prefMessage();syncTilt();applyTheme();
}
$("language").onclick=()=>{state.lang=state.lang==="vi"?"en":"vi";savePrefs();translate()};
$("theme").onclick=()=>{cancelMotion();state.theme=state.theme==="dark"?"light":"dark";savePrefs();applyTheme()};
function flip(){state.orientation=state.orientation==="white"?"black":"white";renderBoard();}
$("flipQuick").onclick=flip;
$("pieceContrast").onclick=()=>{cancelMotion();state.contrast=!state.contrast;savePrefs();$("boardWrap").dataset.contrast=String(state.contrast);$("pieceContrast").setAttribute("aria-pressed",String(state.contrast));};
$("tilt").onchange=()=>{state.tilt=Number($("tilt").value);savePrefs();renderBoard();};
$("resetAppearance").onclick=()=>{const keep=state.lang;Object.assign(state,prefDefaults(),{lang:keep});savePrefs();translate();$("resetAppearance").focus({preventScroll:true})};
$("levelField").onchange=choiceNote;
$("scene").onchange=()=>{state.scene=$("scene").value;state.selected=null;state.candidate=null;state.active=fixture[state.scene].from;renderBoard();moveList();updateSelection()};
$("pickMove").onclick=()=>{state.selected=fixture[state.scene].from;state.active=$("moveList").value;choose(state.active)};
$("cancelPromotion").onclick=()=>$("promotion").close();$("info").onclick=()=>$("ruleDialog").showModal();$("closeRules").onclick=()=>$("ruleDialog").close();
const motionMedia=window.matchMedia?.("(prefers-reduced-motion: reduce)");
motionMedia?.addEventListener?.("change",e=>{if(e.matches)cancelMotion()});
artisanNarrow?.addEventListener?.("change",()=>{if(state.piece==="artisan"&&state.tilt===40){const focused=document.activeElement?.closest?.(".square")!=null;renderBoard(focused);}});
const smallView=window.matchMedia?.("(max-width: 640px), (min-width: 641px) and (max-height: 600px)");
const isSmall=()=>!!smallView?.matches;
function openAppearance(){
 cancelMotion();const d=$("appearanceDialog");
 if(!d.open){d.showModal();d.scrollTop=0;$("closeAppearance").focus({preventScroll:true});}
}
$("materialsJump").onclick=()=>openAppearance();
$("closeAppearance").onclick=()=>$("appearanceDialog").close();
$("appearanceDialog").addEventListener("close",()=>{
 const current=location.hash==="#menu"?"menu":"match";
 if(current==="menu")menu();
 const opener=current==="menu"?$("menuGrid").querySelector('[data-kind="settings"]'):$("materialsJump");
 opener?.focus({preventScroll:true});
});
function setPanelState(open){
 $("gamePanel").dataset.mobileOpen=String(open);
 const toggle=$("gamePanelToggle");
 if(isSmall())toggle.setAttribute("aria-expanded",String(open));else toggle.removeAttribute("aria-expanded");
}
function openPanel(open){
 setPanelState(open);
 if(open||!isSmall()){
   $("gamePanel").scrollIntoView?.({block:"start",behavior:"instant"});
   if(isSmall())$("closeGamePanel").focus({preventScroll:true});
 }else $("gamePanelToggle").focus();
}
$("gamePanelToggle").onclick=()=>openPanel($("gamePanel").dataset.mobileOpen!=="true");
$("closeGamePanel").onclick=()=>openPanel(false);
smallView?.addEventListener?.("change",()=>setPanelState(false));
setPanelState(false);
function route(){const isMenu=location.hash==="#menu";$("match").hidden=isMenu;$("menu").hidden=!isMenu;$("materialsJump").hidden=isMenu;if(isMenu){cancelMotion();menu()}}
$("setupForm").onsubmit=e=>{e.preventDefault();const data=new FormData(e.currentTarget);state.mode=state.setupMode;state.side=data.get("side")||"white";state.level=data.get("level")||"medium";state.orientation=state.mode==="machine"?state.side:"white";state.clock=$("clock").value;state.scene="opening";$("scene").value="opening";state.selected=null;state.candidate=null;state.active="e2";$("setupDialog").close();location.hash="match";renderBoard();moveList();updateSelection();};
$("cancelSetup").onclick=()=>$("setupDialog").close();
$("closePlaceholder").onclick=()=>$("placeholderDialog").close();
function paintResult(){const key=$("resultSelect").value;$("sealText").textContent=tr(key);$("sealReason").textContent=tr(key+"Reason");}
$("resultDemo").onclick=()=>{paintResult();$("resultDialog").showModal();};$("resultDemoMobile").onclick=$("resultDemo").onclick;
$("resultSelect").onchange=paintResult;$("closeResult").onclick=()=>$("resultDialog").close();
window.addEventListener("hashchange",()=>route());translate();route();
