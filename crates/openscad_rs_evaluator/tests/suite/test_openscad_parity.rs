//! Behaviour checked case by case against OpenSCAD 2026.02.01 (and upstream master's source where newer)
//! in the 2026-10 builtin parity audit. Each expectation is what the reference binary did; the comment
//! names the way this evaluator used to differ.

use crate::common::*;
use crate::test_use::{Dir, FileRun};
use openscad_rs_parser::get_program_from_file;
use std::borrow::Borrow;

struct Outcome {
    log: Vec<String>,
    /// Of all the outlines, and of all the solids.
    area: f64,
    volume: f64,
    bodies: usize,
}
fn try_run(src: &str) -> EvalResult<Outcome> {
    let mut e = prepare(src, EvalOptions::default());
    let bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true)?;
    let mut r = Outcome { log: e.messages(), area: 0.0, volume: 0.0, bodies: 0 };
    // Only what an export would write: not `%` scenery, not `#` ghosts.
    for b in bodies.iter().filter(|b| !b.is_modifier_ghost()) {
        let solid = b.body.as_ref().filter(|s| !s.is_empty());
        match (&b.section, solid) {
            (Some(section), _) => r.area += section.area(),
            (None, Some(solid)) => r.volume += solid.volume(),
            _ => {}
        }
        r.bodies += usize::from(b.section.as_ref().is_some_and(|s| !s.is_empty()) || solid.is_some());
    }
    Ok(r)
}
fn run(src: &str) -> Outcome {
    try_run(src).unwrap_or_else(|e| panic!("{e}"))
}
fn logged(r: impl Borrow<Outcome>, text: &str) -> bool {
    any_contains(&r.borrow().log, text)
}
fn assert_error(src: &str) -> String {
    try_run(src).err().map_or(String::new(), |e| e.to_string())
}
fn section_bounds(src: &str) -> Rect {
    let sections = evaluate_src(src).bodies.into_iter().filter_map(|b| b.section);
    sections.map(|s| s.bounds()).reduce(|a, b| a.union_rect(&b)).unwrap()
}
fn solid_bounds(src: &str) -> Box3 {
    let solids = evaluate_src(src).bodies.into_iter().filter_map(|b| b.body);
    solids.filter(|b| !b.is_empty()).fold(Box3::default(), |all, b| all.union_box(&b.bounding_box()))
}
/// A file of one test's own.
struct TempFile(String);
impl TempFile {
    fn new(name: &str, content: &str) -> Self {
        let path = temp_path(name);
        std::fs::write(&path, content).unwrap();
        TempFile(path)
    }
}
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
/// What the script at a path says when it is run.
fn said_by_file(path: &str) -> Vec<String> {
    let mut run = FileRun::new(&get_program_from_file(path, false).unwrap().nodes, path, EvalOptions::default());
    run.run(true);
    let log = RefCell::borrow(&run.log).clone();
    log
}
/// The same, with only the file's name and the line where a message has a place.
fn said_short(path: &str) -> Vec<String> {
    let short = |m: &String| {
        let Some((text, place)) = m.split_once(" in file ") else { return m.clone() };
        let (file, line) = place.split_once(", line ").unwrap();
        format!("{text} {}, line {line}", file_name(file))
    };
    said_by_file(path).iter().map(short).collect()
}
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap()
}

// -- crashes -----------------------------------------------------------------

// An index past the end of `points` read out of bounds: SIGBUS at 1e8, and
// silent undefined behaviour at smaller values.
#[test]
fn Parity__PolygonOutOfRangeIndexIsDroppedWithAWarning() {
    let r = run("polygon([[0,0],[10,0],[10,10],[0,10]], [[0,1,2,100000000]]);");
    assert!(logged(&r, "Point index 100000000 is out of bounds (from paths[0][3])"));
    assert_near!(r.area, 50.0, 1e-9);
}

// rands() with an infinite count saturated to INT_MAX and hung.
#[test]
fn Parity__RandsInfiniteCountResetsToOne() {
    let r = run("echo(rands(0,1,1/0,1));");
    assert!(logged(&r, "rands() cannot create an infinite number of results"));
    assert!(logged(&r, "resetting number of results to 1"));
    assert!(logged(&r, "ECHO: [0.997185]"));
}

// A point at infinity reached Clipper2 and its range exception aborted the
// whole render; OpenSCAD makes the point [0,0] and carries on.
#[test]
fn Parity__PolygonNonFinitePointBecomesOriginNotAnAbort() {
    let r = run("polygon([[0,0],[10,0],[10,10],[0,10],[5,1/0]]); translate([20,0]) square(1);");
    assert!(logged(&r, "Unable to convert points[4] = [5, inf] to a vec2 of numbers"));
    assert_near!(r.area, 100.0 + 1.0, 1e-9);
}

// Any 2D boolean or offset over coordinates beyond Clipper2's range threw
// out of the whole render. The node is now dropped with a warning.
#[test]
fn Parity__Oversized2DOperationIsSkippedNotFatal() {
    let r = run("union(){ square(1e20); square(1); } translate([20,0,0]) cube(1);");
    assert!(logged(&r, "coordinates too large for 2D geometry"));
    assert_near!(r.volume, 1.0, 1e-9);
}

// -- polygon/square/circle argument handling ----------------------------------

#[test]
fn Parity__PolygonBadInputIsRepairedAsUpstreamDoes() {
    // A malformed point becomes [0,0]: the square loses a corner.
    let mut r = run("polygon([[0,0],[10,\"a\"],[10,10],[0,10]]);");
    assert!(logged(&r, "Unable to convert points[1] = [10, \"a\"] to a vec2 of numbers"));
    assert_near!(r.area, 50.0, 1e-9);
    // paths that is not a list of lists: every entry is reported, and with
    // no path left the points draw as one outline.
    r = run("polygon([[0,0],[10,0],[10,10],[0,10]], [0,1,2]);");
    assert!(logged(&r, "Unable to convert paths[0] = 0 to a vector of numbers"));
    assert_near!(r.area, 100.0, 1e-9);
    r = run("polygon([[0,0],[10,0],[10,10],[0,10]], \"abc\");");
    assert!(logged(&r, "Unable to convert paths = \"abc\""));
    assert_near!(r.area, 100.0, 1e-9);
    // A string index is skipped; a negative one is point 0, as built.
    r = run("polygon([[0,0],[10,0],[10,10],[0,10]], [[0,1,\"a\",3]]);");
    assert!(logged(&r, "Unable to convert paths[0][2] = \"a\" to a number"));
    assert_near!(r.area, 50.0, 1e-9);
    // A missing points list no longer stops the script.
    r = run("polygon(); square(1);");
    assert!(logged(&r, "Unable to convert points = undef to a vector of coordinates"));
    assert_near!(r.area, 1.0, 1e-9);
}

#[test]
fn Parity__SquareAndCircleKeepTheirDefaultsForBadSizes() {
    let mut r = run("square([3]);");
    assert!(logged(&r, "Unable to convert square(size=[3], ...) parameter to a number or a vec2 of numbers"));
    assert_near!(r.area, 1.0, 1e-9);
    r = run("square([3,4,5]);"); // a vec2 is exactly two numbers
    assert_near!(r.area, 1.0, 1e-9);
    r = run("circle(\"a\", $fn=4);"); // r stays 1, not 0
    assert_near!(r.area, 2.0, 1e-9);
    // circle(r, d): both positional, d wins with upstream's warning.
    r = run("circle(3, 5, $fn=4);");
    assert!(logged(&r, "Ignoring radius argument \"r\" as diameter \"d\" is defined too."));
    assert_near!(r.area, 2.0 * 2.5 * 2.5, 1e-9);
}

