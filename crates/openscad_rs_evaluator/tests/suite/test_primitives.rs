use crate::common::*;
use std::f64::consts::PI;

// -- sphere ---------------------------------------------------------------

#[test]
fn Sphere__IsWatertightAndApproximatesAnalyticVolume() {
    let e = eval_src("sphere(r=2, $fn=32);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    let analytic = 4.0 / 3.0 * PI * 2.0 * 2.0 * 2.0; // r=2
    assert_near!(e.bodies[0].solid().volume(), analytic, analytic * 0.05);     // polygon approximation, 5% tolerance
}

#[test]
fn Sphere__DiameterArgumentHalvesToRadius() {
    let with_r = eval_src("sphere(r=3, $fn=16);");
    let with_d = eval_src("sphere(d=6, $fn=16);");
    assert_near!(with_r.bodies[0].solid().volume(), with_d.bodies[0].solid().volume(), 1e-9);
}

#[test]
fn Sphere__DefaultRadiusIsOne() {
    // The poles are flat polygon caps (not sharp points, matching real
    // OpenSCAD -- see resolveSphere's doc comment), and ring latitudes are
    // offset by half a step from the true pole, so bbox.max/min.z converge
    // to +-r only as $fn grows -- a high segment count is needed for a
    // tight tolerance here, not a bug in the tolerance itself.
    let e = eval_src("sphere($fn=256);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.z, 1.0, 1e-3);
    assert_near!(bbox.min.z, -1.0, 1e-3);
}

// -- cylinder ---------------------------------------------------------------

#[test]
fn Cylinder__StraightCylinderVolumeAndBoundsWhenCentered() {
    let e = eval_src("cylinder(h=4, r=2, center=true, $fn=64);");
    assert!(e.bodies[0].body.is_some());
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.z, -2.0, 1e-6);
    assert_near!(bbox.max.z, 2.0, 1e-6);
    let analytic = PI * 2.0 * 2.0 * 4.0; // pi r^2 h
    assert_near!(e.bodies[0].solid().volume(), analytic, analytic * 0.02);
}

#[test]
fn Cylinder__NonNumericRadiusIsIgnoredNotCoerced() {
    // cylinder(30, r=5, true): the `true` lands in r1's slot. The reference
    // applies a radius only if it isNumber(), so this is the r=5 cylinder;
    // lenient conversion made it a cone from r1=1 (BelfrySCAD #409).
    let e = eval_src("cylinder(30, r=5, true, $fn=32);");
    assert!(e.bodies[0].body.is_some());
    let analytic = PI * 5.0 * 5.0 * 30.0;
    assert_near!(e.bodies[0].solid().volume(), analytic, analytic * 0.02);
    // Same rule for every radius spelling, and a string is not a number.
    let s = eval_src("cylinder(h=30, r=5, r2=\"7\", $fn=32);");
    assert_near!(s.bodies[0].solid().volume(), analytic, analytic * 0.02);
}

#[test]
fn Cylinder__UncenteredSitsOnZEqualsZero() {
    let e = eval_src("cylinder(h=5, r=1, $fn=16);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.z, 0.0, 1e-6);
    assert_near!(bbox.max.z, 5.0, 1e-6);
}

#[test]
fn Cylinder__ConeFrustumTopWiderThanBottom() {
    let e = eval_src("cylinder(h=2, r1=1, r2=3, $fn=32);");
    let bbox = e.bodies[0].solid().bounding_box();
    // Top (z=2) has radius 3, bottom (z=0) has radius 1 -- bbox x/y span
    // reflects the wider end.
    assert_near!(bbox.max.x, 3.0, 0.05);
}

#[test]
fn Cylinder__DiameterArgumentsHalveToRadii() {
    let with_r = eval_src("cylinder(h=1, r1=1, r2=2, $fn=16);");
    let with_d = eval_src("cylinder(h=1, d1=2, d2=4, $fn=16);");
    assert_near!(with_r.bodies[0].solid().volume(), with_d.bodies[0].solid().volume(), 1e-9);
}

#[test]
fn Cylinder__NoRadiusArgumentAtAllDefaultsToRadiusOne() {
    let with_no_args = eval_src("cylinder(h=5, $fn=16);");
    let with_explicit_r = eval_src("cylinder(h=5, r=1, $fn=16);");
    assert_near!(with_no_args.bodies[0].solid().volume(), with_explicit_r.bodies[0].solid().volume(), 1e-9);
}

// r2 does NOT fall back to r1 -- each end defaults to 1 on its own, so
// `cylinder(h, r1=3)` is a cone tapering 3 -> 1, not a straight r=3
// cylinder. Verified against OpenSCAD 2022.08.22 (rbot 3, rtop 1).
#[test]
fn Cylinder__R1OnlyLeavesR2AtItsOwnDefaultOfOne() {
    let with_r1_only = eval_src("cylinder(h=5, r1=3, $fn=16);");
    let as_cone = eval_src("cylinder(h=5, r1=3, r2=1, $fn=16);");
    let as_straight = eval_src("cylinder(h=5, r1=3, r2=3, $fn=16);");
    assert_near!(with_r1_only.bodies[0].solid().volume(), as_cone.bodies[0].solid().volume(), 1e-9);
    assert!((with_r1_only.bodies[0].solid().volume() - as_straight.bodies[0].solid().volume()).abs() > 1.0);
}

// Positional order is (h, r1, r2, center) -- position 1 is r1, not r, so a
// third positional argument really does make a cone and a fourth really
// does centre it. This is the arg-order bug that made `cylinder(10, 5, 2)`
// silently render as a straight r=5 cylinder.
#[test]
fn Cylinder__PositionalArgsAreHR1R2Center() {
    let positional = eval_src("cylinder(10, 5, 2, true, $fn=16);");
    let named = eval_src("cylinder(h=10, r1=5, r2=2, center=true, $fn=16);");
    assert_near!(positional.bodies[0].solid().volume(), named.bodies[0].solid().volume(), 1e-9);
    let bb = positional.bodies[0].solid().bounding_box();
    assert_near!(bb.min.z, -5.0, 1e-9);
    assert_near!(bb.max.z, 5.0, 1e-9);
}

// Application order: r, then d (which overrides r outright), then r1/r2,
// then d1/d2. Each verified against OpenSCAD 2022.08.22.
#[test]
fn Cylinder__DiameterAndRadiusOverrideOrderMatchesReference() {
    // d=8 sets both ends to 4; the explicit r1=5 then overrides the bottom.
    let d_then_r1 = eval_src("cylinder(h=10, d=8, r1=5, $fn=16);");
    let expected1 = eval_src("cylinder(h=10, r1=5, r2=4, $fn=16);");
    assert_near!(d_then_r1.bodies[0].solid().volume(), expected1.bodies[0].solid().volume(), 1e-9);

    // r=5 sets both ends; the explicit r2=2 then overrides the top.
    let r_then_r2 = eval_src("cylinder(h=10, r=5, r2=2, $fn=16);");
    let expected2 = eval_src("cylinder(h=10, r1=5, r2=2, $fn=16);");
    assert_near!(r_then_r2.bodies[0].solid().volume(), expected2.bodies[0].solid().volume(), 1e-9);

    // d wins over r outright rather than deferring to it.
    let d_wins_over_r = eval_src("cylinder(h=10, r=5, d=8, $fn=16);");
    let expected3 = eval_src("cylinder(h=10, r=4, $fn=16);");
    assert_near!(d_wins_over_r.bodies[0].solid().volume(), expected3.bodies[0].solid().volume(), 1e-9);
}

// -- polyhedron -----------------------------------------------------------

#[test]
fn Polyhedron__TetrahedronVolumeMatchesAnalyticFormula() {
    // Right-angle tetrahedron at the origin with legs along x/y/z of length
    // 2: volume = (1/6) * |x * y * z| = (1/6)*2*2*2 = 4/3. Face winding
    // (CW-from-outside, OpenSCAD convention) matches the Python reference's
    // own test_polyhedron_tetrahedron fixture exactly.
    let e = eval_src("polyhedron(points=[[0,0,0],[2,0,0],[0,2,0],[0,0,2]], faces=[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);");
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert_near!(e.bodies[0].solid().volume(), 4.0 / 3.0, 1e-6);
}

// Two copies of a corner a few ULPs apart, either side of a weld-grid
// boundary (x*1e6 == 0.5): rounding to the grid put them in different cells,
// so the seam stayed open and a sound BOSL2 thread drew as an open surface
// (BelfrySCAD #832). They weld now, and the solid is closed.
#[test]
fn Polyhedron__TwinVerticesStraddlingTheWeldGridStillWeld() {
    let e = eval_src("a = 5e-7 * (1 - 1e-12); b = 5e-7 * (1 + 1e-12);polyhedron(points=[[a,0,0],[2,0,0],[0,2,0],[0,0,2],[b,0,0]], faces=[[0,1,2],[0,3,1],[4,2,3],[1,3,2]]);");
    let log = e.messages();
    assert!(log.is_empty());
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert_near!(e.bodies[0].solid().volume(), 4.0 / 3.0, 1e-5);
}

#[test]
fn Polyhedron__MissingFacesWarnsAndDrawsNothing() {
    // Upstream builtin_polyhedron warns and draws nothing; the rest of the
    // script carries on (this used to stop the render).
    let e = eval_src("polyhedron(points=[[0,0,0]]); cube(1);");
    let log = e.messages();
    assert!(!log.is_empty());
    assert!(log[0].contains("Unable to convert faces = undef to a vector of vector of point indices"));
    let volume: f64 = e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum();
    assert_near!(volume, 1.0, 1e-9);
}

// -- 2D primitives ------------------------------------------------------

#[test]
fn Primitives2d__CircleArea() {
    let e = eval_src("circle(r=2, $fn=64);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let analytic = PI * 2.0 * 2.0;
    assert_near!(e.bodies[0].flat().area(), analytic, analytic * 0.01);
}

#[test]
fn Primitives2d__SquareAreaAndCenteredBounds() {
    let uncentered = eval_src("square([3,4]);");
    assert_near!(uncentered.bodies[0].flat().area(), 12.0, 1e-9);
    let bounds = uncentered.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 0.0, 1e-9);

    let centered = eval_src("square([3,4], center=true);");
    let cbounds = centered.bodies[0].flat().bounds();
    assert_near!(cbounds.min.x, -1.5, 1e-9);
    assert_near!(cbounds.min.y, -2.0, 1e-9);
}

#[test]
fn Primitives2d__PolygonSingleContourArea() {
    // Unit right triangle: area = 0.5.
    let e = eval_src("polygon(points=[[0,0],[1,0],[0,1]]);");
    assert_near!(e.bodies[0].flat().area(), 0.5, 1e-9);
}

#[test]
fn Primitives2d__PolygonEvenOddFillsClockwiseWinding() {
    // A clockwise-wound square (reverse of the usual CCW order) must still
    // fill under EvenOdd -- the default Positive fill rule would silently
    // produce an empty CrossSection for this winding, which is exactly the
    // BOSL2 teardrop2d() bug the reference's doc calls out.
    let e = eval_src("polygon(points=[[0,0],[0,1],[1,1],[1,0]]);");
    assert_near!(e.bodies[0].flat().area(), 1.0, 1e-9);
}

#[test]
fn Primitives2d__PolygonWithPathsSelectsIndexedContour() {
    let e = eval_src("polygon(points=[[0,0],[2,0],[2,2],[0,2]], paths=[[0,1,2,3]]);");
    assert_near!(e.bodies[0].flat().area(), 4.0, 1e-9);
}

// -- open (non-closed) polyhedron: display-only ---------------------------

// A cube with the -x face omitted: five quads, so four boundary edges.
const OPEN_CUBE: &str = "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],           faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3]]);";

// Manifold cannot represent an open surface, but silently rendering nothing
// left no way to tell a broken polyhedron from a missing one. The triangles
// are kept for display instead, tagged so nothing tries to CSG them.
#[test]
fn Polyhedron__OpenMeshIsKeptForDisplayAndWarns() {
    let e = eval_src(OPEN_CUBE);
    let warning = e.last_message();

    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].is_display_only());
    assert!(e.bodies[0].solid().is_empty());       // no solid, by definition
    assert_eq!(e.bodies[0].raw_mesh.as_ref().unwrap().tri_verts.len(), 10 * 3);  // 5 quads -> 10 tris

    assert!(warning.contains("not closed"));
    assert!(warning.contains("4 boundary edge"));
}

