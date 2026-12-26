use crate::common::*;
use openscad_rs_evaluator::segments::Discretizer;
use std::f64::consts::PI;

// Curve discretization: $fn/$fe/$fa/$fs -> segments, slices and outline
// splits, as OpenSCAD's CurveDiscretizer computes them. Every expected
// number below is the OpenSCAD 2026.02.01 binary's own (run with
// --enable=discretization-by-error for the $fe cases): vertex counts of the
// 2D output, triangle counts and volumes of the 3D. Several were wrong here
// before the port -- see each test.

fn vertices2d(src: &str) -> usize {
    let e = eval_src(src);
    assert_eq!(e.bodies.len(), 1);
    e.bodies[0].section.as_ref().map_or(0, |s| s.num_vert())
}
fn solid(e: &Evaluated) -> &Solid {
    assert_eq!(e.bodies.len(), 1);
    e.bodies[0].solid()
}

// -- $fe -------------------------------------------------------------------

#[test]
fn Discretizer__FeSetsTheCircleSegmentCount() {
    assert_eq!(vertices2d("circle(r=10, $fe=0.1);"), 23);      // pi / acos(1 - 0.01) = 22.2, ceiled
    assert_eq!(vertices2d("circle(r=10, $fe=3);"), 5);         // fe/r past 0.19098: the 5 floor
    assert_eq!(vertices2d("circle(r=10, $fe=0.1, $fn=7);"), 7); // $fn wins
}

#[test]
fn Discretizer__FeIgnoresFaAndFs() {
    assert_eq!(vertices2d("circle(r=10, $fe=0.1, $fa=1, $fs=0.1);"), 23);
}

#[test]
fn Discretizer__ANegativeOrZeroFeFallsBackToFaFs() {
    assert_eq!(vertices2d("circle(r=10, $fe=0);"), vertices2d("circle(r=10);"));
    assert_eq!(vertices2d("circle(r=10, $fe=-1);"), vertices2d("circle(r=10);"));
}

#[test]
fn Discretizer__FeIsAdvertised() {
    // A failed assert() throws, failing the test.
    eval_src("assert(supported_feature(\"discretization-by-error\") == 1);");
}

#[test]
fn Discretizer__FeArcsScaleTheUnceiledCount() {
    // n = 5.2 for fe/r = 0.18: a 270-degree arc is ceil(5.2 * 0.75) = 4 here,
    // where the $fa/$fs rule would ceil n first and give 5.
    let d = Discretizer { fn_: 0.0, fe: 1.8, fa: 12.0, fs: 2.0 };
    let n = PI / (1.0 - 0.18_f64).acos();
    assert!(n > 5.0);
    assert!(n < 6.0);
    assert_eq!(d.circular(10.0, 270.0), Some((n * 0.75).ceil() as i32));
}

// -- $fn -------------------------------------------------------------------

#[test]
fn Discretizer__AFractionalFnRoundsUp() {
    // Was truncated: 5.5 gave 5, OpenSCAD gives 6.
    assert_eq!(vertices2d("circle(r=10, $fn=5.5);"), 6);
}

// -- rotate_extrude ----------------------------------------------------------

#[test]
fn Discretizer__PartialRotateExtrudeUsesItsShareOfTheCircle() {
    // Used to pack the whole circle's 30 segments into the 90 degrees (244
    // triangles).
    let e = eval_src("rotate_extrude(angle=90) translate([10,0]) square(2);");
    assert_eq!(solid(&e).num_tri(), 68);
    assert_near!(solid(&e).volume(), 68.6718, 1e-3);
}

#[test]
fn Discretizer__AShortArcCanHaveFewerThanThreeSections() {
    // ceil(10 * 45/360) = 2, which Manifold's Revolve cannot draw.
    let e = eval_src("rotate_extrude(angle=45, $fn=10) translate([10,0]) square(2);");
    assert_eq!(solid(&e).num_tri(), 20);
    assert_near!(solid(&e).volume(), 33.6761, 1e-3);
    let neg = eval_src("rotate_extrude(angle=-45, $fn=10) translate([10,0]) square(2);");
    assert_near!(solid(&neg).volume(), 33.6761, 1e-3); // not inside out
}

