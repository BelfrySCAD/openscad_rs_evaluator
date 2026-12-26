//! .csg files: the tree of a script, as a script.

use crate::common::*;
use openscad_rs_evaluator::export::*;
use openscad_rs_evaluator::export_csg::trim_csg_tree;
use openscad_rs_evaluator::manifold_cache::cache_key;

// .csg: the evaluated tree written back out as OpenSCAD source. The layout
// is OpenSCAD's own (`openscad -o x.csg`, 2026.11-RC1), which FreeCAD's
// importer also parses.

fn csg_of(tree: &[CsgRef], bodies: &[ColoredBody]) -> (String, Vec<String>) {
    let path = temp_path("out.csg");
    let opts = ExportOptions { csg_tree: Some(tree), ..Default::default() };
    let warnings = export_model(&path, bodies, &opts).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    (text, warnings)
}
fn csg_text(e: &Evaluated) -> String {
    csg_of(&e.tree, &e.bodies).0
}
pub fn csg(code: &str) -> String {
    csg_text(&eval_src(code))
}

struct Measure {
    volume: f64,
    surface: f64,
    area2d: f64,
    solid: Box3,
    flat: Rect,
}
fn measure(bodies: &[ColoredBody]) -> Measure {
    let (mut solid, mut flat) = (Solid::default(), Section::default());
    for b in bodies.iter().filter(|b| !matches!(b.role, BodyRole::Background | BodyRole::HighlightGhost)) {
        if let Some(body) = &b.body {
            solid = solid.plus(body);
        } else if let Some(section) = &b.section {
            flat = flat.plus(section);
        }
    }
    Measure {
        volume: solid.volume(),
        surface: solid.surface_area(),
        area2d: flat.area(),
        solid: solid.bounding_box(),
        flat: flat.bounds(),
    }
}
fn expect_same(a: &Measure, b: &Measure, what: &str) {
    let tol = 1e-4;
    let near = |a: f64, b: f64, tol: f64| assert!((a - b).abs() <= tol, "{a} is not within {tol} of {b}\n{what}");
    near(a.volume, b.volume, tol * (1.0 + a.volume.abs()));
    near(a.surface, b.surface, tol * (1.0 + a.surface.abs()));
    near(a.area2d, b.area2d, tol * (1.0 + a.area2d.abs()));
    if a.volume != 0.0 {
        for i in 0..3 {
            near(a.solid.min[i], b.solid.min[i], tol);
            near(a.solid.max[i], b.solid.max[i], tol);
        }
    }
    if a.area2d != 0.0 {
        near(a.flat.min.x, b.flat.min.x, tol);
        near(a.flat.min.y, b.flat.min.y, tol);
        near(a.flat.max.x, b.flat.max.x, tol);
        near(a.flat.max.y, b.flat.max.y, tol);
    }
}

// The .csg of `code` must evaluate, silently, to the model `code` draws.
fn round_trip(code: &str) {
    let e = eval_src(code);
    let want = measure(&e.bodies);
    assert!(want.volume > 0.0 || want.area2d > 0.0, "{code}");
    let text = csg_text(&e);
    let back = eval_src(&text);
    let what = format!("{code}\n{}", text.chars().take(2000).collect::<String>());
    assert!(back.messages().is_empty(), "{:?}\n{what}", back.messages());
    expect_same(&want, &measure(&back.bodies), &what);
}

#[test]
fn ExportCsg__IsAnOfferedFormat() {
    assert!(EXPORT_EXTENSIONS.contains(&".csg"));
}

#[test]
fn ExportCsg__WritesPrimitivesAsOpenScadDoes() {
    assert_eq!(csg("cube([1,2,3], center=true);"), "cube(size = [1, 2, 3], center = true);\n");
    assert_eq!(csg("square([1,2]);"), "square(size = [1, 2], center = false);\n");
    assert_eq!(csg("circle(3);"), "circle($fn = 0, $fa = 12, $fs = 2, r = 3);\n");
    assert_eq!(csg("sphere(3);"), "sphere($fn = 0, $fa = 12, $fs = 2, r = 3);\n");
    assert_eq!(csg("sphere(3, style=\"octa\");"), "sphere($fn = 0, $fa = 12, $fs = 2, r = 3, style = \"octa\");\n");
    assert_eq!(
        csg("polygon([[0,0],[4,0],[0,4]]);"),
        "polygon(points = [[0, 0], [4, 0], [0, 4]], paths = undef, convexity = 1);\n"
    );
    assert_eq!(
        csg("polygon([[0,0],[4,0],[0,4]], [[0,1,2]]);"),
        "polygon(points = [[0, 0], [4, 0], [0, 4]], paths = undef, convexity = 1);\n"
    );
}

