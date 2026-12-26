//! The geometry builtins: the argument checks, empty and degenerate inputs, and less-travelled paths of
//! transforms, topology, polyhedron, cylinder, cube, roof, alpha_wrap, booleans and offset() in 3D.
//! Every expected warning text and transformed bounding box was checked against OpenSCAD 2026.11-RC1
//! where OpenSCAD has the builtin at all.

use crate::common::*;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::builtins::offset3d::{offset3d, Offset3DMode};
use std::f64::consts::PI;

const HOLLOW: &str = "difference() { cube(10, center=true); cube(4, center=true); }";

fn warnings_of(src: &str) -> Vec<String> {
    let mut all = echoes(src);
    all.retain(|m| m.starts_with("WARNING") || m.starts_with("ERROR"));
    all
}
/// The one warning `src` prints, which must contain `needle`.
fn expect_one_warning(src: &str, needle: &str) {
    let w = warnings_of(src);
    assert_eq!(w.len(), 1, "{src}: {w:?}");
    assert!(w[0].contains(needle), "{src}: {w:?}");
}
fn solid_of(e: &Evaluated) -> Solid {
    let normal = e.bodies.iter().filter(|b| b.role == BodyRole::Normal);
    Solid::batch(OpType::Add, normal.filter_map(|b| b.body.clone()).collect())
}
fn expect_box(src: &str, lo: [f64; 3], hi: [f64; 3]) {
    let b = solid_of(&eval_src(src)).bounding_box();
    assert_near!(b.min.x, lo[0], 1e-9);
    assert_near!(b.min.y, lo[1], 1e-9);
    assert_near!(b.min.z, lo[2], 1e-9);
    assert_near!(b.max.x, hi[0], 1e-9);
    assert_near!(b.max.y, hi[1], 1e-9);
    assert_near!(b.max.z, hi[2], 1e-9);
}
fn area_of(e: &Evaluated) -> f64 {
    let normal = e.bodies.iter().filter(|b| b.role == BodyRole::Normal);
    normal.filter_map(|b| b.section.as_ref()).map(|s| s.area()).sum()
}
/// Relative: offset pieces are grown by a hair.
fn expect_vol(src: &str, want: f64) {
    assert_near!(solid_of(&eval_src(src)).volume(), want, 1e-6 * want.abs().max(1.0));
}
fn eval_with(code: &str, cache: Option<&Arc<ManifoldCache>>, keep_minuend: bool) -> Evaluated {
    let mut e = prepare(code, EvalOptions { cache: cache.cloned(), ..Default::default() });
    e.ev.keep_minuend_color = keep_minuend;
    e.tree = e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    e.bodies = e.ev.generate_tree(&e.tree).unwrap();
    e
}

// -- transforms ---------------------------------------------------------------

#[test]
fn BcovTransforms__BadArgumentsWarnAsOpenScadDoes() {
    expect_one_warning("translate([0,0,1/0]) cube(1);", "Unable to convert translate([0, 0, inf]) parameter");
    expect_one_warning("translate([1/0,0,0]) cube(1);", "Unable to convert translate([inf, 0, 0]) parameter");
    expect_one_warning("translate([0,1/0,0]) cube(1);", "Unable to convert translate([0, inf, 0]) parameter");
    expect_one_warning("mirror(\"x\") cube(1);", "Unable to convert mirror(\"x\") parameter to a vec3 or vec2");
    expect_one_warning("rotate([10,\"a\",30]) cube(1);", "Problem converting rotate(a=[10, \"a\", 30]) parameter");
    expect_one_warning("rotate(a=30, v=\"x\") cube(1);", "Problem converting rotate(..., v=\"x\") parameter");
    expect_one_warning("rotate(a=\"q\", v=\"x\") cube(1);", "Problem converting rotate(a=\"q\", v=\"x\") parameter");
    expect_one_warning("rotate(a=\"q\") cube(1);", "Problem converting rotate(a=\"q\") parameter");
    // A 2-vector holding a non-number is accepted, and moves nothing.
    assert!(warnings_of("translate([5,\"a\"]) cube(1);").is_empty());
}

