# CLAUDE.md

A Rust port of `openscad_cpp_evaluator` 1.78.0 (commit `03a162e`) and `openscad_cpp_parser`
(commit `207b98e`). `README.md` has the layout and the commands.

## Rules

- The C++ version is the reference. Its `CLAUDE.md` explains why each behaviour is as it is; this
  file does not repeat it. When the two differ, the Rust one is wrong, except where listed below.
- The version number is the C++ one it matches, as scripts read it from `$_BELFRYSCAD`: `Cargo.toml`,
  `pyproject.toml`, `Cargo.lock` and the first line of this file.
- Every C++ test has a Rust test of the same name: `TEST(Suite, Name)` is `Suite__Name` in the file
  of the same name in `tests/suite/`, or in `src/` if it needs private parts. Never loosen one to make it
  pass.
- Tests that are only in Rust are `Corners__*`, `Cli__*`, `OddFonts__*` and the ones inside `src/`. What
  they expect is what the C++ program says. `ODD_FONTS_KEEP=DIR` keeps the made-up fonts, to run C++ on
  them with `OPENSCAD_FONT_PATH=DIR`.
- Every branch has a test: `tools/coverage.py` lists the outcomes that none takes, and the aim is 100%.
  A check that nothing can trip is marked with `always()`, `never()` or `always_some()` (`always.rs` of
  the parser), its reason beside it. A mark is a claim: a debug build panics where it is false, so the
  tests check it. A dead check that guards nothing goes, and what is merely hard to reach gets a test.
- No C or C++ dependency.

- **Do not read OpenSCAD's source.** It is GPL and this is MIT. Work from what the program does, its
  documentation and the references of the file formats; the C++ `CLAUDE.md` says more.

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

- Speed: compare instructions retired (`/usr/bin/time -l`), and the STL must stay the same. What runs
  most is `quick_step` in `vm.rs`; a call must not allocate (`TrailView` is a counted level, not an `Rc`).
  A large union is as slow as its parts that run on one core: `MANIFOLD_TIMING=1` prints its steps.

## Known differences from C++

- `clipper2-rust` stays at 1.3.0. 2.x finds crossings in another way and leaves spikes in 2D unions.
  It is a patched copy, `vendor/clipper2-rust`: 1.3.0 can fill a small hole of a union, or lose all
  of it (its `PATCH.md`).
- C++ on arm64 fuses multiply-adds and Rust does not, so last digits differ, and a 2D union of
  near-degenerate outlines can cover a little more or less. To compare, build the C++ with
  `-ffp-contract=off`.
- `manifold-rust` (`vendor/`, patched for speed: its `PATCH.md`) ports Manifold 3.5.4: `minkowski()`, `offset3d()` and `simplify()` can give other
  triangles.
- `text()`: a few fonts kern or hint a little differently (`harfrust`, `skrifa`).
- `mesh_repair()`: where holes share a corner, C++ takes either way round (`multimap::find`) and Rust
  the first. The holes can be filled in another way.
- `roof()` of an outline that crosses itself or has points a hair apart can come out in another way.
- `surface()` of a JPEG: heights differ by up to 1.7 of 100, as the decoder is another one.
- `text()` does not read a font file that is a bare CFF table or a Bitstream PFR. C++ does.
- `surface()` refuses a PNG with a wrong checksum. C++ reads it.
- `surface()` of a BMP of no width or height warns. C++ draws nothing and does not say so.
- A string is always valid UTF-8: a byte of a source that is not becomes U+FFFD when it is read. So `ord()`
  gives 65533 where C++ warns.
- These C++ tests have no Rust test, as what they test cannot be here:
  - A list, object or function is never null: `BcovApi__AProductOfNullListsSaysWhatWasMultiplied`,
    `BcovApi__NullFunctionValuesAreNoFunctions`, `BcovApi__NullListsAndObjectsReadAsEmpty`,
    `BcovApi__ANullListIsNoColor`, `BcovCache__ANullListOrObjectIsKeyedAsAnEmptyOne`, `BcovFunctions__ANullListObjectOrFunctionIsNotOne`,
    `BcovValues__ANullPointerIsNeverFollowed`, `OscEqual__ANullListOrObjectEqualsNothing`.
  - Strings are valid UTF-8: `BcovFunctions__OrdOfACharacterCutShortIsUndef`,
    `BuiltinArgDiagnostics__OrdRejectsInvalidUtf8`.
  - An object is not shared between threads: `BcovValues__ThreadsThatIndexOneObjectAtOnceFindTheSameMembers`.
  - Numbers do not follow the C locale: `BcovExport__AFileReadsTheSameWhateverTheLocale`.
  - A debugger's frame has a declaration: `BcovRepl__AFrameWithNoDeclarationHasNoCallerToReturnTo`.
  - No such resolver, no such pool: `BcovApi__TheChildrenResolverDrawsWhatWasForwarded`,
    `ViewBlockPool__RecyclesOnlyItsOwnSizeUpToTheCap`.
  - No `cssColor()`, which falls back to white: `BcovColors__ExportColorsFallBackToWhite`.
