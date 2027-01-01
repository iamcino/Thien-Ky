// A Worker with the engine: a second instance of the same program, of which it
// only calls `think`. `engines.mjs` starts and ends it. It posts
// `ready`, one message for each search, and `null` if it cannot go on.
let engine = null, starting;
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

async function think({ask, asked}) {
  engine ??= (await starting).exports;
  const bytes = new TextEncoder().encode(ask), at = engine.room(bytes.length);
  memory(at, bytes.length).set(bytes);
  // Starting this Worker took time, and the player's clock did not wait.
  engine.think(performance.timeOrigin + performance.now() - asked);
}

globalThis.onmessage = ({data}) => {
  if (data.type === 'open') { starting = WebAssembly.instantiate(data.module, imports); starting.then(() => postMessage('ready'), () => postMessage(null)); }
  else think(data).catch((e) => { console.warn('tk-engine:', e); postMessage(null); });
};