#[test]
fn BcovTransforms__BadArgumentsFallBackAsOpenScadDoes() {
    // Bounding boxes from OpenSCAD 2026.11-RC1 on the same lines.
    expect_box("translate([0,0,1/0]) cube(1);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    expect_box("translate([5,\"a\"]) cube(1);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    expect_box("mirror(\"x\") cube(1);", [-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]); // the default normal, [1,0,0]
    expect_box("rotate(a=90, v=\"x\") cube(1);", [-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]); // the default axis, Z
    expect_box("rotate([90,\"a\",0]) cube(1);", [0.0, -1.0, 0.0], [1.0, 0.0, 1.0]); // "a" repeats the 0 after it
    expect_box("multmatrix([[1,0,0,1], 5, [0,0,1,\"z\"]]) cube(1);", [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    expect_box("multmatrix([[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,2]]) cube(2);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    expect_box("resize(5) cube(1);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    expect_box("resize([\"a\",2,3]) cube(1);", [0.0, 0.0, 0.0], [1.0, 2.0, 3.0]);
}

#[test]
fn BcovTransforms__TwoDResizePicksTheLargerRequestedAxis() {
    let a = eval_src("resize([10,0], auto=true) square([2,1]);");
    assert_eq!(a.bodies.len(), 1);
    assert_near!(area_of(&a), 50.0, 1e-9);
    let b = eval_src("resize([4,6]) square([2,1]);");
    assert_near!(area_of(&b), 24.0, 1e-9);
    let c = eval_src("resize([0,6], auto=[1,0]) square([2,1]);"); // y leads, x follows it
    assert_near!(area_of(&c), 72.0, 1e-9);
}

#[test]
fn BcovTransforms__OutOfPlaneTransformsOfASectionRideAlong() {
    // Each of these takes the square out of the XY plane in a different
    // matrix entry, so the section stays as drawn and the transform is
    // carried for whatever extrudes or exports it.
    for (src, col, row, want) in [
        ("rotate([0,90,0]) square(1);", 0, 2, -1.0),
        ("multmatrix([[1,0,1,0],[0,1,0,0],[0,0,1,0]]) square(1);", 2, 0, 1.0),
        ("multmatrix([[1,0,0,0],[0,1,1,0],[0,0,1,0]]) square(1);", 2, 1, 1.0),
    ] {
        let e = eval_src(src);
        assert_eq!(e.bodies.len(), 1);
        assert!(e.bodies[0].section.is_some());
        assert_near!(e.bodies[0].flat().area(), 1.0, 1e-9);
        assert_near!(
            [e.bodies[0].section_xform.x, e.bodies[0].section_xform.y, e.bodies[0].section_xform.z][col][row],
            want,
            1e-12
        );
    }
}

#[test]
fn BcovTransforms__MergedPartsMoveAndResizeWithTheirUnion() {
    // A union's unmerged parts (kept under keepMinuendColor) follow every
    // transform of it, nested unions' parts included.
    let e = eval_with(
        "translate([1,0,0]) union() { color(\"red\") cube(1);  union() { color(\"blue\") translate([2,0,0]) cube(1); color(\"green\") translate([4,0,0]) cube(1); } }", None, true);
    assert_eq!(e.bodies.len(), 1);

    let parts = e.bodies[0].merged_from.as_ref().unwrap();
    // The nested union's parts are flattened into the outer one's.
    assert_eq!(parts.len(), 3);
    assert_near!(parts[0].solid().bounding_box().min.x, 1.0, 1e-9);
    assert_near!(parts[2].solid().bounding_box().min.x, 5.0, 1e-9);

    let r = eval_with(
        "resize([12,2,2]) union() { color(\"red\") cube(1); color(\"blue\") translate([5,0,0]) cube(1); }",
        None,
        true,
    );
    assert_eq!(r.bodies.len(), 1);
    assert_near!(r.bodies[0].solid().volume(), 2.0 * 2.0 * 2.0 * 2.0, 1e-9);

    assert_near!(r.bodies[0].merged_from.as_ref().unwrap()[1].solid().bounding_box().min.x, 10.0, 1e-9);
}

// -- cube / cylinder / polyhedron -----------------------------------------------

#[test]
fn BcovPrimitives__NonFiniteOrZeroSizesDrawNothing() {
    for src in [
        "cube([1/0,1,1]);",
        "cube([1,1/0,1]);",
        "cube([1,1,1/0]);",
        "cylinder(h=1/0, r=1);",
        "cylinder(h=1, r1=1/0, r2=1);",
        "cylinder(h=1, r1=1, r2=1/0);",
        "cylinder(h=1, r1=0, r2=0);",
        "cylinder(h=1, r1=-1, r2=1);",
    ] {
        assert!(solid_of(&eval_src(src)).is_empty());
    }
    // center=false is the default spelled out.
    expect_box("cylinder(h=2, r=1, center=false, $fn=4);", [-1.0, -1.0, 0.0], [1.0, 1.0, 2.0]);
}

#[test]
fn BcovPrimitives__PolyhedronBadPointsBecomeTheOriginAndWarn() {
    // Point 4 is unused; it is still read, warned about, and kept as the
    // origin so later indices hold. OpenSCAD says the same (as a WARNING).
    let tet = "[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]";
    for bad in ["[1,2,3,4]", "[1,2,1/0]", "[1,\"a\",3]", "5"] {
        let src = &format!("polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10],{bad}],{tet});");
        let e = eval_src(src);
        let log = e.messages();
        assert_eq!(log.len(), 1);
        assert!(log[0].contains("Unable to convert points[4] = "));
        assert_near!(solid_of(&e).volume().abs(), 1000.0 / 6.0, 1e-9);
    }
    // A two-list whose first entry is no list of points is not a VNF: it is
    // read as points, and faces are missing.
    let w = warnings_of("polyhedron([[], [[0,1,2]]]);");
    assert_eq!(w.len(), 3);
    assert!(w[2].contains("Unable to convert faces = undef"));
    // Nor is one whose faces entry is empty.
    let w2 = warnings_of("polyhedron([[[0,0,0]], []]);");
    assert_eq!(w2.len(), 3);
    assert!(w2[2].contains("Unable to convert faces = undef"));
}

#[test]
fn BcovPrimitives__InsideOutPolyhedronInAHullSaysNothing() {
    // Turned right side out silently: hull() only needs the points.
    let inside_out = "polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10]],[[0,2,1],[0,1,3],[0,3,2],[1,2,3]]);";
    assert_eq!(warnings_of(inside_out).len(), 1);
    assert!(warnings_of(&format!("hull() {inside_out}")).is_empty());
    assert_near!(solid_of(&eval_src(&format!("hull() {inside_out}"))).volume(), 1000.0 / 6.0, 1e-9);
}

#[test]
fn BcovPrimitives__KeyholeFacesFacingXAndYUseTheEarClipper() {
    // test_primitives' keyhole frame (two faces libtess2 cannot take whole),
    // turned so those faces face X, then Y: the ear clipper projects along
    // the normal's largest axis. Rotating the points cyclically keeps the
    // winding, so the volume and genus stay 168 and 1.
    let pts =
        "P = [[0,0,0],[10,0,0],[10,10,0],[0,10,0],[3,3,0],[7,3,0],[7,7,0],[3,7,0], [0,0,2],[10,0,2],[10,10,2],[0,10,2],[3,3,2],[7,3,2],[7,7,2],[3,7,2], [0,0,2],[3,3,2],[0,0,0],[3,3,0]];F = [[8,12,13,14,15,17,16,11,10,9],[0,4,7,6,5,19,18,1,2,3],  [8,9,1,0],[9,10,2,1],[10,11,3,2],[11,8,0,3],  [4,5,13,12],[5,6,14,13],[6,7,15,14],[7,4,12,15]];";
    for perm in ["[p[2], p[0], p[1]]", "[p[1], p[2], p[0]]"] {
        let e = eval_src(&format!("{pts}polyhedron([for (p = P) {perm}], F);"));
        let log = e.messages();
        assert!(log.is_empty());
        let m = solid_of(&e);
        assert_eq!(m.status(), MeshError::NoError);
        assert_near!(m.volume(), 168.0, 1e-9);
        assert_eq!(m.genus(), 1);
    }
}

#[test]
fn BcovPrimitives__FacesThatCollapseAreDropped() {
    // [0,1,1,0]: the repeated point goes, then the closing point equal to the
    // first, leaving two points, which is no face. The cube's six real faces
    // are unaffected.
    let e = eval_src(
        "polyhedron([[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1]], [[0,1,2,3],[4,5,1,0],[7,6,5,4],[5,6,2,1],[6,7,3,2],[7,4,0,3],[0,1,1,0]]);");
    assert_near!(solid_of(&e).volume(), 1.0, 1e-9);
}

// -- hull / fill / minkowski / simplify / mesh_repair -----------------------------

#[test]
fn BcovTopology__OnlyBackgroundChildrenPassThrough() {
    for op in ["hull()", "fill()", "minkowski()", "minkowski_difference()", "simplify()", "mesh_repair()"] {
        let e = eval_src(&format!("{op} %cube(1);"));
        assert_eq!(e.bodies.len(), 1);
        assert_eq!(e.bodies[0].role, BodyRole::Background);
        assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
    }
}

#[test]
fn BcovTopology__HullOfOnlyAnOpenMeshHullsItsPoints() {
    // An open polyhedron has no solid, only points -- enough for a hull.
    let e = eval_src("hull() polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10]],[[0,1,2],[0,3,1]]);");
    assert_near!(solid_of(&e).volume(), 1000.0 / 6.0, 1e-9);
}

#[test]
fn BcovTopology__FillOfNothingDrawsNothing() {
    assert_eq!(area_of(&eval_src("fill() difference() { square(1); square(2); }")), 0.0);
}

#[test]
fn BcovTopology__MinkowskiWithAHollowSecondShape() {
    // A square ring (4 wide, hole 2) is not one convex outline, so it is cut
    // into triangles; summed with a 10-square it gives the 14-square.
    let e = eval_src("minkowski() { square(10); difference() { square(4, center=true); square(2, center=true); } }");
    assert_near!(area_of(&e), 196.0, 1e-6);
}

#[test]
fn BcovTopology__SimplifyAndMeshRepairArguments() {
    expect_one_warning("simplify(\"x\") cube(1);", "simplify: tolerance must be a number");
    expect_one_warning("mesh_repair(\"x\") cube(1);", "mesh_repair: tolerance must be a number");
    assert!(eval_src("mesh_repair() { }").bodies.is_empty());
    // A zero tolerance leaves solids and sections as they were.
    assert_near!(solid_of(&eval_src("simplify(0) cube(2);")).volume(), 8.0, 1e-9);
    assert_near!(area_of(&eval_src("simplify(0) square(3);")), 9.0, 1e-9);
    // The default tolerance applies to a section too, and to nothing that is
    // background; mesh_repair leaves sections and background alone.
    let d = eval_src("simplify() { circle(10, $fn=64); %square(1); }");
    assert_eq!(d.bodies.len(), 2);
    assert_near!(area_of(&d), 0.5 * 64.0 * 100.0 * (2.0 * PI / 64.0).sin(), 0.5);
    let m = eval_src("mesh_repair() { square(3); %square(1); }");
    assert_eq!(m.bodies.len(), 2);
    assert_near!(area_of(&m), 9.0, 1e-9);
}

// -- levelset arguments ------------------------------------------------------------

#[test]
fn BcovLevelSet__MalformedArgumentsWarn() {
    let b3 = ", bounds=[[0,0,0],[1,1,1]]";
    let b2 = ", bounds=[[0,0],[1,1]]";
    let not_field = "field must be a function(x,y,z) or a rectangular field[i][j][k] of numbers";
    let not_plane = "2D field must be a rectangular field[i][j] of numbers";
    let few = "the field needs at least 2 samples along each axis";
    let bounds = "bounds must be [[x0,y0],[x1,y1]] or [[x0,y0,z0],[x1,y1,z1]]";
    let place = "a field array needs bounds=, or edge= (its sample spacing) to place it";
    let cases = [
        (format!("levelset([]{b3});"), not_field),
        (format!("levelset([5, [[1,2],[3,4]]]{b3});"), not_field),
        (format!("levelset([[], [[1,2],[3,4]]]{b3});"), not_field),
        (format!("levelset([[[1,2],[3,4]],[[5,6]]]{b3});"), not_field),
        (format!("levelset([[5,[3,4]],[[5,6],[7,8]]]{b3});"), not_field),
        (format!("levelset([[[],[3,4]],[[5,6],[7,8]]]{b3});"), not_field),
        (format!("levelset([[[1,2],[3,4]]]{b3});"), few),
        (format!("levelset([[[1,2]],[[3,4]]]{b3});"), few),
        (format!("levelset([[[1],[2]],[[3],[4]]]{b3});"), few),
        (format!("levelset([]{b2});"), not_plane),
        (format!("levelset(5{b2});"), not_plane),
        (format!("levelset([5,[1,2]]{b2});"), not_plane),
        (format!("levelset([[],[1,2]]{b2});"), not_plane),
        (format!("levelset([[1,2],[3]]{b2});"), not_plane),
        (format!("levelset([[1,2]]{b2});"), not_plane),
        (format!("levelset([[1],[2]]{b2});"), not_plane),
        ("levelset([[1,2],[3,4]], bounds=[[0,\"a\"],[1,1]]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=[[0,0/0],[1,1]]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=[5,6]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=[[0,0],[1,1,1]]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=[[0],[1]]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=[[0,0]]);".to_string(), bounds),
        ("levelset([[1,2],[3,4]], bounds=5);".to_string(), bounds),
        // No bounds: edge= places the array, or fails to.
        ("levelset(5, edge=1);".to_string(), place),
        ("levelset([5,6], edge=1);".to_string(), place),
        ("levelset([[],[1]], edge=1);".to_string(), place),
        ("levelset([[1,2],[3,4]], edge=[1,\"a\"]);".to_string(), place),
        ("levelset([[1,2],[3,4]], edge=\"x\");".to_string(), place),
        ("levelset([[1,2],[3,4]], edge=[1,0]);".to_string(), place),
        ("levelset([[1,2],[3,4]], edge=1/0);".to_string(), place),
        ("levelset([[1],[2]], edge=1);".to_string(), place),
        (format!("levelset([[1,2],[3,4]]{b2}, isovalue=[1,2,3]);"), "isovalue must be a number or a [low, high] range"),
        (format!("levelset([[1,2],[3,4]]{b2}, isovalue=\"x\");"), "isovalue must be a number or a [low, high] range"),
        (format!("levelset(function(x) x{b3}, edge=0.5);"), "the field function needs function(x,y) for 2D"),
        (format!("levelset(function(x,y) x{b2}, edge=5);"), "edge is larger than the bounds"),
    ];
    for (src, needle) in cases {
        expect_one_warning(&src, needle);
    }
}

#[test]
fn BcovLevelSet__EdgeVectorsAreCheckedPerAxis() {
    // A wrong-length or non-positive edge vector warns, naming the shape
    // expected for the dimension; the grid's own spacing is then used.
    let field3 = "f = [for (i=[0:2]) [for (j=[0:2]) [for (k=[0:2]) i-1 ]]];";
    expect_one_warning(
        &format!("{field3}levelset(f, bounds=[[0,0,0],[2,2,2]], edge=[1,1]);"),
        "edge must be a positive number or [ex, ey, ez]",
    );
    expect_one_warning(
        &format!("{field3}levelset(f, bounds=[[0,0,0],[2,2,2]], edge=[1,0,1]);"),
        "edge must be a positive number or [ex, ey, ez]",
    );
    // An explicit undef isovalue is absent: the default, 0.
    let e = eval_src(&format!("{field3}levelset(f, bounds=[[0,0,0],[2,2,2]], isovalue=undef);"));
    assert_near!(solid_of(&e).volume(), 4.0, 0.05);
}

#[test]
fn BcovLevelSet__TwoDGridsAndBands() {
    // A plane re-sampled along y only: x keeps its own spacing.
    let a = eval_src("levelset([[-1,-1,-1],[1,1,1]], bounds=[[0,0],[1,2]], edge=[1, 0.5]);");
    assert_near!(area_of(&a), 1.0, 1e-9);
    // [-INF, INF] holds every value: the whole box.
    let all = eval_src("levelset([[5,5],[5,5]], bounds=[[0,0],[2,3]], isovalue=[-1/0, 1/0]);");
    assert_near!(area_of(&all), 6.0, 1e-9);
    // Nothing at or below the isovalue: nothing at all, silently.
    assert!(warnings_of("levelset([[5,5],[5,5]], bounds=[[0,0],[1,1]], isovalue=0);").is_empty());
    assert!(eval_src("levelset([[5,5],[5,5]], bounds=[[0,0],[1,1]], isovalue=0);").bodies.is_empty());
}

#[test]
fn BcovLevelSet__SaddleCellsJoinTheInsideCorners() {
    // A 2x2 field with the inside on one diagonal and an average of exactly
    // 0 at the centre. The two inside corners are joined across the middle,
    // leaving the outside corners as two triangles of 1/8: an area of 3/4.
    // Inverted, the other diagonal is inside, and the same rule applies.
    assert_near!(area_of(&eval_src("levelset([[1,-1],[-1,1]], bounds=[[0,0],[1,1]]);")), 0.75, 1e-9);
    assert_near!(area_of(&eval_src("levelset([[1,-1],[-1,1]], bounds=[[0,0],[1,1]], invert=true);")), 0.75, 1e-9);
}

// -- alpha_wrap ------------------------------------------------------------------

#[test]
fn BcovAlphaWrap__EdgeCasesOfItsInput() {
    // Nothing to wrap: no children, no points.
    assert!(eval_src("alpha_wrap() { }").bodies.is_empty());
    // An empty solid gives no triangles, so nothing is wrapped.
    assert!(solid_of(&eval_src("alpha_wrap() cube(0);")).is_empty());
    // A point that is not three finite numbers refuses the whole cloud.
    for call in ["alpha_wrap(points = [5]);", "alpha_wrap(points = [[0, 0, 1/0]]);"] {
        expect_one_warning(call, "points must be a list of [x, y, z] points");
    }
    expect_one_warning("alpha_wrap(1, 1/0) cube(1);", "alpha_wrap: offset must be a positive number");
    expect_one_warning("alpha_wrap(1/0) cube(1);", "alpha_wrap: alpha must be a positive number");
    // Background and every 2D child pass through; the warning is said once.
    let e = eval_src("alpha_wrap(1, 0.1) { %square(1); square(2); square(3); }");
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("2D children are not wrapped"));
    assert_eq!(e.bodies.len(), 3);
    assert_near!(area_of(&e), 13.0, 1e-9);
    // Background beside a solid passes through too, unwrapped.
    let s = eval_src("alpha_wrap(1, 0.1) { %cube(1); cube(4); }");
    assert_eq!(s.bodies.len(), 2);
    assert_eq!(s.bodies[1].role, BodyRole::Background);
    assert_near!(s.bodies[1].solid().volume(), 1.0, 1e-9);
    assert!(s.bodies[0].solid().volume() > 64.0);
}

// -- roof ------------------------------------------------------------------------

#[test]
fn BcovRoof__AnEmptyOutlineHasNoRoof() {
    for m in ["voronoi", "straight"] {
        assert!(eval_src(&format!("roof(method=\"{m}\") difference() {{ square(1); square(2); }}")).bodies.is_empty());
    }
}

// -- offset() in 3D -----------------------------------------------------------------

fn cube(size: f64) -> Solid {
    Manifold::cube(Vec3::new(size, size, size), false).into()
}
#[test]
fn BcovOffset3D__NothingToDoReturnsTheInput() {
    let c = cube(2.0);
    assert_near!(offset3d(&c, 0.0, Offset3DMode::Delta, 8).volume(), 8.0, 1e-12);
    assert_near!(offset3d(&c, f64::INFINITY, Offset3DMode::Delta, 8).volume(), 8.0, 1e-12);
    assert!(offset3d(&Solid::default(), 1.0, Offset3DMode::Round, 8).is_empty());
    // Below what double precision can place against the part: unchanged.
    assert_near!(offset3d(&cube(20.0), 1e-9, Offset3DMode::Delta, 8).volume(), 8000.0, 1e-6);
}

#[test]
fn BcovOffset3D__HollowAndSeparatedSolids() {
    // A cube with a cubic cavity: outward the cavity shrinks, inward it grows.
    expect_vol(&format!("offset(delta=1) {HOLLOW}"), 1728.0 - 8.0);
    expect_vol(&format!("offset(delta=-1) {HOLLOW}"), 512.0 - 216.0);
    expect_vol(&format!("offset(delta=1, chamfer=true) {HOLLOW}"), 1000.0 + 600.0 + 60.0 + 8.0 / 6.0 - 8.0);
    // Two cubes apart: not one convex solid, so the pieces are unioned.
    expect_vol("offset(delta=1) { cube(2); translate([10,0,0]) cube(2); }", 2.0 * 64.0);
}

#[test]
fn BcovOffset3D__APyramidGrowsAboutItsIncentre() {
    // A regular pyramid has an inscribed sphere, so moving every face out by
    // d is scaling it by (r + d) / r about the sphere's centre. Apexes of 8
    // and 20 faces take the two ways the corner of many faces is built.
    for n in [8.0f64, 20.0] {
        let (radius, h, d) = (4.0, 5.0, 0.5);
        let base = n / 2.0 * radius * radius * f64::sin(2.0 * PI / n);
        let (side, apothem) = (2.0 * radius * f64::sin(PI / n), radius * f64::cos(PI / n));
        let surface = base + n * side * f64::hypot(h, apothem) / 2.0;
        let v = base * h / 3.0;
        let r = 3.0 * v / surface;
        let want = v * ((r + d) / r).powi(3);
        expect_vol(&format!("offset(delta={d}) cylinder(r1=4, r2=0, h=5, $fn={n});"), want);
    }
}

// -- booleans ------------------------------------------------------------------------

#[test]
fn BcovBooleans__EmptyStatementsThatAreStillOperands() {
    // Each of these builds a node with nothing in it, so it empties an
    // intersection, as OpenSCAD 2026.11-RC1 does.
    for empty in ["intersection_for(i=[]) cube(1);", "let(a=1) {}", "#union(){}"] {
        assert!(solid_of(&eval_src(&format!("intersection() {{ cube(10); {empty} }}"))).is_empty());
    }
    // A % statement is no operand at all.
    assert_near!(solid_of(&eval_src("intersection() { cube(10); %sphere(1); }")).volume(), 1000.0, 1e-9);
    // An empty operand after a 2D minuend subtracts nothing.
    assert_near!(area_of(&eval_src("difference() { square(2); union() {} square(1); }")), 3.0, 1e-9);
}

#[test]
fn BcovBooleans__ThroughAModuleValue() {
    // Reached through a module value, a boolean runs its own resolve: the
    // block's assignments are not operands (a child block cannot declare --
    // a parse error, as in OpenSCAD), and an if is one only when it takes a
    // branch.
    assert_near!(solid_of(&eval_src("u = module union; u() { a = 2; b = a; cube(b); }")).volume(), 8.0, 1e-9);
    assert!(solid_of(&eval_src("i = module intersection; i() { cube(10); if (true) {} }")).is_empty());
    assert_near!(
        solid_of(&eval_src("i = module intersection; i() { cube(10); if (false) sphere(6); }")).volume(),
        1000.0,
        1e-9
    );
    assert_near!(solid_of(&eval_src("i = module intersection; i() { cube(10); { } }")).volume(), 1000.0, 1e-9);
}

#[test]
fn BcovBooleans__ShowOnlyAndCutSubtrahends() {
    // A ! operand is pulled out of the union and shown on its own.
    let e = eval_src("union() { !cube(1); cube(2); }");
    assert_eq!(e.bodies.len(), 2);
    assert_near!(solid_of(&e).volume(), 8.0, 1e-9);
    assert_eq!(e.bodies[1].role, BodyRole::ShowOnly);
    // A subtrahend that is itself a cut carries per-triangle colour and no
    // colour of its own: it keeps the colours it has.
    let c = eval_src("difference() { cube(10); difference() { cube(5); translate([1,1,1]) cube(2); } }");
    assert_near!(solid_of(&c).volume(), 1000.0 - 117.0, 1e-9);
    // Two children of the other dimension: one mixing warning, two drops.
    let w = warnings_of("difference() { cube(2); square(1); square(1); }");
    assert_eq!(w.len(), 3);
    assert!(w[0].contains("Mixing 2D and 3D objects is not supported"));
    assert!(w[2].contains("Ignoring 2D child object for 3D operation"));
}

// -- more levelset ------------------------------------------------------------------

#[test]
fn BcovLevelSet__MoreArgumentChecks() {
    expect_one_warning(
        "levelset([[1,2],[3,4]], bounds=[[0,0],[1,1]], edge=[1,1,1]);",
        "edge must be a positive number or [ex, ey]",
    );
    expect_one_warning(
        "levelset([[[1,2],[3,4]],[[5,6],[7,8]]], bounds=[[0,0,0],[1,1,1]], edge=[1,1/0,1]);",
        "edge must be a positive number or [ex, ey, ez]",
    );
    expect_one_warning("levelset([[1,2],[3,4]], bounds=[[0,0],[1,1]], edge=-1);", "edge must be positive");
    expect_one_warning("levelset([[1,2],[3,4]], bounds=[[0,0],[1,\"a\"]]);", "bounds must be");
    expect_one_warning(
        "levelset(function(x,y) x, bounds=[[0,0],[1,1]], edge=[0.5, 5]);",
        "edge is larger than the bounds",
    );
    // A 3D field with nothing inside: nothing, silently.
    assert!(eval_src("levelset([[[5,5],[5,5]],[[5,5],[5,5]]], bounds=[[0,0,0],[1,1,1]]);").bodies.is_empty());
}

// -- cached subtrees --------------------------------------------------------------

#[test]
fn BcovCache__HitsOnSectionsEmptySolidsAndMergedParts() {
    let cache = Arc::new(ManifoldCache::new(0));
    let src = "translate([1,0]) square(2); translate([0,0,5]) cube(0);translate([0,0,9]) union() { color(\"red\") cube(1);  color(\"blue\") translate([2,0,0]) cube(1); }";
    let _first = eval_with(src, Some(&cache), true);
    let entries = cache.size();
    assert!(entries > 0);
    let again = eval_with(src, Some(&cache), true);
    assert_eq!(cache.size(), entries); // every subtree came from the cache
                                       // The section keeps its area and gets an ID of this render's own, which
                                       // still leads back to the square() line.
    let mut area = 0.0;
    for b in again.bodies.iter().filter(|b| b.section.is_some()) {
        area += b.flat().area();
        assert!(b.section_id.is_some());
        assert!(again.ev.id_to_node.contains_key(&b.section_id.unwrap()));
    }
    assert_near!(area, 4.0, 1e-9);
    // The union's parts are re-stamped with its body, so each keeps its colour.
    let u = again.bodies.iter().rfind(|b| b.merged_from.is_some());
    assert!(u.is_some());
    let parts = u.unwrap().merged_from.as_ref().unwrap();
    assert_eq!(parts.len(), 2);
    assert_near!(u.unwrap().solid().volume(), 2.0, 1e-9);
    assert_near!(parts[1].solid().bounding_box().min.z, 9.0, 1e-9);
}

#[test]
fn BcovCache__MeasuringUsesAndFillsTheCacheButAttributesNothing() {
    let cache = Arc::new(ManifoldCache::new(0));
    let out = eval_with("v = render() { union() { cube(1); translate([2,0,0]) cube(1); } };w = render() { union() { cube(1); translate([2,0,0]) cube(1); } };echo(v.volume, w.volume);", Some(&cache), false).messages();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], "ECHO: 2, 2");
    assert!(cache.size() > 0);
}

#[test]
fn BcovBooleans__KeepMinuendColorWhileMeasuringOrWithOnePart() {
    // A render() expression measures the same volume either way, so it does
    // not split the minuend; and a union of one remembers no parts.
    let e = eval_with(
        "v = render() { difference() { union() { cube(4); translate([4,0,0]) cube(4); }  translate([2,2,-1]) cube([4,1,6]); } };echo(v.volume); union() { cube(1); }", None, true);
    let out = e.messages();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], "ECHO: 112");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].merged_from.is_none());
}

