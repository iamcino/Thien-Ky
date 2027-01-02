// A database that an older version of the site has written, under Node: the real
// tk-host and SQLite as WebAssembly, on the disk of `disk.mjs`.
// node --test --test-force-exit crates/host-web/tests/upgrade.test.mjs
import assert from 'node:assert/strict';
import {before, test} from 'node:test';
import {Disk, HostWorker, move} from './disk.mjs';
import {contents, older} from './older.mjs';

const MAIN = 'thien-ky.sqlite', LOG = `${MAIN}-wal`, BACKUP = `${MAIN}.bak`;
const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const dice = (seed) => (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
const version = (disk) => contents(disk.get(MAIN), disk.get(LOG)).version;

/// What the older site has left: closed in good order, or with the last part only
/// in the log. Both hold the same.
let closed, crashed, had;
const receipts = [], ids = [];
before(async () => {
  const disk = new Disk(), h = await HostWorker.open(disk, 'người-1');
  const send = async (request) => { const answer = await h.send(request); assert.equal(answer.type, 'receipt', JSON.stringify(answer)); receipts.push([request, answer]); };
  for (const time of [300_000, null]) ids.push((await h.create(time)).snapshot.match_id);
  for (let rev = 0; rev < 7; rev++) await send(move(ids[0], rev, MOVES[rev % 4]));
  await send(move(ids[1], 0, 'e2e4'));
  await send({...move(ids[1], 1, '', 'undo'), as_side: 'white', command: {type: 'undo'}});
  await send(move(ids[1], 2, 'd2d4'));
  // Enough for more than one part of the copy.
  for (let n = 0; n < 8; n++) ids.push((await h.ask('import_pgn', {pgn: `1. e4 {${'đẹp '.repeat(30_000)}${n}} e5 *\n`})).study_id);
  h.close();
  closed = older(disk.get(MAIN)); crashed = older(disk.get(MAIN), true);
  had = contents(closed.file);
  assert.deepEqual([had.version, Object.keys(had.tables)], [1, ['access', 'events', 'matches', 'studies']]);
  assert.ok(closed.file.length > 1 << 20 && !closed.log.length && crashed.log.length, 'as it should be');
  assert.deepEqual(contents(crashed.file, crashed.log), had);
});
function left({file, log}) { const disk = new Disk(); disk.put(MAIN, file); disk.put(LOG, log); return disk; }

/// Every receipt, match and study, as the page sees them and in the tables.
async function intact(disk, why) {
  let h = await HostWorker.open(disk, 'người-1');
  assert.equal(h.state, 'ready', `${why}: ${h.notes.join('; ')}`);
  for (const [request, receipt] of receipts) assert.deepEqual(await h.send(request), receipt, why);
  assert.deepEqual([(await h.read(ids[0])).rev, (await h.read(ids[1])).rev], [7, 3], why);
  for (const study_id of ids.slice(2)) assert.equal((await h.ask('get_study', {study_id})).type, 'study', why);
  h.close();
  const {version, tables} = contents(disk.get(MAIN));
  // The clock has run since.
  const still = (rows) => rows.map((row) => ({...JSON.parse(row), white_ms: 0, black_ms: 0, seq_reserved: 0}));
  for (const name of ['access', 'events', 'matches', 'studies']) assert.deepEqual(still(tables[name]), still(had.tables[name]), `${why}: ${name}`);
  assert.deepEqual([version, disk.held.size], [2, 0], why);
}

test('a database of the older site is upgraded and everything is there', async () => {
  for (const how of [closed, crashed]) {
    const disk = left(how);
    let h = await HostWorker.open(disk, 'người-1');
    assert.deepEqual([h.state, h.upgraded, h.notes], ['ready', true, []]);
    // From the first step on the disk may be slow, and the page has to know why.
    assert.equal(h.stepsBefore, 0, 'said before anything is written');
    h.close();
    // The copy is a database that the older site could go on with.
    assert.deepEqual(contents(disk.get(BACKUP)), had);
    h = await HostWorker.open(disk, 'người-1');
    assert.equal(h.upgraded, false, 'once');
    h.close();
    await intact(disk, 'upgraded');
    assert.deepEqual(contents(disk.get(BACKUP)), had, 'and the copy stays');
  }
  const h = await HostWorker.open(new Disk());
  assert.equal(h.upgraded, false, 'a new one needs none');
  h.close();
});

// At every step that the disk makes, and some of them several times, because what
// was not flushed may be there or not.
test('the power may fail at any step of an upgrade', async () => {
  const roll = dice(20270102), count = {old: 0, new: 0};
  for (const how of [closed, crashed]) {
    const whole = left(how);
    (await HostWorker.open(whole, 'người-1')).crash();
    const steps = whole.steps;
    for (let round = 0; round < 3; round++) for (let end = 1; end <= steps; end++) {
      const disk = left(how), why = `step ${end} of ${steps}`;
      disk.end = end;
      const h = await HostWorker.open(disk, 'người-1');
      if (h.state === 'ready') h.crash();
      disk.losePower(roll);
      const now = version(disk);
      assert.ok(now === 1 || now === 2, why);
      if (now === 2) assert.deepEqual(contents(disk.get(BACKUP)), had, `${why}: the copy comes first`);
      count[now === 1 ? 'old' : 'new']++;
      await intact(disk, why);
    }
  }
  assert.ok(count.old > 20 && count.new > 5, JSON.stringify(count));
});

test('without room for it nothing changes, and with room it goes on', async () => {
  let refused = 0;
  for (const how of [closed, crashed]) for (let from = 1; ; from++) {
    const disk = left(how);
    disk.fullFrom = from;
    const h = await HostWorker.open(disk, 'người-1');
    if (h.state === 'ready') { h.close(); break; }
    assert.equal(h.state, 'storage_full', h.notes.join('; '));
    assert.equal(version(disk), 1);
    const copy = disk.get(BACKUP);
    assert.ok(!copy.length || contents(copy).version === 1, 'half a copy takes no room');
    refused++;
    disk.full = false; disk.fullFrom = Infinity;
    await intact(disk, `no room from step ${from}`);
  }
  assert.ok(refused > 4, `${refused} refused`);
});
