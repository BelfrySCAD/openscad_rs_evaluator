//! Geometry builtins at their edges: empty, infinite and malformed operands of the primitives,
//! extrusions, booleans, hull/minkowski, levelset, roof, offset and alpha_wrap.

use crate::common::*;
use clipper2_rust::JoinType;
use manifold_rust::manifold::Manifold;
use openscad_rs_evaluator::builtins::offset3d::{offset3d, Offset3DMode};
use openscad_rs_evaluator::csg_generate::profile_label;
use openscad_rs_evaluator::segments::Discretizer;
use std::f64::consts::{PI, SQRT_2};
use Offset3DMode::{Chamfer, Delta, Round};

const INF: f64 = f64::INFINITY;

#[derive(Default)]
struct Drawn {
    volume: f64,
    area2d: f64,
    bounds: Box3,
    rect: Rect,
    /// Those that are not empty.
    solids: usize,
    sections: usize,
    log: Vec<String>,
}
impl Drawn {
    fn said(&self, needle: &str) -> bool {
        any_contains(&self.log, needle)
    }
}
fn draw(code: &str) -> Drawn {
    let e = evaluate_src(code);
    let mut d = Drawn { log: e.messages(), ..Default::default() };
    for b in &e.bodies {
        if let Some(body) = b.body.as_ref().filter(|b| !b.is_empty()) {
            d.solids += 1;
            d.volume += body.volume();
            d.bounds = d.bounds.union_box(&body.bounding_box());
        }
        if let Some(section) = b.section.as_ref().filter(|s| !s.is_empty()) {
            d.sections += 1;
            d.area2d += section.area();
            d.rect = d.rect.union_rect(&section.bounds());
        }
    }
    d
}
/// The echo of `expr` after `defs`, without its "ECHO: ".
fn echo_of(expr: &str, defs: &str) -> String {
    let said = echoes(&format!("{defs} echo({expr});"));
    said.iter().rev().find_map(|m| m.strip_prefix("ECHO: ")).unwrap_or("<nothing>").into()
}

// ---- $fn/$fa/$fs/$fe --------------------------------------------------------

#[test]
fn BcovSegments__AnInfiniteCountOrToleranceLeavesATriangle() {
    // OpenSCAD: circle(10, $fn=1/0) is a triangle.
    for code in ["circle(10, $fn=1/0);", "circle(10, $fe=1/0);"] {
        let e = eval_src(code);
        assert_eq!(e.bodies.len(), 1, "{code}");
        assert_eq!(e.bodies[0].flat().num_vert(), 3, "{code}");
    }
}

#[test]
fn BcovSegments__MissingOrNonNumericSettingsReadAsTheDefaults() {
    let params = [("fn", Value::Bool(true))].into_iter().collect();
    assert_eq!(Discretizer::from_params(&params), Discretizer { fn_: 0.0, fe: 0.0, fa: 12.0, fs: 2.0 });
}

#[test]
fn BcovSegments__NoCountWithoutAFiniteAngleRadiusOrTwist() {
    let d = Discretizer::default();
    assert_eq!(d.circular(10.0, INF), None);
    assert_eq!(d.helix_slices(1e-20, 10.0, 90.0), None);
    assert_eq!(d.helix_slices(100.0, f64::NAN, 90.0), None);
    assert_eq!(d.helix_slices(100.0, 10.0, f64::NAN), None);
    assert_eq!(d.conical_helix_slices(1e-20, 10.0, 90.0, 2.0), None);
    assert_eq!(d.diagonal_slices(1e-20, 10.0), None);
    let d = Discretizer { fn_: INF, ..d };
    assert_eq!(d.helix_slices(100.0, 10.0, 90.0), None);
    assert_eq!(d.conical_helix_slices(100.0, 10.0, 90.0, 2.0), None);
    assert_eq!(d.diagonal_slices(100.0, 10.0), None);
}

#[test]
fn BcovSegments__FnSetsTheSlicesOfEveryKindOfExtrusion() {
    let d = Discretizer { fn_: 36.0, ..Default::default() };
    assert_eq!(d.conical_helix_slices(100.0, 10.0, 90.0, 2.0), Some(9)); // a quarter of the 36
    assert_eq!(d.conical_helix_slices(100.0, 10.0, 1.0, 2.0), Some(1));
    assert_eq!(d.diagonal_slices(100.0, 10.0), Some(36));
}

#[test]
fn BcovSegments__ATwistCoarserThanItsRadiusTakesOneSlicePer120Degrees() {
    let d = Discretizer { fe: 20.0, ..Default::default() };
    assert_eq!(d.helix_slices(100.0, 10.0, 360.0), Some(3)); // r = 10 < $fe
    assert_eq!(d.helix_slices(100.0, 10.0, 10.0), Some(1));
}

#[test]
fn BcovSegments__SplittingAnOutline() {
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].map(|p| Vec2::new(p.0, p.1)).to_vec();
    let d = Discretizer::default();
    assert!(d.split_outline(&vec![], 10.0, (1.0, 1.0), 4, 0).is_empty());
    // No slices: only the outline itself is measured, so a 10-long edge at
    // $fs=2 is 5 pieces however large the scale.
    assert_eq!(d.split_outline(&square, 0.0, (1.0, 9.0), 0, 0).len(), 20);
    // $fa=12 allows 30 pieces round the outline: $fs=1 asks for 40.
    let d = Discretizer { fs: 1.0, ..d };
    let n = d.split_outline(&square, 0.0, (1.0, 1.0), 1, 0).len();
    assert!((27..=30).contains(&n), "{n}");
    // An outline that already has 360/$fa points is left alone.
    let d = Discretizer { fa: 90.0, ..d };
    assert_eq!(d.split_outline(&square, 0.0, (1.0, 1.0), 1, 0).len(), 4);
}

// ---- 2D primitives ----------------------------------------------------------

#[test]
fn BcovPrimitives2D__SizesThatAreNotPositiveAndFiniteDrawNothing() {
    for code in [
        "circle(r=0);",
        "circle(r=-1);",
        "circle(r=1/0);",
        "square([1,-1]);",
        "square([1/0,1]);",
        "square([1,1/0]);",
        "cube([1,0,1]);",
    ] {
        let d = draw(code);
        assert_eq!(d.sections + d.solids, 0, "{code}");
    }
}

#[test]
fn BcovPrimitives2D__AnUnreadableSquareSizeIsAUnitSquareWithAWarning() {
    for (code, shown) in [
        ("square(\"a\");", "\"a\""),
        ("square([2,\"a\"]);", "[2, \"a\"]"),
        ("square([\"a\",2]);", "[\"a\", 2]"),
    ] {
        let d = draw(code);
        assert_near!(d.area2d, 1, 1e-9);
        let want =
            format!("Unable to convert square(size={shown}, ...) parameter to a number or a vec2 of numbers");
        assert!(d.said(&want), "{code}: {:?}", d.log);
    }
}

#[test]
fn BcovPrimitives2D__AnUnreadablePointCountsAsTheOrigin() {
    for point in ["1", "[1, 1, 1]", "[1, \"a\"]", "[1, 1/0]"] {
        let d = draw(&format!("polygon([{point}, [4,0], [0,4]]);"));
        assert_near!(d.area2d, 8, 1e-6);
        assert!(d.said("Unable to convert points[0] = "), "{point}: {:?}", d.log);
    }
}

#[test]
fn BcovPrimitives2D__AnEnormousPathIndexIsReportedAndSkipped() {
    let d = draw("polygon([[0,0],[1,0],[0,1]], paths=[[0,1,2,1e30]]);");
    assert_near!(d.area2d, 0.5, 1e-9);
    assert!(d.said("Point index 18446744073709551615 is out of bounds (from paths[0][3])"), "{:?}", d.log);
}

#[test]
fn BcovPrimitives2D__PolygonReadsAnObjectsPointsAndPaths() {
    assert_near!(draw("polygon(object(points=[[0,0],[4,0],[0,4]]));").area2d, 8, 1e-6);
    let with_paths = "polygon(object(vertices=[[0,0],[4,0],[4,4],[0,4]], paths=[[0,1,2]]));";
    assert_near!(draw(with_paths).area2d, 8, 1e-6);
    let error = eval_error("polygon(object(paths=[[0,1,2]]));");
    assert!(error.contains("polygon: object has no 'vertices' (or 'points') key"), "{error}");
}

// ---- polyhedron -------------------------------------------------------------

