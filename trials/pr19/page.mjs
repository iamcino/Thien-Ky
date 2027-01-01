// Team A's journal and lock (PR 19, unchanged) in whatever browser this is.
import {openBrowserJournal} from '../../clients/web/browser-journal.mjs';
import {openLocalBrowserSession} from '../../clients/web/browser-session.mjs';
import {browserHost} from '../../crates/host-web/web/browser-host.mjs';
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const ACTOR = 'tab-actor';
const settings = {mode: {type: 'local'}, policy: {ruleset: 'casual_v1', allow_undo: true, allow_pause: true, allow_hint: true}, time_control: null};
const request = {version: 1, type: 'create_match', request_id: 'tab-1', settings};
const steps = JSON.parse(sessionStorage.steps ?? '[]'), step = (text) => { steps.push(text); sessionStorage.steps = JSON.stringify(steps);  fetch(`/step/${encodeURIComponent(text)}`, {keepalive: true}).catch(() => {}); };
const check = (ok, why) => { if (!ok) throw Error(why); };
const openReal = browserHost('/tk_host_web.wasm');
const MOVES = ['g1f3', 'g8f6', 'f3g1', 'f6g8'];
const attempt = () => openBrowserJournal(ACTOR).then((lease) => ({lease}), (e) => ({error: e.message}));
/// How often and how long it says "another tab" although there is none.
async function patiently(attempt_ = attempt) {
  const started = performance.now(); let refused = 0;
  for (;;) {
    const {lease, error} = await attempt_();
    if (lease) return {lease, refused, ms: Math.round(performance.now() - started)};
    if (!error.includes('another tab') || performance.now() - started > 8000) throw Error(error);
    refused++; await sleep(10);
  }
}
const tests = {
  async durability() {
    const open = indexedDB.open('durability-probe', 1);
    await new Promise((done, fail) => { open.onupgradeneeded = () => open.result.createObjectStore('s'); open.onsuccess = done; open.onerror = () => fail(open.error); });
    const tx = open.result.transaction('s', 'readwrite', {durability: 'strict'});
    return {durability: String(tx.durability), secure: isSecureContext, locks: !!navigator.locks};
  },
  fixed: () => tests.smoke('/trials/pr19/fixed/journal-smoke.html'),
  async busy_fixed() {
    const {openLocalBrowserSession} = await import('./fixed/browser-session.mjs');
    return tests.busy(openLocalBrowserSession);
  },
  async smoke(src = '/clients/web/journal-smoke.html') {
    const frame = document.createElement('iframe');
    frame.src = src; document.body.append(frame);
    for (let n = 0; n < 1000; n++) {
      const text = frame.contentDocument?.querySelector('#result')?.textContent ?? '';
      if (/^(PASS|FAIL)/.test(text)) return text;
      await sleep(20);
    }
    return 'FAIL no result';
  },
  // Does a transaction hear that it was aborted if its database is closed at once?
  async abort() {
    const seen = {};
    for (const closes of ['stays open', 'closed at once']) {
      const open = indexedDB.open('abort-probe', 1);
      const db = await new Promise((done) => { open.onupgradeneeded = () => open.result.createObjectStore('s'); open.onsuccess = () => done(open.result); });
      const tx = db.transaction('s', 'readwrite', {durability: 'strict'});
      const ended = new Promise((done) => { tx.onabort = () => done('told'); tx.oncomplete = () => done('complete'); });
      tx.objectStore('s').get('x'); tx.abort();
      if (closes !== 'stays open') db.close();
      seen[closes] = await Promise.race([ended, sleep(3000).then(() => 'nothing within 3 s')]);
    }
    return seen;
  },
  // The page is left while the session writes its journal. Only the event is made up.
  async busy(open = openLocalBrowserSession) {
    const session = await open(ACTOR, openReal);
    await session.client.create(settings);
    const within = (what) => Promise.race([what.then((x) => x?.type ?? 'done', (e) => `${e.name}: ${e.message}`), sleep(5000).then(() => 'nothing within 5 s')]);
    const command = session.client.command('white', {type: 'play', uci: 'e2e4'});
    dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
    const [move, close] = await Promise.all([within(command), within(session.close())]);
    const next = await within(open(ACTOR, openReal).then(async (s) => { await s.close(); }));
    return {move, close, next};
  },
  // The record of a command is on the disk, but the page never hears of it.
  async lost_commit() {
    const counted = async (actor) => { const host = await openReal(actor); return {exchange: (r) => { if (r.type === 'command') sent.push(r); return host.exchange(r); }, close: () => host.close()}; };
    const sent = [], text = (x) => JSON.stringify(x, (_, v) => v && v.constructor === Object ? Object.fromEntries(Object.entries(v).sort()) : v);
    const first = await openLocalBrowserSession(ACTOR, counted), match = (await first.client.create(settings)).snapshot.match_id;
    const real = Object.getOwnPropertyDescriptor(IDBTransaction.prototype, 'oncomplete');
    Object.defineProperty(IDBTransaction.prototype, 'oncomplete', {...real, set() {}});
    const move = first.client.command('white', {type: 'play', uci: 'e2e4'}).then(() => 'answered', (e) => e.message);
    Object.defineProperty(IDBTransaction.prototype, 'oncomplete', real);
    const wanted = first.client.pending;
    const open = indexedDB.open('thien-ky-local-outbox-v1');
    const db = await new Promise((done) => { open.onsuccess = () => done(open.result); });
    let record;
    for (let n = 0; n < 200 && !record; n++) {
      record = await new Promise((done) => { const get = db.transaction('outbox').objectStore('outbox').get('pending'); get.onsuccess = () => done(get.result); });
      await sleep(10);
    }
    db.close();
    const report = {on_disk: record?.request.request_id === wanted.request_id, sent_by_the_old: sent.length};
    dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
    const within = (what) => Promise.race([what, sleep(5000).then(() => 'nothing within 5 s')]);
    report.old_move = await within(move); report.old_close = await within(first.close().then(() => 'done', (e) => e.message));
    const next = await openLocalBrowserSession(ACTOR, counted), saved = next.client.pending;
    report.same_request = text(saved) === text(wanted);
    const answer = await next.client.retry();
    report.answer = `${answer.type} rev ${answer.snapshot?.rev}`;
    await next.client.open(match);
    report.history = next.client.snapshot.history.map((ply) => ply.uci); report.sent = sent.length; report.pending = next.client.pending;
    await next.close();
    if (!report.on_disk || !report.same_request || report.sent !== 1 || report.history.join() !== 'e2e4' || report.old_close !== 'done') report.verdict = 'FAIL';
    return report;
  },
  // Really leaves and really comes back, with a command sent just as the page goes.
  async away_saving() {
    if (sessionStorage.arrived) return {back: 'loaded anew', steps, other_page: JSON.parse(sessionStorage.arrived), next: await tests.goes_on()};
    let old = null, move = 'not sent';
    addEventListener('pagehide', (e) => {
      step(`pagehide ${e.persisted}`);
      old.client.command('white', {type: 'play', uci: 'e2e4'}).then(() => { move = 'answered'; }, (e) => { move = e.message; });
    }, {once: true}); // before the session's own
    old = await openLocalBrowserSession(ACTOR, openReal);
    sessionStorage.match = (await old.client.create(settings)).snapshot.match_id;
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { step(`pageshow ${e.persisted}`); if (e.persisted) resolve(); }));
    await sleep(500);
    location.href = `/trials/pr19/page.html?keep&run=arrive&turn=${turn}`;
    await back;
    const close = await Promise.race([old.close().then(() => 'done', (e) => e.message), sleep(5000).then(() => 'FAIL nothing within 5 s')]);
    return {back: 'kept alive', steps, close, move, told: old.signal.aborted, next: await tests.goes_on()};
  },
  // Really leaves while the Host is still coming, and really comes back.
  async away_loading() {
    const {browserHost: fresh} = await import('../../crates/host-web/web/browser-host.mjs');
    const report = {};
    if (!sessionStorage.arrived) {
      let ended = 'pending';
      openLocalBrowserSession(ACTOR, fresh('/trouble/stands_still/tk_host_web.wasm')).then(() => { ended = 'open'; }, (e) => { ended = e.why ?? e.code ?? String(e); });
      const back = new Promise((resolve) => addEventListener('pageshow', (e) => { step(`pageshow ${e.persisted}`); if (e.persisted) resolve(); }));
      addEventListener('pagehide', (e) => step(`pagehide ${e.persisted}`));
      await sleep(1000);
      location.href = `/trials/pr19/page.html?keep&run=arrive&turn=${turn}`;
      await back; await sleep(300);
      Object.assign(report, {back: 'kept alive', ended});
    } else report.back = 'loaded anew';
    const at = performance.now(), s = await openLocalBrowserSession(ACTOR, openReal);
    report.opened_again_ms = Math.round(performance.now() - at);
    report.created = (await s.client.create(settings)).type; await s.close();
    return {...report, steps, other_page: sessionStorage.arrived};
  },
  // Which part of it matters: `v` names what is left out.
  async away_less() {
    if (sessionStorage.arrived) return {back: 'loaded anew'};
    const less = new Set((query.get('v') ?? '').split('.'));
    let client, host;
    if (less.has('session')) {
      host = await openReal(ACTOR);
      if (!less.has('create')) await host.exchange({...request, request_id: crypto.randomUUID()});
      if (!less.has('close')) addEventListener('pagehide', () => host.close());
    } else {
      const old = await openLocalBrowserSession(ACTOR, () => openReal(ACTOR));
      if (!less.has('create')) await old.client.create(settings);
    }
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { if (e.persisted) resolve(); }));
    await sleep(500); location.href = `/trials/pr19/page.html?keep&run=${less.has('other') ? 'plain' : 'arrive'}&turn=${turn}`;
    await back; return {back: 'kept alive'};
  },
  async plain() { step('plain'); sessionStorage.arrived = '1'; setTimeout(() => history.back(), 1000); await sleep(60_000); },
  // Nothing but what is named: a lock the next page asks for, and a Worker.
  async min() {
    if (sessionStorage.arrived) return {back: 'loaded anew', lock: sessionStorage.arrived};
    const f = query.get('f').split('.'), started = [], Real = Worker;
    globalThis.Worker = class extends Real { constructor(url, o) {
      const v = f.find((x) => x.startsWith('v-'))?.slice(2);
      super(v ? `/trials/pr19/host-worker-v.mjs?v=${v}` : url, o); started.push(this);
      if (f.includes('noterminate')) this.terminate = () => {};
    }
    postMessage(data, ...rest) { if (!(f.includes('nosave') && data.type === 'save')) super.postMessage(data, ...rest); } };
    if (f.includes('lock')) await new Promise((got) => { navigator.locks.request('min', () => { got(); return new Promise(() => {}); }); });
    if (f.includes('host')) {
      const host = await openReal(ACTOR);
      if (f.includes('create')) localStorage.match = (await host.exchange({...request, request_id: crypto.randomUUID()})).snapshot.match_id;
      if (f.includes('close')) addEventListener('pagehide', () => { host.close(); });
    }
    if (f.includes('worker')) {
      const w = new Worker('min-worker.mjs', {type: 'module'});
      const module = f.includes('sent') ? await WebAssembly.compileStreaming(fetch('/tk_host_web.wasm')) : null;
      await new Promise((got) => { w.onmessage = got; w.postMessage({f, module}); });
      if (f.includes('save')) addEventListener('beforeunload', () => w.postMessage({close: 'save'}));
      if (f.includes('end')) w.onmessage = ({data}) => { if (data === 'closed') w.terminate(); };
      if (f.includes('close')) addEventListener('pagehide', () => { w.postMessage({close: true}); if (f.includes('race')) setTimeout(() => w.terminate(), 1000); });
    }
    if (f.includes('kill')) addEventListener('pagehide', () => started.forEach((w) => w.terminate()));
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { if (e.persisted) resolve(); }));
    await sleep(500); location.href = `/trials/pr19/page.html?keep&run=min_next&turn=${turn}`;
    await back; return {back: 'kept alive', lock: sessionStorage.arrived};
  },
  async kept() {
    const host = await openReal(ACTOR), got = await host.exchange({version: 1, type: 'get_snapshot', request_id: crypto.randomUUID(), match_id: localStorage.match});
    await host.close(); return got.snapshot?.match_id === localStorage.match ? 'the match is there' : `FAIL ${JSON.stringify(got)}`;
  },
  async min_next() {
    const at = performance.now();
    sessionStorage.arrived = 'not given';
    navigator.locks.request('min', () => { sessionStorage.arrived = `given after ${Math.round(performance.now() - at)} ms`; });
    setTimeout(() => history.back(), 1000); await sleep(60_000);
  },
  // Parts of it: the session with a Worker of no account, and the Host alone.
  async away_raw() { return tests.away_with(async () => {
    const worker = new Worker('raw-worker.mjs', {type: 'module'}), ask = (what) => new Promise((done) => { worker.onmessage = done; worker.postMessage(what); });
    await ask('opfs');
    await openLocalBrowserSession(ACTOR, async () => ({exchange: async () => { throw Error('none'); }, close: async () => { await ask('close'); worker.terminate(); }}));
  }); },
  async away_host() { return tests.away_with(async () => { const host = await openReal(ACTOR); await host.exchange({...request, request_id: crypto.randomUUID()}); addEventListener('pagehide', () => host.close()); }); },
  async away_with(open) {
    if (sessionStorage.arrived) return {back: 'loaded anew'};
    await open();
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { if (e.persisted) resolve(); }));
    await sleep(500); location.href = `/trials/pr19/page.html?keep&run=arrive&turn=${turn}`;
    await back; return {back: 'kept alive'};
  },
  async goes_on() {
    const s = await openLocalBrowserSession(ACTOR, openReal), pending = s.client.pending?.type ?? null;
    if (pending) await s.client.retry();
    await s.client.open(sessionStorage.match);
    const before = s.client.snapshot.history.map((ply) => ply.uci);
    if (!before.length) await s.client.command('white', {type: 'play', uci: 'd2d4'});
    await s.client.command('black', {type: 'play', uci: 'd7d5'});
    const history = s.client.snapshot.history.map((ply) => ply.uci); await s.close();
    return {pending, before, history};
  },
  async top() { location.href = '/trials/pr19/marked-smoke.html'; await sleep(60_000); },
  async marked() {
    const frame = document.createElement('iframe');
    frame.src = '/trials/pr19/marked-smoke.html'; document.body.append(frame);
    let text = '';
    for (let n = 0; n < 500 && !/PASS|FAIL/.test(text); n++) { text = frame.contentDocument?.querySelector('#result')?.textContent ?? ''; await sleep(20); }
    return text;
  },
  // Is the one who held a lock told that it was stolen?
  async steal() {
    const seen = {}; let told = 'nothing within 3 s';
    await new Promise((got) => navigator.locks.request('steal-probe', () => { got(); return new Promise(() => {}); }).then(() => told = 'ended', (e) => told = e.name));
    navigator.locks.request('steal-probe', {steal: true}, () => { seen.stolen = true; return sleep(4000); }).catch((e) => seen.thief = e.name);
    await sleep(3000); return {...seen, told};
  },
  // What the clock gets back after a reload, by what closes the Host.
  async clocks() {
    const ways = ['none', 'pagehide', 'beforeunload', 'visibilitychange'];
    const state = JSON.parse(sessionStorage.clocks ?? '{"n":0,"back":{}}');
    const host = await openReal(ACTOR), ask = (type, body) => host.exchange({version: 1, type, request_id: crypto.randomUUID(), ...body});
    const white = async () => (await ask('get_snapshot', {match_id: state.match})).snapshot.clock.white_ms;
    const way = ways[Math.floor(state.n / 4)];
    if (state.match) (state.back[ways[Math.floor((state.n - 1) / 4)]] ??= []).push(await white() - state.white);
    if (!way) { await host.close(); return state.back; }
    state.match = (await ask('create_match', {settings: {...settings, time_control: {initial_ms: 60_000, increment_ms: 0}}})).snapshot.match_id;
    if (way !== 'none') addEventListener(way, () => { if (way !== 'visibilitychange' || document.hidden) host.close(); });
    await sleep(400); state.white = await white(); state.n++;
    sessionStorage.clocks = JSON.stringify(state); location.reload(); await sleep(60_000);
  },
  async hold() { const {lease, refused, ms} = await patiently(); window.lease = lease; await lease.journal.save(request); return {saved: (await lease.journal.load()).request_id, refused, ms}; },
  async second() { return (await attempt()).error ?? 'FAIL got the lease'; },
  async after() {
    const {lease, refused, ms} = await patiently();
    const kept = (await lease.journal.load())?.request_id ?? null;
    await lease.journal.clear('tab-1'); await lease.close();
    return {kept, refused, ms};
  },
  // Reloads itself while it holds the lease, ten times.
  async reload() {
    const seen = JSON.parse(sessionStorage.seen ?? '[]');
    const {lease, refused, ms} = await patiently();
    window.lease = lease;
    seen.push([refused, ms]); sessionStorage.seen = JSON.stringify(seen);
    if (seen.length <= 10) { location.reload(); await sleep(60_000); }
    await lease.close();
    return {refusals_and_ms_after_each_reload: seen.slice(1)};
  },
  // Leaves for another page of the site and comes back with the back button.
  async away() {
    if (sessionStorage.arrived) return {back: 'loaded anew', steps, other_page: JSON.parse(sessionStorage.arrived)};
    const {lease} = await patiently(); step('lease');
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { step(`pageshow ${e.persisted}`); if (e.persisted) resolve(); }));
    addEventListener('pagehide', (e) => step(`pagehide ${e.persisted}`));
    await sleep(500); // some browsers keep no page that leaves at once
    location.href = `/trials/pr19/page.html?keep&run=arrive&turn=${turn}`;
    await back;
    const report = {back: 'kept alive', steps};
    const within = (what) => Promise.race([what.then((x) => x ?? 'works', (e) => `${e.name}: ${e.message}`), sleep(3000).then(() => 'nothing within 3 s')]);
    report.journal_load = await within(lease.journal.load());
    report.journal_save = await within(lease.journal.save(request));
    await lease.journal.clear('tab-1').catch(() => {});
    report.second_lease = await within(attempt().then((got) => got.error ?? 'given'));
    report.close = await within(lease.close());
    report.after_close = await within(attempt().then((got) => got.error ?? 'given'));
    report.other_page = sessionStorage.arrived;
    return report;
  },
  // The same with the real Host behind the session, and a second session after it.
  async away_real() {
    if (sessionStorage.arrived) return {back: 'loaded anew', steps, other_page: JSON.parse(sessionStorage.arrived)};
    const openHost = () => openReal(ACTOR);
    const old = await openLocalBrowserSession(ACTOR, openHost);
    await old.client.create(settings); step('match');
    const back = new Promise((resolve) => addEventListener('pageshow', (e) => { step(`pageshow ${e.persisted}`); if (e.persisted) resolve(); }));
    addEventListener('pagehide', (e) => step(`pagehide ${e.persisted}`));
    await sleep(500);
    location.href = `/trials/pr19/page.html?keep&run=arrive&turn=${turn}`;
    await back;
    const report = {back: 'kept alive', steps, told: old.signal?.aborted, code: old.signal?.reason?.code};
    const within = (what) => Promise.race([what.then((x) => x?.type ?? x ?? 'works', (e) => `${e.name}: ${e.message}`), sleep(5000).then(() => 'nothing within 5 s')]);
    let next = null;
    report.second_session = await within(openLocalBrowserSession(ACTOR, openHost).then((got) => { next = got; return 'opened'; }));
    if (next) {
      report.second_creates = await within(next.client.create(settings));
      report.old_plays = await within(old.client.command('white', {type: 'play', uci: 'e2e4'}));
      report.second_plays = await within(next.client.command('white', {type: 'play', uci: 'd2d4'}));
      report.second_tries_again = await within(next.client.retry());
    }
    report.old_close = await within(old.close());
    report.second_closes = await within(next.close());
    return report;
  },
  async arrive() {
    step('arriving');
    const seen = await patiently().then(async ({lease, refused, ms}) => { await lease.close(); return {refused, ms}; }, (e) => e.message);
    sessionStorage.arrived = JSON.stringify(seen); step('arrived');
    setTimeout(() => { step(`back from ${history.length}`); history.back(); }, 300); await sleep(60_000);
  },
  // The real Host behind openLocalBrowserSession, and a reload in the middle of
  // a command, 16 times: as it is sent, when its answer has just come, or any time.
  async real() {
    const state = JSON.parse(sessionStorage.real ?? '{"round":0,"refused":[],"opened_ms":[],"replayed":0,"first_time":0,"nothing_saved":0,"answered":0}');
    const keep = () => { sessionStorage.real = JSON.stringify(state); };
    const go = () => { location.reload(); return new Promise(() => {}); };
    let raw, hook = null;
    const openHost = async (actor) => {
      check(actor === ACTOR, 'actor');
      const host = await openReal(ACTOR); raw = host.exchange;
      return {exchange: (request) => hook ? hook(request) : host.exchange(request), close: () => host.close()};
    };
    const started = performance.now();
    const {lease: session, refused} = await patiently(() =>
      openLocalBrowserSession(ACTOR, openHost).then((lease) => ({lease}), (e) => ({error: e.message})));
    const {client} = session;
    if (!state.match) state.match = (await client.create(settings)).snapshot.match_id;
    else {
      state.refused.push(refused); state.opened_ms.push(Math.round(performance.now() - started));
      const snapshot = async () => (await raw({version: 1, type: 'get_snapshot', request_id: crypto.randomUUID(), match_id: state.match})).snapshot;
      const before = (await snapshot()).rev;
      if (client.pending) {
        check(client.pending.expected_rev === state.rev, 'another request');
        if (before > state.rev) state.replayed++; else state.first_time++;
        const answer = await client.retry();
        check(answer.type === 'receipt' && answer.snapshot.rev === state.rev + 1, `answer ${JSON.stringify(answer).slice(0, 200)}`);
        check((await snapshot()).rev === state.rev + 1, 'not once');
      } else if (before > state.rev) state.answered++; else state.nothing_saved++;
    }
    check(client.pending === null, 'still pending');
    await client.open(state.match);
    if (state.round < 16) {
      const way = state.round++ % 3;
      state.rev = client.snapshot.rev; keep();
      if (way === 0) hook = (request) => { raw(request); return go(); };
      if (way === 1) hook = async (request) => { await raw(request); return go(); };
      if (way === 2) setTimeout(go, Math.random() * 30);
      client.command(client.snapshot.side_to_move, {type: 'play', uci: MOVES[state.rev % 4]});
      await sleep(60_000);
    }
    const second = await openLocalBrowserSession(ACTOR, openHost).then(() => 'FAIL opened', (e) => e.message);
    const flying = [1, 2, 3].map(() => client.poll().then(() => 'answer', (e) => e.message));
    const at = performance.now(); await session.close();
    return {...state, match: undefined, second, close_ms: Math.round(performance.now() - at), at_close: await Promise.all(flying),
      after_close: await client.poll().then(() => 'FAIL', (e) => e.message)};
  },
  // What the page gets when the Host refuses, or stops, through the session.
  async errors() {
    const seen = {};
    const other = await openReal(ACTOR);
    const refused = await openLocalBrowserSession(ACTOR, () => openReal(ACTOR)).catch((e) => e);
    seen.refused = {name: refused.name, why: refused.why}; await other.close();
    let host; const session = await openLocalBrowserSession(ACTOR, async () => host = await openReal(ACTOR));
    await session.client.create(settings);
    host.crash(); // and the next request starts it anew
    await session.client.poll().then(() => seen.poll_at_crash = 'answer', (e) => seen.poll_at_crash = e.message);
    seen.poll_after_crash = await session.client.poll();
    await session.close();
    return seen;
  },
};
const query = new URLSearchParams(location.search), turn = query.get('turn');
step(`loaded ${query.get('run')}`);
if (await (await fetch(`/turn/${turn}`)).text() === 'yes') {
  const report = {browser: navigator.userAgent.replace(/.*(Firefox|Version|Chrome)/, '$1')};
  for (const name of query.get('run').split(',')) { try { report[name] = await tests[name](); } catch (e) { report[name] = `FAIL ${e.name}: ${e.message} ${e.stack} after ${steps.join(', ')}`; } }
  document.getElementById('result').textContent = JSON.stringify(report);
  await fetch('/report', {method: 'POST', body: JSON.stringify(report)});
}
