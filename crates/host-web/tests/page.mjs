// What the tests do inside a page. `chrome.mjs` and `visits.mjs` call it. The
// session and its client are the ones the site uses.
import {browserHost} from '../web/browser-host.mjs';
import {areKept, askToKeep} from '../web/kept.mjs';
import {openLocalBrowserSession} from '../../../clients/web/browser-session.mjs';

const text = (x) => JSON.stringify(x);
const same = (a, b, why) => { if (text(a) !== text(b)) throw Error(`${why}: ${text(a)} is not ${text(b)}`); };
const fails = async (action, why) => { let e = null; try { await action(); } catch (error) { e = error; } if (!e) throw Error(`${why}: no error`); return String(e); };
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const settings = (initial_ms = 300_000) => ({mode: {type: 'local'}, policy: {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true}, time_control: {initial_ms, increment_ms: 0}});
const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const command = (match_id, rev, uci, request_id = `m${rev}`) => ({version: 1, type: 'command', request_id, match_id, expected_rev: rev, as_side: rev % 2 ? 'black' : 'white', command: {type: 'play', uci}});

const unstored = browserHost('/tk_host_web.wasm', {stored: false, onnote: (note) => notes.push(note)});
/// `way` may stand between the client and the Host.
let session = null, host = null, way = null;
const notes = [], real = browserHost('/tk_host_web.wasm', {onnote: (note) => notes.push(note)});
async function open(openHost = real) {
  way = null;
  const opened = await openLocalBrowserSession('player-1', async (actor) => {
    host = await openHost(actor);
    return {exchange: (request) => way ? way(request) : host.exchange(request), close: () => host.close()};
  });
  return session = opened;
}
const ask = (type, body = {}) => host.exchange({version: 1, type, request_id: crypto.randomUUID(), ...body});
const refusal = (e) => e.why ?? (e instanceof DOMException ? e.name : e.code) ?? `${e} ${e.stack}`;

/// What is in one of the Host's files.
async function stored(name) {
  const folder = await (await navigator.storage.getDirectory()).getDirectoryHandle('thien-ky-host');
  return new Uint8Array(await (await (await folder.getFileHandle(name)).getFile()).arrayBuffer());
}
const version = (bytes) => new DataView(bytes.buffer).getUint32(60);
const stored_version = async (name) => version(await stored(name));
/// Leaves a match as the older site would have. The server makes the older
/// database, see `older.mjs`.
async function older_site() {
  await open();
  const match_id = await page.create(600_000), request = command(match_id, 0, 'e2e4');
  const receipt = await host.exchange(request);
  await session.close();
  const now = await stored('thien-ky.sqlite');
  const older = new Uint8Array(await (await fetch('/older', {method: 'POST', body: now})).arrayBuffer());
  same([version(now), version(older)], [2, 1], 'an older database');
  // Only a Worker may write these files in every browser.
  const writer = new Worker(URL.createObjectURL(new Blob([`onmessage = async ({data}) => {
    const folder = await (await navigator.storage.getDirectory()).getDirectoryHandle('thien-ky-host');
    const file = await (await folder.getFileHandle('thien-ky.sqlite')).createSyncAccessHandle();
    file.truncate(0); file.write(data, {at: 0}); file.flush(); file.close(); postMessage('done');
  }`])));
  await new Promise((done, fail) => { writer.onmessage = done; writer.onerror = (e) => fail(Error(e.message)); writer.postMessage(older); });
  writer.terminate();
  return {match_id, request, receipt, bytes: older.length};
}

