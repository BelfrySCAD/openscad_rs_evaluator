//! Seldom taken paths of the DXF importer, through a script that imports a file.

use crate::common::*;

fn dxf_file(entities: &str, blocks: &str) -> String {
    format!(
        "0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}\
        0\nENDSEC\n0\nEOF\n"
    )
}
fn line_ent(x1: i32, y1: i32, x2: i32, y2: i32) -> String {
    format!("0\nLINE\n8\n0\n10\n{x1}\n20\n{y1}\n11\n{x2}\n21\n{y2}\n")
}
fn import_dxf(dxf: &str) -> Section {
    let path = temp_path("case.dxf");
    std::fs::write(&path, dxf).unwrap();
    let e = eval_src(&format!("import(\"{path}\");"));
    let _ = std::fs::remove_file(&path);
    e.bodies.into_iter().next().and_then(|b| b.section).unwrap_or_default()
}

// An ARC from 270 to 90 degrees and an ELLIPSE from pi to 0 both wrap
// through zero, counter-clockwise. Bounds are OpenSCAD 2026.11-RC1's for
// the same files.
#[test]
fn DxfImport__ArcsAndEllipsesEndingBeforeTheyStartWrapAround() {
    let arc = import_dxf(&dxf_file("0\nARC\n8\n0\n10\n0\n20\n0\n40\n100\n50\n270\n51\n90\n", "")).bounds();
    assert_near!(arc.min.x, 0.0, 1e-3);
    assert_near!(arc.max.x, 99.4521, 1e-3);
    assert_near!(arc.min.y, -100.0, 1e-3);
    assert_near!(arc.max.y, 100.0, 1e-3);
    let ellipse = "0\nELLIPSE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n40\n0.5\n41\n3.141592653589793\n42\n0\n";
    let ell = import_dxf(&dxf_file(ellipse, "")).bounds();
    assert_near!(ell.min.x, -10.0, 1e-3);
    assert_near!(ell.max.x, 10.0, 1e-3);
    assert_near!(ell.min.y, -4.97266, 1e-3);
    assert_near!(ell.max.y, 0.0, 1e-3);
}

// An INSERT of a block nobody defined draws nothing, and a block that
// inserts itself stops expanding rather than recursing forever; neither
// disturbs the triangle beside it (OpenSCAD 2026.11-RC1 agrees for the
// missing block). A blank group-code line is skipped.
#[test]
fn DxfImport__MissingAndSelfInsertingBlocksDrawNothing() {
    let tri = line_ent(0, 0, 10, 0) + &line_ent(10, 0, 10, 10) + "\n\n" + &line_ent(10, 10, 0, 0);
    let own = "0\nBLOCK\n8\n0\n2\nloop\n70\n0\n10\n0\n20\n0\n\
        0\nINSERT\n8\n0\n2\nloop\n10\n0\n20\n0\n0\nENDBLK\n";
    let inserts = "0\nINSERT\n8\n0\n2\nnone\n10\n0\n20\n0\n0\nINSERT\n8\n0\n2\nloop\n10\n0\n20\n0\n";
    assert_near!(import_dxf(&dxf_file(&(tri + inserts), own)).area(), 50.0, 1e-9);
}

// A group code that is not a number ends the file there; OpenSCAD 2026.11-RC1
// draws the same triangle alone (and also warns "Illegal ID", which this
// importer does not).
#[test]
fn DxfImport__ANonNumericGroupCodeEndsTheFile() {
    let tri = line_ent(0, 0, 10, 0) + &line_ent(10, 0, 10, 10) + &line_ent(10, 10, 0, 0);
    let square = line_ent(20, 0, 30, 0)
        + &line_ent(30, 0, 30, 10)
        + &line_ent(30, 10, 20, 10)
        + &line_ent(20, 10, 20, 0);
    assert_near!(import_dxf(&dxf_file(&(tri + "0\nPOINT\nxyz\nnope\n" + &square), "")).area(), 50.0, 1e-9);
}
