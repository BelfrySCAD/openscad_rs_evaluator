//! alpha_wrap(): the skin round solids and round clouds of points.

use crate::common::*;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};

/// An L bracket with a 4-wide hole and a 4-wide slot: genus 2.
const BRACKET: &str = "difference() {  union() { cube([40, 10, 4]); cube([4, 10, 30]); }  \
    translate([20, 5, -1]) cylinder(d=4, h=10, $fn=48);  translate([-1, 3, 12]) cube([10, 4, 10]);}";
/// 400 points spread evenly over a sphere of radius 10 (a Fibonacci lattice): about 1.8 apart, no faces
/// at all.
const SPHERE_CLOUD: &str = "pts = [for (i = [0:399]) let(t = i * 137.508, z = 1 - 2 * (i + 0.5) / 400, \
    r = sqrt(1 - z * z)) 10 * [r * cos(t), r * sin(t), z]];";

fn sole_body(e: &Evaluated) -> &Solid {
    e.bodies[0].solid()
}
/// How far the skin's corners are from the line a-b: the least and the most.
fn distances_from(m: &MeshGL64, a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let sub = |p: [f64; 3], q: [f64; 3]| [0, 1, 2].map(|k| p[k] - q[k]);
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let ab = sub(b, a);
    let distance = |v: &[f64]| {
        let p = [v[0], v[1], v[2]];
        let t = (dot(sub(p, a), ab) / dot(ab, ab)).clamp(0.0, 1.0);
        let off = sub(p, [0, 1, 2].map(|k| a[k] + ab[k] * t));
        dot(off, off).sqrt()
    };
    let all = m.vert_properties.chunks_exact(m.num_prop as usize).map(distance);
    all.fold((f64::MAX, 0.0), |(least, most), d| (least.min(d), most.max(d)))
}

#[test]
fn AlphaWrap__BridgesGapsNarrowerThanAlpha() {
    let plain = eval_src(&format!("{BRACKET};"));
    assert_eq!(sole_body(&plain).genus(), 2);
    // A ball of radius 3 cannot enter the 4-wide hole or slot: both capped.
    let wide = eval_src(&format!("alpha_wrap(3, 0.5) {BRACKET};"));
    assert_eq!(wide.bodies.len(), 1);
    assert_eq!(sole_body(&wide).status(), MeshError::NoError);
    assert_eq!(sole_body(&wide).genus(), 0);
    // One of radius 0.5 can: both kept.
    let narrow = eval_src(&format!("alpha_wrap(0.5, 0.5) {BRACKET};"));
    assert_eq!(sole_body(&narrow).genus(), 2);
}

#[test]
fn AlphaWrap__FlatSidesAreMerged() {
    // Two cubes: without the merge the skin was 7,282 triangles; merged at
    // offset/100 it is ~2.2k, with the volume unchanged (#941).
    let two = "{ cube(10); translate([11,0,0]) cube(5); }";
    let w = eval_src(&format!("alpha_wrap(0.5, 0.01) {two}"));
    assert_eq!(sole_body(&w).status(), MeshError::NoError);
    assert!(sole_body(&w).num_tri() < 3000);
    assert_near!(sole_body(&w).volume(), 1132.51, 0.01);
}

#[test]
fn AlphaWrap__SkinSitsOffsetOutsideTheInput() {
    let w = eval_src(&format!("alpha_wrap(0.5, 0.1) {BRACKET};"));
    let bb = sole_body(&w).bounding_box();
    assert_near!(bb.min.x, -0.1, 1e-4);
    assert_near!(bb.min.y, -0.1, 1e-4);
    assert_near!(bb.min.z, -0.1, 1e-4);
    assert_near!(bb.max.x, 40.1, 1e-4);
    assert_near!(bb.max.y, 10.1, 1e-4);
    assert_near!(bb.max.z, 30.1, 1e-4);
    // It encloses the input: wrapping only ever adds volume.
    let plain = eval_src(&format!("{BRACKET};"));
    assert!(sole_body(&w).volume() > sole_body(&plain).volume());
}

