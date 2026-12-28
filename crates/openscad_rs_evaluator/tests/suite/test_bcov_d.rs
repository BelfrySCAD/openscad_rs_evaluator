//! Odd corners of the file readers (DXF, SVG, meshes, surface(), dxf_dim(), ZIP) and of the choice and reading
//! of fonts. Those of the command line are in the CLI's own `tests/test_cli.rs`.

use crate::common::*;
use crate::test_import_export::{entry, load_error};
use crate::test_include_cache::alone;
use openscad_rs_evaluator::font_match::*;
use openscad_rs_evaluator::font_provider::{FontProvider, SystemFontProvider};
use openscad_rs_evaluator::import_dxf::load_dxf;
use openscad_rs_evaluator::import_mesh::load_stl;
use openscad_rs_evaluator::import_scene::{load_vrml, load_x3d};
use openscad_rs_evaluator::import_svg::{load_svg, SvgOptions};
use openscad_rs_evaluator::segments::Discretizer;
use openscad_rs_evaluator::text_metrics::{text_align_offset, TextMeasurement};
use openscad_rs_evaluator::zip_stored::*;
use std::collections::BTreeMap;

// A file in the temp directory for one test, removed with it.
struct TempFile(String);
impl TempFile {
    fn new(name: &str, bytes: impl AsRef<[u8]>) -> TempFile {
        let path = temp_path(name);
        std::fs::write(&path, bytes).unwrap();
        TempFile(path)
    }
}
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// What a script drew and printed.
#[derive(Default)]
struct Ran {
    area: f64,
    volume: f64,
    bodies: usize,
    /// [x0, y0, x1, y1] of the last flat shape.
    flat: [f64; 4],
    /// [x0, y0, z0, x1, y1, z1] of the last solid.
    solid: [f64; 6],
    log: Vec<String>,
}
impl Ran {
    fn logged(&self, s: &str) -> bool {
        any_contains(&self.log, s)
    }
}
fn run(code: &str) -> Ran {
    let e = eval_src(code);
    let mut r = Ran { bodies: e.bodies.len(), log: e.messages(), ..Default::default() };
    for b in &e.bodies {
        if let Some(s) = b.section.as_ref().filter(|s| !s.is_empty()) {
            r.area += s.area();
            let b = s.bounds();
            r.flat = [b.min.x, b.min.y, b.max.x, b.max.y];
        } else if let Some(s) = &b.body {
            r.volume += s.volume();
            let b = s.bounding_box();
            r.solid = [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z];
        }
    }
    r
}
// import()s a file holding `text`; `args` starts with a comma.
fn import_text(name: &str, text: &str, args: &str) -> Ran {
    let f = TempFile::new(name, text);
    run(&format!("import(\"{}\"{args});", f.0))
}
#[track_caller]
fn expect_box(r: &Ran, expected: [f64; 4], what: &str) {
    for (a, b) in r.flat.iter().zip(expected) {
        assert!((a - b).abs() <= 1e-3, "{what}: {:?} is not {expected:?}", r.flat);
    }
}
#[track_caller]
fn expect_area(r: &Ran, area: f64, tolerance: f64, what: &str) {
    assert!((r.area - area).abs() <= tolerance, "{what}: {} is not {area}: {:?}", r.area, r.log);
}

// -- DXF text ----------------------------------------------------------------

fn dxf(groups: &[(i32, &str)]) -> String {
    groups.iter().map(|(code, value)| format!("{code}\n{value}\n")).collect()
}
fn line(x0: &str, y0: &str, x1: &str, y1: &str) -> String {
    dxf(&[(0, "LINE"), (8, "0"), (10, x0), (20, y0), (11, x1), (21, y1)])
}
fn lines(all: &[[&str; 4]]) -> String {
    all.iter().map(|[x0, y0, x1, y1]| line(x0, y0, x1, y1)).collect()
}
// A 4x4 square at the origin, as four LINEs: area 16.
fn square() -> String {
    lines(&[["0", "0", "4", "0"], ["4", "0", "4", "4"], ["4", "4", "0", "4"], ["0", "4", "0", "0"]])
}
fn entities(body: &str) -> String {
    dxf(&[(0, "SECTION"), (2, "ENTITIES")]) + body + &dxf(&[(0, "ENDSEC"), (0, "EOF")])
}
// A DIMENSION from (1, 2) to (4, 6): 3 by 4, so 5 long.
fn named_dimension(flags: i32, layer: &str, name: &str) -> String {
    let flags = flags.to_string();
    dxf(&[(0, "DIMENSION"), (8, layer), (1, name), (70, &flags), (13, "1"), (23, "2"), (14, "4"), (24, "6")])
}
fn dimension(flags: i32) -> String {
    named_dimension(flags, "L", "n")
}

// -- DXF import --------------------------------------------------------------
// Every area, and every warning, is OpenSCAD 2026.11-RC1's for the same file.

#[test]
fn BcovDxfImport__EntitiesThatCannotBeDrawnLeaveTheRestAlone() {
    let cases = [
        ("x0 infinite", line("inf", "0", "1", "1")),
        ("y0 not a number", line("0", "nan", "1", "1")),
        ("x1 infinite", line("0", "0", "-inf", "1")),
        ("y1 infinite", line("0", "0", "1", "inf")),
        (
            "arc to an infinite angle",
            dxf(&[(0, "ARC"), (8, "0"), (10, "9"), (20, "9"), (40, "1"), (50, "0"), (51, "inf")]),
        ),
        // Whole turns are added until the end is no less than the start: an empty arc here.
        (
            "ellipse ending one turn before its start",
            dxf(&[
                (0, "ELLIPSE"),
                (8, "0"),
                (10, "9"),
                (20, "9"),
                (11, "1"),
                (21, "0"),
                (40, ".5"),
                (41, "6.283185307179586"),
                (42, "0"),
            ]),
        ),
        ("closed polyline of one point", dxf(&[(0, "LWPOLYLINE"), (8, "0"), (70, "1"), (10, "9"), (20, "9")])),
        ("BLOCK among the entities", dxf(&[(0, "BLOCK"), (2, "b"), (0, "ENDBLK")])),
    ];
    for (what, extra) in cases {
        let r = import_text("a.dxf", &entities(&(square() + &extra)), "");
        expect_area(&r, 16.0, 1e-6, what);
        assert!(r.log.is_empty(), "{what}: {:?}", r.log);
    }
}

#[test]
fn BcovDxfImport__AnEntityShortOfACoordinateIsNotDrawn() {
    let cases = [
        ("line with one y", dxf(&[(0, "LINE"), (10, "9"), (20, "9"), (11, "10")])),
        ("circle without x", dxf(&[(0, "CIRCLE"), (20, "9"), (40, "1")])),
        ("circle without y", dxf(&[(0, "CIRCLE"), (10, "9"), (40, "1")])),
    ];
    for (what, extra) in cases {
        let r = import_text("a.dxf", &entities(&(square() + &extra)), "");
        expect_area(&r, 16.0, 1e-6, what);
        assert!(r.logged("Not enough input values for ENDSEC. in '"), "{what}: {:?}", r.log);
    }
}

#[test]
fn BcovDxfImport__AnEmptyNumberIsIllegalAndSkipped() {
    // The good x that follows is used: a 4-gon of radius 1 (area 2) at (9, 9).
    let circle = dxf(&[(0, "CIRCLE"), (10, ""), (10, "9"), (20, "9"), (40, "1")]);
    let r = import_text("a.dxf", &entities(&(square() + &circle)), ", $fn=4");
    expect_area(&r, 18.0, 1e-2, "");
    assert!(r.logged("Illegal value ''in `"), "{:?}", r.log);
}

#[test]
fn BcovDxfImport__AnOutlineWithDiagonalsIsStillTheOutline() {
    // No loose end anywhere. Walked round the outline first, the diagonal from
    // (0,4) leads back to a corner already passed, so it is not followed.
    let all = lines(&[
        ["0", "0", "4", "0"],
        ["4", "0", "4", "4"],
        ["4", "4", "0", "4"],
        ["0", "4", "4", "0"],
        ["0", "4", "0", "0"],
        ["0", "0", "4", "4"],
    ]);
    expect_area(&import_text("a.dxf", &entities(&all), ""), 16.0, 1e-6, "");
}

