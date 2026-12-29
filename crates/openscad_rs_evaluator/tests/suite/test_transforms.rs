use crate::common::*;
use openscad_rs_evaluator::css_colors::parse_color;

// -- rotate ---------------------------------------------------------------

#[test]
fn Rotate__EulerAnglesRotateCubeAroundZ() {
    // A 1x2x3 cube (uncentered) rotated 90 deg around Z swaps its x/y extent.
    let e = eval_src("rotate([0,0,90]) cube([1,2,3]);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x - bbox.min.x, 2.0, 1e-6);
    assert_near!(bbox.max.y - bbox.min.y, 1.0, 1e-6);
    assert_near!(bbox.max.z - bbox.min.z, 3.0, 1e-6);
}

#[test]
fn Rotate__AxisAngleFormRotatesAroundArbitraryAxis() {
    // 180 deg around the X axis: volume/shape preserved (rigid rotation).
    let e = eval_src("rotate(180, [1,0,0]) cube([1,2,3], center=true);");
    assert_near!(e.bodies[0].solid().volume(), 6.0, 1e-6);
}

#[test]
fn Rotate__DefaultAxisIsZ() {
    let with_axis = eval_src("rotate(45, [0,0,1]) cube([2,4,1], center=true);");
    let without_axis = eval_src("rotate(45) cube([2,4,1], center=true);");
    let a = with_axis.bodies[0].solid().bounding_box();
    let b = without_axis.bodies[0].solid().bounding_box();
    assert_near!(a.max.x, b.max.x, 1e-6);
    assert_near!(a.max.y, b.max.y, 1e-6);
}

#[test]
fn Rotate__DegenerateZeroLengthAxisIsIdentity() {
    // axisAngleMatrix's own zero-length-axis guard (division by the axis'
    // own length would otherwise be a divide-by-zero) -- falls back to the
    // identity transform, matching the reference's own behavior for this
    // degenerate input.
    let e = eval_src("rotate(45, [0,0,0]) cube([1,2,3], center=true);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 0.5, 1e-9);
    assert_near!(bbox.max.y, 1.0, 1e-9);
    assert_near!(bbox.max.z, 1.5, 1e-9);
}

// -- scale / mirror -----------------------------------------------------

#[test]
fn Scale__ScalesEachAxisIndependently() {
    let e = eval_src("scale([2,3,4]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 2.0, 1e-9);
    assert_near!(bbox.max.y, 3.0, 1e-9);
    assert_near!(bbox.max.z, 4.0, 1e-9);
}

#[test]
fn Scale__ScalarBroadcastsToAllAxes() {
    let e = eval_src("scale(2) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 2.0, 1e-9);
    assert_near!(bbox.max.z, 2.0, 1e-9);
    assert_near!(bbox.min.z, 0.0, 1e-9);  // a scale must not translate (MSVC once made it)
}

#[test]
fn Mirror__PreservesVolumeAndFlipsPosition() {
    let e = eval_src("mirror([1,0,0]) translate([1,0,0]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, -2.0, 1e-9);
    assert_near!(bbox.max.x, -1.0, 1e-9);
    assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
}

// -- multmatrix -----------------------------------------------------------

#[test]
fn Multmatrix__PlainTranslationMatrixActsLikeTranslate() {
    let e = eval_src("multmatrix([[1,0,0,5],[0,1,0,0],[0,0,1,0],[0,0,0,1]]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 5.0, 1e-9);
    assert_near!(bbox.max.x, 6.0, 1e-9);
}

#[test]
fn Multmatrix__UndefArgumentIsANoOp() {
    let e = eval_src("multmatrix() cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 1.0, 1e-9);
}

#[test]
fn Multmatrix__ThreeByThreeMatrixIsPaddedWithZeroTranslation() {
    // toMat3x4's own rowAt() bounds-check fallback (0.0) for the missing
    // 4th column of a 3x3 input -- every other multmatrix test here uses a
    // full 4x4/4x3 matrix.
    let e = eval_src("multmatrix([[1,0,0],[0,1,0],[0,0,1]]) translate([2,0,0]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 2.0, 1e-9); // pure identity rotation, no added translation
    assert_near!(bbox.max.x, 3.0, 1e-9);
}

// -- no children ------------------------------------------------------------

#[test]
fn Transform3d__NoChildrenIsEmpty() {
    let e = eval_src("translate([1,0,0]);");
    assert!(e.bodies.is_empty());
}

// -- undef/omitted argument fallbacks -------------------------------------

#[test]
fn Transform3d__TranslateWithNoArgumentDefaultsToOrigin() {
    // toVec3's own final fallback (v is neither a number nor a list, e.g.
    // the monostate default an omitted "v" argument gets from getArg) --
    // every other translate() test in this suite passes a real vector.
    let e = eval_src("translate() cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 0.0, 1e-9);
    assert_near!(bbox.max.x, 1.0, 1e-9);
}

#[test]
fn Transform3d__ScalarTranslateIsIgnoredWithAWarning() {
    // OpenSCAD (2026.02.01, upstream builtin_translate) accepts only a
    // vec2 or vec3: translate(5) warns and leaves the object where it is.
    // This test once asserted [5,0,0] -- a guess the reference disproves.
    let e = eval_src("translate(5) cube(1);");
    let log = e.messages();
    assert!(!log.is_empty());
    assert!(log[0].contains("Unable to convert translate(5) parameter to a vec3 or vec2 of numbers"));
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 0.0, 1e-9);
    assert_near!(bbox.min.y, 0.0, 1e-9);
    assert_near!(bbox.min.z, 0.0, 1e-9);
}

#[test]
fn Transform3d__TwoElementVectorZPadsToZero() {
    let e = eval_src("translate([3,4]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 3.0, 1e-9);
    assert_near!(bbox.min.y, 4.0, 1e-9);
    assert_near!(bbox.min.z, 0.0, 1e-9);
}

// -- resize -----------------------------------------------------------

#[test]
fn Resize__RescalesToExactTargetDimensions() {
    let e = eval_src("resize([10,20,30]) cube(1);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 10.0, 1e-6);
    assert_near!(bbox.max.y, 20.0, 1e-6);
    assert_near!(bbox.max.z, 30.0, 1e-6);
}

#[test]
fn Resize__ZeroComponentLeavesThatAxisUnscaled() {
    let e = eval_src("resize([0,10,0]) cube([1,1,1]);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 1.0, 1e-9); // unscaled
    assert_near!(bbox.max.y, 10.0, 1e-9);
    assert_near!(bbox.max.z, 1.0, 1e-9); // unscaled
}

// `auto` scales the zero-valued axes by the factor of whichever axis asked
// for the LARGEST new size. Every expectation below was confirmed against
// real OpenSCAD 2022.08.22; before this, `auto` was accepted and ignored.
#[test]
fn Resize__AutoScalesZeroAxesByTheLargestRequestedAxisFactor() {
    // Bare `true` covers all three axes: 20/5 = 4x on X, so Y and Z too.
    let all_axes = eval_src("resize([20,0,0], true) cube(5);");
    let bbox = all_axes.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 20.0, 1e-9);
    assert_near!(bbox.max.y, 20.0, 1e-9);
    assert_near!(bbox.max.z, 20.0, 1e-9);

    // Named form is identical to the positional one.
    let named = eval_src("resize([20,0,0], auto=true) cube(5);");
    let nbox = named.bodies[0].solid().bounding_box();
    assert_near!(nbox.max.y, 20.0, 1e-9);

    // A per-axis list only auto-scales the axes it names.
    let per_axis = eval_src("resize([20,0,0], [false,true,false]) cube(5);");
    let pbox = per_axis.bodies[0].solid().bounding_box();
    assert_near!(pbox.max.x, 20.0, 1e-9);
    assert_near!(pbox.max.y, 20.0, 1e-9);
    assert_near!(pbox.max.z, 5.0, 1e-9); // not auto -- left alone
}

#[test]
fn Resize__AutoFactorComesFromTheLargestNewsizeNotTheFirst() {
    // span (5,10,20); newsize (20,30,0). The largest requested size is 30
    // on Y, so the auto Z axis scales by 30/10 = 3 -> 60, NOT by X's 20/5.
    let e = eval_src("resize([20,30,0], true) cube([5,10,20]);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 20.0, 1e-9);
    assert_near!(bbox.max.y, 30.0, 1e-9);
    assert_near!(bbox.max.z, 60.0, 1e-9);
}

#[test]
fn Resize__AutoWithNoRequestedSizeIsANoOp() {
    let e = eval_src("resize([0,0,0], true) cube(5);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 5.0, 1e-9);
    assert_near!(bbox.max.y, 5.0, 1e-9);
    assert_near!(bbox.max.z, 5.0, 1e-9);
}

#[test]
fn Resize__AutoFalseLeavesZeroAxesUnscaled() {
    let e = eval_src("resize([20,0,0], false) cube(5);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 20.0, 1e-9);
    assert_near!(bbox.max.y, 5.0, 1e-9);
    assert_near!(bbox.max.z, 5.0, 1e-9);
}

// -- 2D transform dispatch (a transform's child is a CrossSection, not a
// Manifold -- resolved per-body at generate time) ---------------------------

#[test]
fn Transform2d__TranslateMovesACircle() {
    let e = eval_src("translate([5,0]) circle(r=1, $fn=32);");
    assert!(e.bodies[0].section.is_some());
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 4.0, 0.01);
    assert_near!(bounds.max.x, 6.0, 0.01);
}

#[test]
fn Transform2d__ScalePreservesAreaRatio() {
    let e = eval_src("scale([2,3]) square([1,1]);");
    assert_near!(e.bodies[0].flat().area(), 6.0, 1e-9);
}

#[test]
fn Transform2d__ScalarRotateAppliesAngleDirectly() {
    let a = eval_src("rotate(90) square([4,2]);");
    let bounds = a.bodies[0].flat().bounds();
    assert_near!(bounds.max.x - bounds.min.x, 2.0, 1e-6);
    assert_near!(bounds.max.y - bounds.min.y, 4.0, 1e-6);
}

#[test]
fn Transform2d__VectorRotateUsesThirdComponentAsAngle() {
    // applyTransform2d's own "a" argument can also be a [x,y,z] vector
    // (matching the 3D rotate() call shape) -- only the z component is
    // actually used as the 2D rotation angle.
    let with_vec = eval_src("rotate([0,0,90]) square([4,2]);");
    let with_scalar = eval_src("rotate(90) square([4,2]);");
    let a = with_vec.bodies[0].flat().bounds();
    let b = with_scalar.bodies[0].flat().bounds();
    assert_near!(a.max.x - a.min.x, b.max.x - b.min.x, 1e-6);
    assert_near!(a.max.y - a.min.y, b.max.y - b.min.y, 1e-6);
}

#[test]
fn Transform2d__VectorRotateWithNoZComponentDefaultsToZeroAngle() {
    let e = eval_src("rotate([0,0]) square([4,2]);");
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.max.x - bounds.min.x, 4.0, 1e-6);
    assert_near!(bounds.max.y - bounds.min.y, 2.0, 1e-6);
}

#[test]
fn Transform2d__ScalarScaleBroadcastsToBothAxes() {
    let e = eval_src("scale(2) square([1,1]);");
    assert_near!(e.bodies[0].flat().area(), 4.0, 1e-9);
}

#[test]
fn Transform2d__MirrorFlipsAcrossAxis() {
    let e = eval_src("mirror([1,0]) translate([2,0]) square([1,1]);");
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, -3.0, 1e-9);
    assert_near!(bounds.max.x, -2.0, 1e-9);
}

#[test]
fn Transform2d__MultmatrixActsLikeTranslate() {
    let e = eval_src("multmatrix([[1,0,0,5],[0,1,0,0],[0,0,1,0],[0,0,0,1]]) square([1,1]);");
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 5.0, 1e-9);
    assert_near!(bounds.max.x, 6.0, 1e-9);
}

#[test]
fn Transform2d__MultmatrixUndefArgumentIsANoOp() {
    let e = eval_src("multmatrix() square([1,1]);");
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.max.x, 1.0, 1e-9);
}

// -- color ------------------------------------------------------------

#[test]
fn Color__NamedColorSetsRgbaOnDescendant() {
    let e = eval_src("color(\"red\") cube(1);");
    assert!(e.bodies[0].color.is_some());
    assert_float_eq!(e.bodies[0].color.unwrap()[0], 1.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[1], 0.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[2], 0.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[3], 1.0);
}

#[test]
fn Color__RgbListDefaultsAlphaToOne() {
    let e = eval_src("color([0,0.5,1]) cube(1);");
    assert_float_eq!(e.bodies[0].color.unwrap()[3], 1.0);
}

#[test]
fn Color__RgbaListAlphaIsReplacedBySeparateAlphaArgument() {
    // As OpenSCAD: a numeric `alpha` replaces c[3]. This test used to assert
    // the opposite; the 2026.02.01 binary's 3MF export writes #00FF00B2 for
    // color([0,1,0,0.2], 0.7), i.e. alpha 0.7.
    let e = eval_src("color([0,0.5,1,0.25], 0.9) cube(1);");
    assert_float_eq!(e.bodies[0].color.unwrap()[3], 0.9);
}

#[test]
fn Color__HexColorParses() {
    let e = eval_src("color(\"#00ff00\") cube(1);");
    assert_float_eq!(e.bodies[0].color.unwrap()[0], 0.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[1], 1.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[2], 0.0);
}

#[test]
fn Color__HexColorUppercaseDigitsParse() {
    let e = eval_src("color(\"#00FF00\") cube(1);");
    assert_float_eq!(e.bodies[0].color.unwrap()[0], 0.0);
    assert_float_eq!(e.bodies[0].color.unwrap()[1], 1.0);
}

#[test]
fn Color__ShortHexColorParses() {
    // hexDigit's 3-char short form (#RGB, each digit doubled) -- every
    // other hex test here uses the full 6-digit form.
    let e = eval_src("color(\"#0f0\") cube(1);");
    assert_float_eq!(e.bodies[0].color.unwrap()[0], 0.0);
    assert_near!(e.bodies[0].color.unwrap()[1], 1.0, 1e-6);
    assert_float_eq!(e.bodies[0].color.unwrap()[2], 0.0);
}

// color() reads a colour as OpenSCAD does. Before, an unreadable colour
// drew white, `transparent` was opaque black, and rebeccapurple, xkcd names
// and hex with alpha were all unreadable.

fn expect_color(e: &Evaluated, rgba: [f64; 4]) {
    let color = e.bodies[0].color.expect("a colour");
    for i in 0..4 {
        assert_near!(color[i], rgba[i], 1e-6);
    }
}

#[test]
fn Color__RebeccapurpleIsACssName() {
    let r = eval_src("color(\"RebeccaPurple\") cube(1);");
    expect_color(&r, [0x66 as f64 / 255.0, 0x33 as f64 / 255.0, 0x99 as f64 / 255.0, 1.0]);
    assert!(r.messages().is_empty());
}

#[test]
fn Color__TransparentHasAlphaZero() {
    let r = eval_src("color(\"transparent\") cube(1);");
    expect_color(&r, [0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn Color__XkcdNamesNeedThePrefixAndIgnoreCase() {
    let r = eval_src("color(\"XKCD:Dark Mint\") cube(1);");
    expect_color(&r, [0x48 as f64 / 255.0, 0xc0 as f64 / 255.0, 0x72 as f64 / 255.0, 1.0]);
    // A name with a slash, as the survey spells it.
    let s = eval_src("color(\"xkcd:green/yellow\") cube(1);");
    assert!(s.bodies[0].color.is_some());
    // Without the prefix an xkcd-only name is not a colour.
    let t = eval_src("color(\"dark mint\") cube(1);");
    assert!(!t.bodies[0].color.is_some());
    assert_eq!(t.messages().len(), 1);
}

#[test]
fn Color__HexWithAlphaKeepsItsAlpha() {
    let a = eval_src("color(\"#ff000080\") cube(1);");
    expect_color(&a, [1.0, 0.0, 0.0, 0x80 as f64 / 255.0]);
    let b = eval_src("color(\"#f008\") cube(1);");
    expect_color(&b, [1.0, 0.0, 0.0, 8.0 / 15.0]);
}

#[test]
fn Color__AlphaArgumentReplacesAnyAlpha() {
    let a = eval_src("color(\"#ff000080\", alpha = 1) cube(1);");
    expect_color(&a, [1.0, 0.0, 0.0, 1.0]);
    // Even a four-element list's own alpha.
    let b = eval_src("color([0, 1, 0, 0.2], 0.7) cube(1);");
    expect_color(&b, [0.0, 1.0, 0.0, 0.7]);
}

#[test]
fn Color__ShortListsFillWithOne() {
    let r = eval_src("color([0.5]) cube(1);");
    expect_color(&r, [0.5, 1.0, 1.0, 1.0]);
}

#[test]
fn Color__UnreadableColorWarnsAndLeavesTheChildrenAlone() {
    for bad in ["not_a_real_color", "#12345", "#zzz"] {
        let r = eval_src(&format!("color(\"{bad}\") cube(1);"));
        assert!(!r.bodies[0].color.is_some());
        assert_eq!(r.messages().len(), 1);
        assert!(r.messages()[0].contains(&format!("Unable to parse color \"{bad}\"")));
    }
    // An outer colour survives an unreadable inner one.
    let r = eval_src("color(\"red\") color(\"bogus\") cube(1);");
    expect_color(&r, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn Color__NonStringNonListSetsNoColor() {
    // OpenSCAD's unset colour is (-1,-1,-1,-1), not a colour: no warning,
    // and `alpha` alone cannot make one.
    for src in ["color(42) cube(1);", "color(alpha = 0.5) cube(1);"] {
        let r = eval_src(src);
        assert!(!r.bodies[0].color.is_some());
        assert!(r.messages().is_empty());
        assert_near!(r.bodies[0].solid().volume(), 1.0, 1e-9);
    }
}

#[test]
fn Color__OutOfRangeComponentsAndAlphaWarn() {
    let r = eval_src("color([2, 0, 0], alpha = -1) cube(1);");
    assert_eq!(r.messages().len(), 2);
    assert!(r.messages()[0].contains("color() expects numbers between 0.0 and 1.0. Value of 2.0 is out of range"));
    assert!(r.messages()[1].contains("color() expects alpha between 0.0 and 1.0. Value of -1.0 is out of range"));
}

#[test]
fn Color__CssNamesAreSinglePrecisionAndTheRestDouble() {
    assert_eq!(parse_color("LightGoldenRodYellow").unwrap()[0], 0.9803921580314636);
    assert_eq!(parse_color("#fafad2").unwrap()[0], 250.0 / 255.0);
    assert_eq!(parse_color("rebeccapurple").unwrap()[0], 0x66 as f64 / 255.0);
    assert_eq!(parse_color("xkcd:light blue").unwrap()[1], 0xd0 as f64 / 255.0);
    assert_eq!(parse_color("darkslategrey"), parse_color("darkslategray"));
}

#[test]
fn Color__WhatOnlyLooksLikeAColorIsNone() {
    for text in [
        "", " red", "red ", "fff", "#", "#12", "#12345", "#1234567", "#123456789", "#12g", "#fff ", "#+12", "puke",
        "xkcd:", "xkcd:#fff", "xkcd:transparent", "#é1", "xkcdé",
    ] {
        assert_eq!(parse_color(text), None, "{text}");
    }
}

#[test]
fn Color__WhatIsNotANumberInAListIsZero() {
    expect_color(&eval_src("color([true, \"a\", undef]) cube(1);"), [0.0, 0.0, 0.0, 1.0]);
    expect_color(&eval_src("color([1, [1], 0, 0.5, 0.7]) cube(1);"), [1.0, 0.0, 0.0, 0.5]);
    expect_color(&eval_src("color([]) cube(1);"), [1.0; 4]);
}

#[test]
fn Color__AWarningRoundsTheSinglePrecisionValue() {
    let r = eval_src("color([1.05, 2.35, -7.77], 1.04) cube(1);");
    assert_eq!(r.messages().len(), 4);
    for (message, shown) in r.messages().iter().zip(["1.0", "2.3", "-7.8", "1.0"]) {
        assert!(message.contains(&format!("Value of {shown} is out of range")), "{message}");
    }
    expect_color(&r, [1.05, 2.35, -7.77, 1.04]); // used as it is
}

#[test]
fn Color__AlphaIsCheckedWithoutAColorToo() {
    let r = eval_src("color(\"nosuch\", 2) cube(1);");
    assert_eq!(r.messages().len(), 2);
    assert!(r.messages()[0].contains("Unable to parse color \"nosuch\""));
    assert!(r.messages()[1].contains("Value of 2.0 is out of range"));
    assert!(r.bodies[0].color.is_none());
    assert!(eval_src("color(\"red\", 0/0) cube(1);").messages().is_empty());
}

#[test]
fn Color__NoChildrenIsEmpty() {
    let e = eval_src("color(\"red\");");
    assert!(e.bodies.is_empty());
}
