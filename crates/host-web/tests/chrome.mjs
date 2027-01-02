// What takes more than one page or a hand on the browser, in a real Chrome or
// Chromium over its debugging port. Needs nothing but Node 22.
// node chrome.mjs CHROME [check ...]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdir, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {PAGE, serve} from './serve.mjs';
const [, , chrome, ...only] = process.argv;
const server = await serve(() => {}, () => false), {origin} = server;
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const until = async (what, seconds = 10) => { for (let n = 0; n < seconds * 40; n++) { const v = await what(); if (v) return v; await sleep(25); } throw Error(`waited too long: ${what}`); };
const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const command = (match_id, rev, uci) => ({version: 1, type: 'command', request_id: `m${rev}`, match_id, expected_rev: rev, as_side: rev % 2 ? 'black' : 'white', command: {type: 'play', uci}});

class Browser {
  #calls = 0; #waiting = new Map(); #socket; #process; told = [];
  static async start(profile) {
    const self = new Browser();
    await rm(join(profile, 'DevToolsActivePort'), {force: true});
    self.#process = spawn(chrome, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--no-sandbox', 'about:blank'], {stdio: 'ignore', detached: true});
    const [port, path] = await until(async () => (await readFile(join(profile, 'DevToolsActivePort'), 'utf8').catch(() => '')).match(/^(\d+)\n(\S+)/)?.slice(1), 60); // the very first start on a machine takes long
    self.#socket = new WebSocket(`ws://127.0.0.1:${port}${path}`);
    await once(self.#socket, 'open');
    self.#socket.onmessage = ({data}) => {
      const {id, result, error, method, params} = JSON.parse(data);
      if (method === 'Runtime.bindingCalled') self.told.push(JSON.parse(params.payload));
      if (error) self.#waiting.get(id)?.reject(Error(error.message)); else self.#waiting.get(id)?.resolve(result);
      self.#waiting.delete(id);
    };
    return self;
  }
  call(method, params = {}, sessionId) {
    return new Promise((resolve, reject) => {
      const id = ++this.#calls;
      this.#waiting.set(id, {resolve, reject});
      this.#socket.send(JSON.stringify({id, method, params, sessionId}));
    });
  }
  async tab(url = origin + PAGE) {
    const {targetId} = await this.call('Target.createTarget', {url});
    const {sessionId} = await this.call('Target.attachToTarget', {targetId, flatten: true});
    const call = (method, params) => this.call(method, params, sessionId);
    const evaluate = async (expression) => {
      const {result, exceptionDetails: e} = await call('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true});
      if (e) throw Error(e.exception?.description ?? e.text);
      return result.value;
    };
    const loaded = () => until(() => evaluate('!!window.page').catch(() => false));
    await call('Runtime.enable'); await call('Page.enable');
    await loaded();
    return {
      call, evaluate, loaded,
      on: (name, ...args) => evaluate(`page.${name}(...${JSON.stringify(args)})`),
      close: () => this.call('Target.closeTarget', {targetId}),
    };
  }
  /// As if the power went, as far as Chrome can tell.
  async kill() { try { process.kill(-this.#process.pid, 'SIGKILL'); } catch {} await once(this.#process, 'exit').catch(() => {}); this.#socket.close(); }
}

const checks = {
  async alone(profile) {
    const b = await Browser.start(profile), p = await b.tab(), results = {};
    for (const name of ['flow', 'refused', 'whole_match', 'matches', 'puzzles', 'upgraded', 'unstored', 'kept', 'flag', 'left']) results[name] = (await p.on(name)) ?? 'ok';
    await b.kill(); return results;
  },
  async machine(profile) { const b = await Browser.start(profile), p = await b.tab(), result = await p.on('machine'); await b.kill(); return result; },
  async no_engine(profile) { const b = await Browser.start(profile), p = await b.tab(), result = await p.on('no_engine'); await b.kill(); return result; },
  async silent_engine(profile) { const b = await Browser.start(profile), p = await b.tab(), result = await p.on('silent_engine'); await b.kill(); return result; },
  /// Somebody has told Chrome that sites may store nothing.
  async blocked(profile) {
    await mkdir(join(profile, 'Default'), {recursive: true});
    await writeFile(join(profile, 'Default', 'Preferences'), JSON.stringify({profile: {default_content_setting_values: {cookies: 2}}}));
    const b = await Browser.start(profile), p = await b.tab();
    const stored = await p.on('direct');
    assert.equal(stored, 'storage_blocked');
    await p.on('unstored');
    const through_session = await p.on('session_unstored');
    await b.kill(); return {stored, through_session};
  },
  async trouble(profile) { const b = await Browser.start(profile), p = await b.tab(), result = await p.on('trouble'); await b.kill(); return result; },
  async slow_upgrade(profile) { const b = await Browser.start(profile), p = await b.tab(), result = await p.on('slow_upgrade'); await b.kill(); return result; },
  async two_tabs(profile) {
    const b = await Browser.start(profile), one = await b.tab(), two = await b.tab();
    assert.equal(await one.on('hold'), 'open');
    const id = await one.on('create', 60_000), sent = command(id, 0, 'e2e4'), first = await one.on('send', sent);
    assert.equal(first.type, 'receipt');
    assert.equal(await two.on('hold'), 'local_host_busy');
    assert.equal((await one.on('send', command(id, 1, 'e7e5'))).type, 'receipt', 'and the first one goes on');
    await one.close();
    await until(async () => await two.on('hold') === 'open'); // free once the tab is gone
    assert.deepEqual(await two.on('send', sent), first, 'the same receipt in the other tab');
    await b.kill();
  },
  /// Reloads in the middle of a command and with the clock running.
  async reloads(profile) {
    const b = await Browser.start(profile), p = await b.tab(), results = {};
    // The page that is asked goes away, and the next one goes on.
    for (const name of ['reloads', 'clock']) while (!results[name]) {
      results[name] = await p.on(name).catch((e) => { if (!/navigated|context/i.test(e.message)) throw e; });
      await p.loaded();
    }
    await b.kill(); return results;
  },
  async full(profile) {
    const b = await Browser.start(profile), p = await b.tab();
    assert.equal(await p.on('hold'), 'open');
    const id = await p.on('create', 600_000);
    const {usage} = await p.call('Storage.getUsageAndQuota', {origin});
    await p.call('Storage.overrideQuotaForOrigin', {origin, quotaSize: Math.ceil(usage) + 1});
    // Studies are the largest thing to store. Fill until the browser refuses.
    const study = (n) => ({version: 1, type: 'import_pgn', request_id: `s${n}`, pgn: `[Event "${String(n).padEnd(200_000, 'x')}"]\n\n1. e4 e5 *\n`});
    let n = 0, answer;
    do answer = await p.on('send', study(n++)); while (answer.type === 'imported_study' && n < 200);
    assert.equal(answer.code, 'unavailable', 'not stored, so not confirmed');
    let rev = 0, move;
    do { move = await p.on('send', command(id, rev, MOVES[rev % 4])); if (move.type === 'receipt') rev++; } while (move.type === 'receipt' && rev < 8);
    assert.equal((await p.on('read', id)).rev, rev, 'what was refused has not happened');
    await p.call('Storage.overrideQuotaForOrigin', {origin});
    assert.equal((await p.on('send', study(n - 1))).type, 'imported_study', 'the same request goes on');
    assert.equal((await p.on('send', command(id, rev, MOVES[rev % 4]))).snapshot.rev, rev + 1);
    const notes = await p.on('notes');
    assert.ok(notes.some((note) => note.includes('QuotaExceededError')));
    await b.kill(); return {studies: n - 1, moves_after_that: rev};
  },
  // Kills the whole browser while it plays, again and again.
  async killed(profile) {
    const KILLS = 15;
    let match = null, last = null, receipts = 0, unheard = 0, stored = 0;
    for (let kills = 0; kills < KILLS; kills++) {
      const b = await Browser.start(profile), p = await b.tab();
      assert.equal(await p.on('hold'), 'open');
      if (last) {
        const {match_id, expected_rev} = last.request, {rev} = await p.on('read', match_id);
        const again = await p.on('send', last.request);
        if (last.answer) assert.deepEqual(again, last.answer, 'a receipt that arrived is still there');
        else { unheard++; if (rev > expected_rev) stored++; assert.equal(again.snapshot?.rev, expected_rev + 1); }
        match = match_id;
      }
      match ??= await p.on('create', 3_600_000);
      await p.call('Runtime.addBinding', {name: 'tell'});
      const {rev} = await p.on('read', match);
      p.on('endless', match, rev).catch(() => {});
      await sleep(30 + Math.random() * 250);
      await b.kill();
      receipts += b.told.filter((told) => told.answer).length;
      last = b.told.at(-1) ?? null;
    }
    assert.ok(receipts > KILLS, `only ${receipts} receipts`);
    return {kills: KILLS, receipts, unheard, of_these_already_stored: stored};
  },
};

let failed = 0;
for (const name of only.length ? only : Object.keys(checks)) {
  const profile = await mkdtemp(join(tmpdir(), 'tk-host-web-')), started = Date.now();
  try { console.log('ok  ', name, JSON.stringify(await checks[name](profile)) ?? '', `${Date.now() - started} ms`); }
  catch (e) { failed++; console.log('FAIL', name, e.stack); }
  await rm(profile, {recursive: true, force: true, maxRetries: 5}).catch(() => {});
}
server.close(); process.exit(failed ? 1 : 0);
