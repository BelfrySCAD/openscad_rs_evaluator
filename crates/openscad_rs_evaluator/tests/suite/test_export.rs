//! The files that an export writes.

use crate::common::*;
use openscad_rs_evaluator::export::*;
use openscad_rs_evaluator::import_mesh::load_three_mf;
use openscad_rs_evaluator::import_scene::{load_amf, load_vrml, load_x3d};
use openscad_rs_evaluator::zip_stored::read_stored_zip_entry;

pub fn bodies_of(code: &str) -> Vec<ColoredBody> {
    eval_src(code).bodies
}
fn split(bodies: &[ColoredBody], components: bool, colors: bool) -> Vec<ExportObject> {
    split_bodies_for_export(bodies, components, colors).unwrap().0
}

// Minimal binary-STL reader: returns (triangleCount, allVertexXCoords).
struct StlSummary {
    triangle_count: u32,
    min_x: f32,
    max_x: f32,
}

fn read_stl(path: &str) -> StlSummary {
    let bytes = std::fs::read(path).unwrap();
    let word = |at: usize| bytes[at..at + 4].try_into().unwrap();
    let triangle_count = u32::from_le_bytes(word(80));
    // 50 bytes a triangle: the normal and three corners, then two bytes more.
    let x = (0..triangle_count as usize)
        .flat_map(|t| [12, 24, 36].map(|v| 84 + 50 * t + v))
        .map(|at| f32::from_le_bytes(word(at)));
    StlSummary { triangle_count, min_x: x.clone().fold(1e30, f32::min), max_x: x.fold(-1e30, f32::max) }
}

pub fn stl_volume(path: &str) -> f64 {
    let bytes = std::fs::read(path).unwrap();
    let number = |at: usize| f64::from(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
    let six = |t: usize| {
        let [a, b, c] = [0, 1, 2].map(|p| [0, 1, 2].map(|k| number(84 + 50 * t + 12 + 12 * p + 4 * k)));
        let minor = |i: usize, j: usize| b[i] * c[j] - b[j] * c[i];
        a[0] * minor(1, 2) - a[1] * minor(0, 2) + a[2] * minor(0, 1)
    };
    (0..(bytes.len() - 84) / 50).map(six).sum::<f64>() / 6.0
}

#[test]
fn ExportStl__WritesCorrectTriangleCountAndHeader() {
    let bodies = bodies_of("cube(2);");
    let path = temp_path("cube.stl");
    write_stl(&path, &bodies).unwrap();

    let s = read_stl(&path);
    assert_eq!(s.triangle_count, 12);
    assert_float_eq!(s.min_x, 0.0);
    assert_float_eq!(s.max_x, 2.0);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportStl__TranslatedCubeBoundsMatch() {
    let bodies = bodies_of("translate([1,0,0]) cube(2);");
    let path = temp_path("translate.stl");
    write_stl(&path, &bodies).unwrap();

    let s = read_stl(&path);
    assert_float_eq!(s.min_x, 1.0);
    assert_float_eq!(s.max_x, 3.0);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportStl__NoGeometryThrows() {
    assert!(write_stl(&temp_path("empty.stl"), &[]).is_err());
}

#[test]
fn ExportStl__SolidsWithoutVolumeAreNoGeometry() {
    // Their union is empty: STL and OFF wrote a file with nothing in it.
    let flat =
        bodies_of("scale([1,1,1e-300]) sphere(1,$fn=8); translate([.5,0,0]) scale([1,1,1e-300]) sphere(1,$fn=8);");
    let speck = bodies_of("cube(1e-9);");
    for name in ["flat.stl", "flat.off", "flat.3mf"] {
        let path = temp_path(name);
        for bodies in [&flat, &speck] {
            assert_eq!(export_model(&path, bodies, &Default::default()).unwrap_err(), "No geometry to export", "{name}");
        }
        assert!(!std::path::Path::new(&path).exists(), "{name}");
    }
    assert!(write_stl(&temp_path("flat.stl"), &flat).is_err());
}

#[test]
fn ExportStl__CoordinatesPastSinglePrecisionAreRefused() {
    // The file would hold infinities. The union of touching parts whose size has no square never ended.
    let result = |name: &str, code: &str| export_model(&temp_path(name), &bodies_of(code), &Default::default());
    for code in [
        "cube(1e39);",
        "cube(1e155); translate([1e155,0,0]) cube(1e155);",
        "cube(1e300); translate([1e300,0,0]) cube(1e300);",
    ] {
        for name in ["big.stl", "big.off", "big.3mf"] {
            let said = result(name, code).unwrap_err();
            assert_eq!(said, "The model is too large to export: a coordinate is past 3.4e38", "{code} {name}");
        }
    }
    assert!(result("big.stl", "cube(3e38);").is_ok());
}

// -- toRenderableBodies (Phase 6) ------------------------------------------

#[test]
fn ToRenderableBodies__ThinExtrudesABareTopLevel2dShapeSoItCanExportAsStl() {
    // A bare `circle();` (no `body`, only `section`) would make writeStl
    // throw "No geometry to export" -- toRenderableBodies() converts it
    // into a 1-unit-tall Manifold first, mirroring the reference
    // CLI's own to_renderable_bodies() call right before export. Without
    // this step, no top-level 2D-only script could ever export a mesh.
    let bodies = bodies_of("circle(2, $fn=32);");
    assert_eq!(bodies.len(), 1);
    assert!(!bodies[0].body.is_some());
    assert!(bodies[0].section.is_some());

    let renderable = to_renderable_bodies(&bodies, 1.0);
    assert_eq!(renderable.len(), 1);
    assert!(renderable[0].body.is_some());
    assert!(renderable[0].flat_preview);
    let bbox = renderable[0].body.as_ref().unwrap().bounding_box();
    // 1 unit, matching what the reference extrudes a 2D preview to --
    // measured against OpenSCAD at three camera tilts.
    assert_near!(bbox.max.z - bbox.min.z, 1.0, 1e-9);

    let path = temp_path("flat_preview.stl");
    write_stl(&path, &renderable).unwrap();
    let s = read_stl(&path);
    assert!(s.triangle_count > 0);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ToRenderableBodies__A3dBodyPassesThroughUnchanged() {
    let bodies = bodies_of("cube(2);");
    let renderable = to_renderable_bodies(&bodies, 1.0);
    assert_eq!(renderable.len(), 1);
    assert!(renderable[0].body.is_some());
    assert!(!renderable[0].flat_preview);
    assert_near!(renderable[0].body.as_ref().unwrap().volume(), 8.0, 1e-9);
}

// -- AMF -------------------------------------------------------------------

pub fn read_text(path: &str) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into()
}

pub fn count_of(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

#[test]
fn ExportAmf__IsAnOfferedFormat() {
    assert!(EXPORT_EXTENSIONS.contains(&".amf"));
}

#[test]
fn ExportAmf__WritesOneObjectAndOneMaterialPerColour() {
    // Two separated cubes, different colours: two objects, two materials.
    let bodies = bodies_of("color(\"red\") cube(2); translate([10,0,0]) color(\"blue\") cube(2);");
    let path = temp_path("two.amf");
    export_model(&path, &bodies, &ExportOptions::default()).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 2);
    assert_eq!(count_of(&xml, "<material id="), 2);
    // 12 triangles per cube, and every one lands in some volume.
    assert_eq!(count_of(&xml, "<triangle>"), 24);
    assert!(xml.contains("<amf unit=\"millimeter\""));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportAmf__TwoObjectsSharingAColourShareOneMaterial() {
    // splitComponents, because two objects is the premise: same-coloured
    // disjoint pieces are ONE object by default (see the DisjointPieces
    // tests below). What is under test here is that the two of them share a
    // single material entry rather than each declaring their own.
    let bodies = bodies_of("color(\"red\") cube(2); translate([10,0,0]) color(\"red\") cube(2);");
    let path = temp_path("shared.amf");
    let opts = ExportOptions { split_components: true, ..Default::default() };
    export_model(&path, &bodies, &opts).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 2);
    assert_eq!(count_of(&xml, "<material id="), 1);
    std::fs::remove_file(&path).unwrap();
}

// Issue #319: a model in several disconnected pieces was written as one
// object PER PIECE, so a slicer listed them individually -- hundreds of
// entries for a multiboard tile, and Prusa Slicer objecting. OpenSCAD writes
// one object, and so does this by default now; the split is still available
// for callers that want the pieces apart.
#[test]
fn ExportSplit__DisjointPiecesAreOneObjectByDefault() {
    let bodies = bodies_of("cube(10); translate([20,0,0]) cube(10); translate([40,0,0]) cube(10);");
    let path = temp_path("joined.amf");
    export_model(&path, &bodies, &ExportOptions::default()).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 1);
    assert_eq!(count_of(&xml, "<volume"), 1);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportSplit__DisjointPiecesSplitWhenAsked() {
    let bodies = bodies_of("cube(10); translate([20,0,0]) cube(10); translate([40,0,0]) cube(10);");
    let path = temp_path("split.amf");
    let opts = ExportOptions { split_components: true, ..Default::default() };
    export_model(&path, &bodies, &opts).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 3);
    std::fs::remove_file(&path).unwrap();
}

// Rule 2 is not what became optional: differently-coloured solids must stay
// separate objects either way, or a multi-material export loses its colours.
#[test]
fn ExportSplit__ColoursStayApartWithTheSplitOff() {
    let bodies = bodies_of("color(\"red\") cube(10); translate([20,0,0]) color(\"blue\") cube(10);");
    let path = temp_path("colours.amf");
    export_model(&path, &bodies, &ExportOptions::default()).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 2);
    assert_eq!(count_of(&xml, "<material id="), 2);
    std::fs::remove_file(&path).unwrap();
}

// A cube cut in two along a slanted plane and the halves tilted: each half
// is moved by its own rotation, so their shared face is coplanar only to
// rounding and a plain union keeps it twice -- a zero-volume wall inside the
// solid (genus -1, 8 extra triangles) that every format wrote. Same colour
// welds; a different colour keeps its own wall, as it is a separate object.
const TILTED_HALVES: &str =
    "module halves(a = \"gold\", b = \"gold\") rotate([8,0,0]) {\n  color(a) difference() { cube(10); \
     rotate(36) translate([0,-1,-1]) cube(20); }\n  color(b) intersection() { cube(10); rotate(36) \
     translate([0,-1,-1]) cube(20); }\n}\n";

fn object_area(o: &ExportObject) -> f64 {
    let corner = |i: u32| [0, 1, 2].map(|k| o.verts[3 * i as usize + k]);
    let sub = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|k| (a[k] - b[k]) as f64);
    let mut area = 0.0;
    for t in o.tris.chunks_exact(3) {
        let (a, b, c) = (corner(t[0]), corner(t[1]), corner(t[2]));
        let (u, w) = (sub(b, a), sub(c, a));
        let (x, y, z) = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]);
        area += (x * x + y * y + z * z).sqrt() / 2.0;
    }
    area
}
fn object_volume(o: &ExportObject) -> f64 {
    let corner = |i: u32| [0, 1, 2].map(|k| o.verts[3 * i as usize + k] as f64);
    let mut volume = 0.0;
    for t in o.tris.chunks_exact(3) {
        let (a, b, c) = (corner(t[0]), corner(t[1]), corner(t[2]));
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
    }
    volume
}