#[test]
fn BcovDxfImport__APathStuckAtItsEndGrowsFromItsStart() {
    // The path (9,2) (1,6) (2,5) (1,5) can go no further, and gains (0,5) at
    // its start: area 5, where the four points alone would make 3.5. What is
    // left over lies along y = 5 and encloses nothing.
    let all = lines(&[
        ["1", "5", "3", "5"],
        ["1", "5", "0", "5"],
        ["9", "2", "1", "6"],
        ["9", "2", "0", "5"],
        ["1", "6", "2", "5"],
        ["0", "5", "3", "5"],
        ["1", "5", "2", "5"],
        ["2", "5", "3", "5"],
    ]);
    expect_area(&import_text("a.dxf", &entities(&all), ""), 5.0, 1e-3, "");
}

#[test]
fn BcovDxfImport__APathThatDoesNotCloseLosesTheEndItsTurnSays() {
    // Two triangles of area 8 joined by a chain from (10, 0) to (0, 0), which
    // is the third path taken and the only one that does not close. Its
    // leftmost point is its last. Turning left there it loses that point,
    // and what is left has area 8; else it loses its first, leaving 12.
    for (y, area) in [("4", 28.0), ("-4", 24.0)] {
        let all = lines(&[
            ["-4", "2", "0", "0"],
            ["0", "0", "-4", "-2"],
            ["-4", "-2", "-4", "2"],
            ["10", "0", "10", y],
            ["10", y, "6", "0"],
            ["6", "0", "0", "0"],
            ["10", "0", "14", "2"],
            ["14", "2", "14", "-2"],
            ["14", "-2", "10", "0"],
        ]);
        expect_area(&import_text("a.dxf", &entities(&all), ""), area, 1e-2, y);
    }
}

#[test]
fn BcovDxfImport__FlagsPastAnIntAreIllegalAndSkipped() {
    let closed = dxf(&[(0, "LWPOLYLINE"), (8, "0"), (70, "-9999999999"), (70, "9999999999")]);
    let r = import_text("a.dxf", &entities(&(square() + &closed)), "");
    expect_area(&r, 16.0, 1e-6, "");
    assert!(r.logged("Illegal value '-9999999999'in `"), "{:?}", r.log);
    assert!(r.logged("Illegal value '9999999999'in `"), "{:?}", r.log);
}

#[test]
fn BcovDxfImport__AnEntityInTheBlocksSectionOutsideAnyBlockIsIgnored() {
    let text = dxf(&[(0, "SECTION"), (2, "BLOCKS")])
        + &line("0", "0", "9", "9")
        + &dxf(&[(0, "BLOCK"), (2, "b")])
        + &square()
        + &dxf(&[(0, "ENDBLK"), (0, "ENDSEC")])
        + &entities(&dxf(&[(0, "INSERT"), (8, "0"), (2, "b"), (10, "1"), (20, "1")]));
    let r = import_text("a.dxf", &text, "");
    expect_area(&r, 16.0, 1e-6, "");
    expect_box(&r, [1.0, 1.0, 5.0, 5.0], "block");
}

#[test]
fn BcovDxfImport__AVertexOutsideAPolylineIsIgnored() {
    let vertex = dxf(&[(0, "VERTEX"), (10, "9"), (20, "9"), (0, "SEQEND")]);
    let r = import_text("a.dxf", &entities(&(square() + &vertex)), "");
    expect_area(&r, 16.0, 1e-6, "");
    expect_box(&r, [0.0, 0.0, 4.0, 4.0], "square");
}

#[test]
fn BcovDxfImport__AGroupCodeWithNoValueLineEndsTheFile() {
    let r = import_text("a.dxf", &(entities(&square()) + "8\n"), "");
    expect_area(&r, 16.0, 1e-6, "");
    assert!(r.log.is_empty(), "{:?}", r.log);
}

#[test]
fn BcovDxfImport__AnOriginThatIsNotTwoNumbersIsIgnoredWithAWarning() {
    for origin in ["[\"a\", 1]", "[1, \"a\"]"] {
        let r = import_text("a.dxf", &entities(&square()), &format!(", origin={origin}"));
        expect_box(&r, [0.0, 0.0, 4.0, 4.0], origin);
        let warning = format!("Unable to convert import(..., origin={origin}) parameter to vec2");
        assert!(r.logged(&warning), "{:?}", r.log);
    }
}

#[test]
fn BcovDxfImport__CenteringAnEmptyDrawingDrawsNothing() {
    let r = import_text("a.dxf", &entities(""), ", center=true");
    assert_eq!(r.area, 0.0);
    assert!(r.log.is_empty(), "{:?}", r.log);
}

#[test]
fn BcovDxfImport__ARefusedDrawingFailsOnlyTheImport() {
    // A sweep of 1e300 degrees would be more segments than any import may make.
    let arc = dxf(&[(0, "ARC"), (8, "0"), (10, "9"), (20, "9"), (40, "1"), (50, "0"), (51, "1e300")]);
    let f = TempFile::new("a.dxf", entities(&arc));
    let err = import_failure(&format!("import(\"{}\");", f.0));
    let expected = format!("ERROR: DXF file '{}': expands to more than 20000000 elements", f.0);
    assert!(err.starts_with(&expected), "{err}");
}

// -- dxf_dim() and dxf_cross() -----------------------------------------------
// Values and warnings are RC1's for the same file and call.

// The ECHO of `call`, its FILE replaced by a DXF holding `text`, and the log.
fn dxf_call(text: &str, call: &str) -> (String, Ran) {
    let f = TempFile::new("d.dxf", text);
    let r = run(&format!("echo({});", call.replace("FILE", &format!("\"{}\"", f.0))));
    let echo = r.log.iter().find_map(|m| m.strip_prefix("ECHO: ")).unwrap_or_default().to_string();
    (echo, r)
}

#[test]
fn BcovDxfDim__ReadsTheDimensionPastWhateverElseTheFileHolds() {
    let dim = dimension(1);
    let unused = dxf(&[(17, "99"), (18, "99"), (19, "99"), (27, "99"), (28, "99"), (210, "99")]);
    let cases = [
        ("empty layer and name", entities(&named_dimension(1, "", ""))),
        ("a last group code with no value", entities(&dim) + "0\n"),
        ("groups before the first entity", dxf(&[(999, "hello"), (10, "5")]) + &entities(&dim)),
        ("group codes that hold no used coordinate", entities(&(dim + &unused))),
    ];
    for (what, text) in cases {
        let (echo, r) = dxf_call(&text, "dxf_dim(FILE)");
        assert_eq!(echo, "5", "{what}");
        assert_eq!(r.log.len(), 1, "{what}: {:?}", r.log);
    }
}

#[test]
fn BcovDxfDim__AnIllegalGroupCodeStopsTheReading() {
    let dim = dimension(1);
    let later = entities(&(dim.clone() + &dxf(&[(0, "POINT")]) + "10x\n5\n"));
    let cases = [
        ("after a whole file", "", entities(&dim) + "\n5\n", "5"),
        ("number with a tail, in a later entity", "10x", later, "5"),
        ("in the dimension itself, which is lost", "10x", entities(&(dim.clone() + "10x\n5\n")), "undef"),
        ("before any entity", "zz", format!("zz\n5\n{}", entities(&dim)), "undef"),
    ];
    for (what, id, text, expected) in cases {
        let (echo, r) = dxf_call(&text, "dxf_dim(FILE)");
        assert_eq!(echo, expected, "{what}");
        assert!(r.logged(&format!("WARNING: Illegal ID '{id}' in `")), "{what}: {:?}", r.log);
    }
}

#[test]
fn BcovDxfDim__PlacementMovesPositionsAndScalesThem() {
    // Ordinate dimensions: point 3's x (flag 64) or y, as (v - origin) * scale.
    // Groups 11, 12 and 16 are other points, which must not disturb it.
    let rest = dxf(&[(11, "7"), (21, "7"), (12, "7"), (22, "7"), (16, "7"), (26, "7")]);
    let call = "dxf_dim(FILE, origin=[-1, -2], scale=2)";
    assert_eq!(dxf_call(&entities(&(dimension(6 + 64) + &rest)), call).0, "4");
    assert_eq!(dxf_call(&entities(&(dimension(6) + &rest)), call).0, "8");
}

#[test]
fn BcovDxfDim__AnOriginThatIsNotTwoNumbersIsIgnoredWithAWarning() {
    for origin in ["5", "[\"a\", 1]", "[1, \"a\"]"] {
        let (echo, r) = dxf_call(&entities(&dimension(6 + 64)), &format!("dxf_dim(FILE, origin={origin})"));
        assert_eq!(echo, "1", "{origin}");
        assert!(r.logged(&format!("dxf_dim(..., origin={origin}) could not be converted")), "{:?}", r.log);
    }
}