#[test]
fn BcovPolyhedron__DegenerateFacesAddNothing() {
    let d = draw(
        "polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]], [[0,1,2],[0,3,1],[1,3,2],[2,3,0],\
         [0,0,1],[0,1,1],[0,1,0],[2,2,2,2],[0,1,0,1]]);",
    );
    assert_near!(d.volume, 1.0 / 6.0, 1e-9);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

#[test]
fn BcovPolyhedron__AFaceOfCollinearPointsClosesASplitEdge() {
    // The edge 0-1 is split at 8 and 9 on one side only; the flat face
    // [1,0,8,9] joins the two sides. OpenSCAD's volume: 27.
    let d = draw(
        "polyhedron([[0,0,0],[3,0,0],[3,3,0],[0,3,0],[0,0,3],[3,0,3],[3,3,3],[0,3,3],[1,0,0],[2,0,0]],\
         [[1,2,3,0],[7,6,5,4],[4,5,1,9,8,0],[5,6,2,1],[6,7,3,2],[7,4,0,3],[8,9,1,0]]);",
    );
    assert_near!(d.volume, 27, 1e-9);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

#[test]
fn BcovPolyhedron__TwoItemListsThatAreNotAVnfAreReadAsPoints() {
    let faces = draw("polyhedron([[[0,0,0],[1,0,0],[0,1,0],[0,0,1]], \"a\"]);");
    assert_eq!(faces.solids, 0);
    assert!(faces.said("Unable to convert points[1] = \"a\" to a vec3 of numbers"), "{:?}", faces.log);
    let no_faces = "Unable to convert faces = undef to a vector of vector of point indices";
    assert!(faces.said(no_faces), "{:?}", faces.log);
    let verts = draw("polyhedron([\"a\", [[0,1,2]]]);");
    assert_eq!(verts.solids, 0);
    assert!(verts.said("Unable to convert points[0] = \"a\" to a vec3 of numbers"), "{:?}", verts.log);
    assert!(draw("polyhedron(\"a\");").said("Unable to convert points = \"a\" to a vector of coordinates"));
}

// ---- extrusions, projection, offset -----------------------------------------

#[test]
fn BcovExtrude__AnInfiniteHeightIsAHundredWithAMessage() {
    let d = draw("linear_extrude(height=1/0) square(1);");
    assert_near!(d.volume, 100, 1e-9);
    assert!(d.said("height when specified should be a number"), "{:?}", d.log);
}

#[test]
fn BcovExtrude__AVectorThatIsNotThreeNumbersIsStraightUp() {
    let d = draw("linear_extrude(v=[\"a\",1,3]) square(1);");
    assert_near!(d.volume, 1, 1e-9);
    assert_near!(d.bounds.max.y, 1, 1e-9);
    assert!(d.said("v when specified should be a 3d vector"), "{:?}", d.log);
}

#[test]
fn BcovExtrude__AZeroVectorOrHeightDrawsNothing() {
    assert_eq!(draw("linear_extrude(height=5, v=[0,0,0]) square(1);").solids, 0);
    assert_eq!(draw("linear_extrude(height=0, twist=20) square(4);").solids, 0);
}

#[test]
fn BcovExtrude__AVectorLeaningOnlyInYSlidesTheTopInY() {
    let d = draw("linear_extrude(v=[0,5,10]) square(1);");
    assert_near!(d.volume, 10, 1e-6);
    assert_near!(d.bounds.max.x, 1, 1e-6);
    assert_near!(d.bounds.max.y, 6, 1e-6);
}

#[test]
fn BcovExtrude__TwistWithAScaleInYAloneMatchesOpenScad() {
    let d = draw("linear_extrude(height=10, twist=90, scale=[1,2], $fn=24) square(4);");
    assert_near!(d.volume, 239.994, 0.01);
    assert_near!(d.bounds.min.y, -8, 1e-6);
    assert_near!(d.bounds.max.y, 4.63384, 1e-4);
}

#[test]
fn BcovExtrude__ANegativeScaleEndsInARidge() {
    // Counted as 0, as OpenSCAD does: half the prism's volume.
    assert_near!(draw("linear_extrude(height=10, scale=[-1,1]) square(4);").volume, 80, 1e-3);
    assert_near!(draw("linear_extrude(height=10, scale=[1,-1]) square(4);").volume, 80, 1e-3);
}

#[test]
fn BcovExtrude__RotateExtrudeAngles() {
    // An octagonal ring of radii 2 and 3: (9 - 4) * 2 sqrt(2).
    let ring = draw("rotate_extrude(angle=1/0, $fn=8) translate([2,0]) square(1);");
    assert_near!(ring.volume, 10.0 * SQRT_2, 1e-6);
    assert_eq!(draw("rotate_extrude(angle=0, $fn=8) translate([2,0]) square(1);").solids, 0);
    assert_eq!(draw("rotate_extrude($fn=8) square(0);").solids, 0);
}

#[test]
fn BcovExtrude__OnlyATrueBooleanCuts() {
    // Base radius 4 at z=-1: the silhouette is 32, the cut at z=0 is 18.
    let cone = "translate([0,0,-1]) cylinder(h=4, r1=4, r2=0, $fn=4);";
    assert_near!(draw(&format!("projection(cut=1) {cone}")).area2d, 32, 1e-6);
    assert_near!(draw(&format!("projection(cut=true) {cone}")).area2d, 18, 1e-6);
    assert_eq!(draw("projection() cube(0);").sections, 0);
}

#[test]
fn BcovExtrude__OffsetOfNothingOrByInfinityIsNothing() {
    for code in ["offset(1);", "offset(1) cube(0);", "offset(delta=1/0) cube(1);", "offset(r=1/0) square(1);"] {
        let d = draw(code);
        assert_eq!(d.solids + d.sections, 0, "{code}");
    }
}

#[test]
fn BcovText__UndefinedTextIsSilentlyNothing() {
    let d = draw("text(undef);");
    assert_eq!(d.sections, 0);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

#[test]
fn BcovText__ASpaceMovesTheNextLetterAndDrawsNothing() {
    let (close, apart) = (draw("text(\"II\");"), draw("text(\"I I\");"));
    assert!(close.area2d > 0.0);
    assert_near!(apart.area2d, close.area2d, 1e-3 * close.area2d);
    assert!(apart.rect.max.x > close.rect.max.x + 1.0);
}

// ---- color, export_as, profile_time -----------------------------------------

#[test]
fn BcovColor__OutOfRangeComponentsWarn() {
    assert!(draw("color([-1,0,0]) cube(1);")
        .said("color() expects numbers between 0.0 and 1.0. Value of -1.0 is out of range"));
    assert!(draw("color(\"red\", 2) cube(1);")
        .said("color() expects alpha between 0.0 and 1.0. Value of 2.0 is out of range"));
}

#[test]
fn BcovExportAs__AnEmptyNameWarnsAndNamesNothing() {
    let e = evaluate_src("export_as(\"\") cube(1);");
    assert!(e.said("export_as() needs a non-empty name string"), "{:?}", e.log);
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].export_name.is_none());
}

// ---- booleans and hull/minkowski --------------------------------------------

#[test]
fn BcovBooleans__EmptySolidsAsOperands() {
    assert_eq!(draw("union() { cube(0); cube(0); }").solids, 0);
    assert_near!(draw("union() { cube(0); cube(1); }").volume, 1, 1e-9);
    assert_eq!(draw("intersection() { cube(0); cube(1); }").solids, 0);
    assert_eq!(draw("intersection() { cube(1); cube(0); }").solids, 0);
    assert_eq!(draw("difference() { cube(0); cube(1); }").solids, 0);
    // Neither half's emptiness is known before the union is evaluated.
    let halves = "union() { difference() { cube(1); translate([5,5,5]) cube(1); }\
                  difference() { translate([2,0,0]) cube(1); translate([5,5,5]) cube(1); } }";
    assert_near!(draw(halves).volume, 2, 1e-9);
}

#[test]
fn BcovBooleans__AnOperandThatOverflowedIsLeftOut() {
    assert_near!(draw("union() { cube(1); scale(1e200) scale(1e200) cube(1); }").volume, 1, 1e-9);
}

#[test]
fn BcovTopology__FillingNothingIsNothing() {
    assert_eq!(draw("fill() square(0);").sections, 0);
}

#[test]
fn BcovTopology__MinkowskiWithAnEmptyShape() {
    // As OpenSCAD: an empty solid is passed over, an empty outline empties the sum.
    assert_near!(draw("minkowski() { cube(3); cube(0); }").volume, 27, 1e-9);
    assert_near!(draw("minkowski() { cube(0); cube(3); }").volume, 27, 1e-9);
    assert_eq!(draw("minkowski() { square(3); square(0); }").sections, 0);
}

#[test]
fn BcovTopology__MinkowskiWithAnOverflowedSolidSaysSo() {
    let bad = "() { cube(1); scale(1e200) scale(1e200) cube(1); }";
    let sum = draw(&format!("minkowski{bad}"));
    assert_eq!(sum.solids, 0);
    assert!(sum.said("minkowski: result is not manifold"), "{:?}", sum.log);
    let difference = draw(&format!("minkowski_difference{bad}"));
    assert!(difference.said("minkowski_difference: result is not manifold"), "{:?}", difference.log);
}

// ---- render() measurements --------------------------------------------------

#[test]
fn BcovMeasure__SeveralFlatShapesAreMeasuredAsOne() {
    let two = "o = render() { square(1); translate([5,0]) square(1); };";
    assert_eq!(echo_of("o.area, o.dim, len(o.paths)", two), "2, 2, 2");
}

#[test]
fn BcovMeasure__AnEmptySolidMeasuresAsNothing() {
    assert_eq!(echo_of("o.dim, o.volume, o.boundingbox", "o = render() { cube(0); };"), "0, 0, undef");
}

#[test]
fn BcovMeasure__CornersWhereSolidsTouchAreNotWelded() {
    // Two cubes meeting at a corner or along an edge: welding would pinch the
    // corner, or give the edge four faces, so all 16 points stay.
    for at in ["[1,1,1]", "[1,1,0]"] {
        let two = format!("o = render() {{ cube(1); translate({at}) cube(1); }};");
        assert_eq!(echo_of("len(o.vertices), o.volume", &two), "16, 2", "{at}");
    }
}

#[test]
fn BcovMeasure__AnOpenSurfaceIsBoundedByItsOwnPoints() {
    let surface = "o = render() { polyhedron([[5,6,7],[1,8,9],[2,0,3]], [[0,1,2]]); };";
    assert_eq!(echo_of("o.boundingbox", surface), "[[1, 0, 3], [5, 8, 9]]");
}

#[test]
fn BcovMeasure__OverflowedSolidsAreLeftOut() {
    let bad = "scale(1e200) scale(1e200) cube(1);";
    let log = echoes(&format!(
        "o = render() {{ {bad} }}; echo(o.dim); p = render() {{ cube(2); {bad} }}; echo(p.volume);"
    ));
    for line in ["render(): NonFiniteVertex; nothing to measure", "ECHO: 0", "ECHO: 8"] {
        assert!(any_contains(&log, line), "{line}: {log:?}");
    }
}

#[test]
fn BcovMeasure__ColourInsideAMeasurementLeavesNoTrace() {
    let e = eval_src("o = render() { color(\"red\") cube(2); }; cube(o.volume);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 512, 1e-6);
    assert_eq!(e.ev.id_to_color.len(), 1);
}

#[test]
fn BcovMeasure__RenderModuleNeedsTheEvaluationPass() {
    // A levelset() field runs while geometry is being built.
    let log = echoes(
        "module m() cube(1); f = function(x, y) is_undef(render_module(\"m\")) ? 1 : -1;\
         levelset(f, [[0,0],[1,1]], edge=1);",
    );
    assert!(any_contains(&log, "render_module(): geometry is only available during evaluation"), "{log:?}");
}

#[test]
fn BcovMeasure__PointsThatAreOneInSinglePrecisionAreWelded() {
    // A tetrahedron whose corner at x=1000 is written twice, 1e-5 apart: open
    // as given, but its drawn (float) mesh has the two corners in one place.
    let open = "o = render() { polyhedron([[0,0,0],[1000,0,0],[0,1000,0],[0,0,1000],[1000.00001,0,0]],\
                [[0,1,2],[0,3,4],[4,3,2],[2,3,0]]); };";
    assert_eq!(echo_of("len(o.vertices), len(o.faces)", open), "4, 4");
}

#[test]
fn BcovMeasure__AnEmptyOutlineHasNoBounds() {
    let none = "o = render() { square(0); };";
    assert_eq!(echo_of("o.area, o.perimeter, o.paths, o.boundingbox", none), "0, 0, [], undef");
}

#[test]
fn BcovMeasure__SeveralOverflowedSolidsAreReportedOnce() {
    let log = echoes("o = render() { for (i = [1, 2]) scale(1e200) scale(1e200) cube(i); }; echo(o.dim);");
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(log[0].contains("render(): NonFiniteVertex; nothing to measure"), "{log:?}");
    assert_eq!(log[1], "ECHO: 0");
}

// ---- odds and ends of the builtins above ------------------------------------

#[test]
fn BcovSegments__ANonNumericFnCountsAsZero() {
    // As OpenSCAD: circle(10) at the default $fa=12 has 30 sides.
    assert_eq!(eval_src("circle(10, $fn=\"a\");").bodies[0].flat().num_vert(), 30);
}

#[test]
fn BcovExtrude__TwistWithAUniformScaleMatchesOpenScad() {
    assert_near!(draw("linear_extrude(height=10, twist=90, scale=2) square(4);").volume, 373.674, 0.01);
    assert_near!(draw("linear_extrude(height=10, twist=90, scale=0.5) square(4);").volume, 94.2813, 0.001);
}

#[test]
fn BcovPolyhedron__AnOpenMeshTooLargeToDrawIsDiscarded() {
    let d = draw("polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1e300]], [[0,1,2],[0,3,1],[1,3,2]]);");
    assert_eq!(d.solids, 0);
    assert!(d.said("polyhedron: NotManifold; geometry discarded"), "{:?}", d.log);
}

#[test]
fn BcovPolyhedron__ASelfCrossingFaceIsStillCoveredEdgeToEdge() {
    // The base's sides cross; its signed area is 1.5, so the solid under the
    // apex 5 above it has the signed volume 1.5 * 5 / 3.
    let d = draw(
        "polyhedron([[0,0,0],[4,0,0],[0,3,0],[3,2,0],[2,1,5]],\
         [[0,1,2,3],[1,0,4],[2,1,4],[3,2,4],[0,3,4]]);",
    );
    assert_near!(d.volume, 2.5, 1e-9);
}

#[test]
fn BcovProfileTime__ALabelWithoutAFileNamesOnlyTheLine() {
    let label = |origin| {
        let ast = get_ast_from_string("\n\n\n\n\n\ncube(1);", false, origin).unwrap();
        profile_label(&Value::Undef, &ast[0])
    };
    assert_eq!(label(""), "line 7");
    assert_eq!(label("/a/b/part.scad"), "line 7 of part.scad");
}

#[test]
fn BcovProfileTime__AModuleInsideACachedSubtreeStillReports() {
    let cache = Arc::default();
    let code = "module m() { profile_time(\"part\") sphere(3); } union() { m(); translate([9,0,0]) cube(1); }";
    eval_src_with_cache(code, &cache);
    let log = eval_src_with_cache(code, &cache).messages();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("PROFILE: part: "), "{log:?}");
    assert!(log[0].contains("geometry cached"), "{log:?}");
}

#[test]
fn BcovBooleans__ReachedThroughAModuleValue() {
    // `%`, `*` and an untaken `if` are no operands; an empty call is one.
    let d = draw("i = module intersection; i() { cube(2); *cube(1); if (false) cube(1); }");
    assert_near!(d.volume, 8, 1e-9);
    let e = eval_src("i = module intersection; i() { cube(2); %cube(1); }");
    assert_eq!(e.bodies.len(), 2);
    assert_near!(e.bodies[0].solid().volume(), 8, 1e-9);
    assert_eq!(e.bodies[1].role, BodyRole::Background);
}

#[test]
fn BcovBooleans__AnEmptyPartBesideOneNotYetEvaluated() {
    let cut = "difference() { cube(1); translate([.5,0,0]) cube(1); }";
    assert_near!(draw(&format!("union() {{ {cut} cube(0); }}")).volume, 0.5, 1e-9);
    assert_near!(draw(&format!("union() {{ cube(0); {cut} }}")).volume, 0.5, 1e-9);
    // ... and one that turns out empty is dropped like any other.
    assert_eq!(draw("union() { difference() { cube(1); cube(2); } cube(0); }").solids, 0);
}

#[test]
fn BcovBooleans__KeepingTheMinuendsColourDropsAPartCutAwayWhole() {
    let mut e = prepare(
        "difference() { union() { color(\"red\") cube(1); color(\"blue\") translate([5,0,0]) cube(2); }\
         hull() { translate([-1,-1,-1]) cube(3); } translate([6,-1,-1]) cube(9); }",
        Default::default(),
    );
    e.ev.keep_minuend_color = true;
    let bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
    assert_eq!(bodies.len(), 1);
    assert_near!(bodies[0].solid().volume(), 4, 1e-9); // half the blue cube, the red one gone
    for id in bodies[0].solid().get_mesh_gl(-1).run_original_id {
        let c = e.ev.id_to_color[&id].expect("a colour");
        assert_near!(c[2], 1, 1e-6);
        assert_near!(c[0], 0, 1e-6);
    }
}

#[test]
fn BcovTopology__MinkowskiByAnOutlineWithAPointAlongItsSide() {
    let d = draw("minkowski() { square(1); polygon([[0,0],[1,0],[2,0],[2,2],[0,2]]); }");
    assert_near!(d.area2d, 9, 1e-6);
}

#[test]
fn BcovTopology__MeshRepairSaysWhenItCannotCloseAMesh() {
    // A tetrahedron with a fin on one edge, which three faces then share. The
    // doubled corner gives the repair something to do, the fin defeats it.
    let d = draw(
        "mesh_repair() polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1],[1,-1,-1],[1,0,1e-8]],\
         [[0,1,2],[0,3,5],[1,3,2],[2,3,0],[0,1,4]]);",
    );
    let want = "mesh_repair: could not rebuild the repaired mesh (NotManifold); geometry left unchanged";
    assert!(d.said(want), "{:?}", d.log);
}

#[test]
fn BcovTopology__MeshRepairSaysWhyAHoleIsLeftOpen() {
    // The fin alone: nothing to repair, and its two open edges run into the
    // edge with three faces.
    let d = draw(
        "mesh_repair() polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1],[1,-1,-1]],\
         [[0,1,2],[0,3,1],[1,3,2],[2,3,0],[0,1,4]]);",
    );
    let want = "mesh_repair: 1 hole(s) left open -- its rim runs into an edge with three or more faces, \
                or the faces cannot be wound one way";
    assert!(d.said(want), "{:?}", d.log);
}

#[test]
fn BcovLevelSet__FieldsAndEdgesOfTheWrongKind() {
    assert!(draw("levelset(module cube, [[0,0],[1,1]], edge=1);")
        .said("levelset(): the field function needs function(x,y) for 2D or function(x,y,z) for 3D"));
    assert!(draw("levelset([[1,2],[3,4]], edge=[1]);")
        .said("levelset(): a field array needs bounds=, or edge= (its sample spacing) to place it"));
}

#[test]
fn BcovLevelSet__ARegionTooSmallForItsGridIsNothing() {
    // Inside only at one corner, and there by next to nothing: the surface
    // lies within rounding error of that corner.
    let field = "levelset([[1e-30,-1],[-1,-1]], bounds=[[0,0],[1,1]], isovalue=[0,1/0]);";
    assert_eq!(draw(field).sections, 0);
}

#[test]
fn BcovLevelSet__AResampledGridReachesItsLastSample() {
    // The last node at x = -2 + 3.1 lands a rounding error past the bounds.
    let d = draw(
        "f = [for (i=[0:2]) [for (j=[0:2]) [for (k=[0:2]) 1-i ]]];\
         levelset(f, bounds=[[-2,-2,-2],[1.1,1.1,1.1]], edge=1.1);",
    );
    assert_near!(d.volume, 3.1 * 3.1 * 1.55, 1e-6);
    assert_near!(d.bounds.max.x, 1.1, 1e-9);
}

// ---- roof() -----------------------------------------------------------------

const METHODS: [&str; 2] = ["voronoi", "straight"];

fn roof(method: &str, shape: &str) -> Drawn {
    draw(&format!("roof(method=\"{method}\") {shape}"))
}
fn outline_of(shape: &str) -> Section {
    eval_src(&format!("union() {{{shape}}}")).bodies[0].flat().clone()
}
/// The volume of the roof over `shape`, layer by layer. At height t the straight-skeleton one is the
/// outline moved in by t, its corners kept sharp; the Voronoi one, which is as high as the outline is
/// far away, every point further than t from the outline.
fn roof_volume(method: &str, shape: &str, top: f64) -> f64 {
    const LAYERS: i32 = 400;
    let section = outline_of(shape);
    let area = |i: i32| {
        let t = top * (f64::from(i) + 0.5) / f64::from(LAYERS);
        match method {
            "straight" => section.offset(-t, JoinType::Miter, 1000.0, 0).area(),
            _ => section.offset(-t, JoinType::Round, 2.0, 180).area(),
        }
    };
    (0..LAYERS).map(area).sum::<f64>() * top / f64::from(LAYERS)
}
/// `shape` is written with `e`, the grid roof() snaps an outline this size to. A few hundred of those --
/// less than a thousandth of a unit -- leave corners all but on edges and edges all but on each other,
/// and the roof must still be that of the plain shape, e = 0.
fn expect_roof_ignores_hairlines(method: &str, shape: &str) {
    let d = draw(&format!("e=pow(2,-20); roof(method=\"{method}\", $fa=3) {shape}"));
    assert_eq!(d.solids, 1, "{shape}");
    assert!(d.log.is_empty(), "{shape}: {:?}", d.log);
    let want = roof_volume(method, &format!("e=0; {shape}"), d.bounds.max.z);
    assert!(want > 0.0, "{shape}");
    assert!((d.volume - want).abs() <= 1e-3 * want, "{} is not near {want}: {shape}", d.volume);
}

#[test]
fn BcovRoof__OutlinesThatMeetThemselvesRiseInLayers() {
    // Squares and diamonds on a grid: outlines touching at corners, holes
    // touching the rim, and many edges running out at the same moment.
    for shape in [
        "translate([0,2]) square(2); translate([2,0]) square(2); translate([2,4]) square(2);\
         translate([4,0]) square(2); translate([4,2]) square(2); translate([4,4]) square(2);",
        "for (p=[[0,0],[0,4],[2,0],[2,8],[4,4],[4,6],[6,0],[6,6],[8,0],[8,2]]) translate(p) square(2);",
        "for (p=[[0,6],[2,0],[2,4],[2,8],[4,0],[4,2],[4,6],[4,8],[6,0],[6,4],[6,8],[8,4],[8,6],[8,8]])\
         translate(p) square(2);",
        "difference() { square(6); translate([0,1]) circle(2,$fn=4); translate([2,5]) circle(3,$fn=4);\
         translate([4,2]) circle(2,$fn=4); translate([1,0]) circle(1,$fn=4); }",
        "difference() { square(6); translate([1,6]) circle(3,$fn=4); translate([6,4]) circle(1,$fn=4);\
         translate([5,1]) circle(1,$fn=4); translate([3,1]) circle(1,$fn=4); }",
        "polygon([[3,4],[8,3],[5,5]]); polygon([[0,3],[2,6],[2,4]]); polygon([[5,6],[2,4],[1,8]]);\
         polygon([[0,5],[7,8],[8,1]]);",
    ] {
        let d = roof("straight", &format!("{{{shape}}}"));
        let top = d.bounds.max.z;
        assert!(d.solids > 0 && top > 0.0, "{shape}");
        let want = roof_volume("straight", shape, top);
        assert!((d.volume - want).abs() <= 1e-3 * want, "{} is not near {want}: {shape}", d.volume);
        assert_near!(outline_of(shape).offset(-top - 1e-3, JoinType::Miter, 1000.0, 0).area(), 0, 1e-3);
    }
}

#[test]
fn BcovRoof__HairlinesInAnOutlineLeaveTheVoronoiRoofAsItWas() {
    for shape in [
        "difference(){ polygon([[800,-1050*e],[0,0],[400,800]]); polygon([[400,1050*e],[800,0],[400,0]]); }",
        "union(){ polygon([[0,0],[500,250],[250,0],[500,1200*e],[500+600*e,1200*e]]); }",
        "union(){ polygon([[750,750],[-1200*e,1200*e],[250,750],[500,750],[0,600*e]]); }",
        "union(){ polygon([[400-2631*e,0],[-2493*e,800],[400,0],[0,800],[0,400]]); }",
        "union(){ polygon([[600*e,0],[0,750],[250,0],[-1200*e,500],[0,250],[-600*e,500]]); }",
        "union(){ polygon([[0,750+1200*e],[500+600*e,250+600*e],[500,250+600*e]]);\
         polygon([[250+600*e,250],[250,250],[250,750],[250+600*e,750]]);\
         polygon([[250,500+600*e],[0,750],[0,500+1200*e],[750,500],[500,750]]); }",
        "union(){ polygon([[0,800-762*e],[-1950*e,800-1161*e],[0,0],[400,0]]); }",
        "union(){ polygon([[400-700*e,1050*e],[0,0],[400,800],[400,0]]); }",
        "polygon([[250-600*e,500],[250,500],[0-1200*e,0+600*e],[500-1200*e,0]]);",
        "polygon([[500+700*e,500+1400*e],[500-2100*e,0],[500+2800*e,500-700*e],[500+2800*e,0],[400,400]]);",
        "polygon([[0,0],[0-600*e,750],[0+600*e,0],[500,750+600*e],[750,500]]);",
        "polygon([[750,0],[250,750-1200*e],[750,0-1200*e],[0,750+600*e],[500+600*e,0-600*e],\
         [250,250+1200*e],[0,250]]);",
        "polygon([[500+700*e,400],[500-2100*e,800],[500-2800*e,500+2800*e],[500,800],[0,500+1400*e]]);",
    ] {
        expect_roof_ignores_hairlines("voronoi", shape);
    }
}

#[test]
fn BcovRoof__HairlinesInAnOutlineLeaveTheStraightRoofAsItWas() {
    for shape in [
        "union(){ polygon([[0,800-1050*e],[800,800-1050*e],[0,800]]); polygon([[800,800],[400,400],[0,400]]); }",
        "union(){ polygon([[450+310*e,0],[450,450],[0,600],[900,0],[300,0],[0,750]]);\
         polygon([[150,300],[150-513*e,300],[150-208*e,900]]); }",
        "union(){ polygon([[0,750],[750,250-1200*e],[500,750]]); polygon([[250,500],[750+1200*e,250+600*e],[500,250]]); }",
        "union(){ polygon([[500,500],[500-700*e,500-2800*e],[500-1400*e,0],[400,500+2800*e]]);\
         polygon([[500-1400*e,500-700*e],[500+2800*e,500+2800*e],[0,500+700*e],[500-1400*e,500+1400*e],\
         [500+2800*e,500+2100*e],[500,500+2100*e],[500+2100*e,500]]); }",
        "union(){ polygon([[0+366*e,750],[750,0],[150+422*e,150],[150-204*e,450],[750,900],[450+459*e,300],[0-214*e,0]]);\
         polygon([[300-284*e,750],[450,150],[600,900],[450-387*e,300],[600,300]]); }",
        "union(){polygon([[800,800],[800,500-1400*e],[500-700*e,800],[500+2100*e,500+2100*e],[500+700*e,0],\
         [500-1400*e,500+700*e]]); polygon([[800,400],[500-2800*e,500-700*e],[500-1400*e,500+2800*e],\
         [500-700*e,500+2800*e],[500-1400*e,500+700*e],[500-2800*e,500+1400*e],[500+2800*e,500]]);}",
    ] {
        expect_roof_ignores_hairlines("straight", shape);
    }
}

#[test]
fn BcovRoof__ASliverTooThinForTheGridHasNoRoofToSpeakOf() {
    // 800 long and under 0.002 wide.
    let d = draw("e=pow(2,-20); roof() polygon([[-1050*e,0],[350*e,400+1050*e],[700*e,0],[400-700*e,800]]);");
    assert!(d.volume < 1e-3, "{}", d.volume);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

#[test]
fn BcovRoof__AnOutlineTooLargeForANumberHasNoRoof() {
    for method in METHODS {
        for shape in [
            "scale([1e200,1]) scale([1e200,1]) square(1);", // an infinite corner
            // Every coordinate inf - inf.
            "multmatrix([[1e200,-2e200,0,0],[-2e200,1e200,0,0]]) scale([1e200,1e200]) translate([1,1]) square(1);",
        ] {
            assert_eq!(roof(method, shape).solids, 0, "{method} {shape}");
        }
    }
}

#[test]
fn BcovRoof__SquaresTouchingAtACornerEachGetAPyramid() {
    for method in METHODS {
        let d = roof(method, "{ square(4); translate([4,4]) square(4); }");
        assert_near!(d.volume, 2.0 * 32.0 / 3.0, 1e-4);
        assert_near!(d.bounds.max.z, 2, 1e-6);
    }
}

#[test]
fn BcovRoof__ANarrowNeckLeavesThePiecesEitherSideAlone() {
    // Two triangles joined by a neck about a millionth as wide as the outline.
    // A triangle's roof is a pyramid as high as its inscribed circle's radius.
    let area = 500.0 * 800.0 / 2.0;
    let r = 2.0 * area / (800.0 + 2.0 * 500f64.hypot(400.0));
    for method in METHODS {
        for top in ["400.0005", "400.0012"] {
            let d = roof(method, &format!("polygon([[0,0],[500,400],[1000,0],[1000,800],[500,{top}],[0,800]]);"));
            assert_near!(d.volume, 2.0 * area * r / 3.0, 1e-4 * area * r);
            assert_near!(d.bounds.max.z, r, 0.01);
        }
    }
}

#[test]
fn BcovRoof__AStripIsAsHighAsHalfItsWidth() {
    let strip = |method, w: f64| roof(method, &format!("square([1000,{w}]);"));
    for (method, w) in [("straight", 0.0011), ("voronoi", 0.0015)] {
        let want = w * w * 1000.0 / 4.0 - w * w * w / 12.0;
        assert_near!(strip(method, w).volume, want, 0.01 * want);
    }
    // Under a millionth of its length wide, it is closed up as rounding is.
    for method in METHODS {
        assert_eq!(strip(method, 0.0002).solids, 0, "{method}");
    }
}

#[test]
fn BcovRoof__ASpeckBesideAHugeOutlineChangesNothing() {
    for method in METHODS {
        let d = roof(method, "{ square(1e5); translate([2e5,0]) square(1e-5); }");
        assert_near!(d.volume, 1e15 / 6.0, 1e9);
        assert_near!(d.bounds.max.z, 5e4, 1e-3);
    }
}

#[test]
fn BcovRoof__AnOutlineWithNoAreaHasNoRoof() {
    for shape in [
        "intersection() { square(1); translate([5,0]) square(1); }",
        "polygon([[0,0],[1,0],[2,0]]);",
        "offset(delta=-2) square(1);",
    ] {
        let d = draw(&format!("roof() {shape}"));
        assert_eq!(d.solids, 0, "{shape}");
        assert!(!d.said("roof"), "{shape}: {:?}", d.log); // and nothing went wrong
    }
}

// ---- offset() of a solid ----------------------------------------------------

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn solid_of(code: &str) -> Solid {
    Solid::batch(OpType::Add, eval_src(code).bodies.into_iter().filter_map(|b| b.body).collect())
}
/// The corners of each triangle.
fn triangles(m: &Solid) -> Vec<[Vec3; 3]> {
    let g = m.get_mesh_gl64(-1);
    let at = |v: &u64| {
        let v = *v as usize * g.num_prop as usize;
        v3(g.vert_properties[v], g.vert_properties[v + 1], g.vert_properties[v + 2])
    };
    g.tri_verts.chunks_exact(3).map(|t| [at(&t[0]), at(&t[1]), at(&t[2])]).collect()
}
fn normal_of([a, b, c]: [Vec3; 3]) -> Vec3 {
    cross(b - a, c - a)
}
/// The mitered offset of a convex solid: the space behind all its faces' planes moved out by d.
fn convex_offset_volume(m: &Solid, d: f64) -> f64 {
    let mut out = Manifold::cube(v3(1000.0, 1000.0, 1000.0), true);
    for t in triangles(m) {
        let n = normal_of(t);
        let n = n / length(n);
        out = out.trim_by_plane(-n, -(dot(n, t[0]) + d));
    }
    out.volume()
}

#[test]
fn BcovOffset3D__ACornerOfUnevenFacesKeepsOnlyItsOutermostPoints() {
    // Where more than three faces meet, some of the points three moved planes
    // share lie outside a fourth plane, and are no corner of the offset.
    for shape in [
        "scale([1,2,1]) cylinder(r1=3, r2=0, h=4, $fn=5);",
        "hull() { translate([2,5,0]) cube(1); translate([2,5,3]) cube(1); translate([4,4,3]) cube(0.01);\
         translate([4,3,0]) cube(1); }",
    ] {
        let want = convex_offset_volume(&solid_of(shape), 1.0);
        assert_near!(draw(&format!("offset(delta=1) {shape}")).volume, want, 1e-5 * want);
    }
}

#[test]
fn BcovOffset3D__ANeedleThinBladeKeepsItsLongMiter() {
    // A pyramid has an inscribed sphere, of radius 5e-5 here, and moving every
    // face out by 1 scales it by (r + 1) / r: the miter runs out 400,000 units.
    let v = 50.0 * 1e-5 * 20.0 / 3.0;
    let slant = (20.0 * 5f64.hypot(5e-5)).hypot(5.0 * 5e-5);
    let s = 50.0 * 1e-5 + 4.0 * slant / 2.0;
    let r = 3.0 * v / s;
    let want = v * ((r + 1.0) / r).powi(3);
    let d = draw("offset(delta=1) scale([1,1e-5,1]) cylinder(r1=5, r2=0, h=20, $fn=4);");
    assert_near!(d.volume, want, 1e-3 * want);
}

#[test]
fn BcovOffset3D__EveryCavityIsOffsetByItself() {
    let two = "difference() { cube([30,20,20], center=true); translate([-6,0,0]) cube(3, center=true);\
               translate([6,0,0]) cube(8, center=true); }";
    let volume = |by: &str, of: &str| draw(&format!("offset(delta={by}) {of}")).volume;
    assert_near!(volume("1", two), 32 * 22 * 22 - 1 - 216, 1e-3);
    assert_near!(volume("2", two), 34 * 24 * 24 - 64, 1e-3); // one is filled
    assert_near!(volume("-1", two), 28 * 18 * 18 - 125 - 1000, 1e-3);
    // By less than a thousandth of the cavity.
    let one = "difference() { cube(20, center=true); cube(4, center=true); }";
    assert_near!(volume("-0.001", one), 19.998f64.powi(3) - 4.002f64.powi(3), 1e-4);
}

#[test]
fn BcovOffset3D__ARoundedCavityGrowsByTheFacetedBall() {
    // The cavity is the cube swept by the ball of $fn=8: an octagon of radius
    // 1 whichever way it is seen, two cones and two frusta of octagons.
    let (oct, h) = (2.0 * SQRT_2, 0.5f64.sqrt());
    let ball = 2.0 * ((1.0 - h) * oct / 2.0 + h * oct * (1.0 + h + 0.5)) / 3.0;
    let cavity = 64.0 + 16.0 * 3.0 * 2.0 + 4.0 * 3.0 * oct + ball;
    let d = draw("offset(r=-1, $fn=8) difference() { cube(20, center=true); cube(4, center=true); }");
    assert_near!(d.volume, 18.0 * 18.0 * 18.0 - cavity, 1e-3);
}

fn slab(lo: [f64; 3], hi: [f64; 3]) -> Solid {
    let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
    Manifold::cube(hi - lo, false).translate(lo).into()
}
fn tetra(points: [[f64; 3]; 4]) -> Solid {
    Solid::from_mesh64(&MeshGL64 {
        num_prop: 3,
        vert_properties: points.concat(),
        tri_verts: vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3],
        ..Default::default()
    })
}
/// Each vertex moved by up to 2e along each axis, no two neighbours alike.
fn shaken(m: &Manifold, e: f64, step: i64) -> Solid {
    let shake = |v: &mut Vec3| {
        let on_grid = |c: f64| (12.0 * c).round() as i64;
        let q = on_grid(v.x) * step + on_grid(v.y) * (step + 7) + on_grid(v.z) * (step + 31) + 1000003;
        *v = *v + v3((q % 5 - 2) as f64, (q / 5 % 5 - 2) as f64, (q / 25 % 5 - 2) as f64) * e;
    };
    m.warp(shake).into()
}

#[test]
fn BcovOffset3D__ASliverBesideACubeIsGoneWhenBothShrink() {
    // A tetrahedron from a hair to 0.002 thick beside a cube of side 2, which
    // is all that can be left.
    let cube = slab([3.0, 0.0, -1.0], [5.0, 2.0, 1.0]);
    for (mode, d) in [(Delta, 0.5), (Delta, 1.0), (Delta, 1.5), (Chamfer, 1.0)] {
        // The C++ test has -4e-11 for -3e-11. Where `g` is negative the tetrahedron is inside out, which no
        // script can make, and both evaluators then miss by over 1e-3 at 7 in 100 values, not the same ones.
        for g in [-4e-9, -5e-4, -4e-5, -3e-11, -2e-3, -1e-8, 3e-7] {
            let sliver = tetra([[0.0; 3], [4.0, 0.0, 0.0], [2.0, g, 0.0], [1.0, 1.0, 3.0]]);
            let got = offset3d(&cube.clone().plus(&sliver), -d, mode, 6).volume();
            let want = (2.0 - 2.0 * d).max(0.0).powi(3);
            assert!((got - want).abs() <= 1e-3, "{g} by {d}: {got} is not {want}");
        }
    }
    // And one lying flat, whose corner is 1e-11 over the opposite face.
    let flat = tetra([[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [1.0, 1.0, 1e-11]]);
    assert_near!(offset3d(&cube.plus(&flat), -0.1, Delta, 5).volume(), 1.8 * 1.8 * 1.8, 1e-3);
}

#[test]
fn BcovOffset3D__ASheetGrowsToASlabCutOffAtItsEdges() {
    // A triangle of area 8 and next to no thickness, its rim cut flat.
    for g in [1e-7, 1e-8, 1e-9] {
        let sheet = tetra([[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [1.0, 1.0, g]]);
        assert_near!(offset3d(&sheet, 0.75, Chamfer, 3).volume(), 8.0 * 1.5, 1e-4);
    }
}

#[test]
fn BcovOffset3D__FacesShakenByAHairOffsetAsFlatOnes() {
    // A regular tetrahedron, of inradius 1/sqrt(3): its miter is itself scaled.
    let r = 1.0 / 3f64.sqrt();
    let regular = shaken(&Manifold::tetrahedron().refine(3), 1e-7, 7);
    assert_near!(offset3d(&regular, 0.75, Delta, 4).volume(), 8.0 / 3.0 * ((r + 0.75) / r).powi(3), 1e-3);
    // Walls 1 thick, with a window through them, are gone at 1.5.
    let window = slab([0.0; 3], [4.0; 3]).minus(&slab([1.0, -1.0, 1.0], [3.0, 5.0, 3.0]));
    assert!(offset3d(&shaken(&window.refine(3), 1e-7, 6), -1.5, Delta, 6).is_empty());
}

#[test]
fn BcovOffset3D__OnlyThePillarsRootIsLeftOfAPlateAsThickAsTheBall() {
    // $fn=4 makes the ball an octahedron of radius 0.5. Its middle fits a plate
    // 1 thick in one plane only, and a 1 by 1 pillar on one line; where they
    // join it has a pyramid of base 1 by 1 and height 0.5 to move in.
    let m = slab([0.0; 3], [4.0, 4.0, 1.0]).plus(&slab([1.0, 1.0, 0.0], [2.0, 2.0, 3.0]));
    for s in [m.clone(), shaken(&m.refine(2), 1e-8, 8), shaken(&m.refine(4), 1e-8, 4)] {
        assert_near!(offset3d(&s, -0.5, Round, 4).volume(), 1.0 / 6.0, 1e-5);
    }
}

#[test]
fn BcovOffset3D__AConeCutAHairOffItsAxisIsGoneWhenItShrinksPastItsMiddle() {
    // A six-sided cone, with two pieces cut out along planes 3e-11 off its middle.
    let cut = slab([-5.0, -5.0, 0.0], [5.0, 0.0, 6.0]).rotate(0.0, 0.0, -45.0);
    let w = 3e-11 / SQRT_2;
    let cone = Solid::from(Manifold::cylinder(3.0, 2.0, 0.0, 6))
        .minus(&cut.translate(v3(w, 0.0, 2.0)).into())
        .minus(&cut.translate(v3(w, 0.0, 0.0)).rotate(0.0, 270.0, 0.0).into());
    assert!(offset3d(&cone, -2.0, Delta, 5).is_empty());
}

#[test]
fn BcovOffset3D__BoxesThatNearlyMeetLeaveNothingThinnerThanTheOffset() {
    // No part of it is 2 thick; its boxes miss each other's faces by 1e-10 to 1e-6.
    let m = slab([3.0, 1.0, 3.0], [6.0, 3.0, 7.0])
        .plus(&slab([3.0, 3.0, 0.0], [4.0, 6.0, 4.0 - 1e-10]))
        .minus(&slab([3.0 + 2e-9, 3.0, 3.0], [6.0 + 2e-9, 6.0, 6.0 + 2e-8]))
        .minus(&slab([4.0, 1.0, 4.0], [7.0, 5.0 + 1e-6, 8.0]));
    assert_near!(offset3d(&m, -1.0 + 2e-9, Chamfer, 8).volume(), 0, 1e-6);
}

#[test]
fn BcovOffset3D__ACavityInTheNotchOfAnotherIsNotInsideIt() {
    // An L-shaped cavity, a second one in the L's notch and a loose block in the L.
    let m = slab([0.0; 3], [12.0, 12.0, 8.0])
        .minus(&slab([1.5; 3], [10.5, 4.0, 6.5]))
        .minus(&slab([1.5; 3], [4.0, 10.5, 6.5]))
        .minus(&slab([7.5, 7.5, 2.5], [9.5, 9.5, 5.5]));
    assert_near!(offset3d(&m, 0.5, Delta, 8).volume(), 13.0 * 13.0 * 9.0 - 21.75 * 4.0 - 2.0, 1e-4);
    let loose = m.plus(&slab([2.2; 3], [3.2, 3.2, 5.0]));
    assert_near!(
        offset3d(&loose, -0.25, Delta, 8).volume(),
        11.5 * 11.5 * 7.5 - 48.0 * 5.5 - 2.5 * 2.5 * 3.5 + 0.5 * 0.5 * 2.3,
        1e-4
    );
}

#[test]
fn BcovOffset3D__ASolidOfNoVolumeHasNoOffset() {
    let hull = |points: [[f64; 3]; 4]| Solid::from(Manifold::hull(&points.map(Vec3::from)));
    let flat = hull([[2.0, 6.0, 0.0], [2.0, 0.0, 0.0], [4.0, 6.0, 4.0], [2.0, 2.0, 0.0]]);
    let thin = hull([[6.0, 0.0, 4.0], [4e-15, 0.0, 0.0], [0.0; 3], [2.0, 6.0, -4e-15]]);
    for mode in [Round, Delta, Chamfer] {
        assert!(offset3d(&flat, -3.0, mode, 3).is_empty());
        assert!(offset3d(&thin, -1.0, mode, 8).is_empty());
        if mode != Round {
            assert!(offset3d(&thin, 1.0, mode, 8).is_empty());
        }
        assert!(offset3d(&Solid::default(), 1.0, mode, 8).is_empty());
    }
}

#[test]
fn BcovOffset3D__ASpeckHasNothingLeftWhenItShrinks() {
    // The squares of its edges' lengths are below the smallest number.
    for a in [1e-12, 1e-150] {
        let cube = slab([0.0; 3], [a; 3]);
        let notched = cube.clone().minus(&slab([0.0; 3], [a / 2.0; 3]));
        for mode in [Round, Delta, Chamfer] {
            assert!(offset3d(&cube, -1.0, mode, 6).is_empty(), "{a}");
            assert!(offset3d(&notched, -1.0, mode, 6).is_empty(), "{a}");
        }
    }
}

#[test]
fn BcovOffset3D__ASliversLongMiterLeavesTheCubeBesideItWhole() {
    // The sliver's edges are 1e-8 sharp and run out hundreds of thousands of
    // units; the cube's own offset must still be in the result.
    let sliver = tetra([[0.0; 3], [2e-8, 0.0, 0.0], [0.0, 4.0, 0.0], [1.0, 1.0, 3.0]]);
    let got = offset3d(&slab([3.0, 0.0, -1.0], [5.0, 2.0, 1.0]).plus(&sliver), 1.5, Delta, 3);
    assert_eq!(got.status(), MeshError::NoError);
    let missing = slab([1.5, -1.5, -2.5], [6.5, 3.5, 2.5]).minus(&got).volume();
    assert!(missing < 0.01, "{missing}");
}

#[test]
fn BcovOffset3D__ASolidThinnerThanTheOffsetIsGone() {
    // The second cube is 0.1 too thin to survive, the third survives by 1e-4.
    let d = draw("offset(delta=-1) { cube(10); translate([20,0,0]) cube(1.9); translate([30,0,0]) cube(2.0001); }");
    assert_near!(d.volume, 512, 1e-4);
    assert!(d.bounds.max.x < 9.001, "{}", d.bounds.max.x);
}

#[test]
fn BcovOffset3D__NothingIsMissingWhereSolidsCrossAtOddAngles() {
    // Hundreds of near-coplanar pieces, whose union can drop one: every face
    // moved out by d must still be in the offset, with all it swept, and the
    // offset can reach no further than d past the solid.
    let body = "union() { cylinder(r1=3, r2=0, h=2, $fn=8, center=true);\
                translate([3,-2,-2]) rotate([53,82,0]) cube([7,3,4], center=true);\
                translate([-1,-1,1]) rotate([46,60,0]) sphere(2, $fn=5);\
                translate([-4,-1,-2]) rotate([32,90,0]) cylinder(r1=2, r2=0, h=7, $fn=5, center=true); }";
    let d = 0.3;
    let (solid, got) = (solid_of(body), solid_of(&format!("offset(delta=0.3, chamfer=true) {body}")));
    let mut swept = vec![];
    for t in triangles(&solid) {
        let n = normal_of(t);
        if length(n) >= 1.0 {
            // Enough without the smallest.
            let out = n * (d / length(n));
            swept.push(Solid::from(Manifold::hull(&[t, t.map(|p| p + out)].concat())));
        }
    }
    assert!(swept.len() > 20, "{}", swept.len());
    assert_near!(Solid::batch(OpType::Add, swept).minus(&got).volume(), 0, 1e-4);
    let (a, b) = (solid.bounding_box(), got.bounding_box());
    for k in 0..3 {
        assert!(b.min[k] >= a.min[k] - d - 1e-6);
        assert!(b.max[k] <= a.max[k] + d + 1e-6);
    }
}

#[test]
fn BcovOffset3D__TimingIsPrintedOnRequest() {
    if std::env::var_os("OFFSET3D_TIMING").is_some() {
        assert_near!(draw("offset(delta=1) cube(10);").volume, 1728, 1e-3);
        return;
    }
    // A run of its own, as a test must not change the environment of the others.
    let test = std::thread::current().name().unwrap().to_string();
    let mut again = std::process::Command::new(std::env::current_exe().unwrap());
    let out = again.args(["--exact", &test, "--nocapture"]).env("OFFSET3D_TIMING", "1").output().unwrap();
    assert!(out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    for phase in ["offset3d pieces", "offset3d union", "offset3d simplify", "offset3d clean"] {
        assert!(said.contains(phase), "{phase}: {said}");
    }
}

// ---- alpha_wrap() -----------------------------------------------------------

#[test]
fn BcovAlphaWrap__AnObtuseTriangleIsWrappedWhicheverCornerComesFirst() {
    // The points within 0.2 of a flat triangle: a slab over each side, half a
    // cylinder along each edge and a ball shared between the corners.
    let perimeter = 4.0 + 10f64.hypot(1.0) + 6f64.hypot(1.0);
    let o = 0.2;
    let want = 2.0 * o * 2.0 + PI * o * o / 2.0 * perimeter + 4.0 * PI / 3.0 * o * o * o;
    for face in ["[0,1,2]", "[1,2,0]", "[2,0,1]", "[2,1,0]"] {
        let d = draw(&format!("alpha_wrap(0.1, 0.2) polyhedron([[0,0,0],[4,0,0],[-6,1,0]], [{face}]);"));
        assert!(d.volume < want, "{face}"); // its corners all lie on that surface
        assert!(d.volume > 0.93 * want, "{face}");
        assert_near!(d.bounds.max.x - d.bounds.min.x, 10.4, 0.05);
        assert_near!(d.bounds.max.z - d.bounds.min.z, 0.4, 0.01);
    }
}

#[test]
fn BcovAlphaWrap__APointHasNoSizeToScaleTheDefaultsBy() {
    assert_eq!(draw("alpha_wrap(points=[[1,2,3]]);").solids, 0);
    let d = draw("alpha_wrap(0.1, 0.5, points=[[1,2,3]]);");
    assert_near!(d.volume, PI / 6.0, 0.05);
    assert_near!(d.bounds.center().x, 1, 0.02);
}

// ---- Shapes that round to nothing -------------------------------------------

#[test]
fn BcovExtrude__ATurnTooSmallToMoveAVertexDrawsNothing() {
    let d = draw("rotate_extrude(angle=1e-20) translate([5,0]) square(10);");
    assert_eq!(d.solids, 0);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

#[test]
fn BcovExtrude__ProjectionLeavesOutBackgroundAndFlatChildren() {
    // The % square is scenery and has no solid to project.
    assert_near!(draw("projection() { %square(5); cube(1); }").area2d, 1, 1e-9);
}

#[test]
fn BcovLevelset__ASpeckTooSmallForTheBoxIsNothing() {
    // Inside by 1e-14 of a cell at one corner sample only.
    let d = draw(
        "levelset([for(i=[0:2]) [for(j=[0:2]) [for(k=[0:2]) i+j+k==0 ? -1e-14 : 1]]],\
         bounds=[[0,0,0],[1,1,1]]);",
    );
    assert_eq!(d.solids, 0);
    assert!(d.log.is_empty(), "{:?}", d.log);
}

// ---- polyhedron() faces -----------------------------------------------------

#[test]
fn BcovPolyhedron__AFaceWithNoEarStillClosesTheSolid() {
    // A tetrahedron whose faces reach the edge x = 0..10 through two middle
    // points 2^-43 apart, one point once rounded to float. The face between
    // them is so thin that no corner of it counts as an ear.
    let d = draw(
        "w = pow(2,-44);\
         polyhedron([[0,1,0], [5,1-w,0], [10,1,0], [5,1+w,0], [5,-9,0], [5,1,10]],\
         [[4,2,3,0], [5,0,1,2], [3,2,1,0], [5,4,0], [4,5,2]]);",
    );
    assert!(d.log.is_empty(), "{:?}", d.log);
    assert_eq!(d.solids, 1);
    assert_near!(d.volume, 1000.0 / 6.0, 1e-6);
}

#[test]
fn BcovPolyhedron__AFaceThatRunsAlongAnEdgeTwiceKeepsBothSidesOfIt() {
    // Two tetrahedra touching along the edge 0-1, their faces in the plane
    // z = 0 given as one face: 3 1 0, then 2 1 0.
    let d = draw(
        "polyhedron([[0,0,0], [10,0,0], [0,10,0], [0,-10,0], [1,1,-10], [1,-1,10]],\
         [[3,1,0,2,1,0], [4,0,1], [4,1,2], [4,2,0], [5,0,1], [5,1,3], [5,3,0]]);",
    );
    assert!(d.log.is_empty(), "{:?}", d.log);
    assert_near!(d.volume, 2.0 * 1000.0 / 6.0, 1e-6);
}

#[test]
fn BcovPolyhedron__ATriangleWithTwoSidesIsNotAnOpenSurface() {
    // Closed and consistently wound, but no solid: neither complaint fits.
    let d = draw("polyhedron([[0,0,0], [1,0,0], [0,1,0]], [[0,1,2], [0,2,1]]);");
    let want = "mesh is not a valid solid (1 duplicate face); drawing the object as a surface";
    assert!(d.said(want), "{:?}", d.log);
    assert!(!d.said("not closed"));
    assert!(!d.said("not consistently wound"));
}

// ---- alpha_wrap(): input that lies exactly on the edge of a rule ------------

#[test]
fn BcovAlphaWrap__TrianglesWithAllThreeCornersInLineAddNothingToThePlateTheyLieIn() {
    // Forty of them, their corners in every order, exactly in the plane.
    let slivers = "[for(i=[0:39]) let(a=i%3, b=(i*5)%4, c=1+i%2, d=(i*3)%2+(i%5==0?1:0))\
                   for(j=[[0,2,1],[1,0,2],[0,1,2]][i%3]) (U*(a+c*j)+V*(b+d*j))/8]";
    for plate in [
        "U=[0.25,-0.375,1]; V=[0.875,-0.875,0.125];",
        "U=[0.5,-0.75,1]; V=[-1,0.25,0.625];",
        "U=[-0.5,0.875,0.25]; V=[0.75,1,-0.375];",
        "U=[1,0.125,-0.25]; V=[0.375,0.5,0.875];",
    ] {
        let wrap = |points: &str, faces: &str| {
            draw(&format!(
                "{plate} alpha_wrap(0.3, 0.05) polyhedron(concat([[0,0,0], U, U+V, V], {points}),\
                 concat([[0,1,2], [0,2,3]], {faces}));"
            ))
        };
        let (bare, with) = (wrap("[]", "[]"), wrap(slivers, "[for(i=[0:39]) [4+3*i, 5+3*i, 6+3*i]]"));
        assert_eq!(with.solids, 1, "{plate}");
        assert_near!(with.volume, bare.volume, 1e-9);
        assert!(bare.volume > 0.04, "{plate}");
    }
}

#[test]
fn BcovAlphaWrap__ABallWhoseCentreIsJustAtTheOffsetStillGetsIn() {
    // Two points 2*offset apart, give or take 1e-5: the balls that come up to
    // the middle have centres within rounding of the offset distance.
    for (cloud, alpha) in [
        ("H=10*(1+1e-6)/0.9996649438686944; D=[0.115,-0.652,0.749];", 20),
        ("H=10*(1+1e-6)/1.0000844964301765; D=[-0.877,0.456,0.152];", 10),
        ("H=10*(1+9e-6)/1.0006203076092348; D=[0.724,-0.364,-0.587];", 20),
        ("H=10*(1+6e-6)/1.0003169497714213; D=[-0.208,0.911,-0.357];", 10),
    ] {
        let e = eval_src(&format!("{cloud} alpha_wrap({alpha}, 10, points=[H*D,-H*D]);"));
        assert_eq!(e.bodies.len(), 1, "{cloud}");
        let skin = e.bodies[0].solid();
        assert_eq!(skin.status(), MeshError::NoError, "{cloud}");
        assert!(skin.volume() > 800.0, "{cloud}");
        // Every corner of the skin is the offset away from the nearer point.
        let points = eval_src(&format!("{cloud} for(s=[1,-1]) translate(s*H*D) cube(1e-3, center=true);"));
        let at: Vec<Vec3> = points.bodies.iter().map(|b| b.solid().bounding_box().center()).collect();
        assert_eq!(at.len(), 2);
        for p in triangles(skin).into_iter().flatten() {
            assert_near!(length(p - at[0]).min(length(p - at[1])), 10, 1e-3);
        }
    }
}

#[test]
fn BcovAlphaWrap__TwoPointsTheOffsetApartFromTheMiddleMakeOneSolid() {
    for h in ["10*(1-56e-6)", "10", "10*(1+49e-6)"] {
        let d = draw(&format!("H={h}; alpha_wrap(3, 10, points=[[-H,0,0],[H,0,0]]);"));
        assert_eq!(d.solids, 1, "{h}");
        assert!(d.log.is_empty(), "{h}: {:?}", d.log);
        // Under two balls of radius 10, and most of them.
        assert!(d.volume > 7600.0 && d.volume < 8378.0, "{h}: {}", d.volume);
        assert_near!(d.bounds.max.x, 20, 0.5);
        assert_near!(d.bounds.min.x, -20, 0.5);
    }
}

#[test]
fn BcovAlphaWrap__AnOffsetLostInTheCoordinatesRoundingNeverDrawsABrokenSkin() {
    // 1e-10 and less, next to coordinates of 100 and 1000.
    for code in [
        "alpha_wrap(30, 1e-10, points=[[150,100,150],[100,103,105],[150,103,100],[105,150,103]]);",
        "alpha_wrap(10, 1e-10, points=[[1050,1000,1003],[1005,1000,1005]]);",
        "alpha_wrap(10, 1e-12, points=[[105,100,103],[150,100,105]]);",
        "alpha_wrap(1, 1e-13, points=[[1000,1000,1000],[1050,1000,1000],[1000,1050,1000],[1000,1000,1050]]);",
    ] {
        let d = draw(code);
        let fine = if d.solids > 0 { d.volume < 1e-6 } else { d.said("alpha or offset is too small") };
        assert!(fine, "{code}: {} {:?}", d.volume, d.log);
    }
}
