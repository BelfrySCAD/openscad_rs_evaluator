use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_use_include.py.

#[test]
fn UseStatement__Use() {
    let ast = parse_src("use <library.scad>");
    let u = cast!(UseStatement, ast[0]);
    assert_eq!(u.filepath.val, "library.scad");
}

#[test]
fn UseStatement__UsePath() {
    let ast = parse_src("use <BOSL2/std.scad>");
    let u = cast!(UseStatement, ast[0]);
    assert_eq!(u.filepath.val, "BOSL2/std.scad");
}

#[test]
fn UseStatement__UseStr() {
    let ast = parse_src("use <library.scad>");
    assert_eq!(ast[0].to_string(), "use <library.scad>");
}

#[test]
fn UseStatement__UseMultiple() {
    let ast = parse_src("use <file1.scad>\nuse <file2.scad>");
    assert_eq!(ast.len(), 2);
    let u0 = cast!(UseStatement, ast[0]);
    let u1 = cast!(UseStatement, ast[1]);
    assert_eq!(u0.filepath.val, "file1.scad");
    assert_eq!(u1.filepath.val, "file2.scad");
}

#[test]
fn UseStatement__UseWithCode() {
    let ast = parse_src("use <file.scad>\nx = 1;");
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(Assignment, ast[1]));
}

#[test]
fn IncludeStatement__Include() {
    let ast = parse_src("include <config.scad>");
    let i = cast!(IncludeStatement, ast[0]);
    assert_eq!(i.filepath.val, "config.scad");
}

#[test]
fn IncludeStatement__IncludePath() {
    let ast = parse_src("include <utils/math.scad>");
    let i = cast!(IncludeStatement, ast[0]);
    assert_eq!(i.filepath.val, "utils/math.scad");
}

#[test]
fn IncludeStatement__IncludeStr() {
    let ast = parse_src("include <config.scad>");
    assert_eq!(ast[0].to_string(), "include <config.scad>");
}

#[test]
fn IncludeStatement__IncludeMultiple() {
    let ast = parse_src("include <file1.scad>\ninclude <file2.scad>");
    assert_eq!(ast.len(), 2);
    assert_eq!(cast!(IncludeStatement, ast[0]).filepath.val, "file1.scad");
    assert_eq!(cast!(IncludeStatement, ast[1]).filepath.val, "file2.scad");
}

#[test]
fn IncludeStatement__IncludeWithCode() {
    let ast = parse_src("include <file.scad>\nx = 1;");
    assert!(is!(IncludeStatement, ast[0]));
    assert!(is!(Assignment, ast[1]));
}

#[test]
fn MixedUseInclude__UseAndInclude() {
    let ast = parse_src("use <lib.scad>\ninclude <config.scad>\ncube(1);");
    assert_eq!(ast.len(), 3);
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(IncludeStatement, ast[1]));
}

#[test]
fn MixedUseInclude__UseThenInclude() {
    let ast = parse_src("use <file1.scad>\ninclude <file2.scad>");
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(IncludeStatement, ast[1]));
}

#[test]
fn MixedUseInclude__IncludeThenUse() {
    let ast = parse_src("include <file1.scad>\nuse <file2.scad>");
    assert!(is!(IncludeStatement, ast[0]));
    assert!(is!(UseStatement, ast[1]));
}

#[test]
fn MixedUseInclude__MultipleMixed() {
    let ast = parse_src("use <file1.scad>\ninclude <file2.scad>\nuse <file3.scad>");
    assert_eq!(ast.len(), 3);
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(IncludeStatement, ast[1]));
    assert!(is!(UseStatement, ast[2]));
}

// BelfrySCAD #1138: as in OpenSCAD, `use`/`include` are keywords only
// before a `<`; anywhere else they are ordinary names.
#[test]
fn UseIncludeAsName__ParameterAndArgumentNamedInclude() {
    let ast = parse_src("module m(include = undef, use = 1) cube(1);\nm(include = true);\nx = include;");
    assert_eq!(ast.len(), 3);
    assert!(is!(Assignment, ast[2]));
}

#[test]
fn UseIncludeAsName__IncludeWithSpaceBeforeAngle() {
    let ast = parse_src("include\n  <a.scad>\nuse<b.scad>");
    assert_eq!(ast.len(), 2);
    assert_eq!(cast!(IncludeStatement, ast[0]).filepath.val, "a.scad");
    assert_eq!(cast!(UseStatement, ast[1]).filepath.val, "b.scad");
}

#[test]
fn UseIncludeAsName__KeywordLocationIsJustTheWord() {
    let ast = parse_src("include   <a.scad>");
    assert_eq!(ast[0].to_string(), "include <a.scad>");
}

// A parse that fails inside a lexer start condition must not leave the next
// parse in it: this used to read `<j@x.com>` in a comment as a file name.
#[test]
fn UseIncludeAsName__FailedParseDoesNotLeakLexerState() {
    assert!(try_parse("include").is_err());
    assert!(try_parse("x = \"unterminated").is_err());
    let ast = parse_src("// Author <j@x.com>\ncube(1);");
    assert_eq!(ast.len(), 1);
}