#[test]
fn ExportWeld__SameColourPartsTouchingOnATiltedFaceLeaveNoWall() {
    let objs = split(&bodies_of(&format!("{TILTED_HALVES}{}", "halves();")), false, true);
    assert_eq!(objs.len(), 1);
    assert_near!(object_area(&objs[0]), 600.0, 1e-3); // the cube's own six faces, nothing inside
    assert_eq!(objs[0].tris.len() / 3, 12); // and no seam left on them (a plain union: 28)
}

#[test]
fn ExportWeld__ASquareUnderARoundFaceLeavesNoWall() {
    // The square's corners lie outside the round face, and tilted, nothing
    // lies exactly on anything: 1.69.0 left ~62 of wall here and grew it.
    let parts = "{ translate([0,0,10]) cylinder(r=10,h=5,$fn=64); translate([-9,-9,0]) cube([18,18,10]); }";
    let flat = split(&bodies_of(&parts), false, true);
    let tilted = split(&bodies_of(&format!("rotate([17,23,31]) {parts}")), false, true);
    assert_eq!(flat.len(), 1);
    assert_eq!(tilted.len(), 1);
    assert_near!(object_area(&tilted[0]), object_area(&flat[0]), 1e-2);
    assert_eq!(tilted[0].tris.len(), flat[0].tris.len());
}

#[test]
fn ExportWeld__DifferentColoursKeepTheirOwnFaces() {
    let objs = split(&bodies_of(&format!("{TILTED_HALVES}{}", "halves(\"red\", \"blue\");")), false, true);
    assert_eq!(objs.len(), 2);
    assert!(object_area(&objs[0]) + object_area(&objs[1]) > 600.0 + 100.0); // each closed on the cut
}

#[test]
fn ExportWeld__StlOfTouchingPartsHasNoWall() {
    let path = temp_path("halves.stl");
    let warnings = export_model(
        &path,
        &bodies_of(&format!("{TILTED_HALVES}{}", "halves(\"red\", \"blue\");")),
        &ExportOptions::default(),
    )
    .unwrap();
    assert!(warnings.is_empty());
    assert_eq!(read_stl(&path).triangle_count, 12); // STL has no colour: one solid
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportAmf__MaterialAndObjectIdsStartAtOne() {
    // id 0 is reserved by the spec; a reader may drop anything using it.
    let bodies = bodies_of("cube(2);");
    let path = temp_path("ids.amf");
    export_model(&path, &bodies, &ExportOptions::default()).unwrap();

    let xml = read_text(&path);
    assert!(xml.contains("<material id=\"1\">"));
    assert!(xml.contains("<object id=\"1\">"));
    assert!(!xml.contains("id=\"0\""));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportAmf__NoGeometryThrows() {
    assert!(export_model(&temp_path("empty.amf"), &[], &ExportOptions::default()).is_err());
}

#[test]
fn ExportAmf__AMultiColouredObjectBecomesOneVolumePerColour() {
    // A union welds these into ONE solid whose surface carries two colours.
    // AMF has no per-face colour that slicers read reliably, so the object
    // is written as one <volume> per colour -- which is exactly what a
    // multimaterial slicer assigns to separate tools.
    let bodies = bodies_of("union() { color(\"red\") cube(20); color(\"blue\") translate([10,5,5]) cube(20); }");
    let path = temp_path("multi.amf");
    export_model(&path, &bodies, &ExportOptions::default()).unwrap();

    let xml = read_text(&path);
    assert_eq!(count_of(&xml, "<object id="), 1);
    assert_eq!(count_of(&xml, "<volume materialid="), 2);
    assert_eq!(count_of(&xml, "<material id="), 2);
    std::fs::remove_file(&path).unwrap();
}

// -- SVG (2D) --------------------------------------------------------------

// Write `code` as SVG and return the file's text, deleting the file.
fn svg_of(code: &str, name: &str) -> String {
    svg_with(code, name, &ExportSvgOptions::default())
}
fn svg_with(code: &str, name: &str, opts: &ExportSvgOptions) -> String {
    let path = temp_path(name);
    write_svg(&path, &bodies_of(code), opts).unwrap();
    let text = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    text
}

fn first_line_containing<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines().find(|l| l.contains(needle)).unwrap_or("")
}

// The page rule is NOT a fixed 1mm margin -- it is the bounding box padded
// by half the stroke width, then rounded outward to whole millimetres. The
// three cases below are the ones that tell those two rules apart, and each
// header is what real OpenSCAD 2026.02.01 wrote for the same model.
#[test]
fn ExportSvg__PageIsStrokePaddedBoundsRoundedOutward() {
    let text = svg_of("square([70.4, 25.3]);", "page_default.svg");
    assert_eq!(
        first_line_containing(&text, "<svg "),
        "<svg width=\"72mm\" height=\"27mm\" viewBox=\"-1 -26 72 27\" xmlns=\"http://www.w3.org/2000/svg\" \
         version=\"1.1\">"
    );
}

#[test]
fn ExportSvg__NoStrokeMeansNoStrokePadding() {
    let opts = ExportSvgOptions { stroke: false, ..Default::default() };
    let text = svg_with("square([70.4, 25.3]);", "page_nostroke.svg", &opts);
    assert_eq!(
        first_line_containing(&text, "<svg "),
        "<svg width=\"71mm\" height=\"26mm\" viewBox=\"0 -26 71 26\" xmlns=\"http://www.w3.org/2000/svg\" \
         version=\"1.1\">"
    );
    assert!(text.contains("stroke=\"none\""));
}

#[test]
fn ExportSvg__WiderStrokeGrowsThePage() {
    let opts = ExportSvgOptions { stroke_width: 4.0, ..Default::default() };
    let text = svg_with("square([70.4, 25.3]);", "page_wide.svg", &opts);
    assert_eq!(
        first_line_containing(&text, "<svg "),
        "<svg width=\"75mm\" height=\"30mm\" viewBox=\"-2 -28 75 30\" xmlns=\"http://www.w3.org/2000/svg\" \
         version=\"1.1\">"
    );
}

#[test]
fn ExportSvg__NegatesY() {
    // Model Y 10..15 must come out as SVG y -15..-10: SVG's Y grows
    // downward. Getting this backwards mirrors the drawing, and on a
    // symmetric model it is invisible -- hence an asymmetric one.
    let text = svg_of("translate([0,10]) square([5,5]);", "negate_y.svg");
    assert!(text.contains(",-15"));
    assert!(text.contains(",-10"));
    assert!(!text.contains(",15"));
}

#[test]
fn ExportSvg__HoleIsAnotherSubpathOfTheSamePath() {
    let text = svg_of("difference() { square([40,25]); translate([20,12]) circle(5, $fn=16); }", "hole.svg");
    assert_eq!(count_of(&text, "<path "), 1); // one body, one <path>
    assert_eq!(count_of(&text, "M "), 2); // outline + hole
    assert_eq!(count_of(&text, " z"), 2);
    // fill="none" is why the hole needs no winding rule to show through.
    assert!(text.contains("fill=\"none\""));
}

#[test]
fn ExportSvg__DisjointShapesShareOneBodyAndOnePath() {
    let text = svg_of("square(10); translate([20,0]) square(10);", "disjoint.svg");
    assert_eq!(count_of(&text, "M "), 2);
    // 0..30 in x, padded by 0.175 and rounded out: -1 .. 31.
    assert!(text.contains("<svg width=\"32mm\" height=\"12mm\" viewBox=\"-1 -11 32 12\""));
}

#[test]
fn ExportSvg__StrokeAndFillOptionsReachTheFile() {
    let opts = ExportSvgOptions {
        fill: true,
        fill_color: "#ffcc00".into(),
        stroke_color: "red".into(),
        stroke_width: 0.5,
        ..Default::default()
    };
    let text = svg_with("square(10);", "styled.svg", &opts);
    assert!(text.contains("stroke=\"red\""));
    assert!(text.contains("fill=\"#ffcc00\""));
    assert!(text.contains("stroke-width=\"0.5\""));
}

#[test]
fn ExportSvg__SectionTransformIsApplied() {
    // A transform a CrossSection cannot hold -- here a rotation out of the
    // XY plane -- lives in ColoredBody::sectionXform instead. Ignoring it
    // drew the unrotated shape. Tilting a 10mm square 45 degrees about X
    // foreshortens it to 10*cos(45) = 7.07107 on the page.
    let text = svg_of("rotate([45,0,0]) square([10,10]);", "xform.svg");
    assert!(text.contains("-7.07107"));
    assert!(text.contains("<svg width=\"12mm\" height=\"9mm\" viewBox=\"-1 -8 12 9\""));
}

#[test]
fn ExportSvg__InPlaneTranslationLandsWhereTheModelIs() {
    let text = svg_of("translate([3,4]) square([5,5]);", "moved.svg");
    assert!(text.contains("M 3,-4"));
    assert!(text.contains("L 8,-9"));
}

#[test]
fn ExportSvg__RefusesA3dModel() {
    let bodies = bodies_of("cube(10);");
    assert!(write_svg(&temp_path("solid.svg"), &bodies, &ExportSvgOptions::default()).is_err());
}

#[test]
fn ExportSvg__RefusesMixed2dAnd3d() {
    let bodies = bodies_of("cube(10); translate([20,0]) square(5);");
    assert!(write_svg(&temp_path("mixed.svg"), &bodies, &ExportSvgOptions::default()).is_err());
}

#[test]
fn ExportSvg__WorksOnRenderableBodiesToo() {
    // The Python binding runs toRenderableBodies() once and hands the SAME
    // list to the renderer and to export, so a 2D script reaches writeSvg
    // as a 1-unit slab that still carries its section. The contours are
    // what gets written -- the slab's own outline would be the same shape
    // but is not the point; the section is the geometry.
    let renderable = to_renderable_bodies(&bodies_of("square([70.4, 25.3]);"), 1.0);
    assert!(renderable[0].flat_preview);
    assert!(renderable[0].section.is_some());
    let path = temp_path("preview.svg");
    write_svg(&path, &renderable, &ExportSvgOptions::default()).unwrap();
    let text = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    assert!(text.contains("<svg width=\"72mm\" height=\"27mm\" viewBox=\"-1 -26 72 27\""));
    assert_eq!(count_of(&text, "M "), 1);
}

#[test]
fn ExportSvg__NoGeometryThrows() {
    assert!(write_svg(&temp_path("empty.svg"), &[], &ExportSvgOptions::default()).is_err());
}

#[test]
fn ExportSvg__ReachableThroughExportModelAndListedAsAnExtension() {
    assert!(EXPORT_EXTENSIONS.contains(&".svg"));

    let path = temp_path("via_export_model.svg");
    let warnings = export_model(&path, &bodies_of("circle(5, $fn=8);"), &ExportOptions::default()).unwrap();
    assert!(warnings.is_empty()); // none of the mesh checks apply to contours
    let text = read_text(&path);
    assert!(text.contains("<svg "));
    assert_eq!(count_of(&text, "M "), 1);
    std::fs::remove_file(&path).unwrap();
}

// Byte-for-byte against real OpenSCAD 2026.02.01's own `-o out.svg` for the
// same script -- header, vertex order, the 6-vertex line wrap and the "-0"
// that a negated zero prints as. Contour ORDER (outline before hole) and
// winding come from Manifold rather than CGAL, so agreeing here is worth
// pinning: it is the part that could drift without anything else noticing.
#[test]
fn ExportSvg__MatchesRealOpenscadByteForByte() {
    let expected = r#"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="42mm" height="27mm" viewBox="-1 -26 42 27" xmlns="http://www.w3.org/2000/svg" version="1.1">
<title>OpenSCAD Model</title>
<path d="
M 40,-25 L 0,-25 L 0,-0 L 40,-0 z
M 18.0866,-7.3806 L 16.4645,-8.46447 L 15.3806,-10.0866 L 15,-12 L 15.3806,-13.9134 L 16.4645,-15.5355
 L 18.0866,-16.6194 L 20,-17 L 21.9134,-16.6194 L 23.5355,-15.5355 L 24.6194,-13.9134 L 25,-12
 L 24.6194,-10.0866 L 23.5355,-8.46447 L 21.9134,-7.3806 L 20,-7 z
" stroke="black" fill="none" stroke-width="0.35"/>
</svg>
"#;
    assert_eq!(
        svg_of("difference() { square([40,25]); translate([20,12]) circle(5, $fn=16); }", "parity.svg"),
        expected
    );
}

#[test]
fn ExportSvg__APathBreaksAfterEverySixthPoint() {
    let twelve = svg_of("circle(5, $fn=12);", "twelve.svg");
    assert_eq!(count_of(&twelve, "\n L "), 1);
    assert_eq!(count_of(&twelve, "\n z\n"), 1); // the break comes even when only the end follows
    let thirteen = svg_of("circle(5, $fn=13);", "thirteen.svg");
    assert_eq!(count_of(&thirteen, "\n L "), 2);
    assert_eq!(count_of(&thirteen, "\n z\n"), 0);
}

#[test]
fn ExportSvg__PageSizesAreWholeNumbersHoweverLarge() {
    assert!(svg_of("square([23456788.5, 10]);", "large.svg")
        .contains("<svg width=\"23456790mm\" height=\"12mm\" viewBox=\"-1 -11 23456790 12\""));
}

#[test]
fn ExportSvg__AColourOptionCannotEndItsAttribute() {
    let opts = ExportSvgOptions { stroke_color: "\"<&".into(), ..Default::default() };
    assert!(svg_with("square(1);", "escaped.svg", &opts).contains("stroke=\"&quot;&lt;&amp;\""));
}

// -- DXF (2D) --------------------------------------------------------------

fn dxf_of(code: &str, name: &str) -> String {
    let path = temp_path(name);
    write_dxf(&path, &bodies_of(code)).unwrap();
    let text = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    text
}

// The value on the line after the first `code` line following `header`
// (DXF is group-code / value pairs, one per line).
fn dxf_value_after<'a>(text: &'a str, header: &str, code: &str) -> &'a str {
    let mut lines = text.lines().skip_while(|l| *l != header).skip_while(|l| *l != code);
    lines.nth(1).unwrap_or("")
}

