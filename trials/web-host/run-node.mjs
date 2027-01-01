// node run-node.mjs HOST.wasm
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {Worker as Thread} from 'node:worker_threads';
const module = new WebAssembly.Module(fs.readFileSync(process.argv[2]));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, ms = 15000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(5)) { const v = await what(); if (v) return v; } throw Error('waited too long for ' + what); };
let ids = 0;
async function open(folder) {
  const t = new Thread(new URL('./node-shim.mjs', import.meta.url), {workerData: {folder, script: String(new URL('./web/host-worker.mjs', import.meta.url))}});
  const waiting = new Map(), notes = [], states = [];
  t.on('error', (e) => notes.push(String(e.stack)));
  t.on('message', (m) => { if (m.type === 'answer') { const a = JSON.parse(m.text); waiting.get(a.request_id)?.(a); } else if (m.type === 'note') notes.push(m.text); else states.push(m.type); });
  t.postMessage({type: 'open', module});
  await until(() => states.includes('ready') || notes.length);
  assert.deepEqual([states, notes], [['ready'], []]);
  const ask = (type, rest = {}) => new Promise((resolve) => { const request_id = rest.request_id ?? 'r' + ++ids; waiting.set(request_id, resolve); t.postMessage({type: 'message', text: JSON.stringify({version: 1, type, ...rest, request_id})}); });
  return {
    notes, ask, kill: () => t.terminate(),
    close: async () => { t.postMessage({type: 'close'}); await until(() => states.includes('closed')); await t.terminate(); assert.deepEqual(notes, []); },
    create: async (mode, ms = 300000) => (await ask('create_match', {settings: {mode, policy: {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true}, time_control: {initial_ms: ms, increment_ms: 0}}})).snapshot,
    read: async (match_id) => (await ask('get_snapshot', {match_id})).snapshot,
    act: async (match_id, expected_rev, as_side, command, rest = {}) => ask('command', {match_id, expected_rev, as_side, command, ...rest}),
  };
}
const checks = {
  async local(folder) {
    let h = await open(folder);
    const {match_id: m} = await h.create({type: 'local'});
    const first = await h.act(m, 0, 'white', {type: 'play', uci: 'e2e4'}, {request_id: 'first'});
    assert.equal(first.type, 'receipt');
    await h.kill(); h = await open(folder); // no goodbye
    assert.deepEqual(await h.act(m, 0, 'white', {type: 'play', uci: 'e2e4'}, {request_id: 'first'}), first);
    assert.equal((await h.act(m, 1, 'black', {type: 'undo'})).type, 'receipt');
    await h.close();
  },
  async flag(folder) {
    const h = await open(folder), {match_id: m} = await h.create({type: 'local'}, 500);
    await sleep(900);
    assert.equal((await h.read(m)).outcome?.reason, 'timeout');
    await h.close();
  },
  async machine(folder) {
    const h = await open(folder), seen = {};
    for (const level of ['easy', 'medium', 'hard', 'auto', 'sovereign']) for (const human_side of ['white', 'black']) {
      let s = await h.create({type: 'machine', human_side, level}, 20000);
      for (let n = 0; n < 6 && !s.outcome; n++) {
        if (s.side_to_move === human_side) {
          const uci = s.legal_moves[(n * 7 + 3) % s.legal_moves.length];
          const a = await h.act(s.match_id, s.rev, human_side, {type: 'play', uci});
          assert.equal(a.type, 'receipt', JSON.stringify(a)); s = a.snapshot;
        }
        if (!s.outcome && s.side_to_move !== human_side) s = await until(async () => { const t = await h.read(s.match_id); return (t.outcome || t.side_to_move === human_side) && t; });
      }
      seen[`${level} ${human_side}`] = s.history.length;
      if (!s.outcome) await h.act(s.match_id, s.rev, human_side, {type: 'resign'});
    }
    await h.close(); return seen;
  },
  async hint_undo_restart(folder) {
    let h = await open(folder);
    const local = await h.create({type: 'local'});
    const hint = await h.ask('hint', {match_id: local.match_id, expected_rev: 0, as_side: 'white'});
    assert.ok(hint.type === 'hint' && local.legal_moves.includes(hint.uci), JSON.stringify(hint));
    const asked = h.ask('hint', {match_id: local.match_id, expected_rev: 0, as_side: 'white', request_id: 'gone'});
    await sleep(100);
    await h.ask('cancel_hint', {match_id: local.match_id, target_request_id: 'gone'});
    assert.equal((await asked).code, 'cancelled');
    // Full strength thinks for seconds: the Host answers meanwhile, and an undo ends it.
    const {match_id: m} = await h.create({type: 'machine', human_side: 'white', level: 'sovereign'}, 600000);
    await h.act(m, 0, 'white', {type: 'play', uci: 'e2e4'});
    let slowest = 0;
    for (let i = 0; i < 30; i++) { const t = performance.now(); assert.equal((await h.read(m)).rev, 1); slowest = Math.max(slowest, performance.now() - t); await sleep(10); }
    assert.equal((await h.act(m, 1, 'white', {type: 'undo'})).snapshot.rev, 2);
    await h.act(m, 2, 'white', {type: 'play', uci: 'd2d4'});
    await sleep(200); await h.kill(); // while it thinks
    h = await open(folder);
    const s = await until(async () => { const t = await h.read(m); return t.rev >= 4 && t; });
    assert.deepEqual([s.rev, s.history.length, s.history[0].uci], [4, 2, 'd2d4']);
    await h.close(); return {slowest_answer_while_thinking_ms: +slowest.toFixed(1)};
  },
};
const results = await Promise.all(Object.entries(checks).map(async ([name, check]) => {
  const folder = fs.mkdtempSync(join(tmpdir(), 'tk-node-')), started = Date.now();
  try { return [1, 'ok  ', name, JSON.stringify(await check(folder)) ?? '', Date.now() - started + ' ms']; }
  catch (e) { return [0, 'FAIL', name, e.stack]; }
  finally { fs.rmSync(folder, {recursive: true, force: true}); }
}));
for (const [, ...line] of results) console.log(...line);
process.exit(results.every(([ok]) => ok) ? 0 : 1);
