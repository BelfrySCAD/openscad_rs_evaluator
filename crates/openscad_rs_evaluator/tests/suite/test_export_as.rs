//! export_as(): names for the objects of a file.

use crate::common::*;
use crate::test_export::{count_of, read_text};
use openscad_rs_evaluator::export::*;
use openscad_rs_evaluator::import_mesh::load_three_mf;
use openscad_rs_evaluator::zip_stored::read_stored_zip_entry;

fn objects(code: &str, components: bool, colors: bool) -> Vec<ExportObject> {
    split_bodies_for_export(&evaluate_src(code).bodies, components, colors).unwrap().0
}
fn names(code: &str, components: bool, colors: bool) -> Vec<String> {
    objects(code, components, colors).into_iter().map(|o| o.name).collect()
}
fn warnings_of(code: &str) -> Vec<String> {
    evaluate_src(code).messages()
}

/// The 3MF model XML for `code` from <resources> on, and its slicer part
/// names (Metadata/model_settings.config), "" when it has none.
fn three_mf_files_of(code: &str, components: bool) -> (String, String) {
    let path = temp_path("export_as_nested.3mf");
    write_three_mf(&path, &objects(code, components, true)).unwrap();
    let text = |name: &str| read_stored_zip_entry(&path, name).map(|b| String::from_utf8(b).unwrap());
    let xml = text("3D/3dmodel.model").unwrap();
    let settings = text("Metadata/model_settings.config").unwrap_or_default();
    assert_eq!(!load_three_mf(&path).unwrap().tris.is_empty(), true);
    std::fs::remove_file(&path).unwrap();
    (xml[xml.find("<resources>").unwrap()..].into(), settings)
}
fn three_mf_of(code: &str, components: bool) -> String {
    three_mf_files_of(code, components).0
}