// Byte-for-byte against real OpenSCAD 2026.02.01's `-o out.dxf` for the same
// script: header, tables, entity layout, contour order and vertex order. The
// coordinates are chosen to need no more than 6 significant digits, the only
// place ours deliberately differs (see FullPrecisionNotSixDigits).
#[test]
fn ExportDxf__MatchesRealOpenscadByteForByte() {
    let expected = "999\nDXF from OpenSCAD\n  0\nSECTION\n  2\n\
             HEADER\n  9\n$ACADVER\n  1\nAC1006\n  9\n\
             $INSBASE\n 10\n0.0\n 20\n0.0\n 30\n0.0\n  9\n\
             $EXTMIN\n 10\n0\n 20\n0\n  9\n$EXTMAX\n 10\n\
             40\n 20\n25\n  9\n$LINMIN\n 10\n0\n 20\n0\n  9\n\
             $LINMAX\n 10\n40\n 20\n25\n  0\nENDSEC\n  0\n\
             SECTION\n  2\nTABLES\n  0\nTABLE\n  2\nLTYPE\n 70\n\
             1\n  0\nLTYPE\n  2\nCONTINUOUS\n 70\n64\n  3\n\
             Solid line\n 72\n65\n 73\n0\n 40\n0.000000\n  0\n\
             ENDTAB\n  0\nTABLE\n  2\nLAYER\n 70\n6\n  0\n\
             LAYER\n  2\n0\n 70\n64\n 62\n7\n  6\nCONTINUOUS\n  0\n\
             ENDTAB\n  0\nTABLE\n  2\nSTYLE\n 70\n0\n  0\n\
             ENDTAB\n  0\nENDSEC\n  0\nSECTION\n  2\nBLOCKS\n  0\n\
             ENDSEC\n  0\nSECTION\n  2\nENTITIES\n  0\n\
             LWPOLYLINE\n100\nAcDbEntity\n  8\n0\n100\n\
             AcDbPolyline\n 90\n4\n 70\n1\n 10\n40\n 20\n\
             25\n 10\n0\n 20\n25\n 10\n0\n 20\n0\n 10\n\
             40\n 20\n0\n  0\nLWPOLYLINE\n100\nAcDbEntity\n  8\n\
             0\n100\nAcDbPolyline\n 90\n4\n 70\n1\n 10\n\
             10\n 20\n5\n 10\n10\n 20\n17.5\n 10\n30\n 20\n\
             17.5\n 10\n30\n 20\n5\n  0\nENDSEC\n  0\n\
             EOF\n";
    assert_eq!(
        dxf_of("difference() { square([40,25]); translate([10,5]) square([20,12.5]); }", "parity.dxf"),
        expected
    );
}

// OpenSCAD streams doubles at the default 6 significant digits, so 1234.5678
// reaches the file as 1234.57 -- a 2 micron error on a cut part, from the
// file format alone. Ours writes the shortest text that reads back exactly.
#[test]
fn ExportDxf__FullPrecisionNotSixDigits() {
    let text = dxf_of("square([1234.5678, 0.1]);", "precise.dxf");
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 10"), "1234.5678");
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 20"), "0.1");
    assert_eq!(count_of(&text, "\n1234.5678\n"), 4); // $EXTMAX, $LINMAX and two vertices
}

// OpenSCAD starts its maxima at numeric_limits<double>::min(), the smallest
// POSITIVE double, so a model entirely below zero reports $EXTMAX of ~0.
#[test]
fn ExportDxf__ExtentsOfAModelBelowZero() {
    let text = dxf_of("translate([-50,-30]) square(10);", "negative.dxf");
    assert_eq!(dxf_value_after(&text, "$EXTMIN", " 10"), "-50");
    assert_eq!(dxf_value_after(&text, "$EXTMIN", " 20"), "-30");
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 10"), "-40");
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 20"), "-20");
}

#[test]
fn ExportDxf__EveryContourIsAClosedPolylineHolesIncluded() {
    let text =
        dxf_of("difference() { circle(10, $fn=12); circle(5, $fn=12); } translate([30,0]) square(4);", "multi.dxf");
    assert_eq!(count_of(&text, "LWPOLYLINE"), 3); // outer, hole, and the separate square
    assert_eq!(count_of(&text, " 90\n12\n 70\n1\n"), 2); // both circles: 12 vertices, closed
    assert_eq!(count_of(&text, " 90\n4\n 70\n1\n"), 1);
}

#[test]
fn ExportDxf__NumbersIgnoreTheGlobalLocale() {
    let text = dxf_of("translate([0.5,0]) circle(1000, $fn=1500);", "locale.dxf");
    assert!(text.contains(" 90\n1500\n"));
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 10"), "1000.5");
    assert!(!text.contains(','));
}

#[test]
fn ExportDxf__ATiltedShapeIsSeenFromAbove() {
    let text = dxf_of("rotate([60,0,0]) square(10);", "tilted.dxf");
    assert_eq!(dxf_value_after(&text, "$EXTMAX", " 10"), "10");
    assert_near!(dxf_value_after(&text, "$EXTMAX", " 20").parse::<f64>().unwrap(), 5.0, 1e-9);
}

