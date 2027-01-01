// node chain-run.mjs CHROME ROUNDS WAYS: no DevTools, as a person's Chrome.
import {execSync, spawn} from 'node:child_process';
import {mkdtemp} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {serve} from '../../crates/host-web/tests/serve.mjs';
const [, , chrome, rounds, ways] = process.argv;
const print = console.log; let last = '', when = Date.now(), lines = [];
console.log = (_, text) => { last = text; when = Date.now(); lines.push(text); };
const server = await serve(() => {}, () => false);
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const profile = await mkdtemp(join(tmpdir(), 'chain-'));
let log = '';
const start = (url) => { const p = spawn(chrome, [`--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--enable-logging=stderr', url], {stdio: ['ignore', 'ignore', 'pipe'], detached: true}); p.stderr.on('data', (d) => { log += d; }); return p; };
const sh = (c) => { try { return execSync(c, {shell: '/bin/bash'}).toString().trim(); } catch (e) { return String(e.stdout ?? e); } };
let dumped = 0;
// A fresh Chrome for every round, as the visits have it.
if (process.env.FRESH) {
  const all = ways.split(','), from = Number(process.env.FRESH) % all.length, until = Date.now() + 11 * 60_000;
  for (const way of [...all.slice(from), ...all.slice(0, from)]) {
    const stops = {}; let n = 0;
    for (; n < Number(rounds) && Date.now() < until; n++) {
      lines = []; const p = start(`${server.origin}/trials/pr19/chain.html?way=${encodeURIComponent(way)}&n=${n}&part=game`);
      const began = Date.now(); let left = 0;
      while (Date.now() - began < 12_000 && !lines.some((l) => l.endsWith('alive'))) { await sleep(50); if (!left && lines.some((l) => l.includes(' next '))) left = Date.now(); if (left && Date.now() - left > 5000) break; }
      if (!lines.some((l) => l.endsWith('alive'))) {
        const stuck = lines.at(-1)?.split(' ').slice(2).join(' ') ?? 'nothing at all'; stops[stuck] = (stops[stuck] ?? 0) + 1;
        if (dumped++ < 3) {
          print(way, n, 'stuck after', stuck, '| renderers', sh("ps -eo pid,stat,pcpu,args | grep -- '--type=renderer' | grep -v grep | awk '{print $1,$2,$3}'").replace(/\n/g, '; '), '| crash files', sh(`find '${profile}' -name '*.dmp' | wc -l`), '| title', sh("xdotool getactivewindow getwindowname 2>&1 | head -1"));
          const seen = lines.length, t = Date.now(); while (Date.now() - t < 20_000 && lines.length === seen) await sleep(100);
          print(lines.length > seen ? `again after ${Date.now() - t} ms more: ${lines.at(-1)}` : 'nothing for 20 s more');
        }
      }
      try { process.kill(-p.pid, 'SIGKILL'); } catch {} await sleep(700);
    }
    print(JSON.stringify({way, rounds: n, stuck: stops}));
  }
  print([...new Set(log.split('\n').filter((l) => /FATAL|Check failed|Received signal|crash|hung|Unresponsive|ERROR/i.test(l) && !/dbus|gcm|vaapi|gpu|gl_/i.test(l)).map((l) => l.replace(/^\[[^\]]*\]/, '')))].slice(0, 30).join('\n'));
  process.exit(0);
}
for (const way of ways.split(',')) {
  const url = (n) => `${server.origin}/trials/pr19/chain.html?way=${encodeURIComponent(way)}&n=${n}&part=game`;
  let n = 0, stops = {}; const until = Date.now() + 100_000;
  let p = start(url(0)); when = Date.now() + 5000;
  while (n < Number(rounds) && Date.now() < until) {
    await sleep(100);
    n = Number(last.split(' ')[1]) || n;
    if (Date.now() - when < 5000) continue;
    const stuck = last.split(' ').slice(2).join(' '), renderers = () => sh(`pgrep -f -- '--type=renderer.*${profile}' | wc -l`);
    let more = 'never in 20 s';
    if (dumped < 3) {
      dumped++;
      print(way, 'stuck after', last, '| renderers', sh("ps -eo pid,stat,pcpu,args | grep -- '--type=renderer' | grep -v grep | awk '{print $1,$2,$3}'").replace(/\n/g, '; '), '| crash files', sh(`find '${profile}' -name '*.dmp' | wc -l`));
      print(sh("for p in $(pgrep -f -- '--type=renderer'); do for t in /proc/$p/task/*; do echo \"$p $(cat $t/comm | tr ' ' _) $(awk '{print $3}' $t/stat)\"; done; done | sort | uniq -c | sort -rn | head -40"));
      const from = Date.now(), seen = lines.length;
      while (Date.now() - from < 20_000) { await sleep(100); if (lines.length > seen) { more = `again after ${5000 + Date.now() - from} ms`; break; } }
      print(more);
    }
    stops[stuck] = (stops[stuck] ?? 0) + 1;
    try { process.kill(-p.pid, 'SIGKILL'); } catch {} await sleep(1500);
    n++; last = `${way} ${n} x`; p = start(url(n)); when = Date.now() + 5000;
  }
  print(JSON.stringify({way, rounds: n, stuck: stops, restored: lines.filter((l) => l.endsWith('restored')).length, held: lines.filter((l) => l.endsWith('lock held')).length})); lines = [];
  try { process.kill(-p.pid, 'SIGKILL'); } catch {} await sleep(1500); last = '';
}
print([...new Set(log.split('\n').filter((l) => /FATAL|Check failed|Received signal|renderer|crash|hung|Unresponsive/i.test(l)))].slice(0, 30).join('\n'));
process.exit(0);