#[test]
fn ExportAs__TouchingNamedPartsStaySeparate() {
    // Same colour, sharing a face: without names these weld into one object.
    assert_eq!(
        names(r#"export_as("jar") cube(10); export_as("lid") translate([10,0,0]) cube(10);"#, false, true),
        ["jar", "lid"]
    );
}

#[test]
fn ExportAs__NameSurvivesTransformsAndColor() {
    assert_eq!(names(r#"translate([5,0,0]) color("red") export_as("jar") rotate(10) cube(10);"#, false, true), ["jar"]);
}

#[test]
fn ExportAs__UnnamedGeometryKeepsAutomaticNaming() {
    assert_eq!(names(r#"export_as("jar") cube(10); translate([20,0,0]) cube(10);"#, false, true), ["jar", ""]);
}

#[test]
fn ExportAs__NamedPartIsOneObjectEvenWithColorsNotSplit() {
    assert_eq!(
        names(r#"export_as("jar") cube(10); export_as("lid") translate([10,0,0]) cube(10);"#, false, false),
        ["jar", "lid"]
    );
}

#[test]
fn ExportAs__PiecesOfOnePartAreNumbered() {
    let code = r#"export_as("leg") { cube(1); translate([5,0,0]) cube(1); }"#;
    // A named part follows the components option like unnamed geometry:
    // one object unsplit, numbered pieces split.
    assert_eq!(names(code, false, true), ["leg"]);
    assert_eq!(names(code, true, true), ["leg_1", "leg_2"]);
    assert_eq!(names(r#"export_as("leg") cube(1);"#, false, true), ["leg"]);
}

#[test]
fn ExportAs__InnerNameIsAPartOfTheOuter() {
    let e = evaluate_src(r#"export_as("kit") { export_as("jar") cube(1); translate([5,0,0]) cube(1); }"#);
    let objs = split_bodies_for_export(&e.bodies, false, true).unwrap().0;
    assert_eq!(objs.len(), 2);
    assert_eq!(objs[0].name, "jar");
    assert_eq!(objs[0].owners, ["kit"]);
    // kit's own cube is a part of kit, not a sibling of it.
    assert_eq!(objs[1].name, "kit");
    assert_eq!(objs[1].owners, ["kit"]);
}

#[test]
fn ExportAs__ThreeMfNestsPartsAsComponents() {
    let xml = three_mf_of(
        r#"export_as("kit") { cube(1); translate([5,0,0]) export_as("jar") { cube(1); translate([0,5,0]) export_as("lid") cube(1); } }"#,
        false,
    );
    // Meshes 2 (kit's own), 4 (jar's own), 6 (lid); then jar's group 7 =
    // {4, 6} (deepest first), then kit 8 = {2, 7}. Only kit is placed.
    assert!(xml.contains(
        "<object id=\"7\" type=\"model\" name=\"jar\"><components><component objectid=\"4\"/><component \
         objectid=\"6\"/></components></object>"
    ));
    assert!(xml.contains(
        "<object id=\"8\" type=\"model\" name=\"kit\"><components><component objectid=\"2\"/><component \
         objectid=\"7\"/></components></object>"
    ));
    assert!(xml.contains("<build><item objectid=\"8\"/></build>"));
}

#[test]
fn ExportAs__ThreeMfNamesNestedPartsForTheSlicer() {
    let (_, settings) = three_mf_files_of(
        r#"export_as("kit") { cube(1); translate([5,0,0]) export_as("jar") { cube(1); translate([0,5,0]) export_as("lid") cube(1); } }"#,
        false,
    );
    // The placed object by its id, every mesh under it (however deep) by
    // its own id, each with its leaf name.
    assert_eq!(
        settings,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <config>\n  <object id=\"8\">\n    <metadata key=\"name\" value=\"kit\"/>\n    <part id=\"2\" \
         subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"kit\"/>\n    </part>\n    <part \
         id=\"4\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"jar\"/>\n    </part>\n    \
         <part id=\"6\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"lid\"/>\n    \
         </part>\n  </object>\n</config>\n"
    );
    // Split pieces keep their numbered names.
    let legs = three_mf_files_of(r#"export_as("a") export_as("leg") { cube(1); translate([5,0,0]) cube(1); }"#, true).1;
    assert!(legs.contains("value=\"leg_1\""));
    assert!(legs.contains("value=\"leg_2\""));
}

#[test]
fn ExportAs__ThreeMfFlatNamesAreUnchanged() {
    let xml = three_mf_of(
        r#"export_as("jar") cube(1); export_as("lid") translate([5,0,0]) cube(1); translate([9,0,0]) cube(1);"#,
        false,
    );
    assert_eq!(count_of(&xml, "<components>"), 0);
    assert_eq!(three_mf_files_of(r#"export_as("jar") cube(1); translate([5,0,0]) cube(1);"#, false).1, "");
    assert!(xml.contains("<build><item objectid=\"2\"/><item objectid=\"4\"/><item objectid=\"6\"/></build>"));
}

#[test]
fn ExportAs__PiecesAreNumberedWithinAPart() {
    let code = r#"export_as("a") export_as("leg") { cube(1); translate([5,0,0]) cube(1); } export_as("b") translate([0,9,0]) export_as("leg") cube(1);"#;
    // leg under a and leg under b are two parts: neither is numbered for the
    // other, but a's leg in two pieces is.
    assert_eq!(names(code, false, true), ["leg", "leg"]);
    assert_eq!(names(code, true, true), ["leg_1", "leg_2", "leg"]);
    let xml = three_mf_of(code, true);
    assert_eq!(count_of(&xml, "<item objectid="), 2);
}

#[test]
fn ExportAs__DuplicateWarningIsKeyedByPath() {
    assert!(
        !(any_contains(
            &warnings_of(
                r#"export_as("a") export_as("leg") cube(1); export_as("b") translate([0,9,0]) export_as("leg") cube(1);"#
            ),
            "used more than once"
        ))
    );
    assert!(any_contains(
        &warnings_of(r#"export_as("a") { export_as("leg") cube(1); translate([0,9,0]) export_as("leg") cube(1); }"#),
        "export_as(\"leg\") is used more than once"
    ));
}

#[test]
fn ExportAs__NameInsideAMergingOperationWarns() {
    let log = warnings_of(r#"union() { export_as("jar") cube(1); cube(2); }"#);
    assert!(any_contains(&log, "export_as(\"jar\") is inside union()"));
    // Through a user module too: the module is not the merger, union() is.
    assert!(any_contains(
        &warnings_of(r#"module m() export_as("a") cube(1); difference() { m(); cube(0.5); }"#),
        "export_as(\"a\") is inside difference()"
    ));
}

#[test]
fn ExportAs__DuplicateNameWarnsAndMerges() {
    let code = r#"export_as("jar") cube(1); export_as("jar") translate([5,0,0]) cube(1);"#;
    assert!(any_contains(&warnings_of(code), "export_as(\"jar\") is used more than once"));
    // One name, two disjoint pieces: one object, or numbered pieces when split.
    assert_eq!(names(code, false, true), ["jar"]);
    assert_eq!(names(code, true, true), ["jar_1", "jar_2"]);
}

#[test]
fn ExportAs__MissingNameWarns() {
    assert!(any_contains(&warnings_of("export_as() cube(1);"), "export_as() needs a non-empty name string"));
    assert_eq!(names("export_as() cube(1);", false, true), [""]);
}

#[test]
fn ExportAs__WritersCarryTheName() {
    let e = evaluate_src(r#"export_as("big jar") cube(10); export_as("a&b") translate([20,0,0]) cube(1);"#);
    let written = |name: &str| {
        let path = temp_path(name);
        export_model(&path, &e.bodies, &ExportOptions::default()).unwrap();
        read_text(&path)
    };
    let obj = written("export_as.obj");
    assert!(obj.contains("o big_jar\n"));
    let amf = written("export_as.amf");
    assert!(amf.contains("<metadata type=\"name\">a&amp;b</metadata>"));
}

#[test]
fn ExportAs__FeatureIsAdvertised() {
    assert!(any_contains(&warnings_of(r#"echo(supported_feature("export-as"));"#), "ECHO: 1"));
}

#[test]
fn ExportAs__PartWithCutFacesIsOneObject() {
    // #1211: a difference()'s cut faces give it per-triangle colour, which
    // kept it apart from the rest of its part, numbered A_1 and A_2 unless
    // the script added union(). Now one object, as with union(), with the
    // cut faces still in their own colour.
    let body = "cube(10); translate([10,0,0]) difference() { cube(10); translate([5,5,5]) cube(10); }";
    let part = format!("export_as(\"A\") {{ {body} }}");
    assert_eq!(names(&part, false, true), ["A"]);
    assert_eq!(names(&format!("module m() {{ {body} }} export_as(\"A\") m();"), false, true), ["A"]);
    let e = evaluate_src(&part);
    let objs = split_bodies_for_export(&e.bodies, false, true).unwrap().0;
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0].tri_colors.len() * 3, objs[0].tris.len());
    assert_eq!(objs[0].tri_colors.iter().filter(|c| **c == CUT_FACE_COLOR).count(), 6);
    // Plain colours still split a part by colour.
    assert_eq!(
        names(r#"export_as("A") { color("red") cube(1); color("blue") translate([1,0,0]) cube(1); }"#, false, true),
        ["A_1", "A_2"]
    );
}
