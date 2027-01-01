// Renderer-independent A3 view/controller. MatchClient remains sole authority
// for accepted snapshots, permissions, revision, pending mutation and clock.
// No Host, chess engine, FEN mutation, optimistic move or wire extension here.
import {position} from './match-client.mjs';

const square = s => typeof s === 'string' && /^[a-h][1-8]$/.test(s);
const sides = ['white','black'];
const pieceSide = p => p === p.toUpperCase() ? 'white' : 'black';
const freeze = o => {
  if (o && typeof o === 'object' && !Object.isFrozen(o)) {
    for (const v of Object.values(o)) freeze(v);
    Object.freeze(o);
  }
  return o;
};
const equalBoard = (a,b) => Object.keys(a).length===Object.keys(b).length &&
  Object.entries(a).every(([sq,p])=>b[sq]===p);
const sameRecord = (a,b) => a.ply===b.ply && a.uci===b.uci &&
  a.san===b.san && a.fen_after===b.fen_after;
const context = s => s && ({matchId:s.match_id,rev:s.rev});
const matches = (token,s) => !!(token && s && token.matchId===s.match_id && token.rev===s.rev);

// Read a single confirmed FEN-to-FEN difference for visual choreography.
// This is deliberately not a chess move generator or legality check. If a
// transition cannot be described exactly, renderer snaps to the confirmed FEN.
export function describeConfirmedMove(beforeFen, record) {
  if (!record || typeof record.uci!=='string' ||
      !/^[a-h][1-8][a-h][1-8][qrbn]?$/.test(record.uci)) return null;
  let a,b;try {a=position(beforeFen);b=position(record.fen_after);} catch {return null;}
  const [from,to,suffix]=[record.uci.slice(0,2),record.uci.slice(2,4),record.uci[4]];
  const piece=a[from], landed=b[to];
  if (!piece || !landed || from===to || pieceSide(piece)!==pieceSide(landed) || b[from]) return null;
  const side=pieceSide(piece);
  if (suffix ? (piece.toLowerCase()!=='p' || landed.toLowerCase()!==suffix) : landed!==piece) return null;
  if (a[to] && pieceSide(a[to])===side) return null;
  const expected={...a}, moving=[{from,to,piece,landed}], captured=[];
  delete expected[from];
  if (a[to]) captured.push({square:to,piece:a[to]});
  expected[to]=landed;

  // The primary move explains most differences. A confirmed position can also
  // remove an off-target pawn (EP) or relocate a same-side rook (castle).
  const changed=[...new Set([...Object.keys(expected),...Object.keys(b)])]
    .filter(s=>expected[s]!==b[s]);
  if (changed.length===1 && piece.toLowerCase()==='p' && !a[to] && !suffix) {
    const s=changed[0], taken=expected[s];
    if (!taken || b[s] || taken.toLowerCase()!=='p' || pieceSide(taken)===side) return null;
    captured.push({square:s,piece:taken}); delete expected[s];
  } else if (changed.length===2 && piece.toLowerCase()==='k' && !a[to] && !suffix) {
    const removed=changed.find(s=>expected[s]&&!b[s]);
    const added=changed.find(s=>!expected[s]&&b[s]);
    if (!removed || !added || expected[removed].toLowerCase()!=='r' ||
        pieceSide(expected[removed])!==side || b[added]!==expected[removed]) return null;
    moving.push({from:removed,to:added,piece:expected[removed],landed:b[added]});
    delete expected[removed];expected[added]=b[added];
  } else if (changed.length) return null;
  if (!equalBoard(expected,b)) return null;
  return freeze({uci:record.uci,ply:record.ply,moving,captured,
    fromFen:beforeFen,toFen:record.fen_after});
}

// Capture trays count what authoritative history actually removed, including
// EP; promotions never appear as captures. Null = unsupported/inconsistent
// presentation history, not fabricated zero. The complete SAN list remains.
export function capturedThrough(initialFen, history, ply=history.length) {
  const by={white:[],black:[]};let fen=initialFen;
  for(let i=0;i<ply;i++) {
    const r=history[i],d=describeConfirmedMove(fen,r);
    if(!d || r.ply!==i+1) return null;
    for(const c of d.captured) by[pieceSide(c.piece)].push(c.piece);
    fen=r.fen_after;
  }
  return freeze(by);
}

function confirmedTransition(previous,current) {
  const a=previous?.snapshot, b=current.snapshot;
  if (!a || !b || !previous.connected || !current.connected ||
      previous.review || current.review || a.match_id!==b.match_id ||
      previous.orientation!==current.orientation || b.rev!==a.rev+1 ||
      a.initial_fen!==b.initial_fen || b.history.length!==a.history.length+1 ||
      a.history.some((r,i)=>!sameRecord(r,b.history[i]))) return null;
  const record=b.history.at(-1);
  if (record.ply!==b.history.length || record.fen_after!==b.fen) return null;
  return describeConfirmedMove(a.fen,record);
}

