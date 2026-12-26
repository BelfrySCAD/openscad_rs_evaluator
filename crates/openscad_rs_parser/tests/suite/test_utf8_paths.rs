// A script in a folder with a non-ASCII name parses, with its includes.
use crate::common::*;
use std::path::Path;

#[test]
fn Utf8Paths__ConvertRoundTrips() {
    let s = Path::new("тест ü").to_str().unwrap();
    assert_eq!(s, "тест ü");
    assert_eq!(join("/a", s), "/a/тест ü");
}

#[test]
fn Utf8Paths__AFileInANonAsciiFolderParsesWithItsIncludes() {
    let d = TempDir::new();
    let main = d.write("тест ü/main.scad", "include <inc.scad>\nx = y;\n");
    let inc = d.write("тест ü/inc.scad", "y = 1;\n");
    let ast = get_ast_from_file(&main, false, true).unwrap();
    assert_eq!(ast.len(), 2); // the include's `y = 1;`, then `x = y;`
    assert_eq!(get_program_from_file(&main, false).unwrap().nodes.len(), 2);
    assert_eq!(find_library_file(&main, "inc.scad").unwrap(), Some(inc));
}