#[test]
fn BcovDxfDim__NoFileGivenIsReportedAsAnEmptyName() {
    for call in ["dxf_dim()", "dxf_cross()"] {
        let (echo, r) = dxf_call("", call);
        assert_eq!(echo, "undef", "{call}");
        assert!(r.logged("Can't open DXF file ''!"), "{:?}", r.log);
    }
}

#[test]
fn BcovDxfDim__LayerPassesOverADimensionOnAnother() {
    let other = dxf(&[(0, "DIMENSION"), (8, "M"), (70, "1"), (13, "0"), (23, "0"), (14, "3"), (24, "0")]);
    assert_eq!(dxf_call(&entities(&(dimension(1) + &other)), "dxf_dim(FILE, layer=\"M\")").0, "3");
}

#[test]
fn BcovDxfCross__OnlyTheFirstTwoFreeLinesCount() {
    let text = entities(&lines(&[["0", "0", "4", "4"], ["0", "4", "4", "0"], ["0", "1", "4", "1"]]));
    assert_eq!(dxf_call(&text, "dxf_cross(FILE)").0, "[2, 2]");
}

// -- SVG import --------------------------------------------------------------
// What parses, what is refused, and every area and box is RC1's.

const RECT: &str = "<rect width=\"5\" height=\"2\"/>";

#[test]
fn BcovSvg__AMalformedFileIsAParseError() {
    // What RECT stands for is written {R} here.
    let entity = |decl: &str| format!("<!DOCTYPE svg [{decl}]><svg><rect width=\"&w;\" height=\"2\"/></svg>");
    let width = |w: &str| format!("<svg><rect width=\"{w}\" height=\"2\"/></svg>");
    // Declarations that declare no entity w, which the drawing then names; then words XML does not know,
    // and a parameter entity that would end the declarations it stands in.
    let declarations = [
        "<!ENTITY",
        "<!ENTITYw \"5\">",
        "<!ENTITY w",
        "<!ENTITY w ",
        "<!ENTITY % w \"5\">",
        "<!ENTITY w% \"5\">",
        "<!ENTITY w 5>",
        "<!ENTITY w \"5>",
        "<!ENTITY w \"5\"",
        "<!ENTITY w \"5\" x>",
        "<!ENTITY v FOO \"5\"><!ENTITY w \"5\">",
        "<!ENTITY w \"5\"><!ENTITY % p \"]\">%p;",
    ];
    // References naming no character, or that do not end in ';'.
    let references = ["&;", "&x;", "&#x;", "&#123456789;", "&#x110000;", "&#53", "&#53x;"];
    let texts = [
        // Constructs the file ends inside of.
        "<svg>{R}<!-- junk",
        "<svg>{R}<![CDATA[ junk</svg>",
        "<svg>{R}<?pi </svg>",
        "<!DOCTYPE svg",
        "<!DOCTYPE svg [ <!ENTITY w \"5\"> <svg>{R}</svg>",
        "<svg",
        "<svg ",
        "<svg /",
        "<svg widt",
        "<svg width ",
        "<svg width=",
        "<svg width=\"5\"",
        "<svg>{R}</svg",
        // Attributes with no value, or given twice.
        "<svg><rect hidden width=\"5\" height=\"2\"/></svg>",
        "<svg><rect width=\"5\" height=\"2\" hidden></rect></svg>",
        "<svg><rect width=\"5\" height=\"2\" width=\"6\"/></svg>",
        // A second root element.
        "<svg>{R}</svg><g/>",
        // A quote that never closes.
        "<svg a=\"5",
        // Words XML does not know, or not there.
        "<?a+b?><svg>{R}</svg>",
        "<!DOCTYPE svg FOO \"x\"><svg>{R}</svg>",
        "<svg>{R}</svg x>",
        // Declarations the file ends inside of.
        "<!DOCTYPE svg [<!ELEMENT svg ANY",
        "<!DOCTYPE svg [",
        "<?xml version=\"1.0\"",
    ];
    let cases = declarations.iter().map(|d| entity(d)).chain(references.iter().map(|r| width(r)));
    for text in cases.chain(texts.iter().map(|t| t.replace("{R}", RECT))) {
        let f = TempFile::new("a.svg", &text);
        let expected = format!("ERROR: Error parsing file '{}', import() at line 1", f.0);
        assert_eq!(import_failure(&format!("import(\"{}\");", f.0)), expected, "{text}");
    }
}

#[test]
fn BcovSvg__WellFormedOdditiesDrawTheRect() {
    // Each draws the 5x2 rect {R} from (0, 0) down to (5, -2), but for `args`' effect.
    let cases = [
        ("<!DOCTYPE svg [<!ENTITY w \"5\" >]><svg><rect width=\"&w;\" height=\"2\"/></svg>", ""),
        ("\u{FEFF}<svg>{R}</svg>", ""), // a byte-order mark
        ("<svg>{R}</svg><!-- junk --><?pi x?>", ""),
        ("<svg><g/>{R}</svg>", ""),
        ("<?xml-stylesheet href=\"a\"?><svg>{R}</svg>", ""), // not an XML declaration
        ("<!DOCTYPE svg SYSTEM 'a.dtd'><svg>{R}</svg>", ""),
        ("<!DOCTYPE svg [<!ENTITY w PUBLIC \"a\" \"b\">]><svg>{R}</svg>", ""),
        ("<svg>&amp;{R}</svg>", ""),
        ("<svg><rect _a=\"1\" \u{E9}=\"1\" a.b=\"1\" width=\"5\" height=\"2\"/></svg>", ""),
        ("<svg><rect x=\" 5\" width=\"5\" height=\"2\"/></svg>", ""), // not a number: 0
        ("<svg><path d=\"\"/>{R}</svg>", ""),
        ("<svg><rect id=\"&#xE000;\" width=\"5\" height=\"2\"/></svg>", ", id=\"\u{E000}\""),
        ("<svg><rect id=\"5\" width=\"5\" height=\"2\"/><rect width=\"50\" height=\"2\"/></svg>", ", id=5"),
        // White space given as a reference still separates class names.
        ("<svg><rect class=\"cut&#9;x\" width=\"5\" height=\"2\"/><rect width=\"9\" height=\"9\"/></svg>", ", class=\"cut\""),
        ("<svg><rect class=\"cut&#10;x\" width=\"5\" height=\"2\"/><rect width=\"9\" height=\"9\"/></svg>", ", class=\"cut\""),
        ("<svg><rect class=\"cut&#13;x\" width=\"5\" height=\"2\"/><rect width=\"9\" height=\"9\"/></svg>", ", class=\"cut\""),
        ("<svg>{R}</svg>", ", center=1"), // center counts only as a boolean
        // An <svg> inside <defs> cannot be used.
        ("<svg><defs><svg id=\"a\"><rect width=\"9\" height=\"9\"/></svg></defs>{R}<use href=\"#a\"/></svg>", ""),
    ];
    for (text, args) in cases {
        let r = import_text("a.svg", &text.replace("{R}", RECT), args);
        expect_area(&r, 10.0, 1e-6, &format!("{text}{args}"));
        expect_box(&r, [0.0, -2.0, 5.0, 0.0], &format!("{text}{args}"));
        assert!(r.log.is_empty(), "{text}{args}\n{:?}", r.log);
    }
}

#[test]
fn BcovSvg__CenterTruePutsTheMiddleAtTheOrigin() {
    let r = import_text("a.svg", &format!("<svg>{RECT}</svg>"), ", center=true");
    expect_box(&r, [-2.5, -1.0, 2.5, 1.0], "center");
}

#[test]
fn BcovSvg__AnEmptyIdDoesNotMatchAnElementWithoutOne() {
    let r = import_text("a.svg", &format!("<svg>{RECT}</svg>"), ", id=\"\"");
    assert_eq!(r.area, 0.0);
    assert!(r.logged("import() filter id = \"\" did not match anything"), "{:?}", r.log);
}

