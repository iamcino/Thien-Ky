// Static files for the trial on localhost. To look by hand:
// node serve.mjs PORT HOST.wasm ENGINE.wasm MATCH-CLIENT-FOLDER
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {basename, dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
const web = join(dirname(fileURLToPath(import.meta.url)), 'web');
const kinds = {html: 'text/html', mjs: 'text/javascript', wasm: 'application/wasm'};
export const serve = (port, {host, engine, client}, onreport, isTurn) => new Promise((ready) => {
  const server = createServer(async (request, out) => {
    const {url} = request;
    if (url === '/report') {
      let text = ''; for await (const part of request) text += part;
      out.end(); return onreport?.(JSON.parse(text));
    }
    if (url.startsWith('/turn?')) return out.end(isTurn?.(url.slice(6)) ? 'yes' : 'no');
    const path = url.split('?')[0], name = basename(path);
    const file = path === '/host.wasm' ? host : path === '/engine.wasm' ? engine : join(path.startsWith('/a3/') ? client : web, name);
    try {
      out.setHeader('content-type', kinds[name.split('.').pop()] ?? 'text/plain');
      out.end(await readFile(file));
    } catch { out.statusCode = 404; out.end(); }
  }).listen(port, '127.0.0.1', () => ready(server));
});
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [port, host, engine, client] = process.argv.slice(2);
  await serve(port, {host, engine, client});
}