// -- more primitives ------------------------------------------------------------------

#[test]
fn BcovPrimitives__ConesAndTwoDPoints() {
    // r1 = 0 is a cone standing on its point: a square pyramid upside down.
    assert_near!(solid_of(&eval_src("cylinder(h=3, r1=0, r2=1, $fn=4);")).volume(), 2.0, 1e-9);
    // A point of two numbers is a point at z = 0, and no warning.
    assert!(warnings_of("polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10],[1,2]],[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);")
        .is_empty());
}

#[test]
fn BcovPrimitives__KeyholeFaceTiltedOffEveryAxis() {
    // The keyhole frame again, tilted 36.87 degrees about Y so its two big
    // faces' normal is (0.6, 0, 0.8): a rotation keeps 168 and genus 1.
    let e = eval_src(
        "P = [[0,0,0],[10,0,0],[10,10,0],[0,10,0],[3,3,0],[7,3,0],[7,7,0],[3,7,0], [0,0,2],[10,0,2],[10,10,2],[0,10,2],[3,3,2],[7,3,2],[7,7,2],[3,7,2], [0,0,2],[3,3,2],[0,0,0],[3,3,0]];F = [[8,12,13,14,15,17,16,11,10,9],[0,4,7,6,5,19,18,1,2,3],  [8,9,1,0],[9,10,2,1],[10,11,3,2],[11,8,0,3],  [4,5,13,12],[5,6,14,13],[6,7,15,14],[7,4,12,15]];polyhedron([for (p = P) [0.8*p[0] + 0.6*p[2], p[1], -0.6*p[0] + 0.8*p[2]]], F);");
    let m = solid_of(&e);
    assert_eq!(m.status(), MeshError::NoError);
    assert_near!(m.volume(), 168.0, 1e-9);
    assert_eq!(m.genus(), 1);
}

