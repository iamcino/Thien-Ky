// Trial checks that need more than one page, in a real Chromium.
// node run-chromium.mjs CHROMIUM HOST.wasm ENGINE.wasm MATCH-CLIENT-FOLDER PLAYWRIGHT-FOLDER [check ...]
import assert from 'node:assert/strict';
import {mkdtemp, rm, readdir, stat} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {serve} from './serve.mjs';
const [, , executablePath, host, engine, client, playwright, ...only] = process.argv;
const {chromium} = createRequire(playwright + '/')('playwright');
const server = await serve(0, {host, engine, client}), origin = `http://127.0.0.1:${server.address().port}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function browser(profile, args = []) {
  const context = await chromium.launchPersistentContext(profile, {executablePath, headless: true, args: ['--no-sandbox', ...args]});
  const tab = async () => { const page = await context.newPage(); await page.goto(origin + '/trial.html'); await page.waitForFunction(() => window.trial); return page; };
  return {context, tab};
}
const on = (page, name, ...args) => page.evaluate(([n, a]) => window.trial[n](...a), [name, args]);
const command = (match_id, rev, uci) => ({version: 1, type: 'command', request_id: 'r' + rev, match_id, expected_rev: rev, as_side: rev % 2 ? 'black' : 'white', command: {type: 'play', uci}});

const checks = {
  async flow(profile) { const b = await browser(profile), p = await b.tab(); await on(p, 'flow'); await b.context.close(); },
  async flag(profile) { const b = await browser(profile), p = await b.tab(); await on(p, 'flag'); await b.context.close(); },
  async machine(profile) { const b = await browser(profile), p = await b.tab(); const s = await on(p, 'machine'); await b.context.close(); return s; },
  async speed(profile) { const b = await browser(profile), p = await b.tab(); const s = await on(p, 'speed'); await b.context.close(); return s; },
  async engine(profile) { const b = await browser(profile), p = await b.tab(); const s = await on(p, 'engine'); await b.context.close(); return s; },
  async two_tabs(profile) {
    const b = await browser(profile), one = await b.tab(), two = await b.tab();
    assert.equal(await on(one, 'hold'), 'open');
    const id = await on(one, 'create', 60000), sent = command(id, 0, 'e2e4'), first = await on(one, 'send', sent);
    assert.equal(first.type, 'receipt');
    assert.equal(await on(two, 'hold'), 'in_use');
    assert.equal(await on(two, 'take'), 'open');
    assert.equal(await on(one, 'isLost'), true);
    assert.match((await on(one, 'send', command(id, 1, 'e7e5'))).rejected, /closed/);
    assert.deepEqual(await on(two, 'send', sent), first, 'the same receipt in the other tab');
    await two.close({runBeforeUnload: false}); // no goodbye to the Host
    let again; for (let i = 0; i < 20 && again !== 'open'; i++) { again = await on(one, 'hold'); if (again !== 'open') await sleep(50); }
    assert.equal(again, 'open');
    assert.deepEqual(await on(one, 'send', sent), first);
    await b.context.close();
  },
  // Reloading must not give time back.
  async reload(profile) {
    const b = await browser(profile), p = await b.tab();
    assert.equal(await on(p, 'hold'), 'open');
    const id = await on(p, 'create', 60000), given = [];
    await on(p, 'send', command(id, 0, 'e2e4'));
    for (let i = 0; i < 5; i++) {
      await sleep(400);
      const before = (await on(p, 'read', id)).snapshot.clock.black_ms;
      await p.reload(); await p.waitForFunction(() => window.trial);
      let state; for (let n = 0; n < 40 && state !== 'open'; n++) { state = await on(p, 'hold'); if (state !== 'open') await sleep(25); }
      assert.equal(state, 'open');
      given.push((await on(p, 'read', id)).snapshot.clock.black_ms - before);
    }
    await b.context.close();
    assert.ok(Math.max(...given) <= 0, `ms given back: ${given}`);
    return {ms_given_back: given};
  },
  async full(profile) {
    const b = await browser(profile), p = await b.tab(), cdp = await b.context.newCDPSession(p);
    assert.equal(await on(p, 'hold'), 'open');
    const id = await on(p, 'create', 600000);
    const {usage} = await cdp.send('Storage.getUsageAndQuota', {origin});
    await cdp.send('Storage.overrideQuotaForOrigin', {origin, quotaSize: Math.ceil(usage) + 1});
    // Studies are the largest thing to store. Fill until the browser refuses.
    const study = (n) => ({version: 1, type: 'import_pgn', request_id: 's' + n, pgn: `[Event "${String(n).padEnd(200000, 'x')}"]\n\n1. e4 e5 *\n`});
    let n = 0, answer;
    do answer = await on(p, 'send', study(n++)); while (answer.type === 'imported_study' && n < 200);
    assert.deepEqual([answer.type, answer.code], ['error', 'unavailable'], 'not stored, so not confirmed');
    const moves = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
    let rev = 0, move;
    do { move = await on(p, 'send', command(id, rev, moves[rev % 4])); if (move.type === 'receipt') rev++; } while (move.type === 'receipt' && rev < 8);
    assert.equal((await on(p, 'read', id)).snapshot.rev, rev, 'what was refused has not happened');
    await cdp.send('Storage.overrideQuotaForOrigin', {origin});
    assert.equal((await on(p, 'send', study(n - 1))).type, 'imported_study', 'goes on with the same request');
    assert.equal((await on(p, 'send', command(id, rev, moves[rev % 4]))).snapshot.rev, rev + 1);
    const notes = [...new Set(await on(p, 'notes'))];
    await b.context.close();
    return {studies: n - 1, moves_after_that: rev, last_move: move.code ?? move.type, notes};
  },
  // Kills the whole browser while it plays, again and again.
  async killed(profile) {
    let match = null, last = null, kills = 0, receipts = 0, unanswered = 0, committed = 0;
    for (; kills < 25; kills++) {
      const b = await browser(profile), p = await b.tab();
      assert.equal(await on(p, 'hold'), 'open');
      if (last) {
        const stood = (await on(p, 'read', last.request.match_id)).snapshot.rev;
        const again = await on(p, 'send', last.request);
        if (last.answer) assert.deepEqual(again, last.answer, 'a receipt that had arrived is still there');
        else { unanswered++; if (stood > last.request.expected_rev) committed++; assert.equal(again.type, 'receipt'); }
      }
      match ??= await on(p, 'create', 3600000);
      let rev = (await on(p, 'read', match)).snapshot.rev;
      if (rev >= 12) { match = await on(p, 'create', 3600000); rev = 0; }
      await p.exposeFunction('tell', (m) => { if (m.match_id) { match = m.match_id; last = null; } else { last = m; if (m.answer) receipts++; } });
      p.evaluate(([m, r]) => window.trial.endless(m, r, window.tell), [match, rev]).catch(() => {});
      await sleep(30 + Math.random() * 250);
      const pid = (await (await b.context.browser()?.newBrowserCDPSession?.())?.send('SystemInfo.getProcessInfo'))?.processInfo.map((x) => x.id) ?? [];
      assert.ok(pid.length > 0); for (const id of pid) { try { process.kill(id, 'SIGKILL'); } catch {} }
      await b.context.close().catch(() => {});
    }
    return {kills, receipts, unanswered, of_these_already_stored: committed};
  },
  // A browser that keeps nothing: here only imitated.
  async blocked(profile) {
    const b = await browser(profile), p = await b.context.newPage();
    await p.route('**/host-worker.mjs', async (route) => {
      const real = await (await route.fetch()).text();
      await route.fulfill({contentType: 'text/javascript', body: `navigator.storage.getDirectory = async () => { throw new DOMException('blocked', 'SecurityError'); };\n${real}`});
    });
    await p.goto(origin + '/trial.html'); await p.waitForFunction(() => window.trial);
    assert.match(await on(p, 'hold'), /^storage_blocked/);
    await b.context.close();
  },
};
let failed = 0;
for (const name of only.length ? only : Object.keys(checks)) {
  const profile = await mkdtemp(join(tmpdir(), 'tk-trial-')), started = Date.now();
  try { console.log('ok  ', name, JSON.stringify(await checks[name](profile)) ?? '', `${Date.now() - started} ms`); }
  catch (e) { failed++; console.log('FAIL', name, e.stack); }
  await rm(profile, {recursive: true, force: true, maxRetries: 5}).catch(() => {});
}
server.close(); process.exit(failed ? 1 : 0);
