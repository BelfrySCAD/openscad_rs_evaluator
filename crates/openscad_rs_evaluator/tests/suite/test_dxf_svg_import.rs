//! import() of DXF and SVG drawings, and dxf_dim() and dxf_cross().

use crate::common::*;
use crate::test_import_export::{failure_of, import_file, load_text};
use openscad_rs_evaluator::import_svg::{load_svg, SvgOptions};
use openscad_rs_evaluator::segments::Discretizer;
use std::f64::consts::PI;

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\"";
fn svg(content: &str) -> String {
    format!("{SVG}>{content}</svg>")
}
/// The outline that the script drew; empty when it drew nothing.
fn section_of(e: &Evaluated) -> Section {
    e.bodies.first().and_then(|b| b.section.clone()).unwrap_or_default()
}
/// The outlines that import() gives as a value.
fn region(code: &str) -> Vec<Value> {
    let (_, mut ev) = logged_ev();
    as_list(ev_expr(code, &mut ev))
}

const DXF_SQUARE: &str = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0.0\n20\n0.0\n10\n4.0\n20\n\
    0.0\n10\n4.0\n20\n3.0\n10\n0.0\n20\n3.0\n0\nENDSEC\n0\nEOF\n";

// -- DXF import ---------------------------------------------------------

#[test]
fn DxfImport__ClosedLwpolylineProducesExpectedBoundingBox() {
    let e = import_file("square.dxf", DXF_SQUARE, "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6); // 4x3 square
}

#[test]
fn DxfImport__ExpressionContextReturnsRegion() {
    let path = &temp_path("square_expr.dxf");
    std::fs::write(path, DXF_SQUARE).unwrap();
    let contours = region(&format!("import(\"{path}\")"));
    std::fs::remove_file(path).unwrap();
    assert_eq!(contours.len(), 1);
    let pts = as_list(&contours[0]);
    assert_eq!(pts.len(), 4);
    let p0 = as_list(&pts[0]);
    assert_double_eq!(as_num(&p0[0]), 0.0);
    assert_double_eq!(as_num(&p0[1]), 0.0);
}

#[test]
fn DxfImport__LayerFilterExcludesOtherLayers() {
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nkeep\n90\n4\n70\n1\n10\n0.0\n20\n0.0\n10\n1.0\n20\n0.0\n10\n1.0\n\
            20\n1.0\n10\n0.0\n20\n1.0\n0\nLWPOLYLINE\n8\ndrop\n90\n4\n70\n1\n10\n5.0\n20\n5.0\n10\n6.0\n20\n5.0\n10\n\
            6.0\n20\n6.0\n10\n5.0\n20\n6.0\n0\nENDSEC\n0\nEOF\n";
    let e = import_file("layered.dxf", dxf, ", layer=\"keep\"");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 1.0, 1e-6);
}

#[test]
fn DxfImport__ClosedPolylineVertexEntityProducesExpectedArea() {
    // The 2D POLYLINE/VERTEX/SEQEND entity shape, distinct from
    // LWPOLYLINE's inline 10/20 pairs -- every other DXF test in this file
    // exercises LWPOLYLINE only, leaving this whole code path untested.
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n0\n70\n1\n0\nVERTEX\n8\n0\n10\n0.0\n20\n0.0\n0\nVERTEX\n8\n0\n10\n\
            4.0\n20\n0.0\n0\nVERTEX\n8\n0\n10\n4.0\n20\n3.0\n0\nVERTEX\n8\n0\n10\n0.0\n20\n3.0\n0\nSEQEND\n0\n\
            ENDSEC\n0\nEOF\n";
    let e = import_file("polyline.dxf", dxf, "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn DxfImport__TwoPointOpenPolylineDrawsNothing() {
    // An open path is closed with a straight edge, so two points enclose
    // nothing -- and that is silent.
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n0\n0\nVERTEX\n8\n0\n10\n0.0\n20\n0.0\n0\nVERTEX\n8\n0\n10\n4.0\n\
            20\n0.0\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n";
    let e = import_file("open_polyline.dxf", dxf, "");
    assert!(section_of(&e).is_empty());
    assert!(e.messages().is_empty());
}

#[test]
fn DxfImport__LoneLineDoesNotDisturbAContour() {
    // A single LINE joins nothing, so it encloses nothing and leaves the
    // closed contour beside it alone.
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n11\n1.0\n21\n1.0\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n\
            1\n10\n0.0\n20\n0.0\n10\n4.0\n20\n0.0\n10\n4.0\n20\n3.0\n10\n0.0\n20\n3.0\n0\nENDSEC\n0\nEOF\n";
    let e = import_file("unrecognized.dxf", dxf, "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

// Nothing to fill imports nothing, silently, as in OpenSCAD.
#[test]
fn DxfImport__NoClosedContoursIsSilent() {
    let path = &temp_path("empty.dxf");
    std::fs::write(path, "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n").unwrap();
    let e = eval_src(&format!("import(\"{path}\"); echo(\"after\");"));
    std::fs::remove_file(path).unwrap();
    assert_eq!(e.messages(), ["ECHO: \"after\""]);
}

// The rest of these were checked against OpenSCAD 2026.02.01 running the
// same files: areas, vertex counts and warning text are its.

fn dxf_with(blocks: &str, entities: &str) -> String {
    format!("0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n")
}
fn dxf_file(entities: &str) -> String {
    dxf_with("", entities)
}
fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    format!("0\nLINE\n8\n0\n10\n{x1}\n20\n{y1}\n11\n{x2}\n21\n{y2}\n")
}
/// The outline that a DXF file gives.
fn drawn(dxf: &str, args: &str) -> Section {
    section_of(&import_file("case.dxf", dxf, args))
}

#[test]
fn DxfImport__LinesJoinIntoAPolygon() {
    // Out of order and pointing either way: joined end to end regardless.
    let lines = [
        line(0.0, 0.0, 10.0, 0.0),
        line(10.0, 10.0, 0.0, 10.0),
        line(10.0, 10.0, 10.0, 0.0),
        line(0.0, 0.0, 0.0, 10.0),
    ];
    let e = import_file("case.dxf", dxf_file(&lines.concat()), "");
    assert_near!(section_of(&e).area(), 100.0, 1e-9);
    assert!(e.messages().is_empty());
}

#[test]
fn DxfImport__OpenChainIsClosedWithAStraightEdge() {
    let lines = line(0.0, 0.0, 10.0, 0.0) + &line(10.0, 0.0, 10.0, 10.0);
    assert_near!(drawn(&dxf_file(&lines), "").area(), 50.0, 1e-9);
}

#[test]
fn DxfImport__OverlapsAreFilledEvenOdd() {
    let square = |o: f64| {
        let p = o + 10.0;
        [line(o, o, p, o), line(p, o, p, p), line(p, p, o, p), line(o, p, o, o)].concat()
    };
    assert_near!(drawn(&dxf_file(&(square(0.0) + &square(5.0))), "").area(), 150.0, 1e-9);
}

// Where three or more segments meet, which of them join depends on the order
// of the file, the direction of the first one and where the points lie. The
// areas are OpenSCAD 2026.11-RC1's for the same files.
#[test]
fn DxfImport__SegmentsMeetingAtAPointJoinAsInOpenSCAD() {
    // The points A, B, C, ...
    let square: &[[f64; 2]] = &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [3.0, 1.0]];
    let quad: &[[f64; 2]] = &[[-30.0, -3.0], [28.0, 5.0], [3.0, 27.0], [-7.0, -25.0], [12.0, -20.0], [20.0, -12.0]];
    let two_leftmost: &[[f64; 2]] = &[[-30.0, 20.0], [-30.0, -3.0], [3.0, 27.0], [18.0, -25.0]];
    let turn: &[[f64; 2]] = &[[-13.0, 1.0], [1.0, -16.0], [-30.0, -12.0], [15.0, 0.0], [16.0, 3.0], [-8.0, -21.0]];
    for (points, lines, area) in [
        (square, "AB BC CD DA AE EC", 16.0),
        (square, "AE EC AB BC CD DA", 4.0),
        // A triangle and a detour, A-D-B: with or without the detour.
        (quad, "AB AC BC AD BD", 1468.0),
        (quad, "CA AB BC AD BD", 738.0),
        // The same line twice.
        (quad, "AB AB AC BC", 0.0),
        (quad, "BA AB AC BC", 738.0),
        // Two points equally far left.
        (two_leftmost, "AC BA BD DA BC", 552.0),
        (two_leftmost, "AB AC BC AD BD", 379.5),
        // A loose line elsewhere changes how the rest is read.
        (turn, "AB BC FB AF FC", 142.66),
        (turn, "AB BC FB AF FC DE", 95.5),
        // Taking one path leaves new loose ends.
        (quad, "AB CD AC BE EF BF ED CF AF", 928.08),
        // A LINE of no length still counts as two ends at its point.
        (quad, "AB BC CA AD", 738.0),
        (quad, "AB BC CA AD DD", 1468.0),
    ] {
        let at = |c: u8| points[usize::from(c - b'A')];
        let one = |l: &str| {
            let (a, b) = (at(l.as_bytes()[0]), at(l.as_bytes()[1]));
            line(a[0], a[1], b[0], b[1])
        };
        let entities: String = lines.split(' ').map(one).collect();
        let found = drawn(&dxf_file(&entities), "").area();
        assert!((found - area).abs() < 0.2, "{lines}: {found}, not {area}");
    }
}

#[test]
fn DxfImport__PointsSnapToAGridOf1024ths() {
    // 10.1 lands on 10342/1024, and the gap to 10 stays open.
    let lines = [line(0.0, 0.0, 10.0, 0.0), line(10.1, 0.0, 10.0, 10.0), line(10.0, 10.0, 0.0, 0.0)];
    assert_near!(drawn(&dxf_file(&lines.concat()), "").area(), 0.5 * 10.0 * (10342.0 / 1024.0), 1e-9);
    // Endpoints a hair apart (in neighbouring cells) are one point.
    let lines = [
        line(0.0, 0.0, 10.0 + 1.49 / 1024.0, 0.0),
        line(10.0 + 2.4 / 1024.0, 0.0, 10.0, 10.0),
        line(10.0, 10.0, 0.0, 0.0),
    ];
    assert_near!(drawn(&dxf_file(&lines.concat()), "").area(), 0.5 * 10.0 * (10241.0 / 1024.0), 1e-9);
}

#[test]
fn DxfImport__CirclesAndArcsUseTheFragmentRules() {
    let circle = dxf_file("0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n100\n");
    assert_eq!(drawn(&circle, "").num_vert(), 30);
    assert_eq!(drawn(&circle, ", $fn=6").num_vert(), 6);
    assert_eq!(drawn(&circle, ", $fa=30, $fs=0.1").num_vert(), 12);
    // scale= is applied first, so a scaled-up small circle gets more.
    let small = dxf_file("0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n1\n");
    assert_eq!(drawn(&small, ", scale=50").num_vert(), 30);
    // 100 degrees of a 30-fragment circle: ceil(8.33) = 9 segments, plus the centre the two radii
    // meet at.
    let (s, c) = (100.0 * PI / 180.0).sin_cos();
    let arc = "0\nARC\n8\n0\n10\n0\n20\n0\n40\n100\n50\n0\n51\n100\n".to_string();
    let arc = arc + &line(0.0, 0.0, 100.0, 0.0) + &line(0.0, 0.0, 100.0 * c, 100.0 * s);
    assert_eq!(drawn(&dxf_file(&arc), "").num_vert(), 11);
}

#[test]
fn DxfImport__EllipseCountsByItsMajorRadius() {
    // Major radius 5 (16 fragments) though the minor one is 10; an unset end parameter would make it
    // empty, so it is given.
    let ellipse = "0\nELLIPSE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n0\n40\n2\n41\n0\n42\n6.283185307179586\n";
    let r = drawn(&dxf_file(ellipse), "");
    assert_eq!(r.num_vert(), 16);
    assert_near!(r.bounds().max.y, 10.0, 1e-3);
}

#[test]
fn DxfImport__InsertPlacesABlock() {
    let lines = [line(0.0, 0.0, 10.0, 0.0), line(10.0, 0.0, 10.0, 10.0), line(10.0, 10.0, 0.0, 0.0)].concat();
    let block = format!("0\nBLOCK\n8\n0\n2\nb\n70\n0\n10\n5\n20\n5\n{lines}0\nENDBLK\n");
    // x scaled by 2, then turned 90 degrees, then moved; the block's base point (5,5) plays no part,
    // as in OpenSCAD.
    let r = drawn(&dxf_with(&block, "0\nINSERT\n8\n0\n2\nb\n10\n100\n20\n0\n41\n2\n50\n90\n"), "");
    assert_near!(r.area(), 100.0, 1e-9);
    assert_near!(r.bounds().min.x, 90.0, 1e-9);
    assert_near!(r.bounds().max.y, 20.0, 1e-9);
    // A block on its own draws nothing.
    assert!(drawn(&dxf_with(&block, ""), "").is_empty());
}

#[test]
fn DxfImport__LayerFiltersTheInsertNotTheBlock() {
    let block = "0\nBLOCK\n8\n0\n2\nb\n70\n0\n10\n0\n20\n0\n0\nCIRCLE\n8\ninner\n10\n0\n20\n0\n40\n10\n0\nENDBLK\n";
    let file = dxf_with(block, "0\nINSERT\n8\nouter\n2\nb\n10\n0\n20\n0\n");
    assert!(!drawn(&file, ", layer=\"outer\"").is_empty());
    assert!(drawn(&file, ", layer=\"inner\"").is_empty());
}

#[test]
fn DxfImport__OriginAndScale() {
    let lines = [line(0.0, 0.0, 10.0, 0.0), line(10.0, 0.0, 10.0, 10.0), line(10.0, 10.0, 0.0, 0.0)];
    let tri = dxf_file(&lines.concat());
    let bounds = drawn(&tri, ", origin=[1,2], scale=3").bounds();
    assert_near!(bounds.min.x, -3.0, 1e-9);
    assert_near!(bounds.min.y, -6.0, 1e-9);
    assert_near!(bounds.max.x, 27.0, 1e-9);
    // A scale that is not a positive number is 1.
    assert_near!(drawn(&tri, ", scale=-2").area(), 50.0, 1e-9);
    let bad = import_file("case.dxf", tri, ", origin=[1,2,3]");
    assert_near!(section_of(&bad).area(), 50.0, 1e-9);
    let log = bad.messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("WARNING: Unable to convert import(..., origin=[1, 2, 3]) parameter to vec2"));
}