// The settings as the script gave them, not the side count they come to: a
// default cylinder is $fn = 0, which FreeCAD makes truly round, where 10
// sides would make it a decagonal prism.
#[test]
fn ExportCsg__KeepsTheScriptsOwnFragmentSettings() {
    assert_eq!(
        csg("cylinder(h=5, r=3);"),
        "cylinder($fn = 0, $fa = 12, $fs = 2, h = 5, r1 = 3, r2 = 3, center = false);\n"
    );
    assert_eq!(
        csg("cylinder(h=5, r1=3, r2=1, $fn=6, center=true);"),
        "cylinder($fn = 6, $fa = 12, $fs = 2, h = 5, r1 = 3, r2 = 1, center = true);\n"
    );
    assert_eq!(csg("$fa=5; $fs=0.5; circle(3);"), "circle($fn = 0, $fa = 5, $fs = 0.5, r = 3);\n");
}

// $fe is ours, so it is written as the side count it came to.
#[test]
fn ExportCsg__WritesTheSideCountForFe() {
    assert_eq!(&csg("circle(10, $fe=0.1);")[..13], "circle($fn = ");
    round_trip("circle(10, $fe=0.1);");
    round_trip("rotate_extrude($fe=0.05) translate([10,0]) square(2);");
}

// A key change here would cost a cache hit between two spellings of the
// same shape; the settings are for the writer alone.
#[test]
fn ExportCsg__FragmentSettingsStayOutOfTheCacheKey() {
    let a = eval_src("cylinder(h=5, r=3);");
    let b = eval_src("cylinder(h=5, r=3, $fn=10);");
    assert_eq!(cache_key(&a.tree[0]).unwrap().text, cache_key(&b.tree[0]).unwrap().text);
}

#[test]
fn ExportCsg__WritesTransformsAsMatrices() {
    assert_eq!(
        csg("translate([1,2,3]) cube(1);"),
        "multmatrix([[1, 0, 0, 1], [0, 1, 0, 2], [0, 0, 1, 3], [0, 0, 0, 1]]) {\n\
         \tcube(size = [1, 1, 1], center = false);\n\
         }\n"
    );
    assert_eq!(
        csg("color(\"red\", 0.5) cube(1);"),
        "color([1, 0, 0, 0.5]) {\n\tcube(size = [1, 1, 1], center = false);\n\
         }\n"
    );
}

#[test]
fn ExportCsg__NumbersRoundTripExactly() {
    assert_eq!(csg("cube([1/3, 1e-7, 1e21]);"), "cube(size = [0.3333333333333333, 1e-07, 1e21], center = false);\n");
}

// Each statement of a boolean is one operand however many nodes it built.
#[test]
fn ExportCsg__KeepsBooleanOperandsTogether() {
    assert_eq!(
        csg("module two() { cube(2); cube(3); } difference() { two(); cube(1); }"),
        "difference() {\n\tunion() {\n\t\tcube(size = [2, 2, 2], center = false);\n\
         \t\tcube(size = [3, 3, 3], center = false);\n\
         \t}\n\tcube(size = [1, 1, 1], center = false);\n\
         }\n"
    );
}

// FreeCAD stops at an empty group, so a part that draws nothing is left out,
// and takes with it whatever it empties: an intersection, or a difference it
// is the first operand of. An untaken `if` is no operand at all.
#[test]
fn ExportCsg__WritesNothingForWhatDrawsNothing() {
    let cube = "cube(size = [1, 1, 1], center = false);\n";
    for nothing in [
        "sphere(-1);",
        "cylinder(h=0, r=1);",
        "cube([0,1,1]);",
        "scale([1/0,1,1]) cube(1);",
        "union() {}",
        "translate([1,0,0]) color(\"red\") union() { union() {} }",
        "module none() {} intersection() { cube(2); none(); }",
        "module none() {} difference() { none(); cube(2); }",
        "linear_extrude(0) square(1);",
        "%cube(9);",
        "render() hull() {}",
        "text(\"\");",
        "polyhedron([[0,0,0]], []);",
    ] {
        assert_eq!(csg(&format!("cube(1); {nothing}")), cube);
    }
    // what is left of a boolean may be one shape, which needs no boolean
    assert_eq!(csg("module none() {} difference() { cube(1); none(); }"), cube);
}

// BOSL2 wraps every part in a dozen of these.
#[test]
fn ExportCsg__LeavesOutWrappersThatDoNothing() {
    assert_eq!(
        csg("union() render() translate([0,0,0]) multmatrix() union() { cube(1); }"),
        "cube(size = [1, 1, 1], center = false);\n"
    );
}

