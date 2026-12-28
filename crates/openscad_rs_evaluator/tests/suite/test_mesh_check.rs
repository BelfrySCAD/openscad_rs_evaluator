//! The four manifoldness conditions fail independently, so each fixture here breaks exactly one and
//! asserts the others stay clean.

use crate::common::*;
use openscad_rs_evaluator::mesh_check::*;

fn build(verts: &[f32], tris: &[u32]) -> MeshGL {
    MeshGL { num_prop: 3, vert_properties: verts.to_vec(), tri_verts: tris.to_vec(), ..Default::default() }
}

// A closed tetrahedron, wound consistently outward.
fn tetra() -> MeshGL {
    build(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], &[0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2])
}

#[test]
fn MeshCheck__ACleanTetrahedronPassesEveryCondition() {
    let d = check_mesh(&tetra());
    assert!(d.ok());
    assert!(d.watertight());
    assert!(d.manifold());
    assert!(d.orientable());
    assert_eq!(d.summary(), "");
}

#[test]
fn MeshCheck__AMissingFaceIsThreeBoundaryEdges() {
    let mut m = tetra();
    m.tri_verts.truncate(9); // drop the last face
    let d = check_mesh(&m);
    assert_eq!(d.boundary_edges, 3);
    assert!(!d.watertight());
    // Only this condition: the remaining faces are still wound together and
    // no vertex pinches.
    assert_eq!(d.non_manifold_edges, 0);
    assert_eq!(d.inconsistent_edges, 0);
    assert_eq!(d.pinched_vertices, 0);
}

#[test]
fn MeshCheck__AThirdFaceOnAnEdgeIsNonManifoldButStillWatertightByEdgeCount() {
    let mut m = tetra();
    // A flap hanging off edge 0-1, sharing it with the two faces already
    // there. Watertight is about holes; this is the opposite problem.
    m.vert_properties.extend([1.0, 1.0, 1.0]);
    m.tri_verts.extend([0, 1, 4]);
    let d = check_mesh(&m);
    assert_eq!(d.non_manifold_edges, 1);
    assert!(!d.manifold());
}

#[test]
fn MeshCheck__TwoTetrahedraSharingOneVertexPinchThere() {
    // Every edge still has exactly two faces, which is why the edge test
    // alone cannot see this and the vertex link has to be walked.
    let mut m = tetra();
    let base = 4;
    m.vert_properties.extend([0.0, 0.0, -1.0, 1.0, 0.0, -1.0, 0.0, 1.0, -1.0]);
    // Second tetrahedron, meeting the first only at vertex 0.
    m.tri_verts.extend([0, base + 1, base, 0, base, base + 2, 0, base + 2, base + 1, base, base + 1, base + 2]);
    let d = check_mesh(&m);
    assert_eq!(d.pinched_vertices, 1);
    assert_eq!(d.boundary_edges, 0);
    assert_eq!(d.non_manifold_edges, 0);
    assert!(!d.manifold());
}

#[test]
fn MeshCheck__ThreeTetrahedraOnOneVertexAreStillOnePinchedVertex() {
    // The link at vertex 0 falls into THREE pieces, not two. The count is of
    // pinched VERTICES, so this is still 1 -- worth pinning because the walk
    // only has to notice that the link is not one piece, and an
    // implementation that counts pieces instead would say 2 here and agree
    // with the two-tetrahedron case by luck.
    let mut m = tetra();
    for k in 0..2 {
        let base = m.vert_properties.len() as u32 / 3;
        let z = -1.0 - k as f32 * 2.0;
        m.vert_properties.extend([0.0, 0.0, z, 1.0, 0.0, z, 0.0, 1.0, z]);
        m.tri_verts.extend([0, base + 1, base, 0, base, base + 2, 0, base + 2, base + 1, base, base + 1, base + 2]);
    }
    let d = check_mesh(&m);
    assert_eq!(d.pinched_vertices, 1);
}

#[test]
fn MeshCheck__AReversedFaceIsCaughtAsInconsistentWinding() {
    let mut m = tetra();
    m.tri_verts.swap(1, 2); // flip one face
    let d = check_mesh(&m);
    assert_eq!(d.inconsistent_edges, 3);
    assert!(!d.orientable());
    // Reversing a face does not open a hole -- the edges are still used
    // twice each, just the wrong way round.
    assert_eq!(d.boundary_edges, 0);
    assert_eq!(d.non_manifold_edges, 0);
}

