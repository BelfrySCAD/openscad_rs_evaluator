# manifold-rust 0.19.10, patched

The crate from crates.io without its tests, benches and examples, with one change, for speed:
the kernels in `src/boolean3_kernels.rs` take `expand_p` and `forward` as const generics and get each
edge's ends looked up once (`FaceEdge`), as the C++ templates do. The results are the same to the bit.
`shadow01` was a quarter of the time of a large union.