// FreeCAD (26.3) stops at an intersection() of any other number of operands.
#[test]
fn ExportCsg__WritesIntersectionsTwoAtATime() {
    let three = csg("intersection() { cube(3); cube(2); cube(1); }");
    assert_eq!(
        three,
        "intersection() {\n\tintersection() {\n\t\tcube(size = [3, 3, 3], center = false);\n\
         \t\tcube(size = [2, 2, 2], center = false);\n\
         \t}\n\tcube(size = [1, 1, 1], center = false);\n\
         }\n"
    );
    assert_eq!(csg("intersection() { cube(1); if (false) cube(2); }"), "cube(size = [1, 1, 1], center = false);\n");
    round_trip("intersection_for(a = [0:25:175]) rotate(a) cube([20, 6, 3], center = true);");
}

// FreeCAD reads one path of a polygon() and mislays the rest, so each
// outline is its own polygon with its holes cut out of it.
#[test]
fn ExportCsg__WritesOnePathPerPolygon() {
    let ring = csg("polygon([[0,0],[9,0],[0,9],[1,1],[3,1],[1,3]], [[0,1,2],[3,4,5]]);");
    assert!(ring.starts_with("difference() {\n\tpolygon(points = [["));
    assert!(!ring.contains("]], paths = [["));
    // a ring in a ring: the inner one is not lost to the outer one's hole
    round_trip("difference() { offset(r=0.1) circle(9); circle(7); } difference() { circle(5); circle(3); }");
    round_trip("fill() { square(3); } fill() translate([9,0]) square(2);");
    round_trip(
        "polygon([[0,0],[9,0],[9,9],[0,9],[1,1],[8,1],[8,8],[1,8],[3,3],[5,3],[5,5],[3,5]], \
         [[0,1,2,3],[4,5,6,7],[8,9,10,11]]);",
    );
    round_trip("text(\"8oO\");");
}

// `%` is scenery and never exported; `#` is ordinary geometry.
#[test]
fn ExportCsg__DropsBackgroundAndKeepsHighlight() {
    assert_eq!(csg("%cube(9); #cube(1);"), "cube(size = [1, 1, 1], center = false);\n");
    round_trip("difference() { %cube(9); cube(4); #cube(2); }");
    round_trip("module m() { %cube(9); } cube(5); translate([9,0,0]) intersection() { cube(4); m(); }");
    round_trip("union() { %translate([20,0,0]) cube(9); cube(4); }");
}

#[test]
fn ExportCsg__BuiltinsRoundTrip() {
    for code in [
        "cube([1,2,3], center=true);",
        "sphere(5);",
        "sphere(5, $fn=20);",
        "sphere(5, style=\"icosa\");",
        "cylinder(h=5, r1=3, r2=0);",
        "cylinder(h=5, r=3, center=true, $fn=7);",
        "polyhedron([[0,0,0],[9,0,0],[9,9,0],[0,9,0],[4,4,7]], [[0,1,4],[1,2,4],[2,3,4],[3,0,4],[3,2,1,0]]);",
        // inside out: drawn, and written, the right way round
        "polyhedron([[0,0,0],[9,0,0],[9,9,0],[0,9,0],[4,4,7]], [[4,1,0],[4,2,1],[4,3,2],[4,0,3],[0,1,2,3]]);",
        "circle(4);",
        "square([2,3], center=true);",
        "polygon([[0,0],[4,0],[0,4],[1,1],[2,1],[1,2]], [[0,1,2],[3,4,5]]);",
        "rotate([10,20,30]) scale([1,2,3]) mirror([1,1,0]) cube(2);",
        "multmatrix([[1,0.5,0,1],[0,1,0,2]]) cube(2);",
        "resize([10,0,0], auto=true) cube([1,2,3]);",
        "resize([4,6]) circle(1);",
        "union() { cube(2); translate([1,1,1]) cube(2); }",
        "intersection_for(i=[0:2]) translate([i,0,0]) cube(4);",
        "for (i=[0:2]) translate([i*3,0,0]) cube(2);",
        "hull() { cube(2); translate([9,0,0]) sphere(2); }",
        "minkowski() { cube(4); sphere(1); }",
        "minkowski() { square(4); circle(1); }",
        "linear_extrude(5) circle(3);",
        "linear_extrude(5, center=true, twist=40, scale=[2,1], slices=8) square(3);",
        "linear_extrude(5, twist=90) square(3);",
        "linear_extrude(5, scale=[2,1], segments=7) square(3);",
        "linear_extrude(v=[1,2,5]) square(3);",
        "linear_extrude(4, v=[1,0,1], center=true) square(3);",
        "rotate_extrude() translate([5,0]) circle(1);",
        "rotate_extrude(angle=100, start=30) translate([5,0]) circle(1);",
        "rotate_extrude(angle=-60) translate([5,0]) square(2);",
        "projection() sphere(3);",
        "projection(cut=true) rotate([30,0,0]) cube(4, center=true);",
        "offset(r=1) square(4);",
        "offset(delta=1) square(4);",
        "offset(delta=1, chamfer=true) square(4);",
        "offset(r=-1) square(4);",
        "render() cube(2);",
        "export_as(\"part\") cube(2);",
        "profile_time(\"t\") cube(2);",
    ] {
        round_trip(code);
    }
}

