// Engines that get ready and then say nothing more, with the real Host and the
// real program. In a file of its own because it takes as long as one waits.
// node --test --test-force-exit crates/host-web/tests/silent.test.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {Disk, EngineWorker, HostWorker} from './disk.mjs';

const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const unavailable = (answer) => assert.equal(answer?.code, 'unavailable', JSON.stringify(answer));

test('a hint is given up before the page stops waiting, and the next one comes', async (t) => {
  t.after(() => { EngineWorker.fault = null; });
  const h = await HostWorker.open(new Disk()), {snapshot: {match_id, legal_moves}} = await h.create();
  const hint = () => Promise.race([h.ask('hint', {match_id, expected_rev: 0, as_side: 'white'}), sleep(10_000).then(() => 'the page waits no longer')]);
  EngineWorker.fault = 'silent';
  const started = performance.now();
  unavailable(await hint());
  console.log(`given up after ${Math.round(performance.now() - started)} ms`);
  EngineWorker.fault = null;
  assert.ok(legal_moves.includes((await hint()).uci));
  assert.deepEqual([h.state, h.notes.length], ['ready', 1], h.notes.join());
  h.close();
});

test('three silent engines do not keep the places of all others', async (t) => {
  t.after(() => { EngineWorker.fault = null; });
  const h = await HostWorker.open(new Disk()), {snapshot: local} = await h.create();
  EngineWorker.fault = 'silent';
  const ids = [], before = EngineWorker.tries;
  for (let n = 0; n < 3; n++) ids.push((await h.create(null, {type: 'machine', human_side: 'black', level: 'easy'})).snapshot.match_id);
  while (EngineWorker.tries < before + 3) await sleep(5);
  EngineWorker.fault = null;
  const hint = () => h.ask('hint', {match_id: local.match_id, expected_rev: 0, as_side: 'white'});
  unavailable(await hint()); // all are busy
  await sleep(12_000);
  assert.deepEqual(await Promise.all(ids.map(async (id) => (await h.read(id)).rev)), [1, 1, 1]);
  assert.equal((await hint()).type, 'hint');
  assert.deepEqual([h.state, h.notes.length], ['ready', 3], h.notes.join());
  h.close();
});
