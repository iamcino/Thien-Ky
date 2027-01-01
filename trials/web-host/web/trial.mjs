// Trial scenarios, run by run.mjs in a real browser. MatchClient is Team A's
// own file, served unchanged.
import {BrowserHost, openJournal} from './browser-host.mjs';
import {MatchClient} from '/a3/match-client.mjs';

const same = (a, b, why) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw Error(`${why}: ${JSON.stringify(a)} is not ${JSON.stringify(b)}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const settings = (initial_ms = 300000) => ({mode: {type: 'local'}, policy: {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true}, time_control: {initial_ms, increment_ms: 0}});
const open = (options) => BrowserHost.open('/host.wasm', options);
const ask = (host, type, rest = {}) => host.exchange({version: 1, type, request_id: crypto.randomUUID(), ...rest});
const refusal = (e) => [e.why ?? String(e), ...(e.notes ?? [])].join(': ');

const trial = {
  // The run of clients/web/host-smoke.mjs, here with the Host in the browser.
  async flow() {
    let host = await open(), lose = false, sent;
    const journal = await openJournal();
    const exchange = async (r) => { const a = await host.exchange(r); if (lose) { lose = false; sent = r; throw Error('receipt lost'); } return a; };
    let c = new MatchClient(exchange, {journal});
    await c.create(settings());
    const id = c.matchId;
    same([c.snapshot.rev, c.snapshot.legal_moves.length], [0, 20], 'new match');
    lose = true;
    let lost = false;
    await c.command('white', {type: 'play', uci: 'e2e4'}).catch(() => { lost = true; });
    same([lost, await journal.load()], [true, sent], 'the journal keeps what is not settled');
    host.crash(); // no goodbye, as when a tab dies
    await sleep(50);
    c = new MatchClient(exchange, {journal});
    await c.restorePending(); await c.poll();
    same([c.snapshot.rev, c.playable], [1, false], 'the move had been stored');
    const first = await c.retry();
    same([first.snapshot.rev, c.snapshot.history.length, await journal.load()], [1, 1, null], 'replayed once');
    same(await host.exchange(sent), first, 'the same receipt every time');
    same((await host.exchange({...sent, as_side: 'black'})).code, 'request_conflict', 'one ID, one payload');
    await c.command('black', {type: 'play', uci: 'e7e5'});
    same((await c.readPly(0)).fen, c.snapshot.initial_fen, 'review'); c.live();
    await c.command('white', {type: 'pause'}); await c.command('white', {type: 'resume'});
    const before = c.snapshot;
    await host.close(); host = await open();
    const again = new MatchClient(host.exchange); await again.open(id);
    same([again.snapshot.rev, again.snapshot.fen], [before.rev, before.fen], 'reopened');
    if (!(again.snapshot.clock.sample_seq > before.clock.sample_seq)) throw Error('sample_seq went back');
    await again.command('white', {type: 'undo'});
    same(again.snapshot.history.length, 1, 'undo');
    same((await again.requestHint()).type, 'hint', 'a hint from the engine');
    await again.command('black', {type: 'resign'});
    same(again.snapshot.outcome.reason, 'resignation', 'resign');
    const pgn = await ask(host, 'export_pgn', {match_id: id, expected_rev: again.snapshot.rev});
    const study = await ask(host, 'import_pgn', {pgn: pgn.pgn});
    same([study.type, (await ask(host, 'get_study', {study_id: study.study_id ?? study.study?.study_id})).type], ['imported_study', 'study'], 'study');
    await host.close();
    return {notes: host.notes};
  },
  // The real engine behind the Host's search seam, in its own Worker.
  async machine() {
    const host = await open(), seen = {}, answers = [];
    for (const level of ['easy', 'medium', 'hard', 'auto', 'sovereign']) for (const human of ['white', 'black']) {
      const c = new MatchClient(host.exchange);
      await c.create({...settings(20000), mode: {type: 'machine', human_side: human, level}});
      for (let n = 0; n < 4 && !c.snapshot.outcome; n++) {
        for (const end = performance.now() + 15000; c.snapshot.side_to_move !== human && !c.snapshot.outcome;) {
          if (performance.now() > end) throw Error(`${level} ${human}: no move`);
          const t = performance.now(); await c.poll(); answers.push(performance.now() - t); await sleep(10);
        }
        if (c.snapshot.outcome) break;
        const legal = c.snapshot.legal_moves, r = await c.command(human, {type: 'play', uci: legal[(n * 7 + 3) % legal.length]});
        if (r.type !== 'receipt') throw Error(JSON.stringify(r));
      }
      seen[`${level} ${human}`] = c.snapshot.history.length;
      if (!c.snapshot.outcome) await c.command(human, {type: 'resign'});
    }
    // An undo ends a search that would go on for seconds.
    const c = new MatchClient(host.exchange);
    await c.create({...settings(600000), mode: {type: 'machine', human_side: 'white', level: 'sovereign'}});
    await c.command('white', {type: 'play', uci: 'e2e4'}); await sleep(200);
    await c.command('white', {type: 'undo'});
    await sleep(300); await c.poll();
    same([c.snapshot.rev, c.snapshot.history.length], [2, 0], 'undone while it was thinking');
    await host.close();
    same(host.notes, [], 'nothing to complain about');
    return {seen, slowest_answer_ms: +Math.max(...answers).toFixed(1)};
  },
  // The Host ends a game by itself when time is up, without any message.
  async flag() {
    const host = await open(), c = new MatchClient(host.exchange);
    await c.create(settings(700)); await sleep(1500); await c.poll();
    const s = c.snapshot; await host.close();
    same([s.rev, s.outcome?.reason, s.clock.white_ms], [1, 'timeout', 0], 'flag');
    return s.outcome;
  },
  async speed(n = 300) {
    const started = performance.now(), host = await open(), opened = performance.now() - started;
    const c = new MatchClient(host.exchange); await c.create(settings(3600000));
    const moves = ['g1f3', 'g8f6', 'f3g1', 'f6g8'], times = [], reads = [];
    for (let i = 0; i < n; i++) {
      // Four times the same position is only a claim, so start again before five.
      if (i % 12 === 0) await c.create(settings(3600000));
      const side = i % 2 ? 'black' : 'white', t = performance.now();
      const r = await c.command(side, {type: 'play', uci: moves[i % 4]});
      times.push(performance.now() - t);
      if (r.type !== 'receipt') throw Error(JSON.stringify(r));
      const u = performance.now(); await c.poll(); reads.push(performance.now() - u);
    }
    await host.close();
    const at = (list, q) => +list.sort((a, b) => a - b)[Math.floor(list.length * q)].toFixed(2);
    return {open_ms: Math.round(opened), move_p50: at(times, .5), move_p95: at(times, .95), move_max: at(times, .9999), poll_p50: at(reads, .5)};
  },
  // A real search in its own Worker does not hold up the Host, and ends at once
  // when its Worker is ended. It is not joined to the Host.
  async engine() {
    const module = await WebAssembly.compileStreaming(fetch('/engine.wasm'));
    const code = `onmessage = ({data}) => WebAssembly.instantiate(data, {}).then((i) => { postMessage('ready'); postMessage(i.exports.main(0, 0)); })`;
    const url = URL.createObjectURL(new Blob([code], {type: 'text/javascript'}));
    const start = () => new Promise((resolve) => { const w = new Worker(url), t = performance.now(); w.onmessage = () => resolve([w, performance.now() - t]); w.postMessage(module); });
    const host = await open(), c = new MatchClient(host.exchange); await c.create(settings());
    const starts = [], ends = [], polls = [];
    for (let i = 0; i < 8; i++) {
      const [worker, ms] = await start(); starts.push(ms);
      for (let j = 0; j < 10; j++) { const t = performance.now(); await c.poll(); polls.push(performance.now() - t); await sleep(5); }
      const t = performance.now(); worker.terminate(); ends.push(performance.now() - t);
    }
    const [worker] = await start();
    const result = await new Promise((r) => { worker.onmessage = ({data}) => r(data); });
    same(result, 0, 'the engine checks itself');
    await host.close();
    const max = (list) => +Math.max(...list).toFixed(1);
    return {start_max: max(starts), end_max: max(ends), poll_while_searching_max: max(polls)};
  },
  // For run-visits.mjs: leaves a match behind, with one receipt to compare.
  async leave() {
    trial.host = await open();
    trial.host.onlost = () => { trial.lost = true; };
    const match_id = await trial.create(600000);
    const request = {version: 1, type: 'command', request_id: 'r0', match_id, expected_rev: 0, as_side: 'white', command: {type: 'play', uci: 'e2e4'}};
    return {request, answer: await trial.host.exchange(request)};
  },
  resend: ({request}) => trial.host.exchange(request),
  // Tabs.
  async hold() { try { trial.host = await open(); trial.host.onlost = () => { trial.lost = true; }; return 'open'; } catch (e) { return refusal(e); } },
  async take() { try { trial.host = await open({takeOver: true}); return 'open'; } catch (e) { return refusal(e); } },
  async drop() { await trial.host.close(); return !!trial.lost; },
  isLost: async () => !!trial.lost,
  create: async (ms) => (await ask(trial.host, 'create_match', {settings: settings(ms)})).snapshot.match_id,
  send: (request) => trial.host.exchange(request).catch((e) => ({rejected: String(e)})),
  read: async (match_id) => (await ask(trial.host, 'get_snapshot', {match_id})),
  notes: async () => trial.host.notes,
  // Plays without end and says which receipts have arrived, until killed.
  async endless(match_id, rev, tell) {
    const moves = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
    for (let i = rev; ; i++) {
      if (i && i % 12 === 0) { match_id = await trial.create(3600000); tell({match_id}); i = 0; }
      const request = {version: 1, type: 'command', request_id: crypto.randomUUID(), match_id, expected_rev: i, as_side: i % 2 ? 'black' : 'white', command: {type: 'play', uci: moves[i % 4]}};
      tell({request});
      tell({request, answer: await trial.host.exchange(request)});
    }
  },
};
window.trial = trial;

// trial.html?run=flow,flag runs by itself and reports to run-visits.mjs.
const query = new URLSearchParams(location.search), run = query.get('run');
// A browser may open old pages again after a crash; those stay idle.
if (run && await (await fetch(`/turn?${query.get('turn')}`)).text() === 'yes') {
  const report = {browser: navigator.userAgent}, data = JSON.parse(query.get('data') ?? 'null');
  for (const name of run.split(',')) {
    try { report[name] = (await trial[name](...(name === 'resend' ? [data] : []))) ?? 'ok'; }
    catch (e) { report[name] = `FAIL ${refusal(e)} ${e.stack}`; }
  }
  document.getElementById('result').textContent = JSON.stringify(report);
  await fetch('/report', {method: 'POST', body: JSON.stringify(report)});
}
