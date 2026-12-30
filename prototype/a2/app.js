"use strict";
// No rules engine, no network, no match persistence. Only visual fixtures.
const VI={brand:"Thiên Kỳ",tagline:"HẮC BẠCH · TRANH VƯƠNG",eyebrow:"KỲ ĐÀI / CỜ VUA",heading:"Tranh vương",subtitle:"Bàn cờ là trung tâm. Mỗi nước đi có sức nặng.",demo:"Mẫu tương tác · Không có Host",boardMat:"Chất liệu bàn",pieceMat:"Chất liệu quân",view:"Góc nhìn",flip:"Đảo bàn",fixture:"Cảnh kiểm tra",opening:"Khai cuộc",promotion:"Phong cấp",fixtureNote:"Nước gợi ý chỉ là fixture A2; không phải nước do Host xác nhận.",clockDemo:"Đồng hồ mẫu",turn:"Lượt Trắng · minh họa",history:"Kỳ phổ",empty:"Chưa có nước đi",emptyDetail:"Khi Host kết nối, nước đã xác nhận sẽ hiện tại đây.",capture:"Quân đã ăn",white:"Trắng",black:"Đen",rules:"Luật & trạng thái",variant:"Thể thức",standard:"Cờ vua thường",mode:"Chế độ",local:"Hai người cùng máy",time:"Thời gian",rulesInfo:"ⓘ Xem luật hòa",next:"Bước tiếp theo",hostNote:"Kết nối giao ước A1 sau khi B duyệt. Không tự đi máy, không tự chấm thắng thua.",menuHeading:"Chọn kỳ cuộc",menuSub:"Một bàn cờ, nhiều cách rèn thế.",menuNote:"Các mục chỉ trình bày bố cục. Chơi nhanh mở lại mẫu bàn cờ, không tạo ván thật.",pickPromotion:"Chọn quân phong cấp",notCommitted:"Chỉ xem lệnh UCI mẫu, chưa commit nước.",cancel:"Hủy",close:"Đóng",ruleDetail:"Ba lần lặp hoặc 50 nước là quyền yêu cầu hòa; năm lần lặp hoặc 75 nước là hòa tự động. Host quyết định kết quả hợp lệ.",alternative:"Chọn nước mẫu bằng danh sách",choose:"Xem nước",wood:"Gỗ óc chó",marble:"Cẩm thạch",slate:"Đá phiến",boxwood:"Gỗ hoàng dương",porcelain:"Sứ trắng / đen",metal:"Bạc / đồng",stone:"Đá chạm",K:"Vua",Q:"Hậu",R:"Xe",B:"Tượng",N:"Mã",P:"Tốt",selectOpening:"Chọn quân e2 để xem nước mẫu.",selectPromotion:"Chọn quân a7 để xem bốn lựa chọn phong cấp.",chooseTarget:"Chọn ô được đánh dấu. Chưa gửi Host.",invalid:"Chỉ có nước được đánh dấu trong mẫu này.",candidate:"Lệnh UCI mẫu",notSent:"Chưa gửi Host.",quick:"Chơi nhanh",machine:"Đấu với máy",localMode:"Hai người cùng máy",puzzle:"Cờ thế",profile:"Hồ sơ",settings:"Cài đặt",quickDesc:"Mở mẫu bàn cờ hiện tại",machineDesc:"Chọn màu và cấp độ",localDesc:"Hai ghế tại một máy",puzzleDesc:"Khám phá thế cờ",profileDesc:"Tiến bộ của bạn",settingsDesc:"Giao diện và âm thanh"};
const EN={brand:"Celestial Chess",tagline:"BLACK & WHITE · CONTEST FOR THE CROWN",eyebrow:"CHESS HALL / CHESS",heading:"Contest for the crown",subtitle:"The board comes first. Every move has weight.",demo:"Interaction preview · No Host",boardMat:"Board material",pieceMat:"Piece material",view:"View",flip:"Flip board",fixture:"Test scene",opening:"Opening",promotion:"Promotion",fixtureNote:"Highlighted moves are A2 fixtures, not Host-confirmed legal moves.",clockDemo:"Sample clock",turn:"White to move · sample",history:"Move history",empty:"No moves yet",emptyDetail:"Confirmed moves will appear when the Host is connected.",capture:"Captured pieces",white:"White",black:"Black",rules:"Rules & status",variant:"Variant",standard:"Standard chess",mode:"Mode",local:"Two players on one PC",time:"Time",rulesInfo:"ⓘ Draw rules",next:"Next step",hostNote:"Connect the A1 contract after Team B review. No simulated engine moves or results.",menuHeading:"Choose a game",menuSub:"One board, many ways to practise.",menuNote:"These are layout samples. Quick play reopens the board preview, not a real match.",pickPromotion:"Choose promotion piece",notCommitted:"Preview a UCI command; no move is committed.",cancel:"Cancel",close:"Close",ruleDetail:"Threefold repetition and 50 moves can be claimed; fivefold and 75 moves are automatic draws. The Host adjudicates legal results.",alternative:"Select fixture move from list",choose:"Preview move",wood:"Walnut",marble:"Marble",slate:"Slate",boxwood:"Boxwood",porcelain:"Porcelain",metal:"Silver / bronze",stone:"Carved stone",K:"King",Q:"Queen",R:"Rook",B:"Bishop",N:"Knight",P:"Pawn",selectOpening:"Select e2 to see the sample moves.",selectPromotion:"Select a7 to preview four promotion choices.",chooseTarget:"Choose a marked square. Nothing sent to Host.",invalid:"Only marked moves exist in this preview.",candidate:"Sample UCI command",notSent:"Not sent to Host.",quick:"Quick play",machine:"Play computer",localMode:"Two players on one PC",puzzle:"Puzzles",profile:"Profile",settings:"Settings",quickDesc:"Open the current board preview",machineDesc:"Choose side and level",localDesc:"Two seats on one PC",puzzleDesc:"Explore positions",profileDesc:"Your progress",settingsDesc:"Appearance and sound"};
Object.assign(VI,{menu:"Menu",materials:"Chất liệu",resultDemo:"Dấu kết quả",resultNote:"Mẫu hình ảnh, chưa phải kết quả ván.",resultType:"Trạng thái mẫu",win:"Thắng",loss:"Thua",draw:"Hòa",winReason:"Lý do mẫu: chiếu hết.",lossReason:"Lý do mẫu: hết giờ.",drawReason:"Lý do mẫu: hòa do thỏa thuận.",setupNote:"Chỉ duyệt bố cục và lựa chọn. Không khởi động ván thật.",side:"Màu quân",difficulty:"Độ khó",easy:"Dễ",medium:"Vừa",hard:"Khó",autoNote:"Auto: Đang làm quen, chưa có điểm.",noClock:"Không đồng hồ",previewBoard:"Duyệt bàn cờ",emptySquare:"Ô trống",available:"Nước mẫu",ai:"Máy",you:"Bạn",machineFirst:"Máy Trắng đi trước · chờ Host",learn:"Đang làm quen",waiting:"Chờ Host",puzzleNote:"Danh mục cờ thế sẽ dùng giao ước riêng; chưa nhập thế thật.",profileNote:"Chưa có ván thật hoặc dữ liệu hồ sơ. Không tính Elo.",settingsNote:"Chọn chất liệu bàn và quân trong bản duyệt. Âm thanh chưa có."});
Object.assign(EN,{menu:"Menu",materials:"Materials",resultDemo:"Result seal",resultNote:"Visual example, not a game result.",resultType:"Sample state",win:"Win",loss:"Loss",draw:"Draw",winReason:"Sample reason: checkmate.",lossReason:"Sample reason: flag fall.",drawReason:"Sample reason: draw by agreement.",setupNote:"Review layout and selections only. No real match is started.",side:"Side",difficulty:"Difficulty",easy:"Easy",medium:"Medium",hard:"Hard",autoNote:"Auto: Getting acquainted; no rating yet.",noClock:"No clock",previewBoard:"Preview board",emptySquare:"Empty square",available:"Sample move",ai:"Computer",you:"You",machineFirst:"Computer plays White first · waiting for Host",learn:"Getting acquainted",waiting:"Waiting for Host",puzzleNote:"Puzzles use a separate contract; no real position has been imported.",profileNote:"No real games or player data. No Elo calculated.",settingsNote:"Choose board and pieces in the design preview. Audio is not included."});
Object.assign(VI,{sovereign:"Thiên Vương",sovereignNote:"Thiên Vương: máy chơi hết sức, không nhường và không điều chỉnh theo sức người chơi."});
Object.assign(EN,{sovereign:"Sovereign",sovereignNote:"Celestial Sovereign: plays at full strength, without deliberately holding back or adapting to the player."});
const $=id=>document.getElementById(id);
const state={lang:"vi",orientation:"white",board:"wood",piece:"boxwood",scene:"opening",selected:null,active:"e2",candidate:null,mode:"local",side:"white",level:"medium",clock:"5 + 3",setupMode:"local"};
const tr=k=>(state.lang==="vi"?VI:EN)[k]||k;
const {files,ranks,fens:fixture,boards,pieces,fixtureUci,darkSquare}=TK;
function pieceSvg(symbol){const side=symbol===symbol.toUpperCase()?"white":"black";return '<img class="piece" aria-hidden="true" alt="" draggable="false" src="sprites/'+state.piece+'-'+side+'-'+symbol.toUpperCase()+'.png">';}
function positions(){return TK.positions(state.scene);}
function gridAxes(){return TK.gridAxes(state.orientation);}
const materialCache=new Map();
function texture(kind,tone){const key=kind+":"+tone;if(!materialCache.has(key))materialCache.set(key,TK.textureUrl(kind,tone));return materialCache.get(key)}
function setMaterials(){
 for(const [id,items,key] of [["boards",["wood","marble","slate"],"board"],["pieces",["boxwood","porcelain","metal","stone"],"piece"]]){
  const parent=$(id);parent.replaceChildren();
  for(const name of items){const b=document.createElement("button");b.type="button";b.className="material";b.dataset.value=name;b.setAttribute("aria-pressed",String(state[key]===name));
   b.innerHTML=`<span class="swatch ${name}" aria-hidden="true"></span><span></span>`;b.lastChild.textContent=tr(name);
   b.onclick=()=>{state[key]=name;setMaterials();renderBoard();parent.querySelector('[data-value="'+name+'"]').focus();};parent.append(b);}
 }
 const board=$("boardWrap"),m=boards[state.board];board.dataset.board=state.board;board.dataset.piece=state.piece;
 for(const [k,v] of Object.entries({"--frame":m.frame,"--frame-hi":m.highlight,"--frame-low":m.edge,"--light":m.light,"--dark":m.dark,"--lift":"-"+pieces[state.piece].lift+"%","--light-texture":texture(state.board,"light"),"--dark-texture":texture(state.board,"dark"),"--frame-texture":texture(state.board,"frame")}))board.style.setProperty(k,v);
}