#[test]
fn AlphaWrap__DefaultsScaleWithTheModel() {
    // No arguments: alpha 1/20 of the bounding diagonal, offset alpha/30, so
    // the same model 100x larger wraps to the same shape, scaled.
    let small = eval_src(&format!("alpha_wrap() {BRACKET};"));
    let big = eval_src(&format!("alpha_wrap() scale(100) {BRACKET};"));
    // Close, not identical: the scaled input's float coordinates are not
    // exactly 100x the small one's, so near-ties in the Delaunay
    // triangulation can break the other way. Both are valid wraps.
    assert_near!(sole_body(&big).num_tri(), sole_body(&small).num_tri(), 0.05 * sole_body(&small).num_tri() as f64);
    assert_near!(sole_body(&big).volume(), sole_body(&small).volume() * 1e6, sole_body(&big).volume() * 0.01);
}

#[test]
fn AlphaWrap__WrapsAnOpenPolyhedron() {
    // A box with no top: Manifold refuses it, so polyhedron() keeps the raw
    // triangles. alpha_wrap() wraps those like any other.
    let open =
        "polyhedron([[0,0,0],[10,0,0],[10,10,0],[0,10,0],[0,0,10],[10,0,10],[10,10,10],[0,10,10]], [[0,3,2,1],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]])";
    let e = eval_src(&format!("alpha_wrap(2, 0.2) {open};"));
    let mut w = e.messages();
    w.retain(|m| m.contains("alpha_wrap"));
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).status(), MeshError::NoError);
    assert!(sole_body(&e).volume() > 0.0);
    assert!(w.is_empty());
}

#[test]
fn AlphaWrap__OverlappingChildrenWrapAsOne() {
    let e = eval_src("alpha_wrap(1, 0.1) { cube(20, center=true); translate([12,0,0]) sphere(12, $fn=48); }");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).genus(), 0);
    assert_eq!(sole_body(&e).status(), MeshError::NoError);
}

#[test]
fn AlphaWrap__RejectsANonPositiveAlphaOrOffset() {
    for call in [
        "alpha_wrap(0) cube(1);",
        "alpha_wrap(-1) cube(1);",
        "alpha_wrap(1, 0) cube(1);",
        "alpha_wrap(\"big\") cube(1);",
    ] {
        let w = warnings_for(call);
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("must be a positive number"));
        // ...and the child is left as it was rather than dropped.
        let e = eval_src(call);
        assert_eq!(e.bodies.len(), 1);
        assert_near!(sole_body(&e).volume(), 1.0, 1e-9);
    }
}

#[test]
fn AlphaWrap__LeavesTwoDChildrenAlone() {
    let w = warnings_for("alpha_wrap() square(5);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("2D children are not wrapped"));
}

#[test]
fn AlphaWrap__StopsWhenCancelled() {
    let mut e = prepare(&format!("alpha_wrap(0.05, 0.01) {BRACKET};"), EvalOptions::default());
    let flag = Arc::new(AtomicBool::new(false));
    e.ev.set_cancel_flag(Some(flag.clone()));
    let tree = e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    flag.store(true, Ordering::Relaxed);
    assert!(e.ev.generate_tree(&tree).is_err());
}
#[test]
fn AlphaWrap__PointsWrapACloudIntoASolid() {
    // #1037: a point cloud becomes a closed solid. alpha 3 bridges the ~1.8
    // spacing; the skin sits the default offset, alpha/30, out.
    let e = eval_src(&format!("{SPHERE_CLOUD}alpha_wrap(alpha = 3, points = pts);"));
    assert_eq!(e.bodies.len(), 1);
    let m = sole_body(&e);
    assert_eq!(m.status(), MeshError::NoError);
    assert_eq!(m.genus(), 0);
    assert_eq!(m.decompose().len(), 1);
    let ball = 4.0 / 3.0 * PI;
    assert!(m.volume() > 0.95 * ball * 1000.0); // the sphere the points sample
    assert!(m.volume() < ball * 10.1f64.powi(3)); // no bigger than one offset out
    assert_near!(m.bounding_box().max.z, 10.0 * (1.0 - 1.0 / 400.0) + 0.1, 0.05);
}

#[test]
fn AlphaWrap__ACloudsDefaultAlphaBridgesItsSpacing() {
    // 40 points ~5.3 apart: at the solids' default, 1/20 of the diagonal
    // (1.7), the ball passed between them and each point was wrapped alone,
    // 40 specks. A cloud's default is at least 1.5x its median spacing.
    let e = eval_src(
        "pts = [for (i = [0:39]) let(t = i * 137.508, z = 1 - 2 * (i + 0.5) / 40, r = sqrt(1 - z * z)) 10 * [r * cos(t), r * sin(t), z]]; alpha_wrap(points = pts);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).genus(), 0);
    assert_eq!(sole_body(&e).decompose().len(), 1);
    assert!(sole_body(&e).volume() > 3000.0);
    // A dense cloud closes at the default too.
    let dense = eval_src(&format!("{SPHERE_CLOUD}alpha_wrap(points = pts);"));
    assert_eq!(sole_body(&dense).genus(), 0);
    assert_eq!(sole_body(&dense).decompose().len(), 1);
}

#[test]
fn AlphaWrap__PointsAndChildrenTogetherIsAnError() {
    // One input or the other: allowing both later would break no script.
    assert!(fails("alpha_wrap(points = [[0,0,0], [1,0,0], [0,1,0], [0,0,1]]) cube(1);"));
}

#[test]
fn AlphaWrap__PointsThatAreNotThreeDWarnAndWrapNothing() {
    for call in
        ["alpha_wrap(points = [[0, 0], [1, 0]]);", "alpha_wrap(points = 5);", "alpha_wrap(points = [[0, 0, \"z\"]]);"]
    {
        let w = warnings_for(call);
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("points must be a list of [x, y, z] points"));
        assert!(eval_src(call).bodies.is_empty());
    }
    assert!(eval_src("alpha_wrap(points = []);").bodies.is_empty());
}

#[test]
fn AlphaWrap__FeatureLevelTwoMeansPoints() {
    let e = eval_src("echo(supported_feature(\"alpha-wrap\"));");
    let out = e.messages();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], "ECHO: 2");
}

