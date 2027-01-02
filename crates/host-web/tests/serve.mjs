// The repository on localhost, for the tests in a browser.
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {extname, join, normalize} from 'node:path';
import {fileURLToPath} from 'node:url';
import {older} from './older.mjs';
const root = fileURLToPath(new URL('../../../', import.meta.url));
const wasm = process.env.TK_HOST_WEB_WASM ?? join(root, 'target/wasm32-unknown-unknown/web/tk_host_web.wasm');
const kinds = {'.html': 'text/html; charset=utf-8', '.mjs': 'text/javascript', '.wasm': 'application/wasm'};

/// `onreport` gets what a page reports, `isTurn` says which page may run.
export const serve = (onreport, isTurn) => new Promise((ready) => {
  const server = createServer(async (request, out) => {
    let path = normalize(new URL(request.url, 'http://localhost').pathname);
    const [, trouble, file] = path.match(/^\/trouble\/([a-z_]+)\/(.*)/) ?? [];
    if (trouble) {
      if (await troubles[trouble](out, file, await readFile(wasm))) return;
      path = `/crates/host-web/web/${file}`;
    }
    if (path === '/report') {
      let text = ''; for await (const part of request) text += part;
      out.end(); return onreport(JSON.parse(text));
    }
    // A database of today goes in, one of the older site comes back.
    if (path === '/older') {
      const parts = []; for await (const part of request) parts.push(part);
      return out.end(older(Buffer.concat(parts)).file);
    }
    if (path === '/slow_disk') return setTimeout(() => out.end(), SLOW_DISK);
    if (path.startsWith('/silent/')) return out.end(first({hint: 1, machines: 3}[path.slice(8)], path) ? 'yes' : 'no');
    if (path.startsWith('/turn/')) return out.end(isTurn(path.slice(6)) ? 'yes' : 'no');
    try {
      const kind = kinds[extname(path)];
      if (!kind) throw Error('not for the tests');
      const data = await readFile(path === '/tk_host_web.wasm' ? wasm : join(root, path));
      out.writeHead(200, {'content-type': kind, 'cache-control': 'no-store'}).end(data);
    } catch { out.writeHead(404).end(); }
  }).listen(0, '127.0.0.1', () => ready({origin: `http://127.0.0.1:${server.address().port}`, close: () => server.close()}));
});

/// Ways in which a download goes wrong, as `/trouble/NAME/FILE`. `true` if that
/// was all there is to say, and otherwise the file comes as usual.
const begin = (out) => out.writeHead(200, {'content-type': 'application/wasm', 'cache-control': 'no-store'});
const script = (out, text) => out.writeHead(200, {'content-type': 'text/javascript', 'cache-control': 'no-store'}).end(text);
/// An engine that gets ready and then says nothing, or the real one. Each Worker
/// asks for itself which of them it is: Safari may get a script only once for
/// several Workers, so how often that was asked for says nothing.
const silent = (name) => `const early = [];
onmessage = (e) => early.push(e);
const quiet = await (await fetch('/silent/${name}', {cache: 'no-store'})).text() === 'yes';
if (quiet) onmessage = ({data}) => { if (data.type === 'open') postMessage('ready'); };
else await import('/crates/host-web/web/engine-worker.mjs');
for (const e of early) onmessage(e);`;
const seen = {}, first = (many, of) => (seen[of] = (seen[of] ?? 0) + 1) <= many;
/// The disk takes this long for the first write to the database itself. Only a
/// request can hold up a Worker that has no time to wait.
const SLOW_DISK = 12_000;
const slowly = (source) => {
  const write = 'try { return handles[file].write(memory(at, len), {at: to}); }';
  if (source.split(write).length !== 2) throw Error('host-worker.mjs writes in some other way');
  return `let quick = false;\n${source.replace(write, `if (file === 0 && !quick) { quick = true; const wait = new XMLHttpRequest(); wait.open('GET', '/slow_disk', false); wait.send(); }\n      ${write}`)}`;
};
const troubles = {
  slow_disk: async (out, file) => file === 'host-worker.mjs' && script(out, slowly(await readFile(join(root, 'crates/host-web/web', file), 'utf8'))),
  no_answer: () => true,
  stands_still: (out, _, data) => begin(out).write(data.subarray(0, 500_000)) || true,
  breaks_off: (out, _, data) => begin(out).write(data.subarray(0, 500_000), () => out.destroy()) || true,
  cut_short: (out, _, data) => begin(out).end(data.subarray(0, 500_000)),
  missing: (out) => out.writeHead(404).end(),
  other_page: (out) => out.writeHead(200, {'content-type': 'text/html'}).end('<!doctype html><title>Thiên Kỳ</title>'),
  // Longer than it may stand still, but it never does.
  slow: async (out, _, data) => {
    begin(out);
    for (let n = 0; n < 6; n++) {
      out.write(data.subarray(data.length * n / 6, data.length * (n + 1) / 6));
      await new Promise((later) => setTimeout(later, 3500));
    }
    return out.end();
  },
  // Any type will do, `compileStreaming` is not used.
  untyped: (out, _, data) => out.writeHead(200).end(data),
  // All of the page's own files come, only not the Worker's.
  no_worker: (_, file) => file === 'host-worker.mjs',
  // The Host comes, but its engine does not, or only to throw.
  no_engine: (out, file) => file === 'engine-worker.mjs' && out.writeHead(404).end(),
  bad_engine: (out, file) => file === 'engine-worker.mjs' && script(out, "throw Error('as it loads')"),
  dying_engine: (out, file) => file === 'engine-worker.mjs' && script(out, "onmessage = ({data}) => { if (data.type === 'open') postMessage('ready'); else throw Error('as it thinks'); }"),
  // The first engines get ready and then say nothing; those after them are fine.
  silent_hint: (out, file) => file === 'engine-worker.mjs' && script(out, silent('hint')),
  silent_machines: (out, file) => file === 'engine-worker.mjs' && script(out, silent('machines')),
  lost_worker: (out, file) => file === 'host-worker.mjs' && out.writeHead(404).end(),
};
export const PAGE = '/crates/host-web/tests/page.html';