#[test]
fn MeshCheck__DegenerateAndDuplicateFacesAreReportedSeparately() {
    let mut m = tetra();
    m.tri_verts.extend([0, 1, 1]); // repeated index
    m.tri_verts.extend([0, 2, 1]); // same as face 0
    let d = check_mesh(&m);
    assert_eq!(d.degenerate_faces, 1);
    assert_eq!(d.duplicate_faces, 1);
}

// duplicate_faces counts repeats, not distinct faces that happen to repeat: a face present three
// times is two duplicates.
#[test]
fn MeshCheck__AFacePresentThreeTimesIsTwoDuplicates() {
    let mut m = tetra();
    m.tri_verts.extend([0, 2, 1]); // same as face 0
    m.tri_verts.extend([2, 1, 0]); // same again, rotated
    let d = check_mesh(&m);
    assert_eq!(d.duplicate_faces, 2);
}

// A sliver is still a face. Dropping zero-area triangles before building
// the edge map leaves their edges with one face each, which reads as a hole
// that is not there -- a level-4 Menger sponge is manifold with every face
// present and reported 722 boundary edges without them.
#[test]
fn MeshCheck__AZeroAreaFaceIsReportedWithoutInventingHoles() {
    // A closed cube whose top face is fanned through Q, a point sitting
    // exactly on the diagonal 4-6. That makes face {4,8,6} zero-area while
    // every edge it owns is still shared with a real neighbour -- which is
    // the shape CSG actually produces. Drop the sliver and edges 4-8, 8-6
    // and 4-6 each lose a face, so three holes appear that were never there.
    let m = cube_with_sliver();
    let d = check_mesh(&m);
    assert_eq!(d.degenerate_faces, 1);
    assert_eq!(d.boundary_edges, 0);
    assert!(d.watertight());
}

// A face naming the same vertex twice is different: its self-edge cannot be
// matched by anything, so it does have to leave the topology.
#[test]
fn MeshCheck__AFaceWithARepeatedVertexIsExcludedFromTheTopology() {
    let mut m = tetra();
    m.tri_verts.extend([0, 1, 1]);
    let d = check_mesh(&m);
    assert_eq!(d.degenerate_faces, 1);
    assert_eq!(d.boundary_edges, 0);
    assert!(d.watertight());
}

#[test]
fn MeshCheck__CoincidentButDistinctVerticesAreReported() {
    let mut m = tetra();
    m.vert_properties.extend([0.0, 0.0, 0.0]); // copy of vertex 0
    let d = check_mesh(&m);
    assert_eq!(d.unwelded_vertices, 1);
}

#[test]
fn MeshCheck__TheSummaryNamesWhatIsWrong() {
    let mut m = tetra();
    m.tri_verts.truncate(9);
    let s = check_mesh(&m).summary();
    assert!(s.contains("3 boundary edges"));
}

// -- repair ---------------------------------------------------------------

#[test]
fn MeshRepair__FillsAMissingFace() {
    let mut m = tetra();
    m.tri_verts.truncate(9);
    assert_eq!(check_mesh(&m).boundary_edges, 3);

    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.filled_holes, 1);
    let d = check_mesh(&fixed);
    assert_eq!(d.boundary_edges, 0);
    assert!(d.ok());
}

#[test]
fn MeshRepair__WeldsSplitVerticesThatWereFakingAHole() {
    // The usual reason a mesh "looks closed but isn't": the two halves use
    // different indices for the same corner, so the shared edges are really
    // pairs of boundary edges.
    let mut m = tetra();
    let dup = 4;
    m.vert_properties.extend([0.0, 0.0, 0.0]); // == vertex 0
    for i in 0..m.tri_verts.len() {
        if m.tri_verts[i] == 0 && i >= 6 {
            // later faces only
            m.tri_verts[i] = dup;
        }
    }
    assert!(check_mesh(&m).boundary_edges > 0);

    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.welded_vertices, 1);
    assert_eq!(check_mesh(&fixed).boundary_edges, 0);
}