#[test]
fn ExportDxf__RefusesA3dModel() {
    let bodies = bodies_of("cube(10);");
    assert!(write_dxf(&temp_path("solid.dxf"), &bodies).is_err());
}

#[test]
fn ExportDxf__NoGeometryThrows() {
    assert!(write_dxf(&temp_path("empty.dxf"), &[]).is_err());
}

#[test]
fn ExportDxf__ReachableThroughExportModelAndListedAsAnExtension() {
    assert!(EXPORT_EXTENSIONS.contains(&".dxf"));
    let path = temp_path("via_export_model.dxf");
    let warnings = export_model(&path, &bodies_of("square(5);"), &ExportOptions::default()).unwrap();
    assert!(warnings.is_empty());
    let text = read_text(&path);
    assert_eq!(count_of(&text, "LWPOLYLINE"), 1);
    assert!(text.contains("  0\nEOF\n"));
    std::fs::remove_file(&path).unwrap();
}

// -- POV-Ray (mesh2) -------------------------------------------------------

fn pov_of(code: &str, name: &str) -> String {
    pov_with(code, name, None)
}
fn pov_with(code: &str, name: &str, pov_camera: Option<ExportPovCamera>) -> String {
    let path = temp_path(name);
    let opts = ExportOptions { format: ".pov".into(), pov_camera, ..Default::default() };
    export_model(&path, &bodies_of(code), &opts).unwrap();
    let text = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    text
}

// The block following `header` up to and including its matching "}" line --
// crude, but every block this writer emits closes on a line of its own.
fn pov_block<'a>(text: &'a str, header: &str) -> &'a str {
    let Some(at) = text.find(header) else { return "" };
    let block = &text[at..];
    &block[..block.find("\n  }").unwrap_or(block.len())]
}

// One mesh2 per exported object -- here one per colour -- with a welded
// vertex list (a cube is 8 vertices, not 36), 12 triangles, and the
// inside_vector that makes POV-Ray treat it as a solid rather than a
// surface. OpenSCAD writes the same scene as 12 separate polygon objects.
#[test]
fn ExportPov__OneWeldedSolidMesh2PerObject() {
    let text = pov_of(
        "color([1, 0.5, 0.25, 0.125]) translate([-10, 0, 0]) cube(10);\n\
         color(\"green\") translate([10, 0, 0]) cube(10);",
        "two.pov",
    );
    assert_eq!(count_of(&text, "mesh2 {"), 2);
    assert_eq!(count_of(&text, "polygon {"), 0);
    assert_eq!(count_of(&text, "vertex_vectors { 8,"), 2);
    assert_eq!(count_of(&text, "face_indices { 12,"), 2);
    assert_eq!(count_of(&text, "inside_vector <0, 0, 1>"), 2);
    // rgbf with filter = 1 - alpha, as OpenSCAD writes colour.
    assert!(text.contains("color rgbf <1, 0.5, 0.25, 0.875>"));
    assert!(text.contains("#version 3.7;"));
    assert!(text.contains("#include \"rad_def.inc\""));
}

// Per-triangle colour -- a CSG merge of two colours -- is a texture_list
// with one entry per colour and a texture index on each triangle. The mesh
// stays welded; PLY, by contrast, has to unweld to colour a triangle.
#[test]
fn ExportPov__PerTriangleColourIsATextureIndexNotAnUnweld() {
    let text = pov_of(
        "color(\"red\") difference() { cube(20, center=true); color(\"blue\") sphere(13, $fn=24); }",
        "tricolor.pov",
    );
    assert_eq!(count_of(&text, "mesh2 {"), 1);
    let textures = pov_block(&text, "texture_list {");
    assert!(textures.contains("texture_list { 2"));
    assert!(textures.contains("rgbf <1, 0, 0, 0>"));
    assert!(textures.contains("rgbf <0, 0, 1, 0>"));
    let faces = pov_block(&text, "face_indices {");
    assert!(faces.contains(">, 0"));
    assert!(faces.contains(">, 1"));
}

// Checked by rendering in POV-Ray 3.7 against BelfrySCAD's own PNG of the
// same camera, which agreed to a pixel. Two departures from OpenSCAD make
// that true: rotate comes BEFORE translate (the eye orbits $vpt), and the
// viewport's VERTICAL fov is turned into POV-Ray's HORIZONTAL angle from
// the image's own aspect ratio.
#[test]
fn ExportPov__CameraOrbitsVptAndKeepsTheVerticalFieldOfView() {
    let camera = ExportPovCamera { vpt: [0.0, 5.0, 5.0], vpr: [55.0, 0.0, 25.0], distance: 140.0, fov: 22.5 };
    let text = pov_with("cube(10);", "camera.pov", Some(camera));
    let block = pov_camera(&text);
    assert_ne!(block, "");
    assert!(block.contains(" location <0, 0, 140>"));
    assert!(block.contains("angle degrees(2 * atan(tan(radians(22.5 / 2)) * image_width / image_height))"));
    let rotate = block.find("rotate <55, 0 + clock * 3, 25 + clock>");
    let translate = block.find("translate <0, 5, 5>");
    assert!(rotate.is_some());
    assert!(translate.is_some());
    assert!(rotate < translate);
}
/// "" without one.
fn pov_camera(text: &str) -> &str {
    let Some(at) = text.find("camera {") else { return "" };
    text[at..].split("\n}\n").next().unwrap()
}

// With no viewport camera the scene aims at the middle of the bounding box,
// Z up, from far enough back that the box's bounding sphere (half its
// diagonal) fits the image at whatever aspect ratio it is rendered.
#[test]
fn ExportPov__WithoutACameraFramesTheBoundingBox() {
    let text = pov_of("translate([-10, 0, 0]) cube([30, 10, 10]);", "nocam.pov");
    assert!(text.contains("#declare BB_CENTER = <5, 5, 5>;"));
    let (_, radius) = text.split_once("#declare BB_RADIUS = ").unwrap();
    let radius: f64 = radius.split(';').next().unwrap().parse().unwrap();
    assert!(radius >= (30.0 * 30.0 + 10.0 * 10.0 + 10.0 * 10.0_f64).sqrt() / 2.0);
    let block = pov_camera(&text);
    assert_ne!(block, "");
    assert!(block.contains("look_at BB_CENTER"));
    assert!(block.contains("sky <0, 0, 1>"));
    assert!(text.contains("image_width / image_height"));
    assert!(text.contains("sin(min(HALF_FOV_V, HALF_FOV_H))"));
    assert!(count_of(&text, "light_source {") >= 1);
}

#[test]
fn ExportPov__NumbersIgnoreTheGlobalLocale() {
    let text = pov_of("translate([0.5, 0, 0]) sphere(10, $fn=64);", "locale.pov");
    let verts = pov_block(&text, "vertex_vectors {");
    assert!(!verts.is_empty());
    let count = verts["vertex_vectors { ".len()..].lines().next().unwrap().trim_end_matches(',');
    assert!(count.parse::<usize>().unwrap() > 1000); // so grouping would show
    assert!(!count.contains('.')); // the count has no separator
    assert!(!text.contains("0,5")); // no decimal commas anywhere
}

#[test]
fn ExportPov__ReachableThroughExportModelAndListedAsAnExtension() {
    assert!(EXPORT_EXTENSIONS.contains(&".pov"));
    let path = temp_path("via_export_model.pov");
    assert!(export_model(&path, &bodies_of("cube(5);"), &ExportOptions::default()).unwrap().is_empty());
    assert_eq!(count_of(&read_text(&path), "mesh2 {"), 1);
    std::fs::remove_file(&path).unwrap();
}

// -- PDF (2D) --------------------------------------------------------------

// The page's content stream, inflated when it was Flate-compressed.
// Inflating it doubles as proof that what we wrote is a
// real zlib stream -- which is exactly what /FlateDecode promises a reader.
fn pdf_content_stream(file: &[u8]) -> String {
    let find = |needle: &[u8]| file.windows(needle.len()).position(|w| w == needle);
    let start = find(b"stream\n").unwrap() + 7;
    let raw = &file[start..find(b"\nendstream").unwrap()];
    let packed = find(b"/FlateDecode").is_some();
    let raw = if packed { miniz_oxide::inflate::decompress_to_vec_zlib(raw).unwrap() } else { raw.to_vec() };
    String::from_utf8(raw).unwrap()
}

struct Pdf {
    file: String,
    content: String,
    warnings: Vec<String>,
}

fn pdf_of(code: &str, name: &str) -> Pdf {
    pdf_with(code, name, &ExportPdfOptions::default())
}
fn pdf_with(code: &str, name: &str, opts: &ExportPdfOptions) -> Pdf {
    let path = temp_path(name);
    let warnings = write_pdf(&path, &bodies_of(code), opts).unwrap();
    let file = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    Pdf { content: pdf_content_stream(&file), file: String::from_utf8_lossy(&file).into(), warnings }
}

// Every number that appears before a `m`/`l` operator, as (x, y) pairs.
fn path_points(content: &str) -> Vec<(f64, f64)> {
    let words: Vec<&str> = content.split_whitespace().collect();
    let points = words.windows(3).filter(|w| w[2] == "m" || w[2] == "l");
    points.filter_map(|w| Some((w[0].parse().ok()?, w[1].parse().ok()?))).collect()
}

#[test]
fn ExportPdf__IsAValidLookingPdfWithAnA4PortraitPageByDefault() {
    let pdf = pdf_of("square([40,25]);", "a4.pdf");
    assert_eq!(&pdf.file[..8], "%PDF-1.4");
    assert!(pdf.file.contains("/MediaBox [0 0 595 842]"));
    assert!(pdf.file.contains("\nxref\n"));
    assert!(pdf.file.contains("startxref"));
    assert_eq!(&pdf.file[pdf.file.len() - 6..], "%%EOF\n");
    assert!(pdf.warnings.is_empty());
}

