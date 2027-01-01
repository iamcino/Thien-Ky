let ops = [], chunk = new Uint8Array(4096), handle, instance, others = [], close_slowly = 0, trunc = false;
const run = {
  write: () => handle.write(chunk, {at: 0}), flush: () => handle.flush(), truncate: () => handle.truncate(4096),
  size: () => handle.getSize(), read: () => handle.read(chunk, {at: 0}), post: () => postMessage('x'), random: () => crypto.getRandomValues(chunk),
};
const root = () => navigator.storage.getDirectory();
const tiny = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 5, 3, 1, 0, 1, 7, 5, 1, 1, 102, 0, 0, 10, 4, 1, 2, 0, 11]);
onmessage = async ({data: {f, module, close}}) => {
  if (close === 'save') return postMessage('saved');
  if (close && ops.length) {
    for (const end = performance.now() + close_slowly; performance.now() < end;) for (const op of ops) run[op]();
    return postMessage('closed');
  }
  if (close) {
    for (const end = performance.now() + close_slowly; performance.now() < end;);
    if (trunc) { handle.truncate(0); handle.flush(); }
    handle?.close(); others.forEach((h) => h.close()); return postMessage('closed');
  }
  ops = f.filter((x) => x in run); if (f.includes('always')) setInterval(() => { for (const op of ops) run[op](); }, 1);
  close_slowly = Number(f.find((x) => x.startsWith('slow'))?.slice(4) ?? 0); trunc = f.includes('trunc');
  if (f.includes('files3')) for (const n of ['a', 'b']) {
    const file = await (await root()).getFileHandle(n, {create: true});
    for (let k = 0; k < 100; k++) { try { others.push(await file.createSyncAccessHandle()); break; } catch { await new Promise((r) => setTimeout(r, 20)); } }
  }
  if (f.includes('opfs')) {
    const file = await (await navigator.storage.getDirectory()).getFileHandle('min', {create: true});
    for (let n = 0; n < 100 && !handle; n++) { try { handle = await file.createSyncAccessHandle(); } catch { await new Promise((r) => setTimeout(r, 20)); } }
    handle.write(new Uint8Array(4096)); handle.flush();
  }
  if (f.includes('wasm')) { ({instance} = await WebAssembly.instantiate(tiny)); instance.exports.f(); }
  if (f.includes('sent')) globalThis.kept = module;
  if (f.includes('timer')) setTimeout(() => postMessage('late'), 60_000);
  if (f.includes('often')) setInterval(() => {}, 5);
  postMessage('open');
};