// The originalID is what maps a picked triangle back to its source line, so
// a display-only body has to carry one or clicking it would select nothing
// -- precisely when a user most wants to be shown the offending code.
// A polyhedron with points but NO faces is empty geometry, not a failure.
// BOSL2's debug_vnf() passes [verts, []] to draw vertex labels with no
// surface at all, and real OpenSCAD 2026.02.01 accepts
// `polyhedron(points=..., faces=[])` silently. This used to report the
// empty mesh as NotManifold and discard it with a warning, which failed
// four BOSL2 geometry.scad examples.
#[test]
fn Polyhedron__NoFacesIsEmptyGeometryAndSilent() {
    let e = eval_src("polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0]], faces=[]);");
    let warning = e.last_message();

    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].solid().is_empty());
    assert!(!e.bodies[0].is_display_only());   // nothing to display, not an open surface
    assert_eq!(warning, "");
}

#[test]
fn Polyhedron__NoPointsAndNoFacesIsAlsoSilent() {
    let e = eval_src("polyhedron(points=[], faces=[]);");
    let warning = e.last_message();
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].solid().is_empty());
    assert_eq!(warning, "");
}

#[test]
fn Polyhedron__OpenMeshCarriesAnOriginalIdForPicking() {
    let e = eval_src(OPEN_CUBE);
    assert_eq!(e.bodies.len(), 1);
    let mesh = e.bodies[0].raw_mesh.as_ref().unwrap();
    assert_eq!(mesh.run_original_id.len(), 1);
    assert!(e.ev.id_to_node.contains_key(&mesh.run_original_id[0]));
    assert_eq!(mesh.run_index.len(), 2);
    assert_eq!(mesh.run_index[1], mesh.tri_verts.len() as u32);
}