#[test]
fn BcovSvg__PathDataAndPresentationQuirksFollowOpenscad() {
    let path = |d: &str| format!("<path d=\"{d}\"/>");
    let styled = "<line x1=\"0\" y1=\"0\" x2=\"10\" y2=\"0\" style=\"display;a:b:c;stroke-width:4\"/>";
    let moved = "<rect transform=\"5 translate(2)\" width=\"5\" height=\"2\"/>";
    let triangle = [0.0, -10.0, 10.0, 0.0];
    let cases = [
        ("malformed style declarations are passed over", styled.into(), 40.0, [0.0, -2.0, 10.0, 2.0]),
        ("a number before any transform", moved.into(), 10.0, [2.0, -2.0, 7.0, 0.0]),
        ("an exponent after a space", path("M0,0 L1e 1,0 L10,10 z"), 50.0, triangle),
        ("numbers before any command", path("5 5 M0,0 L10,0 L10,10 z"), 50.0, triangle),
        ("z twice", path("M0,0 L10,0 L10,10 z z"), 50.0, triangle),
        // Ending on its start is as good as z: filled, not stroked.
        ("an outline closed by hand", path("M0,0 L10,0 L10,10 L0,0"), 50.0, triangle),
        (
            "two closed by hand",
            path("M0,0 L10,0 L10,10 L0,0 M20,0 L30,0 L30,10 L20,0"),
            100.0,
            [0.0, -10.0, 30.0, 0.0],
        ),
    ];
    for (what, element, area, expected) in cases {
        let r = import_text("a.svg", &format!("<svg>{element}</svg>"), "");
        expect_area(&r, area, 1e-3, what);
        expect_box(&r, expected, what);
    }
}

#[test]
fn BcovSvg__AnArcStraightDownIsAHalfCircle() {
    // From (0, 0) to (0, 10) at radius 5: x alike, y not.
    let r = import_text("a.svg", "<svg><path d=\"M0,0 A5,5 0 0,1 0,10 z\"/></svg>", ", $fn=200");
    expect_area(&r, std::f64::consts::PI * 25.0 / 2.0, 0.05, "");
    expect_box(&r, [0.0, -10.0, 5.0, 0.0], "arc");
}

#[test]
fn BcovSvg__AnInfiniteFnStillDrawsACurveInTwentySegments() {
    // 20 chords of a parabola 5 high on a base of 10: 100/3 * (1 - 1/20^2).
    let r = import_text("a.svg", "<svg><path d=\"M0,0 Q5,10 10,0 z\"/></svg>", ", $fn=1/0");
    expect_area(&r, 100.0 / 3.0 * (1.0 - 1.0 / 400.0), 1e-3, "");
}

#[test]
fn BcovSvg__AnUnreadablePageSizeIsNoSize() {
    // width="abc" is the viewBox's 10 at 72 dpi, the smaller scale of the two.
    let mm = 25.4 / 72.0;
    let svg = |attributes: &str| import_text("a.svg", &format!("<svg {attributes}>{RECT}</svg>"), "");
    let r = svg("width=\"abc\" height=\"20\" viewBox=\"0 0 10 10\"");
    assert_near!(r.flat[2] - r.flat[0], 5.0 * mm, 1e-3);
    expect_area(&r, 10.0 * mm * mm, 1e-3, "");
    // "10px" in a viewBox makes it no viewBox: one unit is one millimetre on a 20 mm page.
    let r = svg("width=\"20mm\" height=\"20mm\" viewBox=\"0 0 10 10px\"");
    expect_box(&r, [0.0, 18.0, 5.0, 20.0], "viewBox");
}

#[test]
fn BcovSvg__ADpiOfZeroIsTheDefault72() {
    let text = "<svg width=\"72\" height=\"72\" viewBox=\"0 0 72 72\"><rect width=\"72\" height=\"72\"/></svg>";
    let f = TempFile::new("a.svg", text);
    let c = load_svg(&f.0, &SvgOptions { dpi: 0.0, ..Default::default() }).unwrap().contours;
    assert_eq!(c.len(), 1);
    assert_near!(c[0].iter().map(|p| p.x).fold(0.0, f64::max), 25.4, 1e-6); // an inch
}

// -- import(): other types and arguments ---------------------------------------

#[test]
#[cfg(unix)] // Windows cannot take away read permission this way
fn BcovFileImport__AFileThatCannotBeOpenedIsReported() {
    use std::os::unix::fs::PermissionsExt;
    let svg = TempFile::new("a.svg", format!("<svg>{RECT}</svg>"));
    let dxf = TempFile::new("a.dxf", entities(&square()));
    let json = TempFile::new("a.json", "5");
    let dat = TempFile::new("a.dat", "1 2\n3 4\n");
    for f in [&svg, &dxf, &json, &dat] {
        std::fs::set_permissions(&f.0, std::fs::Permissions::from_mode(0)).unwrap();
    }
    if std::fs::File::open(&svg.0).is_ok() {
        return; // root reads anything
    }
    let expected = format!("ERROR: Error parsing file '{}', import() at line 1", svg.0);
    assert_eq!(import_failure(&format!("import(\"{}\");", svg.0)), expected);
    let err = import_failure(&format!("import(\"{}\");", dxf.0));
    assert!(err.contains(&format!("could not open '{}'", dxf.0)), "{err}");
    let err = eval_error(&format!("x = import(\"{}\");", json.0));
    assert!(err.contains(&format!("import: could not open '{}'", json.0)), "{err}");
    let r = run(&format!("surface(\"{}\");", dat.0));
    assert_eq!(r.bodies, 0);
    assert!(r.logged(&format!("The file '{}' couldn't be opened.", dat.0)), "{:?}", r.log);
}

#[test]
fn BcovFileImport__ANumberIsNotAFileType() {
    let err = import_failure("import(5);");
    assert!(err.starts_with("ERROR: Unsupported file format while trying to import file '"), "{err}");
    assert!(err.contains("5\"', import() at line 1"), "{err}");
}

#[test]
fn BcovFileImport__CenteringAMeshOfNothingDrawsNothing() {
    let r = import_text("a.obj", "# nothing\n", ", center=true");
    assert_eq!(r.bodies, 0);
    assert!(r.log.is_empty(), "{:?}", r.log);
}

#[test]
fn BcovFileImport__ObjCoordinateWithATailNamesItsLine() {
    let f = TempFile::new("a.obj", "v 0 0 0\nv 1 2x 0\nv 0 1 0\nf 1 2 3\n");
    let err = import_failure(&format!("import(\"{}\");", f.0));
    assert!(err.contains("line 2: can't parse vertex line 'v 1 2x 0'"), "{err}");
}

#[test]
fn BcovFileImport__OffWithoutAKeywordStartsAtItsCounts() {
    // A unit cube; the first token is three characters long, as a keyword is.
    let r = import_text(
        "a.off",
        "008 006 0\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n0 0 1\n1 0 1\n1 1 1\n0 1 1\n\
         4 3 2 1 0\n4 4 5 6 7\n4 0 1 5 4\n4 1 2 6 5\n4 2 3 7 6\n4 3 0 4 7\n",
        "",
    );
    assert_near!(r.volume, 1, 1e-9);
}

#[test]
fn BcovFileImport__AMissingLibraryIsUndefWithAWarning() {
    let r = run("echo(import(\"bcov_no_such_library.scad\"));");
    assert!(r.logged("Could not read file 'bcov_no_such_library.scad'"), "{:?}", r.log);
    assert!(r.logged("ECHO: undef"), "{:?}", r.log);
}

#[test]
fn BcovFileImport__AScriptWithNoFileOfItsOwnReadsFromTheWorkingFolder() {
    let (said, mut ev) = logged_ev();
    let ast = get_ast_from_string("import(\"bcov_no_such_file.stl\");", false, "").unwrap();
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    assert!(ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap().is_empty());
    assert!(any_contains(&said.all(), "Can't open import file 'bcov_no_such_file.stl', import() at line 1"));
}

#[test]
fn BcovFileImport__PrivatesCountsOnlyAsABoolean() {
    let f = TempFile::new("lib.scad", "_hidden = 7;\nshown = 8;\n");
    let echo = |privates| run(&format!("b = import(\"{}\", privates={privates}); echo(b.shown, b._hidden);", f.0));
    assert!(echo("true").logged("ECHO: 8, 7"));
    assert!(echo("1").logged("ECHO: 8, undef"));
}

#[test]
fn BcovFileImport__CenterInAnExpressionCountsOnlyAsABoolean() {
    let f = TempFile::new("a.svg", format!("<svg>{RECT}</svg>"));
    let left = |center| run(&format!("echo(min([for (p = import(\"{}\", center={center})[0]) p.x]));", f.0)).log;
    assert_eq!(left("true"), ["ECHO: -2.5"]);
    assert_eq!(left("1"), ["ECHO: 0"]);
}

