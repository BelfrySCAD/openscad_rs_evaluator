use crate::common::*;
use openscad_rs_evaluator::export::{split_bodies_for_export, ExportObject};
use std::collections::HashMap;

// Mirrors the reference's TestMultiColorCSGMerge: a real boolean CSG merge
// (generateCsg) used to collapse every child's color into just the first
// child's -- e.g. union()-ing an opaque cube with a translucent sphere
// dropped the sphere's color and alpha entirely, rendering the whole
// result fully opaque. attachTriColors() (booleans.cpp) recovers this via
// Manifold's own per-triangle runOriginalID/runIndex provenance (already
// used for idToNode/WYSIWYG ray-cast picking) plus the parallel
// Evaluator::idToColor map populated by tagGenerated().

type Rgba = [f32; 4];
const RED: Rgba = [1.0, 0.0, 0.0, 1.0];
const BLUE: Rgba = [0.0, 0.0, 1.0, 1.0];

fn within(a: &Rgba, b: &Rgba, eps: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= eps)
}
fn approx_equal(a: &Rgba, b: &Rgba) -> bool {
    within(a, b, 1e-4)
}
fn distinct_colors(tri_colors: &[Rgba]) -> Vec<Rgba> {
    let mut out: Vec<Rgba> = vec![];
    for c in tri_colors {
        if !out.iter().any(|o| within(o, c, 1e-6)) {
            out.push(*c);
        }
    }
    out
}
fn tri_colors(b: &ColoredBody) -> &[Rgba] {
    b.tri_colors.as_ref().expect("triangle colours")
}
fn has(colors: &[Rgba], c: Rgba) -> bool {
    colors.iter().any(|x| approx_equal(x, &c))
}
fn export(e: &Evaluated, split_components: bool) -> Vec<ExportObject> {
    split_bodies_for_export(&e.bodies, split_components, true).unwrap().0
}

#[test]
fn MultiColorCsgMerge__UnionOfMixedColorsSetsTriColors() {
    let e = eval_src("union() {  color(\"lightgreen\") cube(10);  color([0,1,1,0.5]) translate([5,5,10]) sphere(d=10, $fn=16);}");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let distinct = distinct_colors(tri_colors(&e.bodies[0]));
    assert_eq!(distinct.len(), 2);
    assert!(has(&distinct, [0.0, 1.0, 1.0, 0.5]));
    assert!(distinct.iter().any(|c| c[3] == 1.0 && !approx_equal(c, &[0.0, 1.0, 1.0, 0.5])));
}

#[test]
fn MultiColorCsgMerge__DifferenceCutFaceGetsTheCutGreen() {
    // The cylinder tool has no explicit color() -- its newly-exposed cut
    // face (a fresh runOriginalID contributed by the subtraction tool)
    // takes the cut green, which is what OpenSCAD 2026.02.01 paints there
    // in preview and keeps in a colour-preserving render (3MF export
    // measured: #9DCB51). It used to take the default geometry colour,
    // so a cut through an uncoloured part could not be seen as a cut.
    let e = eval_src("difference() {  union() {    color(\"lightgreen\") cube(10);    color([0,1,1,0.5]) translate([5,5,10]) sphere(d=10, $fn=16);  }  translate([5,5,-0.01]) cylinder(h=10.02, d=8, $fn=16);}");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let distinct = distinct_colors(tri_colors(&e.bodies[0]));
    assert_eq!(distinct.len(), 3);
    assert!(has(&distinct, [0.0, 1.0, 1.0, 0.5]));
    assert!(has(&distinct, THEME_CUT_COLOR));
}