// A closed mesh is still a solid however badly it's wound or built -- only
// an OPEN one takes the display-only path. Manifold's own status name for
// that case ("NotManifold") reads as though it covers these too; it doesn't.
#[test]
fn Polyhedron__ClosedButUglyMeshesStillBuildSolids() {
    // All faces reversed (inside-out).
    let inverted = eval_src(
        "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],           faces=[[3,2,1,0],[5,6,7,4],[1,5,4,0],[2,6,5,1],[3,7,6,2],[0,4,7,3]]);");
    assert_eq!(inverted.bodies.len(), 1);
    assert!(!inverted.bodies[0].is_display_only());

    // Two tetrahedra meeting at a single (non-manifold) vertex.
    let pinched = eval_src(
        "polyhedron(points=[[0,0,0],[10,0,0],[0,10,0],[0,0,10],                   [0,0,0],[-10,0,0],[0,-10,0],[0,0,-10]],           faces=[[0,2,1],[0,1,3],[1,2,3],[0,3,2],                  [4,6,5],[4,5,7],[5,6,7],[4,7,6]]);");
    assert_eq!(pinched.bodies.len(), 1);
    assert!(!pinched.bodies[0].is_display_only());
}

// A NaN coordinate is NOT drawable: it would poison the scene bounding box
// and send a renderer's camera auto-fit to infinity. Such a mesh keeps the
// old drop-it behaviour -- but now says so instead of vanishing mutely.
// BelfrySCAD #1127: the skin() of a dovetail whose two 12-point end caps
// are not flat. How a face that is not flat folds is a choice; the
// first rule here folded the far cap across its middle where OpenSCAD
// runs it along an edge, and came out 0.007 larger. 6.79212 is OpenSCAD
// 2026.02's volume for exactly this polyhedron.
#[test]
fn Polyhedron__FaceThatIsNotFlatFoldsAsOpenScadFoldsIt() {
    let e = eval_src("v = [[[0.8, 0, 0], [0.65, 0, 0.158579], [0.65, 0, 0.441421], [1.15, 0, 0.941421], [1.15, 0, 1.05858], [1.00858, 0, 1.2], [-1.00858, 0, 1.2], [-1.15, 0, 1.05858], [-1.15, 0, 0.941421], [-0.65, 0, 0.441421], [-0.65, 0, 0.158579], [-0.8, 0, 0], [0.941667, 0.1, 0], [0.741667, 0.1, 0.2], [0.741667, 0.1, 0.4], [1.24167, 0.1, 0.9], [1.24167, 0.1, 1.1], [1.04167, 0.1, 1.3], [-1.04167, 0.1, 1.3], [-1.24167, 0.1, 1.1], [-1.24167, 0.1, 0.9], [-0.741667, 0.1, 0.4], [-0.741667, 0.1, 0.2], [-0.941667, 0.1, 0], [0.708333, 2.9, 0], [0.508333, 2.9, 0.2], [0.508333, 2.9, 0.4], [1.00833, 2.9, 0.9], [1.00833, 2.9, 1.1], [0.808333, 2.9, 1.3], [-0.808333, 2.9, 1.3], [-1.00833, 2.9, 1.1], [-1.00833, 2.9, 0.9], [-0.508333, 2.9, 0.4], [-0.508333, 2.9, 0.2], [-0.708333, 2.9, 0], [0.55, 3.185, 0], [0.4, 3, 0.158579], [0.4, 3, 0.441421], [0.9, 3, 0.941421], [0.9, 3, 1.05858], [0.758579, 3, 1.2], [-0.758579, 3, 1.2], [-0.9, 3, 1.05858], [-0.9, 3, 0.941421], [-0.4, 3, 0.441421], [-0.4, 3, 0.158579], [-0.55, 3.185, 0]], [[11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0], [36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47], [0, 13, 12], [0, 1, 13], [1, 2, 13], [13, 2, 14], [2, 3, 14], [14, 3, 15], [3, 4, 15], [15, 4, 16], [4, 5, 16], [16, 5, 17], [5, 6, 17], [17, 6, 18], [6, 19, 18], [6, 7, 19], [7, 8, 19], [19, 8, 20], [8, 21, 20], [8, 9, 21], [9, 10, 21], [21, 10, 22], [10, 11, 22], [22, 11, 23], [11, 0, 23], [23, 0, 12], [12, 13, 24], [24, 13, 25], [13, 14, 25], [25, 14, 26], [14, 27, 26], [14, 15, 27], [15, 16, 27], [27, 16, 28], [16, 17, 28], [28, 17, 29], [17, 18, 29], [29, 18, 30], [18, 31, 30], [18, 19, 31], [19, 20, 31], [31, 20, 32], [20, 21, 32], [32, 21, 33], [21, 22, 33], [33, 22, 34], [22, 35, 34], [22, 23, 35], [23, 12, 35], [35, 12, 24], [24, 25, 36], [36, 25, 37], [25, 26, 37], [37, 26, 38], [26, 39, 38], [26, 27, 39], [27, 28, 39], [39, 28, 40], [28, 29, 40], [40, 29, 41], [29, 30, 41], [41, 30, 42], [30, 43, 42], [30, 31, 43], [31, 32, 43], [43, 32, 44], [32, 33, 44], [44, 33, 45], [33, 34, 45], [45, 34, 46], [34, 47, 46], [34, 35, 47], [35, 24, 47], [47, 24, 36]]]; polyhedron(points=v[0], faces=v[1]);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 6.79212, 1e-4);
}

#[test]
fn Polyhedron__NonFiniteVertexIsDiscardedNotDisplayed() {
    let e = eval_src("polyhedron(points=[[0,0,0],[2,0,0],[0,2,0],[0/0,0,2]],           faces=[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);");
    let warning = e.messages()[0].clone();
    // Upstream makes a non-finite point [0,0,0], with its own warning.
    assert!(!e.bodies.iter().any(|b| b.is_display_only()));
    assert!(warning.contains("Unable to convert points[3] = [nan, 0, 2] to a vec3 of numbers"));
}

// It has no Manifold, so a boolean would have nothing to operate on. It is
// pulled aside like a `%` body and re-joined afterwards, leaving its valid
// siblings to merge normally.
#[test]
fn Polyhedron__OpenMeshIsExcludedFromCsgButSurvivesIt() {
    let e = eval_src(&format!("union() {{ translate([50,0,0]) cube(4); {OPEN_CUBE} }}"));
    assert_eq!(e.bodies.len(), 2);

    let (mut solids, mut display_only) = (0, 0);
    for b in &e.bodies {
        if b.is_display_only() {
            display_only += 1;
        } else if !b.solid().is_empty() {
            solids += 1;
            assert_near!(b.solid().volume(), 64.0, 1e-6); // the cube, unharmed
        }
    }
    assert_eq!(solids, 1);
    assert_eq!(display_only, 1);
}

#[test]
fn Polyhedron__PointsThatAreNotAListWarnAsOpenScadDoes() {
    // OpenSCAD 2026.11-RC1: "WARNING: Unable to convert points = 5 to a
    // vector of coordinates", and the top level is empty.
    let e = eval_src("polyhedron(points=5, faces=[[0,1,2]]);");
    let log = e.messages();
    assert!(any_contains(&log, "Unable to convert points = 5 to a vector of coordinates"));
    assert!(e.bodies.iter().all(|b| b.body.as_ref().is_none_or(|b| b.is_empty())));
}

#[test]
fn Polyhedron__FaceWithARepeatedPointIsTheTriangleItReducesTo() {
    // [0,1,2,2] repeats a point, and [0,2,4,3] has point 4 at point 3's
    // position: each is a triangle once the repeat is dropped. The tetrahedron comes out whole.
    let e = eval_src("polyhedron(points=[[0,0,0],[10,0,0],[0,10,0],[0,0,10],[0,0,10]], faces=[[0,1,2,2],[0,3,1],[0,2,4,3],[1,3,2]]);");
    let log = e.messages();
    assert!(log.is_empty());
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert_near!(e.bodies[0].solid().volume(), 1000.0 / 6.0, 1e-9);
}

#[test]
fn Polyhedron__KeyholeFaceIsTriangulatedByTheEarClipper() {
    // A square frame whose top and bottom are each ONE face: the outer
    // square, a bridge in to the hole, the hole the other way round, and the
    // bridge back out -- how some exporters write a face with a hole, with
    // the bridge's two ends repeated as separate points at the same place.
    // libtess2 merges those, so its triangles never name the copies and the
    // face falls to the ear clipper, which handles the slit. Volume
    // (10^2 - 4^2) * 2 = 168, which is also what OpenSCAD 2026.11-RC1 makes
    // of this file.
    let e = eval_src(
        "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],[3,3,0],[7,3,0],[7,7,0],[3,7,0], [0,0,2],[10,0,2],[10,10,2],[0,10,2],[3,3,2],[7,3,2],[7,7,2],[3,7,2], [0,0,2],[3,3,2],[0,0,0],[3,3,0]], faces=[[8,12,13,14,15,17,16,11,10,9],[0,4,7,6,5,19,18,1,2,3],  [8,9,1,0],[9,10,2,1],[10,11,3,2],[11,8,0,3],  [4,5,13,12],[5,6,14,13],[6,7,15,14],[7,4,12,15]]);");
    let log = e.messages();
    assert!(log.is_empty());
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert_near!(e.bodies[0].solid().volume(), 168.0, 1e-9);
    assert_eq!(e.bodies[0].solid().genus(), 1);
}

#[test]
fn Polyhedron__AFaceThatIsNotFlatFoldsAsInOpenScad() {
    // The split into triangles decides the shape. Volumes and areas of what OpenSCAD 2026.11-RC1 writes.
    for (code, volume, area) in [
        (
            "polyhedron([[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0], [0, 0, 5], [10, 0, 8], [10, 10, 5], [0, \
             10, 8]],[[0, 1, 2, 3], [7, 6, 5, 4], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]]);",
            700.0,
            468.628,
        ),
        (
            "polyhedron([[7.0949, 0.0, 0], [2.1399, 6.586, 0], [-3.0965, 2.2497, 0], [-6.8255, -4.959, 0], \
             [1.7785, -5.4738, 0], [8.3749, -0.6964, 7.0338], [1.3552, 5.4144, 7.2916], [-3.9912, 1.6857, 8.44], \
             [-7.4556, -4.9587, 7.4232], [0.333, -6.2225, 6.1228]],[[0, 1, 2, 3, 4], [9, 8, 7, 6, 5], [0, 5, 6, \
             1], [1, 6, 7, 2], [2, 7, 8, 3], [3, 8, 9, 4], [4, 9, 5, 0]]);",
            677.824,
            488.911,
        ),
        (
            "polyhedron([[8.2603, 0.0, 0], [2.6802, 4.6422, 0], [-3.2846, 5.6891, 0], [-9.8459, 0.0, 0], \
             [-3.5613, -6.1683, 0], [2.4256, -4.2012, 0], [8.2603, 0.0, 11.1559], [2.6802, 4.6422, 7.0185], \
             [-3.2846, 5.6891, 11.9123], [-9.8459, 0.0, 8.4067], [-3.5613, -6.1683, 7.2933], [2.4256, -4.2012, \
             7.7602]],[[0, 1, 2, 3, 4, 5], [11, 10, 9, 8, 7, 6], [0, 6, 7, 1], [1, 7, 8, 2], [2, 8, 9, 3], [3, 9, \
             10, 4], [4, 10, 11, 5], [5, 11, 6, 0]]);",
            1121.64,
            665.411,
        ),
        // a face that ends on its first point
        (
            "polyhedron([[5.9372, 0.0, 0], [4.7639, 5.9738, 0], [-1.7661, 7.7378, 0], [-6.1438, 2.9587, 0], \
             [-7.3593, -3.544, 0], [-1.3084, -5.7326, 0], [3.0362, -3.8073, 0], [5.9372, 0.0, 8.3016], [4.7639, \
             5.9738, 10.4387], [-1.7661, 7.7378, 11.9269], [-6.1438, 2.9587, 8.1356], [-7.3593, -3.544, 11.4468], \
             [-1.3084, -5.7326, 11.0823], [3.0362, -3.8073, 10.2161]],[[0, 1, 2, 3, 4, 5, 6], [13, 12, 11, 10, 9, \
             8, 7, 13], [0, 7, 8, 1], [1, 8, 9, 2], [2, 9, 10, 3], [3, 10, 11, 4], [4, 11, 12, 5], [5, 12, 13, \
             6], [6, 13, 7, 0]]);",
            1211.03,
            696.034,
        ),
    ] {
        let e = eval_src(code);
        assert!(e.messages().is_empty(), "{:?}", e.messages());
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume(), volume, volume * 1e-4);
        assert_near!(e.bodies[0].solid().surface_area(), area, area * 1e-4);
    }
}

