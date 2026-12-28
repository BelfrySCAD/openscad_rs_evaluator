//! Imported files are untrusted: each of these is small, and made an importer hang, crash or use up
//! the memory until its limit was added. Each must finish quickly, with an error or with what the
//! file really draws.

use crate::common::*;
use crate::test_import_export::{entry, load_error, load_text};
use openscad_rs_evaluator::import_dxf::{load_dxf, DxfImport};
use openscad_rs_evaluator::import_mesh::load_three_mf;
use openscad_rs_evaluator::import_scene::{load_vrml, load_x3d};
use openscad_rs_evaluator::import_svg::{load_svg, SvgImport, SvgOptions};
use openscad_rs_evaluator::segments::Discretizer;
use openscad_rs_evaluator::zip_stored::write_stored_zip;

fn dxf(path: &str) -> Result<DxfImport, String> {
    load_dxf(path, &Default::default())
}
fn svg(path: &str) -> Result<SvgImport, String> {
    load_svg(path, &Default::default())
}
fn dxf_entities(blocks: &str, entities: &str) -> String {
    format!("0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n")
}

#[test]
fn HostileImports__DxfArcWithAHugeOrInfiniteAngleEnds() {
    // Adding 360 until the end is past the start ran about 1e297 times for these.
    for a0 in ["1e300", "inf"] {
        let arc = format!("0\nARC\n8\n0\n10\n0\n20\n0\n40\n1\n50\n{a0}\n51\n0\n");
        assert!(dxf_loads("arc.dxf", &dxf_entities("", &arc)).is_ok());
    }
    // An ordinary arc is unchanged: from 350 to 10 degrees is a 20 degree arc.
    let arc = "0\nARC\n8\n0\n10\n0\n20\n0\n40\n10\n50\n350\n51\n10\n";
    let small = load_text(dxf, "arc.dxf", dxf_entities("", arc));
    assert_eq!(small.contours.len(), 1);
}
fn dxf_loads(name: &str, text: &str) -> Result<DxfImport, String> {
    let path = temp_path(name);
    std::fs::write(&path, text).unwrap();
    let read = dxf(&path);
    std::fs::remove_file(&path).unwrap();
    read
}

#[test]
fn HostileImports__DxfArcSweepingAlmostForeverIsRefused() {
    // A gap of 1e300 degrees asked for as many segments as an integer can count.
    let arc = "0\nARC\n8\n0\n10\n0\n20\n0\n40\n1\n50\n0\n51\n1e300\n";
    assert!(load_error(dxf, "arc.dxf", dxf_entities("", arc)).contains("expands to more than"));
}

#[test]
fn HostileImports__DxfBlocksInsertingEachOtherTwiceAreRefused() {
    // Block k inserts block k-1 twice: 2^32 segments within the depth cap.
    let mut blocks = String::from("0\nBLOCK\n2\nB0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n0\nENDBLK\n");
    for k in 1..=40 {
        let prev = k - 1;
        blocks += &format!(
            "0\nBLOCK\n2\nB{k}\n0\nINSERT\n2\nB{prev}\n10\n0\n20\n0\n0\nINSERT\n2\nB{prev}\n10\n0\n20\n1\n0\nENDBLK\n"
        );
    }
    let bomb = dxf_entities(&blocks, "0\nINSERT\n2\nB40\n10\n0\n20\n0\n");
    assert!(load_error(dxf, "bomb.dxf", bomb).contains("expands to more than"));
}

#[test]
fn HostileImports__ThreeMfComponentsDoublingAtEveryLevelAreRefused() {
    let mut objects = String::from(
        r#"<object id="1" type="model"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>
           <vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh>
           </object>"#,
    );
    for k in 2..=50 {
        let part = format!("<component objectid=\"{}\"/>", k - 1);
        objects += &format!("<object id=\"{k}\" type=\"model\"><components>{part}{part}</components></object>");
    }
    let xml = format!(
        "<?xml version=\"1.0\"?><model unit=\"millimeter\" \
         xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources>{objects}</resources>\
         <build><item objectid=\"50\"/></build></model>"
    );
    let p = temp_path("bomb.3mf");
    write_stored_zip(&p, &[entry("3D/3dmodel.model", &xml)]).unwrap();
    let err = load_three_mf(&p).unwrap_err();
    std::fs::remove_file(&p).unwrap();
    assert!(err.contains("expands to more than"), "{err}");
}

