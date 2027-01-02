// The engine behind the Host, under Node like `host-worker.test.mjs`: the real
// program in real threads, which stand in for the browser's Workers.
// node --test --test-force-exit crates/host-web/tests/engines.test.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {Engines} from '../web/engines.mjs';
import {Disk, EngineWorker, HostWorker} from './disk.mjs';

const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const until = async (what, ms = 20_000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(3)) { const v = await what(); if (v) return v; } throw Error(`waited too long: ${what}`); };
const dice = (seed) => (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
const side = (s) => s.side_to_move;
const act = (h, s, as_side, command) => h.ask('command', {match_id: s.match_id, expected_rev: s.rev, as_side, command});
const machine = (human_side, level) => ({type: 'machine', human_side, level});
// Not in the opening book of the engine, or the machine would not have to think.
const OFF_BOOK = ['h2h4', 'a2a4'];

test('each match keeps its Worker, and cancelling ends it', () => {
  const made = [], results = [];
  const engines = new Engines(() => {
    const worker = {asks: [], ended: false, postMessage: ({ask}) => worker.asks.push(ask), terminate: () => { worker.ended = true; }};
    made.push(worker); return worker;
  }, (...result) => results.push(result));
  const answer = (n, data) => made[n].onmessage({data});
  assert.equal(engines.search(1, 'a', 'a1'), true);
  assert.deepEqual(made[0].asks, [], 'not before it is there');
  answer(0, 'ready');
  assert.deepEqual(made[0].asks, ['a1']);
  assert.equal(engines.search(2, 'a', 'a2'), false, 'one at a time');
  answer(0, 'found a1');
  assert.equal(engines.search(3, 'a', 'a3'), true);
  assert.deepEqual(made[0].asks, ['a1', 'a3'], 'the same one again');
  engines.cancel(3);
  assert.ok(made[0].ended);
  answer(0, 'too late');
  engines.cancel(3); engines.cancel(99); engines.forget('unknown');
  assert.deepEqual(results, [[1, 'found a1']]);

  // Three at most. An idle one makes room, the one not used for longest.
  for (const [id, key] of [[4, 'b'], [5, 'c'], [6, 'd']]) { assert.ok(engines.search(id, key, key)); answer(id - 3, 'ready'); }
  assert.equal(engines.search(7, 'e', 'e'), false, 'all busy');
  answer(3, 'found d'); answer(2, 'found c');
  assert.ok(engines.search(8, 'd', 'd again'));
  answer(3, 'found d again');
  assert.ok(engines.search(9, 'e', 'e'));
  assert.deepEqual(made.map((worker) => worker.ended), [true, false, true, false, false]);

  // A Worker that breaks says so once, and the next search gets a new one.
  results.length = 0;
  answer(1, null); answer(1, 'never');
  let prevented = 0; const error = {preventDefault: () => { prevented++; }};
  made[4].onerror(error); made[4].onerror(error);
  assert.equal(prevented, 2, 'or the page would take it for the Host');
  assert.deepEqual(results, [[4, ''], [9, '']]);
  assert.ok(made[1].ended && made[4].ended);
  assert.ok(engines.search(10, 'b', 'b'));
  assert.equal(made.length, 6);
  engines.forget('b');
  assert.ok(made[5].ended);
  answer(5, 'ready');
  assert.deepEqual(made[5].asks, [], 'too late to ask it');
  engines.close();
  assert.ok(made.every((worker) => worker.ended));
});

test('a Worker that never comes is given up', (t) => {
  t.mock.timers.enable({apis: ['setTimeout']});
  const made = [], results = [];
  const engines = new Engines(() => {
    const worker = {ended: false, postMessage() {}, terminate: () => { worker.ended = true; }};
    made.push(worker); return worker;
  }, (...result) => results.push(result));
  for (const key of ['silent', 'thinks']) engines.search(made.length, key, 'ask');
  made[1].onmessage({data: 'ready'});
  t.mock.timers.tick(7_999);
  assert.deepEqual(results, []);
  t.mock.timers.tick(1);
  assert.deepEqual([results, made.map((worker) => worker.ended)], [[[0, '']], [true, false]], 'only the one that gave no sign');
  assert.ok(engines.search(2, 'silent', 'ask'));
  assert.equal(made.length, 3, 'and the next search gets a new one');
  engines.close();
  t.mock.timers.tick(60_000);
  assert.equal(results.length, 1);
});

// `search` is called from within the Host, so it may neither throw nor answer.
test('whatever fails in a Worker, the search has failed and no more', (t) => {
  t.mock.timers.enable({apis: ['setTimeout']});
  const results = [], why = [], made = [];
  let fault = null;
  const engines = new Engines(() => {
    if (fault === 'start') throw Error('no Worker');
    const worker = {postMessage() { if (fault === 'think') throw Error('no message'); }, terminate() { worker.ended = true; }};
    made.push(worker); return worker;
  }, (...result) => results.push(result), (text) => why.push(text));
  const search = (id) => { assert.equal(engines.search(id, 'a', 'ask'), true, 'not busy, or the Host would try for ever'); assert.deepEqual(results, [], 'not yet'); };
  const failed = (id) => { t.mock.timers.tick(0); assert.deepEqual(results.splice(0), [[id, '']]); assert.equal(why.splice(0).length, 1); };

  fault = 'start'; search(1); failed(1);
  search(2); engines.cancel(2); t.mock.timers.tick(0);
  assert.deepEqual(results, [], 'cancelled in between');
  fault = 'think'; search(3); made[0].onmessage({data: 'ready'}); failed(3);
  assert.ok(made[0].ended);
  fault = null; search(4); made[1].onmessage({data: 'ready'}); made[1].onmessage({data: 'found'});
  assert.deepEqual(results.splice(0), [[4, 'found']]);
  fault = 'think'; search(5); failed(5); // one that was there already
  fault = null; search(6); made[2].onmessageerror({}); failed(6);
  fault = 'start'; search(7); engines.close(); t.mock.timers.tick(60_000);
  assert.deepEqual([results, why], [[], []]);
});

// The same with the real Host: a hint is refused, the machine tries three times,
// and every other match goes on.
for (const fault of ['start', 'open', 'think', 'load', 'run', 'messageerror']) test(`the Host outlives an engine that fails: ${fault}`, async (t) => {
  t.after(() => { EngineWorker.fault = null; });
  const h = await HostWorker.open(new Disk()), {snapshot: local} = await h.create();
  EngineWorker.fault = fault;
  const hint = await h.ask('hint', {match_id: local.match_id, expected_rev: 0, as_side: 'white'});
  assert.equal(hint?.code, 'unavailable', `${h.state}: ${JSON.stringify(hint)}`);
  const before = EngineWorker.tries, {snapshot: s} = await h.create(300_000, machine('black', 'easy'));
  await until(() => EngineWorker.tries === before + 3);
  await sleep(1200); // the Host tries again after a second what it could not start
  assert.equal(EngineWorker.tries, before + 3, 'three for a turn');
  assert.equal((await h.play(local.match_id, 0, 'e2e4')).type, 'receipt');
  assert.equal((await h.read(s.match_id)).rev, 0);
  assert.deepEqual([h.state, h.notes.length, h.notes.every((note) => note.startsWith('tk-engine: '))], ['ready', 4, true], h.notes.join());
  assert.ok(EngineWorker.all.every((worker) => worker.ended), 'no Worker is left behind');

  // Once engines work again, so does everything else.
  EngineWorker.fault = null;
  assert.equal((await h.ask('hint', {match_id: local.match_id, expected_rev: 1, as_side: 'black'})).type, 'hint');
  h.close();
});

test('no search may take for ever, and its limit ends with it', (t) => {
  let now = 0;
  t.mock.method(performance, 'now', () => now);
  t.mock.timers.enable({apis: ['setTimeout']});
  const pass = (ms) => { now += ms; t.mock.timers.tick(ms); };
  const made = [], results = [];
  const engines = new Engines(() => {
    const worker = {asks: [], postMessage: ({ask}) => worker.asks.push(ask), terminate() { worker.ended = true; }};
    made.push(worker); return worker;
  }, (...result) => results.push(result));
  const say = (n, data) => made[n].onmessage({data});
  const after = (ms, result, why) => { pass(ms - 1); assert.deepEqual(results, [], why); pass(1); assert.deepEqual(results.splice(0), [result], why); };

  // The page waits ten seconds for a hint, and does not care what took them.
  engines.search(1, 'hints', 'a'); pass(7_000); say(0, 'ready'); after(2_000, [1, ''], 'a hint, with the time to open');
  assert.ok(made[0].ended); say(0, 'too late');
  engines.search(2, 'match', 'b'); pass(7_000); say(1, 'ready'); after(10_000, [2, ''], 'a machine, without it');

  // One that is used again: the old limit is gone, and there is a new one.
  for (const [n, key, limit] of [[2, 'hints', 9_000], [3, 'match', 10_000]]) {
    engines.search(10, key, 'c'); say(n, 'ready'); pass(5_000); say(n, 'found');
    assert.deepEqual(results.splice(0), [[10, 'found']]);
    pass(60_000);
    assert.ok(!made[n].ended, 'nobody waits for an idle one');
    engines.search(11, key, 'd'); after(limit, [11, ''], `${key}, silent the second time`);
    assert.deepEqual([made[n].ended, made[n].asks], [true, ['c', 'd']]);
  }

  // Nothing comes after the end.
  engines.search(20, 'hints', 'e'); say(4, 'ready'); engines.cancel(20);
  engines.search(21, 'match', 'f'); say(5, 'ready'); engines.forget('match');
  engines.search(22, 'match', 'g'); say(6, 'ready'); engines.close();
  pass(60_000);
  assert.deepEqual([results, made.slice(4).map((worker) => worker.ended)], [[], [true, true, true]]);
});

test('the time a Worker takes to come is counted, on one clock only', async (t) => {
  let now = 1000;
  t.mock.method(performance, 'now', () => now);
  const late = [], worker = {postMessage: (data) => late.push(data.late_ms), terminate() {}};
  const engines = new Engines(() => worker, () => {});
  engines.search(1, 'a', 'ask'); now += 700; worker.onmessage({data: 'ready'});
  now += 5000; worker.onmessage({data: 'found'});
  engines.search(2, 'a', 'ask');
  assert.deepEqual(late, [700, 0]);
  engines.close();
});

// Each Worker reads the time of day for itself when it starts. Set the clock of
// the computer in between, and one is an hour ahead of the other.
test('a Worker with another time of day thinks as long as any', async (t) => {
  t.after(() => { EngineWorker.ahead_ms = 0; });
  const spent = async (ahead_ms) => {
    EngineWorker.ahead_ms = ahead_ms;
    const h = await HostWorker.open(new Disk()), {snapshot: s} = await h.create(60_000, machine('white', 'sovereign'));
    const {rev} = (await act(h, s, 'white', {type: 'play', uci: OFF_BOOK[0]})).snapshot;
    const after = await until(async () => { const now = await h.read(s.match_id); return now.rev > rev && now; });
    h.close(); return 60_000 - after.clock.black_ms;
  };
  const [same, ahead, behind] = [await spent(0), await spent(3_600_000), await spent(-3_600_000)];
  console.log(`thinks for ${same} ms, an hour ahead ${ahead}, an hour behind ${behind}`);
  assert.ok(Math.min(ahead, behind) > same / 2, `${same}, ${ahead}, ${behind} ms`);
});

// Both colours and all levels, to the end of the match. The person plays moves
// at random, so most end in mate.
for (const level of ['easy', 'medium', 'hard', 'auto', 'sovereign']) test(`whole matches against ${level}`, async () => {
  for (const human of ['white', 'black']) {
    const h = await HostWorker.open(new Disk()), roll = dice(human.length * 1000 + level.length * 77 + (human === 'white' ? 1 : 2));
    let s = (await h.create(8000, machine(human, level))).snapshot, slowest = 0;
    while (!s.outcome) {
      if (side(s) === human) {
        const answer = await act(h, s, human, {type: 'play', uci: s.legal_moves[roll(s.legal_moves.length)]});
        assert.equal(answer.type, 'receipt', JSON.stringify(answer));
        s = answer.snapshot;
      } else s = await until(async () => {
        const started = performance.now(), now = await h.read(s.match_id);
        slowest = Math.max(slowest, performance.now() - started);
        return (now.outcome || side(now) === human) && now;
      });
    }
    assert.ok(s.outcome.winner !== human, JSON.stringify(s.outcome));
    assert.ok(s.outcome.reason !== 'timeout', 'the machine keeps its time');
    // With its book the machine may mate a careless person in three moves.
    assert.ok(s.history.length >= 4, `${s.history.length} plies, and no mate is that short`);
    assert.ok(slowest < 250, `the Host was held up for ${slowest} ms`);
    assert.deepEqual(h.notes, []);
    h.close();
    assert.ok(EngineWorker.all.every((worker) => worker.ended) , 'no Worker is left behind');
    console.log(`${level}, person ${human}: ${s.outcome.reason} after ${s.history.length} plies`);
  }
});

test('hints, undo and crashes while the engine thinks', async () => {
  const disk = new Disk();
  let h = await HostWorker.open(disk);
  const {snapshot: local} = await h.create();
  const hint = (request_id) => h.ask('hint', {match_id: local.match_id, expected_rev: 0, as_side: 'white', request_id});
  const found = await hint('one');
  assert.ok(local.legal_moves.includes(found.uci), JSON.stringify(found));
  const gone = hint('two');
  await sleep(100);
  const cancelled = await h.ask('cancel_hint', {match_id: local.match_id, target_request_id: 'two'});
  assert.deepEqual([(await gone).code, cancelled.type], ['cancelled', 'hint_cancelled']);
  assert.ok(local.legal_moves.includes((await hint('three')).uci), 'the next one gets a new Worker');

  // Without a clock full strength thinks for five seconds.
  let {snapshot: s} = await h.create(null, machine('white', 'sovereign'));
  s = (await act(h, s, 'white', {type: 'play', uci: OFF_BOOK[0]})).snapshot;
  await sleep(200);
  const thinking = EngineWorker.all.at(-1);
  assert.deepEqual([thinking.asked, thinking.ended], [1, false]);
  s = (await act(h, s, 'white', {type: 'undo'})).snapshot;
  assert.ok(thinking.ended);
  s = (await act(h, s, 'white', {type: 'play', uci: OFF_BOOK[1]})).snapshot;
  await sleep(200);
  h.crash();
  assert.ok(EngineWorker.all.every((worker) => worker.ended), 'they end with the Host');
  h = await HostWorker.open(disk);
  const again = await until(async () => { const now = await h.read(s.match_id); return now.rev > s.rev && now; });
  assert.deepEqual([again.rev, again.history.length, again.history[0].uci], [s.rev + 1, 2, OFF_BOOK[1]]);

  // An engine that dies: the Host asks for the move again.
  s = (await act(h, again, 'white', {type: 'play', uci: again.legal_moves[0]})).snapshot;
  await sleep(100);
  EngineWorker.all.at(-1).onerror({});
  const after = await until(async () => { const now = await h.read(s.match_id); return now.rev > s.rev && now; });
  assert.equal(after.history.length, 4);
  assert.ok(EngineWorker.all.some((worker) => !worker.ended), 'the match goes on, so its Worker stays');
  h.close();
  assert.ok(EngineWorker.all.every((worker) => worker.ended), 'until the Host closes');
});
