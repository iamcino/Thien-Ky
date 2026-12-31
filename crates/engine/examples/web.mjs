// Runs the checks of `web.rs` as WebAssembly without a clock and without threads,
// the way a browser would. Needs Node and nothing else:
//
//   rustup target add wasm32-unknown-unknown
//   cargo build --locked --release -p tk-engine --example web --target wasm32-unknown-unknown
//   node crates/engine/examples/web.mjs target/wasm32-unknown-unknown/release/examples/web.wasm
//
// Ends with 0 when all is well.
import { readFile } from "node:fs/promises";

const path = process.argv[2];
if (!path) {
  console.error("usage: node web.mjs web.wasm");
  process.exit(2);
}
const module = await WebAssembly.compile(await readFile(path));
const wanted = WebAssembly.Module.imports(module);
if (wanted.length > 0) {
  console.error("the engine must need nothing from outside, but asks for", wanted);
  process.exit(1);
}
const { exports } = await WebAssembly.instantiate(module, {});
if (typeof exports.main !== "function") {
  console.error("no main in", Object.keys(exports));
  process.exit(1);
}
const started = performance.now();
let failed;
try {
  failed = exports.main(0, 0);
} catch (error) {
  // A panic arrives here as "unreachable".
  console.error("the engine crashed:", error);
  process.exit(1);
}
const time = Math.round(performance.now() - started);
if (failed !== 0) {
  console.error(`check ${failed} of web.rs failed after ${time} ms`);
  process.exit(1);
}
console.log(`all checks passed in ${time} ms`);