#[test]
fn HostileImports__X3dStraySlashInATagIsAnErrorNotAHang() {
    let text = "<X3D><Scene><Group / x></Group></Scene></X3D>";
    assert!(load_error(load_x3d, "slash.x3d", text).contains("malformed"));
}

#[test]
fn HostileImports__X3dNestedTooDeeplyIsRefused() {
    let text = format!("<X3D><Scene>{}{}</Scene></X3D>", "<Group>".repeat(200000), "</Group>".repeat(200000));
    assert!(load_error(load_x3d, "deep.x3d", text).contains("levels deep"));
}

#[test]
fn HostileImports__X3dUseOfItsOwnAncestorIsRefused() {
    let text = "<X3D><Scene><Transform DEF='A'><Transform USE='A'/></Transform></Scene></X3D>";
    assert!(load_error(load_x3d, "cycle.x3d", text).contains("levels deep"));
}

#[test]
fn HostileImports__X3dUsesDoublingAtEveryLevelAreRefused() {
    let mut text = String::from(
        "<X3D><Scene><Group DEF='G0'><Shape><IndexedFaceSet coordIndex='0 1 2 -1'>\
         <Coordinate point='0 0 0 1 0 0 0 1 0'/></IndexedFaceSet></Shape></Group>",
    );
    for k in 1..=40 {
        let part = format!("<Group USE='G{}'/>", k - 1);
        text += &format!("<Group DEF='G{k}'>{part}{part}</Group>");
    }
    text += "</Scene></X3D>";
    assert!(load_error(load_x3d, "bomb.x3d", text).contains("expands to more than"));
}

#[test]
fn HostileImports__VrmlNestedTooDeeplyIsRefused() {
    let (open, close) = ("Group { children [ ".repeat(200000), "] } ".repeat(200000));
    let text = format!("#VRML V2.0 utf8\n{open}{close}");
    assert!(load_error(load_vrml, "deep.wrl", text).contains("levels deep"));
}

#[test]
fn HostileImports__VrmlUsesDoublingAtEveryLevelAreRefused() {
    let mut text = String::from(
        "#VRML V2.0 utf8\nDEF G0 Shape { geometry IndexedFaceSet { coord Coordinate { \
         point [ 0 0 0, 1 0 0, 0 1 0 ] } coordIndex [ 0 1 2 -1 ] } }\n",
    );
    for k in 1..=40 {
        let prev = k - 1;
        text += &format!("DEF G{k} Group {{ children [ USE G{prev} USE G{prev} ] }}\n");
    }
    assert!(load_error(load_vrml, "bomb.wrl", text).contains("expands to more than"));
}

#[test]
fn HostileImports__VrmlUseChainFarDeeperThanTheFileNestsFreesOnItsOwn() {
    // Each DEF holds the previous one: a graph 20,000 deep from a flat file, which must not be freed
    // with one stack frame a level.
    let mut text = String::from("#VRML V2.0 utf8\nDEF G0 Group { }\n");
    for k in 1..=20000 {
        text += &format!("DEF G{k} Group {{ children [ USE G{} ] }}\n", k - 1);
    }
    assert!(load_error(load_vrml, "chain.wrl", text).contains("levels deep"));
}

const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg'";

#[test]
fn HostileImports__SvgNestedTooDeeplyIsRefused() {
    let text = format!("{SVG}>{}{}</svg>", "<g>".repeat(200000), "</g>".repeat(200000));
    assert!(load_error(svg, "deep.svg", text).contains("not a well-formed"));
}

#[test]
fn HostileImports__SvgEntityNamedInEveryAttributeIsRefused() {
    // 100 KB declared once, named 3,000 times: 300 MB decoded.
    let (entity, uses) = ("x".repeat(100000), "<g a=\"&e;\"/>".repeat(3000));
    let text = format!("<!DOCTYPE svg [<!ENTITY e \"{entity}\">]>{SVG}>{uses}</svg>");
    assert!(load_error(svg, "amp.svg", text).contains("not a well-formed"));
}

