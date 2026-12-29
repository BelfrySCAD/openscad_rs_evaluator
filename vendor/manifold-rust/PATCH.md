# manifold-rust 0.19.10, patched

The crate from crates.io without its tests, benches and examples, changed for speed, and for one crash
(the last entry). The results are the same to the bit. What was slow is a union of one very large mesh
with many small ones: whatever ran on one core there made the others wait.

- `boolean3_kernels.rs`: the kernels take `expand_p` and `forward` as const generics and get each edge's
  ends looked up once (`FaceEdge`), as the C++ templates do. `kernel12` computes each `shadow01` once: the
  kernels it calls need 18, of which 9 are different. A few edges against many faces also run in parallel.
- `strict.rs`: the check of every result (which C++ does not have) walks the fans in place of a sort. The
  clean-up in `edge_op.rs` uses the same walk to find the few vertices to repair. This took the place of
  code with Verus proofs, so those no longer hold here.
- `collider.rs`: the tree and its boxes are made in parallel, and a query first looks at the box of all.
- `csg_tree.rs`: a union does not copy its operands.
- `face_op.rs`, `face_op_triangulate.rs`, `halfedge.rs`, `impl_mesh.rs`, `sort.rs`,
  `boolean_flat_components.rs`: more loops run in parallel.
- `face_op.rs`: the areas are sorted with `total_cmp`. One can be NaN, where coordinates past 2^512 overflow,
  and the sort then panicked.