#[test]
fn Polyhedron__AFaceOfHugeCoordinatesFoldsAsASmallOne() {
    // libtess2 multiplies coordinates in single precision, which overflows from about 1e25. 2^100 and 2^300 are exact.
    for power in [100, 300] {
        let e = eval_src(&format!(
            "s = 2^{power}; polyhedron(s * \
             [[0,0,0],[10,0,0],[10,10,0],[0,10,0],[0,0,5],[10,0,8],[10,10,5],[0,10,8]], \
             [[0,1,2,3],[7,6,5,4],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]]);"
        ));
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume() / 2f64.powi(3 * power), 700.0, 1e-9);
    }
}

// -- sphere(style=) -------------------------------------------------------
//
// A BelfrySCAD extension naming the tessellation, with BOSL2's five style
// names and constructions. Every vertex/triangle count below was compared
// against BOSL2's own spheroid(r=10, style=..., circum=false, $fn=24), and
// the volumes matched exactly for aligned, stagger and icosa.
//
// Note BOSL2 *shadows* sphere() with its own module, so any comparison has
// to call spheroid() from a BOSL2-including file and sphere() from one
// without -- including BOSL2 to "check the reference" silently compares
// BOSL2 against itself, which is how the first run of this looked correct
// while testing nothing.

struct SphereStats {
    verts: usize,
    tris: usize,
    volume: f64,
}
fn sphere_stats(code: &str) -> SphereStats {
    let e = eval_src(code);
    assert_eq!(e.bodies.len(), 1);
    let m = e.bodies[0].solid();
    SphereStats { verts: m.num_vert(), tris: m.num_tri(), volume: m.volume() }
}