function renderBoard(focus=false){
 const [x,y]=gridAxes(),p=positions(),f=fixture[state.scene];
 $("rankLabels").innerHTML=y.map(r=>"<span>"+r+"</span>").join("");$("fileLabels").innerHTML=x.map(c=>"<span>"+c+"</span>").join("");
 const b=$("board");b.replaceChildren();
 for(const r of y){const row=document.createElement("div");row.className="board-row";row.setAttribute("role","row");for(const c of x){const pos=c+r,symbol=p[pos],btn=document.createElement("button");btn.type="button";btn.className="square"+(darkSquare(pos)?" dark":"");
  btn.dataset.square=pos;btn.style.zIndex=String(y.indexOf(r)+1);btn.setAttribute("role","gridcell");btn.setAttribute("aria-label",pos+", "+(symbol?tr(symbol===symbol.toUpperCase()?"white":"black")+" "+tr(symbol.toUpperCase()):tr("emptySquare"))+(state.selected===f.from&&f.to.includes(pos)?", "+tr("available"):""));btn.setAttribute("aria-selected",String(state.selected===pos));btn.tabIndex=state.active===pos?0:-1;
  if(symbol){btn.dataset.kind=symbol.toUpperCase()==="P"?"pawn":"officer";btn.innerHTML=pieceSvg(symbol);}if(state.selected===f.from&&f.to.includes(pos))btn.classList.add("target");
  btn.onclick=()=>{state.active=pos;choose(pos);};btn.onkeydown=e=>navigate(e,c,r);btn.draggable=pos===f.from;
  btn.ondragstart=e=>{e.dataTransfer.setData("text/plain",pos);e.dataTransfer.effectAllowed="move";state.selected=pos;state.active=pos;state.candidate=null;btn.setAttribute("aria-selected","true");for(const t of f.to){const cell=b.querySelector('[data-square="'+t+'"]');cell.classList.add("target");}updateSelection();};btn.ondragend=()=>{renderBoard(true);updateSelection();};btn.ondragover=e=>{if(f.to.includes(pos))e.preventDefault();};btn.ondrop=e=>{e.preventDefault();if(e.dataTransfer.getData("text/plain")===f.from){state.selected=f.from;state.active=pos;choose(pos);}};row.append(btn);
 }b.append(row);}
 const top=state.orientation==="white"?"black":"white",bottom=state.orientation;
 for(const [prefix,side] of [["top",top],["bottom",bottom]]){
   $(prefix+"Name").textContent=tr(side)+(state.mode==="machine"?" · "+tr(side===state.side?"you":"ai"):"");
   $(prefix+"Avatar").className="avatar "+side+"-avatar";$(prefix+"Avatar").textContent=side==="white"?"♔":"♚";
   $(prefix+"Turn").textContent=side==="white"?(state.mode==="machine"&&state.side==="black"?tr("machineFirst"):tr("turn")):tr("clockDemo");$(prefix+"Player").classList.toggle("turn-active",side==="white");
   $(prefix+"Time").textContent=state.clock==="none"?"∅":state.clock==="10 + 0"?"10:00":"05:00";
 }
 $("matchMode").textContent=tr(state.mode==="machine"?"machine":"local")+(state.mode==="machine"?" · "+(state.level==="auto"?"Auto · "+tr("learn"):tr(state.level)):"");
 $("matchClock").textContent=state.clock==="none"?tr("noClock"):state.clock;
 if(focus)b.querySelector('[data-square="'+state.active+'"]')?.focus();
}
function navigate(e,c,r){
 const [x,y]=gridAxes(),dx=e.key==="ArrowLeft"?-1:e.key==="ArrowRight"?1:0,dy=e.key==="ArrowUp"?-1:e.key==="ArrowDown"?1:0;
 if(e.key==="Escape"){state.selected=null;state.candidate=null;renderBoard(true);updateSelection();return;}if(!dx&&!dy)return;e.preventDefault();const f=x[x.indexOf(c)+dx],rank=y[y.indexOf(r)+dy];if(f&&rank){state.active=f+rank;renderBoard(true);}
}
function candidate(move){const validated=fixtureUci(state.scene,move.slice(0,2),move.slice(2,4),move.slice(4));if(!validated)return;state.candidate=validated;state.selected=null;renderBoard(true);updateSelection();}
function updateSelection(){
 $("selection").textContent=state.candidate?tr("candidate")+": "+state.candidate+". "+tr("notSent"):state.selected?tr("chooseTarget"):tr(state.scene==="opening"?"selectOpening":"selectPromotion");
}
function choose(pos){
 const f=fixture[state.scene];
 if(pos===f.from){state.selected=state.selected===pos?null:pos;state.candidate=null;renderBoard(true);updateSelection();return}
 if(state.selected===f.from&&f.to.includes(pos)){if(state.scene==="promotion"){showPromotion(f.from+pos);}else candidate(f.from+pos);return;}
 renderBoard(true);$("selection").textContent=tr("invalid");
}
function showPromotion(prefix){
 const container=$("promotionChoices");container.replaceChildren();
 for(const piece of ["Q","R","B","N"]){const button=document.createElement("button");button.type="button";button.innerHTML=pieceSvg(piece)+"<span></span>";button.lastChild.textContent=tr(piece);button.onclick=()=>{$("promotion").close();candidate(prefix+piece.toLowerCase());};container.append(button);}
 $("promotion").showModal();container.firstChild.focus();
}
function moveList(){const f=fixture[state.scene];$("moveList").replaceChildren();for(const dest of f.to){const o=document.createElement("option");o.value=dest;o.textContent=f.from+" → "+dest;$("moveList").append(o)}}
function menu(){
 const grid=$("menuGrid");grid.replaceChildren();for(const [name,symbol] of [["quick","▶"],["machine","♞"],["localMode","♔ ♚"],["puzzle","◈"],["profile","◎"],["settings","⚙"]]){
  const b=document.createElement("button");b.className="menu-card";b.innerHTML='<span class="symbol" aria-hidden="true"></span><b></b><small></small>';b.children[0].textContent=symbol;b.children[1].textContent=tr(name);b.children[2].textContent=tr(name==="localMode"?"localDesc":name+"Desc");b.onclick=()=>{if(name==="quick"){location.hash="match";}else if(name==="machine"||name==="localMode"){state.setupMode=name==="machine"?"machine":"local";$("setupTitle").textContent=tr(name);$("sideField").hidden=state.setupMode==="local";$("levelField").hidden=state.setupMode==="local";$("setupDialog").showModal();}else if(name==="settings"){location.hash="materialsPanel";route();document.getElementById("materialsPanel").scrollIntoView?.({block:"start"});}else{$("placeholderTitle").textContent=tr(name);$("placeholderNote").textContent=tr(name+"Note");$("placeholderDialog").showModal();}};grid.append(b);
 }
}
function translate(){
 document.documentElement.lang=state.lang;document.title=tr("brand")+" | A2";
 document.querySelector(".brand b").textContent=tr("brand");document.querySelector(".brand small").textContent=tr("tagline");document.querySelector(".brand").setAttribute("aria-label",tr("brand")+" "+tr("menuHeading"));
 document.querySelectorAll("[data-i]").forEach(e=>e.textContent=tr(e.dataset.i));$("language").textContent=state.lang==="vi"?"EN":"VI";$("language").setAttribute("aria-label",state.lang==="vi"?"English":"Tiếng Việt");$("theme").setAttribute("aria-label",state.lang==="vi"?"Đổi sáng tối":"Toggle light/dark");
 document.querySelector(".preview-tag").textContent=state.lang==="vi"?"A2 · Mẫu duyệt hình":"A2 · Design preview";$("board").setAttribute("aria-label",state.lang==="vi"?"Bàn cờ mẫu":"Sample chessboard");$("materialsPanel").setAttribute("aria-label",state.lang==="vi"?"Thiết lập bản xem trước":"Preview settings");document.querySelector(".stage").setAttribute("aria-label",state.lang==="vi"?"Bàn cờ":"Chessboard");setMaterials();renderBoard();moveList();updateSelection();menu();
}
$("language").onclick=()=>{state.lang=state.lang==="vi"?"en":"vi";translate()};
$("theme").onclick=()=>{const root=document.documentElement;root.dataset.theme=root.dataset.theme==="dark"?"light":"dark";$("theme").textContent=root.dataset.theme==="dark"?"☼":"☾"};
function flip(){state.orientation=state.orientation==="white"?"black":"white";renderBoard();}
$("flip").onclick=flip;$("flipQuick").onclick=flip;
$("scene").onchange=()=>{state.scene=$("scene").value;state.selected=null;state.candidate=null;state.active=fixture[state.scene].from;renderBoard();moveList();updateSelection()};
$("pickMove").onclick=()=>{state.selected=fixture[state.scene].from;choose($("moveList").value)};
$("cancelPromotion").onclick=()=>$("promotion").close();$("info").onclick=()=>$("ruleDialog").showModal();$("closeRules").onclick=()=>$("ruleDialog").close();
function route(){const isMenu=location.hash==="#menu";$("match").hidden=isMenu;$("menu").hidden=!isMenu}
$("setupForm").onsubmit=e=>{e.preventDefault();const data=new FormData(e.currentTarget);state.mode=state.setupMode;state.side=data.get("side")||"white";state.level=data.get("level")||"medium";state.orientation=state.mode==="machine"?state.side:"white";state.clock=$("clock").value;state.scene="opening";$("scene").value="opening";state.selected=null;state.candidate=null;state.active="e2";$("setupDialog").close();location.hash="match";renderBoard();moveList();updateSelection();};
$("cancelSetup").onclick=()=>$("setupDialog").close();
$("closePlaceholder").onclick=()=>$("placeholderDialog").close();
function paintResult(){const key=$("resultSelect").value;$("sealText").textContent=tr(key);$("sealReason").textContent=tr(key+"Reason");}
$("resultDemo").onclick=()=>{paintResult();$("resultDialog").showModal();};
$("resultSelect").onchange=paintResult;$("closeResult").onclick=()=>$("resultDialog").close();
window.addEventListener("hashchange",()=>{if(location.hash!=="#materialsPanel")route();});translate();route();
