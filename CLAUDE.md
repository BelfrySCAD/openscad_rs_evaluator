# CLAUDE.md

A Rust port of `openscad_cpp_evaluator` 1.75.0 (commit `709755b`) and `openscad_cpp_parser`
(commit `bbe657a`). `README.md` has the layout and the commands.

## Rules

- The C++ version is the reference. Its `CLAUDE.md` explains why each behaviour is as it is; this
  file does not repeat it. When the two differ, the Rust one is wrong, except where listed below.
- Every C++ test has a Rust test of the same name: `TEST(Suite, Name)` is `Suite__Name` in the file
  of the same name in `tests/suite/`. Never loosen one to make it pass.
- No C or C++ dependency.

## How a script runs

1. `openscad_rs_parser`: text to `NodeRef`s (`Arc`, shared by every program that includes a file).
   Scopes are in a `ScopeTable` beside the tree, since one file can have several.
2. `eval_use.rs`: finds what `use` brings in, and makes the scopes.
3. Resolve: `compiler.rs` turns functions, module bodies and statements into bytecode
   (`bytecode.rs`), and `vm.rs` runs it. The result is a tree of `CsgNode`s without geometry.
4. Generate: `csg_generate.rs` walks that tree and calls `builtins/` to make the bodies, through
   `manifold_cache.rs` when there is a cache.
5. `export/`, `export_csg.rs`: files.

`host.rs` is the evaluator as plain data (`Data`). The Python and WebAssembly crates only convert
`Data`; put anything both need there.

## Things to know

- `Value` uses `Rc`, so an evaluator stays on its thread. `ColoredBody` is `Send`. `host::Geometry`
  carries a tree of `Rc`s to other threads: read its SAFETY comment before you keep a `Value` or a
  node in a thread-local.
- Recursion of a script never uses the native stack much, but some walks recurse to a fixed limit
  that assumes an 8 MB stack. `.cargo/config.toml` gives test threads that.
- A hook or a callback cannot throw. It answers `stop`, or the checkpoint hook returns an error.

## Kept on purpose

- `children([0,1]); children([0,2]);` in one module draws the first list twice: the compiled list is
  found by its first node and its length only. The C++ version does the same
  (`lookupOrCompileChildrenListChunk`). Fix both together.
- A function captured by `let` in a module can miss itself in its own body, as in C++.

## Known differences from C++

- `clipper2-rust` stays at 1.3.0. 2.x finds crossings in another way and leaves spikes in 2D unions.
- C++ on arm64 fuses multiply-adds and Rust does not, so last digits differ. To compare, build the
  C++ with `-ffp-contract=off`.
- `manifold-rust` ports Manifold 3.5.4: `minkowski()`, `offset3d()` and `simplify()` can give other
  triangles.
- `text()`: a few fonts kern or hint a little differently (`harfrust`, `skrifa`).
- `surface()` of a JPEG: heights differ by up to 1.7 of 100, as the decoder is another one.
- `ViewBlockPool__RecyclesOnlyItsOwnSizeUpToTheCap` has no Rust test: there is no such pool.