/// Entities naming entities ("billion laughs"): ten times ten times ..., the last holding a letter
/// or nothing at all, in an attribute and in text; and a chain, a ring and a parameter entity's
/// version of the same.
#[test]
fn HostileImports__SvgEntitiesMultiplyingThroughOthersAreRefused() {
    let levels = |leaf: &str, fan: usize, count: usize| {
        let level = |k: usize| format!("<!ENTITY e{k} \"{}\">", format!("&e{};", k - 1).repeat(fan));
        format!("<!ENTITY e0 \"{leaf}\">") + &(1..=count).map(level).collect::<String>()
    };
    let ring = "<!ENTITY e0 \"&e1;&e1;\"><!ENTITY e1 \"&e0;&e0;\">".to_string();
    for (subset, last) in [
        (levels("x", 10, 12), "e12"),
        (levels("", 10, 12), "e12"),
        (levels("", 2, 100), "e100"),
        (levels("<g a='x'/>", 10, 12), "e12"),
        (levels("x", 1, 100000), "e100000"),
        (ring, "e0"),
    ] {
        for root in [format!("<svg><g a=\"&{last};\"/></svg>"), format!("<svg>&{last};</svg>")] {
            let err = load_error(svg, "laughs.svg", format!("<!DOCTYPE svg [{subset}]>{root}"));
            assert!(err.contains("not a well-formed"), "{root}");
        }
    }
    let level = |k: usize| format!("<!ENTITY % e{k} \"{}\">", format!("&#37;e{};", k - 1).repeat(10));
    let parameters = "<!ENTITY % e0 \" \">".to_string() + &(1..=12).map(level).collect::<String>();
    let text = format!("<!DOCTYPE svg [{parameters}%e12;]><svg/>");
    assert!(load_error(svg, "laughs.svg", text).contains("not a well-formed"));
}

#[test]
fn HostileImports__SvgLargeDoctypeSubsetIsReadWithoutRecursion() {
    let blanks = " ".repeat(5_000_000);
    let text = format!(
        "<!DOCTYPE svg [<!ENTITY w \"{blanks}5\"><!ENTITY s '3'>]>{SVG}><rect width=\"&s;\" height=\"&s;\"/></svg>"
    );
    // The 3x3 rect, its size read through an entity.
    assert_eq!(load_text(svg, "subset.svg", text).contours.len(), 1);
}

#[test]
fn HostileImports__SvgCurvesTooFineForTheirNumberAreRefused() {
    // Refused while the path is built: its points would take 160 GB.
    let options = SvgOptions { disc: Discretizer { fn_: 1e9, ..Default::default() }, ..Default::default() };
    let text = format!("<svg><path d=\"M0,0 {}z\"/></svg>", "Q5,5 9,0 ".repeat(100000));
    assert!(load_error(|path| load_svg(path, &options), "fine.svg", text).contains("expands to more than"));
}

#[test]
fn HostileImports__SvgUseClonesOfALargeGroupAreRefused() {
    let (circles, uses) = ("<circle r='1'/>".repeat(2000), "<use xlink:href='#d'/>".repeat(30000));
    let text =
        format!("{SVG} xmlns:xlink='http://www.w3.org/1999/xlink'><defs><g id='d'>{circles}</g></defs>{uses}</svg>");
    assert!(load_error(svg, "clones.svg", text).contains("expands to more than"));
}

// Not in the C++ tests: the Clipper crate panics on what is past its range.
#[test]
fn HostileImports__SvgStrokePastTheRangeOfTheGridIsRefused() {
    for points in ["0,0 1e999,5 3,3", "0,0 -1e300,5", "3e10,0 4e10,5"] {
        let text = format!("{SVG}><polyline points='{points}'/></svg>");
        assert_eq!(load_error(svg, "range.svg", text), "Values exceed permitted range");
    }
    let text = format!("{SVG}><polyline points='0,0 5,5' stroke-width='1e300'/></svg>");
    assert_eq!(load_error(svg, "wide.svg", text), "Values exceed permitted range");
}
