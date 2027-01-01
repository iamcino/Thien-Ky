// Lets the Workers of the trial run under Node: Web Worker names, and files of
// a folder in place of OPFS. Not a browser.
import fs from 'node:fs';
import {parentPort, workerData, Worker as Thread} from 'node:worker_threads';
import {join} from 'node:path';
const folder = workerData.folder;
globalThis.postMessage = (m) => parentPort.postMessage(m);
globalThis.Worker = class {
  constructor(url) { this.t = new Thread(new URL(import.meta.url), {workerData: {folder, script: String(url)}}); this.t.on('message', (data) => this.onmessage?.({data})); this.t.on('error', (e) => this.onmessage?.({data: {type: 'note', text: String(e)}})); }
  postMessage(m) { this.t.postMessage(m); }
  terminate() { this.t.removeAllListeners('message'); this.t.terminate(); }
};
Object.defineProperty(globalThis.navigator, 'storage', {value: {getDirectory: async () => ({getDirectoryHandle: async () => ({getFileHandle: async (name) => ({createSyncAccessHandle: async () => {
  const fd = fs.openSync(join(folder, name), fs.constants.O_RDWR | fs.constants.O_CREAT);
  return {getSize: () => fs.fstatSync(fd).size, truncate: (n) => fs.ftruncateSync(fd, n), flush: () => fs.fsyncSync(fd),
    read: (b, {at}) => fs.readSync(fd, b, 0, b.length, at), write: (b, {at}) => fs.writeSync(fd, b, 0, b.length, at), close: () => fs.closeSync(fd)};
}})})})}});
globalThis.onmessage = null;
await import(workerData.script);
parentPort.on('message', (data) => globalThis.onmessage({data}));
