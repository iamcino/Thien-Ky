// The repository on localhost, for the tests in a browser.
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {extname, join, normalize} from 'node:path';
import {fileURLToPath} from 'node:url';
const root = fileURLToPath(new URL('../../../', import.meta.url));
const wasm = process.env.TK_HOST_WEB_WASM ?? join(root, 'target/wasm32-unknown-unknown/web/tk_host_web.wasm');
const kinds = {'.html': 'text/html; charset=utf-8', '.mjs': 'text/javascript', '.json': 'application/json', '.wasm': 'application/wasm'};

/// `onreport` gets what a page reports, `isTurn` says which page may run.
export const serve = (onreport, isTurn) => new Promise((ready) => {
  const server = createServer(async (request, out) => {
    const path = normalize(new URL(request.url, 'http://localhost').pathname);
    if (path === '/report') {
      let text = ''; for await (const part of request) text += part;
      out.end(); return onreport(JSON.parse(text));
    }
    if (path.startsWith('/turn/')) return out.end(isTurn(path.slice(6)) ? 'yes' : 'no');
    try {
      const kind = kinds[extname(path)];
      if (!kind) throw Error('not for the tests');
      const data = await readFile(path === '/tk_host_web.wasm' ? wasm : join(root, path));
      out.writeHead(200, {'content-type': kind, 'cache-control': request.url.includes('keep') ? 'no-cache' : 'no-store'}).end(data);
    } catch { out.writeHead(404).end(); }
  }).listen(0, '127.0.0.1', () => ready({origin: `http://127.0.0.1:${server.address().port}`, close: () => server.close()}));
});
export const PAGE = '/crates/host-web/tests/page.html';
