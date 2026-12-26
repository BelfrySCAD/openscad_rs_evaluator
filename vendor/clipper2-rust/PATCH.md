# clipper2-rust 1.3.0, patched

The crate from crates.io without its tests, examples and `main.rs`, with one change:
`do_split_op()` in `src/engine.rs` keeps a loop that lies inside the path it is cut from.
Such a loop is a hole whose crossings rounded to one point; it was discarded, so a union filled
it. BOSL2's `sparse_wall()` lost triangles that way.

It is AngusJohnson/Clipper2#1109, which the C++ evaluator applies in `cmake/patch_clipper2.cmake`.