#[test]
fn DxfImport__DecimalCommasWarnAsOpenSCADDoes() {
    // A LINE short of a coordinate is not drawn; OpenSCAD names the NEXT entity's type in the
    // warning, and pours the next entity's values into the unfinished one.
    let lines = "0\nLINE\n8\n0\n10\n0,1\n20\n0\n11\n2\n21\n0\n".to_string() + &line(0.0, 0.0, 1.0, 1.0);
    let r = import_file("comma.dxf", dxf_file(&lines), "");
    let p = temp_path("comma.dxf");
    let expected = [
        format!("WARNING: Illegal value '0,1'in `{p}'"),
        format!("WARNING: Not enough input values for LINE. in '{p}'"),
    ];
    assert_eq!(r.messages(), expected);
}

/// OpenSCAD 2026.11-RC1 takes a number a double cannot hold for no number at all, too small ones
/// included. Group 70 holds an int, and only that.
#[test]
fn DxfImport__NumbersOutOfRangeAreIllegal() {
    let p = temp_path("range.dxf");
    let square = line(0.0, 0.0, 5.0, 0.0) + &line(5.0, 0.0, 5.0, 5.0) + &line(5.0, 5.0, 0.0, 5.0) + &line(0.0, 5.0, 0.0, 0.0);
    for v in ["1e999", "-1e999", "1e-400"] {
        let open = format!("0\nLINE\n8\n0\n10\n20\n20\n0\n11\n30\n21\n{v}\n");
        let e = import_file("range.dxf", dxf_file(&format!("{square}{open}")), "");
        assert_near!(section_of(&e).area(), 25.0, 1e-9);
        let expected = [
            format!("WARNING: Illegal value '{v}'in `{p}'"),
            format!("WARNING: Not enough input values for ENDSEC. in '{p}'"),
            format!("WARNING: Not enough input values for EOF. in '{p}'"),
        ];
        assert_eq!(e.messages(), expected);
    }
    for v in ["1e999", "4294967297", "1.0"] {
        let open = format!("0\nLWPOLYLINE\n8\n0\n70\n{v}\n");
        let log = import_file("range.dxf", dxf_file(&format!("{square}{open}")), "").messages();
        assert_eq!(log.first(), Some(&format!("WARNING: Illegal value '{v}'in `{p}'")));
    }
}

#[test]
fn DxfImport__UnsupportedEntitiesAreCountedAfterTheFile() {
    let entities = "0\nSPLINE\n8\n0\n0\nSPLINE\n8\n0\n0\nDIMENSION\n8\n0\n";
    let log = import_file("spline.dxf", dxf_file(entities), "").messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("WARNING: Unsupported DXF Entity 'SPLINE' (2) in \""));
}

// -- SVG import -----------------------------------------------------------