#[test]
fn ExportPdf__UsesTheBase14HelveticaSoNothingIsEmbedded() {
    // The whole reason this issue turned out to be small: a standard-14
    // font needs no font file, no subsetting and no metrics.
    let pdf = pdf_of("square([40,25]);", "font.pdf");
    assert!(pdf.file.contains("/BaseFont /Helvetica"));
    assert!(!pdf.file.contains("/FontFile"));
}

// The ruler's own lines are `m`/`l` too, so these two read the drawing
// with the ruler turned off -- otherwise every measurement is of the page.

fn drawing_only() -> ExportPdfOptions {
    ExportPdfOptions { show_scale: false, ..Default::default() }
}

#[test]
fn ExportPdf__DrawsAtTrueSizeAndCentresOnThePage() {
    // 40mm x 25mm at 72/25.4 pt per mm, centred on 595x842.
    let pdf = pdf_with("square([40,25]);", "size.pdf", &drawing_only());
    let pts = path_points(&pdf.content);
    assert!(!pts.is_empty());
    let span = |of: fn(&(f64, f64)) -> f64| {
        let values = pts.iter().map(of);
        (values.clone().fold(f64::INFINITY, f64::min), values.fold(f64::NEG_INFINITY, f64::max))
    };
    let ((minx, maxx), (miny, maxy)) = (span(|p| p.0), span(|p| p.1));
    assert_near!(maxx - minx, 40.0 * 72.0 / 25.4, 0.01);
    assert_near!(maxy - miny, 25.0 * 72.0 / 25.4, 0.01);
    // Exactly centred -- OpenSCAD's own is a fraction of a point off
    // because it truncates the span to an int, which is a bug, not a spec.
    assert_near!((minx + maxx) / 2.0, 595.0 / 2.0, 0.01);
    assert_near!((miny + maxy) / 2.0, 842.0 / 2.0, 0.01);
}

#[test]
fn ExportPdf__DoesNotNegateYUnlikeSvg() {
    // PDF user space is Y-up, same as the model's, so the placement is a
    // scale and an offset in both axes and nothing more. Copying the SVG
    // writer's Y negation here would print the page upside down, which on
    // a symmetric model is invisible -- hence a triangle with its apex at
    // one known corner.
    let pdf = pdf_with("polygon([[0,0],[40,0],[40,25]]);", "yup.pdf", &drawing_only());
    let pts = path_points(&pdf.content);
    assert!(pts.len() >= 3);
    let (top_x, _) = pts.iter().fold(pts[0], |top, p| if p.1 > top.1 { *p } else { top });
    let left_x = pts.iter().fold(pts[0].0, |x, p| x.min(p.0));
    // Model (40,25) is both the highest and the rightmost vertex. Negated
    // Y would put the highest point on the LEFT, at model (0,0).
    assert!(top_x > left_x + 1.0);
}

#[test]
fn ExportPdf__PaperSizeAndOrientation() {
    let letter = ExportPdfOptions { paper: Paper::Letter, ..Default::default() };
    assert!(pdf_with("square(10);", "letter.pdf", &letter).file.contains("/MediaBox [0 0 612 792]"));

    let land = ExportPdfOptions { orientation: Orientation::Landscape, ..letter };
    assert!(pdf_with("square(10);", "land.pdf", &land).file.contains("/MediaBox [0 0 792 612]"));

    // AUTO follows the model: wider than tall means landscape.
    let auto_orient = ExportPdfOptions { orientation: Orientation::Auto, ..Default::default() };
    assert!(pdf_with("square([200,20]);", "auto_wide.pdf", &auto_orient).file.contains("/MediaBox [0 0 842 595]"));
    assert!(pdf_with("square([20,200]);", "auto_tall.pdf", &auto_orient).file.contains("/MediaBox [0 0 595 842]"));
}

#[test]
fn ExportPdf__DrawsTheRulerAndItsCaptionByDefault() {
    let pdf = pdf_of("square([70,25]);", "ruler.pdf");
    assert!(pdf.content.contains("To check the scale of a print, measure 100 mm along this ruler"));
    // Labels every 20mm, both signs -- the ruler is model space projected
    // across the whole sheet, not a scale bar under the drawing.
    assert!(pdf.content.contains("(0) Tj"));
    assert!(pdf.content.contains("(20) Tj"));
    assert!(pdf.content.contains("(-20) Tj"));
    // ... and NOT on every tick.
    assert!(!pdf.content.contains("(10) Tj"));
}

#[test]
fn ExportPdf__TheZeroTickSitsOnTheModelOrigin() {
    // This is what makes the printed page a ruler for the model rather
    // than for the paper.
    let pdf = pdf_of("square([70,25]);", "origin.pdf");
    let at = pdf.content.find("Tm (0) Tj").unwrap();
    // "1 0 0 1 <x> <y> Tm (0) Tj" -- pull the x back out.
    let start = pdf.content[..at].rfind("1 0 0 1 ").unwrap() + 8;
    let x: f64 = pdf.content[start..at].split(' ').next().unwrap().parse().unwrap();
    // Model x=0 is 35mm left of the model centre, which sits on the page
    // centre; the label is drawn 1pt right of its tick.
    let expected = 595.0 / 2.0 - 35.0 * 72.0 / 25.4 + 1.0;
    assert_near!(x, expected, 0.01);
}

#[test]
fn ExportPdf__ScaleOffLeavesJustTheDrawing() {
    let opts = ExportPdfOptions { show_scale: false, ..Default::default() };
    let pdf = pdf_with("square([70,25]);", "noscale.pdf", &opts);
    assert!(!pdf.content.contains("To check the scale"));
    assert!(!pdf.content.contains(" Tj"));
}

#[test]
fn ExportPdf__TheCaptionCanBeDroppedWithoutDroppingTheRuler() {
    let opts = ExportPdfOptions { show_scale_msg: false, ..Default::default() };
    let pdf = pdf_with("square([70,25]);", "nomsg.pdf", &opts);
    assert!(!pdf.content.contains("To check the scale"));
    assert!(pdf.content.contains("(20) Tj"));
}

#[test]
fn ExportPdf__GridOnlyWhenAskedAndItIsGridSizeThatDrivesIt() {
    let without = pdf_of("square([70,25]);", "nogrid.pdf");
    let mut opts = ExportPdfOptions { show_grid: true, grid_size: 5.0, ..Default::default() };
    let with = pdf_with("square([70,25]);", "grid.pdf", &opts);
    assert!(count_of(&with.content, " l S") > count_of(&without.content, " l S"));

    // A finer grid means more lines; the ruler's own ticks never change,
    // since those are hard-coded at 10mm.
    opts.grid_size = 2.0;
    let finer = pdf_with("square([70,25]);", "grid2.pdf", &opts);
    assert!(count_of(&finer.content, " l S") > count_of(&with.content, " l S"));
}

#[test]
fn ExportPdf__FilenameIsDrawnOnlyWhenAskedForAndSupplied() {
    let mut opts = ExportPdfOptions { show_filename: true, ..Default::default() };
    assert!(!pdf_with("square(10);", "noname.pdf", &opts).content.contains("(scale-card.scad) Tj"));
    opts.design_filename = "scale-card.scad".into();
    assert!(pdf_with("square(10);", "named.pdf", &opts).content.contains("(scale-card.scad) Tj"));
}

#[test]
fn ExportPdf__FillAndStrokeReachTheContentStream() {
    let opts = ExportPdfOptions {
        fill: true,
        fill_color: "red".into(),
        stroke_color: "blue".into(),
        stroke_width: 1.0,
        ..Default::default()
    };
    let pdf = pdf_with("square(10);", "styled.pdf", &opts);
    assert!(pdf.content.contains("1 0 0 rg"));
    assert!(pdf.content.contains("0 0 1 RG"));
    // 1mm of stroke is 2.8346pt, not 1.
    assert!(pdf.content.contains("2.8346 w"));
    assert!(pdf.content.contains("B\n")); // fill AND stroke
}

#[test]
fn ExportPdf__AModelTooBigForThePageIsWarnedAboutAndStillWritten() {
    let path = temp_path("toobig.pdf");
    let warnings = write_pdf(&path, &bodies_of("square([500,500]);"), &ExportPdfOptions::default()).unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("larger than the printable area"));
    assert!(std::fs::metadata(&path).unwrap().len() > 500); // written anyway
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportPdf__MetadataIsOptional() {
    let mut opts = ExportPdfOptions {
        meta_title: "Calibration scale".into(),
        meta_author: "A Person".into(),
        ..Default::default()
    };
    let with = pdf_with("square(10);", "meta.pdf", &opts);
    assert!(with.file.contains("/Title (Calibration scale)"));
    assert!(with.file.contains("/Author (A Person)"));
    assert!(with.file.contains("/CreationDate (D:"));

    opts.add_meta_data = false;
    let without = pdf_with("square(10);", "nometa.pdf", &opts);
    assert!(!without.file.contains("/Title"));
    assert!(!without.file.contains("/Info"));
}

#[test]
fn ExportPdf__TheRulerIsThirtyPointsFromTheEdges() {
    let page = pdf_of("square(10, center=true);", "axes.pdf").content;
    for line in [
        "30 30 m 30 812 l S\n",
        "30 30 m 565 30 l S\n",
        // The model's origin is the page's middle: 5 mm of tick, and the labels beside it.
        "297.5 30 m 297.5 15.8268 l S\n",
        "30 421 m 15.8268 421 l S\n",
        "BT /F1 6 Tf 1 0 0 1 298.5 17.8268 Tm (0) Tj ET\n",
        "BT /F1 6 Tf 1 0 0 1 15.8268 424 Tm (0) Tj ET\n",
        "BT /F1 5 Tf 1 0 0 1 31 31 Tm (To check",
    ] {
        assert!(page.contains(line), "{line} in {page}");
    }
    // 94 mm either way across and 137 mm up and down: 19 + 27 ticks, 9 + 13 of them with a label.
    assert_eq!(count_of(&page, " l S\n"), 2 + 19 + 27);
    assert_eq!(count_of(&page, " Tj"), 1 + 9 + 13);
}