// A 3MF object holding a tetrahedron of volume 1, its last triangle's last corner `v`.
fn tetra_object(v: &str) -> String {
    format!(
        "<object id=\"1\"><mesh><vertices><vertex x=\"0\" y=\"0\" z=\"0\"/><vertex x=\"6\" y=\"0\" z=\"0\"/>\
         <vertex x=\"0\" y=\"1\" z=\"0\"/><vertex x=\"0\" y=\"0\" z=\"1\"/></vertices>\
         <triangles><triangle v1=\"0\" v2=\"2\" v3=\"1\"/><triangle v1=\"0\" v2=\"1\" v3=\"3\"/>\
         <triangle v1=\"1\" v2=\"2\" v3=\"3\"/><triangle v1=\"2\" v2=\"0\" v3=\"{v}\"/></triangles></mesh></object>"
    )
}
fn model(objects: &str, items: &str) -> String {
    format!("<model><resources>{objects}</resources><build>{items}</build></model>")
}

#[test]
fn BcovThreeMf__ATriangleNamingNoVertexIsAnError() {
    for v in ["9", "-1"] {
        let f = TempFile::new("a.3mf", "");
        let text = model(&tetra_object(v), "<item objectid=\"1\"/>");
        write_stored_zip(&f.0, &[entry("3D/3dmodel.model", &text)]).unwrap();
        let err = import_failure(&format!("import(\"{}\");", f.0));
        assert!(err.contains(&format!("face index {v} is past its 4 vertices")), "{err}");
    }
}

#[test]
fn BcovThreeMf__AnObjectInAnotherPartIsFoundOrReportedByPart() {
    let f = TempFile::new("a.3mf", "");
    let import = |item: &str| {
        let part = model(&tetra_object("3"), "");
        let entries = [entry("3D/3dmodel.model", &model("", item)), entry("3D/part.model", &part)];
        write_stored_zip(&f.0, &entries).unwrap();
        format!("import(\"{}\");", f.0)
    };
    // The part's name with its leading '/' or without it.
    assert_near!(run(&import("<item objectid=\"1\" p:path=\"/3D/part.model\"/>")).volume, 1, 1e-9);
    assert_near!(run(&import("<item objectid=\"1\" p:path=\"3D/part.model\"/>")).volume, 1, 1e-9);
    let err = import_failure(&import("<item objectid=\"7\" p:path=\"/3D/part.model\"/>"));
    assert!(err.contains("object 7 of /3D/part.model is used but never defined"), "{err}");
}

#[test]
fn BcovFileImport__ARepairThatBreaksAGoodMeshDoesNotSayStill() {
    // Two closed tetrahedra (volume 1/6 each) whose vertical edges are 0.05
    // apart. Welding them at 0.5 leaves one edge with four faces, which the
    // file did not have: "still not manifold" would be false.
    let off = "OFF\n8 8 0\n0 0 0\n-1 0 0\n0 -1 0\n0 0 1\n0.05 0 0\n1.05 0 0\n0.05 1 0\n0.05 0 1\n\
               3 0 2 1\n3 0 1 3\n3 1 2 3\n3 2 0 3\n3 4 6 5\n3 4 5 7\n3 5 6 7\n3 6 4 7\n";
    let as_is = import_text("a.off", off, "");
    assert_near!(as_is.volume, 1.0 / 3.0, 1e-9);
    assert!(as_is.log.is_empty(), "{:?}", as_is.log);
    let r = import_text("a.off", off, ", repair=true, tolerance=0.5");
    assert!(r.logged("import: repaired the mesh"), "{:?}", r.log);
    assert!(!r.logged("still not manifold"), "{:?}", r.log);
}

// -- the import limit ---------------------------------------------------------
// Small files that multiply themselves past the 20 million elements an import
// may make. test_hostile_imports.rs has those that reach it by nesting.

#[test]
fn BcovImportLimit__ABlockOfManyLinesInsertedOftenIsRefused() {
    // 2,001 times 10,000 lines, counted as each block is built. Stretched to
    // infinity, none of them is kept.
    let blocks = dxf(&[(0, "SECTION"), (2, "BLOCKS"), (0, "BLOCK"), (2, "b")])
        + &line("0", "0", "1", "0").repeat(10000)
        + &dxf(&[(0, "ENDBLK"), (0, "ENDSEC")]);
    let insert = dxf(&[(0, "INSERT"), (2, "b"), (10, "0"), (20, "0"), (41, "inf")]);
    let text = blocks + &entities(&insert.repeat(2001));
    let err = load_error(|p| load_dxf(p, &Default::default()), "many.dxf", text);
    assert!(err.contains("expands to more than 20000000 elements"), "{err}");
}

#[test]
fn BcovImportLimit__AMeshOfManyTrianglesUsedOftenIsRefused() {
    // One face of 20,002 corners is 20,000 triangles; it is placed 1,002 times.
    let corners = "0 1 2 ".repeat(6667) + "0";
    let x3d = format!(
        "<X3D><Scene><Shape DEF='S'><IndexedFaceSet coordIndex='{corners}'>\
         <Coordinate point='0 0 0 1 0 0 0 1 0'/></IndexedFaceSet></Shape>{}</Scene></X3D>",
        "<Shape USE='S'/>".repeat(1001)
    );
    assert_eq!(load_error(load_x3d, "many.x3d", x3d), "X3D: expands to more than 20000000 elements");
    let vrml = format!(
        "#VRML V2.0 utf8\nDEF S Shape {{ geometry IndexedFaceSet {{ coord Coordinate {{ \
         point [ 0 0 0, 1 0 0, 0 1 0 ] }} coordIndex [ {corners} ] }} }}\n{}",
        "USE S\n".repeat(1001)
    );
    assert_eq!(load_error(load_vrml, "many.wrl", vrml), "VRML: expands to more than 20000000 elements");
}

#[test]
fn BcovImportLimit__ElementsThatDrawNothingCountToo() {
    // 199 curves of 100,001 points leave room for fewer than 100,000 elements.
    let curves = "<path d=\"M0,0 Q0,0 0,0\"/>".repeat(199);
    let text = format!("<svg>{curves}{}</svg>", "<a/>".repeat(100000));
    let load = |p: &str| {
        let disc = Discretizer { fn_: 1e5, ..Default::default() };
        load_svg(p, &SvgOptions { disc, ..Default::default() })
    };
    assert_eq!(load_error(load, "many.svg", text), "SVG: expands to more than 20000000 elements");
}

#[cfg(unix)]
#[test]
fn BcovImportLimit__AFileWithNoSizeCannotBeRead() {
    // A pipe opens, but has no end to seek to.
    let pipe = TempFile(temp_path("pipe"));
    assert!(std::process::Command::new("mkfifo").arg(&pipe.0).status().unwrap().success());
    let _held = std::fs::OpenOptions::new().read(true).write(true).open(&pipe.0).unwrap(); // or opening it to read would wait
    assert_eq!(load_stl(&pipe.0).unwrap_err(), format!("could not read '{}'", pipe.0));
    assert_eq!(read_stored_zip_entry(&pipe.0, "a").unwrap_err(), format!("Could not read '{}'", pipe.0));
}

#[test]
fn BcovMesh__AnAmfEndingInsideATagKeepsTheObjectsBeforeIt() {
    let text = "<amf><object id=\"1\"><mesh><vertices>\
        <vertex><coordinates><x>0</x><y>0</y><z>0</z></coordinates></vertex>\
        <vertex><coordinates><x>1</x><y>0</y><z>0</z></coordinates></vertex>\
        <vertex><coordinates><x>0</x><y>1</y><z>0</z></coordinates></vertex>\
        <vertex><coordinates><x>0</x><y>0</y><z>1</z></coordinates></vertex></vertices><volume>\
        <triangle><v1>0</v1><v2>2</v2><v3>1</v3></triangle><triangle><v1>0</v1><v2>1</v2><v3>3</v3></triangle>\
        <triangle><v1>1</v1><v2>2</v2><v3>3</v3></triangle><triangle><v1>0</v1><v2>3</v2><v3>2</v3></triangle></volume>\
        </mesh></object><object";
    assert_near!(import_text("a.amf", text, "").volume, 1.0 / 6.0, 1e-9);
}

