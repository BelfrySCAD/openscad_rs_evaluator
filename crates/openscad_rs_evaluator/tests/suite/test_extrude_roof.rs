use crate::common::*;
use std::f64::consts::PI;

// -- hull -------------------------------------------------------------------

#[test]
fn Hull__ConvexHullOfTwoDisjointCubesFillsTheGap() {
    let e = eval_src("hull() { cube(1); translate([5,0,0]) cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    // Disjoint unit cubes union to volume 2; their hull must be strictly
    // larger (it fills the gap between them).
    assert!(e.bodies[0].solid().volume() > 2.0);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 0.0, 1e-9);
    assert_near!(bbox.max.x, 6.0, 1e-9);
}

#[test]
fn Hull__TwoDCirclesHullToACrossSection() {
    let e = eval_src("hull() { circle(1, $fn=32); translate([5,0]) circle(1, $fn=32); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > PI); // more than one circle's worth
}

#[test]
fn Hull__TwoDPointsInALineHullToNothing() {
    for flat in [
        "polygon([[0,0],[5,7],[10,14]]);",
        "polygon([[1,1],[1,1],[1,1]]);",
        "square(0);",
        "{ polygon([[0,0],[1,1],[2,2]]); polygon([[3,3],[4,4],[5,5]]); }",
    ] {
        let e = eval_src(&format!("square(5); hull() {flat}"));
        let mut area = 0.0;
        for b in &e.bodies {
            area += b.flat().area();
            for contour in b.flat().polygons() {
                assert!(contour.len() >= 3, "{flat}");
            }
        }
        assert_near!(area, 25.0, 1e-9);
        to_renderable_bodies(&e.bodies, 1.0);
        eval_src(&format!("linear_extrude(1) hull() {flat}"));
        eval_src(&format!("rotate_extrude() hull() {flat}"));
    }
    // A thin one is still a shape.
    assert!(eval_src("hull() polygon([[0,0],[5,7.001],[10,14]]);").bodies[0].flat().area() > 0.0);
}

#[test]
fn Hull__NoChildrenIsEmpty() {
    let e = eval_src("hull();");
    assert!(e.bodies.is_empty());
}

// -- minkowski ----------------------------------------------------------

#[test]
fn Minkowski__SumOfCubeAndSphereGrowsEachDimensionByRadius() {
    let e = eval_src("minkowski() { cube(2, center=true); sphere(r=1, $fn=16); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let bbox = e.bodies[0].solid().bounding_box();
    // cube(2, center) spans [-1,1]; +sphere(r=1) should pad every side by ~1.
    assert_near!(bbox.min.x, -2.0, 0.05);
    assert_near!(bbox.max.x, 2.0, 0.05);
}

#[test]
fn Minkowski__SingleChildPassesThroughUnchanged() {
    let e = eval_src("minkowski() { cube(2, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

// -- linear_extrude -----------------------------------------------------

#[test]
fn LinearExtrude__StraightExtrudeVolumeMatchesAreaTimesHeight() {
    let e = eval_src("linear_extrude(height=5) square([2,3]);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_near!(e.bodies[0].solid().volume(), 2.0 * 3.0 * 5.0, 1e-6);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.z, 0.0, 1e-9);
    assert_near!(bbox.max.z, 5.0, 1e-9);
}

#[test]
fn LinearExtrude__CenterTrueStraddlesZEqualsZero() {
    let e = eval_src("linear_extrude(height=4, center=true) square(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.z, -2.0, 1e-9);
    assert_near!(bbox.max.z, 2.0, 1e-9);
}

#[test]
fn LinearExtrude__ScaleShrinksTheTopFace() {
    let e = eval_src("linear_extrude(height=10, scale=0) square(2, center=true);");
    assert!(e.bodies[0].body.is_some());
    // A cone-shaped extrude (scale to a point) has 1/3 the volume of the
    // equivalent straight extrude (pyramid volume formula).
    let straight = 2.0 * 2.0 * 10.0;
    assert_near!(e.bodies[0].solid().volume(), straight / 3.0, straight * 0.02);
}

// linear_extrude's `v`, and its argument checks, as upstream's
// LinearExtrudeNode has them; each case below matched OpenSCAD 2026.02's
// bounding box and volume. `v` was ignored here before.

struct Extruded {
    bounds: Box3,
    volume: f64,
    msgs: Vec<String>,
}
fn linear_extrude(args: &str) -> Extruded {
    let e = eval_src(&format!("linear_extrude({args}) translate([5,0]) square([4,2]);"));
    let body = e.bodies.first().and_then(|b| b.body.clone()).unwrap_or_default();
    Extruded { bounds: body.bounding_box(), volume: body.volume(), msgs: e.messages() }
}

#[test]
fn LinearExtrude__VAloneIsTheWholeExtrusion() {
    let r = linear_extrude("v=[1,0,1]");  // length |v|, leaning +X
    assert_near!(r.bounds.max.x, 10.0, 1e-6);
    assert_near!(r.bounds.max.z, 1.0, 1e-6);
    assert_near!(r.volume, 8.0, 1e-6);
}

#[test]
fn LinearExtrude__HeightWithVSetsOnlyTheDirection() {
    let r = linear_extrude("v=[1,1,1], height=10");
    let side = 10.0 / 3.0_f64.sqrt();
    assert_near!(r.bounds.max.x, 9.0 + side, 1e-3);
    assert_near!(r.bounds.max.y, 2.0 + side, 1e-3);
    assert_near!(r.bounds.max.z, side, 1e-3);
}

#[test]
fn LinearExtrude__CenteringShiftsByHalfOfV() {
    let r = linear_extrude("v=[2,3,10], center=true");
    assert_near!(r.bounds.min.x, 4.0, 1e-6);
    assert_near!(r.bounds.max.x, 10.0, 1e-6);
    assert_near!(r.bounds.min.y, -1.5, 1e-6);
    assert_near!(r.bounds.min.z, -5.0, 1e-6);
}

#[test]
fn LinearExtrude__DownwardVExtrudesNothing() {
    assert_eq!(linear_extrude("v=[0,0,-1]").volume, 0.0);
}

#[test]
fn LinearExtrude__OnlyARealBooleanCenters() {
    assert_near!(linear_extrude("height=10, center=\"yes\"").bounds.min.z, 0.0, 1e-6);
    assert_near!(linear_extrude("height=10, center=true").bounds.min.z, -5.0, 1e-6);
}

#[test]
fn LinearExtrude__BadArgumentsWarnAndFallBack() {
    let h = linear_extrude("height=\"a\"");
    assert_near!(h.bounds.max.z, 100.0, 1e-6);
    assert_eq!(h.msgs.len(), 1);
    assert!(h.msgs[0].starts_with("ERROR: height when specified should be a number"));

    let v = linear_extrude("v=[1,2]");
    assert_near!(v.bounds.max.z, 1.0, 1e-6);
    assert_eq!(v.msgs.len(), 1);
    assert!(v.msgs[0].starts_with("ERROR: v when specified should be a 3d vector"));

    let s = linear_extrude("height=10, scale=\"x\"");
    assert_near!(s.volume, 80.0, 1e-6);
    assert_eq!(s.msgs.len(), 1);
    assert!(s.msgs[0].starts_with("WARNING: linear_extrude(..., scale=\"x\") could not be converted"));
}

#[test]
fn LinearExtrude__BadSlicesWarnAndLeaveTheCountToTheDiscretizer() {
    // OpenSCAD 2026.11-RC1's own warnings; both still make the one-slice
    // box (8 vertices, 12 triangles in its OFF export).
    for (arg, warning) in [
        ("slices=\"a\"", "WARNING: linear_extrude(..., slices=\"a\") Invalid type: expected number, found string"),
        ("slices=1/0", "WARNING: linear_extrude(..., slices=inf) argument cannot be infinite or nan"),
    ] {
        let e = eval_src(&format!("linear_extrude(height=10, {arg}) square(1);"));
        let log = e.messages();
        assert_eq!(log.len(), 1);
        assert!(log[0].starts_with(warning));
        assert_eq!(e.bodies.len(), 1);
        assert_eq!(e.bodies[0].solid().num_vert(), 8);
        assert_near!(e.bodies[0].solid().volume(), 10.0, 1e-9);
    }
}

// As OpenSCAD 2026.11-RC1, in volume and vertex for vertex: each axis by itself, twisted (51.633
// before) or not (a mesh with open edges before).
#[test]
fn LinearExtrude__ANegativeScaleCountsAsZero() {
    let body = |args: &str| {
        eval_src(&format!("linear_extrude(height=10, {args}) square(4);")).bodies.remove(0).body.unwrap()
    };
    assert_near!(body("scale=-1, twist=40").volume(), 53.4057, 1e-3);
    assert_near!(body("scale=[1,-1]").volume(), 80.0, 1e-6);
    assert_eq!(body("scale=[1,-1]").num_vert(), 51);
    for (below, zero) in [
        ("scale=[1,-1]", "scale=[1,0]"),
        ("scale=[-2,1]", "scale=[0,1]"),
        ("scale=[-1,-2]", "scale=0"),
        ("scale=-1, twist=40", "scale=0, twist=40"),
        ("scale=[-.5,2], twist=90", "scale=[0,2], twist=90"),
    ] {
        assert_near!(body(below).volume(), body(zero).volume(), 1e-9);
        assert_eq!(body(below).num_tri(), body(zero).num_tri(), "{below}");
    }
}

#[test]
fn LinearExtrude__ArgumentsArePositionalInUpstreamsOrder() {
    // height, v, scale, center, twist, slices, segments
    assert_near!(linear_extrude("10, [1,0,1]").bounds.max.x, 9.0 + 10.0 / 2.0_f64.sqrt(), 1e-3);
    assert_near!(linear_extrude("10, undef, 0.5").volume, 46.67, 0.01);
    assert_near!(linear_extrude("10, undef, 1, true").bounds.min.z, -5.0, 1e-6);
    assert_near!(linear_extrude("10, undef, 1, false, 90").bounds.min.y, -9.0, 1e-6);
    assert_near!(linear_extrude("10, undef, 1, false, 90, 2").volume, 81.62, 0.01);
}

// -- rotate_extrude -----------------------------------------------------

#[test]
fn RotateExtrude__FullRevolveOfASquareMatchesPappusTheorem() {
    // A 1x1 square spanning x in [3,4] (centroid at x=3.5), revolved 360
    // degrees around the Z axis, forms a square-profile ring -- Pappus's
    // centroid theorem gives its volume exactly for any planar
    // cross-section (not just circular ones): 2*pi*R_centroid*Area.
    let e = eval_src("rotate_extrude($fn=200) translate([3,-0.5]) square(1);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let analytic = 2.0 * PI * 3.5 * 1.0; // R_centroid=3.5, area=1
    assert_near!(e.bodies[0].solid().volume(), analytic, analytic * 0.01);
}

// The sweep runs from `start` through start + angle, as upstream's
// RotateExtrudeNode has it; start was ignored here until this was checked
// against OpenSCAD 2026.02 (every case below matched it bounding box for
// bounding box).

fn rotate_extrude_says(args: &str) -> (Box3, Vec<String>) {
    let e = eval_src(&format!("rotate_extrude({args}) translate([10,0]) square(2);"));
    assert_eq!(e.bodies.len(), 1);
    (e.bodies[0].solid().bounding_box(), e.messages())
}
fn rotate_extrude_box(args: &str) -> Box3 {
    rotate_extrude_says(args).0
}

#[test]
fn RotateExtrude__StartTurnsWhereTheSweepBegins() {
    let b = rotate_extrude_box("angle=90, start=90");  // the +Y/-X quadrant
    assert_near!(b.min.x, -12.0, 1e-6);
    assert_near!(b.max.x, 0.0, 1e-6);
    assert_near!(b.min.y, 0.0, 1e-6);
    let neg = rotate_extrude_box("angle=-90, start=90");  // sweeps back to +X
    assert_near!(neg.min.x, 0.0, 1e-6);
    assert_near!(neg.min.y, 0.0, 1e-6);
    assert_near!(neg.max.y, 12.0, 1e-6);
}

#[test]
fn RotateExtrude__AFullTurnWithNoAngleStartsOnMinusXAndSaysItWillChange() {
    let (b, msgs) = rotate_extrude_says("$fn=5");  // a pentagon: the start shows
    assert_near!(b.min.x, -12.0, 1e-6);
    assert_near!(b.max.x, 12.0 * (PI / 5.0).cos(), 1e-3);
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].starts_with("DEPRECATED: In future releases, rotational extrusion without \"angle\""));
    // Given an angle or a start, it starts where told and says nothing.
    for args in ["angle=360, $fn=5", "start=0, $fn=5"] {
        let (b, msgs) = rotate_extrude_says(args);
        assert_near!(b.max.x, 12.0, 1e-6);
        assert!(msgs.is_empty());
    }
}

#[test]
fn RotateExtrude__StartIsTheSecondPositionalArgument() {
    assert_near!(rotate_extrude_box("90, 90").min.x, -12.0, 1e-6);  // angle, start
}

#[test]
fn RotateExtrude__AnAngleOutsideAFullTurnIsAFullTurn() {
    for a in ["angle=400", "angle=-400", "angle=-360"] {
        let b = rotate_extrude_box(a);
        assert_near!(b.min.x, -12.0, 1e-3);
        assert_near!(b.max.x, 12.0, 1e-3);
    }
}

// -- projection -----------------------------------------------------------

#[test]
fn Projection__NonCutProjectsFullSilhouette() {
    let e = eval_src("projection() cube([2,3,4]);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 2.0 * 3.0, 1e-6);
}

#[test]
fn Projection__CutSlicesAtZEqualsZero() {
    let e = eval_src("projection(cut=true) translate([0,0,-2]) cube([2,3,4], center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    // cube spans z in [-4,0]; a cut at z=0 grazes the top face exactly, so
    // the slice is either the full 2x3 cross-section or empty depending on
    // exact-boundary handling -- assert it's one of those two, not garbage.
    let area = e.bodies[0].flat().area();
    assert!(area < 1e-6 || (area - 6.0).abs() < 1e-6);
}

// One polyhedron holding two overlapping cube shells, as a self-overlapping
// mesh like a tightly wound rope spool is (BelfrySCAD #831). Its slice is
// the union of the two squares, as OpenSCAD fills it -- not the two squares
// with their overlap cut out.
#[test]
fn Projection__CutFillsWhereAPolyhedronOverlapsItself() {
    let e = eval_src(
        "function box(o) = [for (z=[-1,1], y=[0,2], x=[0,2]) [x+o, y, z]];f = [[0,1,3,2],[4,6,7,5],[0,4,5,1],[2,3,7,6],[0,2,6,4],[1,5,7,3]];projection(cut=true) polyhedron(concat(box(0), box(1)),    concat([for (q=f) [for (i=q) i]], [for (q=f) [for (i=q) i+8]]));");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 6.0, 1e-6);
}

// A `#` operand is drawn again as a ghost and a `%` body is drawn but not
// modelled; neither may reach the operation. Both leaked into projection()
// and every 2D-consuming operation (BelfrySCAD #866): the ghost refilled
// the cut-away corner and the `%` cube added its square.
#[test]
fn Projection__ModifierGhostsAreNotProjected() {
    for src in [
        "projection() difference() { cube([4,4,1]); #translate([-1,-1,-1]) cube(3); }",
        "projection() union() { difference() { cube([4,4,1]); #translate([-1,-1,-1]) cube(3); }  %translate([10,0,0]) cube(1); }",
    ] {
        let e = eval_src(src);
        let area: f64 = e.bodies.iter().filter_map(|b| b.section.as_ref()).map(|s| s.area()).sum();
        assert_near!(area, 12.0, 1e-6);
    }
}

#[test]
fn LinearExtrude__ModifierGhostsAreNotExtruded() {
    let e = eval_src("linear_extrude(1) difference() { square(4); #translate([-1,-1]) square(3); }");
    let volume: f64 = e.bodies.iter().filter_map(|b| b.body.as_ref()).map(|b| b.volume()).sum();
    assert_near!(volume, 12.0, 1e-6);
}

// -- offset -----------------------------------------------------------------

#[test]
fn Offset__RoundGrowsAreaBySquarePerimeterPlusCircleCorners() {
    let e = eval_src("offset(r=1, $fn=64) square(4, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    // A round outward offset by r of a WxW square is a rounded square:
    // area = W^2 + 4*W*r + pi*r^2 (side strips + 4 quarter-circle corners).
    let analytic = 4.0 * 4.0 + 4.0 * 4.0 * 1.0 + PI * 1.0 * 1.0;
    assert_near!(e.bodies[0].flat().area(), analytic, analytic * 0.01);
}

#[test]
fn Offset__DeltaGrowsAreaTowardTheExactRectangleBound() {
    // A WxW square offset outward by delta grows toward (but, per
    // Manifold's own JoinType::Square corner treatment, not quite all the
    // way to) the sharp-cornered (W+2*delta)^2 bound -- some corner area is
    // trimmed at 90-degree joins. Assert growth direction/magnitude rather
    // than an exact figure that depends on JoinType::Square's own corner
    // formula.
    let e = eval_src("offset(delta=1) square(4, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let area = e.bodies[0].flat().area();
    assert!(area > 16.0);
    assert!(area <= 36.0);
    assert_near!(area, 36.0, 1.0); // within a small corner-trim allowance
}

#[test]
fn Offset__NegativeDeltaShrinksTheSquare() {
    let e = eval_src("offset(delta=-1) square(4, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 2.0 * 2.0, 1e-6);
}

// An offset's vertices sit where a boolean would put them, so a shape and
// a boolean's copy of its edge meet exactly. Offset used to snap to 1e-8
// and booleans to 2^-27, leaving cracks ~5e-9 wide (BelfrySCAD#1210).
#[test]
fn Offset__VerticesSitOnTheBooleanGrid() {
    let plain = eval_src("offset(1/3) square(10);");
    let unioned = eval_src("union() { offset(1/3) square(10); square(1); }");
    assert!(plain.bodies[0].section.is_some());
    assert!(unioned.bodies[0].section.is_some());
    let a = plain.bodies[0].flat().polygons();
    let b = unioned.bodies[0].flat().polygons();
    assert_eq!(a.len(), 1);
    assert_eq!(b.len(), 1);
    let sorted = |c: &SimplePolygon| {
        let mut points: Vec<(f64, f64)> = c.iter().map(|p| (p.x, p.y)).collect();
        points.sort_by(|a, b| a.partial_cmp(b).unwrap());
        points
    };
    assert_eq!(sorted(&a[0]), sorted(&b[0]));
}

// `r` owns position 0, so offset(2) == offset(r=2). It used to be
// named-only, making a bare offset(2) a silent no-op.
#[test]
fn Offset__FirstPositionalArgumentIsRadius() {
    let positional = eval_src("offset(1, $fn=64) square(4, center=true);");
    let named = eval_src("offset(r=1, $fn=64) square(4, center=true);");
    assert!(positional.bodies[0].section.is_some());
    assert_near!(positional.bodies[0].flat().area(), named.bodies[0].flat().area(), 1e-9);
    assert!(positional.bodies[0].flat().area() > 16.0);
}

// A bare offset() is offset(r=1), NOT a pass-through -- the reference
// initialises its delta to 1 with a round join and only overwrites it from
// an argument. Verified against OpenSCAD 2022.08.22, where offset() and
// offset(r=1) produce identical geometry.
#[test]
fn Offset__NoRadiusOrDeltaDefaultsToRadiusOne() {
    let bare = eval_src("offset() square(4, center=true);");
    let explicit_r = eval_src("offset(r=1) square(4, center=true);");
    assert_eq!(bare.bodies.len(), 1);
    assert!(bare.bodies[0].section.is_some());
    assert_near!(bare.bodies[0].flat().area(), explicit_r.bodies[0].flat().area(), 1e-9);
    assert!(bare.bodies[0].flat().area() > 16.0); // grew, rather than passing through
}

// -- roof -----------------------------------------------------------------

#[test]
fn Roof__SquareBaseProducesAPyramid() {
    // A square's straight-skeleton roof is an exact pyramid (Tier 1
    // qualifies: single stable contour, symmetric collapse to a point).
    let e = eval_src("roof() square(4, center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    // Pyramid volume = 1/3 * base_area * height; height = half the side (45
    // degree mitered roof pitch) = 2.
    let analytic = (4.0 * 4.0) * 2.0 / 3.0;
    assert_near!(e.bodies[0].solid().volume(), analytic, analytic * 0.02);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.z, 2.0, 1e-3);
}

#[test]
fn Roof__RectangleProducesARidgeNotAPoint() {
    let e = eval_src("roof() square([8,4], center=true);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert!(e.bodies[0].solid().volume() > 0.0);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.z, 2.0, 1e-3); // collapse distance = half the short side
}

#[test]
fn Roof__EmptyInputProducesNoGeometry() {
    let e = eval_src("roof();");
    assert!(e.bodies.is_empty());
}

// -- method="straight": the straight-skeleton roof. Expected volumes and
// heights are OpenSCAD 2026.02.01's (--enable=roof), read from its OFF
// output; the shapes with integer corners have exact rational volumes.

struct RoofResult {
    volume: f64,
    height: f64,
    status: MeshError,
    /// roof area / (floor area * sqrt 2) - 1: 0 if every face rises at 45 degrees
    slope_error: f64,
}
fn roof(shape: &str, method: &str) -> RoofResult {
    let e = eval_src(&format!("roof(method=\"{method}\") {shape}"));
    assert_eq!(e.bodies.len(), 1);
    let m = e.bodies[0].solid();
    let mesh = m.get_mesh_gl64(-1);
    let (mut floor_area, mut roof_area) = (0.0, 0.0);
    for t in mesh.tri_verts.chunks_exact(3) {
        let p = [0, 1, 2].map(|k| mesh.get_vert_pos(t[k] as usize)).map(|p| Vec3::new(p[0], p[1], p[2]));
        let area = length(cross(p[1] - p[0], p[2] - p[0])) / 2.0;
        *if p.iter().all(|p| p.z == 0.0) { &mut floor_area } else { &mut roof_area } += area;
    }
    RoofResult {
        volume: m.volume(),
        height: m.bounding_box().max.z,
        status: m.status(),
        slope_error: roof_area / (floor_area * 2.0_f64.sqrt()) - 1.0,
    }
}
fn straight_roof(shape: &str) -> RoofResult {
    roof(shape, "straight")
}
fn expect_roof(shape: &str, volume: f64, height: f64, tol: f64) {
    let r = straight_roof(shape);
    assert_eq!(r.status, MeshError::NoError, "{shape}");
    assert_near!(r.volume, volume, tol * volume.max(1.0));
    assert_near!(r.height, height, tol.max(1e-9));
    assert_near!(r.slope_error, 0.0, 1e-6); // vertices a hair apart are merged
}

#[test]
fn Roof__StraightAgreesWithVoronoiOnConvexShapes() {
    // Without reflex corners both roofs are the lower envelope of the
    // edges' 45-degree planes.
    let straight = eval_src("roof(method=\"straight\") square(4, center=true);");
    let voronoi = eval_src("roof() square(4, center=true);");
    assert!(straight.bodies[0].body.is_some());
    assert_near!(straight.bodies[0].solid().volume(), voronoi.bodies[0].solid().volume(), 1e-9);
}

// At a reflex corner the Voronoi roof is a cone; the straight skeleton's
// faces just meet along the corner's bisector, lower. (These failed while
// method="straight" built the Voronoi roof: 9.424 / 1.172 for the L.)
#[test]
fn Roof__StraightLShapeMatchesReference() {
    expect_roof("polygon([[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]);", 28.0 / 3.0, 1.0, 1e-9);
}

#[test]
fn Roof__StraightUShapeMatchesReference() {
    expect_roof("polygon([[0,0],[6,0],[6,6],[4,6],[4,2],[2,2],[2,6],[0,6]]);", 40.0 / 3.0, 1.0, 1e-9);
}

#[test]
fn Roof__StraightCrossMatchesReference() {
    expect_roof("union(){square([10,2],center=true); square([2,10],center=true);}", 52.0 / 3.0, 1.0, 1e-9);
}

#[test]
fn Roof__StraightTenPointStarMatchesReference() {
    expect_roof("polygon([for(i=[0:9]) (i%2?2:5)*[cos(36*i),sin(36*i)]]);", 16.082266, 1.64165, 1e-5);
}

#[test]
fn Roof__StraightFrameWithAHoleMatchesReference() {
    // Each hole corner meets an outline corner head on (a vertex event).
    expect_roof("difference(){square(10,center=true); square(4,center=true);}", 63.0, 1.5, 1e-9);
    expect_roof("difference(){square(10,center=true); translate([1,0.5]) square(3,center=true);}", 4003.0 / 48.0, 2.25, 1e-9);
}

#[test]
fn Roof__StraightCombMatchesReference() {
    // Teeth of equal width: many simultaneous events along one line.
    expect_roof("union(){square([11,2]); for(i=[0:5]) translate([2*i,0]) square([1,6]);}", 49.0 / 3.0, 1.0, 1e-9);
}

#[test]
fn Roof__StraightDegenerateShapesMatchReference() {
    expect_roof("square([8,4], center=true);", 80.0 / 3.0, 2.0, 1e-9);                                          // a ridge
    expect_roof("union(){translate([-5,0]) square([10,2]); translate([-1,-6]) square([2,6]);}", 46.0 / 3.0, 1.0, 1e-9); // T: all at once
    expect_roof("polygon([[0,0],[2,0],[2,2],[4,2],[4,0],[6,0],[6,6],[4,6],[4,4],[2,4],[2,6],[0,6]]);", 40.0 / 3.0, 1.0, 1e-9);
    expect_roof("difference(){square(14); for(i=[0:3],j=[0:3]) translate([1.5+3*i,1+3*j]) square(2);}", 271.0 / 6.0, 1.0, 1e-9);
    expect_roof("polygon(concat([[0,0],[10,0]], [for(i=[0:4]) each [[10-2*i,2*i+2],[8-2*i,2*i+2]]]));", 56.0, 3.0, 1e-9);
    // Collinear corners, as Clipper often leaves them.
    expect_roof("polygon([[0,0],[2,0],[4,0],[6,0],[6,3],[6,4],[3,4],[0,4],[0,2]]);", 56.0 / 3.0, 2.0, 1e-9);
}

#[test]
fn Roof__StraightTwoDisjointSquaresProduceTwoPyramids() {
    expect_roof("{square(3, center=true); translate([8,0]) square(3, center=true);}", 9.0, 1.5, 1e-9);
}

#[test]
fn Roof__StraightRandomPolygonWithAHoleMatchesReference() {
    expect_roof("difference(){ polygon([[7.889, 0.054], [6.592, 1.825], [8.181, 4.972], [5.771, 6.144], [3.986, 7.827], [1.928, 9.003], [-0.453, 6.393], [-2.012, 5.747], [-3.501, 4.918], [-6.839, 5.452], [-8.209, 3.447], [-8.971, 1.226], [-8.122, -1.211], [-8.0, -3.437], [-7.567, -6.242], [-4.35, -6.311], [-3.145, -9.164], [-0.67, -8.491], [1.503, -7.027], [4.462, -8.48], [5.534, -5.781], [6.912, -4.089], [6.528, -1.754]]); translate([0.42,1.81]) circle(0.56,$fn=4); }", 357.75343, 4.71365, 1e-5);
}

// Two pieces of a union can come back from Clipper as separate outlines
// sharing an edge a hairline apart; they must be roofed as one. (The
// reference agrees: 1.2839 / 0.6530.)
#[test]
fn Roof__StraightJoinsUnionPiecesThatShareAnEdge() {
    expect_roof("union(){polygon([[5.666, 2.389], [3.728, 7.665], [1.629, 8.325]]); polygon([[7.789, 3.576], [2.125, 9.3], [8.018, 2.482]]);}", 1.283895, 0.65303, 1e-5);
}

#[test]
fn Roof__StraightHandlesThousandsOfVertices() {
    // Nearly simultaneous collapse at the centre of a fine circle.
    let r = straight_roof("circle(10, $fn=2000);");
    assert_eq!(r.status, MeshError::NoError);
    // The apex sits where a thousand near-simultaneous events meet, so it
    // is only as exact as the outline's corners.
    assert_near!(r.height, 10.0 * (PI / 2000.0).cos(), 1e-5);
    // Same accuracy for the slope: x86 lands at 1.01e-6, arm64 just under 1e-6.
    assert_near!(r.slope_error, 0, 1e-5);
    let g = straight_roof("polygon([for(i=[0:1999]) (i%4<2?10:9)*[cos(i*0.18),sin(i*0.18)]]);");
    assert_eq!(g.status, MeshError::NoError);
    assert_near!(g.height, 9, 1e-4);
    assert_near!(g.slope_error, 0, 1e-5);
}

// -- method="voronoi" over unions of pieces that touch along edges. These
// all gave no roof at all before: Clipper returns the pieces as outlines a
// hairline apart, which on the grid overlap or cross, and Boost's Voronoi
// builder needs segments that meet only at their ends.

fn expect_voronoi_roof(shape: &str, volume: f64, height: f64, tol: f64) {
    let r = roof(shape, "voronoi");
    assert_eq!(r.status, MeshError::NoError, "{shape}");
    assert_near!(r.volume, volume, tol * volume);
    assert_near!(r.height, height, tol);
}

// Four triangles sharing edges. The reference agrees: 23.67785 / 2.39894.
#[test]
fn Roof__VoronoiJoinsTrianglesThatShareEdges() {
    expect_voronoi_roof("union() { polygon([[2.764760357, 4.118581106], [5.901400476, 6.372929785], [8.606126287, 1.988496895]]); polygon([[5.901400476, 6.372929785], [8.606126287, 1.988496895], [11.028736411, 6.50946765]]); polygon([[8.606126287, 1.988496895], [2.764760357, 4.118581106], [4.975336337, 1.106200614]]); polygon([[8.606126287, 1.988496895], [2.764760357, 4.118581106], [6.985603416, 6.618989998]]); }",
                      23.677855, 2.39894, 1e-5);
}

// Rotated rectangles sharing (parts of) edges. OpenSCAD 2026.02.01 draws
// nothing for it; the volume is the integral of the distance to the outline
// to within the faceting of the cones (170.68 numerically).
#[test]
fn Roof__VoronoiJoinsRotatedRectanglesThatShareEdges() {
    expect_voronoi_roof("union() { polygon([[-3.369828352, 0.413896268], [-7.46233132, 4.010047378], [-11.05848243, -0.08245559], [-6.965979462, -3.6786067]]); polygon([[-4.919727978, -5.476682255], [-9.012230946, -1.880531145], [-14.406457611, -8.019285597], [-10.313954643, -11.615436707]]); polygon([[6.613253139, -4.732154468], [0.474498687, 0.662072197], [-4.919727978, -5.476682255], [1.219026474, -10.87090892]]); polygon([[10.457580178, -4.483978539], [8.411328694, -2.685902984], [6.613253139, -4.732154468], [8.659504623, -6.530230023]]); }",
                      170.76468, 4.08601, 1e-5);
}

// Here the outline as Clipper leaves it crosses itself on the grid, and the
// Voronoi builder never finished, allocating until the process was killed
// (tens of gigabytes). (The integral of the distance to the outline is
// 221.3; the cones over corners meeting head on are faceted coarsely, as by
// the reference.)
#[test]
fn Roof__VoronoiRoofOfACrossingOutlineStaysBounded() {
    expect_voronoi_roof("union() { polygon([[8.304902057, -8.407695464], [0.596294574, -9.683488249], [1.872087359, -17.392095732], [9.580694842, -16.116302947]]); polygon([[14.737716755, 0.576704804], [7.029109272, -0.699087981], [8.304902057, -8.407695464], [16.01350954, -7.131902679]]); polygon([[8.304902057, -8.407695464], [-3.258009167, -10.321384641], [-2.620112775, -14.175688383], [8.94279845, -12.261999205]]); polygon([[2.536909139, 2.517319368], [-1.317394603, 1.879422976], [0.596294574, -9.683488249], [4.450598316, -9.045591856]]); }",
                      222.74776, 3.90673, 1e-5);
}

// A staircase of triangles. Outside it, two of its edges are all but
// parallel, so their Voronoi bisectors meet some 10^12 away; that vertex,
// used by no facet, stretched the bounding box Manifold sizes its tolerance
// by, and its cleanup collapsed the whole roof to nothing. (The integral of
// the distance to the outline is 78.02.)
#[test]
fn Roof__VoronoiRoofIgnoresFarVoronoiVertices() {
    expect_voronoi_roof("union() { polygon([[-1.015413575, -0.344245093], [-1.006343725, -5.505019653], [4.154430835, -5.495949802]]); polygon([[-1.015413575, -0.344245093], [4.154430835, -5.495949802], [4.145360985, -0.335175242]]); polygon([[-1.006343725, -5.505019653], [4.163500685, -10.656724363], [4.154430835, -5.495949802]]); polygon([[4.154430835, -5.495949802], [4.163500685, -10.656724363], [9.324275246, -10.647654512]]); polygon([[4.163500685, -10.656724363], [9.333345096, -15.808429072], [9.324275246, -10.647654512]]); polygon([[-6.176188135, -0.353314943], [-1.006343725, -5.505019653], [-1.015413575, -0.344245093]]); }",
                      78.047622, 3.02312, 1e-5);
}

// Axis-aligned rectangles: a clean outline, but rounded to the grid four
// sites are all but equidistant at one point, and Boost's builder leaves a
// cell with no finite edges. Turned a little, it is rounded differently.
// OpenSCAD 2026.02.01 draws nothing here either; the integral of the
// distance to the outline is 1.348 (the faceted cone sits a little above).
#[test]
fn Roof__VoronoiRetriesWhereTheBuilderFails() {
    expect_voronoi_roof("union() { polygon([[0.7, -0.7], [2.1, -0.7], [2.1, 0.0], [0.7, 0.0]]); polygon([[2.1, -0.7], [2.8, -0.7], [2.8, 0.7], [2.1, 0.7]]); polygon([[2.8, -1.4], [4.2, -1.4], [4.2, 0.7], [2.8, 0.7]]); }",
                      1.3513906, 0.820101, 1e-5);
}

// A step far shorter than the edges beside it: outside the outline, the curve between its corner and
// the edge across it is 10^5 times as long as the outline, and was cut into pieces all the same.
#[test]
fn Roof__VoronoiRoofOverATinyStepStaysBounded() {
    expect_voronoi_roof("polygon([[0,0],[500,0],[500,.0012],[1000,.0012],[1000,1000],[0,1000]]);", 1.66666e8, 500.0, 1e-3);
    // Two squares a hairline apart: 2 (1000 500^2/4 - 500^3/12).
    let two = 2.0 * 500.0 * 500.0 / 4.0 * (1000.0 - 500.0 / 3.0);
    expect_voronoi_roof("union() { square([500,1000]); translate([500.0012,.0012]) square([500,1000]); }", two, 250.0, 1e-3);
}

// An outline touching itself at a point on one of its straight sides: each drew nothing, as the point
// was a corner on one side of the touch only. The volumes are the integral of the distance to the
// outline, on a grid.
#[test]
fn Roof__VoronoiRoofOfAnOutlineTouchingItself() {
    // A square hole pinching off the tip of a diamond.
    expect_voronoi_roof("difference() { circle(10,$fn=4); translate([8.5,-.5]) square(1); }", 469.020, 7.07107, 1e-4);
    // Four of them.
    expect_voronoi_roof("difference() { circle(10,$fn=4); for (i=[0:3]) rotate(i*90) translate([9,0]) square(1,center=true); }", 461.867, 7.07107, 2e-4);
    // One triangle's tip against another's side.
    expect_voronoi_roof("union() { polygon([[8,0],[2,5],[6,5]]); polygon([[3,5],[2,8],[8,6]]); }", 6.80221, 1.16310, 1e-5);
}

// The corners of holes against the outline were collisions before the front had moved, and it could
// lose its way.
#[test]
fn Roof__StraightRoofOfHolesTouchingTheOutline() {
    expect_roof("difference() { circle(10,$fn=4); for (i=[0:3]) rotate(i*90) translate([9,0]) square(1,center=true); }", 461.552404, 7.0710678, 1e-6);
    // Corners of the hole and the outline in one place.
    expect_roof("difference() { square(10); polygon([[10,1],[9,9],[9,0]]); polygon([[3,7],[4,0],[6,4]]); }", 69.398916, 2.636039, 1e-6);
    // Holes touching a side with a corner: the floor under them must not be filled in either.
    expect_roof("difference() { square(10); polygon([[7,5],[0,7],[9,8]]); translate([4,9]) square([2,1]); }", 78.824202, 3.0098076, 1e-6);
}

// Near-degenerate outlines. The volumes are the integral of the distance to
// the outline (of the 45-degree planes for method="straight"), on a grid.

// The left side turns by a hair at [0,100], so the inside of the cone over
// that corner is a sliver 0.0022 wide. It was taken for the outside, where the
// curves run 10^5 times as far, and the roof never ended, eating memory.
#[test]
fn Roof__VoronoiRoofOfANearlyStraightCornerStaysBounded() {
    expect_voronoi_roof("polygon([[100-0.0004,100],[100,300],[40,300],[-0.0022,200],[0,100],[0,0]]);", 462724.3, 50.00088, 1e-5);
}

// Two triangles that meet along a hairline drew nothing, as cracks between
// them were left when the outline had been welded once. As one triangle with
// two sides of 400 its roof is 80000 r / 3 high up to r = 400 - 200 sqrt 2.
// The other method raised it over half of the floor only.
#[test]
fn Roof__RoofOverPiecesAHairApart() {
    let two = "difference() { polygon([[400,800-700*pow(2,-20)],[0,800],[0,400]]); polygon([[0,800-700*pow(2,-20)],[400,400],[800,0]]); }";
    let r = 400.0 - 200.0 * 2f64.sqrt();
    expect_voronoi_roof(two, 80000.0 * r / 3.0, r, 1e-3);
    expect_roof(two, 80000.0 * r / 3.0, r, 1e-3);
}

// This gave up: "straight skeleton did not converge".
#[test]
fn Roof__StraightRoofIsTriedAgainTurnedALittle() {
    expect_roof("polygon([[500,0],[500-1200*pow(2,-20),250+1200*pow(2,-20)],[-600*pow(2,-20),500-600*pow(2,-20)],[0,250],[500-1200*pow(2,-20),250],[750,750]]);", 2396434.0, 95.4914, 1e-4);
}

// Curves are cut into at most 2^12 pieces, whatever $fs asks for.
#[test]
fn Roof__VoronoiRoofOfAHugeOutlineStaysBounded() {
    expect_voronoi_roof("scale(1e7) polygon([[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]);", 9.424e21, 1.1716e7, 1e-3 * 1e7);
}

// Corners and edges a few steps of 2^-20 from meeting, crossing or lining up.
// The volumes are integrals over the outline: of the distance to it, and of
// its area as it shrinks by mitred offsets. (The Voronoi roof is up to 0.1% too large here: a ridge
// between two reflex corners is drawn straight.)
#[test]
fn Roof__NearlyDegenerateOutlines() {
    for (outline, straight, voronoi) in [
        (
            "polygon([[500,500+1400*e],[750,250-1400*e],[250,750],[-700*e,750]]); polygon([[500,500],[750,250],[0,750]]);",
            918903.0,
            929009.0,
        ),
        (
            "polygon([[1000+2*e,0],[0,1000+2*e],[500,1000],[0,500+2*e],[0,1000]]);",
            6101942.0,
            6101942.0,
        ),
        (
            "polygon([[800,1200],[-e,0],[0,400]]); polygon([[1600,400],[0,1200],[1600,800],[0,800],[0,400+4*e]]);",
            47972165.0,
            48272986.0,
        ),
        (
            "polygon([[5,5],[0,4],[0,5],[1,5-4*e]]); polygon([[1,5],[4,4],[2,5]]);",
            0.38086,
            0.383223,
        ),
        (
            "difference() { polygon([[0,-e],[1,1],[e,1]]); polygon([[0,4*e],[2,0],[1,1],[-2*e,0]]); }",
            0.0488155,
            0.0488155,
        ),
        (
            "polygon([[2,3],[1,1],[0,0],[3,3+3*e]]); polygon([[2,0],[2+4*e,3],[1,3+4*e],[3-3*e,0],[1+4*e,2]]);",
            0.2528,
            0.254298,
        ),
    ] {
        for (method, expected) in [("straight", straight), ("voronoi", voronoi)] {
            let e = eval_src(&format!("e=pow(2,-20); roof(method=\"{method}\") {{{outline}}}"));
            assert_eq!(e.bodies.len(), 1, "{outline}");
            let volume = e.bodies[0].solid().volume();
            assert!((volume / expected - 1.0).abs() < 2e-3, "{method} {volume} {outline}");
        }
    }
}

// The events of this one never end, however it is turned. Should it be drawn some day, then right:
// the volume is the integral of the outline's area as it shrinks.
#[test]
fn Roof__StraightRoofIsRightOrSaysThatItIsNot() {
    let e = eval_src(
        "roof(method=\"straight\") polygon([[1+3*pow(2,-20),3],[2,3],[2+4*pow(2,-20),2],[4,4],[3,2],[3,4],[1+4*pow(2,-20),4+3*pow(2,-20)]]);",
    );
    match e.bodies.first() {
        None => assert!(e.last_message().contains("roof: no roof could be made over this outline")),
        Some(b) => assert!((b.solid().volume() - 0.560248).abs() < 1e-3),
    }
}

// Thinner than the grid, so there is nothing to build on.
#[test]
fn Roof__WarnsWhereItDrawsNothing() {
    for method in ["voronoi", "straight"] {
        let e = eval_src(&format!("roof(method=\"{method}\") {{ square([1000, 1e-7]); }}"));
        assert!(e.bodies.is_empty());
        assert_eq!(e.messages().len(), 1);
        assert!(e.messages()[0].contains("roof: no roof could be made over this outline"));
        assert!(eval_src(&format!("roof(method=\"{method}\") square(0);")).messages().is_empty());
    }
}

#[test]
fn Roof__UnknownMethodWarnsAndFallsBackToVoronoi() {
    let e = eval_src("roof(method=\"bogus\") square(4, center=true);");
    let last_warning = e.last_message();
    assert!(last_warning.contains("Unknown roof method 'bogus'"));
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
}

// As OpenSCAD 2026.02.01: $fs then $fa clamped with the same warnings
// circle() gives, for either method, before the children's own output.
#[test]
fn Roof__TooSmallFaAndFsWarnBeforeChildren() {
    for method in ["voronoi", "straight"] {
        let e = eval_src(&format!("roof(method=\"{method}\", $fa=0, $fs=0) {{ echo(\"child\"); square(2); }}"));
        let messages = e.messages();
        assert_eq!(messages.len(), 3);
        assert!(messages[0].contains("$fs too small - clamping to 0.010000"));
        assert!(messages[1].contains("$fa too small - clamping to 0.010000"));
        assert!(messages[2].contains("child"));
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].solid().volume(), 4.0 / 3.0, 1e-9);
    }
}

// As OpenSCAD 2026.02.01: a non-string method is shown as str() shows it
// and warned about; undef is the default, silently.
#[test]
fn Roof__NonStringMethodWarnsAndUndefDoesNot() {
    let warnings = eval_src("roof(method=1.5) square(2); roof(method=undef) square(2);").messages();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Unknown roof method '1.5'. Using 'voronoi'."));
}

// -- General case (holes, multi-contour): the Voronoi-diagram construction
// (see roof.cpp's file header) handles these exactly, unlike a
// single-stable-contour-only straight-skeleton approximation would.

#[test]
fn Roof__TwoDisjointSquaresProduceTwoIndependentPyramids() {
    let e = eval_src("roof() { square(3, center=true); translate([8,0]) square(3, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    // Each 3x3 square pyramid has height 1.5 (half the side) and volume
    // 1/3 * 9 * 1.5 = 4.5; the two are far enough apart to not interact.
    assert_near!(e.bodies[0].solid().volume(), 2.0 * (9.0 * 1.5 / 3.0), 0.05);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, -1.5, 1e-6);
    assert_near!(bbox.max.x, 9.5, 1e-6);
    assert_near!(bbox.max.z, 1.5, 1e-3);
}

#[test]
fn Roof__SquareFrameWithAHoleIsWatertightAndShorterThanTheHolelessPyramid() {
    // A square frame (outer 10x10 minus a concentric 4x4 hole) -- this is
    // exactly the case a single-contour-only skeleton can't handle at all
    // (it has 2 contours, one a hole). The valley around the hole must
    // cap the roof well below the holeless pyramid's apex (height 5,
    // volume 100*5/3) and the result must still be a valid closed solid.
    let e = eval_src("roof() difference() { square(10, center=true); square(4, center=true); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    let bbox = e.bodies[0].solid().bounding_box();
    assert!(bbox.max.z < 5.0);
    assert!(bbox.max.z > 0.0);
    let holeless_pyramid_volume = 10.0 * 10.0 * 5.0 / 3.0;
    assert!(e.bodies[0].solid().volume() > 0.0);
    assert!(e.bodies[0].solid().volume() < holeless_pyramid_volume);
}

// -- builtins reached through a module reference --------------------------
//
// `e = module linear_extrude; e(...) ...;` runs the builtin through its own
// resolve function rather than the compiled wrap, and must build the same.

#[test]
fn ModuleRefBuiltins__WrappingBuiltinsBuildWhatADirectCallBuilds() {
    for (name, call) in [
        ("linear_extrude", "(height=2, twist=30, $fn=8) square(3);"),
        ("rotate_extrude", "($fn=16) translate([2, 0]) square(1);"),
        ("projection", "() cube(2);"),
        ("offset", "(r=1, $fn=12) square(2);"),
    ] {
        let direct = eval_src(&format!("{name}{call}"));
        let via_ref = eval_src(&format!("m = module {name};\nm{call}"));
        assert_eq!(direct.bodies.len(), 1);
        assert_eq!(via_ref.bodies.len(), 1);
        let (a, b) = (&direct.bodies[0], &via_ref.bodies[0]);
        if a.section.is_some() {
            assert!(b.section.is_some());
            assert!(a.flat().area() > 0.0);
            assert_near!(a.flat().area(), b.flat().area(), 1e-9);
            assert_eq!(a.flat().num_vert(), b.flat().num_vert());
        } else {
            assert!(a.body.is_some() && b.body.is_some());
            assert!(a.solid().volume() > 0.0);
            assert_near!(a.solid().volume(), b.solid().volume(), 1e-9);
            assert_eq!(a.solid().num_tri(), b.solid().num_tri());
        }
    }
    // And the plain values, so a pair of equally wrong results cannot pass.
    assert_near!(eval_src("m = module projection; m() cube(2);").bodies[0].flat().area(), 4.0, 1e-9);
    assert_near!(eval_src("m = module linear_extrude; m(height=2) square(3);").bodies[0].solid().volume(), 18.0, 1e-9);
}

// rotate_extrude() places its rings with Manifold's own cosd/sind, as
// cylinder() and circle() do, so a ring meeting a cylinder of the same
// radius and $fn lands on its vertices exactly and the two merge. Its own
// sin(theta*pi/180) missed by an ulp, and Manifold kept the shared wall
// twice (rocket.scad's roll-pattern quarters).
#[test]
fn RotateExtrude__ARingTouchingACylinderMergesWithIt() {
    let e = eval_src("$fn = 72; union() { cylinder(h=10, r=4); rotate_extrude(angle=90) translate([4,0]) square([1,10]); }");
    assert_eq!(e.bodies.len(), 1);
    let m = e.bodies[0].solid();
    let cyl = manifold_rust::manifold::Manifold::cylinder_centered(10.0, 4.0, 4.0, 72, false);
    // 18 facets of the cylinder wall are shared; each is a chord x 10.
    let chord = 2.0 * 4.0 * (PI / 72.0).sin();
    let ring = eval_src("$fn = 72; rotate_extrude(angle=90) translate([4,0]) square([1,10]);");
    let ring = ring.bodies[0].solid().surface_area();
    assert_near!(m.surface_area(), cyl.surface_area() + ring - 2.0 * 18.0 * chord * 10.0, 1e-6);
    assert_eq!(m.genus(), 0);
}