#[test]
fn ExportPdf__HeavyGridLinesPerSize() {
    // As above, 94 mm and 137 mm on either side of the origin.
    for (grid_size, heavy, light) in [(3.0, 21 + 31, 42 + 60), (2.5, 19 + 27, 56 + 84), (10.0, 19 + 27, 0), (25.0, 2, 16)] {
        // The grid does not need the ruler.
        let opts = ExportPdfOptions { stroke: false, show_grid: true, grid_size, ..drawing_only() };
        let page = pdf_with("square(10, center=true);", "heavy.pdf", &opts).content;
        let (mut found, mut width) = ([0, 0], "");
        for line in page.lines() {
            width = line.split_once(" w").map_or(width, |(w, _)| w);
            found[usize::from(width != "0.36")] += usize::from(line.contains(" l S"));
        }
        assert_eq!(found, [heavy, light], "{grid_size}");
    }
}

#[test]
fn ExportPdf__TheFileNameIsAtTheTopAndEscaped() {
    let opts = ExportPdfOptions { show_filename: true, design_filename: "a(1)\\é.scad".into(), ..drawing_only() };
    let page = pdf_with("square(10);", "escaped.pdf", &opts).content;
    assert!(page.contains("BT /F1 10 Tf 1 0 0 1 30 812 Tm (a\\(1\\)\\\\.scad) Tj ET\n"), "{page}");
}

#[test]
fn ExportPdf__AModelFarAwayIsDrawnInTheMiddleToo() {
    // So far out that the next multiple of 10 mm is the same number.
    let page = pdf_of("translate([1e18,0]) square(10);", "far.pdf").content;
    assert!(page.contains("(1000000000000000000) Tj"), "{page}");
}

#[test]
fn ExportPdf__PaperAndOrientationNames() {
    let mut paper = paper_from_name("Tabloid");
    assert!(paper.is_some());
    assert_eq!(paper, Some(Paper::Tabloid));
    let unknown = paper_from_name("a2");
    assert!(unknown.is_none());
    paper = unknown.or(paper);
    assert_eq!(paper, Some(Paper::Tabloid)); // untouched

    let orientation = orientation_from_name("AUTO");
    assert!(orientation.is_some());
    assert_eq!(orientation, Some(Orientation::Auto));
    assert!(orientation_from_name("sideways").is_none());
}

#[test]
fn ExportPdf__RefusesA3dModelAndEmptyGeometry() {
    let solid = bodies_of("cube(10);");
    assert!(write_pdf(&temp_path("solid.pdf"), &solid, &ExportPdfOptions::default()).is_err());
    assert!(write_pdf(&temp_path("empty.pdf"), &[], &ExportPdfOptions::default()).is_err());
}

#[test]
fn ExportPdf__ReachableThroughExportModelAndListedAsAnExtension() {
    assert!(EXPORT_EXTENSIONS.contains(&".pdf"));

    let path = temp_path("via_export_model.pdf");
    let warnings = export_model(&path, &bodies_of("circle(5, $fn=8);"), &ExportOptions::default()).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(&read_text(&path)[..8], "%PDF-1.4");
    std::fs::remove_file(&path).unwrap();
}

// -- single-material vs multi-material -------------------------------------

#[test]
fn SplitColors__MultiMaterialGivesOneObjectPerColour() {
    // The default: each colour becomes something a slicer can assign to a
    // filament.
    let bodies = bodies_of("color(\"red\") cube(10); color(\"blue\") translate([12,0,0]) cube(10);");
    let objs = split(&bodies, false, true);
    assert_eq!(objs.len(), 2);
}

#[test]
fn SplitColors__SingleMaterialGivesOneObject() {
    // A single-material print has nothing to do with the colours, and
    // splitting on them only gives the slicer parts to list.
    let bodies = bodies_of("color(\"red\") cube(10); color(\"blue\") translate([12,0,0]) cube(10);");
    let objs = split(&bodies, false, false);
    assert_eq!(objs.len(), 1);
    assert!(objs[0].tri_colors.is_empty()); // no per-triangle colour to carry
}

// Each body is cut only by the later bodies that actually reach it, rather
// than by a running union of all of them (#177). These pin the two things
// that rewrite must not change.

#[test]
fn SplitColors__AFarAwayBodyChangesNothing() {
    // A body nowhere near the others cannot take volume from them, so adding
    // one must leave every other object exactly as it was. The old code
    // subtracted the union of ALL later bodies and leaned on a bounding-box
    // test against that union to stay correct -- once the union spanned the
    // model, the test stopped discriminating.
    let pair = "color(\"red\") cube(10); color(\"blue\") translate([5,0,0]) cube(10);";
    let without = bodies_of(&pair);
    let with = bodies_of(&format!("{pair} color(\"green\") translate([500,0,0]) cube(10);"));

    let a = split(&without, false, true);
    let b = split(&with, false, true);
    assert_eq!(a.len(), 2);
    assert_eq!(b.len(), 3);
    for i in 0..a.len() {
        assert_eq!(a[i].tris.len(), b[i].tris.len());
        assert_eq!(a[i].verts.len(), b[i].verts.len());
    }
}

#[test]
fn SplitColors__LaterWinsAcrossAnInterveningColour() {
    // red, blue, red -- all overlapping, in that order. The later body wins,
    // so the second red takes its volume whole, blue keeps only what that
    // red does not cover, and the first red keeps only what neither does.
    //
    // Worth pinning because the obvious way to make this cheaper -- union
    // the same-coloured bodies first, then subtract per colour -- gets it
    // wrong: it would let the first red beat the blue that comes after it.
    let bodies = bodies_of(
        "color(\"red\")  cube(10);color(\"blue\") translate([5,0,0]) cube(10);color(\"red\")  \
         translate([10,0,0]) cube(10);",
    );
    let objs = split(&bodies, false, true);
    assert_eq!(objs.len(), 2); // one per colour, the two reds merged

    // Blue spans x 5..15 and the later red takes x 10..20, leaving x 5..10:
    // 5 x 10 x 10. The reds keep everything else: 2000 - 500.
    let (mut red, mut blue) = (0.0, 0.0);
    for o in &objs {
        *if o.color[2] > o.color[0] { &mut blue } else { &mut red } += object_volume(o);
    }
    assert_near!(blue, 500.0, 1e-6);
    assert_near!(red, 1500.0, 1e-6);
}

#[test]
fn SplitColors__SingleMaterialWeldsTouchingColourRegions() {
    // Unioned, not concatenated: two touching cubes of different colours
    // must come out as one solid without the coincident interior faces
    // that stacking the per-colour objects would leave behind.
    let bodies = bodies_of("color(\"red\") cube(10); color(\"blue\") translate([10,0,0]) cube(10);");
    let single = split(&bodies, false, false);
    assert_eq!(single.len(), 1);

    let multi = split(&bodies, false, true);
    assert_eq!(multi.len(), 2);
    let multi_tris: usize = multi.iter().map(|o| o.tris.len() / 3).sum();

    // Fewer triangles than the two objects have between them: the pair of
    // coincident faces along the seam is gone, which is the difference
    // between a welded solid and two boxes stacked in one object. The 12
    // of a plain 20x10x10 box: the weld's Simplify drops the seam's
    // vertices too (a plain union keeps them, giving 20).
    assert!(single[0].tris.len() / 3 < multi_tris);
    assert_eq!(single[0].tris.len() / 3, 12);
}

#[test]
fn SplitColors__SingleMaterialKeepsTheWholeVolume() {
    let bodies = bodies_of("color(\"red\") cube(10); color(\"blue\") translate([12,0,0]) cube(10);");
    let multi = split(&bodies, false, true);
    let single = split(&bodies, false, false);
    let multi_tris: usize = multi.iter().map(|o| o.tris.len()).sum();
    assert_eq!(single[0].tris.len(), multi_tris); // same surface, one object
}

#[test]
fn SplitColors__AnUncolouredModelIsUnaffectedEitherWay() {
    let bodies = bodies_of("cube(10); translate([12,0,0]) cube(10);");
    assert_eq!(split(&bodies, false, true).len(), 1);
    assert_eq!(split(&bodies, false, false).len(), 1);
}

// A per-triangle-coloured object written after another object indexed its
// faces with faces.size() + base, counting the earlier object twice -- so
// every index pointed past the vertex list. Read the file back and check.
#[test]
fn ExportPly__PerTriangleColourAfterAnotherObjectIndexesItsOwnVertices() {
    let plain = tetra_object(0.0);
    let mut painted = plain.clone();
    painted.verts.iter_mut().for_each(|v| *v += 5.0);
    painted.tri_colors = vec![[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 1.0]];

    let path = temp_path("two_objects.ply");
    write_ply(&path, &[plain, painted]).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    let end = b"end_header\n";
    let head = bytes.windows(end.len()).position(|w| w == end).unwrap() + end.len();
    let header = String::from_utf8(bytes[..head].to_vec()).unwrap();
    let number = |element: &str| -> usize {
        header.lines().find_map(|l| l.strip_prefix(element)).unwrap().trim().parse().unwrap()
    };
    let (n_verts, n_faces) = (number("element vertex"), number("element face"));
    assert_eq!(n_verts, 4 + 12); // the painted object is unwelded: 3 per triangle
    assert_eq!(n_faces, 8);
    let mut seen = vec![];
    let faces = bytes[head + n_verts * (3 * 4 + 3)..].chunks_exact(1 + 3 * 4);
    assert_eq!(faces.len(), n_faces);
    for face in faces {
        assert_eq!(face[0], 3);
        for index in face[1..].chunks_exact(4) {
            let index = i32::from_le_bytes(index.try_into().unwrap());
            assert!(index >= 0);
            assert!((index as usize) < n_verts);
            seen.push(index);
        }
    }
    // The painted object's faces are exactly its own twelve vertices, in order.
    for k in 0..12 {
        assert_eq!(seen[12 + k], 4 + k as i32);
    }
}

// -- the multi-object writers, from hand-built objects ----------------------

const RED: Rgba = [1.0, 0.0, 0.0, 1.0];
const BLUE: Rgba = [0.0, 0.0, 1.0, 1.0];
const GREEN_HALF: Rgba = [0.0, 1.0, 0.0, 0.5];