#[test]
fn SphereStyle__DefaultsToOrigAndIsUnchanged() {
    let def = sphere_stats("sphere(r=10, $fn=24);");
    let orig = sphere_stats("sphere(r=10, style=\"orig\", $fn=24);");
    assert_eq!(def.verts, orig.verts);
    assert_eq!(def.tris, orig.tris);
    assert_near!(def.volume, orig.volume, 1e-9);
    // The pre-existing OpenSCAD construction: 24 segments x 12 stacks, no
    // pole vertices.
    assert_eq!(orig.verts, 288);
}

#[test]
fn SphereStyle__AlignedPutsVerticesAtThePoles() {
    let e = eval_src("sphere(r=10, style=\"aligned\", $fn=24);");
    assert_eq!(e.bodies.len(), 1);
    let bb = e.bodies[0].solid().bounding_box();
    // A pole vertex reaches the full radius; "orig" stops short of it.
    assert_near!(bb.max.z, 10.0, 1e-9);
    assert_near!(bb.min.z, -10.0, 1e-9);
    let orig_bb = eval_src("sphere(r=10, style=\"orig\", $fn=24);").bodies[0].solid().bounding_box();
    assert!(orig_bb.max.z < 10.0);
}

#[test]
fn SphereStyle__AlignedTouchesTheAxesWhenFnIsDivisibleByFour() {
    // $fn divisible by 4 puts a ring on the equator and a vertex on each of
    // +-X and +-Y, so the bounding box reaches the full radius on every
    // axis. That is the whole point of the style.
    let e = eval_src("sphere(r=10, style=\"aligned\", $fn=24);");
    let bb = e.bodies[0].solid().bounding_box();
    assert_near!(bb.max.x, 10.0, 1e-9);
    assert_near!(bb.max.y, 10.0, 1e-9);
    // ...whereas "orig" has no vertex on either axis and falls inside.
    let ob = eval_src("sphere(r=10, style=\"orig\", $fn=24);").bodies[0].solid().bounding_box();
    assert!(ob.max.x < 10.0);
}