#[test]
fn AlphaWrap__ATriangleWithItsCornersInLineIsWrappedAsTheLineItIs() {
    let cases = [
        ("alpha_wrap(0.3, 0.0006568) polyhedron([[0,0,0],[0.421875,-0.5625,1.265625],[-0.1875,0.25,-0.5625]], [[0,2,1]]);",
         0.0006568, [0.421875, -0.5625, 1.265625], [-0.1875, 0.25, -0.5625]),
        ("alpha_wrap(0.1, 2.53e-06) polyhedron([[0,0,0],[0.125,0.75,-0.75],[-0.125,-0.75,0.75]], [[0,1,2]]);",
         2.53e-6, [0.125, 0.75, -0.75], [-0.125, -0.75, 0.75]),
        ("alpha_wrap(0.1, 1e-3) polyhedron([[0,0,0],[0.125,0.75,-0.75],[1,6,-6]], [[1,2,0]]);", 1e-3, [0.0; 3],
         [1.0, 6.0, -6.0]),
        // Not quite in line, by 1e-6 of the length: far less than the offset.
        ("alpha_wrap(0.1, 1e-3) polyhedron([[0,0,0],[0.375,0.75,-0.75],[0.5,1,-1.000002]], [[2,0,1]]);", 1e-3, [0.0; 3],
         [0.5, 1.0, -1.0]),
        ("alpha_wrap(0.1, 1e-4) polyhedron([[0,0,0],[0.25,-0.375,0.75],[0.5000005,-0.75,1.5]], [[1,2,0]]);", 1e-4, [0.0; 3],
         [0.5, -0.75, 1.5]),
    ];
    for (call, offset, a, b) in cases {
        let e = eval_src(call);
        assert_eq!(e.bodies.len(), 1, "{call}");
        let skin = sole_body(&e);
        assert_eq!(skin.status(), MeshError::NoError, "{call}");
        assert_eq!(skin.decompose().len(), 1, "{call}");
        let (least, most) = distances_from(&skin.get_mesh_gl64(-1), a, b);
        assert_near!(least, offset, 0.03 * offset);
        assert_near!(most, offset, 0.03 * offset);
        // A rod with round ends holds it; its corners are all on that surface.
        let length = [0, 1, 2].map(|k| (b[k] - a[k]).powi(2)).iter().sum::<f64>().sqrt();
        let area = PI * offset * offset;
        assert!(skin.volume() < area * (length + 4.0 * offset / 3.0), "{call}");
        assert!(skin.volume() > 0.3 * area * length, "{call}");
    }
}

