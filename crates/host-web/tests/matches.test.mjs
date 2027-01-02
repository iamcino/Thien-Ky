// Saving and loading all matches, and playing without saving, under Node: the
// real tk-host and SQLite as WebAssembly, on the disk of `disk.mjs`.
// node --test --test-force-exit crates/host-web/tests/matches.test.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {MemoryFile} from '../web/memory-file.mjs';
import {Disk, HostWorker, move} from './disk.mjs';

const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const NONE = {added: [], continued: [], known: [], different: []};
const dice = (seed) => (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));

async function play(h, plies, time = null) {
  const {snapshot: {match_id: m}} = await h.create(time);
  for (let rev = 0; rev < plies; rev++) assert.equal((await h.play(m, rev, MOVES[rev % 4])).type, 'receipt');
  return m;
}
const on = async (disk, action, actor) => {
  const h = await HostWorker.open(disk, actor);
  assert.equal(h.state, 'ready', h.notes.join('; '));
  try { return await action(h); } finally { if (h.state === 'ready') h.close(); }
};

test('matches move to another browser', async () => {
  const here = new Disk(), there = new Disk();
  const [a, b, study, saved] = await on(here, async (h) => {
    const a = await play(h, 5), b = await play(h, 2, 60_000);
    const study = await h.ask('import_pgn', {pgn: '[Event "Thiên Kỳ ♞"]\n\n1. e4 {đẹp} e5 *\n'});
    return [a, b, study.study_id, await h.saveMatches()];
  }, 'người-1');
  assert.deepEqual([saved.matches, saved.studies, saved.left_out], [2, 1, 0]);
  await on(there, async (h) => {
    const own = await play(h, 1);
    assert.deepEqual(await h.loadMatches(saved.text), {
      matches: {...NONE, added: [a, b]}, studies: {...NONE, added: [study]}, puzzles: NONE, unreadable: 0,
    });
    assert.deepEqual((await h.read(a)).history.map((ply) => ply.uci), [...MOVES, MOVES[0]]);
    assert.equal((await h.play(b, 2, MOVES[2])).snapshot.rev, 3, 'and it goes on');
    assert.equal((await h.read(own)).rev, 1);
    assert.deepEqual(h.notes, []);
  }, 'người-2');
  // Two browsers, two ways on. The one that is here stays.
  await on(here, (h) => h.play(b, 2, 'e2e4', 'other'), 'người-1');
  const other = await on(there, async (h) => {
    assert.deepEqual((await h.loadMatches(saved.text)).matches, {...NONE, known: [a, b]});
    return h.saveMatches();
  }, 'người-2');
  await on(here, async (h) => {
    const {matches} = await h.loadMatches(other.text);
    assert.deepEqual([matches.known, matches.different, matches.added.length], [[a], [b], 1]);
    assert.equal((await h.read(b)).history.at(-1).uci, 'e2e4');
  }, 'người-1');
});

test('it says why a file is not loaded', async () => {
  await on(new Disk(), async (h) => {
    const m = await play(h, 3);
    const {text} = await h.saveMatches();
    for (const [bad, why] of [['', 'not_saved'], ['1. e4 e5 *', 'not_saved'], ['\0\ud800', 'not_saved'], [text.replace('"version":1', '"version":3'), 'too_new']]) {
      assert.deepEqual(await h.loadMatches(bad), {error: why});
    }
    assert.equal((await h.loadMatches(text.slice(0, -5))).unreadable, 1, 'half a file');
    assert.equal((await h.read(m)).rev, 3);
  });
});

// Team A has found both in the review of PR 26.
test('a file that somebody has changed cannot spoil anything', async () => {
  const change = (text, edit) => {
    const [first, line] = text.split('\n'), saved = JSON.parse(line);
    edit(saved.match.events);
    return `${first}\n${JSON.stringify(saved)}\n`;
  };
  const refused = async (h, text) => {
    const {matches, unreadable} = await h.loadMatches(text);
    assert.deepEqual([matches, unreadable], [NONE, 1]);
  };
  const machine = {type: 'machine', human_side: 'white', level: 'easy'};
  const played = await on(new Disk(), async (h) => {
    let {snapshot: s} = await h.create(null, machine);
    while (s.history.length < 12) {
      if (s.side_to_move === 'white') s = (await h.play(s.match_id, s.rev, s.legal_moves[0])).snapshot;
      else { await sleep(20); s = await h.read(s.match_id); }
    }
    const command = {type: 'resign'};
    assert.equal((await h.ask('command', {match_id: s.match_id, expected_rev: s.rev, as_side: 'white', command})).type, 'receipt');
    return (await h.saveMatches()).text;
  });
  const disk = new Disk();
  await on(disk, async (h) => {
    for (const strength of ['invalid', -1, 1.5, 99_999_999_999, [1], {}, false]) {
      await refused(h, change(played, (events) => {
        const event = events.find((e) => e.by_host && e.move);
        event.body = JSON.stringify({...JSON.parse(event.body), strength});
      }));
    }
    for (const points of ['invalid', 1e9]) {
      await refused(h, change(played, ([event]) => {
        const body = JSON.parse(event.body);
        body.rating.points = points;
        event.body = JSON.stringify(body);
      }));
    }
    assert.equal((await h.create(null, machine)).type, 'receipt');
    assert.equal((await h.loadMatches(played)).matches.added.length, 1);
  });
  await on(disk, async (h) => assert.equal((await h.create(null, machine)).type, 'receipt', 'after a restart'));

  const receipts = [];
  const undone = await on(new Disk(), async (h) => {
    const {snapshot: {match_id}} = await h.create(null);
    const undo = {...move(match_id, 1, '', 'undo'), as_side: 'white', command: {type: 'undo'}};
    for (const request of [move(match_id, 0, 'e2e4'), undo, move(match_id, 2, 'd2d4')]) receipts.push([request, await h.send(request)]);
    return (await h.saveMatches()).text;
  });
  await on(new Disk(), async (h) => {
    for (const uci of ['e2e5', 'e2e3']) await refused(h, change(undone, (events) => { events[1].move = uci; }));
    assert.equal((await h.loadMatches(undone)).matches.added.length, 1);
    for (const [request, receipt] of receipts) assert.deepEqual([receipt.type, await h.send(request)], ['receipt', receipt]);
  });
});