#[test]
fn Parity__SquareCentersOnlyForARealBool() {
    for c in ["1", "\"yes\"", "[1]"] {
        let e = evaluate_src(&format!("square(2, center={c});"));
        assert_eq!(e.bodies.len(), 1);
        assert_near!(e.bodies[0].flat().bounds().min.x, 0.0, 1e-12);
    }
    let e = evaluate_src("square(2, center=true);");
    assert_near!(e.bodies[0].flat().bounds().min.x, -1.0, 1e-12);
}

// -- rands ---------------------------------------------------------------------

#[test]
fn Parity__RandsMatchesUpstreamForOddArguments() {
    // Reversed bounds are swapped, not fed backwards to the distribution.
    assert!(logged(run("echo(rands(1,0,3,7));"), "ECHO: [0.227339, 0.318972, 0.978223]"));
    // The count is |count|, truncated.
    assert!(logged(run("echo(rands(0,1,-2,7));"), "ECHO: [0.227339, 0.318972]"));
    // A non-integer seed is hashed as upstream does, not truncated to 1.
    assert!(!(logged(run("echo(rands(0,1,1,1.5) == rands(0,1,1,1));"), "ECHO: true")));
    // An infinite bound is reset with upstream's two warnings.
    let r = run("echo(rands(0,1/0,1,1));");
    assert!(logged(&r, "rands() range max cannot be infinite"));
    assert!(logged(&r, "resetting to 89884656743115785407263711865852178399035283762922498299458738401578630390014"));
}

// -- transforms ----------------------------------------------------------------

// A transform out of the XY plane rides on a 2D shape for display, but every
// 2D operation sees it projected, as OpenSCAD's F6 does. union, offset, hull
// and linear_extrude used the shape as if the transform had not happened.
#[test]
fn Parity__OperationsSeeA2DShapesOutOfPlaneTransformProjected() {
    assert_near!(
        section_bounds("union(){ multmatrix([[1,0,0,1],[0,1,0,0],[0,0,1,3]]) square(1); translate([5,0]) square(1); }")
            .min
            .x,
        1.0,
        1e-9
    );
    let b = solid_bounds("linear_extrude(1) multmatrix([[1,0.5,0,1],[0,1,0,2],[0,0,1,3]]) square([1,2]);");
    assert_near!(b.min.x, 1.0, 1e-9);
    assert_near!(b.max.x, 3.0, 1e-9);
    assert_near!(b.max.y, 4.0, 1e-9);
    // A quarter turn out of the plane is singular: the shape is removed.
    let r = run("linear_extrude(1) rotate([90,0,0]) square(1); cube(0.5);");
    assert!(logged(&r, "Scaling a 2D object with 0 - removing object"));
    assert_near!(r.volume, 0.125, 1e-9);
}

#[test]
fn Parity__TwoDRotateHonoursTheAxisAndResizeWorks() {
    // v=[0,0,-1] turns the other way (it used to be ignored for 2D).
    assert_near!(section_bounds("rotate(a=30, v=[0,0,-1]) square([1,2]);").min.y, -0.5, 1e-9);
    let r = section_bounds("resize([10,20]) square([1,2]);");
    assert_near!(r.max.x, 10.0, 1e-9);
    assert_near!(r.max.y, 20.0, 1e-9);
    // A negative newsize leaves its axis alone.
    assert_near!(solid_bounds("resize([-10,20,30]) cube([1,2,3]);").max.x, 1.0, 1e-9);
}

#[test]
fn Parity__TransformArgumentsFollowUpstream() {
    // mirror with a zero normal is the identity, not a deletion.
    assert_near!(run("mirror([0,0,0]) cube([1,2,3]);").volume, 6.0, 1e-9);
    // multmatrix fills from the identity and divides by [3][3].
    assert_near!(run("multmatrix([[2,0],[0,3]]) cube([1,2,3]);").volume, 36.0, 1e-9);
    assert_near!(run("multmatrix([[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,2]]) cube([1,2,3]);").volume, 0.75, 1e-9);
    // Arguments a transform cannot use are ignored with upstream's warning.
    let mut r = run("scale([2]) cube(1);");
    assert!(logged(&r, "Unable to convert scale([2]) parameter to a number, a vec3 or vec2 of numbers or a number"));
    assert_near!(r.volume, 1.0, 1e-9);
    r = run("rotate(a=[10,20,30], v=[1,0,0]) cube(1);");
    assert!(logged(&r, "When parameter a is supplied as vector, v is ignored"));
    // A NaN in the final matrix removes the object, with upstream's warning.
    r = run("scale(0/0) cube(1); translate([3,0,0]) cube(1);");
    assert!(logged(&r, "Transformation matrix contains Not-a-Number and/or Infinity - removing object."));
    assert_near!(r.volume, 1.0, 1e-9);
}

// -- modifiers and operands ------------------------------------------------------

#[test]
fn Parity__BackgroundStatementIsNotAnOperand() {
    assert_near!(run("difference(){ %cube(2); translate([1,1,1]) cube(2); }").volume, 8.0, 1e-9);
    assert_near!(run("intersection(){ cube(2); %translate([5,0,0]) cube(1); }").volume, 8.0, 1e-9);
    // ...but a module or union() holding only `%` is an empty operand.
    assert_near!(run("module m(){ %cube(3); } intersection(){ cube(2); m(); }").volume, 0.0, 1e-9);
}

// A `#` operand is merged AND drawn as a ghost; the ghost used to be
// exported (and re-used by an outer boolean) as real geometry.
#[test]
fn Parity__HighlightedOperandIsNotExportedTwice() {
    let e = evaluate_src("difference(){ cube(2); #translate([1,1,1]) cube(2); }");
    let mut exported = 0.0;
    let mut ghost = false;
    for b in &e.bodies {
        if b.role == BodyRole::HighlightGhost {
            ghost = true;
        } else if b.body.is_some() {
            exported += b.solid().volume();
        }
    }
    assert!(ghost);
    assert_near!(exported, 7.0, 1e-9);
    // A `#` with nothing merging it is ordinary, exported geometry.
    let top = evaluate_src("#cube(2);");
    assert_eq!(top.bodies.len(), 1);
    assert_eq!(top.bodies[0].role, BodyRole::Highlight);
}

// Manifold::MinkowskiSum unions its first operand into the result.
#[test]
fn Parity__MinkowskiIsExactForOperandsAwayFromTheOrigin() {
    let r = run("minkowski(){ cube(1); translate([5,0,0]) cube(1); }");
    assert_near!(r.volume, 8.0, 1e-9);
    assert_near!(solid_bounds("minkowski(){ cube(1); translate([5,0,0]) cube(1); }").min.x, 5.0, 1e-9);
}

#[test]
fn Parity__IntersectionForIntersectsEveryStatementFlat() {
    assert_near!(
        run("intersection_for(i=[0:1]){ translate([i*0.5,0,0]) cube(1); translate([3,0,0]) cube(1); }").volume,
        0.0,
        1e-9
    );
}