#[test]
fn AlphaWrap__PointsInOnePlaceMakeABallOfTheOffset() {
    // They have no size to work the default alpha out from; the offset has.
    for cloud in ["[[1,2,3]]", "[[1,2,3],[1,2,3],[1,2,3.000001]]"] {
        let e = eval_src(&format!("alpha_wrap(offset=1, points={cloud});"));
        assert_eq!(e.bodies.len(), 1, "{cloud}");
        let ball = sole_body(&e);
        assert_eq!(ball.decompose().len(), 1, "{cloud}");
        assert!(ball.volume() < 4.0 * PI / 3.0 + 1e-5, "{cloud}");
        assert!(ball.volume() > 4.1, "{cloud}");
    }
}

#[test]
fn AlphaWrap__PointsInOnePlaceNeedAnAlphaOrAnOffset() {
    for cloud in ["[[1,2,3]]", "[[1,2,3],[1,2,3]]", "[[0,0,0]]"] {
        let call = format!("alpha_wrap(points={cloud});");
        let w = warnings_for(&call);
        assert_eq!(w.len(), 1, "{call}");
        assert!(w[0].contains("alpha or offset must be given"), "{}", w[0]);
        assert!(eval_src(&call).bodies.is_empty(), "{call}");
    }
    assert!(!eval_src("alpha_wrap(1, points=[[1,2,3],[1,2,3]]);").bodies.is_empty());
}

#[test]
fn AlphaWrap__AnOffsetFinerThanItsNumbersWarns() {
    for call in [
        "alpha_wrap(1, 1e-14, points=[[1000,1000,1000],[1050,1000,1000]]);",
        "alpha_wrap(1e-14, 1e-14, points=[[1000,1000,1000]]);",
        "alpha_wrap(2, 1e-300) cube(10);",
        "alpha_wrap(10, 1e-10, points=[[1050,1000,1003],[1005,1000,1005]]);",
        "alpha_wrap(2, 1e-15) rotate([10,20,30]) cube(10);",
    ] {
        let w = warnings_for(call);
        assert_eq!(w.len(), 1, "{call}");
        assert!(w[0].contains("alpha or offset is too small"), "{}", w[0]);
    }
    // The children are left as they were.
    assert_near!(sole_body(&eval_src("alpha_wrap(2, 1e-300) cube(10);")).volume(), 1000.0, 1e-9);
}

#[test]
fn AlphaWrap__AnOffsetNearThePrecisionOfItsNumbersEnds() {
    // Rounding decides whether these can be wrapped; if not, that is said at once.
    for call in [
        "alpha_wrap(5, 1e-9, points=[[10,50,0],[70,70,90]]);",
        "alpha_wrap(30, 1e-9, points=[[85,0,30],[30,55,20],[100,10,50]]);",
        "alpha_wrap(2, 3e-8, points=[[5.5,9,9.5],[7.5,3.5,0.5],[9.5,9.5,1],[9.5,0.5,6.5],[6.5,9,1]]);",
    ] {
        let w = warnings_for(call);
        let e = eval_src(call);
        if w.is_empty() {
            assert_eq!(sole_body(&e).status(), MeshError::NoError, "{call}");
            assert!(sole_body(&e).volume() < 1e-12, "{call}");
        } else {
            assert!(w[0].contains("alpha or offset is too small"), "{}", w[0]);
        }
    }
}

#[test]
fn AlphaWrap__AnAlphaThatTakesTooManyPointsIsRefusedAtOnce() {
    for call in
        ["alpha_wrap(1e-5) cube(10);", "alpha_wrap(1e-300, 1) cube(10);", "alpha_wrap(1e-5, 1, points=[[0,0,0]]);"]
    {
        let w = warnings_for(call);
        assert_eq!(w.len(), 1, "{call}");
        assert!(w[0].contains("more than 5000000 points"), "{}", w[0]);
    }
    assert_near!(sole_body(&eval_src("alpha_wrap(1e-5) cube(10);")).volume(), 1000.0, 1e-9);
}

