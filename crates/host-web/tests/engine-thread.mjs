// `engine-worker.mjs` as a thread of Node, started by `disk.mjs`.
import {parentPort, workerData} from 'node:worker_threads';
globalThis.postMessage = (data) => parentPort.postMessage(data);
await import(workerData);
parentPort.on('message', (data) => globalThis.onmessage({data}));