fn tetra_object(x: f32) -> ExportObject {
    ExportObject {
        verts: vec![x, 0.0, 0.0, x + 1.0, 0.0, 0.0, x, 1.0, 0.0, x, 0.0, 1.0],
        tris: vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2],
        ..Default::default()
    }
}

// A tetrahedron coloured red, red, blue, red face by face, with a name
// holding XML's special characters and spaces; a half-transparent green
// one; and an object with no triangles at all, which every writer skips.
fn three_objects() -> [ExportObject; 3] {
    let name = "a <b> & \"c\"".into();
    let painted = ExportObject { name, tri_colors: vec![RED, RED, BLUE, RED], ..tetra_object(0.0) };
    let green = ExportObject { color: GREEN_HALF, ..tetra_object(5.0) };
    [painted, green, ExportObject::default()]
}

#[test]
fn ExportWriters__ObjRunsOfColourAndATranslucentMaterial() {
    // No extension, and a dot in the directory name that is not one: the
    // .mtl goes beside it as model.mtl.
    let dir = temp_path("dir.v2");
    std::fs::create_dir_all(&dir).unwrap();
    let path = format!("{dir}/model");
    write_obj(&path, &three_objects()).unwrap();
    let obj = read_text(&path);
    let mtl = read_text(&format!("{dir}/model.mtl"));
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(obj.contains("mtllib model.mtl\n"));
    assert!(obj.contains("o a_<b>_&_\"c\"\n"));
    assert!(obj.contains("o object_2\n"));
    // Red faces 1-2, blue 3, red again 4: a usemtl only where it changes.
    assert!(obj.contains("usemtl color_1\nf 1 3 2\nf 1 2 4\nusemtl color_2\nf 2 3 4\nusemtl color_1\nf 1 4 3\n"));
    assert!(obj.contains("usemtl color_3\nf 5 7 6\n"));
    assert_eq!(
        mtl,
        "newmtl color_1\nKd 1 0 0\n\nnewmtl color_2\n\
         Kd 0 0 1\n\nnewmtl color_3\nKd 0 1 0\nd 0.5\n\
         \nnewmtl color_4\nKd 0.8 0.8 0.8\n\n"
    ); // the empty object's default grey
}

#[test]
fn ExportWriters__PlyUnweldsOnlyThePerTriangleColouredObject() {
    let path = temp_path("three.ply");
    write_ply(&path, &three_objects()).unwrap();
    let ply = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    assert!(ply.contains("element vertex 16\n")); // 4 faces x 3, then 4
    assert!(ply.contains("element face 8\n"));
}

#[test]
fn ExportWriters__VrmlAndX3dCarryFaceColoursAndTransparency() {
    let (wrl_path, x3d_path) = (temp_path("three.wrl"), temp_path("three.x3d"));
    write_vrml(&wrl_path, &three_objects()).unwrap();
    write_x3d(&x3d_path, &three_objects()).unwrap();
    let (wrl, x3d) = (read_text(&wrl_path), read_text(&x3d_path));

    assert!(wrl.contains("colorPerVertex FALSE\n    color Color {\n      color [\n        1 0 0,\n        0 0 1,\n"));
    assert!(wrl.contains("colorIndex [\n      0,\n      0,\n      1,\n      0,\n    ]"));
    assert_eq!(count_of(&wrl, "transparency 0.5\n"), 1);
    assert!(x3d.contains("colorPerVertex=\"false\" colorIndex=\"0 0 1 0\""));
    assert!(x3d.contains("<Color color=\"1 0 0 0 0 1\" />"));
    assert_eq!(count_of(&x3d, "transparency=\"0.5\""), 1);

    // Both read back as the two tetrahedra; the empty object adds nothing.
    for m in [load_vrml(&wrl_path).unwrap(), load_x3d(&x3d_path).unwrap()] {
        assert_eq!(m.verts.len(), 8);
        assert_eq!(m.tris.len(), 8);
    }
    std::fs::remove_file(&wrl_path).unwrap();
    std::fs::remove_file(&x3d_path).unwrap();
}

