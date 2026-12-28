//! Odd corners of the geometry builtins.

use crate::common::*;

#[test]
fn BcovTopology__MeshRepairSaysWhyAHoleIsLeftOpen() {
    // The fin alone: nothing to repair, and its two open edges run into the
    // edge with three faces.
    let e = eval_src(
        "mesh_repair() polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1],[1,-1,-1]],\
         [[0,1,2],[0,3,1],[1,3,2],[2,3,0],[0,1,4]]);",
    );
    assert!(e.said(
        "mesh_repair: 1 hole(s) left open -- its rim runs into an edge with three or more faces, \
         or the faces cannot be wound one way"
    ));
}