export class V16Presenter {
  #client; #publish; #selection=null; #promotion=null; #drag=null;
  #serial=0; #orientation='white'; #route=null; #orientedMatch=null; #previous=null;
  #last=null; #captureCache=null; #boardCache=null; #renderError=null;
  constructor(client, {publish=()=>{}}={}) {
    if (!client || typeof client.targets!=='function' || typeof client.command!=='function' ||
        typeof publish!=='function') throw new TypeError('MatchClient and view callback required');
    this.#client=client;this.#publish=publish;
  }
  get view() { return this.#last; }
  get renderError() { return this.#renderError; }

  #clear() {this.#selection=null;this.#promotion=null;this.#drag=null;}
  #valid(token) {
    return this.#client.playable && matches(token,this.#client.snapshot);
  }
  #captures(s, ply, fen) {
    if(!s || (ply===0?s.initial_fen:s.history[ply-1]?.fen_after)!==fen) return null;
    const key=this.#captureCache;
    // Ignore routine clock polls; full history equality is checked if a new
    // authoritative object arrived. Never cache by revision alone across routes.
    if(key && key.match===s.match_id && key.rev===s.rev && key.ply===ply &&
       key.initial===s.initial_fen && key.history.length===s.history.length &&
       (key.history===s.history || key.history.every((r,i)=>sameRecord(r,s.history[i])))) return key.value;
    const value=capturedThrough(s.initial_fen,s.history,ply);
    this.#captureCache={match:s.match_id,rev:s.rev,ply,initial:s.initial_fen,history:s.history,value};
    return value;
  }
  // Explicit sync after each client action and periodic clock rendering. A
  // transition is emitted only once, on a newly accepted, contiguous live FEN.
  refresh() {
    const c=this.#client,s=c.snapshot,r=c.review;
    if(c.matchId!==this.#route) {
      this.#route=c.matchId;this.#orientedMatch=null;this.#orientation='white';
      this.#clear();this.#captureCache=null;
    }
    if(s && this.#orientedMatch!==s.match_id) {
      this.#orientedMatch=s.match_id;
      this.#orientation=s.settings.mode.type==='machine'?s.settings.mode.human_side:'white';
      this.#clear();
    }
    if (!this.#valid(this.#selection) || !c.targets(this.#selection.from).length) this.#clear();
    if (this.#promotion && (!this.#valid(this.#promotion) ||
        !this.#promotion.choices.every(m=>c.targets(this.#promotion.from).includes(m)))) this.#promotion=null;
    if (this.#drag&&!this.#valid(this.#drag)) this.#drag=null;
    const review=!!r, ready=typeof r?.fen==='string';
    const fen=ready?r.fen:s?.fen??null;
    const ply=ready?r.ply:s?.history.length??0;
    if(!this.#boardCache || this.#boardCache.fen!==fen)
      this.#boardCache={fen,board:fen?position(fen):freeze({})};
    const board=this.#boardCache.board;
    const state={snapshot:s,connected:c.connected,review,orientation:this.#orientation};
    const transition=confirmedTransition(this.#previous,state);
    this.#previous=state;
    const legal=c.playable?s.legal_moves:[];
    const choices=this.#selection?c.targets(this.#selection.from):[];
    const keys=choices.map(m=>m.slice(2,4));
    const selected=this.#selection?.from??null;
    const view=freeze({
      matchId:c.matchId,revision:s?.rev??null,orientation:this.#orientation,
      mode:review?(ready?'review':'review-loading'):'live',
      fen,board,boardKey:JSON.stringify([c.matchId,this.#orientation,fen]),
      connected:c.connected,pending:!!c.pending,playable:c.playable,
      canCommand:!!(s && c.connected && !c.pending && !review &&
        s.outcome===null && s.controlled_sides.length),
      error:c.error,settings:s?.settings??null,sideToMove:s?.side_to_move??null,
      controlledSides:s?.controlled_sides??[],paused:s?.paused??false,
      clock:c.clock(),outcome:s?.outcome??null,drawOffer:s?.draw_offer??null,
      claimableDraws:c.playable?s.claimable_draws:[],
      intendedClaims:c.playable?s.claimable_intended_draws:[],
      history:s?.history??[],displayedPly:ply,reviewPly:r?.ply??null,
      // Tray lists pieces lost by each color. For a template displaying
      // captures made by White, use captured.black and vice versa.
      captured:this.#captures(s,ply,fen),
      draggable:[...new Set(legal.map(m=>m.slice(0,2)))],
      selected,targets:[...new Set(keys)],legalMoves:legal,
      promotion:this.#promotion?{id:this.#promotion.id,from:this.#promotion.from,
        to:this.#promotion.to,choices:this.#promotion.choices}:null,
      hint:c.playable?c.hint:null,transition
    });
    this.#last=view;
    // A renderer exception cannot make an acknowledged mutation look like a
    // failed transport request. Consumers can inspect/report renderError.
    try {this.#publish(view);this.#renderError=null;} catch(e) {this.#renderError=e;}
    return view;
  }

  // The operation's synchronous beginning sets the MatchClient's pending or
  // review lane before this refresh; completion refreshes again, even on error.
  // Route all async calls via these wrappers, plus refresh() on UI clock ticks.
  async #perform(fn) {
    let work;
    try { work=fn();this.refresh();return await work; }
    finally {this.refresh();}
  }
  open(matchId) {this.#clear();return this.#perform(()=>this.#client.open(matchId));}
  create(settings) {this.#clear();return this.#perform(()=>this.#client.create(settings));}
  poll() {return this.#perform(()=>this.#client.poll());}
  restorePending() {this.#clear();return this.#perform(()=>this.#client.restorePending());}
  retry() {this.#clear();return this.#perform(()=>this.#client.retry());}
  abandonRetry() {return this.#perform(()=>this.#client.abandonRetry());}
  readPly(ply) {this.#clear();return this.#perform(()=>this.#client.readPly(ply));}
  live() {this.#clear();this.#client.live();return this.refresh();}
  requestHint() {return this.#perform(()=>this.#client.requestHint());}
  cancelHint() {return this.#perform(()=>this.#client.cancelHint());}
  flip() {this.#orientation=this.#orientation==='white'?'black':'white';return this.refresh();}
  cancelSelection() {this.#clear();return this.refresh();}

  select(from) {
    this.#clear();
    if(square(from) && this.#client.targets(from).length)
      this.#selection={...context(this.#client.snapshot),from};
    this.refresh();return !!this.#selection;
  }
  async activate(to) {
    if (!square(to) || !this.#client.playable) {this.#clear();this.refresh();return null;}
    if (this.#promotion) return null; // modal owns the choice until close
    const selection=this.#selection;
    if(this.#valid(selection)) {
      if(to===selection.from) {this.cancelSelection();return null;}
      const targets=this.#client.targets(selection.from).filter(m=>m.slice(2,4)===to);
      if(targets.length) {
        if(targets.some(m=>m.length===5)) {
          // Preserve choices/order from Host; no queen default, no invented option.
          if(targets.some(m=>m.length!==5)) {this.cancelSelection();return null;}
          this.#drag=null;this.#promotion={...context(this.#client.snapshot),id:++this.#serial,
            from:selection.from,to,choices:targets};
          this.refresh();return null;
        }
        if(targets.length===1) return this.#play(targets[0]);
      }
    }
    if(this.#client.targets(to).length) this.select(to);
    else this.cancelSelection();
    return null;
  }
  async confirmPromotion(id,uci) {
    const p=this.#promotion;
    if (!p || p.id!==id || !this.#valid(p) || !p.choices.includes(uci) ||
        !this.#client.targets(p.from).includes(uci)) {this.refresh();return null;}
    return this.#play(uci);
  }
  cancelPromotion(id) {
    if (this.#promotion?.id===id) this.#clear();
    return this.refresh();
  }
  beginDrag(from) {
    if (!this.select(from)) return null;
    this.#drag=freeze({...context(this.#client.snapshot),id:++this.#serial,from});
    return this.#drag;
  }
  async drop(token,to) {
    if(!this.#drag || token!==this.#drag || !this.#valid(token) ||
       this.#selection?.from!==token.from) {this.refresh();return null;}
    this.#drag=null;return this.activate(to);
  }
  async #play(uci) {
    const s=this.#client.snapshot;
    if(!this.#client.playable || !this.#client.targets(uci.slice(0,2)).includes(uci)) {
      this.cancelSelection();return null;
    }
    this.#clear();return this.#perform(()=>this.#client.command(s.side_to_move,{type:'play',uci}));
  }
  // Non-play controls keep explicit seat + command. MatchClient/Host authorize
  // pause/resume/claim/undo etc. Never bypass the selection/promotion lane.
  command(asSide,command) {
    if(!sides.includes(asSide) || !command || command.type==='play')
      return Promise.reject(new Error('use board controller for play'));
    this.#clear();return this.#perform(()=>this.#client.command(asSide,command));
  }
}