#[test]
fn SphereStyle__StaggerHasTheSameCountsAsAlignedButDiffers() {
    let a = sphere_stats("sphere(r=10, style=\"aligned\", $fn=24);");
    let s = sphere_stats("sphere(r=10, style=\"stagger\", $fn=24);");
    assert_eq!(a.verts, s.verts);   // same lattice size...
    assert_eq!(a.tris, s.tris);
    assert!((a.volume - s.volume).abs() > 1.0);   // ...different shape
}

#[test]
fn SphereStyle__EveryStyleMatchesBosl2sCounts() {
    // Compared against BOSL2 spheroid(r=10, style=..., circum=false, $fn=24).
    assert_eq!(sphere_stats("sphere(r=10, style=\"aligned\", $fn=24);").verts, 266);
    assert_eq!(sphere_stats("sphere(r=10, style=\"aligned\", $fn=24);").tris, 528);
    assert_eq!(sphere_stats("sphere(r=10, style=\"stagger\", $fn=24);").verts, 266);
    assert_eq!(sphere_stats("sphere(r=10, style=\"octa\", $fn=24);").verts, 146);
    assert_eq!(sphere_stats("sphere(r=10, style=\"octa\", $fn=24);").tris, 288);
    assert_eq!(sphere_stats("sphere(r=10, style=\"icosa\", $fn=24);").verts, 252);
    assert_eq!(sphere_stats("sphere(r=10, style=\"icosa\", $fn=24);").tris, 500);
}

