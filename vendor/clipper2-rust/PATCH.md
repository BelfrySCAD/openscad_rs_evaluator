# clipper2-rust 1.3.0, patched

The crate from crates.io without its tests, examples and `main.rs`, with two changes.

`do_split_op()` in `src/engine.rs` keeps a loop that lies inside the path it is cut from.
Such a loop is a hole whose crossings rounded to one point; it was discarded, so a union filled
it. BOSL2's `sparse_wall()` lost triangles that way.

It is AngusJohnson/Clipper2#1109, which the C++ evaluator applies in `cmake/patch_clipper2.cmake`.

`area()` in `src/core.rs` takes the differences of coordinates first, as the C++ does. The crate
subtracted products of whole coordinates, so a speck far from the origin could get an area of the
wrong sign. `inflate_paths_d()` asks for that sign to tell outlines from holes, and then shrank all
it was to grow: about 14 in 10,000 unions of near-degenerate outlines came out empty.
