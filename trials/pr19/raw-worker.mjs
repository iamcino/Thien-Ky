// A Worker and nothing else of ours. `opfs`: holds one file open.
let handle = null;
onmessage = async ({data}) => {
  if (data === 'opfs') {
    const file = await (await navigator.storage.getDirectory()).getFileHandle('raw', {create: true});
    for (let n = 0; n < 100 && !handle; n++) { try { handle = await file.createSyncAccessHandle(); } catch { await new Promise((r) => setTimeout(r, 20)); } }
    handle.write(new Uint8Array(4096)); handle.flush();
  }
  if (data === 'save' || data === 'close') { handle?.write(new Uint8Array(4096)); handle?.flush(); }
  if (data === 'close') handle?.close();
  postMessage(data);
};