// -- 3D primitives -------------------------------------------------------------

// Non-positive or non-finite sizes draw nothing, as each upstream
// createGeometry does. sphere(-1) was an inside-out sphere that added
// material to any difference(); cylinder(r2=-2) drew a prism.
#[test]
fn Parity__InvalidPrimitiveSizesDrawNothing() {
    assert_near!(run("difference(){ cube(4, center=true); sphere(-1, $fn=12); }").volume, 64.0, 1e-9);
    for src in [
        "sphere(-1);",
        "sphere(0);",
        "sphere(1/0);",
        "cylinder(h=2, r1=1, r2=-2);",
        "cylinder(h=-2, r=1);",
        "cylinder(h=2, r1=0, r2=0);",
        "cube([1,1,0]);",
        "cube(-1);",
        "hull() cube([1,1,0]);",
    ] {
        let r = run(src);
        assert_eq!(r.bodies, 0);
    }
}

// Arguments that are not numbers keep the defaults rather than becoming 0.
#[test]
fn Parity__PrimitiveArgumentsFollowUpstream() {
    assert!(run("sphere(\"a\", $fn=8);").volume > 1.0); // r = 1, not 0
    assert_near!(run("cylinder(h=\"a\", r=1, $fn=4);").volume, 2.0, 1e-9); // h = 1
                                                                           // center= counts only as a real bool.
    assert_near!(solid_bounds("cube(2, center=1);").min.x, 0.0, 1e-12);
    assert_near!(solid_bounds("cylinder(h=2, r=1, center=1);").min.z, 0.0, 1e-12);
    // d beats r, with upstream's warnings.
    let mut r = run("sphere(r=2, d=10, $fn=8);");
    assert!(logged(&r, "Ignoring radius argument \"r\" as diameter \"d\" is defined too."));
    r = run("cylinder(h=1, r=1, r1=2, $fn=8);");
    assert!(logged(&r, "Cylinder parameters ambiguous"));
}

// $fa/$fs below 0.01 are clamped to 0.01 with upstream's warning; they were
// reset to the 12/2 defaults (30 segments here, not OpenSCAD's 32).
#[test]
fn Parity__FragmentAngleAndSizeAreClampedNotReset() {
    let e = evaluate_src("cylinder(h=1, r=10, $fa=0);");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].solid().num_vert(), 64); // 32 segments, top and bottom
    let r = run("cylinder(h=1, r=10, $fa=0);");
    assert!(logged(&r, "$fa too small - clamping to 0.010000"));
}

#[test]
fn Parity__PolyhedronBadInputIsReportedAndDroppedNotGuessed() {
    // An out-of-range index is dropped with upstream's warning; it was
    // silently remapped to point 0.
    let mut r = run("polyhedron([[0,0,0],[10,0,0],[0,10,0],[0,0,10]], [[0,1,2],[0,3,1],[0,2,3],[1,3,9]]);");
    assert!(logged(&r, "Point index 9 is out of bounds (from faces[3][2])"));
    // Missing faces warns and the script carries on.
    r = run("polyhedron([[0,0,0],[1,0,0],[0,1,0]]); cube(1);");
    assert!(logged(&r, "Unable to convert faces = undef to a vector of vector of point indices"));
    assert_near!(r.volume, 1.0, 1e-9);
    // The legacy triangles= alias still works, with 2026.02.01's notice.
    r = run("polyhedron(points=[[0,0,0],[10,0,0],[0,10,0],[0,0,10]], triangles=[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);");
    assert!(logged(&r, "DEPRECATED: polyhedron(triangles=[]) will be removed in future releases."));
    assert!(r.volume > 100.0);
}

// -- offset, extrusions, import, surface ------------------------------------------

// delta= is a sharp (miter) offset and chamfer=true a cut corner; the two
// were swapped. The miter limit is upstream's 1e6, not Manifold's 2.
#[test]
fn Parity__OffsetDeltaIsSharpAndChamferCuts() {
    assert_near!(run("offset(delta=2) square(10);").area, 196.0, 1e-9);
    // OpenSCAD's square join cuts each corner: 193.2548 (checked, 2026.02.01).
    assert_near!(run("offset(delta=2, chamfer=true) square(10);").area, 193.2548, 1e-3);
    assert_near!(section_bounds("offset(delta=1) polygon([[0,0],[10,0],[0,1]]);").max.x, 30.05, 0.01);
    let both = run("offset(r=1, delta=3, $fn=8) square(4);");
    assert!(logged(&both, "Ignoring \"delta\" argument as \"r\" is defined too."));
}

#[test]
fn Parity__RotateExtrudeSignsAndSides() {
    // A negative angle is a sweep the other way, not an inside-out solid.
    assert_near!(run("rotate_extrude(angle=-90) translate([3,0]) square([1,2]);").volume, 10.7151, 1e-3);
    assert_near!(
        run("difference(){ cube([10,10,1], center=true); rotate_extrude(angle=-90) translate([3,0]) square([1,2]); }")
            .volume,
        97.3215,
        1e-3
    );
    // A profile left of the axis is swept where it lies.
    assert_near!(run("rotate_extrude($fn=16) translate([-4,0]) square([1,2]);").volume, 42.8604, 1e-3);
    // Across the axis: upstream's error, nothing drawn, the script carries on.
    let r = run("rotate_extrude() translate([-1,0]) square([3,2]); cube(1);");
    assert!(logged(&r, "ERROR: Children of rotate_extrude() may not lie across the Y axis (Range of X coords for all children [-1.00 : 2.00])"));
    assert_near!(r.volume, 1.0, 1e-9);
}

// Zero scale with twist or a non-uniform scale: upstream's diagonal choice
// (reversed on the collapsed top slice), not Manifold::Extrude's.
#[test]
fn Parity__LinearExtrudeToZeroScaleMatchesUpstream() {
    assert_near!(run("linear_extrude(10, scale=0, twist=180) square(4, center=true);").volume, 55.3393, 1e-3);
    assert_near!(run("linear_extrude(10, scale=[0,1], twist=60) square(4, center=true);").volume, 81.7820, 1e-3);
    assert_near!(run("linear_extrude(10, scale=[2,0], slices=4) square(4, center=true);").volume, 106.6667, 1e-3);
}

#[test]
fn Parity__ImportCenterAppliesToEveryFormat() {
    let file = TempFile::new(
        "parity_center.off",
        "OFF\n4 4 0\n1 1 1\n4 1 1\n1 5 1\n1 1 7\n3 0 2 1\n3 0 1 3\n3 0 3 2\n3 1 2 3\n",
    );
    let path = &file.0;
    let b = solid_bounds(&format!("import(\"{path}\", center=true);"));
    assert_near!(b.min.x, -1.5, 1e-9);
    assert_near!(b.max.z, 3.0, 1e-9);
    // Only a real bool centres.
    assert_near!(solid_bounds(&format!("import(\"{path}\", center=1);")).min.x, 1.0, 1e-9);
}

// The first line of a .dat is y = 0 (it was mirrored), and the base sits
// below the lowest height (it was at z = 0, so negative heights inverted).
#[test]
fn Parity__SurfaceDatOrientationAndBase() {
    let file = TempFile::new("parity_surface.dat", "-5 -5 -5\n9 9 9\n");
    let path = &file.0;
    let r = run(&format!("surface(\"{path}\");"));
    let b = solid_bounds(&format!("surface(\"{path}\");"));
    assert_near!(b.min.z, -6.0, 1e-9);
    assert!(r.volume > 0.0);
}

