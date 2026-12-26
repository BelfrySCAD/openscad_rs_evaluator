# WebAssembly build

The evaluator for browsers and Node.

## Build

```sh
rustup target add wasm32-wasip1
wasm/build.sh
```

This writes `build-wasm/wasm/openscad_evaluator.js` and `.wasm` (about 11 MB), and builds the CLI:

```sh
node wasm/run_cli.mjs model.scad -o model.stl
```

## Using it

```js
const M = await OpenSCADEvaluator();            // the .js is a factory
M.FS.writeFile('/main.scad', 'cube(10);');      // files live in M.FS, in memory
const ev = new M.Evaluator({ echoFn: console.log });
const [bodies, idToNode] = ev.evaluate('/main.scad', { $preview: true });
const warnings = M.exportModel('/out.3mf', ev.geometry);
const bytes = M.FS.readFile('/out.3mf');
```

The API is the Python package's (`python/openscad_rs_evaluator`), function for function. Names of
functions, classes and options are camelCase; every data shape (bodies, AST, coverage, profile,
id_to_node) keeps Python's keys, so the Python docstrings describe it. Body arrays are flat typed
arrays (`vert_properties` with `num_prop` per vertex).

`M.FS` has `writeFile`, `readFile`, `mkdir`, `readdir`, `unlink` and `analyzePath`, which work as
Emscripten's do.

Libraries: write them under `/home/web_user/.local/share/OpenSCAD/libraries/`, and
`include <BOSL2/std.scad>` finds them.

## Differences from the native build

- **No threads.** A `CancelSignal.request()` only works from inside a callback (echoFn, a debug
  hook). To stop a render from outside, run it in a Worker and terminate the Worker.
- **Debugger hooks are synchronous.** To pause, a hook blocks until the host answers:
  `Atomics.wait` in a Worker, with the page cross-origin isolated.
- **4 GB of memory at most** (wasm32).
- **Handles need freeing**: `Evaluator.dispose()` frees the last geometry; each `evaluate()` frees
  the one before. Caches and signals have `delete()`.

## Demo

`wasm/demo/`: an editor, a Three.js viewport, the console, Preview/Render (F5/F6), export to every
format, and "Add library folder..." for BOSL2 and friends. Serve the repository root:

```sh
python3 -m http.server 8000   # then http://localhost:8000/wasm/demo/
```

## Tests

```sh
node --test wasm/test_api.mjs   # tests/test_python_bindings.py, ported
```
