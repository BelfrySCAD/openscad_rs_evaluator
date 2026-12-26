//! Names and text that are not ASCII.

use crate::common::*;
use crate::test_use::FileRun;
use openscad_rs_evaluator::export::{export_model, ExportOptions};
use openscad_rs_evaluator::utf8::*;
use openscad_rs_parser::get_ast_from_file;

// BelfrySCAD #1185: a script in a folder with a non-ASCII name could not be
// read on Windows, nor could anything it used, imported or exported there.
// Paths arrive as UTF-8, and std::filesystem, fstream and fopen read a
// narrow string in the ANSI code page on Windows. Only the Windows runner
// can fail this; elsewhere narrow strings are UTF-8 already.

#[test]
fn Utf8Paths__AScriptInANonAsciiFolderUsesImportsAndExports() {
    let dir = temp_path("тест ü");
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(format!("{dir}/{name}"), text).unwrap();
    write("lib.scad", "module m() cube(1);\n");
    write("h.dat", "0 1\n1 2\n");
    write(
        "tet.stl",
        "solid t\nfacet normal 0 0 -1\nouter loop\n\
         vertex 0 0 0\nvertex 0 1 0\nvertex 1 0 0\n\
         endloop\nendfacet\nfacet normal 0 -1 0\nouter loop\n\
         vertex 0 0 0\nvertex 1 0 0\nvertex 0 0 1\n\
         endloop\nendfacet\nfacet normal -1 0 0\nouter loop\n\
         vertex 0 0 0\nvertex 0 0 1\nvertex 0 1 0\n\
         endloop\nendfacet\nfacet normal 1 1 1\nouter loop\n\
         vertex 1 0 0\nvertex 0 1 0\nvertex 0 0 1\n\
         endloop\nendfacet\nendsolid t\n",
    );
    write(
        "main.scad",
        "use <lib.scad>\nm();\ntranslate([5, 0, 0]) import(\"tet.stl\");\n\
         translate([10, 0, 0]) surface(\"h.dat\");\n",
    );
    let main = format!("{dir}/main.scad");

    let ast = get_ast_from_file(&main, false, true).unwrap();
    let mut run = FileRun::new(&ast, &main, EvalOptions::default());
    let bodies = run.run(true);

    assert_eq!(*run.log.borrow(), [""; 0]);
    let solids = bodies.iter().filter(|b| b.body.as_ref().is_some_and(|s| !s.is_empty())).count();
    assert_eq!(solids, 3); // the used module's cube, the STL and the surface

    let out = format!("{dir}/выход.stl");
    export_model(&out, &bodies, &ExportOptions::default()).unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > 0);

    std::fs::remove_dir_all(&dir).unwrap();
}

// The string helpers count and index CHARACTERS, not bytes, for every
// encoded length, and step over a malformed sequence instead of stalling.
#[test]
fn Utf8__EncodesEachLengthAndIndexesByCharacter() {
    let char_at = |s: &str, i: usize| utf8_chars(s).nth(i).unwrap_or("").to_string();
    assert_eq!(utf8_encode(0x41), "A");
    assert_eq!(utf8_encode(0xE9).as_bytes(), b"\xC3\xA9"); // é
    assert_eq!(utf8_encode(0x20AC).as_bytes(), b"\xE2\x82\xAC"); // €
    assert_eq!(utf8_encode(0x1F600).as_bytes(), b"\xF0\x9F\x98\x80"); // 😀
    let s = String::from("A") + &utf8_encode(0xE9) + &utf8_encode(0x20AC) + &utf8_encode(0x1F600);
    assert!(!s.is_ascii());
    assert_eq!(utf8_length(&s), 4);
    assert_eq!(char_at(&s, 2), "€");
    assert_eq!(char_at(&s, 4), "");
    assert_eq!(utf8_chars(&s).collect::<Vec<_>>(), ["A", "é", "€", "😀"]);
    assert_eq!(char_at("abc", 1), "b");
    assert_eq!(char_at("abc", 3), "");
    assert_eq!(utf8_chars("ab").collect::<Vec<_>>(), ["a", "b"]);
}
