// node visits.mjs 'KILL COMMAND' OPEN-COMMAND ...
import {execSync, spawn} from 'node:child_process';
import {openSync} from 'node:fs';
const err = openSync('/tmp/browser.log', 'a');
const sh = (c) => { try { return execSync(c, {shell: '/bin/bash'}).toString().trim(); } catch (e) { return String(e.stdout ?? e); } };
import {serve} from '../../crates/host-web/tests/serve.mjs';
const [, , kill, open, ...flags] = process.argv;
let seen = 0, arrived, turn = 0, code = 0;
const server = await serve((report) => arrived?.(report), (n) => n === String(turn));
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const stop = async () => { try { execSync(kill, {stdio: 'ignore'}); } catch {} await sleep(2000); };
const visit = (run) => {
  spawn(open, [...flags, `${server.origin}/trials/pr19/${run === 'one' ? 'one.html?' : `page.html?keep&run=${run.replace('?', '&')}&turn=`}${++turn}`], {stdio: ['ignore', err, err], detached: true}).unref();
  return new Promise((resolve) => {
    const look = setTimeout(() => {
      console.log('STUCK', run, '| renderers', sh("ps -eo pid,stat,pcpu,etimes,args | grep -- '--type=renderer' | grep -v grep | awk '{print $1,$2,$3,$4}'").replace(/\n/g, '; '), '| crashes', sh("find /tmp/chrome-19 ~/.config/google-chrome -name '*.dmp' 2>/dev/null | wc -l"));
      console.log(sh("for p in $(pgrep -f -- '--type=renderer'); do echo \"$p $(for t in /proc/$p/task/*; do echo $(cat $t/comm | tr ' ' _):$(awk '{print $3\":\"$14+$15}' $t/stat):$(sudo cat $t/wchan); done | tr '\\n' ' ')\"; done"));
      console.log(sh("command -v import >/dev/null && import -window root /tmp/screen.png && ls -l /tmp/screen.png"));
    }, 55_000);
    const timer = setTimeout(() => { if (run === 'one' && !seen++) console.log('PICTURE', sh('import -window root -resize 50% -colors 16 /tmp/s.png && base64 -w0 /tmp/s.png'));
      console.log(`FAIL no report from ${run}`); code = 1; resolve(); }, /^(away|min|one)/.test(run) ? 10_000 : 60_000);
    arrived = (report) => { clearTimeout(timer); clearTimeout(look); const text = JSON.stringify(report); console.log(run, text); if (text.includes('FAIL')) code = 1; resolve(); };
  });
};
if (process.env.ONLY) { for (const run of process.env.ONLY.split(' ')) { await visit(run); await stop(); } } else {
await visit('durability,smoke'); await stop();
await visit('hold'); await visit('second'); await stop(); await visit('after'); await stop();
await visit('reload'); await stop();
await visit('away'); await stop();
await visit('real'); await stop(); await visit('errors'); await stop(); await visit('away_real'); await stop(); await visit('abort'); await stop(); await visit('busy'); await stop(); await visit('lost_commit'); await stop(); await visit('away_saving'); await stop(); await visit('away_loading'); await stop();
}
for (const run of (process.env.THEN ?? '').split(' ').filter(Boolean)) { await visit(run); await stop(); }
server.close(); process.exit(code);