#[test]
fn MultiColorCsgMerge__UncolouredMinuendCutByUncolouredToolStillShowsTheCut() {
    // Nothing is coloured, so the operands' own colours agree -- the merge
    // must look anyway, or the cut vanishes into the default colour.
    let e = eval_src("difference() { cube(10); translate([5,5,-1]) cylinder(h=12, d=6, $fn=16); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let distinct = distinct_colors(tri_colors(&e.bodies[0]));
    assert_eq!(distinct.len(), 2);
    // Both are the theme stand-ins, not baked colours, so a renderer can
    // draw them in its live theme rather than always yellow and green.
    assert!(has(&distinct, THEME_CUT_COLOR));
    assert!(has(&distinct, THEME_BODY_COLOR));
}

#[test]
fn MultiColorCsgMerge__ExportWritesRealColoursForTheThemeStandIns() {
    // A file has no theme: the stand-ins are written as the colours they
    // replaced, so exports are unchanged.
    let e = eval_src("difference() { cube(10); translate([5,5,-1]) cylinder(h=12, d=6, $fn=16); }");
    let objs = export(&e, false);
    assert_eq!(objs.len(), 1);
    let distinct = distinct_colors(&objs[0].tri_colors);
    assert_eq!(distinct.len(), 2);
    assert!(has(&distinct, CUT_FACE_COLOR));
    assert!(has(&distinct, DEFAULT_GEOMETRY_COLOR));
}

#[test]
fn MultiColorCsgMerge__ColouredToolStillPaintsItsCut() {
    let e = eval_src("difference() { color(\"orange\") cube(10); color(\"cyan\") translate([5,5,-1]) cylinder(h=12, d=6, $fn=16); }");
    let distinct = distinct_colors(tri_colors(&e.bodies[0]));
    assert_eq!(distinct.len(), 2);
    assert!(has(&distinct, [0.0, 1.0, 1.0, 1.0]));
}

fn eval_keeping_minuend_with(code: &str, options: EvalOptions) -> Evaluated {
    let mut e = prepare(code, options);
    e.ev.keep_minuend_color = true;
    e.tree = e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    e.bodies = e.ev.generate_tree(&e.tree).unwrap();
    e
}
fn eval_keeping_minuend(code: &str) -> Evaluated {
    eval_keeping_minuend_with(code, EvalOptions::default())
}
fn with_cache(cache: &Arc<ManifoldCache>) -> EvalOptions {
    EvalOptions { cache: Some(cache.clone()), ..Default::default() }
}
/// Every triangle left of x = 0 is red, every other one blue.
fn assert_red_left_blue_right(b: &ColoredBody) {
    let mesh = b.solid().get_mesh_gl(-1);
    let colors = tri_colors(b);
    assert_eq!(colors.len(), mesh.tri_verts.len() / 3);
    for (color, tri) in colors.iter().zip(mesh.tri_verts.chunks_exact(3)) {
        let cx = tri.iter().map(|v| mesh.vert_properties[(v * mesh.num_prop) as usize]).sum::<f32>() / 3.0;
        assert!(approx_equal(color, if cx < 0.0 { &RED } else { &BLUE }));
    }
}

#[test]
fn KeepMinuendColor__SingleColouredMinuendStaysOneColour() {
    // BelfrySCAD #412's enhancement: the pencil sharpened by a cone should
    // still be pencil-coloured at the point.
    let e = eval_keeping_minuend(
        "difference() { color(\"orange\") cube(20, center=true); cylinder(30, r=8, center=true, $fn=24); }");
    assert_eq!(e.bodies.len(), 1);
    // Every run resolves to orange, so no per-triangle array is needed.
    assert!(!e.bodies[0].tri_colors.is_some());
    assert!(e.bodies[0].color.is_some());
    assert!(approx_equal(&e.bodies[0].color.unwrap(), &[1.0, 0.647058845, 0.0, 1.0]));
    // And the geometry is the same difference.
    let plain = eval_src("difference() { color(\"orange\") cube(20, center=true); cylinder(30, r=8, center=true, $fn=24); }");
    assert_near!(e.bodies[0].solid().volume(), plain.bodies[0].solid().volume(), 1e-3);
}

#[test]
fn KeepMinuendColor__EachMinuendPartKeepsItsOwnColourOnItsCutFaces() {
    // A red block at x<0 and a blue one at x>0, a coloured tool through
    // both: the cut faces on the red side are red, on the blue side blue,
    // and the tool's cyan appears nowhere.
    let e = eval_keeping_minuend(
        "difference() {  union() { color(\"red\") translate([-10,-5,-5]) cube(10); color(\"blue\") translate([0,-5,-5]) cube(10); }  color(\"cyan\") rotate([0,90,0]) cylinder(h=30, r=2, center=true, $fn=16);}");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].tri_colors.is_some());
    let distinct = distinct_colors(tri_colors(&e.bodies[0]));
    assert_eq!(distinct.len(), 2);
    assert_red_left_blue_right(&e.bodies[0]);
}

