import {openLocalBrowserSession} from '../../clients/web/browser-session.mjs';
import {openBrowserJournal} from '../../clients/web/browser-journal.mjs';
import {browserHost} from '../../crates/host-web/web/browser-host.mjs';
const settings = {mode: {type: 'local'}, policy: {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true}, time_control: {initial_ms: 600_000, increment_ms: 0}};
const real = browserHost('/tk_host_web.wasm');
const patiently = async (open) => { for (let n = 0; ; n++) { try { return await open(); } catch (e) { if (n > 200) throw e; await new Promise((r) => setTimeout(r, 20)); } } };
window.open_as = async (way) => {
  if (way === 'session') { const s = window.s = await patiently(() => openLocalBrowserSession('p', real)); await s.client.create(settings); }
  if (way === 'host_left_open') { const h = window.h = await patiently(() => real('p')); await h.exchange({version: 1, type: 'create_match', request_id: crypto.randomUUID(), settings}); }
  if (way === 'host_closed_first') { const h = await patiently(() => real('p')); await h.exchange({version: 1, type: 'create_match', request_id: crypto.randomUUID(), settings}); await h.close(); }
  if (way === 'journal') window.j = await patiently(() => openBrowserJournal('p'));
  // raw+opfs+lock+idb+beforeunload+pagehide+terminate: as much of it as is named.
  if (way.startsWith('raw')) {
    const has = (name) => way.split('+').includes(name);
    const worker = window.w = new Worker('raw-worker.mjs', {type: 'module'});
    const ask = (what) => new Promise((done) => { worker.onmessage = done; worker.postMessage(what); });
    let release = () => {}, db = null;
    await ask(has('opfs') ? 'opfs' : 'hello');
    if (has('lock')) await new Promise((got) => navigator.locks.request('raw', () => { got(); return new Promise((r) => { release = r; }); }));
    if (has('idb')) db = await new Promise((done) => { const o = indexedDB.open('raw', 1); o.onsuccess = () => done(o.result); });
    if (has('beforeunload')) addEventListener('beforeunload', () => worker.postMessage('save'));
    if (has('pagehide')) addEventListener('pagehide', async () => { db?.close(); await ask('close'); if (has('terminate')) worker.terminate(); release(); });
    if (has('terminate_only')) addEventListener('pagehide', () => worker.terminate());
  }
  return 'opened';
};
if (location.search.startsWith('?next')) { const j = await patiently(() => openBrowserJournal('p')); await j.close(); }
window.ready = 'ready';