#[test]
fn ExportWriters__AmfSplitsColoursIntoVolumesAndEscapesTheName() {
    let path = temp_path("three.amf");
    write_amf(&path, &three_objects()).unwrap();
    let amf = read_text(&path);
    assert!(amf.contains("<metadata type=\"name\">a &lt;b&gt; &amp; &quot;c&quot;</metadata>"));
    assert!(amf.contains("<color><r>0</r><g>1</g><b>0</b><a>0.5</a></color>"));
    assert_eq!(count_of(&amf, "<volume materialid="), 3); // red + blue, green; none for the empty one
    assert_eq!(count_of(&amf, "<object id="), 3);
    let m = load_amf(&path).unwrap();
    assert_eq!(m.tris.len(), 8);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ExportWriters__ThreeMfPaintsTrianglesAndSkipsAnEmptyObject() {
    let path = temp_path("three.3mf");
    write_three_mf(&path, &three_objects()).unwrap();
    let bytes = read_stored_zip_entry(&path, "3D/3dmodel.model").unwrap();
    let model = String::from_utf8(bytes).unwrap();
    assert!(model.contains("name=\"a &lt;b&gt; &amp; &quot;c&quot;\""));
    assert!(model.contains("<m:color color=\"#FF0000FF\"/><m:color color=\"#0000FFFF\"/>"));
    assert!(model.contains("<m:color color=\"#00FF0080\"/>"));
    assert_eq!(count_of(&model, "p1=\"1\""), 1); // the one blue face
    assert_eq!(count_of(&model, "<item objectid="), 2);
    assert_eq!(load_three_mf(&path).unwrap().tris.len(), 8);
    std::fs::remove_file(&path).unwrap();

    assert!(write_three_mf(&path, &[ExportObject::default()]).is_err());
}

#[test]
fn ExportWriters__PovSkipsAnEmptyObjectAndCarriesFilter() {
    let path = temp_path("three.pov");
    write_pov(&path, &three_objects(), None).unwrap();
    let pov = read_text(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(count_of(&pov, "mesh2 {"), 2);
    assert!(pov.contains("texture_list { 2"));
    assert!(pov.contains("color rgbf <0, 1, 0, 0.5>"));
    assert!(write_pov(&path, &[ExportObject::default()], None).is_err());
}

// Every writer says which file it could not open, rather than writing
// nothing silently.
#[test]
fn ExportWriters__AnUnwritablePathIsAnError() {
    let path = |ext: &str| temp_path("no_such_dir") + "/out" + ext;
    let objs = three_objects();
    let solid = bodies_of("cube(1);");
    let flat = bodies_of("square(1);");
    let export = |path: &str, opts: &ExportOptions| export_model(path, &solid, opts).map(|_| ());
    let (plain, ascii) = (ExportOptions::default(), ExportOptions { ascii_stl: true, ..Default::default() });
    let refuses = |write: &dyn Fn(&str) -> Result<(), String>, ext: &str| {
        let error = write(&path(ext)).expect_err(ext);
        assert!(error.contains("for writing"), "{error}");
    };
    refuses(&|p| write_obj(p, &objs), ".obj");
    refuses(&|p| write_ply(p, &objs), ".ply");
    refuses(&|p| write_vrml(p, &objs), ".wrl");
    refuses(&|p| write_x3d(p, &objs), ".x3d");
    refuses(&|p| write_amf(p, &objs), ".amf");
    refuses(&|p| write_three_mf(p, &objs), ".3mf");
    refuses(&|p| write_pov(p, &objs, None), ".pov");
    refuses(&|p| write_stl(p, &solid), ".stl");
    refuses(&|p| export(p, &plain), ".stl");
    refuses(&|p| export(p, &ascii), ".stl");
    refuses(&|p| export(p, &plain), ".off");
    refuses(&|p| write_svg(p, &flat, &ExportSvgOptions::default()), ".svg");
    refuses(&|p| write_dxf(p, &flat), ".dxf");
    refuses(&|p| write_pdf(p, &flat, &ExportPdfOptions::default()).map(|_| ()), ".pdf");
}

// -- exportModel's routing, from evaluated scripts --------------------------

// A `%` cube at the origin (scenery, never written), a solid cube at x=3,
// and a translucent red open shell -- two faces of a tetrahedron at x=10,
// which Manifold rejects, so it is drawn and written as-is.
const SCENERY_CUBE_AND_SHELL: &str = "%cube(1); translate([3,0,0]) cube(1);color(\"red\", 0.5) \
     polyhedron(points=[[10,0,0],[11,0,0],[10,1,0],[10,0,1]], faces=[[0,1,2],[0,3,1]]);";

#[test]
fn ExportModelRouting__ScenerySkippedAndAnOpenShellWrittenAsIs() {
    let bodies = bodies_of(SCENERY_CUBE_AND_SHELL);

    let stl = temp_path("shell.stl");
    let mut w = export_model(&stl, &bodies, &ExportOptions::default()).unwrap();
    let s = read_stl(&stl);
    std::fs::remove_file(&stl).unwrap();
    assert_eq!(s.triangle_count, 14); // the cube's 12 and the shell's 2
    assert_float_eq!(s.min_x, 3.0); // not the % cube at 0
    assert!(any_contains(&w, "part 3 is not a closed solid"));
    assert!(any_contains(&w, "exported mesh"));

    let tmf = temp_path("shell.3mf");
    w = export_model(&tmf, &bodies, &ExportOptions::default()).unwrap();
    let bytes = read_stored_zip_entry(&tmf, "3D/3dmodel.model").unwrap();
    std::fs::remove_file(&tmf).unwrap();
    let model = String::from_utf8(bytes).unwrap();
    assert_eq!(count_of(&model, "<item objectid="), 2);
    assert!(model.contains("#FF000080")); // the shell keeps its colour
    assert!(any_contains(&w, "part 3 is not a closed solid"));
}

#[test]
fn ExportModelRouting__FormatOptionExtensionsAndEmptyModels() {
    let cube = bodies_of("cube(1);");
    let off = ExportOptions { format: "off".into(), ..Default::default() };
    // no dot, and it overrides the name's
    let dat = temp_path("cube.dat");
    export_model(&dat, &cube, &off).unwrap();
    assert_eq!(&read_text(&dat)[..4], "OFF\n");
    std::fs::remove_file(&dat).unwrap();

    let ascii = ExportOptions { ascii_stl: true, ..Default::default() };
    let stl = temp_path("cube_ascii.stl");
    export_model(&stl, &cube, &ascii).unwrap();
    let text = read_text(&stl);
    std::fs::remove_file(&stl).unwrap();
    assert!(text.starts_with("solid OpenSCAD_Model\n"));
    assert_eq!(count_of(&text, "facet normal"), 12);

    let error = |path: String, b: &[ColoredBody]| export_model(&path, b, &ExportOptions::default()).unwrap_err();
    assert_eq!(error(temp_path("x.xyz"), &cube), "Unsupported export format '.xyz'");
    assert_eq!(error(temp_path("dir.d") + "/noext", &cube), "Unsupported export format ''");
    for ext in [".stl", ".3mf", ".off"] {
        assert_eq!(error(temp_path("e") + ext, &[]), "Current top level object is empty.");
    }
    for ext in [".svg", ".pdf", ".dxf"] {
        assert_eq!(error(temp_path("e") + ext, &[]), "Current top level object is not a 2D object.");
    }
    let square = bodies_of("square(1);");
    assert_eq!(error(temp_path("flat.stl"), &square), "Current top level object is not a 3D object.");
}

// 2D first: a 2D file, the 3D object dropped and said so.
#[test]
fn ExportModelRouting__A3dObjectAfterA2dOneIsDroppedFromA2dFile() {
    for ext in ["svg", "dxf", "pdf"] {
        let path = temp_path(&format!("mixed.{ext}"));
        let w = export_model(&path, &bodies_of("square(2); cube(1);"), &ExportOptions::default()).unwrap();
        std::fs::remove_file(&path).unwrap();
        let expected = ["Mixing 2D and 3D objects is not supported", "Ignoring 3D child object for 2D operation"];
        assert_eq!(w, expected, "{ext}");
    }
}

// Later bodies claim overlapping volume from earlier ones of another colour.
// A body wholly inside a later one is gone; the two-tone body, cut by a
// later one, loses its per-triangle colours (they index a triangle list
// the cut rewrote); disjoint same-coloured bodies are one object, or one
// per piece when components are split. Bodies lie off every side of the
// first, so each of the bounding-box tests decides "disjoint" somewhere.
#[test]
fn ExportSplit__LaterBodiesClaimVolumeAndDisjointOnesAreLeftAlone() {
    let bodies = bodies_of(
        "color(\"white\") translate([0.25,0.25,0.25]) cube(0.5);union() { color(\"red\") cube(1); \
         color(\"blue\") translate([1,0,0]) cube(1); }color(\"green\") translate([0,0,5]) cube(1); \
         color(\"green\") translate([0,0,-5]) cube(1);color(\"yellow\") translate([0,5,0]) cube(1); \
         color(\"yellow\") translate([0,-5,0]) cube(1);color(\"cyan\") translate([5,0,0]) cube(1); \
         color(\"cyan\") translate([-5,0,0]) cube(1);translate([0,0,10]) cube(1);color(\"magenta\") \
         translate([1.5,0,0]) cube(1);",
    );
    assert!(bodies[1].tri_colors.is_some());

    let merged = split(&bodies, false, true);
    // two-tone, green, yellow, cyan, uncoloured, magenta; white swallowed.
    assert_eq!(merged.len(), 6);
    // Cut by the magenta cube, and still red and blue: colour follows run
    // provenance, not a triangle list the cut rewrote.
    let tc = &merged[0].tri_colors;
    assert!(tc.iter().any(|c| c[0] > 0.9 && c[2] < 0.1));
    assert!(tc.iter().any(|c| c[2] > 0.9 && c[0] < 0.1));
    assert_near!(object_volume(&merged[0]), 1.5, 1e-5); // 2 minus the half magenta took
    assert_near!(object_volume(&merged[1]), 2.0, 1e-5); // both green cubes, one object

    assert_eq!(split(&bodies, true, true).len(), 9);
}

// A `#` operand's drawing-only copy is not geometry: the file is the same
// with or without the `#`.
#[test]
fn ExportSplit__AHighlightGhostIsNotWritten() {
    let stl_tris = |code: &str| {
        let path = temp_path("ghost.stl");
        export_model(&path, &bodies_of(code), &ExportOptions::default()).unwrap();
        let n = read_stl(&path).triangle_count;
        std::fs::remove_file(&path).unwrap();
        n
    };
    assert_eq!(
        stl_tris("difference() { cube(2); #translate([1,1,1]) cube(2); }"),
        stl_tris("difference() { cube(2); translate([1,1,1]) cube(2); }")
    );
    let ghosted = bodies_of("difference() { cube(2); #translate([1,1,1]) cube(2); }");
    assert_eq!(split(&ghosted, false, true).len(), 1);
}

#[test]
fn ExportPdf__EveryPaperAndOrientationName() {
    for (name, want) in [
        ("A6", Paper::A6),
        ("a5", Paper::A5),
        ("a4", Paper::A4),
        ("A3", Paper::A3),
        ("Letter", Paper::Letter),
        ("LEGAL", Paper::Legal),
    ] {
        let paper = paper_from_name(name);
        assert!(paper.is_some());
        assert_eq!(paper, Some(want));
    }
    let portrait = orientation_from_name("Portrait");
    assert!(portrait.is_some());
    assert_eq!(portrait, Some(Orientation::Portrait));
    let landscape = orientation_from_name("landscape");
    assert!(landscape.is_some());
    assert_eq!(landscape, Some(Orientation::Landscape));
}

// Fill without stroke paints with `f` and draws no outline.
#[test]
fn ExportPdf__FillOnlyIsFilledNotStroked() {
    let opts = ExportPdfOptions { fill: true, stroke: false, ..drawing_only() };
    let pdf = pdf_with("square(10);", "fillonly.pdf", &opts);
    assert!(pdf.content.contains("f\n"));
    assert!(!pdf.content.contains("B\n"));
    assert!(!pdf.content.contains(" RG"));
}

// Below 1mm the grid clamps to 2mm, as OpenSCAD's does; above 10mm every
// gridSize'th line is the heavy one.
#[test]
fn ExportPdf__GridSizeIsClampedBelowOneAndCoarseAboveTen() {
    let mut opts = ExportPdfOptions { show_grid: true, grid_size: 0.5, ..Default::default() };
    let clamped = pdf_with("square([70,25]);", "grid_half.pdf", &opts);
    opts.grid_size = 2.0;
    let two = pdf_with("square([70,25]);", "grid_two.pdf", &opts);
    assert_eq!(count_of(&clamped.content, " l S"), count_of(&two.content, " l S"));
    opts.grid_size = 20.0;
    let coarse = pdf_with("square([70,25]);", "grid_twenty.pdf", &opts);
    assert!(count_of(&coarse.content, " l S") < count_of(&two.content, " l S"));
}

#[test]
fn ExportPdf__TooTallAloneIsAlsoWarnedAbout() {
    let path = temp_path("tootall.pdf");
    let warnings = write_pdf(&path, &bodies_of("square([10,500]);"), &ExportPdfOptions::default()).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("larger than the printable area"));
}

// A literal string escapes ( ) and \ and drops what is not printable ASCII,
// a control character as much as a UTF-8 byte.
#[test]
fn ExportPdf__SubjectAndKeywordsAreEscapedLiteralStrings() {
    let opts =
        ExportPdfOptions { meta_subject: "s(a)\\bé".into(), meta_keywords: "k1,\tk2".into(), ..Default::default() };
    let pdf = pdf_with("square(10);", "subject.pdf", &opts);
    assert!(pdf.file.contains("/Subject (s\\(a\\)\\\\b)"));
    assert!(pdf.file.contains("/Keywords (k1,k2)"));
}

// Nothing to write still writes an (empty) OBJ, and no .mtl beside it; a
// bare name with no directory names its .mtl bare too.
#[test]
fn ExportWriters__ObjWithNoObjectsWritesNoMaterialLibrary() {
    // A bare name is in the working directory, which all tests share: the writing is done by a second
    // process, this same test, that runs in a directory of its own.
    if std::env::var_os("WRITE_BARE_OBJ").is_some() {
        write_obj("plain.obj", &[]).unwrap();
        write_obj("one.obj", &[tetra_object(0.0)]).unwrap();
        return;
    }
    let dir = temp_path("objdir");
    std::fs::create_dir_all(&dir).unwrap();
    let mut writer = std::process::Command::new(std::env::current_exe().unwrap());
    writer.args(["--exact", std::thread::current().name().unwrap()]);
    let done = writer.current_dir(&dir).env("WRITE_BARE_OBJ", "1").output().unwrap();
    assert!(done.status.success());
    let exists = |name: &str| std::path::Path::new(&dir).join(name).exists();
    assert_eq!(read_text(&format!("{dir}/plain.obj")), "");
    assert!(!exists("plain.mtl"));
    assert!(read_text(&format!("{dir}/one.obj")).starts_with("mtllib one.mtl\n"));
    assert!(exists("one.mtl"));
    std::fs::remove_dir_all(&dir).unwrap();
}

// A merged mesh with a zero-area face has it stripped before writing, and
// says how many went. Manifold tidies such a face out of a solid itself, so
// it reaches the file through an open shell, which is written as-is.
#[test]
fn ExportModelRouting__ZeroAreaFacesAreStrippedFromAMergedMesh() {
    // The cube with its top fanned through a point on the diagonal, which
    // makes one top face zero-area -- and its bottom left open.
    let shell = "polyhedron(points=[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1],[0.5,0.5,1]], \
         faces=[[0,2,3],[4,8,5],[5,8,6],[4,6,8],[4,7,6],[0,5,1],[0,4,5],[1,6,2],[1,5,6],[2,7,3],[2,6,7],[3,4,0],[3,7,4]]);";
    let path = temp_path("sliver.stl");
    let w = export_model(&path, &bodies_of(&shell), &ExportOptions::default()).unwrap();
    let tris = read_stl(&path).triangle_count;
    std::fs::remove_file(&path).unwrap();
    assert!(any_contains(&w, "removed 1 zero-area face(s) before writing."));
    assert_eq!(tris, 13); // the sliver out, its neighbour split in two
}