// Faces that fill a hole count towards the volume of the piece they close, not of the first one.
#[test]
fn MeshRepair__FillsAHoleInALaterPiece() {
    let mut m = tetra();
    m.vert_properties.extend([5.0, 0.0, 0.0, 6.0, 0.0, 0.0, 5.0, 1.0, 0.0, 5.0, 0.0, 1.0]);
    m.tri_verts.extend([4, 6, 5, 4, 5, 7, 5, 6, 7]); // no [4, 7, 6]
    let (out, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.filled_holes, 1);
    assert_eq!(r.reversed_faces, 0);
    assert!(check_mesh(&out).ok(), "{}", check_mesh(&out).summary());
    assert!((signed_volume(&out) - 1.0 / 3.0).abs() < 1e-6);
}

#[test]
fn MeshRepair__RewindsAReversedFace() {
    let mut m = tetra();
    m.tri_verts.swap(1, 2);
    assert_eq!(check_mesh(&m).inconsistent_edges, 3);

    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.reversed_faces, 1);
    assert!(check_mesh(&fixed).orientable());
}

// Consistency and outwardness are different properties, and the fix for
// one can break the other: flood-filling the winding from a seed face that
// was itself reversed turns the whole component inside out, consistently.
// That is what this caught the first time round.
#[test]
fn MeshRepair__LeavesTheMeshFacingOutwardNotMerelyConsistent() {
    let mut m = tetra();
    m.tri_verts.swap(1, 2); // reverse face 0, the seed
    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);

    assert!(check_mesh(&fixed).orientable());
    // Positive signed volume == normals point out.
    let vol = signed_volume(&fixed);
    assert!(vol > 0.0);
    // And it should say it moved one face, not the three it turned over on
    // the way to that answer.
    assert_eq!(r.reversed_faces, 1);
}

#[test]
fn MeshRepair__DropsDegenerateAndDuplicateFaces() {
    let mut m = tetra();
    m.tri_verts.extend([0, 1, 1]);
    m.tri_verts.extend([0, 2, 1]);
    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.dropped_degenerate, 1);
    assert_eq!(r.dropped_duplicate, 1);
    assert!(check_mesh(&fixed).ok());
}

#[test]
fn MeshRepair__LeavesAGoodMeshAlone() {
    let (fixed, r) = repair_mesh(&tetra(), DEFAULT_WELD_TOLERANCE);
    assert!(!r.did_anything());
    assert_eq!(fixed.tri_verts, tetra().tri_verts);
    assert!(check_mesh(&fixed).ok());
}

#[test]
fn MeshRepair__ReportsWhatItDid() {
    let mut m = tetra();
    m.tri_verts.truncate(9);
    let (_, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert!(r.summary().contains("hole filled"));
}

// -- sliver stripping -----------------------------------------------------

// The cube whose top face is fanned through a point on its diagonal, from
// the check tests above: manifold, with one zero-area face.

fn cube_with_sliver() -> MeshGL {
    build(
        &[
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0,
            0.0, 1.0, 1.0, 0.5, 0.5, 1.0,
        ],
        &[
            0, 2, 1, 0, 3, 2, 4, 5, 8, 5, 6, 8, 4, 8, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6,
            3, 0, 4, 3, 4, 7,
        ],
    )
}

fn signed_volume(m: &MeshGL) -> f64 {
    let mut vol = 0.0;
    for t in m.tri_verts.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| &m.vert_properties[t[i] as usize * 3..]);
        vol += f64::from(
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]),
        ) / 6.0;
    }
    vol
}

#[test]
fn SliverStrip__RemovesTheSliverAndRestitchesTheTJoint() {
    let m = cube_with_sliver();
    assert_eq!(check_mesh(&m).degenerate_faces, 1);
    assert!(check_mesh(&m).manifold());

    let (out, r) = strip_slivers(&m);
    assert_eq!(r.removed, 1);
    assert_eq!(r.restitched, 1);

    let d = check_mesh(&out);
    assert_eq!(d.degenerate_faces, 0);
    // The point of restitching: simply deleting the face would leave the
    // middle vertex sitting on the neighbour's edge, and three holes.
    assert_eq!(d.boundary_edges, 0);
    assert!(d.manifold());
}

