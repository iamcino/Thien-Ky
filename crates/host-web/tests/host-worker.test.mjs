// The Host's Worker under Node: the real tk-host and the real SQLite as
// WebAssembly, on a disk that only these tests have. NOT a browser; the other
// files here are for those.
// cargo build --locked --profile web -p tk-host-web --target wasm32-unknown-unknown
// node --test --test-force-exit crates/host-web/tests/host-worker.test.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {Disk, HostWorker, move} from './disk.mjs';

const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const dice = (seed) => (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));

test('a match is there again after closing and after a crash', async () => {
  const disk = new Disk();
  let h = await HostWorker.open(disk);
  const {snapshot: {match_id: m}} = await h.create();
  const first = await h.play(m, 0, 'e2e4');
  assert.equal(first.type, 'receipt');
  h.close();
  assert.deepEqual([h.state, disk.held.size], ['closed', 0]);
  h = await HostWorker.open(disk);
  assert.deepEqual(await h.play(m, 0, 'e2e4'), first, 'the same receipt');
  assert.equal((await h.play(m, 1, 'e7e5')).snapshot.rev, 2);
  const lost = h.ask('get_snapshot', {match_id: 'none'});
  h.crash();
  assert.equal((await lost).code, 'not_found');
  assert.deepEqual([h.state, disk.held.size], ['dead', 0], 'its files are free');
  assert.equal(await h.read(m), undefined);
  h = await HostWorker.open(disk);
  assert.deepEqual((await h.read(m)).history.map((ply) => ply.uci), ['e2e4', 'e7e5']);
  assert.deepEqual(h.notes, []);
  h.close();
});

test('a match belongs to the player it was opened for', async () => {
  const disk = new Disk();
  let h = await HostWorker.open(disk, 'người-1');
  const {snapshot: {match_id: m}} = await h.create();
  h.close();
  h = await HostWorker.open(disk, 'người-2');
  assert.equal((await h.ask('get_snapshot', {match_id: m})).code, 'not_found');
  assert.equal((await h.play(m, 0, 'e2e4')).code, 'not_found');
  h.close();
  h = await HostWorker.open(disk, 'người-1');
  assert.equal((await h.play(m, 0, 'e2e4')).type, 'receipt');
  h.close();
});

test('time runs and ends a match without any message', async () => {
  const disk = new Disk();
  let h = await HostWorker.open(disk);
  const {snapshot: {match_id: m}} = await h.create(300);
  await sleep(600);
  // Asking this one would make it look at the clock.
  h.crash();
  h = await HostWorker.open(disk);
  const {rev, outcome, clock} = await h.read(m);
  assert.deepEqual([rev, outcome?.reason, clock.white_ms], [1, 'timeout', 0]);
  h.close();
});

test('the clock can be written before the Worker is ended', async () => {
  const given = [];
  for (const save of [false, true]) {
    const disk = new Disk();
    let h = await HostWorker.open(disk);
    const {snapshot: {match_id: m}} = await h.create();
    await sleep(300);
    const before = (await h.read(m)).clock.white_ms;
    if (save) h.save();
    h.crash();
    h = await HostWorker.open(disk);
    given.push((await h.read(m)).clock.white_ms - before);
    h.close();
  }
  assert.ok(given[0] > 250 && given[1] <= 0, `ms given back: ${given}`);
});

test('every call gets its own answer', async () => {
  const h = await HostWorker.open(new Disk());
  const {snapshot: {match_id: m}} = await h.create();
  // The same request twice at once, as an impatient client might send it.
  const [a, b] = await Promise.all([h.play(m, 0, 'e2e4'), h.play(m, 0, 'e2e4')]);
  assert.equal(a.type, 'receipt');
  assert.deepEqual(a, b);
  for (const text of ['', 'e4', '{"version":1}', '{"version":2,"type":"get_snapshot","request_id":"r","match_id":"m"}']) {
    const answer = await h.send(text);
    assert.ok(answer === 'rejected' || answer.code === 'invalid_request', text);
  }
  const pgn = `[Event "Thiên Kỳ ♞"]\n\n1. e4 {đẹp} e5 *\n`;
  const study = await h.ask('import_pgn', {pgn});
  assert.equal(study.type, 'imported_study', JSON.stringify(study));
  assert.equal((await h.ask('hint', {match_id: m, expected_rev: 1, as_side: 'black'})).code, 'unavailable', 'no engine yet');
  assert.deepEqual(h.notes, []);
  h.close();
});