// The disk fills up or the power fails at any step: all of the file is there
// or nothing, and what was there before is there in any case.
test('a file is loaded as a whole or not at all', async () => {
  const text = await on(new Disk(), async (h) => {
    for (let n = 0; n < 6; n++) await play(h, 12);
    return (await h.saveMatches()).text;
  });
  const count = {none: 0, all: 0}, roll = dice(4711);
  for (let round = 0; round < 120; round++) {
    const disk = new Disk();
    const own = await on(disk, (h) => play(h, 2));
    disk.steps = 0;
    await on(disk, async (h) => {
      // About every fourth gets through.
      disk.end = disk.steps + 1 + roll(40);
      await h.loadMatches(text);
    });
    disk.losePower(roll);
    await on(disk, async (h) => {
      const {matches} = await h.saveMatches();
      assert.ok(matches === 1 || matches === 7, `${matches} matches`);
      count[matches === 1 ? 'none' : 'all']++;
      assert.equal((await h.read(own)).rev, 2);
      const {matches: {added, known}} = await h.loadMatches(text);
      assert.equal(added.length + known.length, 6, 'and again');
      assert.equal((await h.saveMatches()).matches, 7);
    });
  }
  assert.ok(count.none > 20 && count.all > 10, JSON.stringify(count));

  const full = new Disk();
  await on(full, async (h) => {
    const own = await play(h, 2);
    full.full = true;
    assert.deepEqual(await h.loadMatches(text), {error: 'storage_full'});
    assert.equal((await h.saveMatches()).matches, 1);
    full.full = false;
    assert.equal((await h.loadMatches(text)).matches.added.length, 6);
    assert.equal((await h.read(own)).rev, 2);
  });
});

test('without storage it is the same Host, until it ends', async () => {
  const blocked = new Disk(); blocked.blocked = true;
  let h = await HostWorker.open(blocked, 'local', false);
  assert.equal(h.state, 'ready', h.notes.join('; '));
  const m = await play(h, 12);
  const {snapshot: {match_id: against}} = await h.create(null, {type: 'machine', human_side: 'black', level: 'easy'});
  for (let n = 0; (await h.read(against)).rev === 0; n++) { assert.ok(n < 400, h.notes.join('; ')); await sleep(25); }
  const {text} = await h.saveMatches();
  assert.deepEqual([blocked.files.size, h.notes.length], [0, 0]);
  h.close();
  h = await HostWorker.open(blocked, 'local', false);
  assert.equal((await h.ask('get_snapshot', {match_id: m})).code, 'not_found');
  h.close();
  // What was worth it can still be kept.
  await on(new Disk(), async (h) => {
    assert.deepEqual((await h.loadMatches(text)).matches.added, [m, against]);
    assert.equal((await h.read(m)).rev, 12);
  });
});

test('a file in memory is like any other', () => {
  const roll = dice(99), ours = new MemoryFile();
  let theirs = Buffer.alloc(0);
  for (let n = 0; n < 4000; n++) {
    const at = roll(5000), bytes = Buffer.alloc(roll(700)).map(() => 1 + roll(255));
    if (n % 7 === 0) {
      ours.truncate(at);
      theirs = Buffer.concat([theirs, Buffer.alloc(5000)]).subarray(0, at);
    } else if (n % 2) {
      assert.equal(ours.write(bytes, {at}), bytes.length);
      if (theirs.length < at + bytes.length) theirs = Buffer.concat([theirs, Buffer.alloc(at + bytes.length - theirs.length)]);
      theirs = Buffer.from(theirs); bytes.copy(theirs, at);
    } else {
      const got = new Uint8Array(bytes), same = Buffer.from(bytes);
      assert.equal(ours.read(got, {at}), at < theirs.length ? theirs.copy(same, 0, at) : 0);
      assert.deepEqual(Buffer.from(got), same);
    }
    assert.equal(ours.getSize(), theirs.length);
  }
});