#[test]
fn SliverStrip__MovesNoGeometry() {
    // A retriangulation, not a repair: the solid must be identical.
    let m = cube_with_sliver();
    let (out, _) = strip_slivers(&m);
    assert_near!(signed_volume(&out), signed_volume(&m), 1e-9);
    // Two faces out -- the sliver and the neighbour it was stuck to -- and
    // the neighbour's two halves in. The count is unchanged.
    assert_eq!(out.tri_verts.len() / 3, m.tri_verts.len() / 3);
}

#[test]
fn SliverStrip__LeavesACleanMeshUntouched() {
    let (out, r) = strip_slivers(&tetra());
    assert_eq!(r.removed, 0);
    assert_eq!(r.passes, 0);
    assert_eq!(out.tri_verts, tetra().tri_verts);
}

// A zero-area face with two corners at one point is a needle, not a
// T-joint: its two long edges run between the same pair of points, so the
// faces on either side already meet once it is gone. Splitting a neighbour
// for it would be wrong -- there is no middle vertex to split at.
#[test]
fn SliverStrip__ANeedleIsRemovedWithoutSplittingAnything() {
    let mut m = tetra();
    // Vertex 4 sits exactly on vertex 1, and the needle {0,1,4} has two
    // corners at that one point.
    m.vert_properties.extend([1.0, 0.0, 0.0]);
    m.tri_verts.extend([0, 1, 4]);
    assert!(check_mesh(&m).degenerate_faces > 0);

    let (out, r) = strip_slivers(&m);
    assert_eq!(r.needles, 1);
    assert_eq!(r.restitched, 0);

    let d = check_mesh(&out);
    assert_eq!(d.degenerate_faces, 0);
    assert_eq!(d.boundary_edges, 0);
    assert!(d.manifold());
}