// What another program could not rebuild is written as finished geometry.
#[test]
fn ExportCsg__ExtensionsAreWrittenAsFinishedGeometry() {
    for code in [
        "alpha_wrap(2, 0.2) cube(5);",
        "offset(r=1, $fn=12) cube(5);",
        "offset(delta=-1) cube(5);",
        "roof() square(5);",
        "fill() difference() { circle(5); circle(3); }",
        "text(\"Bo\");",
        "linear_extrude(2) text(\"Bo\");",
        "simplify(0.1) sphere(4);",
        "minkowski_difference() { cube(9); sphere(1); }",
        "mesh_repair() cube(3);",
        "difference() { offset(r=1, $fn=8) cube(5); translate([2,2,2]) cube(9); }",
        "translate([0,0,3]) alpha_wrap(2, 0.2) { cube(5); translate([4,0,0]) cube(5); }",
        "linear_extrude(3) offset(r=1) text(\"x\");",
    ] {
        round_trip(code);
    }
    let e = eval_src("alpha_wrap(2, 0.2) cube(5); alpha_wrap(3, 0.2) cube(5); offset(r=1) cube(5);");
    let (text, warnings) = csg_of(&e.tree, &e.bodies);
    assert!(!text.contains("alpha_wrap"));
    assert!(text.contains("polyhedron(points = "));
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0], "written as finished shapes, not editable steps: alpha_wrap(), offset() in 3D.");
    let e = eval_src("offset(r=1) square(5); cube(3);");
    let (_, warnings) = csg_of(&e.tree, &e.bodies);
    assert!(warnings.is_empty());
}

// A cache hit skips a subtree, so the finished shapes inside it have to
// come from the cache too.
#[test]
fn ExportCsg__FinishedShapesSurviveACacheHit() {
    let cache = Arc::new(ManifoldCache::default());
    let code = "difference() { union() { alpha_wrap(2, 0.2) cube(5); text(\"a\"); } translate([1,1,1]) \
         offset(r=1, $fn=8) cube(1); }";
    let first = eval_src_with_cache(code, &cache);
    let a = csg_text(&first);
    let second = eval_src_with_cache(code, &cache);
    assert_eq!(second.ev.generated_node_count, 0);
    assert!(a.contains("polyhedron"));
    assert_eq!(csg_text(&second), a);
}

#[test]
fn ExportCsg__AnOpenSurfaceIsWrittenAsItIs() {
    let e = eval_src("polyhedron([[0,0,0],[1,0,0],[0,1,0]], [[0,1,2]]);");
    assert_eq!(
        csg_text(&e),
        "polyhedron(points = [[0, 0, 0], [1, 0, 0], [0, 1, 0]], faces = [[0, 1, 2]], convexity = 1);\n"
    );
}

// What a host keeps between render and export: smaller, and the same file.
#[test]
fn ExportCsg__ATrimmedTreeWritesTheSameFile() {
    let mut e = eval_src(
        "translate([1,0,0]) { alpha_wrap(2, 0.2) cube(5); resize([9,9,9]) sphere(2); } color(\"red\") \
         text(\"a\");",
    );
    let before = csg_text(&e);
    trim_csg_tree(&mut e.tree);
    assert_eq!(csg_text(&e), before);
    assert!(e.tree[0].children[0].children.is_empty());
    assert!(e.tree[0].bodies.borrow().is_empty());
}

#[test]
fn ExportCsg__ADeepTreeDoesNotRecurse() {
    let code = "module r(n) { if (n > 0) translate([0,0,0.001]) r(n-1); else cube(1); } r(3000);";
    assert!(csg(code).contains("cube("));
}

#[test]
fn ExportCsg__NeedsTheTree() {
    let e = eval_src("cube(1);");
    assert!(export_model(&temp_path("x.csg"), &e.bodies, &ExportOptions::default()).is_err());
    let empty = eval_src("");
    let opts = ExportOptions { csg_tree: Some(&empty.tree), ..Default::default() };
    assert!(export_model(&temp_path("x.csg"), &empty.bodies, &opts).is_err());
}
