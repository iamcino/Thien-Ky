// `engine-worker.mjs` as a thread of Node, started by `disk.mjs`.
import {parentPort, workerData} from 'node:worker_threads';
globalThis.postMessage = (data) => parentPort.postMessage(data);
const origin = performance.timeOrigin + workerData.ahead_ms;
Object.defineProperty(performance, 'timeOrigin', {get: () => origin});
await import(workerData.url);
parentPort.on('message', (data) => globalThis.onmessage({data}));
