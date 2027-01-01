// Trial. Thinks for the Host in its own Worker, with its own instance.
let engine, opening, id;
const memory = (at, len) => new Uint8Array(engine.memory.buffer, at, len);
const text = (at, len) => new TextDecoder().decode(memory(at, len));
const never = () => { throw Error('not in the engine'); };
const imports = {
  host: {
    now_ms: () => performance.now(), date_ms: () => Date.now(),
    random: (at, len) => crypto.getRandomValues(memory(at, len)),
    complain: (at, len) => postMessage({type: 'note', text: 'engine: ' + text(at, len)}),
    found: (at, len) => postMessage({type: 'found', id, found: text(at, len)}),
    answer: never, search: never, cancel: never,
  },
  files: Object.fromEntries(['exists', 'create', 'remove', 'read', 'write', 'truncate', 'flush', 'size'].map((n) => [n, never])),
};
onmessage = async ({data}) => {
  if (data.type === 'open') { opening = WebAssembly.instantiate(data.module, imports).then((i) => { engine = i.exports; }); return; }
  await opening;
  id = data.id;
  const bytes = new TextEncoder().encode(data.ask), at = engine.room(bytes.length);
  memory(at, bytes.length).set(bytes);
  engine.think(at, bytes.length);
};
