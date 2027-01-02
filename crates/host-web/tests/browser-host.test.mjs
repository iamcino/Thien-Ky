// What a page holds of the Host, under Node and without one: the browser around
// it is made up, so that it can fail in every way and time passes at once.
// node --test crates/host-web/tests/browser-host.test.mjs
import assert from 'node:assert/strict';
import {afterEach, beforeEach, mock, test} from 'node:test';
import {browserHost} from '../web/browser-host.mjs';
import {areKept, askToKeep} from '../web/kept.mjs';

// The smallest program there is.
const PROGRAM = Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0);
// The real clock: compiling happens in another thread.
const {setTimeout: really} = globalThis;
const settle = () => new Promise((later) => really(later, 40));
const page = new EventTarget();
for (const name of ['addEventListener', 'removeEventListener', 'dispatchEvent']) globalThis[name] = page[name].bind(page);
Object.defineProperty(navigator, 'storage', {value: {getDirectory() {}}, configurable: true});

let workers, answers;
globalThis.Worker = class extends EventTarget {
  constructor() { super(); this.ended = false; this.heard = []; workers.push(this); }
  postMessage(data) { this.heard.push(data.type); this.last = data; if (data.type === 'open') answers?.forEach((type) => this.say(type)); }
  say(type, more) { queueMicrotask(() => { const e = Object.assign(new Event('message'), {data: {type, ...more}}); this.onmessage(e); this.dispatchEvent(e); }); }
  terminate() { this.ended = true; }
};
beforeEach(() => {
  workers = []; answers = ['loaded', 'ready'];
  mock.timers.enable({apis: ['setTimeout']});
});
afterEach(() => mock.timers.reset());

/// Starts to open, and tells how it has ended so far.
function open(fetched, options = {}) {
  const state = {now: 'pending', signal: null};
  globalThis.fetch = (_, {signal} = {}) => { state.signal = signal; return fetched; };
  browserHost('wasm', {onnote() {}, ...options})('player-1').then((host) => { state.now = 'open'; state.host = host; }, (e) => { state.now = e.why ?? String(e); state.message = e.message; });
  return state;
}
const pass = async (ms) => { mock.timers.tick(ms); await settle(); };
/// A download that is fed by hand.
function download() {
  let feed;
  return {answer: Promise.resolve(new Response(new ReadableStream({start(c) { feed = c; }}))), send: (bytes) => feed.enqueue(bytes), end: () => feed.close(), fail: (e) => feed.error(e)};
}

test('a download that stands still ends, before or after it began', async () => {
  for (const started of [false, true]) {
    const d = download(), state = open(started ? d.answer : new Promise(() => {}));
    await settle();
    if (started) { d.send(PROGRAM.subarray(0, 4)); await settle(); }
    await pass(14_999);
    assert.equal(state.now, 'pending');
    await pass(1);
    assert.deepEqual([state.now, state.signal.aborted, workers.length], ['download_failed', true, 0]);
  }
});

test('a slow download may take its time', async () => {
  const d = download(), state = open(d.answer);
  await settle();
  for (const byte of PROGRAM) { await pass(14_000); d.send(Uint8Array.of(byte)); await settle(); }
  d.end(); await settle();
  assert.equal(state.now, 'open');
  await pass(60_000);
  assert.deepEqual([state.now, workers[0].ended], ['open', false], 'and nothing is left that could still end it');
});

test('what is not the program is refused', async () => {
  const broken = download(); broken.send(PROGRAM); broken.fail(new TypeError('the line broke'));
  const wrong = {'HTTP 404': new Response('', {status: 404}), CompileError: new Response('<!doctype html>'), 'the line broke': broken.answer, 'no net': null};
  for (const [part, answer] of Object.entries(wrong)) {
    const state = open(answer ? Promise.resolve(answer) : Promise.reject(new TypeError('no net')));
    await settle();
    assert.equal(state.now, 'download_failed', part);
    assert.ok(state.message.includes(part), state.message);
  }
});

test('a Worker that does not get ready ends too', async () => {
  for (const [says, why] of [[[], 'download_failed'], [['loaded'], 'not_started']]) {
    answers = says;
    const state = open(Promise.resolve(new Response(PROGRAM)));
    await settle(); await pass(9_999);
    assert.equal(state.now, 'pending');
    await pass(1);
    assert.deepEqual([state.now, workers.at(-1).ended], [why, true]);
  }
  let told = 0;
  answers = ['loaded', 'upgrading'];
  for (const ready of [true, false]) {
    const state = open(Promise.resolve(new Response(PROGRAM)), {onupgrade: () => told++});
    await settle(); await pass(299_999);
    assert.equal(state.now, 'pending', 'an upgrade may take longer');
    if (ready) { workers.at(-1).say('ready'); await settle(); }
    await pass(1);
    assert.deepEqual([state.now, workers.at(-1).ended], ready ? ['open', false] : ['not_started', true]);
  }
  assert.equal(told, 2);
  answers = ['loaded', 'dead'];
  const state = open(Promise.resolve(new Response(PROGRAM)));
  await settle();
  assert.equal(state.now, 'not_started');
});