const page = window.page = {
  // As `clients/web/host-smoke.mjs` does it with the native Host.
  async flow() {
    let c = (await open()).client, sent = null;
    await c.create(settings());
    const id = c.matchId;
    same([c.snapshot.rev, c.snapshot.legal_moves.length], [0, 20], 'a new match');
    way = async (request) => { await host.exchange(request); sent = request; way = null; throw Error('receipt lost'); };
    await fails(() => c.command('white', {type: 'play', uci: 'e2e4'}), 'the lost receipt');
    const crashed = ask('get_snapshot', {match_id: id}).catch(() => null);
    host.crash(); // no goodbye, as when a tab dies
    await crashed;
    await c.poll();
    same([c.snapshot.rev, c.playable], [1, false], 'started anew, and the move had been stored');
    await session.close();
    c = (await open()).client;
    same(c.pending?.request_id, sent.request_id, 'the journal keeps what is not settled');
    const first = await c.retry();
    same([first.snapshot.rev, c.pending], [1, null], 'played once');
    same(await host.exchange(sent), first, 'the same receipt every time');
    same((await host.exchange({...sent, as_side: 'black'})).code, 'request_conflict', 'one ID, one request');
    await c.poll();
    await c.command('black', {type: 'play', uci: 'e7e5'});
    same((await c.readPly(0)).fen, c.snapshot.initial_fen, 'an earlier position'); c.live();
    await c.command('white', {type: 'pause'}); await c.command('white', {type: 'resume'});
    const before = c.snapshot, flying = [1, 2, 3].map(() => c.poll().catch(String));
    await Promise.all([session.close(), host.close()]);
    await Promise.all(flying);
    await fails(() => host.exchange(sent), 'a closed Host');
    const again = (await open()).client; await again.open(id);
    same([again.pending, again.snapshot.rev, again.snapshot.fen], [null, before.rev, before.fen], 'opened again');
    if (!(again.snapshot.clock.sample_seq > before.clock.sample_seq)) throw Error('sample_seq went back');
    await again.command('white', {type: 'undo'});
    same(again.snapshot.history.length, 1, 'undo');
    await again.command('black', {type: 'resign'});
    same(again.snapshot.outcome.reason, 'resignation', 'resign');
    const pgn = await ask('export_pgn', {match_id: id, expected_rev: again.snapshot.rev});
    const study = await ask('import_pgn', {pgn: pgn.pgn});
    same((await ask('get_study', {study_id: study.study_id})).type, 'study', 'PGN out and in');
    await fails(() => host.exchange({version: 1}), 'no wire message');
    await session.close();
    same(notes.filter((note) => !note.includes('a crash for the tests')), [], 'nothing to complain about');
  },
  // What a refusal looks like through the session, which is free again after it.
  async refused() {
    const other = await real('player-1');
    const refused = await open().catch((e) => e);
    await other.close();
    same([refused.name, refused.why], ['HostRefused', 'in_use'], `two Hosts: ${refused.message}`);
    await open();
    const id = (await session.client.create(settings())).snapshot.match_id;
    await session.close();
    const stranger = await real('player-2');
    const answer = await stranger.exchange({version: 1, type: 'get_snapshot', request_id: 'r', match_id: id});
    await stranger.close();
    same(answer.code, 'not_found', 'the key of the session is who plays');
  },
  // However a download goes wrong, opening ends, says why and frees the lock.
  async trouble() {
    const ended = (opening) => opening.then(async (got) => { await got.close(); return 'open'; }, refusal);
    const wasm = (name) => browserHost(`/trouble/${name}/tk_host_web.wasm`);
    const worker = async (name) => (await import(`/trouble/${name}/browser-host.mjs`)).browserHost('/tk_host_web.wasm')('player-1');
    const started = performance.now(), stalled = open(wasm('no_answer'));
    await sleep(300);
    same(await ended(open()), 'local_host_busy', 'while it still downloads');
    const names = ['stands_still', 'breaks_off', 'cut_short', 'missing', 'other_page'];
    const all = [ended(stalled), ...names.map((name) => ended(wasm(name)('player-1'))), ended(worker('no_worker')), ended(worker('lost_worker')), ended(wasm('slow')('player-1'))];
    same(await Promise.all(all), [...Array(8).fill('download_failed'), 'open'], 'each has its reason');
    const seconds = Math.round((performance.now() - started) / 1000);
    same(await ended(wasm('untyped')('player-1')), 'open', 'the server need not know the type');
    for (const openHost of [wasm('no_answer'), wasm('stands_still'), () => worker('no_worker')]) {
      const opening = ended(open(openHost));
      await sleep(300);
      const at = performance.now();
      dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
      same([await opening, performance.now() - at < 1000], ['left', true], 'leaving the page ends it');
      same(await ended(open()), 'open', 'and the next one is free to open');
    }
    return {seconds};
  },
  // One local match from the first move to mate, each move on the disk.
  async whole_match() {
    const c = (await open()).client;
    await c.create(settings());
    const moves = 'e2e4 e7e5 g1f3 d7d6 d2d4 c8g4 d4e5 g4f3 d1f3 d6e5 f1c4 g8f6 f3b3 d8e7 b1c3 c7c6 c1g5 b7b5 c3b5 c6b5 c4b5 b8d7 e1c1 a8d8 d1d7 d8d7 h1d1 e7e6 b5d7 f6d7 b3b8 d7b8 d1d8'.split(' ');
    const times = [];
    for (const [n, uci] of moves.entries()) {
      const started = performance.now();
      const answer = await c.command(n % 2 ? 'black' : 'white', {type: 'play', uci});
      if (answer.type !== 'receipt') throw Error(text(answer));
      times.push(performance.now() - started);
    }
    same([c.snapshot.outcome.reason, c.snapshot.history.length], ['checkmate', moves.length], 'mate');
    await session.close();
    times.sort((a, b) => a - b);
    return {move_ms: [times[Math.floor(times.length / 2)], times.at(-1)].map((ms) => +ms.toFixed(1))};
  },
  // Against the machine to the end, in both colours and at every level. The
  // person plays moves at random, so most end in mate.
  async machine() {
    const {client: c} = await open(), ends = {}, answers = [];
    let seed = 2463534242;
    const roll = (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
    for (const level of ['easy', 'medium', 'hard', 'auto', 'sovereign']) for (const human_side of ['white', 'black']) {
      await c.create({...settings(8000), mode: {type: 'machine', human_side, level}});
      for (const end = performance.now() + 30_000; !c.snapshot.outcome;) {
        if (performance.now() > end) throw Error(`${level}, ${human_side}: does not end`);
        if (c.snapshot.side_to_move === human_side) {
          const {legal_moves} = c.snapshot, r = await c.command(human_side, {type: 'play', uci: legal_moves[roll(legal_moves.length)]});
          if (r.type !== 'receipt') throw Error(text(r));
        } else {
          const started = performance.now(); await c.poll(); answers.push(performance.now() - started);
          await sleep(5);
        }
      }
      const {outcome, history} = c.snapshot;
      if (outcome.winner === human_side || outcome.reason === 'timeout') throw Error(`${level}, ${human_side}: ${text(outcome)}`);
      ends[`${level} ${human_side}`] = `${outcome.reason} ${history.length}`;
    }
    await c.create(settings());
    const hint = await c.requestHint();
    same([hint.type, c.snapshot.legal_moves.includes(hint.uci)], ['hint', true], 'a hint');
    await session.close();
    same(notes, [], 'nothing to complain about');
    return {ends, slowest_answer_ms: +Math.max(...answers).toFixed(1)};
  },
  // Engines that never work: the Host goes on, and the same one all along.
  async no_engine() {
    for (const name of ['no_engine', 'bad_engine', 'dying_engine']) {
      const heard = [], {browserHost: other} = await import(`/trouble/${name}/browser-host.mjs`);
      await open(other('/tk_host_web.wasm', {onnote: (note) => heard.push(note)}));
      const local = await page.create();
      const hint = (rev) => ask('hint', {match_id: local, expected_rev: rev, as_side: rev % 2 ? 'black' : 'white'});
      same((await hint(0)).code, 'unavailable', `${name}: a hint`);
      const {snapshot: {match_id}} = await ask('create_match', {settings: {...settings(), mode: {type: 'machine', human_side: 'black', level: 'easy'}}});
      for (const end = performance.now() + 20_000; heard.length < 4 && performance.now() < end;) await sleep(20);
      await sleep(1200);
      same((await host.exchange(command(local, 0, 'e2e4'))).type, 'receipt', `${name}: a local match goes on`);
      same((await page.read(match_id)).rev, 0, `${name}: the machine`);
      same([heard.length, heard.every((note) => note.startsWith('tk-engine: '))], [4, true], `${name}: a hint and three tries, ${heard}`);
      await session.close();
      await open();
      for (const end = performance.now() + 20_000; !(await page.read(match_id)).rev;) { if (performance.now() > end) throw Error(`${name}: no move later`); await sleep(20); }
      same((await hint(1)).type, 'hint', `${name}: a hint later`);
      await session.close();
    }
  },
  // Engines that get ready and then say nothing do not keep their places.
  async silent_engine() {
    const opened = async (name) => {
      const heard = [], {browserHost: other} = await import(`/trouble/${name}/browser-host.mjs`);
      await open(other('/tk_host_web.wasm', {onnote: (note) => heard.push(note)}));
      return heard;
    };
    let heard = await opened('silent_hint'), match_id = await page.create();
    const hint = () => ask('hint', {match_id, expected_rev: 0, as_side: 'white'}), started = performance.now();
    same((await hint()).code, 'unavailable', 'a hint, before the page waits no longer');
    const hint_ms = Math.round(performance.now() - started);
    same([(await hint()).type, heard.length], ['hint', 1], 'the next one');
    await session.close();
    heard = await opened('silent_machines');
    const ids = [];
    for (let n = 0; n < 3; n++) ids.push((await ask('create_match', {settings: {...settings(), mode: {type: 'machine', human_side: 'black', level: 'easy'}}})).snapshot.match_id);
    // Ten seconds of silence, in which nobody wakes the Host either. Then new
    // engines have to get ready and think, which takes some machines long.
    const asked = performance.now(), since = () => Math.round(performance.now() - asked);
    while (heard.length < 3) { if (since() > 20_000) throw Error(`still waiting for ${heard}`); await sleep(50); }
    const given_up_ms = since();
    while (text(await Promise.all(ids.map(async (id) => (await page.read(id)).rev))) !== '[1,1,1]') {
      if (since() > given_up_ms + 15_000) throw Error(`three machines do not move, ${heard}`);
      await sleep(50);
    }
    const moved_ms = since();
    match_id = await page.create();
    same([(await hint()).type, heard.length], ['hint', 3], 'and there is a place for a hint');
    await session.close();
    return {hint_ms, given_up_ms, moved_ms};
  },
  // All matches out into a file, on with them somewhere else, and back again.
  async matches() {
    const kinds = ({added, continued, known, different}) => [added, continued, known, different];
    await open();
    // The other place, which is here at the same time because it stores nothing.
    const other = await unstored('player-3');
    const play = async (on, match_id, rev, uci) => same((await on.exchange(command(match_id, rev, uci, crypto.randomUUID()))).type, 'receipt', uci);
    const [a, b] = [await page.create(), await page.create()];
    await play(host, a, 0, 'e2e4'); await play(host, b, 0, 'd2d4');
    const {file} = await host.saveMatches(), all = (await host.loadMatches(file)).matches;
    same(kinds(all), [[], [], all.known, []], 'its own file says nothing new');
    same(kinds((await other.loadMatches(file)).matches), [all.known, [], [], []], 'there');
    await play(other, a, 1, 'e7e5'); await play(other, b, 1, 'd7d5'); await play(host, b, 1, 'g8f6');
    const back = await other.saveMatches();
    await other.close();
    // As a person gives it: a file of the system, not the very same object.
    const given = new File([await back.file.arrayBuffer()], back.file.name);
    const {matches} = await host.loadMatches(given);
    same(kinds(matches), [[], [a], all.known.filter((id) => id !== a && id !== b), [b]], 'back again');
    const last = async (id) => (await page.read(id)).history.at(-1).uci;
    same([await last(a), await last(b)], ['e7e5', 'g8f6'], 'one goes on, the other stays');
    await session.close(); await open();
    same([await last(a), await last(b)], ['e7e5', 'g8f6'], 'and it is stored');
    const no = await host.loadMatches(new Blob(['1. e4 e5 *'])).catch((e) => e);
    same([no.name, no.why], ['MatchesRefused', 'not_saved'], 'some other file');
    await session.close();
    return {matches: back.matches, bytes: back.file.size};
  },
  // A puzzle from the list to the mate, each move after a hint, and all of it into a
  // file and out again. The client of the site has no puzzles yet, so this asks the
  // Host itself.
  async puzzles() {
    await open();
    const sent = [], send = async (type, body) => {
      const request = {version: 1, type, request_id: crypto.randomUUID(), ...body}, answer = await host.exchange(request);
      if (answer.type === 'error') throw Error(`${type}: ${text(answer)}`);
      sent.push([request, answer]); return answer;
    };
    const list = (solved) => ask('list_puzzles', {difficulty: 'hard', solved, page_size: 50, cursor: null});
    const {items: [{puzzle}], total_points} = await list('unsolved');
    let {snapshot: s} = await send('select_puzzle', {puzzle_id: puzzle.puzzle_id});
    const at = () => ({match_id: s.match_id, expected_rev: s.rev, as_side: puzzle.solver_side}), times = [];
    while (s.status === 'active') {
      const {hint, snapshot} = await send('puzzle_hint', {...at(), level: 'move'}); s = snapshot;
      const started = performance.now();
      ({snapshot: s} = await send('command', {...at(), command: {type: 'play', uci: hint.uci}}));
      times.push(performance.now() - started);
    }
    same([s.status, s.attempt_points, s.history.length], ['solved', 180, 2 * puzzle.mate_in - 1], 'solved with help');
    const {line} = await send('puzzle_solution', at());
    same(line.length, 2 * puzzle.mate_in - 1, 'the solution');
    await session.close(); await open();
    for (const [request, answer] of sent) same(await host.exchange(request), answer, 'the same receipt');
    const {items, total_points: points} = await list('solved');
    same([items.at(-1).progress.match_id.slice(0, 4), points], ['puz-', total_points + 180], 'the list knows');
    const {file} = await host.saveMatches(), other = await unstored('player-3');
    same((await other.loadMatches(file)).puzzles.added.includes(s.match_id), true, 'there');
    await other.close(); await session.close();
    return {mate_in: puzzle.mate_in, slowest_move_ms: +Math.max(...times).toFixed(1)};
  },
  // What the older site has stored is there after the upgrade, in the browser's
  // own files.
  async upgraded() {
    const {match_id, request, receipt, bytes} = await older_site();
    let told = 0;
    const started = performance.now(), openHost = browserHost('/tk_host_web.wasm', {onnote: (note) => notes.push(note), onupgrade: () => told++});
    await open(openHost);
    const ms = Math.round(performance.now() - started);
    same(await host.exchange(request), receipt, 'the same receipt');
    same((await page.read(match_id)).rev, 1, 'and it goes on');
    await session.close();
    same([await stored_version('thien-ky.sqlite'), await stored_version('thien-ky.sqlite.bak')], [2, 1], 'upgraded, with a copy');
    await open(openHost); await session.close();
    same(told, 1, 'once');
    return {ms, bytes};
  },
  // The disk stands still for longer than a Host may take to open, at the first
  // write to the older database. That is no reason to give up, but leaving the
  // page is, and so is the limit for upgrades: then the next one is free to open.
  async slow_upgrade() {
    const {request, receipt} = await older_site(), {browserHost: slow} = await import('/trouble/slow_disk/browser-host.mjs');
    const start = () => {
      const from = performance.now(), since = () => Math.round(performance.now() - from), state = {};
      const told = new Promise((tell) => { state.opening = open(slow('/tk_host_web.wasm', {onupgrade: () => { state.told_ms = since(); tell(); }})).then(() => 'open', refusal).finally(() => { state.ms = since(); }); });
      return {state, told: Promise.race([told, state.opening])};
    };
    const left = start(); await left.told; await sleep(300);
    const at = performance.now();
    dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
    same([await left.state.opening, performance.now() - at < 1000], ['left', true], 'leaving the page ends it');
    // Nobody waits five minutes here: that one limit comes at once.
    const {setTimeout: really} = window;
    window.setTimeout = (action, ms, ...more) => really(action, ms === 300_000 ? 500 : ms, ...more);
    const late = start();
    same(await late.state.opening, 'not_started', 'the limit');
    window.setTimeout = really;
    same(await stored_version('thien-ky.sqlite'), 1, 'nothing has changed');
    const patient = start();
    same(await patient.state.opening, 'open', 'a slow disk');
    same(await host.exchange(request), receipt, 'the same receipt');
    await session.close();
    same(await stored_version('thien-ky.sqlite'), 2, 'upgraded');
    const {told_ms, ms} = patient.state;
    if (ms < 12_000) throw Error(`the disk was not slow: ${ms} ms`);
    return {told_ms, ms};
  },
  // Playing without saving: the same Host, and nothing of it stays.
  async unstored() {
    const h = await unstored('player-1'), mode = {type: 'machine', human_side: 'black', level: 'easy'};
    const send = (type, body) => h.exchange({version: 1, type, request_id: crypto.randomUUID(), ...body});
    const {snapshot: {match_id}} = await send('create_match', {settings: {...settings(), mode}});
    const read = async () => (await send('get_snapshot', {match_id})).snapshot;
    for (const end = performance.now() + 20_000; !(await read()).rev;) { if (performance.now() > end) throw Error(`no move: ${notes}`); await sleep(20); }
    const {file} = await h.saveMatches();
    h.crash();
    await sleep(100);
    same((await read().catch((e) => e)).why, 'lost', 'nobody is told that it never was');
    await h.close();
    const anew = await unstored('player-1');
    same((await anew.loadMatches(file)).matches.added, [match_id], 'only the file has it');
    await anew.close();
  },
  /// The same through the session, which needs more of the browser than the Host.
  session_unstored: () => open(unstored).then(async () => { await session.close(); return 'open'; }, refusal),
  /// The Host alone, as it usually is.
  direct: () => real('player-1').then(async (h) => { await h.close(); return 'open'; }, refusal),
  // Firefox asks the person, and until then there is no answer.
  async kept() {
    const before = await areKept();
    const asked = await Promise.race([askToKeep(), sleep(3000).then(() => 'no answer yet')]);
    same([typeof before, asked === 'no answer yet' || typeof asked === 'boolean'], ['boolean', true], 'kept');
    return {before, asked};
  },
  // The Host ends a match by itself when time is up.
  async flag() {
    await open();
    const {snapshot: {match_id}} = await ask('create_match', {settings: settings(500)});
    await sleep(1000);
    const {snapshot: s} = await ask('get_snapshot', {match_id});
    await session.close();
    same([s.rev, s.outcome?.reason, s.clock.white_ms], [1, 'timeout', 0], 'flag');
  },
  // The browser may keep a page that was left and bring it back. Only the
  // events are real here, the browser does not do it.
  async left() {
    await open();
    const {signal} = session;
    dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
    same(signal.aborted, true, 'the page is told');
    await session.close();
    await fails(() => ask('get_study', {study_id: 'none'}), 'left');
    await open();
    dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true}));
    same([session.signal.aborted, (await ask('get_study', {study_id: 'none'})).code], [false, 'not_found'], 'the next one undisturbed');
    await session.close();
  },
  // Single steps, for what takes more than one page.
  hold: () => open().then(() => 'open', refusal),
  notes: () => notes,
  create: async (ms) => (await ask('create_match', {settings: settings(ms)})).snapshot.match_id,
  read: async (match_id) => (await ask('get_snapshot', {match_id})).snapshot,
  send: (request) => host.exchange(request).catch((e) => ({rejected: String(e)})),
  async leave() {
    await open();
    const request = command(await page.create(600_000), 0, 'e2e4');
    return {request, answer: await host.exchange(request)};
  },
  resend: ({request}) => page.send(request),
  // Reloads itself in the middle of a command, again and again: as it is sent,
  // when it has been stored but nobody knows, or at any moment.
  async reloads() {
    const state = JSON.parse(sessionStorage.reloads ?? '{"round":0,"unheard":0,"heard":0,"not_sent":0}');
    const go = () => { location.reload(); return new Promise(() => {}); };
    const {client: c} = await open();
    if (state.match) {
      const {rev} = await page.read(state.match);
      if (c.pending) {
        same(c.pending.expected_rev, state.rev, 'what was sent last');
        same((await c.retry()).snapshot?.rev, state.rev + 1, 'done'); state.unheard++;
        same((await page.read(state.match)).rev, state.rev + 1, 'once');
      } else if (rev > state.rev) state.heard++; else state.not_sent++;
    }
    if (state.round < 24) {
      // A new match now and then, before the repetition ends the old one.
      if (state.round % 8 === 0) state.match = (await c.create(settings(3_600_000))).snapshot.match_id;
      await c.open(state.match);
      const how = state.round++ % 3;
      state.rev = c.snapshot.rev;
      sessionStorage.reloads = text(state);
      if (how === 0) way = (request) => { host.exchange(request).catch(() => {}); return go(); };
      if (how === 1) way = async (request) => { await host.exchange(request); return go(); };
      if (how === 2) setTimeout(go, Math.random() * 30);
      c.command(c.snapshot.side_to_move, {type: 'play', uci: MOVES[state.rev % 4]}).catch(() => {});
      await new Promise(() => {});
    }
    delete sessionStorage.reloads;
    await session.close();
    return state;
  },
  // Leaving the page writes the clock, so a reload gives no time back.
  async clock() {
    const state = JSON.parse(sessionStorage.clock ?? '{"ms_given_back":[]}');
    await open();
    if (state.match) state.ms_given_back.push((await page.read(state.match)).clock.white_ms - state.white_ms);
    else state.match = await page.create(60_000);
    if (state.ms_given_back.length < 5) {
      await sleep(400);
      state.white_ms = (await page.read(state.match)).clock.white_ms;
      sessionStorage.clock = text(state);
      location.reload(); await new Promise(() => {});
    }
    delete sessionStorage.clock;
    await session.close();
    if (Math.max(...state.ms_given_back) > 0) throw Error(text(state));
    return state.ms_given_back;
  },
  // Plays without end and keeps what was last asked and answered, until killed.
  async endless(match_id, rev) {
    for (;; rev++) {
      if (rev >= 12) { match_id = await page.create(3_600_000); rev = 0; }
      const request = command(match_id, rev, MOVES[rev % 4]);
      window.tell(text({request}));
      window.tell(text({request, answer: await host.exchange(request)}));
    }
  },
};

// page.html?run=flow,flag&turn=1 runs by itself and reports to `visits.mjs`.
const query = new URLSearchParams(location.search), run = query.get('run');
// A browser may open old pages again after a crash; those stay idle.
if (run && await (await fetch(`/turn/${query.get('turn')}`)).text() === 'yes') {
  const report = {browser: navigator.userAgent}, data = JSON.parse(query.get('data') ?? 'null');
  for (const name of run.split(',')) {
    try { report[name] = (await page[name](data)) ?? 'ok'; } catch (e) { report[name] = `FAIL ${refusal(e)}`; }
  }
  document.getElementById('result').textContent = text(report);
  await fetch('/report', {method: 'POST', body: text(report)});
}