// A pyramid whose apex is a vertex of its own for each side, with a needle between each side and
// the next. All of those vertices must become one, whatever order the needles come in: a corner
// folded a second time used to forget the first, and a chain of more than 8 was given up on.
#[test]
fn SliverStrip__AnApexOfManyCoincidentVerticesBecomesOne() {
    // `apex` says which copy each side has.
    let check = |apex: &[u32]| {
        let n = apex.len() as u32;
        let mut m = build(&[], &[]);
        for i in 0..n {
            let (s, c) = (i as f32 * std::f32::consts::TAU / n as f32).sin_cos();
            m.vert_properties.extend([c, s, 0.0]);
        }
        m.vert_properties.extend([0.0, 0.0, 1.0].repeat(apex.len()));
        let top = |i: u32| n + apex[i as usize];
        for i in 0..n {
            let j = (i + 1) % n;
            m.tri_verts.extend([i, j, top(i)]);
            m.tri_verts.extend([j, top(j), top(i)]); // the needle
            if i > 1 {
                m.tri_verts.extend([0, i, i - 1]); // the base
            }
        }
        // The needles' third edges close the hole at the apex.
        (2..n).for_each(|i| m.tri_verts.extend([top(0), top(i - 1), top(i)]));
        assert!(check_mesh(&m).manifold(), "{}", check_mesh(&m).summary());
        let d = check_mesh(&strip_slivers(&m).0);
        assert_eq!((d.boundary_edges, d.degenerate_faces), (0, 0), "{apex:?}: {}", d.summary());
    };
    // Every order of five.
    for mut k in 0..120 {
        let mut left = vec![0, 1, 2, 3, 4];
        let order: Vec<u32> = (1..=5).rev().map(|n| { let i = k % n; k /= n; left.remove(i) }).collect();
        check(&order);
    }
    check(&[11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
}

// Three copies of one position is TWO welds, not one, and the survivor is the
// lowest-numbered of them. A wrong
// representative would be silent: the geometry is the same either way, only the indices differ.
#[test]
fn MeshCheck__ThreeCoincidentVerticesAreTwoWeldsOntoTheLowestIndex() {
    let mut m = tetra();
    let (a, b) = (4, 5);
    m.vert_properties.extend([0.0, 0.0, 0.0]); // == vertex 0
    m.vert_properties.extend([0.0, 0.0, 0.0]); // == vertex 0 again
    let mut used_a = false;
    for i in 0..m.tri_verts.len() {
        if m.tri_verts[i] != 0 || i < 6 {
            continue;
        }
        m.tri_verts[i] = if used_a { b } else { a }; // spread over both copies
        used_a = !used_a;
    }

    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.welded_vertices, 2);
    for v in fixed.tri_verts {
        assert_ne!(v, a);
        assert_ne!(v, b);
    }
}

// import(repair=true) goes through repair_mesh, so it has to deal with
// slivers too -- an imported STL is exactly where they turn up.
#[test]
fn MeshRepair__StripsSliversAndRestitchesThem() {
    let m = cube_with_sliver();
    assert_eq!(check_mesh(&m).degenerate_faces, 1);

    let (out, _) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    let d = check_mesh(&out);
    assert_eq!(d.degenerate_faces, 0);
    assert_eq!(d.boundary_edges, 0);
    assert!(d.manifold());
}

// A needle needs no restitching, and welding alone already handles it:
// collapsing the coincident pair turns the face into one naming a vertex
// twice, which repair drops. Worth pinning, because it is the reason
// repair coped with needles before it knew about slivers at all.
#[test]
fn MeshRepair__WeldingAloneDisposesOfANeedle() {
    let mut m = tetra();
    m.vert_properties.extend([1.0, 0.0, 0.0]); // == vertex 1
    m.tri_verts.extend([0, 1, 4]);

    let (out, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert!(r.welded_vertices > 0);
    assert!(r.dropped_degenerate > 0);
    let d = check_mesh(&out);
    assert_eq!(d.degenerate_faces, 0);
    assert!(d.manifold());
}

// -- both precisions ------------------------------------------------------

fn to64(m: &MeshGL) -> MeshGL64 {
    MeshGL64 {
        num_prop: m.num_prop.into(),
        vert_properties: m.vert_properties.iter().map(|v| f64::from(*v)).collect(),
        tri_verts: wide(&m.tri_verts),
        ..Default::default()
    }
}
fn wide(v: &[u32]) -> Vec<u64> {
    v.iter().map(|v| u64::from(*v)).collect()
}

fn fixtures() -> Vec<(&'static str, MeshGL)> {
    let mut out = vec![];
    out.push(("clean", tetra()));
    let mut m = tetra();
    m.tri_verts.truncate(9);
    out.push(("missing face", m.clone()));
    m.num_prop = 0; // means three
    out.push(("missing face, numProp 0", m.clone()));
    m = tetra();
    m.vert_properties.extend([1.0, 1.0, 1.0]);
    m.tri_verts.extend([0, 1, 4]);
    out.push(("flap", m.clone()));
    m = tetra();
    m.tri_verts.swap(1, 2);
    out.push(("reversed face", m.clone()));
    m = tetra();
    m.tri_verts.extend([0, 1, 1, 1, 0, 1, 1, 1, 0, 0, 2, 1, 2, 1, 0]);
    out.push(("degenerate and duplicate", m.clone()));
    m = tetra();
    m.vert_properties.extend([0.0, 0.0, -1.0, 1.0, 0.0, -1.0, 0.0, 1.0, -1.0]);
    m.tri_verts.extend([0, 5, 4, 0, 4, 6, 0, 6, 5, 4, 5, 6]);
    out.push(("pinched", m.clone()));
    m = tetra();
    m.vert_properties.extend([0.0, 0.0, 0.0]);
    m.tri_verts[6..].iter_mut().filter(|v| **v == 0).for_each(|v| *v = 4);
    out.push(("split vertex", m.clone()));
    out.push(("sliver", cube_with_sliver()));
    m = tetra();
    m.vert_properties.extend([1.0, 0.0, 0.0]);
    m.tri_verts.extend([0, 1, 4]);
    out.push(("needle", m.clone()));
    out.push(("lone sliver", build(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0], &[0, 1, 2])));
    out.push((
        "sliver pair",
        build(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 0.0, 0.0], &[0, 1, 2, 0, 2, 3]),
    ));
    out
}

