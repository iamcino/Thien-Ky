// Puzzles under Node: the real tk-host with its catalogue and SQLite as WebAssembly,
// on the disk of `disk.mjs`. What is right and what it is worth is tested with the
// native Host, in crates/host/tests/puzzle.rs.
// node --test --test-force-exit crates/host-web/tests/puzzles.test.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {Disk, HostWorker} from './disk.mjs';

const dice = (seed) => (sides) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) % sides; };
const list = async (h, more = {}) => {
  const page = await h.ask('list_puzzles', {difficulty: null, solved: 'all', page_size: 50, cursor: null, ...more});
  assert.equal(page.type, 'puzzle_page', JSON.stringify(page));
  return page;
};
let requests = 0;
const about = (s, type, more = {}) => ({version: 1, type, request_id: `p${++requests}`, match_id: s.match_id, expected_rev: s.rev, as_side: s.puzzle.solver_side, ...more});
const play = (s, uci) => about(s, 'command', {command: {type: 'play', uci}});

/// Solves it by asking for every move. Returns what was sent with the answers.
async function solve(h, puzzle_id) {
  const sent = [], send = async (request) => { const answer = await h.send(request); assert.notEqual(answer.type, 'error', JSON.stringify(answer)); sent.push([request, answer]); return answer; };
  let {snapshot: s} = await send({version: 1, type: 'select_puzzle', request_id: `p${++requests}`, puzzle_id});
  while (s.status === 'active') {
    const hint = await send(about(s, 'puzzle_hint', {level: 'move'}));
    ({snapshot: s} = await send(play(hint.snapshot, hint.hint.uci)));
  }
  assert.equal(s.status, 'solved');
  return sent;
}

test('puzzles are solved and kept, and go along to another browser', async () => {
  const here = new Disk();
  let h = await HostWorker.open(here, 'người-1');
  const first = await list(h), {items} = await list(h, {cursor: first.next_cursor});
  assert.deepEqual([first.items.length, items.length, first.solved_count], [50, 50, 0]);
  const sent = [...await solve(h, first.items[0].puzzle.puzzle_id), ...await solve(h, items[0].puzzle.puzzle_id)];
  const solved = await list(h, {solved: 'solved'});
  assert.equal(solved.items.length, 2);
  assert.ok(solved.total_points > 0);
  const saved = await h.saveMatches();
  assert.deepEqual([saved.puzzles, saved.matches, saved.left_out], [2, 0, 0]);
  h.crash();
  h = await HostWorker.open(here, 'người-1');
  for (const [request, answer] of sent) assert.deepEqual(await h.send(request), answer);
  const ids = solved.items.map((item) => item.progress.match_id);
  assert.deepEqual((await h.loadMatches(saved.text)).puzzles, {added: [], continued: [], known: ids, different: []});
  h.close();
  const there = await HostWorker.open(new Disk(), 'người-2');
  assert.deepEqual((await there.loadMatches(saved.text)).puzzles.added, ids);
  assert.equal((await list(there)).total_points, solved.total_points);
  for (const [request, answer] of sent) assert.deepEqual(await there.send(request), answer);
  assert.deepEqual(there.notes, []);
  there.close();
});

// Every request writes once. Wherever the power fails, it has been carried out as a
// whole or not at all, and a help that was shown is never forgotten.
test('what has been answered outlives a power failure', async () => {
  const roll = dice(4242);
  let failures = 0, answered = 0, unheard = 0, stored = 0;
  for (let seed = 0; seed < 12; seed++) {
    const disk = new Disk(), sent = [];
    let h = await HostWorker.open(disk), s = null;
    const ids = (await list(h)).items.map((item) => item.puzzle.puzzle_id);
    for (let round = 0; round < 15; round++) {
      disk.end = disk.steps + 1 + roll(30);
      let open = null;
      for (let n = 0; n < 20; n++) {
        const active = s?.status === 'active';
        const request = !s || roll(8) === 0 ? {version: 1, type: 'select_puzzle', request_id: `p${++requests}`, puzzle_id: ids[roll(3)]}
          : active ? [() => play(s, s.legal_moves[roll(s.legal_moves.length)]), () => about(s, 'puzzle_hint', {level: 'piece'}), () => about(s, 'puzzle_hint', {level: 'move'}), () => about(s, 'puzzle_solution')][roll(4)]()
          : about(s, roll(4) ? 'puzzle_retry' : 'puzzle_solution');
        const answer = await h.send(request);
        if (!answer || answer.type === 'error') { open = request; break; }
        sent.push([request, answer]); s = answer.snapshot;
      }
      if (h.state === 'ready') h.crash();
      disk.losePower(roll); failures++;
      h = await HostWorker.open(disk);
      assert.equal(h.state, 'ready', h.notes.join('; '));
      for (const [request, answer] of sent) assert.deepEqual(await h.send(request), answer, `seed ${seed}`);
      answered += sent.length;
      if (open) {
        unheard++;
        const before = (await list(h)).progress_rev, answer = await h.send(open);
        assert.notEqual(answer.type, 'error', JSON.stringify(answer));
        const after = (await list(h)).progress_rev;
        if (after === before && open.type !== 'select_puzzle') stored++;
        sent.push([open, answer]); s = answer.snapshot;
        assert.deepEqual(await h.send(open), answer, 'once');
        assert.equal((await list(h)).progress_rev, after);
      }
    }
    h.close();
  }
  assert.ok(answered > 2000 && unheard > 100 && stored > 5 && stored < unheard, JSON.stringify({failures, answered, unheard, stored}));
});

test('without room nothing is given away', async () => {
  const disk = new Disk(), h = await HostWorker.open(disk);
  const {items: [{puzzle}]} = await list(h);
  let {snapshot: s} = await h.ask('select_puzzle', {puzzle_id: puzzle.puzzle_id});
  disk.full = true;
  let last;
  for (let n = 0; n < 60; n++) { last = about(s, 'puzzle_hint', {level: 'move'}); const answer = await h.send(last); if (answer.type === 'error') { assert.deepEqual([answer.code, answer.current_rev], ['unavailable', s.rev]); last.refused = true; break; } s = answer.snapshot; }
  assert.ok(last.refused, 'it has to be full at some time');
  delete last.refused;
  assert.equal((await h.ask('get_snapshot', {match_id: s.match_id})).snapshot.rev, s.rev);
  disk.full = false;
  assert.equal((await h.send(last)).snapshot.rev, s.rev + 1);
  h.close();
});