#[test]
fn SphereStyle__EveryStyleMatchesBosl2sVolume() {
    // aligned/stagger/icosa agree with BOSL2 to the last digit. "octa" is
    // upstream OpenSCAD's construction (sphere(style="octa"), 2026-09), not
    // BOSL2's -- same 146/288 topology. 4026.4886 is the hull volume of an
    // independent port of upstream's createGeometryOcta.
    assert_near!(sphere_stats("sphere(r=10, style=\"aligned\", $fn=24);").volume, 4070.5524, 1e-3);
    assert_near!(sphere_stats("sphere(r=10, style=\"stagger\", $fn=24);").volume, 4082.1246, 1e-3);
    assert_near!(sphere_stats("sphere(r=10, style=\"icosa\", $fn=24);").volume, 4097.2467, 1e-3);
    assert_near!(sphere_stats("sphere(r=10, style=\"octa\", $fn=24);").volume, 4026.4886, 1e-3);
}

// "octa" must be EXACTLY symmetric under the octahedron's 48 symmetries, not
// to rounding: a copy rotated 90 degrees otherwise lands a hair off the
// original, and difference() of the two leaves a mass of sliver shards
// instead of nothing. It used to be Manifold::Sphere, symmetric to ~1e-15.
#[test]
fn SphereStyle__OctaIsExactlyOctahedrallySymmetric() {
    for fn_ in [3, 8, 16, 21, 37, 64] {
        let sphere = format!("sphere(d=100, style=\"octa\", $fn={fn_})");
        let e = eval_src(&format!("{sphere};"));
        let mesh = e.bodies[0].solid().get_mesh_gl64(-1);
        let n = 1.max((fn_ + 3) / 4);
        assert_eq!(mesh.vert_properties.len() / 3, 4 * n * n + 2);
        // + 0.0 makes 0 of -0.
        let key = |p: [f64; 3]| p.map(|c| (c + 0.0).to_bits());
        let verts: Vec<[f64; 3]> = mesh.vert_properties.chunks_exact(3).map(|p| p.try_into().unwrap()).collect();
        let known: std::collections::HashSet<_> = verts.iter().map(|p| key(*p)).collect();
        for perm in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for signs in 0..8 {
                for p in &verts {
                    let q = [0, 1, 2].map(|a| if signs >> a & 1 == 1 { -p[perm[a]] } else { p[perm[a]] });
                    assert!(known.contains(&key(q)));
                }
            }
        }
        for rot in ["[90,0,0]", "[0,90,0]", "[0,0,90]", "[180,0,0]"] {
            let d = eval_src(&format!("difference() {{ {sphere}; rotate({rot}) {sphere}; }}"));
            assert!(d.bodies.iter().all(|b| b.body.as_ref().is_none_or(|b| b.is_empty())));
        }
    }
}

