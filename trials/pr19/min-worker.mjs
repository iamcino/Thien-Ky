let handle, instance;
const tiny = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 5, 3, 1, 0, 1, 7, 5, 1, 1, 102, 0, 0, 10, 4, 1, 2, 0, 11]);
onmessage = async ({data: {f, module, close}}) => {
  if (close) { handle?.close(); return postMessage('closed'); }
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