// MeshGL64 is what a caller holding real coordinates passes; every check,
// repair and strip must come out the same as for MeshGL on the same mesh.
#[test]
fn MeshCheck__BothPrecisionsAgreeOnEveryFixture() {
    for (name, m) in fixtures() {
        let m64 = to64(&m);
        let (d, d64) = (check_mesh(&m), check_mesh(&m64));
        assert_eq!(d.summary(), d64.summary(), "{name}");
        assert_eq!(d.ok(), d64.ok(), "{name}");
        assert_eq!(d.unwelded_vertices, d64.unwelded_vertices, "{name}");
        assert_eq!(d.degenerate_faces, d64.degenerate_faces, "{name}");

        let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
        let (fixed64, r64) = repair_mesh(&m64, DEFAULT_WELD_TOLERANCE);
        assert_eq!(r.summary(), r64.summary(), "{name}");
        assert_eq!(r.did_anything() || r.unfilled_holes > 0, !r.summary().is_empty(), "{name}");
        assert_eq!(wide(&fixed.tri_verts), fixed64.tri_verts, "{name}");
        assert_eq!(check_mesh(&fixed).summary(), check_mesh(&fixed64).summary(), "{name}");

        let (stripped, s) = strip_slivers(&m);
        let (stripped64, s64) = strip_slivers(&m64);
        assert_eq!(s.removed, s64.removed, "{name}");
        assert_eq!(s.restitched, s64.restitched, "{name}");
        assert_eq!(s.needles, s64.needles, "{name}");
        assert_eq!(wide(&stripped.tri_verts), stripped64.tri_verts, "{name}");
    }
}

// A stride other than three: num_prop 0 means three, and extra properties
// after the position are skipped.
#[test]
fn MeshCheck__VertexStrideIsHonoured() {
    let mut m = tetra();
    m.tri_verts.truncate(9);
    let mut zero = m.clone();
    zero.num_prop = 0;
    assert_eq!(check_mesh(&zero).summary(), check_mesh(&m).summary());
    let mut four = m.clone();
    four.num_prop = 4;
    four.vert_properties.clear();
    for v in 0..4 {
        four.vert_properties.extend_from_slice(&m.vert_properties[v * 3..v * 3 + 3]);
        four.vert_properties.push(7.0); // a property every vertex shares
    }
    assert_eq!(check_mesh(&four).summary(), check_mesh(&m).summary());
    assert_eq!(check_mesh(&four).unwelded_vertices, 0);
}

// Every face wound inward is consistent but inside out: repair turns the
// whole component over and says it re-wound all four.
#[test]
fn MeshRepair__TurnsAnInsideOutSolidRightSideOut() {
    let mut m = tetra();
    for t in 0..4 {
        m.tri_verts.swap(t * 3 + 1, t * 3 + 2);
    }
    assert!(check_mesh(&m).ok());
    assert!(signed_volume(&m) < 0.0);
    let (fixed, r) = repair_mesh(&m, DEFAULT_WELD_TOLERANCE);
    assert_eq!(r.summary(), "4 faces re-wound");
    assert!(signed_volume(&fixed) > 0.0);
}

#[test]
fn MeshRepair__SummaryCountsInTheSingularAndPlural() {
    let one = MeshRepairReport {
        welded_vertices: 1,
        dropped_degenerate: 1,
        dropped_duplicate: 1,
        reversed_faces: 1,
        split_vertices: 1,
        filled_holes: 1,
        stripped_slivers: 1,
        unfilled_holes: 1,
        filled_triangles: 1,
    };
    assert_eq!(one.summary(), "1 vertex welded, 1 degenerate face dropped, 1 duplicate face dropped, 1 face re-wound, 1 pinched vertex split, 1 hole filled (1 triangles), 1 zero-area face stripped, 1 hole left open");
    // Each kind of change on its own counts as having done something; a hole
    // it could not fill does not.
    let fields: [fn(&mut MeshRepairReport) -> &mut usize; 8] = [
        |r| &mut r.welded_vertices,
        |r| &mut r.dropped_degenerate,
        |r| &mut r.dropped_duplicate,
        |r| &mut r.reversed_faces,
        |r| &mut r.filled_holes,
        |r| &mut r.split_vertices,
        |r| &mut r.stripped_slivers,
        |r| &mut r.unfilled_holes,
    ];
    for field in fields {
        let mut only = MeshRepairReport::default();
        *field(&mut only) = 1;
        assert_eq!(only.did_anything(), only.unfilled_holes == 0, "{}", only.summary());
    }
    let two = MeshRepairReport {
        welded_vertices: 2,
        dropped_degenerate: 2,
        dropped_duplicate: 2,
        reversed_faces: 2,
        split_vertices: 2,
        filled_holes: 2,
        stripped_slivers: 2,
        unfilled_holes: 2,
        filled_triangles: 3,
    };
    assert_eq!(two.summary(), "2 vertices welded, 2 degenerate faces dropped, 2 duplicate faces dropped, 2 faces re-wound, 2 pinched vertices split, 2 holes filled (3 triangles), 2 zero-area faces stripped, 2 holes left open");
}