#[test]
fn KeepMinuendColor__PartsFollowTransformsAndColorOverTheUnion() {
    // translate() over the union moves the remembered parts with it, so
    // the per-part cut still lands on the right side; color() over the
    // union recolours every part, so the cut is that colour and nothing
    // else.
    let moved = eval_keeping_minuend(
        "difference() {  translate([0,0,20]) union() { color(\"red\") translate([-10,-5,-5]) cube(10); color(\"blue\") translate([0,-5,-5]) cube(10); }  translate([0,0,20]) color(\"cyan\") rotate([0,90,0]) cylinder(h=30, r=2, center=true, $fn=16);}");
    assert!(moved.bodies[0].tri_colors.is_some());
    assert_eq!(distinct_colors(tri_colors(&moved.bodies[0])).len(), 2);
    assert_red_left_blue_right(&moved.bodies[0]);

    let recoloured = eval_keeping_minuend(
        "difference() {  color(\"green\") union() { color(\"red\") translate([-10,-5,-5]) cube(10); color(\"blue\") translate([0,-5,-5]) cube(10); }  color(\"cyan\") rotate([0,90,0]) cylinder(h=30, r=2, center=true, $fn=16);}");
    assert!(!recoloured.bodies[0].tri_colors.is_some());
    assert!(recoloured.bodies[0].color.is_some());
    assert!(approx_equal(&recoloured.bodies[0].color.unwrap(), &[0.0, 128.0 / 255.0, 0.0, 1.0]));
}

#[test]
fn KeepMinuendColor__CachedUnionMinuendStillCutsPerPart() {
    // Edit only the tool: the union is a cache hit, restamped to fresh
    // IDs, and its remembered parts must be restamped with it.
    let cache = Arc::new(ManifoldCache::default());
    let run = |tool: &str| {
        let union = "union() { color(\"red\") translate([-10,-5,-5]) cube(10); color(\"blue\") translate([0,-5,-5]) cube(10); }";
        eval_keeping_minuend_with(&format!("difference() {{  {union}  {tool} }}"), with_cache(&cache))
    };
    run("rotate([0,90,0]) cylinder(h=30, r=2, center=true, $fn=16);");
    let second = run("rotate([0,90,0]) cylinder(h=30, r=3, center=true, $fn=16);");
    assert!(second.bodies[0].tri_colors.is_some());
    let distinct = distinct_colors(tri_colors(&second.bodies[0]));
    assert_eq!(distinct.len(), 2);
    assert!(has(&distinct, [1.0, 0.0, 0.0, 1.0]));
    assert!(has(&distinct, [0.0, 0.0, 1.0, 1.0]));
}

#[test]
fn KeepMinuendColor__CachedResultsAreKeyedApartPerMode() {
    let cache = Arc::new(ManifoldCache::default());
    let src = "difference() { color(\"orange\") cube(10); translate([5,5,-1]) cylinder(h=12, d=6, $fn=16); }";
    let off = eval_src_with_cache(src, &cache);
    assert!(off.bodies[0].tri_colors.is_some());   // orange + cut green
    let on = eval_keeping_minuend_with(src, with_cache(&cache));
    assert!(!on.bodies[0].tri_colors.is_some());   // all orange, not the cached green-cut body
}

#[test]
fn MultiColorCsgMerge__UnionOfSameExplicitColorLeavesTriColorsUnset() {
    // Cheap-path guarantee: if every contributing color resolves to the
    // same value, triColors must stay unset (same single-buffer,
    // live-theme-following upload path as before this feature existed).
    let e = eval_src("union() {  color(\"red\") cube(10);  color(\"red\") translate([5,5,10]) sphere(d=10, $fn=16);}");
    assert_eq!(e.bodies.len(), 1);
    assert!(!e.bodies[0].tri_colors.is_some());
}