// -- values ----------------------------------------------------------------------

// Builtin functions read their arguments in order, names ignored; the names
// were dropped instead, so sin(a=90) was sin(undef).
#[test]
fn Parity__BuiltinFunctionsTakeNamedArgumentsInOrder() {
    assert!(logged(
        run("echo(sin(a=90), pow(y=3,x=2), concat(a=[1],b=[2]), len(v=[1,2]), str(a=1,b=2), max(a=1,b=5));"),
        "ECHO: 1, 9, [1, 2], 2, \"12\", 5"
    ));
    assert!(logged(run("echo(rands(0,10,2,seed_value=5) == rands(0,10,2,seed_value=5));"), "ECHO: true"));
}

#[test]
fn Parity__LogTakesABase() {
    assert!(logged(run("echo(log(2,8), log(0.5,4), log(100));"), "ECHO: 3, -2, 2"));
}

// Printed through double rounding: 123456.5 printed 123456, and a subnormal
// printed "infe-323".
#[test]
fn Parity__NumbersPrintToSixSignificantDigits() {
    assert!(logged(
        run("echo(123456.5, 99.99995, 1e-300/1e23, 1234567, 0.0001, 0.00001);"),
        "ECHO: 123457, 99.9999, 9.88131e-324, 1.23457e+6, 0.0001, 0.00001"
    ));
}

#[test]
fn Parity__RoundIsExactNotFloorOfXPlusHalf() {
    assert!(logged(run("echo(round(0.49999999999999994), round(2.5), round(-2.5));"), "ECHO: 0, 3, -3"));
}

#[test]
fn Parity__CrossWarnsAboutBadElements() {
    let r = run("echo(cross([1,0,1/0],[0,1,0]));");
    assert!(logged(&r, "Invalid value (INF) in parameter vector for cross()"));
    assert!(logged(&r, "ECHO: undef"));
    assert!(logged(run("echo(cross([1,2],[3,4]));"), "ECHO: -2"));
}

#[test]
fn Parity__LookupRejectsANonFiniteKey() {
    let r = run("echo(lookup(1/0,[[0,0],[1,10]]));");
    assert!(logged(&r, "lookup(inf, ...) first argument is not a number"));
    assert!(logged(&r, "ECHO: undef"));
}

// \U was not an escape at all, and a bad escape passed silently.
#[test]
fn Parity__StringEscapes() {
    assert!(logged(run("echo(len(\"\\U01F600\"), ord(\"\\U01F600\"));"), "ECHO: 1, 128512"));
    assert!(logged(run("echo(\"\\q\");"), "Undefined escape sequence"));
}

#[test]
fn Parity__ParentModulesCountsTheModuleItself() {
    assert!(logged(run("module m() echo($parent_modules); m();"), "ECHO: 1"));
}

// [0:"a"] was [0:0]; OpenSCAD 2026.02 makes it undef, and master warns.
#[test]
fn Parity__RangeBoundsMustBeNumbers() {
    let r = run("echo([0:\"a\"], [undef:1], [0:\"x\":3], [for (i=[0:\"a\"]) i]);");
    assert!(logged(&r, "ECHO: undef, undef, undef, []"));
    assert!(logged(&r, "Unable to convert [0:...:\"a\"] to a range"));
    assert!(logged(&r, "Unable to convert [...:\"x\":...] to a step value"));
}

// The later binding won; OpenSCAD keeps the first and warns with the value.
#[test]
fn Parity__LetKeepsTheFirstOfARepeatedName() {
    for src in [
        "echo(let(a=1, a=a+3) a);",
        "let(a=1, a=a+3) echo(a);",
        "echo([let(a=1, a=a+3) a][0]);",
        "function f(a) = let(a=1, a=a+3) a; echo(f(0));",
    ] {
        let r = run(src);
        assert!(logged(&r, "Ignoring duplicate variable assignment \"a\" = 4"));
        assert!(logged(&r, "ECHO: 1"));
    }
}

// assert() passed; a message was always quoted; an undef message vanished.
// The message is only evaluated on failure -- which OpenSCAD does NOT do: it
// evaluates every argument, pass or fail. That divergence is deliberate (see
// compileAssert, bytecode_compiler.cpp).
#[test]
fn Parity__AssertFollowsUpstream() {
    assert!(assert_error("assert();").contains("Assertion failed"));
    assert!(assert_error("function f() = assert() 1; x = f();").contains("Assertion failed"));
    assert!(assert_error("assert(false, 42);").contains("Assertion 'false' failed: 42"));
    assert!(assert_error("x = assert(false, \"m\") 1;").contains("Assertion 'false' failed: \"m\""));
    assert!(assert_error("assert(undef, undef);").contains("failed: undef"));
    assert!(assert_error("assert(message=\"m\");").contains("Assertion failed: \"m\""));
    assert!(!(logged(run("x = assert(true, echo(\"lazy\") 1) 2;"), "ECHO: \"lazy\"")));
    assert!(logged(run("assert(1, 2, 3);"), "Too many unnamed arguments supplied"));
}

#[test]
fn Parity__ForWithNoVariablesRunsZeroTimes() {
    assert!(!(logged(run("for() echo(\"in\");"), "ECHO")));
    assert!(!(logged(run("module q() for() echo(\"in\"); q();"), "ECHO")));
    assert!(!(logged(run("intersection_for() echo(\"in\");"), "ECHO")));
}

// children(undef) drew every child; a bad vector element aborted the rest.
#[test]
fn Parity__ChildrenIndexMustBeGiven() {
    let r = run("module m() children(undef); m() { echo(\"a\"); }");
    assert!(logged(&r, "Bad parameter type (undef) for children"));
    assert!(!(logged(&r, "ECHO")));
    let v = run("module m() children([\"x\", 0]); m() { echo(\"a\"); }");
    assert!(logged(&v, "Bad parameter type (x) for children"));
    assert!(logged(&v, "ECHO: \"a\""));
    assert!(logged(run("module m() children(0); m();"), "Children index (0) out of bounds (0 children)"));
}

// The box was the exact outline; OpenSCAD's is hinted and grid-fitted.
#[test]
fn Parity__TextMetricsBoxIsGridFitted() {
    assert!(logged(
        run("echo(textmetrics(\"Hello\"));"),
        "position : [1.1392, -0.1408], size : [29.929, 10.208], ascent : 10.0672, descent : -0.1408,"
    ));
}

// -- messages (tier 5) -------------------------------------------------------------

// The condition was quoted as written; the reference parenthesises every
// binary operator and ternary.
#[test]
fn Parity__AssertQuotesItsConditionAsTheReferenceSpellsIt() {
    assert!(assert_error("a = 1; assert(a + 1 * 2 > 3);").contains("Assertion '((a + (1 * 2)) > 3)' failed"));
    assert!(assert_error("assert(1 > 2 ? false : true == false);")
        .contains("Assertion '((1 > 2) ? false : (true == false))' failed"));
}

#[test]
fn Parity__UnknownVariableIsDoubleQuoted() {
    assert!(logged(run("echo(nosuch);"), "Ignoring unknown variable \"nosuch\""));
}