// Tolerance 0 welds exactly equal positions only, -0 and 0 being one; a
// positive tolerance also welds across a grid-cell boundary, but only a
// point within reach on every axis.
#[test]
fn MeshCheck__WeldPointsExactAndAcrossCellBoundaries() {
    let exact = [0.0, 0.0, 0.0, -0.0, 0.0, 0.0, 1e-12, 0.0, 0.0];
    assert_eq!(weld_points(&exact, 3, 3, 0.0), [0, 0, 2]);
    let exact_f = [1.0f32, 2.0, 3.0, 1.0, 2.0, 3.0];
    assert_eq!(weld_points(&exact_f, 2, 3, 0.0), [0, 0]);

    // Tolerance 0.1: x=0.049 rounds into cell 0 and leans toward cell 1,
    // where a point within reach (1/320) on every axis welds to it and one
    // out of reach on any single axis does not.
    // Too far out for a grid cell to have a number: only equal points weld.
    let far = [0.0, 0.0, 0.0, 0.0, 0.0, 2e13, 0.0, 0.0, 3e13, 0.0, 0.0, 1e300, 0.0, 0.0, 2e13, 0.0, 0.0, -1e300];
    assert_eq!(weld_points(&far, 6, 3, 1e-6), [0, 1, 2, 3, 1, 5]);
    let weld_two = |p: [f64; 6]| weld_points(&p, 2, 3, 0.1);
    assert_eq!(weld_two([0.049, 0.0, 0.0, 0.051, 0.0, 0.0]), [0, 0]);
    assert_eq!(weld_two([0.049, 0.0, 0.0, 0.055, 0.0, 0.0]), [0, 1]);
    assert_eq!(weld_two([0.049, 0.0, 0.0, 0.051, 0.004, 0.0]), [0, 1]);
    assert_eq!(weld_two([0.049, 0.0, 0.0, 0.051, 0.0, 0.004]), [0, 1]);
    let f = [0.049f32, 0.0, 0.0, 0.051, 0.0, 0.0, 0.049, 1.0, 0.0, 0.055, 1.0, 0.0];
    assert_eq!(weld_points(&f, 4, 3, 0.1), [0, 0, 2, 3]);
}

// A sliver with no face across its long edge has nothing to be stitched
// into: it is left, counted, and the pass ends instead of looping.
#[test]
fn SliverStrip__ASliverWithNoNeighbourIsLeftBehind() {
    let m = build(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0], &[0, 1, 2]);
    let (out, r) = strip_slivers(&m);
    assert_eq!(r.left_behind, 1);
    assert_eq!(r.removed, 0);
    assert_eq!(r.passes, 1);
    assert_eq!(out.tri_verts, m.tri_verts);
}

// Two slivers sharing their long edge are each other's only candidate; one
// is split into the other rather than both being left forever, and the
// second, consumed by that split, is not visited again.
#[test]
fn SliverStrip__TwoSliversOnOneLongEdgeFallBackOnEachOther() {
    let m = build(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 0.0, 0.0], &[0, 1, 2, 0, 2, 3]);
    let (_, r) = strip_slivers(&m);
    // Pass 1 splits the second at x=1 into two halves; those halves share no
    // long edge with anything, so pass 2 leaves both and stops.
    assert_eq!(r.restitched, 1);
    assert_eq!(r.removed, 1);
    assert_eq!(r.left_behind, 2);
    assert_eq!(r.passes, 2);
}
