//! The program openscad-rs-parser.

use crate::common::*;
use std::io::Write;
use std::process::{Command, Stdio};

/// (exit code, standard output, standard error)
fn run(args: &[&str], input: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_openscad-rs-parser"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes()); // it may end without reading
    let r = child.wait_with_output().unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap().replace("\r\n", "\n");
    (r.status.code().unwrap(), text(r.stdout), text(r.stderr))
}

#[test]
fn ParserCli__WritesJsonYamlOrSource() {
    let code = "x=1; // one\n";
    let ast = parse_src(code);
    let with_comments = get_ast_from_string(code, true, "<string>").unwrap();
    assert_eq!(run(&[], code), (0, ast_to_json_string(&ast, true, 4) + "\n", String::new()));
    assert_eq!(run(&["-j", "-j", "--indent", "1", "-"], code).1, ast_to_json_string(&ast, true, 1) + "\n");
    assert_eq!(run(&["-C"], code).1, ast_to_json_string(&with_comments, true, 4) + "\n");
    assert_eq!(run(&["--yaml"], code).1, ast_to_yaml_string(&ast, true));
    assert_eq!(run(&["-r"], code).1, to_openscad(&with_comments, 4) + "\n");
    assert_eq!(run(&["-r", "-c"], code).1, "x = 1;\n");
}

#[test]
fn ParserCli__ReadsAFileAndItsIncludes() {
    let dir = TempDir::new();
    dir.write("lib.scad", "y = 2;\n");
    let main = dir.write("main.scad", "include <lib.scad>\nx = 1;\n");
    assert_eq!(run(&["-r", &main], "").1, "y = 2;\nx = 1;\n");
    assert!(run(&["-r", "-i", &main], "").1.contains("include <lib.scad>"));
}

#[test]
fn ParserCli__Errors() {
    let failed = |args: &[&str], code, needle: &str| {
        let r = run(args, "x = ;");
        assert!(r.0 == code && r.1.is_empty() && r.2.contains(needle), "{args:?}: {r:?}");
    };
    failed(&[], 1, "Syntax error");
    failed(&["/no/such/file.scad"], 1, "file.scad");
    failed(&["-j", "-y"], 2, "argument -y/--yaml: not allowed with argument -j/--json");
    failed(&["-c", "-C"], 2, "not allowed with argument");
    failed(&["--indent"], 2, "--indent requires a value");
    failed(&["--indent", "x"], 2, "--indent: not a number: 'x'");
    failed(&["a.scad", "b.scad"], 2, "unexpected argument 'b.scad'");
    let help = run(&["--help"], "");
    assert!(help.0 == 0 && help.2.starts_with("usage: openscad-rs-parser"));
}
