//! Odd corners of the mesh checks and repairs.

use crate::common::*;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::export::check_export_bodies;
use openscad_rs_evaluator::mesh_check::*;

fn mesh64(verts: &[f64], tris: &[u64]) -> MeshGL64 {
    MeshGL64 { num_prop: 3, vert_properties: verts.to_vec(), tri_verts: tris.to_vec(), ..Default::default() }
}

#[test]
fn BcovMeshCheck__AFaceNamingAVertexThatDoesNotExistIsReported() {
    // A whole tetrahedron and one face too many, naming the first vertex past the
    // end or one far past it.
    let points = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.];
    let tetra = mesh64(&points, &[0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2]);
    for missing in [4, 1000000, (1 << 32) + 1] {
        for corner in 0..3 {
            let mut mesh = tetra.clone();
            mesh.tri_verts.extend((0..3).map(|i| if i == corner { missing } else { i }));
            let d = check_mesh(&mesh);
            assert_eq!(d.summary(), "1 face naming a missing vertex", "{missing} {corner}");
            assert!(!d.manifold());
            // Repair drops it; strip has no business with it and leaves it be.
            let (fixed, repaired) = repair_mesh(&mesh, DEFAULT_WELD_TOLERANCE);
            assert_eq!(fixed.tri_verts, tetra.tri_verts);
            assert_eq!(repaired.summary(), "1 degenerate face dropped");
            let (left, stripped) = strip_slivers(&mesh);
            assert_eq!(left.tri_verts.len(), 15);
            assert_eq!(stripped.passes, 0);
        }
    }
}

#[test]
fn BcovMeshCheck__CopiesOfAVertexThatManifoldNamesAreOneVertex() {
    // A cube with normals has three copies of each corner, one for each face there.
    let cube = Manifold::cube(Vec3::new(1.0, 1.0, 1.0), false).calculate_normals(0, 60.0);
    let mut mesh = cube.get_mesh_gl64(-1);
    assert_eq!(mesh.num_vert(), 24);
    assert_eq!(check_mesh(&mesh).summary(), "");
    assert_eq!(check_mesh(&cube.get_mesh_gl(-1)).summary(), "");
    assert!(check_export_bodies(&[ColoredBody { body: Some(cube.into()), ..Default::default() }]).is_empty());
    // A hole is still a hole, and a copy of nothing is a missing vertex.
    let mut open = mesh.clone();
    open.tri_verts.truncate(open.tri_verts.len() - 3);
    assert_eq!(check_mesh(&open).summary(), "3 boundary edges");
    let corner = mesh.merge_from_vert[0];
    let faces = mesh.tri_verts.iter().filter(|v| **v == corner).count();
    for nowhere in [24, 1 << 40] {
        let mut lost = mesh.clone();
        lost.merge_to_vert[0] = nowhere;
        assert_eq!(check_mesh(&lost).missing_vertex_faces, faces);
    }
    // One that names no vertex is no copy, nor is one whose other half is missing.
    mesh.merge_from_vert.push(24);
    mesh.merge_to_vert.push(0);
    mesh.merge_from_vert.push(mesh.merge_to_vert[0]);
    assert_eq!(check_mesh(&mesh).summary(), "");
    mesh.tri_verts[0] = 24;
    assert_eq!(check_mesh(&mesh).missing_vertex_faces, 1);
}

#[test]
fn BcovMeshCheck__AMeshWithNoRoomForAPositionHasNoVertices() {
    // Fewer than three values a vertex cannot be read as positions two or one apart.
    let mut mesh = mesh64(&[0., 0., 0., 1.], &[0, 1, 3]);
    mesh.num_prop = 1;
    assert_eq!(check_mesh(&mesh).summary(), "1 face naming a missing vertex");
}
