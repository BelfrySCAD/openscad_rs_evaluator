// Runs the CLI that wasm/build.sh makes: node wasm/run_cli.mjs model.scad -o model.stl
import { readFile } from 'node:fs/promises';
import { WASI } from 'node:wasi';

const cli = new URL('../target/wasm32-wasip1/release/openscad-rs-evaluator.wasm', import.meta.url);
const wasi = new WASI({
  version: 'preview1',
  args: ['openscad-rs-evaluator', ...process.argv.slice(2)],
  env: { ...process.env, PWD: process.cwd() },
  preopens: { '/': '/', '.': '.' },
});
const { instance } = await WebAssembly.instantiate(await readFile(cli), wasi.getImportObject());
process.exitCode = wasi.start(instance);