#[test]
fn AlphaWrap__ABallThatOnlyJustPassesBetweenTwoPlatesEnds() {
    // Two plates 2 apart with something in the middle, and an offset 35e-6 short of 1: the first ball comes in
    // half way between, that near the offset for a length of 0.5, which is too many steps to take.
    let e = eval_src(
        "alpha_wrap(2, 1 - 35e-6) polyhedron([for(z=[-1,1]) each [[-1.5,-8,z],[1.5,-8,z],[1.5,8,z],[-1.5,8,z]], \
         [0,0,0],[0,1e-3,0],[0,0,1e-3],[0,0,-1e-3],[0,-1e-3,0], [0,0,8],[0,1,8],[0,-1,8],[0,0,-8],[0,1,-8],[0,-1,-8]], \
         [[0,1,2],[0,2,3],[4,5,6],[4,6,7],[8,9,10],[8,11,12],[13,14,15],[16,17,18]]);",
    );
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(sole_body(&e).status(), MeshError::NoError);
    // The slab of the plates with their gap, which alpha bridges, and a blob above and below.
    assert_eq!(sole_body(&e).decompose().len(), 3);
    let max = sole_body(&e).bounding_box().max;
    assert_near!(max.z, 9.0, 0.2);
    assert_near!(max.y, 9.0, 0.2);
    assert_near!(max.x, 2.5, 0.2);
}

#[test]
fn AlphaWrap__FarApartPointsWithASmallOffsetAreBothWrapped() {
    // The box round them was moved by up to a millionth of their distance,
    // which left the first point outside it.
    let e = eval_src("alpha_wrap(1e-4, 1e-4, points=[[0,0,0],[1000,1000,1000]]);");
    let mut specks = sole_body(&e).decompose();
    assert_eq!(specks.len(), 2);
    specks.sort_by(|a, b| a.bounding_box().min.x.total_cmp(&b.bounding_box().min.x));
    for (speck, at) in specks.iter().zip([0.0, 1000.0]) {
        let (least, most) = distances_from(&speck.get_mesh_gl64(-1), [at; 3], [at + 1e-9; 3]);
        assert_near!(least, 1e-4, 1e-6);
        assert_near!(most, 1e-4, 1e-6);
    }
}

#[test]
fn AlphaWrap__TheSameWrapAtAnySize() {
    // Powers of two, so that nothing but the size differs.
    let shape = "alpha_wrap(points=S*[[0,0,0],[4,1,0],[1,5,1],[2,2,6],[5,5,5]]);";
    let at1 = eval_src(&format!("S=1; {shape}"));
    assert!(sole_body(&at1).volume() > 10.0);
    for n in [-60, -40, 40, 200] {
        let e = eval_src(&format!("S=pow(2,{n}); {shape}"));
        assert_eq!(e.bodies.len(), 1, "{n}");
        assert_near!(sole_body(&e).volume() * 2f64.powi(-3 * n), sole_body(&at1).volume(), 1e-9);
        assert_eq!(sole_body(&e).num_tri(), sole_body(&at1).num_tri(), "{n}");
    }
}

#[test]
fn AlphaWrap__SmallSpecksFarApartAreAllWrapped() {
    // Some corners of many cells are 1e-5 apart and the others 50: a sphere
    // through them is hard to work out, and the new points came to coincide.
    for seed in [100, 200, 500] {
        let e = eval_src(&format!(
            "p=[for(x=[0:2],y=[0:2],z=[0:2]) 40*[x,y,z]+rands(-10,10,3,{seed}+x*9+y*3+z)]; alpha_wrap(8, 2e-5, points=p);"
        ));
        assert_eq!(e.bodies.len(), 1, "{seed}");
        let specks = sole_body(&e).decompose();
        assert_eq!(specks.len(), 27, "{seed}");
        for s in &specks {
            let size = s.bounding_box().max - s.bounding_box().min;
            assert!(size.x.hypot(size.y).hypot(size.z) < 7e-5, "{seed}");
        }
    }
}

#[test]
fn AlphaWrap__ASkinTooLargeForADoubleWarns() {
    let w = warnings_for("alpha_wrap(1e307, 1e307, points=[[1.79e308,0,0]]);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("alpha_wrap: the skin is not manifold"), "{}", w[0]);
    // Its volume is, here.
    let v = warnings_for("alpha_wrap(1e200) cube(1);");
    assert_eq!(v.len(), 1);
    assert!(v[0].contains("too small or too large"), "{}", v[0]);
}

#[test]
fn AlphaWrap__ChildrenTooLargeForAFloatWarn() {
    let w = warnings_for("alpha_wrap() cube(1e60);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("too large to wrap"), "{}", w[0]);
}