#[test]
fn SvgImport__RectProducesExpectedArea() {
    let e = import_file("rect.svg", svg(r#"<rect x="0" y="0" width="4" height="3"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

// A character no attribute can start with -- here a '/' not followed by '>'
// -- used to stop the attribute scan without consuming anything, and the
// loop came back to it forever. It is not well-formed XML, so RC1 rejects
// the file ("ERROR: Error parsing file '.../stray.svg', import() at line 1");
// the point here is that it ends, as that error.
#[test]
fn SvgImport__StrayCharactersInATagDoNotHang() {
    let err = failure_of("stray.svg", svg(r#"<g / =x><rect x="0" y="0" width="4" height="3"/></g>"#));
    assert!(err.contains("ERROR: Error parsing file '"));
}

// A PDF under an .svg name is what hung for good: every "/Name" in it hit
// that loop. It is not an SVG, so it is an error -- but an error, not a hang.
#[test]
fn SvgImport__APdfNamedSvgErrorsInsteadOfHanging() {
    let err = failure_of(
        "really_a_pdf.svg",
        "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n\
        << /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n%%EOF\n",
    );
    assert!(err.contains("ERROR: Error parsing file '"));
}

// libxml2 rejects a file whose tags do not close, or close the wrong tag, so
// OpenSCAD imports nothing from it; we imported the rect.
#[test]
fn SvgImport__UnclosedOrMismatchedTagsAreAParseError() {
    let unclosed = r#"<rect x="0" y="0" width="1" height="1"/>"#;
    for text in [format!("{SVG}>{unclosed}"), svg(r#"<g><rect width="1" height="1"/>"#)] {
        let err = failure_of("malformed.svg", text);
        let path = temp_path("malformed.svg");
        assert!(err.contains(&format!("ERROR: Error parsing file '{path}', import() at line 1")));
    }
}

/// Well-formed XML that holds no drawing is an empty one, silently (RC1).
#[test]
fn SvgImport__WellFormedXmlThatIsNotSvgImportsNothing() {
    for xml in [
        "<foo/>",
        "<foo>text</foo>",
        "<html><body>hi</body></html>",
        r#"<s:svg xmlns:s="http://www.w3.org/2000/svg"><s:rect width="5" height="2"/></s:svg>"#,
    ] {
        let path = temp_path("foo.svg");
        std::fs::write(&path, xml).unwrap();
        let e = eval_src(&format!("import(\"{path}\"); square(1);"));
        std::fs::remove_file(&path).unwrap();
        assert!(e.messages().is_empty(), "{xml}: {:?}", e.messages());
        let area: f64 = e.bodies.iter().filter_map(|b| b.section.as_ref()).map(|s| s.area()).sum();
        assert_near!(area, 1.0, 1e-9);
    }
}

/// What an SVG file holding a rect of 5 by 2 comes to: "drawn", "nothing" (or a rect of another
/// size) or "refused".
fn svg_outcome(text: &str) -> &'static str {
    let path = &temp_path("outcome.svg");
    std::fs::write(path, text).unwrap();
    let read = load_svg(path, &SvgOptions::default());
    std::fs::remove_file(path).unwrap();
    let Ok(read) = read else { return "refused" };
    let points = || read.contours.iter().flatten();
    let (width, height) = (points().map(|p| p.x).fold(0.0, f64::max), points().map(|p| -p.y).fold(0.0, f64::max));
    if (width - 5.0).abs() < 1e-6 && (height - 2.0).abs() < 1e-6 { "drawn" } else { "nothing" }
}

#[test]
fn SvgImport__ACharacterReferenceMayHaveLeadingZeros() {
    let width = |w: &str| svg_outcome(&format!("<svg><rect width=\"{w}\" height=\"2\"/></svg>"));
    assert_eq!(width("&#0000000053;"), "drawn");
    assert_eq!(width("&#x000000000035;"), "drawn");
    // Too large, also where 32 or 64 bits would wrap round to 53; and 0.
    assert_eq!(width("&#4294967349;"), "refused");
    assert_eq!(width("&#18446744073709551669;"), "refused");
    assert_eq!(width("5&#00000000000;"), "refused");
}

const SVG_RECT: &str = "<rect width=\"5\" height=\"2\"/>";
fn svg_drawing() -> String {
    format!("<svg>{SVG_RECT}</svg>")
}

// Every outcome here and in the next test is OpenSCAD 2026.11-RC1's.
#[test]
fn SvgImport__EntitiesExpandAsXmlHasThem() {
    let drawing = &svg_drawing()[..];
    let attr = "<svg><rect width=\"&w;\" height=\"2\"/></svg>";
    let text = &format!("<svg>&w;{SVG_RECT}</svg>")[..];
    let across = &format!("<svg><g>&w;</g>{SVG_RECT}</svg>")[..];
    for (subset, root, outcome) in [
        // Character references are decoded where the entity is declared,
        // references to other entities where it is used.
        (r#"<!ENTITY w "&#53;">"#, attr, "drawn"),
        (r#"<!ENTITY w "&#x35;">"#, attr, "drawn"),
        (r#"<!ENTITY w "&#38;#53;">"#, attr, "drawn"),
        (r#"<!ENTITY a "5"><!ENTITY w "&a;">"#, attr, "drawn"),
        (r#"<!ENTITY w "&a;"><!ENTITY a "&b;"><!ENTITY b '5'>"#, attr, "drawn"),
        (r#"<!ENTITY w "5"><!ENTITY w "9">"#, attr, "drawn"),
        (r#"<!ENTITY % p "<!ENTITY w '5'>">%p;"#, attr, "drawn"),
        (r#"<!-- <!ENTITY w "5"> -->"#, attr, "refused"),
        // Recursive and undeclared ones matter once used, a value that is
        // no EntityValue at once.
        (r#"<!ENTITY w "&w;">"#, drawing, "drawn"),
        (r#"<!ENTITY w "&w;">"#, attr, "refused"),
        (r#"<!ENTITY w "&w;">"#, text, "refused"),
        (r#"<!ENTITY w "&a;"><!ENTITY a "&w;">"#, attr, "refused"),
        (r#"<!ENTITY w "&zz;">"#, drawing, "drawn"),
        (r#"<!ENTITY w "&zz;">"#, attr, "refused"),
        (r#"<!ENTITY w "a & b">"#, drawing, "refused"),
        (r#"<!ENTITY w "&#0;">"#, drawing, "refused"),
        (r#"<!ENTITY w "5%">"#, drawing, "refused"),
        // A '<' may not enter an attribute, and text must be balanced.
        (r#"<!ENTITY w "5&#60;">"#, attr, "refused"),
        (r#"<!ENTITY w "&lt;">"#, r#"<svg><rect id="&w;" width="5" height="2"/></svg>"#, "drawn"),
        (r#"<!ENTITY w "hi">"#, text, "drawn"),
        (r#"<!ENTITY w "<g><!-- c --></g>">"#, text, "drawn"),
        (r#"<!ENTITY w "<g>">"#, text, "refused"),
        (r#"<!ENTITY w "</g><g>">"#, across, "refused"),
        (r#"<!ENTITY w "a &#38; b">"#, text, "refused"),
        // An external entity is not read, so only text may name it.
        (r#"<!ENTITY w SYSTEM "x.txt">"#, text, "drawn"),
        (r#"<!ENTITY w SYSTEM "x.txt">"#, attr, "refused"),
        // The subset's quotes and comments hide its brackets.
        (r#"<!ENTITY e "]"><!-- ] > --><!ATTLIST svg a CDATA "x>]">"#, drawing, "drawn"),
        ("junk", drawing, "refused"),
        // Another DTD, or a parameter entity, might have declared it.
        ("%zz;", drawing, "refused"),
        (r#"<!ENTITY % p " ">%p;"#, text, "drawn"),
        (r#"<!ENTITY % p " ">"#, text, "refused"),
    ] {
        assert_eq!(svg_outcome(&format!("<!DOCTYPE svg [{subset}]>{root}")), outcome, "{subset} {root}");
    }
    assert_eq!(svg_outcome(&format!("<!DOCTYPE svg SYSTEM \"x.dtd\">{text}")), "drawn");
}

#[test]
fn SvgImport__MarkupAroundTheDrawingMustBeWellFormed() {
    let drawing = &svg_drawing()[..];
    let everywhere = |markup: &str, outcome: &str| {
        for text in
            [format!("{drawing}{markup}"), format!("{markup}{drawing}"), format!("<svg>{markup}{SVG_RECT}</svg>")]
        {
            assert_eq!(svg_outcome(&text), outcome, "{text}");
        }
    };
    for good in ["<!-- junk -->", "<!---->", "<?pi x?>", "<?a?><!--b--> \n"] {
        everywhere(good, "drawn");
    }
    for bad in ["<!-- a -- b -->", "<!-- a --->", "<!-->", "<? x?>", "<??>", "<!x>", "<![cdata[x]]>"] {
        everywhere(bad, "refused");
    }
    for bad in [
        "<!-- junk",
        "<?pi",
        "<!DOCTYPE svg",
        "<!DOCTYPE svg>",
        "<![CDATA[x]]>",
        "<!",
        "<?",
        "<?xml version=\"1.0\"?>",
    ] {
        assert_eq!(svg_outcome(&format!("{drawing}{bad}")), "refused", "{bad}");
    }
    // The XML declaration opens the file or is an error; so is a second DOCTYPE.
    for (text, outcome) in [
        (format!("<?xml version=\"1.0\"?><!DOCTYPE svg SYSTEM \"a>b\">{drawing}"), "drawn"),
        (format!(" <?xml version=\"1.0\"?>{drawing}"), "refused"),
        (format!("<!DOCTYPE svg><!DOCTYPE svg>{drawing}"), "refused"),
        (format!("<svg><![CDATA[a & <b]]>{SVG_RECT}</svg>"), "drawn"),
        (format!("<svg>]]>{SVG_RECT}</svg>"), "refused"),
    ] {
        assert_eq!(svg_outcome(&text), outcome, "{text}");
    }
}

// OpenSCAD 2026.11-RC1 draws this curve with $fn segments however many they
// are, until its grid runs out of points to put them on: some 90,000 at
// $fn=100000 and at 1e6 alike. From 1e6 up we fell back to 20.
#[test]
fn SvgImport__ABezierStaysFineAtAHugeFn() {
    let curves = "<svg><path d=\"M0,0 Q50,100 100,0 z\"/><path d=\"M200,0 C200,100 300,100 300,0 z\"/></svg>";
    for (fn_, points) in [(1000.0, 1001), (1e6, 100001), (1e300, 100001)] {
        let options = SvgOptions { disc: Discretizer { fn_, ..Default::default() }, ..Default::default() };
        let read = load_text(|path| load_svg(path, &options), "fine.svg", curves);
        let sizes: Vec<usize> = read.contours.iter().map(Vec::len).collect();
        assert_eq!(sizes, [points, points], "{fn_}");
    }
}

// A directory named .svg cannot be read: OpenSCAD's words, not ours.
#[test]
fn SvgImport__UnreadableSvgGetsOpenScadsMessage() {
    let path = &temp_path("a_directory.svg");
    std::fs::create_dir_all(path).unwrap();
    let err = import_failure(&format!("import(\"{path}\");"));
    std::fs::remove_dir(path).unwrap();
    assert!(err.contains("ERROR: Error parsing file '"));
}

// .pdf used to be handed to the SVG parser (and hung). Nothing reads PDF,
// so it is refused like any other format import() does not know.
#[test]
fn SvgImport__PdfIsAnUnsupportedFileType() {
    let err = failure_of("drawing.pdf", "%PDF-1.4\n<< /Type /Catalog >>\n%%EOF\n");
    assert!(err.contains("Unsupported file format while trying to import file"));
}

#[test]
fn SvgImport__PathWithGroupTransformIsTranslatedAndYFlipped() {
    let e = import_file(
        "group.svg",
        svg(r#"
        <g transform="translate(10,0)"><path d="M0,0 L4,0 L4,3 L0,3 Z"/></g>
    "#),
        "",
    );
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 10.0, 1e-6);
    assert_near!(bounds.max.x, 14.0, 1e-6);
    // SVG's Y axis points down; OpenSCAD's points up, so a shape drawn at
    // y in [0,3] in SVG-source coordinates must land at y in [-3,0].
    assert_near!(bounds.min.y, -3.0, 1e-6);
    assert_near!(bounds.max.y, 0.0, 1e-6);
}

#[test]
fn SvgImport__CircleApproximatesAnalyticArea() {
    let e = import_file("circle.svg", svg(r#"<circle cx="0" cy="0" r="5"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 3.14159265 * 25.0, 1.0); // 40-segment approximation
}

#[test]
fn SvgImport__CubicBezierPathIsWatertight() {
    let e = import_file("bezier.svg", svg(r#"<path d="M0,0 C2,5 8,5 10,0 L10,-5 L0,-5 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > 0.0);
}

#[test]
fn SvgImport__NoShapesIsSilent() {
    let e = import_file("noshapes.svg", svg(r#"<defs><rect x="0" y="0" width="1" height="1"/></defs>"#), "");
    assert!(e.messages().is_empty());
}

#[test]
fn SvgImport__EntityReferencesInAttributeValueDecodedWithoutCorruptingParse() {
    // decodeEntities' 5 named-entity branches are otherwise never exercised
    // (no existing fixture contains a literal '&'). `id` isn't read for
    // geometry, so the only observable effect is that decoding correctly
    // advances past each multi-character escape without leaving stray
    // bytes that would desync the following attributes' quote parsing --
    // if it did, the width/height attributes below would misparse and the
    // area would come out wrong (or parsing would throw).
    let e = import_file(
        "entities.svg",
        svg(r#"<rect id="a&amp;b&lt;c&gt;d&quot;e&apos;f" x="0" y="0" width="4" height="3"/>"#),
        "",
    );
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn SvgImport__CommentCdataPrologAndDoctypeAreSkipped() {
    // Exercises all 4 of parseElement's non-element skip branches in one
    // fixture: XML prolog (`<?xml...?>`), DOCTYPE (`<!DOCTYPE...>`), a
    // comment, and a CDATA section -- none of which should become a child
    // node or otherwise disturb finding the real <rect>.
    let e = import_file(
        "skips.svg",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg xmlns="http://www.w3.org/2000/svg">
<!-- a comment -->
<![CDATA[ignored data]]>
<rect x="0" y="0" width="4" height="3"/>
</svg>
"#,
        "",
    );
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn SvgImport__TransformMatrixIsApplied() {
    let e = import_file(
        "matrix.svg",
        svg(r#"
        <g transform="matrix(2,0,0,2,5,0)"><rect x="0" y="0" width="4" height="3"/></g>
    "#),
        "",
    );
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 48.0, 1e-6); // 2x scale in both axes -> 4x area
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 5.0, 1e-6);
    assert_near!(bounds.max.x, 13.0, 1e-6);
}

#[test]
fn SvgImport__TransformScaleWithSeparateXyIsApplied() {
    let e = import_file(
        "scale.svg",
        svg(r#"
        <g transform="scale(2,3)"><rect x="0" y="0" width="4" height="3"/></g>
    "#),
        "",
    );
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 72.0, 1e-6); // 2x * 3x -> 6x area
}

#[test]
fn SvgImport__TransformRotateAboutOriginIsApplied() {
    let e = import_file(
        "rotate.svg",
        svg(r#"
        <g transform="rotate(90)"><rect x="0" y="0" width="4" height="3"/></g>
    "#),
        "",
    );
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6); // rotation preserves area
    let bounds = e.bodies[0].flat().bounds();
    // Unrotated (just Y-flipped) bounds would be x in [0,4], y in [-3,0];
    // a 90-degree rotation must move the box away from that.
    assert_near!(bounds.min.x, -3.0, 1e-6);
    assert_near!(bounds.max.x, 0.0, 1e-6);
    assert_near!(bounds.min.y, -4.0, 1e-6);
    assert_near!(bounds.max.y, 0.0, 1e-6);
}

#[test]
fn SvgImport__HorizontalAndVerticalLineCommands() {
    let e = import_file("hv.svg", svg(r#"<path d="M0,0 H4 V3 H0 Z"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn SvgImport__SmoothCubicCommandFollowsCubic() {
    let e = import_file("smoothcubic.svg", svg(r#"<path d="M0,0 C1,4 3,4 4,0 S7,-4 8,0 L8,-6 L0,-6 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > 0.0);
}

#[test]
fn SvgImport__SmoothQuadraticCommandFollowsQuadratic() {
    let e = import_file("smoothquad.svg", svg(r#"<path d="M0,0 Q2,4 4,0 T8,0 L8,-4 L0,-4 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > 0.0);
}

#[test]
fn SvgImport__EllipticalArcCommand() {
    let e = import_file("arc.svg", svg(r#"<path d="M0,0 A5,5 0 0,1 10,0 L10,-10 L0,-10 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > 0.0);
}

#[test]
fn SvgImport__PolygonPointsAttribute() {
    let e = import_file("polygon.svg", svg(r#"<polygon points="0,0 4,0 4,3 0,3"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

// A polyline is a line, never filled: OpenSCAD draws its stroke (width 1
// by default, butt caps, mitred joins) -- a 4.5 x 4 C shape, area 11.
#[test]
fn SvgImport__PolylineIsDrawnAsItsStroke() {
    let e = import_file("polyline.svg", svg(r#"<polyline points="0,0 4,0 4,3 0,3"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 11.0, 1e-6);
}

// Not skipped, as OpenSCAD reads it: the stray "x" is the number 0, which
// shifts every pair after it -- (0,0) (0,4) (0,4) (3,0), a triangle of 6.
#[test]
fn SvgImport__StrayCharacterInPointsListReadsAsZero() {
    let e = import_file("straypoints.svg", svg(r#"<polygon points="0,0 x 4,0 4,3 0,3"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 6.0, 1e-6);
}

#[test]
fn SvgImport__StrayCharacterInPathDataIsSkipped() {
    let e = import_file("straypath.svg", svg(r#"<path d="M0,0 L4,0 @ L4,3 L0,3 Z"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn SvgImport__TransformNumberWithExponentIsParsed() {
    // parseNumberList's own scientific-notation branch (used while parsing
    // a transform="translate(...)" argument list), distinct from
    // tokenizePath's separate copy of the same logic for path `d` data.
    let e = import_file(
        "exponent_transform.svg",
        svg(r#"
        <g transform="translate(1e1,0)"><rect x="0" y="0" width="4" height="3"/></g>
    "#),
        "",
    );
    assert!(e.bodies[0].section.is_some());
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 10.0, 1e-6);
}

#[test]
fn SvgImport__PathNumberWithExponentIsParsed() {
    // tokenizePath's own scientific-notation branch, for numbers inside a
    // path `d` attribute rather than a transform argument list.
    let e = import_file("exponent_path.svg", svg(r#"<path d="M0,0 L4e0,0 L4,3 L0,3 Z"/>"#), "");
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 12.0, 1e-6);
}

#[test]
fn SvgImport__EllipticalArcWithOutOfRangeRadiiIsScaledUp() {
    // arcPts' own radius-correction branch (SVG spec: if the requested
    // rx/ry are too small to span the chord between the two endpoints at
    // all, both are scaled up by the same factor until they just barely
    // can) -- the other arc test's radii were already large enough to
    // never hit this path.
    let e = import_file("arc_scaled.svg", svg(r#"<path d="M0,0 A1,1 0 0,1 10,0 L10,-10 L0,-10 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(e.bodies[0].flat().area() > 0.0);
}

#[test]
fn SvgImport__MultipleSubpathsInOnePathProduceMultipleContours() {
    // parsePathD's "M after an already-open contour" branch: a second `M`
    // closes off the first subpath (pushing it onto `contours`) before
    // starting a new one, distinct from an explicit `Z`.
    let e = import_file("multisubpath.svg", svg(r#"<path d="M0,0 L4,0 L4,3 L0,3 Z M10,0 L14,0 L14,3 L10,3 Z"/>"#), "");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert_near!(e.bodies[0].flat().area(), 24.0, 1e-6); // two disjoint 4x3 squares
}

// -- dxf_dim() / dxf_cross() ----------------------------------------------
//
// Every expectation below was produced by running the identical script and
// the identical .dxf through OpenSCAD 2026.02.01 -- all sixteen cases,
// warnings included, came back byte-identical.
//
// Paths go into the script via generic_string(), like every other test in
// this file: a Windows path's backslashes are escape characters inside a
// .scad string literal, so path.string() mangles the filename and every one
// of these fails on Windows CI while passing everywhere else.

// Group-code pairs, one per line, exactly as a DXF stores them.
const DIM_DXF: &str = concat!(
    "0\nSECTION\n2\nENTITIES\n",
    // type 0 (rotated), angle 0, coords[3]->coords[4] spans 25 in x
    "0\nDIMENSION\n8\ndims\n1\nwidth\n70\n0\n50\n0\n10\n0\n20\n0\n13\n0\n23\n0\n14\n25\n24\n0\n",
    // type 0 at 90 degrees, spanning 40 in y
    "0\nDIMENSION\n8\ndims\n1\nheight\n70\n0\n50\n90\n10\n0\n20\n0\n13\n0\n23\n0\n14\n0\n24\n40\n",
    // type 1 (aligned): a 3-4-5 triangle
    "0\nDIMENSION\n8\ndims\n1\ndiag\n70\n1\n13\n0\n23\n0\n14\n3\n24\n4\n",
    // type 4 (radius): coords[5] - coords[0], a 6-8-10 triangle
    "0\nDIMENSION\n8\ndims\n1\nrad\n70\n4\n10\n0\n20\n0\n15\n6\n25\n8\n",
    // type 6 (ordinate), no bit 64 -> the y of coords[3]
    "0\nDIMENSION\n8\ndims\n1\nord\n70\n6\n13\n7\n23\n9\n",
    // ...and with bit 64 set -> the x instead
    "0\nDIMENSION\n8\ndims\n1\nordx\n70\n70\n13\n7\n23\n9\n",
    // type 2 (angular): a quarter turn
    "0\nDIMENSION\n8\ndims\n1\nang\n70\n2\n10\n1\n20\n0\n15\n0\n25\n0\n13\n0\n23\n0\n14\n0\n24\n1\n",
    // a cross: two LINEs meeting at (10, 20)
    "0\nLINE\n8\ncross\n10\n0\n20\n20\n11\n20\n21\n20\n0\nLINE\n8\ncross\n10\n10\n20\n0\n11\n10\n21\n40\n",
    // two parallel LINEs, which have no crossing point
    "0\nLINE\n8\npar\n10\n0\n20\n0\n11\n10\n21\n0\n0\nLINE\n8\npar\n10\n0\n20\n5\n11\n10\n21\n5\n",
    // an outline: two LINEs joined end to end cross mid-way, but form one path
    "0\nLINE\n8\noutline\n10\n0\n20\n0\n11\n10\n21\n10\n0\nLINE\n8\noutline\n10\n10\n20\n10\n11\n0\n21\n10\n0\nLINE\n\
        8\noutline\n10\n0\n20\n10\n11\n10\n21\n0\n",
    // a LINE closed by an ARC (centre (0,0), r 10, 0..90 degrees): a path too
    "0\nLINE\n8\narc\n10\n10\n20\n0\n11\n0\n21\n10\n0\nARC\n8\narc\n10\n0\n20\n0\n40\n10\n50\n0\n51\n90\n0\nLINE\n8\n\
        arc\n10\n0\n20\n0\n11\n10\n21\n10\n0\nENDSEC\n0\nEOF\n",
);

fn dim_of(call: &str) -> f64 {
    let (_, mut ev) = logged_ev();
    as_num(ev_expr(call, &mut ev))
}

#[test]
fn DxfDim__ReadsEachDimensionType() {
    let path = &temp_path("dims.dxf");
    std::fs::write(path, DIM_DXF).unwrap();
    let f = &format!("file=\"{path}\", layer=\"dims\"");
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"width\")")), 25.0, 1e-9);
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"height\")")), 40.0, 1e-9);
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"diag\")")), 5.0, 1e-9); // aligned
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"rad\")")), 10.0, 1e-9); // radius
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"ord\")")), 9.0, 1e-9); // ordinate y
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"ordx\")")), 7.0, 1e-9); // ordinate x
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"ang\")")), 90.0, 1e-9); // angular
    std::fs::remove_file(path).unwrap();
}

#[test]
fn DxfDim__ScaleAndOriginApply() {
    let path = &temp_path("dims_scale.dxf");
    std::fs::write(path, DIM_DXF).unwrap();
    let f = &format!("file=\"{path}\", layer=\"dims\"");
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"width\", scale=2)")), 50.0, 1e-9);
    // origin shifts positions but not the distance between two of them.
    assert_near!(dim_of(&format!("dxf_dim({f}, name=\"width\", origin=[5,5])")), 25.0, 1e-9);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn DxfDim__NameAndLayerFilter() {
    let path = &temp_path("dims_filter.dxf");
    std::fs::write(path, DIM_DXF).unwrap();
    // No name given -> the first dimension on that layer.
    assert_near!(dim_of(&format!("dxf_dim(file=\"{path}\", layer=\"dims\")")), 25.0, 1e-9);
    // No layer given -> any layer.
    assert_near!(dim_of(&format!("dxf_dim(file=\"{path}\", name=\"diag\")")), 5.0, 1e-9);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn DxfDim__MissingDimensionAndMissingFileWarn() {
    let path = temp_path("dims_missing.dxf");
    std::fs::write(&path, DIM_DXF).unwrap();
    let (log, mut ev) = logged_ev();
    assert!(is_undef(ev_expr(&format!("dxf_dim(file=\"{path}\", layer=\"dims\", name=\"nope\")"), &mut ev)));
    assert!(log.last().contains("Can't find dimension 'nope'"));

    assert!(is_undef(ev_expr("dxf_dim(file=\"definitely_not_here.dxf\", name=\"x\")", &mut ev)));
    assert!(log.last().contains("Can't open DXF file"));
    std::fs::remove_file(path).unwrap();
}

// A group code that is not an integer stops OpenSCAD's reader with a warning,
// losing the entity it was in (RC1: both dimensions below are not found).
#[test]
fn DxfDim__IllegalGroupCodeStopsReading() {
    let path = temp_path("dims_illegal.dxf");
    let width = "0\nDIMENSION\n8\ndims\n1\nwidth\n70\n0\n50\n0\n13\n0\n23\n0\n14\n25\n24\n0\n";
    let height = "0\nDIMENSION\n8\ndims\n1\nheight\n70\n0\n50\n90\n13\n0\n23\n0\n14\n0\n24\n40\n";
    let text = format!("0\nSECTION\n2\nENTITIES\n{width}xx\nJUNK\n{height}0\nENDSEC\n0\nEOF\n");
    std::fs::write(&path, text).unwrap();
    for name in ["width", "height"] {
        let (log, mut ev) = logged_ev();
        assert!(is_undef(ev_expr(&format!("dxf_dim(file=\"{path}\", name=\"{name}\")"), &mut ev)));
        let log = log.all();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0], format!("WARNING: Illegal ID 'xx' in `{path}'"));
        assert!(log[1].contains(&format!("Can't find dimension '{name}'")));
    }
    std::fs::remove_file(path).unwrap();
}

/// As OpenSCAD 2026.11-RC1: warned about, and what was read before stays.
#[test]
fn BcovDxfDim__AnIllegalValueWarnsAndIsPassedOver() {
    let path = temp_path("d.dxf");
    for (code, value) in
        [(14, "1e999"), (14, "1e-400"), (23, "abc"), (40, "7x"), (41, ""), (70, "1e999"), (70, "1.0")]
    {
        let entity = "0\nDIMENSION\n8\n0\n70\n1\n13\n0\n23\n0\n14\n3\n24\n4\n";
        std::fs::write(&path, dxf_file(&format!("{entity}{code}\n{value}\n"))).unwrap();
        let log = eval_src(&format!("echo(dxf_dim(\"{path}\"));")).messages();
        assert_eq!(log, [format!("WARNING: Illegal value '{value}'in `{path}'"), "ECHO: 5".into()]);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn DxfCross__FindsTheCrossingPoint() {
    let path = temp_path("cross.dxf");
    std::fs::write(&path, DIM_DXF).unwrap();
    let xy = region(&format!("dxf_cross(file=\"{path}\", layer=\"cross\")"));
    assert_eq!(xy.len(), 2);
    assert_near!(as_num(&xy[0]), 10.0, 1e-9);
    assert_near!(as_num(&xy[1]), 20.0, 1e-9);

    // origin shifts the answer with the geometry.
    let xy = region(&format!("dxf_cross(file=\"{path}\", layer=\"cross\", origin=[5,5])"));
    assert_near!(as_num(&xy[0]), 5.0, 1e-9);
    assert_near!(as_num(&xy[1]), 15.0, 1e-9);
    std::fs::remove_file(path).unwrap();
}

/// dxf_cross() of one layer, and the last message.
fn cross_on_layer(layer: &str) -> (Value, String) {
    let path = temp_path("cross_layer.dxf");
    std::fs::write(&path, DIM_DXF).unwrap();
    let (log, mut ev) = logged_ev();
    let v = ev_expr(&format!("dxf_cross(file=\"{path}\", layer=\"{layer}\")"), &mut ev);
    std::fs::remove_file(path).unwrap();
    (v, log.last())
}

// The reference counts only 2-point paths: a LINE sharing an end with
// another LINE or an ARC belongs to an outline and is no stroke of a cross,
// even where two such lines do intersect. Checked against OpenSCAD
// 2026.02.01 on example009.dxf's fan_top layer.
#[test]
fn DxfCross__LinesJoinedIntoAPathAreNoCross() {
    for layer in ["outline", "arc"] {
        let (v, said) = cross_on_layer(layer);
        assert!(v.is_undef());
        assert!(said.contains("Can't find cross"));
    }
}

#[test]
fn DxfCross__ParallelOrTooFewLinesWarns() {
    let (v, said) = cross_on_layer("par");
    assert!(v.is_undef());
    assert!(said.contains("Can't find cross"));

    let (v, said) = cross_on_layer("dims");
    assert!(v.is_undef());
    assert!(said.contains("Can't find cross"));
}

// --- SVG id=/class= filters ------------------------------------------------
//
// Upstream OpenSCAD filters an SVG import by `id`. `class` is this port's own
// addition (`supported_feature("svg-class")`), because a class is how a
// drawing marks "every cut line" without naming each one.
//
// `layer` selects an Inkscape layer, as upstream does; see SvgParity below.

const FILTER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"
     width="100" height="100" viewBox="0 0 100 100">
  <g id="grp" transform="translate(10,0)">
    <rect id="inner" class="cut outline" x="0" y="0" width="20" height="10"/>
  </g>
  <rect id="other" class="outline" x="50" y="50" width="10" height="10"/>
</svg>"#;

/// How many outlines the drawing gives as a value.
fn contour_count(args: &str) -> usize {
    contour_count_logged(FILTER_SVG, args).0
}
fn contour_count_logged(content: &str, args: &str) -> (usize, Vec<String>) {
    let path = &temp_path("filter.svg");
    std::fs::write(path, content).unwrap();
    let (log, mut ev) = logged_ev();
    let count = as_list(ev_expr(&format!("import(\"{path}\"{args})"), &mut ev)).len();
    std::fs::remove_file(path).unwrap();
    (count, log.all())
}

#[test]
fn SvgFilter__NoFilterImportsEverything() {
    assert_eq!(contour_count(""), 2);
}

#[test]
fn SvgFilter__IdSelectsOneElement() {
    assert_eq!(contour_count(", id=\"inner\""), 1);
    assert_eq!(contour_count(", id=\"other\""), 1);
}

#[test]
fn SvgFilter__IdOnAGroupTakesItsContents() {
    assert_eq!(contour_count(", id=\"grp\""), 1);
}

#[test]
fn SvgFilter__ClassIsListMembershipNotEquality() {
    // class="cut outline" is matched by either name on its own.
    assert_eq!(contour_count(", class=\"cut\""), 1);
    assert_eq!(contour_count(", class=\"outline\""), 2);
    // A prefix of a real class must not match.
    assert_eq!(contour_count(", class=\"out\""), 0);
}

#[test]
fn SvgFilter__AnEnclosingTransformStillApplies() {
    // The selected rect sits inside translate(10,0). Picking it must not move it back to the origin:
    // it has to land where it does in the drawing, or a filtered import cannot be put together with
    // an unfiltered one.
    let path = &temp_path("filter_xf.svg");
    std::fs::write(path, FILTER_SVG).unwrap();
    let region = region(&format!("import(\"{path}\", id=\"inner\")"));
    std::fs::remove_file(path).unwrap();
    assert_eq!(region.len(), 1);
    let pts = as_list(&region[0]);
    assert_eq!(pts.len(), 4);
    let minx = pts.iter().map(|p| as_num(&as_list(p)[0])).fold(1e9, f64::min);
    // x = 10 on a unitless 100-unit page, which OpenSCAD reads at 72 dpi (to within the fill's 1e-8
    // grid).
    assert_near!(minx, 10.0 * 25.4 / 72.0, 1e-7);
}

#[test]
fn SvgFilter__AMissImportsNothingAndWarns() {
    // Emphatically not a fall-back to the whole drawing: a cut layer that quietly became every layer
    // is the worst answer available.
    let (count, log) = contour_count_logged(FILTER_SVG, ", id=\"nosuch\"");
    assert_eq!(count, 0);
    assert!(log.last().unwrap().contains("did not match anything"));
}

#[test]
fn SvgImport__ABitmapOnlyDrawingWarnsWhyItImportsNothing() {
    // A picture saved as SVG -- one <image>, no shapes -- imports nothing, in OpenSCAD too, which
    // says nothing about why.
    let page = format!(r#"{SVG} width="10mm" height="10mm" viewBox="0 0 10 10">"#);
    let image = r#"<image width="8" height="8" href="data:image/png;base64,AAAA"/>"#;
    let picture = format!(r#"{page}<g transform="translate(1,1)">{image}</g></svg>"#);
    let (count, log) = contour_count_logged(&picture, "");
    assert_eq!(count, 0);
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("only a bitmap <image>"));

    // A bitmap traced over, beside its paths, is an ordinary drawing.
    let traced = format!(r#"{page}{image}<rect width="4" height="4"/></svg>"#);
    let (count, log) = contour_count_logged(&traced, "");
    assert_eq!(count, 1);
    assert!(log.is_empty());
}

#[test]
fn SvgFilter__IdAndClassTogetherMatchEither() {
    assert_eq!(contour_count(", id=\"other\", class=\"cut\""), 2);
}

// SVG placement as OpenSCAD 2026.02.01 does it: page units to mm, the
// viewBox under preserveAspectRatio, Y flipped about the page height (or
// about the drawing's centre with center=true). Bounds read off the
// reference's own export for each document, with and without center.
#[test]
fn SvgPlacement__MatchesTheReference() {
    // (attributes of the page, content, center, bounds)
    let cases = [
        (
            r#"width="100" height="100" viewBox="0 0 100 100""#,
            r#"<rect x="0" y="0" width="10" height="10"/><rect x="20" y="50" width="30" height="5"/>"#,
            false,
            [0.0, 15.875, 17.639, 35.278],
        ),
        (
            r#"width="100" height="100" viewBox="0 0 100 100""#,
            r#"<rect x="0" y="0" width="10" height="10"/><rect x="20" y="50" width="30" height="5"/>"#,
            true,
            [-8.819, -9.701, 8.819, 9.701],
        ),
        (
            r#"width="50mm" height="20mm" viewBox="10 5 200 40""#,
            r#"<rect x="10" y="5" width="20" height="10"/><rect x="92" y="17" width="16" height="16"/>"#,
            false,
            [0.0, 5.5, 24.5, 12.5],
        ),
        (
            r#"width="4in" height="2in" viewBox="0 0 100 100" preserveAspectRatio="xMaxYMin meet""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            false,
            [50.8, 0.0, 101.6, 50.8],
        ),
        (
            r#"width="4in" height="2in" viewBox="0 0 100 100" preserveAspectRatio="xMaxYMin meet""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            true,
            [-25.4, -25.4, 25.4, 25.4],
        ),
        (
            r#"width="300px" height="150px""#,
            r#"<rect x="10" y="10" width="30" height="20"/>"#,
            false,
            [10.0, 9.688, 40.0, 29.688],
        ),
        (
            r#"viewBox="0 0 200 100""#,
            r#"<rect x="0" y="0" width="200" height="100"/>"#,
            false,
            [0.0, 0.0, 70.556, 35.278],
        ),
        (
            r#"viewBox="0 0 200 100""#,
            r#"<rect x="0" y="0" width="200" height="100"/>"#,
            true,
            [-35.278, -17.639, 35.278, 17.639],
        ),
        // A percentage is of the viewBox at the import dpi; em and ex are
        // the viewBox size whatever the number; an unknown unit is no
        // length at all, so the viewBox size (at 72 dpi) stands in.
        (
            r#"width="50%" height="50%" viewBox="0 0 100 100""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            false,
            [0.0, 0.0, 17.639, 17.639],
        ),
        (
            r#"width="3em" height="3ex" viewBox="0 0 100 100""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            false,
            [0.0, 0.0, 100.0, 100.0],
        ),
        (
            r#"width="10furlongs" height="100mm" viewBox="0 0 100 100""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            false,
            [0.0, 32.361, 35.278, 67.639],
        ),
        // A malformed preserveAspectRatio is the default, xMidYMid meet.
        (
            r#"width="200mm" height="100mm" viewBox="0 0 100 100" preserveAspectRatio="xMinYMin bogus""#,
            r#"<rect x="0" y="0" width="100" height="100"/>"#,
            false,
            [50.0, 0.0, 150.0, 100.0],
        ),
    ];
    for (attributes, body, center, bounds) in cases {
        let (lo, hi) = bounds_of(&format!("{SVG} {attributes}>{body}</svg>"), 72.0, center);
        assert_near!(lo[0], bounds[0], 1e-3);
        assert_near!(lo[1], bounds[1], 1e-3);
        assert_near!(hi[0], bounds[2], 1e-3);
        assert_near!(hi[1], bounds[3], 1e-3);
    }
}
fn bounds_of(text: &str, dpi: f64, center: bool) -> ([f64; 2], [f64; 2]) {
    let options = SvgOptions { dpi, center, ..Default::default() };
    let svg = load_text(|path| load_svg(path, &options), "place.svg", text);
    let (mut lo, mut hi) = ([1e18; 2], [-1e18; 2]);
    for p in svg.contours.iter().flatten() {
        lo = [p.x.min(lo[0]), p.y.min(lo[1])];
        hi = [p.x.max(hi[0]), p.y.max(hi[1])];
    }
    (lo, hi)
}

#[test]
fn SvgPlacement__DpiScalesUnitlessLengths() {
    let rects = r#"<rect x="0" y="0" width="10" height="10"/><rect x="20" y="50" width="30" height="5"/>"#;
    let text = format!(r#"{SVG} width="100" height="100" viewBox="0 0 100 100">{rects}</svg>"#);
    assert_near!(bounds_of(&text, 96.0, false).1[1], 26.458, 1e-3);
}

// -- parity with OpenSCAD 2026.02.01 -----------------------------------------
//
// Each case is a 100 mm page of 100 user units, imported with `args`; the
// area, vertex count and bounds are the reference binary's own (its SVG
// export of the same import). Every one of these was wrong before the
// libsvg port.

const PARITY_HEADER: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg" "#,
    r#"xmlns:xlink="http://www.w3.org/1999/xlink" "#,
    r#"xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" "#,
    r#"width="100mm" height="100mm" viewBox="0 0 100 100">"#
);

const LAYERS: &str = concat!(
    r#"<g inkscape:groupmode="layer" inkscape:label="outer"><rect id="a" x="0" y="0" width="10" height="10"/>"#,
    r#"<g inkscape:groupmode="layer" inkscape:label="inner" style="display:none">"#,
    r#"<rect id="b" x="20" y="0" width="10" height="5"/></g></g>"#
);

fn parity_import(name: &str, body: &str, args: &str) -> Evaluated {
    import_file(&format!("parity_{name}.svg"), format!("{PARITY_HEADER}{body}</svg>"), args)
}

#[test]
fn SvgParity__MatchesTheReference() {
    // (name, content, arguments, area, corners, bounds)
    let cases = [
        // Separate elements union; one path's overlapping subpaths cancel.
        (
            "union",
            r#"<rect x="10" y="10" width="20" height="20"/><rect x="20" y="20" width="20" height="20"/>"#,
            "",
            700.0,
            8,
            [10.0, 60.0, 40.0, 90.0],
        ),
        ("xor", r#"<path d="M10 10 h20 v20 h-20 z M 20 20 h20 v20 h-20 z"/>"#, "", 600.0, 12, [10.0, 60.0, 40.0, 90.0]),
        // A child's transform applies before its parent's.
        (
            "nested",
            concat!(
                r#"<g transform="translate(10,5) scale(2,1)"><g transform="rotate(30, 5, 5)">"#,
                r#"<rect x="0" y="0" width="10" height="5"/></g></g>"#
            ),
            "",
            100.0,
            4,
            [11.3397, 87.5, 33.6603, 96.8301],
        ),
        (
            "display",
            concat!(
                r#"<g style="display:none"><rect x="0" y="0" width="10" height="10"/></g>"#,
                r#"<rect display="none" x="40" y="0" width="10" height="10"/>"#,
                r#"<rect style="display : none" x="60" y="0" width="10" height="10"/>"#,
                r#"<rect x="80" y="0" width="10" height="10"/>"#
            ),
            "",
            100.0,
            4,
            [80.0, 90.0, 90.0, 100.0],
        ),
        // Only a <defs> shape can be used; x/y apply after its own transform.
        (
            "use",
            concat!(
                r#"<defs><g id="gg" transform="translate(5,0)"><rect x="0" y="0" width="10" height="10"/></g>"#,
                r#"</defs>"#,
                r##"<use xlink:href="#gg" x="50" y="20"/><rect id="r" x="0" y="0" width="5" height="5"/>"##,
                r##"<use xlink:href="#r" x="20" y="20"/>"##
            ),
            "",
            125.0,
            8,
            [0.0, 70.0, 65.0, 100.0],
        ),
        ("layer", LAYERS, r#", layer="outer""#, 100.0, 4, [0.0, 90.0, 10.0, 100.0]),
        // An id selects even under a hidden layer; the layer restricts it.
        ("layer_id", LAYERS, r#", id="b", layer="outer""#, 50.0, 4, [20.0, 95.0, 30.0, 100.0]),
        // Lines are strokes: width, caps and joins.
        (
            "stroke",
            concat!(
                r#"<line x1="10" y1="10" x2="30" y2="10" style="stroke-width:4;stroke-linecap:square"/>"#,
                r#"<polyline points="50,10 70,10 70,30" stroke-width="2" stroke-linejoin="round"/>"#
            ),
            "",
            175.783,
            23,
            [8.0, 70.0, 71.0, 92.0],
        ),
        // An open subpath is stroked -- unless the path closed one before it.
        (
            "open_path",
            r#"<path d="M10 10 L 30 10 L 30 30"/><path d="M50 10 L 70 10 L 70 30 Z M 80 10 L 90 10"/>"#,
            "",
            240.0,
            9,
            [10.0, 70.0, 70.0, 90.5],
        ),
        // Curves split by $fn/$fa/$fs: circles at least 40, beziers 20.
        ("circle", r#"<circle cx="50" cy="50" r="10"/>"#, "", 312.871, 40, [40.0, 40.0, 60.0, 60.0]),
        ("circle_fn", r#"<circle cx="50" cy="50" r="10"/>"#, ", $fn=50", 313.334, 50, [40.0197, 40.0, 59.9803, 60.0]),
        ("cubic", r#"<path d="M 10 10 C 20 0 40 0 50 10 Z"/>"#, "", 209.375, 21, [10.0, 90.0, 50.0, 97.5]),
        ("cubic_fn", r#"<path d="M 10 10 C 20 0 40 0 50 10 Z"/>"#, ", $fn=50", 209.9, 51, [10.0, 90.0, 50.0, 97.5]),
        (
            "arc_fa",
            r#"<path d="M 10 50 A 20 20 0 0 1 50 50 Z"/>"#,
            ", $fa=1, $fs=0.1",
            628.287,
            181,
            [10.0, 50.0, 50.0, 70.0],
        ),
        (
            "rounded_rect",
            r#"<rect x="10" y="10" width="40" height="20" rx="5"/>"#,
            "",
            778.141,
            40,
            [10.0, 70.0, 50.0, 90.0],
        ),
        // <svg:rect> is not a rect; <symbol> and <a> are see-through, and
        // <a>'s transform is ignored.
        (
            "tags",
            concat!(
                r#"<rect x="0" y="0" width="10" height="10"/><svg:rect x="20" y="0" width="10" height="10"/>"#,
                r#"<symbol><rect x="40" y="0" width="10" height="10"/></symbol><a transform="translate(50,50)">"#,
                r#"<rect x="60" y="0" width="10" height="10"/></a>"#
            ),
            "",
            300.0,
            12,
            [0.0, 90.0, 70.0, 100.0],
        ),
        // Character references, decimal and hex, decode before the path
        // data is read: both of these are spaces.
        ("charref", r#"<path d="M10&#32;10 h20&#x20;v20 h-20 z"/>"#, "", 400.0, 4, [10.0, 70.0, 30.0, 90.0]),
        // ... and to UTF-8 of every length, which an id= filter then matches.
        (
            "charref_utf8",
            concat!(
                r#"<rect id="caf&#233;&#x4E2D;&#x1F600;" x="0" y="0" width="10" height="10"/>"#,
                r#"<rect x="50" y="50" width="5" height="5"/>"#
            ),
            ", id=\"caf\u{e9}\u{4e2d}\u{1f600}\"",
            100.0,
            4,
            [0.0, 90.0, 10.0, 100.0],
        ),
        (
            "skew",
            concat!(
                r#"<rect transform="skewX(45)" x="0" y="0" width="10" height="10"/>"#,
                r#"<rect transform="skewY(45)" x="50" y="0" width="10" height="10"/>"#
            ),
            "",
            200.0,
            8,
            [0.0, 30.0, 60.0, 100.0],
        ),
        // "0.5.5" is two numbers; "200e" waits for its exponent, a '-' and all.
        ("dots", r#"<path d="M0.5.5 h10 v10 h-10 z"/>"#, "", 100.0, 4, [0.5, 89.5, 10.5, 99.5]),
        ("exponent", r#"<path d="M10 10 h200e-1 v20 h-200e-1 z"/>"#, "", 400.0, 4, [10.0, 70.0, 30.0, 90.0]),
        // Relative curves: c is the absolute "cubic" case above.
        ("rel_c", r#"<path d="M10 10 c 10 -10 30 -10 40 0 z"/>"#, "", 209.375, 21, [10.0, 90.0, 50.0, 97.5]),
        ("rel_s", r#"<path d="M10 10 s 30 -10 40 0 z"/>"#, "", 119.501, 21, [10.0, 90.0, 50.0, 94.4363]),
        ("rel_q", r#"<path d="M10 10 q 20 -10 40 0 z"/>"#, "", 133.0, 21, [10.0, 90.0, 50.0, 95.0]),
        // An open subpath ended by a moveto is stroked there.
        (
            "open_then_move",
            r#"<path d="M10 10 L 30 10 M 50 50 L 60 50 L 60 60 Z"/>"#,
            "",
            70.0,
            7,
            [10.0, 40.0, 60.0, 90.5],
        ),
        (
            "open_then_move_last",
            r#"<path d="M10 10 L 30 10 M 50 50 L 60 50 L 60 60"/>"#,
            "",
            40.0,
            10,
            [10.0, 40.0, 60.5, 90.5],
        ),
        // A shape inside a shape is drawn, without the outer one's transform.
        (
            "shape_in_shape",
            concat!(
                r#"<g transform="translate(20,0)">"#,
                r#"<rect transform="translate(5,0)" x="0" y="0" width="10" height="10">"#,
                r#"<rect x="50" y="50" width="5" height="5"/></rect></g>"#
            ),
            "",
            125.0,
            8,
            [25.0, 45.0, 75.0, 100.0],
        ),
    ];
    for (name, body, args, area, vertices, bounds) in cases {
        let e = parity_import(name, body, args);
        assert_eq!(e.bodies.len(), 1, "{name}");
        assert!(e.bodies[0].section.is_some(), "{name}");
        let s = e.bodies[0].flat();
        assert!((s.area() - area).abs() <= 1e-5 * area, "{name}: {}", s.area()); // the reference printed 6 digits
        assert_eq!(s.polygons().iter().map(Vec::len).sum::<usize>(), vertices, "{name}");
        let b = s.bounds();
        assert_near!(b.min.x, bounds[0], 1e-3);
        assert_near!(b.min.y, bounds[1], 1e-3);
        assert_near!(b.max.x, bounds[2], 1e-3);
        assert_near!(b.max.y, bounds[3], 1e-3);
    }
}

#[test]
fn SvgParity__IdOutsideTheLayerIsAMiss() {
    let e = parity_import("layer_miss", LAYERS, r#", id="a", layer="inner""#);
    assert!(section_of(&e).is_empty());
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains(r#"import() filter id = "a", layer = "inner" did not match anything"#));
}

// Below 0.001 is refused with a warning and read at 72 dpi. (OpenSCAD's own
// message says "giving" and prints its default as "undef"; ours does not.)
#[test]
fn SvgParity__TinyDpiWarnsAndUsesTheDefault() {
    let e = parity_import("dpi", r#"<rect x="0" y="0" width="10" height="10"/>"#, ", dpi=0.0001");
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("Invalid dpi value given, using default of 72 dpi"));
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].flat().area(), 100.0, 1e-6);
}

// An arc with a zero radius is a straight line, as the SVG spec has it.
// A deliberate departure: libsvg divides by zero there, and OpenSCAD draws
// the arc's end at the origin instead.
#[test]
fn SvgImport__ArcWithAZeroRadiusIsAStraightLine() {
    let e = parity_import("arc_r0", r#"<path d="M 10 50 A 0 20 0 0 1 50 50 L 30 80 Z"/>"#, "");
    assert_eq!(e.bodies.len(), 1);
    let s = e.bodies[0].flat();
    assert_near!(s.area(), 600.0, 1e-9); // the triangle (10,50) (50,50) (30,80)
    assert_eq!(s.num_vert(), 3);
    let b = s.bounds();
    assert_near!(b.min.x, 10.0, 1e-9);
    assert_near!(b.min.y, 20.0, 1e-9);
    assert_near!(b.max.x, 50.0, 1e-9);
    assert_near!(b.max.y, 50.0, 1e-9);
}

// -- import() arguments, checked against OpenSCAD 2026.11-RC1 -----------------

// Two unit-ish squares: 4x3 at the origin on layer "5", 1x1 at (10,10) on
// layer "other".
const TWO_LAYER_DXF: &str =
    "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n5\n90\n4\n70\n1\n10\n0.0\n20\n0.0\n10\n4.0\n20\n0.0\n10\n4.0\n20\n\
        3.0\n10\n0.0\n20\n3.0\n0\nLWPOLYLINE\n8\nother\n90\n4\n70\n1\n10\n10.0\n20\n10.0\n10\n11.0\n20\n10.0\n10\n\
        11.0\n20\n11.0\n10\n10.0\n20\n11.0\n0\nENDSEC\n0\nEOF\n";

#[test]
fn DxfImport__ANumericLayerMatchesItsText() {
    let e = import_file("numeric_layer.dxf", TWO_LAYER_DXF, ", layer=5");
    assert!(e.messages().is_empty());
    assert_near!(section_of(&e).area(), 12.0, 1e-9);
}

#[test]
fn DxfImport__LayernameIsDeprecatedButStillFilters() {
    let e = import_file("layername.dxf", TWO_LAYER_DXF, ", layername=\"other\"");
    let log = e.messages();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0], "DEPRECATED: layername= is deprecated. Please use layer=");
    assert_near!(section_of(&e).area(), 1.0, 1e-9);
    assert_near!(section_of(&e).bounds().min.x, 10.0, 1e-9);
}

#[test]
fn DxfImport__CenterCentresTheWholeDrawingOnItsBoundingBox() {
    let r = drawn(TWO_LAYER_DXF, ", center=true");
    assert_near!(r.area(), 13.0, 1e-9);
    assert_near!(r.bounds().min.x, -5.5, 1e-9);
    assert_near!(r.bounds().min.y, -5.5, 1e-9);
    assert_near!(r.bounds().max.x, 5.5, 1e-9);
    assert_near!(r.bounds().max.y, 5.5, 1e-9);
}

// A unitless page is in pixels at the import's dpi: 100 px at 144 dpi is
// 17.639 mm, so the 10 px square is 1.764 mm a side.
#[test]
fn SvgImport__DpiScalesAUnitlessPage() {
    let rect = r#"<rect x="0" y="0" width="10" height="10"/>"#;
    let text = format!(r#"{SVG} width="100" height="100" viewBox="0 0 100 100">{rect}</svg>"#);
    let e = import_file("dpi.svg", text, ", dpi=144");
    assert!(e.messages().is_empty());
    let side = 10.0 * 25.4 / 144.0;
    assert_near!(section_of(&e).area(), side * side, 1e-6);
    assert_near!(section_of(&e).bounds().min.y, 9.0 * side, 1e-6);
    assert_near!(section_of(&e).bounds().max.y, 10.0 * side, 1e-6);
}

// A file that cannot be read fails that import alone, as OpenSCAD's does.
// (OpenSCAD words it "Error parsing file"; we say why.)
#[test]
fn SvgImport__AnUnreadableFileFailsWithoutStoppingTheScript() {
    let dir = temp_path("a_directory.svg");
    std::fs::create_dir(&dir).unwrap();
    let err = import_failure(&format!("import(\"{dir}\");"));
    std::fs::remove_dir(&dir).unwrap();
    assert!(err.starts_with("ERROR: "));
    assert!(err.contains(&dir));
}

// The expression form takes $fn from its own arguments.
#[test]
fn SvgImport__ExpressionFormTakesFnFromItsArguments() {
    let path = &temp_path("circle_expr.svg");
    let circle = r#"<circle cx="50" cy="50" r="10"/>"#;
    let text = format!(r#"{SVG} width="100mm" height="100mm" viewBox="0 0 100 100">{circle}</svg>"#);
    std::fs::write(path, text).unwrap();
    for segments in [50, 60] {
        let contours = region(&format!("import(\"{path}\", $fn={segments})"));
        assert_eq!(contours.len(), 1);
        assert_eq!(as_list(&contours[0]).len(), segments);
    }
    std::fs::remove_file(path).unwrap();
}

// Checked line for line against OpenSCAD 2026.11-RC1, warnings included.
#[test]
fn DxfDim__DiameterUnsupportedTypeBadOriginAndUnopenableFiles() {
    let path = temp_path("dims_more.dxf");
    let text = concat!(
        "0\nSECTION\n2\nENTITIES\n",
        // type 3 (diameter): the distance from point 0 to point 5
        "0\nDIMENSION\n8\nd\n1\ndia\n70\n3\n10\n1\n20\n2\n15\n4\n25\n6\n",
        // type 5 (angular 3-point) is not read
        "0\nDIMENSION\n8\nd\n1\nweird\n70\n5\n10\n0\n20\n0\n",
        "0\nLINE\n8\nc\n10\n0\n20\n0\n11\n10\n21\n10\n0\nLINE\n8\nc\n10\n0\n20\n10\n11\n10\n21\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    std::fs::write(&path, text).unwrap();
    let (log, mut ev) = logged_ev();
    assert_near!(as_num(ev_expr(&format!("dxf_dim(\"{path}\", name=\"dia\")"), &mut ev)), 5.0, 1e-9);
    assert!(log.all().is_empty());

    assert!(is_undef(ev_expr(&format!("dxf_dim(\"{path}\", name=\"weird\")"), &mut ev)));
    assert_eq!(log.all().len(), 1);
    let unsupported = format!("WARNING: Dimension 'weird' in '{path}', layer '' has unsupported type!");
    assert!(log.last().starts_with(&unsupported));

    // An origin that is not two numbers warns and is ignored.
    let dia = ev_expr(&format!("dxf_dim(\"{path}\", name=\"dia\", origin=[1,2,3])"), &mut ev);
    assert_near!(as_num(dia), 5.0, 1e-9);
    assert_eq!(log.all().len(), 2);
    assert!(log.last().starts_with("WARNING: dxf_dim(..., origin=[1, 2, 3]) could not be converted"));

    // A file that is not a string is named as its value.
    assert!(is_undef(ev_expr("dxf_dim(5, name=\"dia\")", &mut ev)));
    assert_eq!(log.all().len(), 3);
    assert!(log.last().starts_with("WARNING: Can't open DXF file '5'!"));

    assert!(is_undef(ev_expr("dxf_cross(\"definitely_not_here.dxf\")", &mut ev)));
    assert_eq!(log.all().len(), 4);
    assert!(log.last().starts_with("WARNING: Can't open DXF file 'definitely_not_here.dxf'!"));

    let xy = as_list(ev_expr(&format!("dxf_cross(\"{path}\", layer=\"c\")"), &mut ev));
    assert_eq!(xy.len(), 2);
    assert_near!(as_num(&xy[0]), 5.0, 1e-9);
    assert_near!(as_num(&xy[1]), 5.0, 1e-9);
    std::fs::remove_file(path).unwrap();
}
