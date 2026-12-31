# openscad_rs_evaluator

[![Branch coverage: 100%](https://img.shields.io/badge/branch_coverage-100%25-brightgreen)](https://github.com/BelfrySCAD/openscad_rs_evaluator/actions/workflows/ci.yml)

A Rust port of [`openscad_cpp_evaluator`](https://github.com/BelfrySCAD/openscad_cpp_evaluator) and
its parser, [`openscad_cpp_parser`](https://github.com/BelfrySCAD/openscad_cpp_parser). It runs
OpenSCAD scripts and makes 3D geometry, ready to export to STL, OBJ, OFF, 3MF and more, or to hand
to a renderer.

It is all Rust: no C or C++ is compiled. These crates replace the libraries of the original:

| Original | Here |
|---|---|
| Manifold 3.5.2 | `manifold-rust` (a port of 3.5.4), a patched copy in `vendor/` |
| Clipper2 | `clipper2-rust`, a patched copy in `vendor/` |
| FreeType, HarfBuzz | `skrifa`, `harfrust` |
| Boost.Polygon | `boostvoronoi` |
| stb_image, miniz | `image`, `miniz_oxide` |
| Bison, Flex | a parser written by hand |
| nanobind, Emscripten | `pyo3`, `wasm32-wasip1` |

## Layout

| Folder | What it is |
|---|---|
| `crates/openscad_rs_parser` | source text to a syntax tree, with its own small CLI |
| `crates/openscad_rs_evaluator` | syntax tree to geometry, import and export, and the examples |
| `crates/openscad_rs_evaluator_cli` | the command line tool and its debugger |
| `crates/openscad_rs_evaluator_py`, `python/` | the Python package |
| `crates/openscad_rs_evaluator_wasm`, `wasm/` | the WebAssembly module, its JavaScript API and a demo |

## Build and test

Needs only Rust; tested with 1.100.1.

```bash
cargo build --release
cargo test --workspace --exclude openscad_rs_evaluator_py --exclude openscad_rs_evaluator_wasm
cargo test -p openscad_rs_evaluator --test suite FormatNumber    # only the tests with this name
tools/coverage.py                                                # the branches no test takes
```

## CLI

```bash
target/release/openscad-rs-evaluator model.scad -o model.stl
```

The format comes from the extension of the output file, or from `--format`. `--debug` starts a
debugger like gdb (`break`, `run`, `continue`, `step`, `next`, `finish`, `print`, `backtrace`,
`set`, `list`, `quit`, `help`). `--help` lists the rest.

## Python

```bash
uv pip install .
python tests/test_python_bindings.py    # needs pytest
```

```python
from openscad_rs_evaluator import Evaluator, export_model
ev = Evaluator(echo_fn=print)
bodies, id_to_node = ev.evaluate("model.scad")
export_model("model.3mf", ev.geometry)
```

## WebAssembly

See [wasm/README.md](wasm/README.md).