// -- surface() ---------------------------------------------------------------
// Volumes and warnings are RC1's.

#[test]
fn BcovSurface__CenterAndInvertCountOnlyAsBooleans() {
    let f = TempFile::new("a.dat", "1 2 3\n4 5 6\n");
    // Base 1 below the lowest height, mean height 3.5: 2 x 1 x 3.5.
    for args in [", center=1", ", invert=1"] {
        let r = run(&format!("surface(\"{}\"{args});", f.0));
        assert_near!(r.volume, 7, 1e-9);
        assert_near!(r.solid[0], 0, 1e-9);
        assert_near!(r.solid[5], 6, 1e-9);
    }
}

#[test]
fn BcovSurface__WithoutAUsableFileNameItNamesWhatItWasGiven() {
    for (args, name) in [("", ""), ("\"\"", ""), ("5", "5")] {
        let r = run(&format!("surface({args});"));
        assert_eq!(r.bodies, 0);
        assert!(r.logged(&format!("The file '{name}' couldn't be opened.")), "{args}: {:?}", r.log);
    }
}

#[test]
fn BcovSurface__OnlyAFileNamedAsAnImageIsReadAsOne() {
    // Text all the same, if a bad grid.
    let f = TempFile::new("a.dat", "GIF8 1\n2 3\n");
    assert!(run(&format!("surface(\"{}\");", f.0)).logged(&format!("Illegal value in '{}'", f.0)));
}

#[test]
fn BcovSurface__ADamagedPngDrawsNothing() {
    let f = TempFile::new("a.png", b"\x89PNG\r\n\x1a\ngarbage");
    let r = run(&format!("surface(\"{}\");", f.0));
    assert_eq!(r.bodies, 0);
    assert!(r.logged(&format!("Can't read PNG image '{}'", f.0)), "{:?}", r.log);
}

#[test]
fn BcovSurface__AnImagePastTheImportLimitIsRefused() {
    // 5000 x 4001 pixels, all black. (Not at one bit each as in C++, whose reader ignores that file's checksums.)
    let f = TempFile::new("big.png", "");
    image::GrayImage::new(5000, 4001).save(&f.0).unwrap();
    let r = run(&format!("surface(\"{}\");", f.0));
    assert_eq!(r.bodies, 0);
    assert!(r.logged(&format!("The file '{}' has more than 20000000 heights.", f.0)), "{:?}", r.log);
}

// -- ZIP ----------------------------------------------------------------------

fn poke(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}
fn zip_error(bytes: &[u8]) -> String {
    let f = TempFile::new("bad.zip", bytes);
    read_stored_zip_entry(&f.0, "a.txt").err().unwrap_or_default()
}

#[test]
fn BcovZip__RecordsRunningPastTheEndAreRefused() {
    let f = TempFile::new("a.zip", "");
    write_stored_zip(&f.0, &[entry("a.txt", "hello")]).unwrap();
    let good = std::fs::read(&f.0).unwrap();
    assert_eq!(good.len(), 113); // local entry 40, directory 51, end record 22
    assert_eq!(zip_error(&good), "");
    let (cd, eocd) = (40, 91);

    let mut b = good.clone(); // the entry's header would start 10 bytes before the end
    poke(&mut b, cd + 42, &103u32.to_le_bytes());
    assert!(zip_error(&b).contains("corrupt local file header for 'a.txt'"), "{}", zip_error(&b));

    let mut b = good.clone(); // its name would run past the end
    poke(&mut b, 26, &60000u16.to_le_bytes());
    assert!(zip_error(&b).contains("truncated entry 'a.txt'"), "{}", zip_error(&b));

    // A ZIP64 locator pointing at its own last bytes: too few left for the record.
    let mut b = [&good[..eocd], &[0; 20], &good[eocd..]].concat();
    let size = b.len();
    poke(&mut b, eocd, &0x07064b50u32.to_le_bytes());
    poke(&mut b, eocd + 8, &(size as u64 - 30).to_le_bytes());
    poke(&mut b, size - 22 + 16, &[0xFF; 4]);
    assert!(zip_error(&b).contains("corrupt ZIP64 end of central directory"), "{}", zip_error(&b));
}

#[test]
fn BcovZip__MoreThanDeflateCanExpandToIsAnImpossibleSize() {
    let f = TempFile::new("a.zip", "");
    write_deflate_zip(&f.0, &[entry("a.txt", &"x".repeat(4096))]).unwrap();
    let good = std::fs::read(&f.0).unwrap();
    assert_eq!(zip_error(&good), "");
    let entry = good.len() - 22 - 51;
    // Under 2 GB, far over 1032:1; and over the 2 GB the C++ inflater can take.
    for (at, size) in [(24, 100000000u32), (20, 0x90000000)] {
        let mut b = good.clone();
        poke(&mut b, entry + at, &size.to_le_bytes());
        assert!(zip_error(&b).contains("entry 'a.txt' declares an impossible size"), "{}", zip_error(&b));
    }
}

// -- font specs ----------------------------------------------------------------

#[test]
fn BcovFontSpec__OddSpecsReadAsFontconfigReadsThem() {
    assert!(!parse_font_spec("A:weight=80x").valid);
    assert_eq!(parse_font_spec("A::bold").weights, [200.0]);
    assert!(parse_font_spec("A:=5").valid);
    // Any spacing of 100 is monospace, whatever comes after it.
    assert_eq!(parse_font_spec("A:spacing=mono:spacing=0").families, ["monospace", "A"]);
    // A range is accepted, not matched: the property's own default.
    assert_eq!(parse_font_spec("A:weight=[50 200]").weights, [80.0]);
    assert_eq!(parse_font_spec("A:width=[50 200]").widths, [100.0]);
    assert!(parse_font_spec("A:weight=[50 200]").valid);
    assert_eq!(parse_font_spec("A:fontfeatures=liga;;kern").features, ["liga", "kern"]);
}

#[test]
fn BcovFontSpec__WeightAndWidthOutsideTheScaleAreItsEnds() {
    assert_eq!(fontconfig_weight(50), 0.0);
    assert_eq!(fontconfig_weight(1000), 215.0);
    assert_eq!(fontconfig_weight(1500), 215.0);
    assert_eq!(fontconfig_width(0), 100.0);
    assert_eq!(fontconfig_width(9), 200.0);
    assert_eq!(fontconfig_width(10), 100.0);
}

#[test]
fn BcovFontSpec__FamiliarNamesStandForTheirGenericFamily() {
    let groups = [
        ("Liberation Sans", ["sans", "Helvetica", "Arial"]),
        ("Liberation Serif", ["serif", "Times", "Times New Roman"]),
        ("Liberation Mono", ["mono", "Courier", "Courier New"]),
    ];
    for (first, names) in groups {
        for n in names {
            assert_eq!(expand_generic_family(n).first(), Some(&first), "{n}");
        }
    }
    assert!(expand_generic_family("Comic Sans MS").is_empty());
}

#[test]
fn BcovFontSpec__AFamilyWithNoRegularFaceGivesItsFirst() {
    let face = |family: &str, style: &str| FontFace { family: family.into(), style: style.into(), ..Default::default() };
    let faces = [face("Other", "Regular"), face("H", "Book"), face("H", "Heavy")];
    assert_eq!(match_face(&parse_font_spec("H"), &faces).unwrap().style, "Book");
}

#[test]
fn BcovTextAlign__AnUnknownValueNeedsNoWarningFunction() {
    let mut m = TextMeasurement {
        has_ink: true,
        vertical: true,
        left: -3.0,
        right: 4.0,
        advance_y: -20.0,
        ..Default::default()
    };
    assert_eq!(text_align_offset("middle", "baseline", &m, |_| {}), (0.0, 0.0));
    assert_eq!(text_align_offset("center", "center", &m, |_| {}), (0.0, 10.0));
    m.vertical = false;
    m.ascent = 7.0;
    assert_eq!(text_align_offset("middle", "top", &m, |_| {}), (0.0, -7.0));
}

// -- font files ------------------------------------------------------------------