test('a full disk loses nothing and gives way again', async () => {
  const disk = new Disk(), h = await HostWorker.open(disk);
  const {snapshot: {match_id: m}} = await h.create();
  disk.full = true;
  let rev = 0, answer;
  do { answer = await h.play(m, rev, MOVES[rev % 4]); if (answer.type === 'receipt') rev++; } while (answer.type === 'receipt' && rev < 12);
  assert.equal(answer.code, 'unavailable');
  assert.equal((await h.read(m)).rev, rev, 'what was refused has not happened');
  assert.ok(h.notes.some((text) => text.includes('QuotaExceededError')) && h.notes.some((text) => text.includes('full')), h.notes.join('; '));
  disk.full = false;
  assert.equal((await h.play(m, rev, MOVES[rev % 4])).snapshot.rev, rev + 1, 'the same request goes on');
  h.close();
});

test('the Host says why it cannot run', async () => {
  const blocked = new Disk(); blocked.blocked = true;
  assert.equal((await HostWorker.open(blocked)).state, 'storage_blocked');
  const full = new Disk(); full.full = true;
  assert.equal((await HostWorker.open(full)).state, 'storage_full');
  full.full = false;
  const later = await HostWorker.open(full);
  assert.equal(later.state, 'ready', 'and then it can');
  later.close();

  const disk = new Disk(), first = await HostWorker.open(disk);
  const started = performance.now();
  assert.equal((await HostWorker.open(disk)).state, 'in_use');
  assert.ok(performance.now() - started > 1500, 'the other one got time to end');

  const other = new Disk();
  const files = await (await (await other.getDirectory()).getDirectoryHandle()).getFileHandle('thien-ky.sqlite');
  const file = await files.createSyncAccessHandle();
  file.write(Buffer.from('this is no database at all. '.repeat(50)), {at: 0}); file.flush(); file.close();
  const refused = await HostWorker.open(other);
  assert.deepEqual([refused.state, other.held.size], ['database', 0]);

  // `user_version` is a number at byte 60 of the file.
  first.close();
  const newer = new Disk(), h = await HostWorker.open(newer); h.close();
  const data = newer.files.get('thien-ky.sqlite');
  data.now = Buffer.from(data.now); data.now.writeUInt32BE(99, 60); data.flush();
  assert.equal((await HostWorker.open(newer)).state, 'too_new');
});

// Plays until the power fails, at every step of the disk in turn, and looks
// what is left. The step where a commit has just been flushed comes up too.
test('a receipt that was given outlives a power failure', async () => {
  let failures = 0, answered = 0, unanswered = 0, stored = 0;
  for (let seed = 1; failures < 400; seed++) {
    const disk = new Disk(), roll = dice(seed * 7919);
    let h = await HostWorker.open(disk), m = null, receipts = [];
    for (let round = 0; round < 8; round++) {
      // Early rounds fail while the database is being made or opened.
      disk.end = disk.steps + 1 + roll(round < 2 ? 12 : 40);
      let rev = receipts.length, unheard = null;
      for (let n = 0; n < 30 && h.state === 'ready'; n++) {
        if (m === null) {
          const made = await h.create(3_600_000);
          if (made?.type === 'receipt') m = made.snapshot.match_id;
          continue;
        }
        if (rev >= 12) break;
        const request = move(m, rev, MOVES[rev % 4]), answer = await h.send(request);
        if (answer?.type === 'receipt') { receipts.push([request, answer]); rev++; } else { unheard = request; break; }
      }
      if (h.state === 'ready') h.crash();
      disk.losePower(roll); failures++;
      h = await HostWorker.open(disk);
      assert.equal(h.state, 'ready', `seed ${seed}: ${h.notes.join('; ')}`);
      if (m === null) continue;
      const there = (await h.read(m))?.rev;
      assert.ok(there === receipts.length || unheard && there === receipts.length + 1, `seed ${seed}: ${there} of ${receipts.length}`);
      for (const [request, receipt] of receipts) assert.deepEqual(await h.send(request), receipt, `seed ${seed}`);
      answered += receipts.length;
      if (unheard) {
        unanswered++; if (there > receipts.length) stored++;
        const answer = await h.send(unheard);
        assert.equal(answer.snapshot?.rev, receipts.length + 1, `seed ${seed}: done once`);
        receipts.push([unheard, answer]);
      }
    }
    h.close();
  }
  assert.ok(answered > 1000 && unanswered > 100 && stored > 10 && stored < unanswered, JSON.stringify({failures, answered, unanswered, stored}));
});