// Each parameter of a wrong type warns, in this order whatever the call's, and
// reads as its default -- but `em`, which reads as 0.
#[test]
fn Parity__TextParametersWarnAboutAWrongType() {
    let bad = "(5, \"r\", font=6, direction=7, language=[1], script=1, halign=true, valign=1, spacing=\"x\")";
    for (name, script) in [("textmetrics", format!("x = textmetrics{bad};")), ("text", format!("text{bad};"))] {
        let log = run(&script).log;
        let got: Vec<&str> =
            log.iter().filter_map(|m| m.strip_prefix("WARNING: ")?.split(" in file ").next()).collect();
        let want = [
            "size=\"r\") Invalid type: expected number, found string",
            "text=5) Invalid type: expected string, found number",
            "spacing=\"x\") Invalid type: expected number, found string",
            "font=6) Invalid type: expected string, found number",
            "direction=7) Invalid type: expected string, found number",
            "language=[1]) Invalid type: expected string, found vector",
            "script=1) Invalid type: expected string, found number",
            "halign=true) Invalid type: expected string, found bool",
            "valign=1) Invalid type: expected string, found number",
        ];
        assert_eq!(got, want.map(|w| format!("{name}(..., {w}")));
    }
    assert!(logged(run("x = fontmetrics(\"a\");"), "fontmetrics(..., size=\"a\") Invalid type: expected number, found string"));
    assert!(logged(run("x = fontmetrics(font=5);"), "fontmetrics(..., font=5) Invalid type: expected string, found number"));
    assert!(logged(run("x = fontmetrics(em=[1]);"), "fontmetrics(..., em=[1]) Invalid type: expected number, found vector"));
    assert!(!logged(run("x = [textmetrics(size=undef, font=undef), fontmetrics(undef, undef)];"), "Invalid type"));
    let same = "echo(textmetrics(\"ab\", size=\"x\", spacing=\"x\") == textmetrics(\"ab\"),
                     fontmetrics(size=\"x\") == fontmetrics(), textmetrics(\"ab\", em=\"x\").size);";
    assert!(logged(run(same), "ECHO: true, true, [0, 0]"));
}

#[test]
fn Parity__TextWarnsAboutANonStringText() {
    assert!(logged(run("text(42);"), "text(..., text=42) Invalid type: expected string, found number"));
    assert!(!(logged(run("text(undef);"), "Invalid type")));
}

// A zero step was a silently empty range; the reference counts it as its
// uint32 ceiling and warns wherever it is iterated.
#[test]
fn Parity__ZeroStepRangeIsTooMany() {
    let k_for = "Bad range parameter in for statement: too many elements (4294967295)";
    assert!(logged(run("for (i = [0:0:5]) echo(i);"), k_for));
    assert!(logged(run("echo([for (i = [0:0:5]) i]);"), k_for));
    assert!(logged(
        run("module m() children([0:0:1]); m() cube(1);"),
        "Bad range parameter for children: too many elements (4294967295)"
    ));
    assert!(!(logged(run("echo([for (i = [0:0/0:5]) i]);"), "too many"))); // NaN stays silent
}

// -- OpenSCAD 2026.11 ----------------------------------------------------------

// Objects print in OEP8's `{ name : value, ... }` (upstream #7200); a key
// that is not an identifier is quoted. We printed `{ a = 1; b = 2; }`.
#[test]
fn Parity2026_11__ObjectFormat() {
    let r =
        run("echo(object(a=1, b=[2])); echo(object()); echo(str(object([[\"a b\", 1], [\"$k\", object(q=true)]])));");
    assert!(logged(&r, "ECHO: { a : 1, b : [2] }"));
    assert!(logged(&r, "ECHO: { }"));
    assert!(logged(&r, "ECHO: \"{ \"a b\" : 1, $k : { q : true } }\""));
}

// Equality ignores key order (upstream #7176).
#[test]
fn Parity2026_11__ObjectEqualityIgnoresKeyOrder() {
    let r = run("echo(object(x=1, y=2) == object(y=2, x=1)); echo(object(x=1) == object(y=1));");
    assert!(logged(&r, "ECHO: true"));
    assert!(logged(&r, "ECHO: false"));
}

// fragments(r|d), upstream #6890, with the expectations of upstream's own
// tests/data/scad/functions/fragments.scad -- at top level and from inside a
// function body.
#[test]
fn Parity2026_11__Fragments() {
    let r = run("$fa = 45; $fs = 5; r = 20;\necho(a=fragments(r=r)); echo(b=fragments(d=2*r)); echo(c=fragments(r=r/2, d=2*r));\necho(d=fragments(r=r, $fn=7)); echo(e=fragments(r=r, $fa=1, $fs=1));\necho(f=fragments(20)); echo(g=fragments());\nfunction h(x) = let($fn = 9) fragments(x); echo(h=h(5));\n");
    for want in ["a = 8", "b = 8", "c = 8", "d = 7", "e = 126", "f = 8", "g = 5", "h = 9"] {
        assert!(logged(&r, &format!("ECHO: {want}")));
    }
    assert!(logged(&r, "Ignoring radius argument \"r\" as diameter \"d\" is defined too."));
}

// A closed polyhedron wound inside out is turned right side out, as upstream's
// Manifold backend now does (#7209) -- and we say so. It used to keep its
// negative volume, which broke booleans with it.
#[test]
fn Parity2026_11__InsideOutPolyhedronIsFlippedWithAWarning() {
    let cube =
        "P=[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1]];\nF=[[0,1,2,3],[4,5,1,0],[7,6,5,4],[5,6,2,1],[6,7,3,2],[7,4,0,3]];\nR=[for (f=F) [for (i=[len(f)-1:-1:0]) f[i]]];\n";
    let mut r = run(&format!(
        "{cube}o = render() {{ polyhedron(P, R); }}; echo(v=o.volume);difference() {{ cube(2); polyhedron(P, R); }}"
    ));
    assert!(logged(&r, "ECHO: v = 1"));
    assert!(logged(&r, "polyhedron: the solid is inside out"));
    assert_near!(r.volume, 7.0, 1e-9);
    r = run(&format!("{cube}polyhedron(P, F);")); // the right way round says nothing
    assert!(r.log.is_empty());
    assert_near!(r.volume, 1.0, 1e-9);
}

// Coordinates near 1e300 overflow the volume to NaN, which is not a negative
// volume: the solid is left as written, and nothing warns, as in RC1.
#[test]
fn Parity2026_11__OverflowingVolumeIsNotInsideOut() {
    let r = run(
        "polyhedron(points=[[0,0,0],[1e300,0,0],[0,1e300,0],[0,0,1e300]], faces=[[0,1,2],[0,3,1],[0,2,3],[1,3,2]]);",
    );
    assert!(!(logged(&r, "inside out")));
}

// As upstream's isValidDim: the first operand with geometry fixes the
// dimension even when it is EMPTY, and only a non-empty operand of the other
// dimension is "Mixing". We skipped the empty cube(0), went 2D and drew the
// squares. RC1's three warnings, in this order, and nothing drawn.
#[test]
fn Parity2026_11__AnEmptyFirstOperandStillFixesTheDimension() {
    let mut r = run("difference() { cube(0); square(2); square(1); }");
    assert_eq!(r.log.len(), 3);
    assert!(r.log[0].contains("Mixing 2D and 3D objects is not supported"));
    assert!(r.log[1].contains("Ignoring 2D child object for 3D operation"));
    assert!(r.log[2].contains("Ignoring 2D child object for 3D operation"));
    assert_eq!(r.bodies, 0);
    // An empty operand of the other dimension is dropped, but is not "Mixing".
    r = run("difference() { cube(2); square(0); }");
    assert_eq!(r.log.len(), 1);
    assert!(r.log[0].contains("Ignoring 2D child object for 3D operation"));
    assert_near!(r.volume, 8.0, 1e-9);
}

// The OFF keyword is optional: a file may open with its counts line, which
// we read as the first vertex, shifting every face (RC1: 4 facets).
#[test]
fn Parity2026_11__OffWithoutItsKeywordImports() {
    let file =
        TempFile::new("parity_bare.off", "4 4 0\n0 0 0\n10 0 0\n0 10 0\n0 0 10\n3 0 2 1\n3 0 1 3\n3 0 3 2\n3 1 2 3\n");
    let path = &file.0;
    let r = run(&format!("import(\"{path}\");"));
    assert!(r.log.is_empty());
    assert_near!(r.volume, 1000.0 / 6.0, 1e-9);
}

// A group code that is not an integer: OpenSCAD warns, stops reading, and
// loses the entity it was in (here the triangle); we stopped silently and
// kept it. RC1 exports the square alone.
#[test]
fn Parity2026_11__DxfImportStopsAtAnIllegalGroupCode() {
    let file = TempFile::new("parity_illegal.dxf", "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n0\nLWPOLYLINE\n8\n0\n90\n3\n70\n1\n10\n20\n20\n0\n10\n30\n20\n0\n10\n20\n20\n10\nxyz\nJUNK\n0\nENDSEC\n0\nEOF\n");
    let path = &file.0;
    let r = run(&format!("import(\"{path}\");"));
    assert!(logged(&r, &format!("WARNING: Illegal ID 'xyz' in `{path}'")));
    assert_near!(r.area, 100.0, 1e-9);
}

// -- Group A (2026-12): warning/error text and locations, against 2026.11-RC1 --

// RC1: WARNING: "x" was assigned on line 1 but was overwritten in file t1.scad, line 1
// (and the same quotes at top level, and around the file in the include
// form: "a" was assigned on line 1 of "t1c.scad" but was overwritten ...).
#[test]
fn Parity2026_12__OverwrittenVariableIsQuoted() {
    let r = run("module m() { x = 1; x = 2; } m();\ny = 1;\ny = 2;\n");
    assert!(logged(&r, "WARNING: \"x\" was assigned on line 1 but was overwritten in file <string>, line 1"));
    assert!(logged(&r, "WARNING: \"y\" was assigned on line 2 but was overwritten in file <string>, line 3"));
}

// RC1: ERROR: Can't open file '.../nope.svg', import() at line 1 -- SVG's
// reader alone says ERROR; the render goes on (mesh: "WARNING: Can't open
// import file", DXF: "WARNING: Can't open DXF file", unchanged).
#[test]
fn Parity2026_12__MissingSvgImportIsAnError() {
    let path = temp_path("parity_missing.svg");
    let r = run(&format!("import(\"{path}\");\ncube(1);\n"));
    assert!(logged(&r, &format!("ERROR: Can't open file '{path}', import() at line 1")));
    assert_near!(r.volume, 1.0, 1e-9);
}

// RC1: WARNING: Children index (5) out of bounds (1 children) in file t3.scad, line 2
// -- the children() line, not the m() call on line 4.
#[test]
fn Parity2026_12__ChildrenIndexWarningPointsAtChildren() {
    let r = run("module m() {\n  children(5);\n}\nm() cube(1);\n");
    assert!(logged(&r, "WARNING: Children index (5) out of bounds (1 children) in file <string>, line 2"));
}

// RC1: ERROR: Recursion detected calling function 'g' in file t4d.scad, line 1
#[test]
fn Parity2026_12__RunawayFunctionRecursionWording() {
    let what = assert_error("function g(n) = n == 0 ? 0 : 1 + g(n - 1);\necho(g(1000000));\n");
    assert!(what.starts_with("ERROR: Recursion detected calling function 'g'"));
}

// RC1: WARNING: Negative parent module index (-1) not allowed in file t5.scad, line 1
#[test]
fn Parity2026_12__NegativeParentModuleIndex() {
    let r = run("echo(parent_module(-1));\n");
    assert!(logged(&r, "WARNING: Negative parent module index (-1) not allowed in file <string>, line 1"));
    assert!(!(logged(&r, "greater than")));
}

// RC1 counts a zero step as ascending (RangeType::numValues): [0:0:1/0]
// warns "Bad range parameter in for statement: too many elements
// (4294967295)" and gives []; [0:0:-5], [5:0:0] and [0:0:0] give [] silently.
#[test]
fn Parity2026_12__ZeroStepRangeCountsAsAscending() {
    let mut r = run("echo([for (i=[0:0:1/0]) i]);");
    assert!(logged(&r, "WARNING: Bad range parameter in for statement: too many elements (4294967295)"));
    for range in ["[0:0:-5]", "[5:0:0]", "[0:0:0]"] {
        r = run(&format!("echo([for (i={range}) i]);"));
        assert_eq!(r.log.len(), 1);
        assert_eq!(r.log[0], "ECHO: []");
    }
}

// -- Group B: builtin function semantics ------------------------------------

// An unnamed object() argument that is neither object nor list warns and
// gives undef -- undef included; we skipped undef silently. RC1:
//   WARNING: object(Argument 0 <undefined>) An unnamed argument must be either
//   <object> or <list>, it is <undefined>.  in file t1.scad, line 1
//   ECHO: a = undef
#[test]
fn Parity2026_12__ObjectRejectsAnUndefUnnamedArgument() {
    let r = run("echo(a=object(undef, a=1));");
    assert!(logged(&r, "WARNING: object(Argument 0 <undefined>) An unnamed argument must be either <object> or <list>, it is <undefined>."));
    assert!(logged(&r, "ECHO: a = undef"));
}

// Vectors compare element by element with `<`, and a pair of elements that
// does not order makes the whole comparison undef, warning with the element's
// index -- we answered silently. Equal elements are not skipped first, so
// [undef] < [undef] warns too. RC1, for the lines below:
//   WARNING: undefined operation (string < number)
//   	in vector comparison at index 1 in file t2.scad, line 1
//   ECHO: a = undef
//   WARNING: undefined operation (number < string)
//   	in vector comparison at index 1 in file t2.scad, line 2
//   ECHO: b = undef
//   WARNING: undefined operation (string < number)
//   	in vector comparison at index 1
//   	in vector comparison at index 0 in file t2.scad, line 3
//   ECHO: c = undef
//   ECHO: d = true
//   WARNING: operation undefined (undefined < undefined)
//   	in vector comparison at index 0 in file t2.scad, line 5
//   ECHO: e = undef
//   WARNING: operation undefined (object <= object) in file t2.scad, line 6
//   ECHO: f = undef
#[test]
fn Parity2026_12__VectorComparisonWarnsOnAnUnorderedElement() {
    let r = run("echo(a=[1,\"a\"] < [1,2]);\necho(b=[1,\"a\"] <= [1,2]);\necho(c=[[1,\"a\"]] < [[1,2]]);\necho(d=[1,\"a\"] < [2,2]);\necho(e=[undef] >= [undef]);\necho(f=object() <= object());\n");
    assert_eq!(r.log.len(), 11);
    assert!(logged(&r, "WARNING: undefined operation (string < number)\n\tin vector comparison at index 1 in file"));
    assert!(logged(&r, "WARNING: undefined operation (number < string)\n\tin vector comparison at index 1 in file"));
    assert!(logged(&r, "WARNING: undefined operation (string < number)\n\tin vector comparison at index 1\n\tin vector comparison at index 0 in file"));
    assert!(logged(&r, "WARNING: operation undefined (undefined < undefined)\n\tin vector comparison at index 0"));
    assert!(logged(&r, "WARNING: operation undefined (object <= object) in file"));
    assert!(logged(&r, "ECHO: a = undef"));
    assert!(logged(&r, "ECHO: c = undef"));
    assert!(logged(&r, "ECHO: d = true"));
}

// A builtin function reads its arguments in order, names ignored -- a $-name
// included, which we dropped as a $-override. RC1:
//   WARNING: max() parameter could not be converted: argument 0: expected
//   number, found vector ([3, 4]) in file t3.scad, line 1
//   ECHO: a = undef
//   WARNING: len() number of parameters does not match: expected 1, found 2 in file t3.scad, line 2
//   ECHO: b = undef
//   ECHO: c = "13"
#[test]
fn Parity2026_12__BuiltinFunctionCountsADollarArgument() {
    let r = run("echo(a=max([3,4], $fn=3));\necho(b=len([1,2], $fn=3));\necho(c=str(1, $fn=3));\n");
    assert!(logged(
        &r,
        "WARNING: max() parameter could not be converted: argument 0: expected number, found vector ([3, 4])"
    ));
    assert!(logged(&r, "ECHO: a = undef"));
    assert!(logged(&r, "WARNING: len() number of parameters does not match: expected 1, found 2"));
    assert!(logged(&r, "ECHO: b = undef"));
    assert!(logged(&r, "ECHO: c = \"13\""));
}

// is_undef() with other than one argument evaluates none of them, so an
// unknown variable among them says nothing. RC1, the whole log:
//   WARNING: is_undef() number of parameters does not match: expected 1, found 2 in file t4.scad, line 1
//   ECHO: a = undef
#[test]
fn Parity2026_12__IsUndefWithTheWrongCountEvaluatesNoArgument() {
    let r = run("echo(a=is_undef(nope, 2));");
    assert_eq!(r.log.len(), 2);
    assert!(logged(&r, "WARNING: is_undef() number of parameters does not match: expected 1, found 2"));
    assert!(logged(&r, "ECHO: a = undef"));
}

// -- Group C (2026-12): scoping, SVG XML ------------------------------------

// A parameter default is evaluated in the DEFINING context before the call's
// frame exists: it sees neither the call's own arguments nor an earlier
// parameter, $-named or not; $-variables come from the caller. We let it see
// both. RC1 for this script:
//   WARNING: Ignoring unknown variable "$x" in file ..., line 1
//   WARNING: undefined operation (undefined + number) in file ..., line 1
//   ECHO: y = undef
//   ECHO: y = 11, x = 5          (q($x=5) with $x = 10 at top level)
//   ECHO: y = 4, x = 1           (q() called from w($x=3))
//   ECHO: f = 11, f2 = 11
//   ECHO: h = 2                  (the tail-recursive call sees the caller's $q=2)
#[test]
fn Parity2026_12__ParameterDefaultsSeeTheCallersDollarVarsNotTheCallsOwn() {
    let a = run("module q($x=1, y=$x+1) echo(y=y);\nq();\n");
    assert!(logged(&a, "WARNING: Ignoring unknown variable \"$x\""));
    assert!(logged(&a, "ECHO: y = undef"));
    let b = run("module q($x=1, y=$x+1) echo(y=y, x=$x);\n$x = 10;\nq($x=5);\nmodule w() q();\nw($x=3);\nfunction f(y=$x+1) = y;\necho(f=f(), f2=f($x=4));\nfunction h(n, $q=2, y=$q) = n == 0 ? y : h(n-1);\necho(h=h(3, $q=7));\n");
    assert!(logged(&b, "ECHO: y = 11, x = 5"));
    assert!(logged(&b, "ECHO: y = 4, x = 1"));
    assert!(logged(&b, "ECHO: f = 11, f2 = 11"));
    assert!(logged(&b, "ECHO: h = 2"));
}

// libxml2 refuses a file that is not well-formed, so OpenSCAD imports
// nothing; we read past these and imported the rect. RC1 gives, for each:
//   ERROR: Error parsing file '.../parity_bad.svg', import() at line 1
#[test]
fn Parity2026_12__SvgThatIsNotWellFormedXmlIsAParseError() {
    const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">"#;
    let failure = |content: String| {
        let file = TempFile::new("parity_bad.svg", &content);
        import_failure(&format!("import(\"{}\");", file.0))
    };
    for body in [
        r#"<rect hidden x="0" y="0" width="5" height="5"/>"#, // attribute with no value
        r#"<rect x="0" y="0" width="5" height="5" id="&#X41;"/>"#, // uppercase &#X
        r#"<rect x=0 y="0" width="5" height="5"/>"#,          // unquoted value
        r#"<rect x="0" x="1" y="0" width="5" height="5"/>"#,  // duplicate attribute
        r#"<rect x="0" y="0" width="5" height="5" id="a&b"/>"#, // bare '&'
        r#"<rect x="0" y="0" width="5" height="5" id="&foo;"/>"#, // undefined entity
        r#"<rect x="0' y="0" width="5" height="5"/>"#,        // mismatched quote
        r#"<rect x="0" y="0" width="5" height="5" id="a<b"/>"#, // '<' in a value
        r#"<rect x="0"y="0" width="5" height="5"/>"#,         // no space between attributes
        r#"<rect x="0" y="0" width="5" height="5" id="&#0;"/>"#, // not an XML Char
        r#"<g>a & b<rect x="0" y="0" width="5" height="5"/></g>"#, // bare '&' in text
    ] {
        let err = failure(format!("{HEAD}{body}</svg>\n"));
        assert!(err.contains("ERROR: Error parsing file '"), "{body}: {err}");
    }
    // Text after the root.
    let junk = format!("{HEAD}<rect x=\"0\" y=\"0\" width=\"5\" height=\"5\"/></svg>junk\n");
    assert!(failure(junk).contains("ERROR: Error parsing file '"));
    // ... but an entity the DOCTYPE's internal subset declares is fine, and
    // that subset's own '>'s do not end the DOCTYPE (RC1 imports the 5x5 rect).
    let entity = "<!DOCTYPE svg [\n <!ENTITY w \"5\">\n]>\n";
    let good = format!("{entity}{HEAD}<rect x=\"0\" y=\"0\" width=\"&w;\" height=\"5\"/></svg>\n");
    let file = TempFile::new("parity_bad.svg", &good);
    let ok = run(&format!("import(\"{}\");", file.0));
    assert_near!(ok.area, 25.0, 1e-6);
}

// -- Group D (2026-12) -------------------------------------------------------

// Undefined string escapes are a lexer warning: OpenSCAD gives one per escape
// as each file is parsed, in source order, whether or not the string is ever
// evaluated -- the main file (an include where it is included, between the
// reassignment warnings the parser also gives), then each used file once,
// however often it is used. We warned when a literal was first evaluated, so
// f()'s never warned and the rest came in run order. RC1, on these files
// named main.scad/u.scad/i.scad:
//   WARNING: Undefined escape sequence in file main.scad, line 4
//   WARNING: Undefined escape sequence in file main.scad, line 5
//   WARNING: Undefined escape sequence in file main.scad, line 5
//   WARNING: Undefined escape sequence in file i.scad, line 1
//   WARNING: "a" was assigned on line 2 but was overwritten in file main.scad, line 7
//   WARNING: Undefined escape sequence in file u.scad, line 1
//   ECHO: "start"
//   ECHO: "uq", "uq"
#[test]
fn Parity2026_12__UndefinedEscapesWarnAtParseTimeInSourceOrder() {
    let dir = Dir::new();
    dir.write("u.scad", "function uf() = \"u\\q\";\n");
    dir.write("i.scad", "iv = \"inc\\q\";\n");
    let main = dir.write(
        "main.scad",
        "echo(\"start\");\na = 1;\nuse <u.scad>\nfunction f() = \"\\q\";\ns = \"two \\q and \\w\";\n\
        include <i.scad>\na = 2;\nuse <u.scad>\necho(uf(), uf());\n",
    );
    // Twice: each run is a fresh OpenSCAD process, so each prints its own set.
    for _ in 0..2 {
        assert_eq!(
            said_short(&main),
            [
                "WARNING: Undefined escape sequence main.scad, line 4",
                "WARNING: Undefined escape sequence main.scad, line 5",
                "WARNING: Undefined escape sequence main.scad, line 5",
                "WARNING: Undefined escape sequence i.scad, line 1",
                "WARNING: \"a\" was assigned on line 2 but was overwritten main.scad, line 7",
                "WARNING: Undefined escape sequence u.scad, line 1",
                "ECHO: \"start\"",
                "ECHO: \"uq\", \"uq\"",
            ]
        );
    }
}

// -- Group E -----------------------------------------------------------------

// A name assigned twice in a module body (or in an if/else, for or child
// block within one) warns as the file is parsed, as RC1's parser does --
// whether or not the module is ever called, once however often it is, and in
// source order among the file's other parse-time warnings. We warned only
// once a module's code was compiled, so an uncalled module never warned.
// A body in an included file follows the top level's included-file rules
// (`im2`'s same-line pair is silent). RC1 (2026.11) on these files:
//   WARNING: Undefined escape sequence in file main.scad, line 4
//   WARNING: "x" was assigned on line 3 but was overwritten in file main.scad, line 5
//   WARNING: "y" was assigned on line 6 but was overwritten in file main.scad, line 6
//   WARNING: "h" was assigned on line 6 but was overwritten in file main.scad, line 7
//   WARNING: "z" was assigned on line 8 but was overwritten in file main.scad, line 8
//   WARNING: "w" was assigned on line 9 but was overwritten in file main.scad, line 9
//   WARNING: "r" was assigned on line 1 of "inc.scad" but was overwritten in file inc.scad, line 2
//   WARNING: "a" was assigned on line 12 but was overwritten in file main.scad, line 13
//   WARNING: Undefined escape sequence in file main.scad, line 15
//   WARNING: "q" was assigned on line 15 but was overwritten in file main.scad, line 15
//   WARNING: "p" was assigned on line 1 of "lib.scad" but was overwritten in file lib.scad, line 2
//   WARNING: Undefined escape sequence in file lib.scad, line 2
#[test]
fn Parity2026_12__ModuleBodyReassignmentsWarnAtParseTime() {
    let dir = Dir::new();
    dir.write("lib.scad", "module lm() { p = 1;\n  p = 2; s = \"\\q\"; }\nmodule lm2() { t = 1; t = 2; }\n");
    dir.write("inc.scad", "module im() { r = 1;\n  r = 2; }\nmodule im2() { v = 1; v = 2; }\n");
    let main = dir.write("main.scad", "use <lib.scad>\nmodule m() {\n  x = 1;\n  s = \"\\q\";\n  x = 2;\n  if (true) { y = 1; y = 2; } else { h = 1;\n    h = 2; }\n  for (i = [0:1]) { z = 1; { z = 2; } }\n  module inner() { w = 1; w = 2; }\n}\ninclude <inc.scad>\na = 1;\na = 2;\nm(); m(); m();\nmodule never() { q = 1; q = \"\\w\"; }\n");
    let esc = |place: &str| format!("WARNING: Undefined escape sequence {place}");
    let re = |name: &str, was: &str, place: &str| {
        format!("WARNING: \"{name}\" was assigned on line {was} but was overwritten {place}")
    };
    assert_eq!(
        said_short(&main),
        [
            esc("main.scad, line 4"),
            re("x", "3", "main.scad, line 5"),
            re("y", "6", "main.scad, line 6"),
            re("h", "6", "main.scad, line 7"),
            re("z", "8", "main.scad, line 8"),
            re("w", "9", "main.scad, line 9"),
            re("r", "1 of \"inc.scad\"", "inc.scad, line 2"),
            re("a", "12", "main.scad, line 13"),
            esc("main.scad, line 15"),
            re("q", "15", "main.scad, line 15"),
            re("p", "1 of \"lib.scad\"", "lib.scad, line 2"),
            esc("lib.scad, line 2"),
        ]
    );
}

// ---- Group F: file paths in messages ----

// OpenSCAD names a file in a message relative to the main file's directory
// (Location::toRelativeString(documentRoot), fs::relative), except the
// lexer's warnings, which pass no docPath and so come out relative to the
// working directory. RC1, run from other/ as `-o x.echo ../proj/main.scad`:
//   WARNING: Undefined escape sequence in file ../proj/main.scad, line 3
//   WARNING: Ignoring unknown variable "u_inc" in file sub/inc.scad, line 1
//   ECHO: undef
//   WARNING: Ignoring unknown variable "u_main" in file main.scad, line 2
//   ECHO: undef
#[test]
fn Parity2026_12__MessagesNameFilesRelativeToTheMainFilesDirectory() {
    // The working directory belongs to the whole process, so this test runs once more in one of its own.
    if std::env::var_os("OSCAD_PARITY_PATHS").is_none() {
        let dir = Dir::new();
        let sub = |name: &str| std::fs::create_dir_all(dir.write("x", "").replace("/x", name)).unwrap();
        sub("/proj/sub");
        sub("/other");
        let main = dir.write("proj/main.scad", "include <sub/inc.scad>\necho(u_main);\ns = \"\\q\";\n");
        dir.write("proj/sub/inc.scad", "echo(u_inc);\n");
        let other = main.replace("/proj/main.scad", "/other");
        let name = std::thread::current().name().unwrap().to_string();
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        let out = again.args(["--exact", &name]).current_dir(other).env("OSCAD_PARITY_PATHS", "1").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        return;
    }
    assert_eq!(
        said_by_file("../proj/main.scad"),
        [
            "WARNING: Undefined escape sequence in file ../proj/main.scad, line 3",
            "WARNING: Ignoring unknown variable \"u_inc\" in file sub/inc.scad, line 1",
            "ECHO: undef",
            "WARNING: Ignoring unknown variable \"u_main\" in file main.scad, line 2",
            "ECHO: undef",
        ]
    );
}