fn u16s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|v| (*v as u16).to_be_bytes()).collect()
}
fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_be_bytes()).collect()
}
fn sfnt(kind: &[u8; 4], tables: BTreeMap<&str, Vec<u8>>, base: usize) -> Vec<u8> {
    let mut font = [&kind[..], &u16s(&[tables.len() as i32, 0, 0, 0])].concat();
    let start = base + font.len() + 16 * tables.len();
    let mut body = vec![];
    for (tag, data) in tables {
        font.extend(tag.bytes());
        font.extend(u32s(&[0, (start + body.len()) as u32, data.len() as u32]));
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    font.extend(body);
    font
}

// The tables that every font here has: 1000 units per em, `n` glyphs that all advance 600, the
// glyphs from 1 on for "A" on. `mac_style` is 1 for bold, 2 for italic; `weight` is the OS/2
// table's, and without one there is no such table. An empty family or style is left out of the
// name table.
fn common_tables(n: i32, family: &str, style: &str, mac_style: i32, weight: Option<i32>) -> BTreeMap<&'static str, Vec<u8>> {
    let mut t = BTreeMap::new();
    #[rustfmt::skip]
    // version, revision, checksum, magic, flags, em, dates, box, mac, ppem, dir, loca, glyf
    t.insert("head", u16s(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 500, 700,
                            mac_style, 8, 2, 1, 0]));
    t.insert("hhea", u16s(&[1, 0, 800, -200, 0, 600, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0, n]));
    t.insert("hmtx", u16s(&[600, 0].repeat(n as usize)));
    if let Some(weight) = weight {
        let mut os2 = vec![0; 39]; // version 0, regular
        (os2[2], os2[3]) = (weight, 5);
        t.insert("OS/2", u16s(&os2));
    }
    // One subtable, Windows Unicode, format 6.
    let mut cmap = u16s(&[0, 1, 3, 1, 0, 12, 6, 10 + 2 * (n - 1), 0, 65, n - 1]);
    cmap.extend(u16s(&(1..n).collect::<Vec<_>>()));
    t.insert("cmap", cmap);
    let names: Vec<(i32, &str)> = [(1, family), (2, style)].into_iter().filter(|n| !n.1.is_empty()).collect();
    let mut name = u16s(&[0, names.len() as i32, 6 + 12 * names.len() as i32]);
    let mut strings = vec![];
    for (id, text) in names {
        name.extend(u16s(&[3, 1, 0x409, id, 2 * text.len() as i32, strings.len() as i32]));
        strings.extend(text.bytes().flat_map(|c| [0, c]));
    }
    name.extend(strings);
    t.insert("name", name);
    t
}

// A TrueType font. Glyph 0 is empty, 1 ("A") a 500x700 box; 2 ("B") is cut short, so it cannot be
// loaded; 3 ("C") and 4 ("D") are contours enclosing nothing, a point and a level line. `base` is
// where the font will start within its file.
fn make_ttf_with(family: &str, style: &str, base: usize, mac_style: i32, weight: Option<i32>) -> Vec<u8> {
    let glyph = |points: &[[i32; 2]]| {
        let most = |i: usize| points.iter().map(|p| p[i]).max().unwrap();
        let mut g = u16s(&[1, 0, 0, most(0), most(1), points.len() as i32 - 1, 0]);
        g.extend(points.iter().map(|_| 1)); // on the curve, 16-bit deltas
        for i in 0..2 {
            let mut at = 0;
            g.extend(points.iter().flat_map(|p| u16s(&[p[i] - std::mem::replace(&mut at, p[i])])));
        }
        g.resize(g.len().next_multiple_of(4), 0);
        g
    };
    let glyphs = [
        vec![],
        glyph(&[[0, 0], [0, 700], [500, 700], [500, 0]]),
        b"\0\x01\0\0\0\0\x01\xF4\x02\xBC\0\xFF".to_vec(),
        glyph(&[[0, 0]; 3]),
        glyph(&[[0, 0], [250, 0], [500, 0]]),
    ];
    let n = glyphs.len() as i32;
    let mut t = common_tables(n, family, style, mac_style, weight);
    let mut ends = vec![0];
    for g in &glyphs {
        ends.push(ends[ends.len() - 1] + g.len() as u32);
    }
    t.insert("loca", u32s(&ends));
    t.insert("glyf", glyphs.concat());
    t.insert("maxp", u16s(&[1, 0, n, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]));
    sfnt(b"\0\x01\0\0", t, base)
}
fn make_ttf(family: &str, style: &str) -> Vec<u8> {
    make_ttf_with(family, style, 0, 0, None)
}

// A folder of fonts OPENSCAD_FONT_PATH names from here on. Only for a test that runs alone.
fn font_folder(files: &[(&str, Vec<u8>)]) -> crate::test_use::Dir {
    let dir = crate::test_use::Dir::new();
    for (name, bytes) in files {
        std::fs::write(format!("{}/{name}", dir.path()), bytes).unwrap();
    }
    std::env::set_var("OPENSCAD_FONT_PATH", dir.path());
    dir
}
// The styles list_fonts() gives for `family`.
fn styles_of(family: &str) -> Vec<String> {
    let all = SystemFontProvider::default().list_fonts();
    all.into_iter().filter(|f| f.family == family).map(|f| f.style).collect()
}

#[test]
fn BcovFontFiles__OpenscadFontPathFilesAreFoundByExtension() {
    if !alone() {
        return;
    }
    let junk = |name| (name, b"x".to_vec());
    let folder = font_folder(&[junk("a.ttf"), junk("b.otc"), junk("c.txt"), junk("d.TTC")]);
    std::fs::create_dir(format!("{}/folder.ttf", folder.path())).unwrap();
    let mut found = find_font_files();
    found.retain(|f| f.parent() == Some(std::path::Path::new(folder.path())));
    found.sort();
    let names: Vec<_> = found.iter().map(|f| f.file_name().unwrap()).collect();
    assert_eq!(names, ["a.ttf", "b.otc", "d.TTC"]);
}

#[test]
fn BcovFontFiles__AFontIsDrawnInItsOwnOutlines() {
    if !alone() {
        return;
    }
    let _folder = font_folder(&[("box.ttf", make_ttf("Bcov Box", "Regular"))]);
    // size 7.2 is 0.01 a unit (size * 100/72 / 1000).
    let r = run("text(\"A\", size=7.2, font=\"Bcov Box\");");
    expect_area(&r, 35.0, 1e-6, "A");
    expect_box(&r, [0.0, 0.0, 5.0, 7.0], "A");
}

#[test]
fn BcovFontFiles__AGlyphThatCannotBeLoadedDrawsNothing() {
    if !alone() {
        return;
    }
    let _folder = font_folder(&[("box.ttf", make_ttf("Bcov Box", "Regular"))]);
    let r = run("text(\"BA\", size=7.2, font=\"Bcov Box\");");
    expect_area(&r, 35.0, 1e-6, "BA"); // the A alone, after B's advance
    expect_box(&r, [6.0, 0.0, 11.0, 7.0], "BA");
    // Its height comes from the glyph, so in a vertical run it takes none.
    let metrics = |text: &str, what: &str| {
        run(&format!("echo(textmetrics(\"{text}\", size=7.2, font=\"Bcov Box\", direction=\"ttb\").{what});")).log
    };
    assert_eq!(metrics("AB", "advance"), metrics("A", "advance"));
    assert_eq!(metrics("AB", "size"), metrics("A", "size"));
    assert_eq!(metrics("B", "size"), ["ECHO: [0, 0]"]);
    // And the A beside it hangs from the line's ascent, not from the middle of its own height.
    assert_eq!(metrics("AB", "position"), ["ECHO: [-3, -8]"]);
}

#[test]
fn BcovFontFiles__AContourEnclosingNothingHasNoInk() {
    if !alone() {
        return;
    }
    let _folder = font_folder(&[("box.ttf", make_ttf("Bcov Box", "Regular"))]);
    for text in ["C", "D"] {
        let r = run(&format!("echo(textmetrics(\"{text}\", size=7.2, font=\"Bcov Box\").size);"));
        assert_eq!(r.log, ["ECHO: [0, 0]"], "{text}");
    }
}

#[test]
fn BcovFontFiles__UnusableFilesAndFacesAreLeftOut() {
    if !alone() {
        return;
    }
    // A collection of two faces, the second pointing at bytes that are no font.
    let mut ttc = b"ttcf".to_vec();
    ttc.extend(u32s(&[0x00010000, 2, 20, 0]));
    ttc.extend(make_ttf_with("Bcov Pair", "Regular", 20, 0, None));
    let _folder = font_folder(&[
        ("junk.ttf", b"this is no font".to_vec()),
        ("pair.ttc", ttc),
        ("nameless.ttf", make_ttf("", "Bcov Orphan")),
        ("plain.ttf", make_ttf("Bcov Plain", "")),
        ("box.ttf", make_ttf("Bcov Box", "Wide")),
    ]);
    assert_eq!(styles_of("Bcov Pair"), ["Regular"]);
    assert_eq!(styles_of("Bcov Box"), ["Wide"]);
    assert_eq!(styles_of("Bcov Plain").len(), 1);
    for f in SystemFontProvider::default().list_fonts() {
        assert!(!f.family.is_empty(), "{:?}", f.path);
        assert_ne!(f.style, "Bcov Orphan");
    }
}

