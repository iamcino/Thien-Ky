// What a page holds of the Host, under Node and without one: the browser around
// it is made up, so that it can fail in every way and time passes at once.
// node --test crates/host-web/tests/browser-host.test.mjs
import assert from 'node:assert/strict';
import {afterEach, beforeEach, mock, test} from 'node:test';
import {browserHost} from '../web/browser-host.mjs';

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
  postMessage(data) { this.heard.push(data.type); if (data.type === 'open') answers?.forEach((type) => this.say(type)); }
  say(type, more) { queueMicrotask(() => { const e = Object.assign(new Event('message'), {data: {type, ...more}}); this.onmessage(e); this.dispatchEvent(e); }); }
  terminate() { this.ended = true; }
};
beforeEach(() => {
  workers = []; answers = ['loaded', 'ready'];
  mock.timers.enable({apis: ['setTimeout']});
});
afterEach(() => mock.timers.reset());

/// Starts to open, and tells how it has ended so far.
function open(fetched) {
  const state = {now: 'pending', signal: null};
  globalThis.fetch = (_, {signal} = {}) => { state.signal = signal; return fetched; };
  browserHost('wasm', {onnote() {}})('player-1').then((host) => { state.now = 'open'; state.host = host; }, (e) => { state.now = e.why ?? String(e); state.message = e.message; });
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
  answers = ['loaded', 'dead'];
  const state = open(Promise.resolve(new Response(PROGRAM)));
  await settle();
  assert.equal(state.now, 'not_started');
});

test('leaving the page ends it at once, at every step', async () => {
  const d = download();
  const steps = {'no answer yet': new Promise(() => {}), 'in the middle': d.answer, 'the Worker starts': Promise.resolve(new Response(PROGRAM))};
  for (const [step, answer] of Object.entries(steps)) {
    answers = ['loaded'];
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
