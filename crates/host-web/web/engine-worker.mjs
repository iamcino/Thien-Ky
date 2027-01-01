// A Worker with the engine: a second instance of the same program, of which it
// only calls `think`. `engines.mjs` starts and ends it, and asks nothing before
// it has posted `ready`. Then it posts one message for each search, and `null`
// if it cannot go on.
let engine;
const memory = (at, len) => new Uint8Array(engine.memory.buffer, at, len);
const text = (at, len) => new TextDecoder().decode(memory(at, len));
const never = () => { throw Error('only the Host does this'); };
const host = {
  now_ms: () => performance.now(),
  found: (at, len) => postMessage(text(at, len)),
  complain: (at, len) => console.warn('tk-engine:', text(at, len)),
};
const imports = {
  host: new Proxy(host, {get: (known, name) => known[name] ?? never}),
  files: new Proxy({}, {get: () => never}),
};

async function open({module}) {
  engine = (await WebAssembly.instantiate(module, imports)).exports;
  postMessage('ready');
}

async function think({ask, late_ms}) {
  const bytes = new TextEncoder().encode(ask), at = engine.room(bytes.length);
  memory(at, bytes.length).set(bytes);
  engine.think(late_ms);
}

// The program did not survive the way here.
globalThis.onmessageerror = () => postMessage(null);
globalThis.onmessage = ({data}) => {
  (data.type === 'open' ? open : think)(data).catch((e) => { console.warn('tk-engine:', e); postMessage(null); });
};