#[test]
fn SphereStyle__EveryStyleIsAClosedSolidUnderTheTrueVolume() {
    for st in ["orig", "aligned", "stagger", "octa", "icosa"] {
        let s = sphere_stats(&format!("sphere(r=10, style=\"{st}\", $fn=24);"));
        // Positive volume also means the winding is outward: an inverted
        // solid reports a NEGATIVE volume here, which is how the first cut
        // of aligned/stagger was caught. Checking |volume| would have missed
        // it entirely.
        assert!(s.volume > 3900.0);
        assert!(s.volume < 4188.7902);   // strictly inside the true sphere
        assert!(s.tris > 100);
    }
}

#[test]
fn SphereStyle__UnknownStyleWarnsAndFallsBackToOrig() {
    let e = eval_src("sphere(r=10, style=\"banana\", $fn=24);");
    let last = e.last_message();
    assert!(last.contains("unknown style"));
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].solid().num_vert(), 288);   // orig
}

#[test]
fn SphereStyle__NonStringStyleWarnsAndFallsBackToOrig() {
    let e = eval_src("sphere(r=10, style=3, $fn=24);");
    let log = e.messages();
    assert!(any_contains(&log, "sphere: style must be a string"));
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].solid().num_vert(), 288);   // orig
}

#[test]
fn SphereStyle__StyleRespectsFnAndRadius() {
    // Denser $fn subdivides further, and the radius scales the result.
    assert!(sphere_stats("sphere(r=10, style=\"icosa\", $fn=64);").tris > sphere_stats("sphere(r=10, style=\"icosa\", $fn=24);").tris);
    let v10 = sphere_stats("sphere(r=10, style=\"aligned\", $fn=24);").volume;
    let v20 = sphere_stats("sphere(r=20, style=\"aligned\", $fn=24);").volume;
    assert_near!(v20 / v10, 8.0, 1e-6);   // volume goes as r^3
}

// cube()'s size as OpenSCAD 2026.02.01 reads it: undef, absent or explicit,
// is the default of 1; anything but a number or three numbers warns and
// falls back to 1. Explicit undef built a zero-size cube -- nothing at all.
// BelfrySCAD #566: a closed tetrahedron with two faces wound backwards was
// reported as "mesh is not closed -- 0 boundary edge(s)". It is closed; say
// what is actually wrong, name an edge, and still draw it.
#[test]
fn Primitives__PolyhedronWithReversedFacesSaysSo() {
    let e = eval_src("polyhedron([[0,0,0], [10,0,0], [0,10,0], [0,0,10]],\n           [[0,1,2], [0,1,3], [0,2,3], [1,2,3]]);");
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("faces are not consistently wound -- 4 edge(s)"));
    assert!(log[0].contains("first at [0, 0, 0] - [10, 0, 0]"));
    assert!(!log[0].contains("not closed"));
    assert!(!log[0].contains("open surface"));
    assert_eq!(e.bodies.len(), 1);  // still drawn, as a display-only surface
}

#[test]
fn Primitives__CubeBadSizeIsAUnitCube() {
    for (arg, shown) in [
        ("undef", ""),
        ("\"a\"", "size=\"a\""),
        ("[1,2]", "size=[1, 2]"),
        ("true", "size=true"),
        ("[1,\"a\",3]", "size=[1, \"a\", 3]"),
    ] {
        let e = eval_src(&format!("cube({arg});"));
        let log = e.messages();
        assert_eq!(e.bodies.len(), 1);
        assert!(e.bodies[0].body.is_some());
        assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
        if shown.is_empty() {
            assert!(log.is_empty());
        } else {
            assert_eq!(log.len(), 1);
            let numbers = "a number or a vec3 of numbers";
            let text = format!("WARNING: Unable to convert cube({shown}, ...) parameter to {numbers}");
            assert_eq!(log[0], format!("{text} in file <string>, line 1"));
        }
    }
}

#[test]
fn Primitives__CubeKeepsTheSidesItReadBeforeABadOne() {
    // Value::getVec3 assigns element by element and stops at the first that
    // is not a number, so the sides before it stay set. Checked against
    // OpenSCAD 2026.02.01: cube([1,2,undef]) and cube([1,2,"x"]) are 1x2x1
    // (and warn); cube([1,"a",3]) is 1x1x1.
    for arg in ["[1,2,undef]", "[1,2,\"x\"]"] {
        let e = eval_src(&format!("cube({arg});"));
        let log = e.messages();
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume(), 2.0, 1e-9);
        assert_eq!(log.len(), 1);
    }
}
