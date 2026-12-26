// `include <./a.scad>` inside a.scad, or the same file spelled through
// `x/../`, is the same file: included once, not a fresh one each time with
// a longer path.
use crate::common::*;

// Two spellings of itself, so each level used to double the paths tried.
const SELF: &str = "include <./a.scad>\ninclude <x/../a.scad>\nx = 1;\n";

fn dir() -> (TempDir, String) {
    let d = TempDir::new();
    std::fs::create_dir(d.0.join("x")).unwrap();
    let a = d.write("a.scad", SELF);
    (d, a)
}

#[test]
fn IncludeCycle__ASelfIncludeSpelledTwoWaysIsIncludedOnce() {
    let (_d, a) = dir();
    assert_eq!(get_program_from_file(&a, false).unwrap().nodes.len(), 1); // x = 1, once
}

#[test]
fn IncludeCycle__TheUncachedPathIncludesItOnceToo() {
    let (_d, a) = dir();
    assert_eq!(get_ast_from_file(&a, false, true).unwrap().len(), 1); // x = 1
}