#[test]
fn Discretizer__FeSizesRotateExtrudeArcs() {
    let e = eval_src("rotate_extrude(angle=270, $fe=0.3) translate([10,0]) square(2);");
    assert_eq!(solid(&e).num_tri(), 92);
    assert_near!(solid(&e).volume(), 201.0609, 1e-3);
}

// -- linear_extrude ----------------------------------------------------------

#[test]
fn Discretizer__TwistWithoutSlicesIsSlicedByTheHelix() {
    // Was ONE slice: the 180-degree turn collapsed to a straight prism.
    // Volume also pins the side-quad diagonals (shorter one, as upstream).
    let e = eval_src("linear_extrude(height=10, twist=180) square(5);");
    assert_eq!(solid(&e).num_tri(), 332);
    assert_near!(solid(&e).volume(), 254.2261, 1e-3);
}

#[test]
fn Discretizer__SlicesMeansThatManySlices() {
    // Was one more: slices went to Manifold as nDivisions.
    let e = eval_src("linear_extrude(height=10, twist=90, slices=4, $fn=4) square(5);");
    assert_eq!(solid(&e).num_tri(), 36);
    assert_near!(solid(&e).volume(), 275.5469, 1e-3);
}

#[test]
fn Discretizer__FeSlicesATwist() {
    let e = eval_src("linear_extrude(height=10, twist=360, $fe=0.1) square(5);");
    assert_eq!(solid(&e).num_tri(), 476);
    assert_near!(solid(&e).volume(), 254.5042, 1e-3);
}

#[test]
fn Discretizer__NonUniformScaleWithTwistSplitsTheOutline() {
    let e = eval_src("linear_extrude(height=10, scale=[2,0.5], twist=90) square(5);");
    assert_eq!(solid(&e).num_tri(), 320);
    assert_near!(solid(&e).volume(), 271.6205, 1e-3);
}

#[test]
fn Discretizer__SegmentsZeroTurnsOutlineSplittingOff() {
    let split = eval_src("linear_extrude(height=10, twist=90) square(5);");
    let plain = eval_src("linear_extrude(height=10, twist=90, segments=0) square(5);");
    assert!(solid(&plain).num_tri() < solid(&split).num_tri());
}

#[test]
fn Discretizer__NegativeFnWarnsAndCountsAsZero() {
    // OpenSCAD 2026.11-RC1: the warning, then the $fa/$fs default's 16.
    let e = eval_src("circle(5, $fn=-3);");
    let log = e.messages();
    assert!(any_contains(&log, "$fn negative - setting to 0"));
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].flat().num_vert(), 16);
}

#[test]
fn Discretizer__NonUniformScaleSlicesTheDiagonalIntoFsPieces() {
    // ceil(sqrt(1 + 10^2) / $fs) = 6 slices, so 7 rings of 4: OpenSCAD
    // 2026.11-RC1 exports 28 vertices and 52 triangles. The area grows
    // linearly with height, so the volume is exactly 10 * (1 + 2) / 2.
    let e = eval_src("linear_extrude(height=10, scale=[2,1]) square(1);");
    assert_eq!(solid(&e).num_vert(), 28);
    assert_eq!(solid(&e).num_tri(), 52);
    assert_near!(solid(&e).volume(), 15.0, 1e-9);
}

#[test]
fn Discretizer__SegmentsSplitsTheOutlineEvenlyUpToTheTarget() {
    // segments=16 on a square: every edge ties for longest each round, so
    // each gets four pieces. 5 rings of 16 -- OpenSCAD 2026.11-RC1 exports
    // 80 vertices and 156 triangles.
    let e = eval_src("linear_extrude(height=10, twist=90, segments=16, slices=4) square(10, center=true);");
    assert_eq!(solid(&e).num_vert(), 80);
    assert_eq!(solid(&e).num_tri(), 156);
}
