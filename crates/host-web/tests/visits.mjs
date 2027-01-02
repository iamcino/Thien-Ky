// For any browser that opens an address from the command line, with an ordinary
// profile: the page runs by itself and reports back here.
// node visits.mjs 'KILL COMMAND' OPEN-COMMAND ...
import assert from 'node:assert/strict';
import {execSync, spawn} from 'node:child_process';
import {PAGE, serve} from './serve.mjs';
const [, , kill, open, ...flags] = process.argv;
let arrived, turn = 0;
const server = await serve((report) => arrived?.(report), (n) => n === String(turn));
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const stop = async () => { try { execSync(kill, {stdio: 'ignore'}); } catch {} await sleep(2000); };
const visit = (run, data) => {
  const url = new URL(server.origin + PAGE);
  url.search = new URLSearchParams({run, turn: ++turn, data: JSON.stringify(data ?? null)});
  spawn(open, [...flags, url.href], {stdio: 'ignore', detached: true}).unref();
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error(`no report from ${run}`)), 150_000);
    arrived = (report) => { clearTimeout(timer); console.log(JSON.stringify(report).slice(0, 600)); resolve(report); };
  });
};
let code = 0;
try {
  const alone = await visit('flow,refused,whole_match,matches,puzzles,upgraded,unstored,flag,left,kept');
  const machine = await visit('machine');
  const trouble = [await visit('trouble'), await visit('slow_upgrade'), await visit('no_engine'), await visit('silent_engine')];
  await stop();
  const left = (await visit('leave')).leave;
  const second = await visit('hold');
  await stop(); // with the Host open, and without a goodbye
  const reloads = [await visit('reloads'), await visit('clock')];
  await stop();
  const later = await visit('hold,resend', left);
  await stop();
  assert.ok(!JSON.stringify([alone, machine, trouble, reloads]).includes('FAIL'));
  assert.equal(second.hold, 'local_host_busy');
  assert.equal(later.hold, 'open');
  assert.deepEqual(later.resend, left.answer, 'the same receipt after the browser was killed');
  console.log('all visits passed');
} catch (e) { console.error(e); code = 1; await stop(); }
server.close(); process.exit(code);
