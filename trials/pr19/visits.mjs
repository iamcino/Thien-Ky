// node visits.mjs 'KILL COMMAND' OPEN-COMMAND ...
import {execSync, spawn} from 'node:child_process';
import {serve} from '../../crates/host-web/tests/serve.mjs';
const [, , kill, open, ...flags] = process.argv;
let arrived, turn = 0, code = 0;
const server = await serve((report) => arrived?.(report), (n) => n === String(turn));
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const stop = async () => { try { execSync(kill, {stdio: 'ignore'}); } catch {} await sleep(2000); };
const visit = (run) => {
  spawn(open, [...flags, `${server.origin}/trials/pr19/page.html?keep&run=${run}&turn=${++turn}`], {stdio: 'ignore', detached: true}).unref();
  return new Promise((resolve) => {
    const timer = setTimeout(() => { console.log(`FAIL no report from ${run}`); code = 1; resolve(); }, 60_000);
    arrived = (report) => { clearTimeout(timer); const text = JSON.stringify(report); console.log(run, text); if (text.includes('FAIL')) code = 1; resolve(); };
  });
};
if (process.env.ONLY) { for (const run of process.env.ONLY.split(' ')) { await visit(run); await stop(); } } else {
await visit('durability,smoke'); await stop();
await visit('hold'); await visit('second'); await stop(); await visit('after'); await stop();
await visit('reload'); await stop();
await visit('away'); await stop();
await visit('real'); await stop(); await visit('errors'); await stop(); await visit('away_real'); await stop(); await visit('abort'); await stop(); await visit('busy'); await stop(); await visit('lost_commit'); await stop(); await visit('away_saving'); await stop(); await visit('away_loading'); await stop();
}
server.close(); process.exit(code);