test('leaving the page ends it at once, at every step', async () => {
  const d = download();
  const steps = {'no answer yet': new Promise(() => {}), 'in the middle': d.answer, 'the Worker starts': Promise.resolve(new Response(PROGRAM))};
  for (const [step, answer] of [...Object.entries(steps), ['the database is upgraded', steps['the Worker starts'].then(() => new Response(PROGRAM))]]) {
    answers = ['loaded', ...step.includes('upgraded') ? ['upgrading'] : []];
    const state = open(answer);
    await settle();
    if (answer === d.answer) { d.send(PROGRAM); await settle(); }
    assert.equal(state.now, 'pending', step);
    dispatchEvent(new Event('pagehide')); await settle();
    assert.equal(state.now, 'left', step);
    assert.ok(workers.every((worker) => worker.ended), step);
  }
  // Also if the last of it arrives in the same moment.
  const last = download(), state = open(last.answer), before = workers.length;
  await settle(); last.send(PROGRAM); last.end(); dispatchEvent(new Event('pagehide')); await settle();
  assert.deepEqual([state.now, workers.slice(before).filter((worker) => !worker.ended).length], ['left', 0]);
});

/// An open Host, and what becomes of this call to it.
async function opened(options) {
  const state = open(Promise.resolve(new Response(PROGRAM)), options);
  await settle();
  assert.equal(state.now, 'open', state.message);
  return state.host;
}
function follow(promise) {
  const call = {now: 'pending'};
  promise.then((value) => { call.now = 'done'; call.value = value; }, (e) => { call.now = e.why ?? e.message; });
  return call;
}
const reply = async (answer) => { workers.at(-1).say('answer', {call: workers.at(-1).last.call, text: JSON.stringify(answer)}); await settle(); };

test('all matches come as one file and go back in', async () => {
  const host = await opened();
  const saving = follow(host.saveMatches());
  await settle();
  assert.equal(workers[0].last.type, 'save_matches');
  // Far longer than any request may take.
  await pass(200_000);
  await reply({text: '{}\nĐẹp\n', matches: 3, studies: 1, puzzles: 4, left_out: 2});
  const {file, ...counts} = saving.value;
  assert.deepEqual(counts, {matches: 3, studies: 1, puzzles: 4, leftOut: 2});
  assert.match(file.name, /^thien-ky-\d{4}-\d\d-\d\d\.jsonl$/);
  assert.equal(await file.text(), '{}\nĐẹp\n');

  const loading = follow(host.loadMatches(file));
  await settle();
  assert.deepEqual([workers[0].last.type, workers[0].last.text], ['load_matches', '{}\nĐẹp\n']);
  await reply({matches: {added: ['m-1']}});
  assert.deepEqual(loading.value, {matches: {added: ['m-1']}});
  const refused = follow(host.loadMatches(file));
  await settle(); await reply({error: 'not_saved'});
  assert.equal(refused.now, 'not_saved');

  const before = workers[0].heard.length;
  const large = follow(host.loadMatches({size: 2 ** 40, text() { throw Error('read it all the same'); }}));
  await settle();
  assert.deepEqual([large.now, workers[0].heard.length], ['too_large', before]);
  const never = follow(host.saveMatches());
  await settle(); await pass(299_999);
  assert.equal(never.now, 'pending');
  await pass(1);
  assert.equal(never.now, 'no answer in time');
});

test('without storage nobody is told that lost matches never were', async () => {
  const {storage} = navigator;
  Object.defineProperty(navigator, 'storage', {value: undefined, configurable: true});
  const blocked = open(Promise.resolve(new Response(PROGRAM)));
  await settle();
  assert.equal(blocked.now, 'storage_blocked', 'nothing changes by itself');
  const host = await opened({stored: false});
  assert.deepEqual([host.stored, workers[0].last.stored], [false, false]);
  workers[0].say('dead'); await settle();
  const after = follow(host.exchange({}));
  await settle();
  assert.deepEqual([after.now, workers.length], ['lost', 1]);
  Object.defineProperty(navigator, 'storage', {value: storage, configurable: true});

  // With storage a new one goes on.
  const kept = await opened();
  assert.deepEqual([kept.stored, workers[1].last.stored], [true, true]);
  workers[1].say('dead'); await settle();
  follow(kept.exchange({})); await settle();
  assert.equal(workers.length, 3);
});

test('whether the browser keeps the matches', async () => {
  const browser = (persisted, persist) => ({asked: 0, persisted: async () => persisted, persist() { this.asked++; return persist(); }});
  const yes = browser(false, async () => true), already = browser(true), no = browser(false, async () => false);
  const broken = browser(false, async () => { throw Error('no'); });
  assert.deepEqual([await askToKeep(yes), await askToKeep(already), await askToKeep(no), await askToKeep(broken)], [true, true, false, false]);
  assert.deepEqual([yes.asked, already.asked], [1, 0], 'nobody is asked twice');
  assert.deepEqual([await areKept(already), await areKept(yes), await areKept(undefined), await askToKeep(null)], [true, false, false, false]);
});