#[test]
fn BcovOffset3D__InwardOffsetsGrowACavityAsOutwardOnesGrowASolid() {
    // Shrinking a hollow cube grows its cavity exactly as growing a solid
    // cube of the cavity's size would: chamfered (exact), and rounded
    // (against the Minkowski-sum path outward offsets take).
    expect_vol(&format!("offset(delta=-1, chamfer=true) {HOLLOW}"), 512.0 - (64.0 + 96.0 + 24.0 + 8.0 / 6.0));
    let grown = solid_of(&eval_src("offset(r=1, $fn=8) cube(4, center=true);")).volume();
    expect_vol(&format!("offset(r=-1, $fn=8) {HOLLOW}"), 512.0 - grown);
}

#[test]
fn BcovTransforms__MoreArgumentShapes() {
    // All as OpenSCAD 2026.11-RC1 prints and draws them.
    expect_one_warning("translate([1,\"a\",3]) cube(1);", "Unable to convert translate([1, \"a\", 3]) parameter");
    expect_one_warning("rotate(a=1/0) cube(1);", "Problem converting rotate(a=inf) parameter");
    assert!(warnings_of("translate([\"a\",5]) cube(1);").is_empty());
    expect_box("translate([\"a\",5]) cube(1);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    expect_box("rotate(a=1/0) cube(1);", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    assert_near!(area_of(&eval_src("resize([6,4]) square([2,1]);")), 24.0, 1e-9);
    // A 2D shape flattened to nothing is removed, with OpenSCAD's warning --
    // whether a scale does it or resize measures a shape seen edge-on.
    for src in ["scale([0,1]) square(1);", "resize([2,2]) rotate([90,0,0]) square(1);"] {
        expect_one_warning(src, "Scaling a 2D object with 0 - removing object");
        assert_eq!(area_of(&eval_src(src)), 0.0);
    }
}

#[test]
fn BcovBooleans__ModifiedOpenMeshesStayOutOfTheMerge() {
    // An open polyhedron is display-only; under %, # or ! it keeps that
    // modifier's role and never reaches the boolean, which merges the cube
    // alone.
    let open = "polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10]],[[0,1,2],[0,3,1]]);";
    for modifier in ["%", "#", "!"] {
        let e = eval_src(&format!("union() {{ cube(1); union() {{ {modifier}{open} }} }}"));
        assert_near!(solid_of(&e).volume(), 1.0, 1e-9);
        assert!(e.bodies.iter().any(|b| b.raw_mesh.is_some() && b.role != BodyRole::Normal));
    }
}
