// Leaves a page with a running Host again and again, and looks whether the next
// page of the same site lives. node leave.mjs CHROME ROUNDS [flags]
import {spawn, execSync} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp, readFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {serve} from '../../crates/host-web/tests/serve.mjs';
const [, , chrome, rounds, ways, ...flags] = process.argv;
const server = await serve(() => {}, () => false), {origin} = server;
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const profile = await mkdtemp(join(tmpdir(), 'leave-'));
if (process.env.SEED) {
  for (let n = 0; n < 2; n++) {
    const first = spawn(chrome, [`--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', ...flags, 'about:blank'], {stdio: 'ignore', detached: true});
    await sleep(n ? 8000 : 25_000); try { process.kill(-first.pid, n ? 'SIGKILL' : 'SIGTERM'); } catch {} await sleep(3000);
  }
}
const proc = spawn(chrome, ['--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--enable-logging=stderr', ...flags, 'about:blank'], {stdio: ['ignore', 'ignore', 'pipe']});
let log = ''; proc.stderr.on('data', (d) => { log += d; });
let at; for (let n = 0; n < 1200 && !at; n++) { at = (await readFile(join(profile, 'DevToolsActivePort'), 'utf8').catch(() => '')).match(/^(\d+)\n(\S+)/); await sleep(50); }
const socket = new WebSocket(`ws://127.0.0.1:${at[1]}${at[2]}`); await once(socket, 'open');
let calls = 0; const waiting = new Map(), events = [];
socket.onmessage = ({data}) => { const m = JSON.parse(data); if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); } else if (/crash|detached|Destroyed/i.test(m.method)) events.push(m.method); };
const call = (method, params = {}, sessionId) => new Promise((resolve) => { const id = ++calls; waiting.set(id, resolve); socket.send(JSON.stringify({id, method, params, sessionId})); });
const within = (p, ms) => Promise.race([p, sleep(ms).then(() => 'nothing')]);
const tab = async (url) => {
  const {result: {targetId}} = await call('Target.createTarget', {url});
  const {result: {sessionId}} = await call('Target.attachToTarget', {targetId, flatten: true});
  await call('Page.enable', {}, sessionId); await call('Runtime.enable', {}, sessionId); await call('Inspector.enable', {}, sessionId);
  return {targetId, run: async (expression, ms = 5000) => { const r = await within(call('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true}, sessionId), ms); return r === 'nothing' ? r : r.result?.exceptionDetails ? `error ${JSON.stringify(r.result.exceptionDetails).slice(0, 300)}` : r.result?.result?.value ?? r.error?.message; }};
};
{
  const t = await tab('chrome://version/?show-variations-cmd'); await sleep(2500);
  const text = await t.run('document.body.innerText'); await call('Target.closeTarget', {targetId: t.targetId});
  console.log('VERSION', String(text).match(/Google Chrome[^\n]*\n?[^\n]*/)?.[0]);
  console.log('FEATURES', String(text).match(/--enable-features="?([^"\n]*)/)?.[1]?.split(',').map((f) => f.split('<')[0]).sort().join(' '));
  console.log('OFF', String(text).match(/--disable-features="?([^"\n]*)/)?.[1]?.split(',').map((f) => f.split('<')[0]).sort().join(' '));
}
for (const way of ways.split(',')) {
  const seen = {};
  for (let n = 0; n < Number(rounds); n++) {
    const t = await tab(`${origin}/trials/pr19/leave.html`);
    let ready; for (let k = 0; k < 200 && ready !== 'ready'; k++) { ready = await t.run('window.ready'); await sleep(20); }
    const opened = await t.run(`open_as('${way}')`, 20_000);
    await sleep(Math.random() * 600);
    await t.run(`setTimeout(() => { location.href = '/trials/pr19/leave.html?next&n=${n}'; }, 0); 1`);
    await sleep(700 + Math.random() * 300);
    events.length = 0;
    const alive = await t.run(`location.search + ' ' + window.ready`, 4000);
    const beats = alive === 'nothing' ? null : await t.run(`new Promise((r) => setTimeout(() => r('beats'), 300))`, 4000);
    const what = `${opened} | ${alive === 'nothing' ? 'HANGS' : alive.replace(/n=\d+/, '')} | ${beats} | ${events.join()}`;
    seen[what] = (seen[what] ?? 0) + 1;
    if (alive === 'nothing' || beats !== 'beats') {
      if ((globalThis.timed ??= 0) < 4) { globalThis.timed++; const from = Date.now(); const again = await t.run('1', 25_000); console.log(way, 'after', Date.now() - from, 'ms more:', again); }
      if (!globalThis.stacked) { globalThis.stacked = true; try { console.log(execSync(`for p in $(pgrep -f 'type=renderer'); do echo "== $p $(cat /proc/$p/wchan) $(grep State /proc/$p/status)"; for t in /proc/$p/task/*; do echo "$(cat $t/comm) $(cat $t/wchan) $(awk '{print $14}' $t/stat)"; done; done`).toString().slice(0, 6000)); } catch (e) { console.log(String(e)); } }
    }
    await call('Target.closeTarget', {targetId: t.targetId});
  }
  console.log(way, JSON.stringify(seen, null, 1));
}
console.log(log.split('\n').filter((l) => /ERROR|FATAL|crash|Check failed/i.test(l) && !/dbus|gcm|vaapi|gpu/i.test(l)).slice(0, 40).join('\n'));
proc.kill('SIGKILL'); server.close(); process.exit(0);
