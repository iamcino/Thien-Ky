// The checks for any browser that opens an address from the command line, with
// its normal profile: the page runs them by itself and reports back here.
// node run-visits.mjs HOST.wasm ENGINE.wasm MATCH-CLIENT-FOLDER 'KILL COMMAND' OPEN COMMAND ...
import assert from 'node:assert/strict';
import {execSync, spawn} from 'node:child_process';
import {serve} from './serve.mjs';
const [, , host, engine, client, kill, open, ...flags] = process.argv;
let arrived, turn = 0;
const server = await serve(0, {host, engine, client}, (report) => arrived?.(report), (n) => n === String(turn));
const visit = (run, data) => {
  const url = new URL(`http://127.0.0.1:${server.address().port}/trial.html`);
  url.searchParams.set('run', run);
  url.searchParams.set('turn', ++turn);
  if (data) url.searchParams.set('data', JSON.stringify(data));
  spawn(open, [...flags, url.href], {stdio: 'ignore', detached: true}).unref();
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error(`no report from ${run}`)), 120000);
    arrived = (report) => { clearTimeout(timer); console.log(JSON.stringify(report).slice(0, 1500)); resolve(report); };
  });
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const stop = async () => { try { execSync(kill, {stdio: 'ignore'}); } catch {} await sleep(2000); };
let code = 0;
try {
  const alone = await visit('flow,flag,speed,engine,machine');
  await stop();
  const left = (await visit('leave')).leave;
  const second = await visit('hold');
  const third = await visit('take,resend', left);
  await stop(); // with the Host open, and without a goodbye
  const later = await visit('hold,resend', left);
  await stop();
  assert.ok(!JSON.stringify(alone).includes('FAIL'));
  assert.match(second.hold, /^in_use/);
  assert.equal(third.take, 'open');
  assert.deepEqual(third.resend, left.answer, 'the same receipt in another tab');
  assert.equal(later.hold, 'open');
  assert.deepEqual(later.resend, left.answer, 'the same receipt after the browser was killed');
  console.log('all visits passed');
} catch (e) { console.error(e); code = 1; await stop(); }
server.close(); process.exit(code);
