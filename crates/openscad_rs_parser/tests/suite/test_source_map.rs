use crate::common::*;

#[test]
fn SourceMap__SingleOriginCombinedStringRoundTrips() {
    let mut sm = SourceMap::new();
    sm.add_origin("a.scad", "cube(1);\n");
    assert_eq!(sm.get_combined_string(), "cube(1);\n");
}

#[test]
fn SourceMap__TwoOriginsAppendInOrder() {
    let mut sm = SourceMap::new();
    sm.add_origin("a.scad", "x = 1;\n");
    sm.add_origin("b.scad", "y = 2;\n");
    assert_eq!(sm.get_combined_string(), "x = 1;\ny = 2;\n");
}

#[test]
fn SourceMap__GetLocationMapsOffsetBackToOrigin() {
    let mut sm = SourceMap::new();
    sm.add_origin("a.scad", "x = 1;\n"); // offsets 0-7
    sm.add_origin("b.scad", "y = 2;\n"); // offsets 7-14
    let pos = sm.get_location(8, None); // 'y' in b.scad's content
    assert_eq!(pos.origin, "b.scad");
    assert_eq!(pos.line, 1);
}

#[test]
fn SourceMap__CreateFromOriginsHelper() {
    let mut sm = create_source_map_from_origins(&[("a.scad", "x = 1;\n"), ("b.scad", "y = 2;\n")], None).unwrap();
    assert_eq!(sm.get_combined_string(), "x = 1;\ny = 2;\n");
}

/// main.scad's source with its includes spliced in, beside a lib.scad.
fn spliced(lib: &str, main: &str) -> (TempDir, String, SourceMap) {
    let dir = TempDir::new();
    dir.write("lib.scad", lib);
    let path = dir.at("main.scad");
    let mut sm = SourceMap::new();
    sm.add_origin(&path, main);
    process_includes(&mut sm, &path, 100).unwrap();
    (dir, path, sm)
}

#[test]
fn SourceMap__ProcessIncludesSplicesFileContentInPlace() {
    let (_dir, _, mut sm) = spliced("y = 2;\n", "x = 1;\ninclude <lib.scad>\nz = 3;\n");
    // The `include <lib.scad>` directive is replaced by lib.scad's content.
    assert_eq!(sm.get_combined_string(), "x = 1;\ny = 2;\nz = 3;\n");
}

#[test]
fn SourceMap__ProcessIncludesThenParsesCleanly() {
    let (_dir, path, mut sm) = spliced("module helper() { cube(1); }\n", "include <lib.scad>\nhelper();\n");
    let code = sm.get_combined_string().to_string();
    let ast = parse_ast(code, &path, Some(&mut sm)).unwrap();
    assert_eq!(ast.len(), 2);
    assert_eq!(ast[0].kind(), NodeKind::ModuleDeclaration);
    assert_eq!(ast[1].kind(), NodeKind::ModularCall);
}

#[test]
fn SourceMap__ProcessIncludesThrowsOnMissingFile() {
    let mut sm = SourceMap::new();
    sm.add_origin("<string>", "include <definitely_missing_xyz.scad>\n");
    assert!(matches!(process_includes(&mut sm, "", 100), Err(Error::Runtime(_))));
}

#[test]
fn SourceMap__ParseErrorAcrossSplicedFilesReportsCorrectOrigin() {
    // lib.scad has a syntax error inside it.
    let (_dir, path, mut sm) = spliced("x = ;\n", "include <lib.scad>\n");
    let code = sm.get_combined_string().to_string();
    match parse_ast(code, &path, Some(&mut sm)) {
        Err(Error::Parse(msg)) => assert!(msg.contains("lib.scad"), "diagnostic should name lib.scad, got: {msg}"),
        _ => panic!("expected ParseError"),
    }
}

#[test]
fn SourceMap__InsertsAtAnOffset() {
    let origins = [("a", "one three"), ("b", "two ")];
    let mut sm = create_source_map_from_origins(&origins, Some(&[0, 9])).unwrap();
    assert_eq!(sm.get_combined_string(), "one threetwo ");
    assert!(create_source_map_from_origins(&origins, Some(&[0])).is_err());
}

#[test]
fn SourceMap__ReplacingTheMiddleOfALineSplitsIt() {
    let mut sm = SourceMap::new();
    sm.add_origin("a", "one XX three\nfour");
    sm.add_origin("c", "\nend");
    sm.add_origin_at("b", "two", Insert { at: Some(4), replace_length: 2, ..Default::default() });
    let text = sm.get_combined_string().to_string();
    assert_eq!(text, "one two three\nfour\nend");
    let at = |word: &str| {
        let p = sm.get_location(text.find(word).unwrap() as i32, None);
        (p.origin.to_string(), p.line, p.column)
    };
    assert_eq!(at("one"), ("a".into(), 1, 1));
    assert_eq!(at("two"), ("b".into(), 1, 1));
    assert_eq!(at("three"), ("a".into(), 1, 8)); // where it stands in its own file
    assert_eq!(at("four"), ("a".into(), 2, 1));
    assert_eq!(at("end"), ("c".into(), 2, 1));
    assert_eq!(sm.get_segments().len(), 4);
    assert_eq!(sm.get_location(999, None).origin, "c"); // past the end
    assert_eq!(SourceMap::new().get_location(0, None).line, Position::default().line);
}

#[test]
fn SourceMap__IncludesInStringsAndCommentsAreText() {
    let main = "s = \"include <lib.scad> \\\" \";\n// include <lib.scad>\n/* include <lib.scad> */\nmyinclude <lib.scad>\n";
    let (_dir, _, mut sm) = spliced("NO", main);
    assert_eq!(sm.get_combined_string(), main);
}

#[test]
fn SourceMap__EndlessIncludesAreAnError() {
    let dir = TempDir::new();
    let path = dir.write("a.scad", "include <a.scad>\nx = 1;\n");
    let mut sm = SourceMap::new();
    sm.add_origin(&path, "include <a.scad>\n");
    let failed = process_includes(&mut sm, &path, 5).unwrap_err().to_string();
    assert!(failed.starts_with("Maximum iterations (5) exceeded"), "{failed}");
}