#[test]
fn MultiColorCsgMerge__UnionWithNoExplicitColorLeavesTriColorsUnset() {
    let e = eval_src("union() { cube(10); translate([5,5,10]) sphere(d=10, $fn=16); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(!e.bodies[0].tri_colors.is_some());
}

#[test]
fn MultiColorCsgMerge__IdToColorPopulatedPerPrimitive() {
    let e = eval_src("color(\"red\") cube(1); color([0,0,1,0.4]) translate([3,0,0]) sphere(1, $fn=16);");
    assert!(e.ev.id_to_color.values().any(|c| c.is_some_and(|c| c[3] == 0.4)));
}

#[test]
fn MultiColorCsgMerge__SingleChildUnionNoMergeLeavesTriColorsUnset() {
    // No real boolean merge (union of ONE child) -- generateCsg never even
    // reaches the multi-operand branch, so triColors must stay unset
    // regardless of color.
    let e = eval_src("union() { color([1,0,0,0.5]) cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    assert!(!e.bodies[0].tri_colors.is_some());
}

#[test]
fn MultiColorExport__SameColourBodiesAreNotCutByEachOther() {
    // A later body used to cut every earlier one, same colour too, before
    // the pieces of one colour were added back together. Cut-and-re-add
    // left the cone's pieces touching the cylinder along a line: edges
    // with four faces, which a slicer reports as open contours. The blue
    // cube only makes the colours differ, so the per-body path runs.
    let e = eval_src(
        "color(\"red\") cylinder(d = 20, h = 10, $fn = 72);color(\"red\") translate([9, 0, -2]) cylinder(d1 = 5, d2 = 0.2, h = 14, $fn = 72);color(\"blue\") translate([40, 0, 0]) cube(5);");
    let objs = export(&e, false);
    assert_eq!(objs.len(), 2);
    for o in &objs {
        // Count by position, as a file reader sees it: every edge needs exactly two faces.
        // + 0.0 makes 0 of -0.
        let at = |i: u32| [0, 1, 2].map(|k| (o.verts[3 * i as usize + k] + 0.0).to_bits());
        let mut uses = HashMap::new();
        for t in o.tris.chunks_exact(3) {
            for k in 0..3 {
                let (a, b) = (at(t[k]), at(t[(k + 1) % 3]));
                *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(uses.values().all(|n| *n == 2));
    }
}

// A grey plate with a green strip set into it and standing proud (flush,
// the union would merge the strip's top into the plate's): one body
// carrying per-triangle colour, as a user's inlaid panels were.
const INLAID: &str = "module plate() union() { cube([10, 10, 2]); color(\"green\") translate([2, 2, 1]) cube([2, 6, 2]); }\n";

fn green_tris(o: &ExportObject) -> usize {
    o.tri_colors.iter().filter(|c| within(c, &[0.0, 128.0 / 255.0, 0.0, 1.0], 1e-2)).count()
}

#[test]
fn MultiColorExport__ATwoToneBodyCutByALaterOneKeepsItsColours() {
    // The cut retriangulates the plate, and colours used to be carried only
    // when its triangles came out unchanged -- so it went all one colour.
    let alone = eval_src(&(INLAID.to_string() + "plate();"));
    assert!(green_tris(&export(&alone, false)[0]) > 0);
    let e = eval_src(&(INLAID.to_string() + "plate(); color(\"red\") translate([8, 0, 0]) cube([4, 10, 2]);"));
    let objs = export(&e, false);
    assert_eq!(objs.len(), 2);
    assert!(green_tris(&objs[0]) > 0);
    assert!(green_tris(&objs[0]) < objs[0].tris.len() / 3);   // grey too, not all green
}

#[test]
fn MultiColorExport__SplittingIntoPiecesKeepsEachPiecesColours() {
    let e = eval_src(&(INLAID.to_string() + "union() { plate(); translate([20, 0, 0]) plate(); }"));
    let objs = export(&e, true);
    assert_eq!(objs.len(), 2);
    assert!(objs.iter().all(|o| green_tris(o) > 0));
}

#[test]
fn MultiColorExport__ACopyCutByItsNearTwinLeavesNoSliver() {
    // BOSL2's zrot(360) is not quite the identity (sin 360 = -2.4e-16). Two
    // overlapping plates and that copy of them: each earlier plate, cut by
    // its twin and the other plate, left a few zero-volume triangles as an
    // object of their own.
    let e = eval_src(&(INLAID.to_string() + "module pair() { plate(); translate([0, 1, 0]) rotate([90, 0, 0]) plate(); }\npair(); multmatrix([[1, 2.4492935982947064e-16, 0, 0], [-2.4492935982947064e-16, 1, 0, 0], [0, 0, 1, 0]]) pair();"));
    let objs = export(&e, false);
    assert_eq!(objs.len(), 2);
    assert!(objs.iter().all(|o| o.tris.len() > 12));
}
