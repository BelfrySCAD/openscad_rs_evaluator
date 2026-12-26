# Rust port design

**Goal:** an exact, complete Rust translation of `openscad_cpp_evaluator` 1.75.0 (709755b) and the
`openscad_cpp_parser` it pins (bbe657a), with every equivalent test (1913 evaluator, 707 parser,
72 Python, plus the wasm API test) ported and passing.

**Non-goals:** new features, API redesign, publishing. No test may be skipped, loosened or deleted
to make the suite pass; an unavoidable difference is reported to the owner.

**Approaches considered**
1. Rust code over the same C/C++ libraries: closest geometry, still needs a C++ compiler.
2. **All Rust (chosen by the owner):** no C++; Manifold comes from `manifold-rust` (a port of 3.5.4,
   where the original uses a patched 3.5.2), so geometry can differ in detail.
3. Option 1 first, then 2: most work.

**Library map:** Manifold -> manifold-rust; Clipper2 -> clipper2-rust; HarfBuzz -> harfrust;
FreeType -> skrifa/ttf-parser; Boost.Polygon Voronoi -> boostvoronoi; libtess2 -> tess2-rust;
Shewchuk predicates -> robust; stb_image -> image; nlohmann_json -> serde_json;
linenoise -> rustyline; nanobind -> pyo3; Emscripten -> wasm-bindgen.

**Layout:** a Cargo workspace: `crates/openscad_rs_parser`, `crates/openscad_rs_evaluator`
(library and CLI), then the Python and wasm crates. Source and test files keep the C++ file names
so the two repos can be compared side by side.

**Checking:** ported tests, plus running the C++ and Rust CLIs on the same scripts and comparing.
