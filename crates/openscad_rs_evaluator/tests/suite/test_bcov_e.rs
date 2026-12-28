//! Odd corners of the mesh checks and repairs.

use crate::common::*;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::export::{check_export_bodies, write_pdf, ExportPdfOptions};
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

#[test]
fn BcovMeshRepair__AHoleOfAnySizeIsClosed() {
    // A cone without its base, whose rim has more than 100,000 edges.
    let rim = 100002;
    let (mut points, mut faces) = (vec![], vec![]);
    for i in 0..rim {
        let a = std::f64::consts::TAU * i as f64 / rim as f64;
        points.extend([1000.0 * a.cos(), 1000.0 * a.sin(), 0.0]);
        faces.extend([i, (i + 1) % rim, rim]);
    }
    points.extend([0.0, 0.0, 1000.0]);
    let cone = mesh64(&points, &faces);
    assert_eq!(check_mesh(&cone).summary(), "100002 boundary edges");
    let (closed, report) = repair_mesh(&cone, DEFAULT_WELD_TOLERANCE);
    assert_eq!(check_mesh(&closed).summary(), "");
    assert_eq!(report.summary(), "1 hole filled (100000 triangles)");
}

#[test]
fn BcovMeshRepair__AHoleWithNoRimOfItsOwnIsReportedOpen() {
    // A whole tetrahedron with a fin on its edge from 1 to 2: that edge has three
    // faces, so the fin's other two edges are open and lead back to nothing.
    let mut faces = vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2, 1, 2, 4];
    let points = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 1., 1., 1.];
    let (fixed, report) = repair_mesh(&mesh64(&points, &faces), DEFAULT_WELD_TOLERANCE);
    assert_eq!(fixed.tri_verts, faces);
    assert_eq!(report.summary(), "1 hole left open");
    assert!(!report.did_anything());
    // Without the face 0 3 2 there is a hole to fill as well.
    faces.drain(9..12);
    let (fixed, report) = repair_mesh(&mesh64(&points, &faces), DEFAULT_WELD_TOLERANCE);
    assert_eq!(check_mesh(&fixed).summary(), "2 boundary edges, 1 non-manifold edge");
    assert_eq!(report.summary(), "1 hole filled (1 triangles), 1 hole left open");
}

#[test]
fn BcovExport2d__AGridSizeThatIsNoSizeMeansTwoMillimetres() {
    let grid = |size: f64| {
        let opts = ExportPdfOptions { show_grid: true, grid_size: size, add_meta_data: false, ..Default::default() };
        let path = temp_path("bcov_grid.pdf");
        write_pdf(&path, &eval_src("square(10);").bodies, &opts).unwrap();
        std::fs::read(&path).unwrap()
    };
    let two = grid(2.0);
    assert_ne!(grid(5.0), two);
    for size in [0.0, 0.5, -3.0, f64::NAN] {
        assert_eq!(grid(size), two, "{size}");
    }
}