#[test]
fn BcovFontFiles__AFontDeletedSinceTheScanFallsBackToTheDefault() {
    if !alone() {
        return;
    }
    let folder = font_folder(&[("box.ttf", make_ttf("Bcov Box", "Regular"))]);
    let fonts = SystemFontProvider::default();
    fonts.list_fonts();
    std::fs::remove_file(format!("{}/box.ttf", folder.path())).unwrap();
    assert_eq!(fonts.metrics(fonts.resolve_font("Bcov Box")).family, "Liberation Sans");
}

#[test]
fn BcovFontFiles__WeightAndSlantComeFromTheFontsTables() {
    if !alone() {
        return;
    }
    // With no OS/2 weight, or a zero one, fontconfig's 200 if bold and 80 if not.
    let face = |style, mac_style, weight| make_ttf_with("Bcov Face", style, 0, mac_style, weight);
    let _folder = font_folder(&[
        ("a.ttf", face("A", 1, None)),
        ("b.ttf", face("B", 0, Some(0))),
        ("c.ttf", face("C", 0, Some(900))),
        ("d.ttf", face("D Italic", 2, None)),
        ("e.ttf", face("E Oblique", 2, None)),
    ]);
    let mut got = SystemFontProvider::default().list_fonts();
    got.retain(|f| f.family == "Bcov Face");
    let got: Vec<_> = got.iter().map(|f| (&*f.style, f.weight, f.slant)).collect();
    let want =
        [("A", 200.0, 0.0), ("B", 80.0, 0.0), ("C", 210.0, 0.0), ("D Italic", 80.0, 100.0), ("E Oblique", 80.0, 110.0)];
    assert_eq!(got, want);
}

#[test]
fn BcovFontFiles__AStyleInTwoFilesIsListedOnce() {
    if !alone() {
        return;
    }
    let bytes = make_ttf("Bcov Box", "Regular");
    let _folder =
        font_folder(&[("a.ttf", bytes.clone()), ("b.ttf", bytes), ("c.ttf", make_ttf("Bcov Box", "Wide"))]);
    assert_eq!(styles_of("Bcov Box"), ["Regular", "Wide"]);
}

#[test]
fn BcovFontFiles__AFontWithNoStyleNameHasAnEmptyOne() {
    if !alone() {
        return;
    }
    // In C++ the font is a Bitstream PFR, a format that Rust does not read.
    let _folder = font_folder(&[("box.ttf", make_ttf("Bcov Plain", ""))]);
    assert_eq!(styles_of("Bcov Plain"), [""]);
    let fonts = SystemFontProvider::default();
    let m = fonts.metrics(fonts.resolve_font("Bcov Plain"));
    assert_eq!((&*m.family, &*m.style), ("Bcov Plain", ""));
    assert_eq!((m.units_per_em, m.ascent), (1000.0, 800.0));
}

#[test]
fn BcovFontFiles__AFontReplacedSinceTheScanIsReadAsItIsNow() {
    if !alone() {
        return;
    }
    let bitmaps = "STARTFONT 2.1\nFONT -b-bcovbits-medium-r-normal--8-80-75-75-c-80-iso10646-1\nSIZE 8 75 75\n\
                   FONTBOUNDINGBOX 8 1 0 0\nSTARTPROPERTIES 3\nFAMILY_NAME \"bcovbits\"\nFONT_ASCENT 8\n\
                   FONT_DESCENT 0\nENDPROPERTIES\nCHARS 1\nSTARTCHAR A\nENCODING 65\nSWIDTH 1000 0\nDWIDTH 8 0\n\
                   BBX 8 1 0 0\nBITMAP\nFF\nENDCHAR\nENDFONT\n";
    let family_after = |bytes: &[u8]| {
        let folder = font_folder(&[("box.ttf", make_ttf("Bcov Box", "Regular"))]);
        let fonts = SystemFontProvider::default();
        fonts.list_fonts();
        std::fs::write(format!("{}/box.ttf", folder.path()), bytes).unwrap();
        fonts.metrics(fonts.resolve_font("Bcov Box")).family
    };
    assert_eq!(family_after(&make_ttf("Bcov New", "Regular")), "Bcov New");
    assert_eq!(family_after(&make_ttf("", "Regular")), "");
    // A font of bitmaps has no outlines to draw: the default, and never listed.
    assert_eq!(family_after(bitmaps.as_bytes()), "Liberation Sans");
    let _folder = font_folder(&[("bits.ttf", bitmaps.into())]);
    assert!(styles_of("bcovbits").is_empty());
}

#[test]
fn BcovFontFiles__CubicOutlinesAreFollowed() {
    if !alone() {
        return;
    }
    // A CFF font whose glyph 1 is one Bezier from (0, 0) to (100, 0)
    // with controls (0, 100) and (100, 100): (50, 75) half way.
    let index = |items: &[&[u8]]| {
        let mut s = u16s(&[items.len() as i32]);
        s.extend([1, 1]);
        let mut at = 1;
        s.extend(items.iter().map(|i| {
            at += i.len() as u8;
            at
        }));
        s.extend(items.concat());
        s
    };
    let num = |v: i32| (139 + v) as u8;
    let glyph = [num(0), num(0), 21, num(0), num(100), num(100), num(0), num(0), num(-100), 8, 14];
    let top = |char_strings: u32| [&[29][..], &u32s(&[char_strings]), &[17]].concat();
    let mut cff = [&b"\x01\0\x04\x01"[..], &index(&[b"BcovCff"])].concat();
    let rest = index(&[&top(0)]).len() + 2 * 2; // and the empty String and Global Subr INDEXes
    cff.extend(index(&[&top((cff.len() + rest) as u32)]));
    cff.extend([0; 4]);
    cff.extend(index(&[&[14], &glyph]));
    // In C++ the file is the CFF table alone, which no program writes and Rust does not read.
    let mut tables = common_tables(2, "BcovCff", "Regular", 0, None);
    tables.insert("maxp", u16s(&[0, 0x5000, 2]));
    tables.insert("CFF ", cff);

    let _folder = font_folder(&[("curve.otf", sfnt(b"OTTO", tables, 0))]);
    let fonts = SystemFontProvider::default();
    let h = fonts.resolve_font("BcovCff");
    assert_eq!(fonts.metrics(h).family, "BcovCff");
    let c = fonts.glyph_outline(h, 1, 2);
    assert_eq!(c.len(), 1);
    for (got, want) in c[0][..3].iter().zip([[0.0, 0.0], [50.0, 75.0], [100.0, 0.0]]) {
        assert_near!(got.x, want[0], 1e-9);
        assert_near!(got.y, want[1], 1e-9);
    }
}

#[test]
fn BcovFontFiles__AMalformedFeatureIsSkipped() {
    let width = |font: &str| run(&format!("echo(textmetrics(\"AVAV\", font=\"{font}\").advance.x);")).log;
    let off = width("Liberation Sans:fontfeatures=-kern");
    assert_ne!(off, width("Liberation Sans")); // the pairs are kerned by default
    assert_eq!(width("Liberation Sans:fontfeatures=kern=x;-kern"), off);
    assert_eq!(width("Liberation Sans:fontfeatures=kern=x"), width("Liberation Sans"));
}

#[test]
fn BcovFontFiles__AnEmptyHomeNamesNoFontFolder() {
    if !alone() {
        return;
    }
    // Joined to "", the user's font folders would be looked for where the program runs.
    let dir = crate::test_use::Dir::new();
    for fonts in ["Library/Fonts", ".fonts"] {
        std::fs::create_dir_all(format!("{}/{fonts}", dir.path())).unwrap();
    }
    std::env::set_current_dir(dir.path()).unwrap();
    std::env::set_var("HOME", "");
    let dirs = system_font_dirs();
    std::env::set_current_dir("/").unwrap(); // Windows removes no folder a program is in
    for d in dirs {
        assert!(d.is_absolute(), "{d:?}");
    }
}
