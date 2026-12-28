//! The command line and its debugger, run in this process.
#![allow(non_snake_case)]

use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugFrame, DebugStop, ErrorStop, PostRunAction};
use openscad_rs_evaluator::debug_repl::{DebugRepl, Input, Output};
use openscad_rs_evaluator::eval_error::{CallStackFrame, FrameKind};
use openscad_rs_evaluator::export::EXPORT_EXTENSIONS;
use openscad_rs_evaluator::value::fmt_value;
use openscad_rs_evaluator_cli::{lines_input, run_cli};
use std::cell::RefCell;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;

const CUBE: &str = "cube([10, 10, 10]);\n";
const MODULE: &str = "width = 10;\ncube([width, width, width]);\necho(\"hi\");\n";
// A function and a module have one name.
const AMBIGUOUS_NAME: &str = concat!(
    "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
    "module thing(x) {\n",
    "    cube(x);\n",
    "}\n",
    "module fib() {\n",
    "    sphere(1);\n",
    "}\n",
    "thing(1);\n",
);
const TWO_FUNCTION: &str = concat!(
    "function zeta(x) = x + 1;\n",
    "function alpha(x) = zeta(x) * 2;\n",
    "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
    "cube([alpha(1) + fib(5), 1, 1]);\n",
);

/// A directory of the test's own: many use the same file names.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
thread_local! {
    static SCRATCH: Scratch = {
        let test = std::thread::current().name().unwrap_or("").to_string();
        let dir = std::env::temp_dir().join(format!("oscad_rs_cli_test_{}_{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    };
}
fn scratch(name: &str) -> String {
    SCRATCH.with(|s| s.0.join(name).to_str().unwrap().replace('\\', "/")) // `\` begins an escape
}
fn write_script(name: &str, text: &str) -> String {
    let path = scratch(name);
    std::fs::write(&path, text).unwrap();
    path
}
fn exists(path: &str) -> bool {
    Path::new(path).exists()
}
fn file_size(path: &str) -> u64 {
    std::fs::metadata(path).unwrap().len()
}
fn read(path: &str) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into()
}

struct Ran {
    code: i32,
    out: String,
    err: String,
}
fn feed_input(lines: &[&str], out: Output) -> Input {
    lines_input(Cursor::new(lines.iter().map(|l| format!("{l}\n")).collect::<String>()), out)
}
fn run_with(args: &[&str], input: &[&str]) -> Ran {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (out, mut err) = (Rc::new(RefCell::new(vec![])), vec![]);
    let code = run_cli(&args, feed_input(input, out.clone()), out.clone(), &mut err);
    let [out, err] = [out.take(), err].map(|b| String::from_utf8(b).unwrap());
    Ran { code, out, err }
}
fn run(args: &[&str]) -> Ran {
    run_with(args, &[])
}

/// The rows of a CSV report without its header, as fields. None of them may need quotes.
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).skip(1);
    lines.map(|l| l.split(',').map(String::from).collect()).collect()
}
fn profile_csv(name: &str, options: &[&str]) -> String {
    let src = write_script(&format!("{name}.scad"), TWO_FUNCTION);
    let (out, report) = (scratch(&format!("{name}_out.stl")), scratch(&format!("{name}_out.csv")));
    let args = [&[&*src, "-o", &out, "--profile", &report, "--profile-format", "csv"], options].concat();
    if run(&args).code == 0 { read(&report) } else { String::new() }
}

#[test]
fn CliExportFormats__StlExport() {
    let src = write_script("cube.scad", CUBE);
    let out = scratch("cube_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliExportFormats__ObjExport() {
    let src = write_script("cube_obj.scad", CUBE);
    let out = scratch("cube_out.obj");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    let obj = read(&out);
    assert!(obj.starts_with("mtllib "));
    assert!(obj.contains("\no object_1\n"));
    assert!(obj.contains("\nv "));
    assert!(obj.contains("\nf "));
    let mtl = scratch("cube_out.mtl");
    assert!(exists(&mtl));
}

#[test]
fn CliExportFormats__PlyExport() {
    let src = write_script("cube_ply.scad", CUBE);
    let out = scratch("cube_out.ply");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(read(&out).starts_with("ply\nformat binary_little_endian 1.0\n"));
}

#[test]
fn CliExportFormats__VrmlExport() {
    let src = write_script("cube_wrl.scad", CUBE);
    let out = scratch("cube_out.wrl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    let wrl = read(&out);
    assert!(wrl.starts_with("#VRML V2.0 utf8\n"));
    assert!(wrl.contains("IndexedFaceSet"));
}

#[test]
fn CliExportFormats__X3dExport() {
    let src = write_script("cube_x3d.scad", CUBE);
    let out = scratch("cube_out.x3d");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    let x3d = read(&out);
    assert!(x3d.contains("<X3D profile=\"Interchange\" version=\"3.3\">"));
    assert!(x3d.contains("<IndexedFaceSet"));
}

#[test]
fn CliExportFormats__AsciiStlExport() {
    let src = write_script("cube_astl.scad", CUBE);
    let out = scratch("cube_ascii.stl");
    let r = run(&[&src, "-o", &out, "--ascii-stl"]);
    assert_eq!(r.code, 0);
    assert!(read(&out).starts_with("solid OpenSCAD_Model\n"));
}

#[test]
fn CliExportFormats__OffExport() {
    let src = write_script("cube.scad", CUBE);
    let out = scratch("cube_out.off");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(read(&out).starts_with("OFF\n"));
}

#[test]
fn CliExportFormats__ThreeMfExport() {
    let src = write_script("cube.scad", CUBE);
    let out = scratch("cube_out.3mf");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliExportFormats__EveryLibraryFormatIsInferredFromItsExtension() {
    let cube = write_script("cube.scad", CUBE);
    let square = write_script("square.scad", "square(5);");
    for ext in EXPORT_EXTENSIONS {
        let src = if [".svg", ".pdf", ".dxf"].contains(&ext) { &square } else { &cube };
        let out = scratch(&format!("infer_out{ext}"));
        let r = run(&[src, "-o", &out]);
        assert_eq!(r.code, 0, "{ext}: {}", r.err);
        assert!(exists(&out), "{ext}");
    }
}

#[test]
fn CliExportFormats__UnrecognizedExtensionErrors() {
    let src = write_script("cube.scad", CUBE);
    let out = scratch("cube_out.xyz");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 1);
    assert!(!exists(&out));
    assert!(r.err.contains("cannot infer output format"));
}

#[test]
fn CliExportFormats__ExplicitFormatOverridesExtension() {
    let src = write_script("cube.scad", CUBE);
    let out = scratch("cube_out.mesh");
    let r = run(&[&src, "-o", &out, "--format", "stl"]);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliProfile__WritesReportWithCallSiteAndSummary() {
    let src = write_script("profile.scad", concat!(
            "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
            "cube([fib(4)+1, 1, 1]);\n",
        ));
    let out = scratch("profile_out.stl");
    let report = scratch("profile_out.txt");
    let r = run(&[&src, "-o", &out, "--profile", &report]);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(exists(&report));
    let text = read(&report);
    assert!(text.contains("Profile report for"));
    assert!(text.contains("Total time:"));
    assert!(text.contains("fib"));
}

#[test]
fn CliProfile__UnwritableProfilePathReturns1() {
    let src = write_script("profile2.scad", CUBE);
    let out = scratch("profile2_out.stl");
    let bad_path = scratch("no_such_dir_xyz/p.txt");
    let r = run(&[&src, "-o", &out, "--profile", &bad_path]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("error:"));
}

#[test]
fn CliProfile__SortCallsOrdersHigherCallCountFirst() {
    let src = write_script("profile3.scad", concat!(
            "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
            "cube([fib(6)+1, 1, 1]);\n",
        ));
    let out = scratch("profile3_out.stl");
    let report = scratch("profile3_out.txt");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-sort", "calls"]);
    assert_eq!(r.code, 0);
    let text = read(&report);
    let recursive_row = text.find("profile3.scad:1");
    let toplevel_row = text.find("profile3.scad:2");
    assert!(recursive_row.is_some());
    assert!(toplevel_row.is_some());
    assert!(recursive_row < toplevel_row);
}

#[test]
fn CliProfile__MinCallsFiltersOutLowVolumeCallSites() {
    let src = write_script("profile4.scad", concat!(
            "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
            "cube([fib(6)+1, 1, 1]);\n",
        ));
    let out = scratch("profile4_out.stl");
    let report = scratch("profile4_out.txt");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-min-calls", "10"]);
    assert_eq!(r.code, 0);
    let text = read(&report);
    assert!(text.contains("profile4.scad:1"));
    assert!(!text.contains("profile4.scad:2"));
}

#[test]
fn CliProfile__CsvFormatWritesHeaderAndCommaSeparatedRows() {
    let src = write_script("profile5.scad", concat!(
            "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
            "cube([fib(4)+1, 1, 1]);\n",
        ));
    let out = scratch("profile5_out.stl");
    let report = scratch("profile5_out.csv");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-format", "csv"]);
    assert_eq!(r.code, 0);
    let text = read(&report);
    assert!(text.contains("# total_time,"));
    assert!(text.contains("kind,name,caller,call_origin,call_line,call_column,call_count,self_time,cumulative_time\n"));
    assert!(text.contains("function,fib,"));
}

#[test]
fn CliProfile__InvalidProfileSortReturns1() {
    let src = write_script("profile6.scad", CUBE);
    let out = scratch("profile6_out.stl");
    let report = scratch("profile6_out.txt");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-sort", "bogus"]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("--profile-sort"));
    assert!(!exists(&report));
}

#[test]
fn CliProfile__InvalidProfileFormatReturns1() {
    let src = write_script("profile7.scad", CUBE);
    let out = scratch("profile7_out.stl");
    let report = scratch("profile7_out.txt");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-format", "bogus"]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("--profile-format"));
    assert!(!exists(&report));
}

#[test]
fn CliProfile__SortCumulativeOrdersRowsByCumulativeTimeDescending() {
    let rows = csv_rows(&profile_csv("profile8", &["--profile-sort", "cumulative"]));
    assert!(rows.len() >= 3);
    let time = |i: usize| rows[i][8].parse::<f64>().unwrap();
    for i in 1..rows.len() {
        assert_eq!(rows[i].len(), 9);
        assert!(time(i - 1) >= time(i), "row {i}");
    }
}

#[test]
fn CliProfile__SortNameOrdersRowsAlphabetically() {
    let rows = csv_rows(&profile_csv("profile9", &["--profile-sort", "name"]));
    assert!(rows.len() >= 3);
    let names: Vec<&String> = rows.iter().map(|r| &r[1]).collect();
    assert!(names.is_sorted());
    assert!(names.iter().any(|n| *n == "alpha"));
    assert!(names.iter().any(|n| *n == "zeta"));
    // Two calls with one name on one line are in the order of their columns.
    let of_fib = rows.iter().filter(|r| r[1] == "fib" && r[4] == "3");
    let columns: Vec<i32> = of_fib.map(|r| r[5].parse().unwrap()).collect();
    assert_eq!(columns.len(), 2);
    assert!(columns[0] < columns[1]);
}

#[test]
fn CliProfile__MinSelfFiltersByThreshold() {
    assert!(csv_rows(&profile_csv("profile10", &["--profile-min-self", "0"])).len() >= 3);
    let none = profile_csv("profile11", &["--profile-min-self", "1e9"]);
    assert!(none.contains("kind,name,caller"));
    assert!(csv_rows(&none).is_empty(), "{none}");
}

#[test]
fn CliProfile__NonNumericThresholdsReturn1() {
    let src = write_script("profile12.scad", CUBE);
    let out = scratch("profile12_out.stl");
    let report = scratch("profile12_out.txt");
    let bad = [
        ("--profile-min-self", "abc"),
        ("--profile-min-self", "1.5x"),
        ("--profile-min-calls", "ten"),
        ("--profile-min-calls", "3.5"),
    ];
    for (option, value) in bad {
        let r = run(&[&src, "-o", &out, "--profile", &report, option, value]);
        assert_eq!(r.code, 1);
        let kind = if option == "--profile-min-self" { "a number" } else { "an integer" };
        assert_eq!(r.err, format!("error: {option} must be {kind} (got '{value}')\n"));
        assert!(!exists(&report));
        assert!(!exists(&out));
    }
}

#[test]
fn CliProfile__CsvQuotesAFieldHoldingACommaOrQuote() {
    // The path of the script is a field.
    let name = if cfg!(windows) { "prof,ile.scad" } else { "prof,i\"le.scad" };
    let src = write_script(name, "function f(x) = x;\ncube([f(1), 1, 1]);\n");
    let out = scratch("profile13_out.stl");
    let report = scratch("profile13_out.csv");
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-format", "csv"]);
    assert_eq!(r.code, 0, "{}", r.err);
    let text = read(&report);
    let quoted = src.replace('"', "\"\"");
    assert!(text.contains(&format!("function,f,<toplevel>,\"{quoted}\",2,")), "{text}");
}

#[test]
fn CliArguments__MissingInputOrOutputPrintsUsage() {
    for args in [&[][..], &["in.scad"], &["-o", "out.stl"]] {
        let r = run(args);
        assert_eq!(r.code, 1);
        assert!(r.err.starts_with("usage: openscad-cpp-evaluator <input.scad> -o <output> [--format "), "{}", r.err);
        let formats = EXPORT_EXTENSIONS.map(|e| &e[1..]).join("|");
        assert!(r.err.contains(&format!("[--format {formats}]")), "{}", r.err);
        assert!(r.err.contains("[--strict-commas]"));
        assert!(r.out.is_empty());
    }
}

#[test]
fn CliArguments__StrictCommasRejectsATrailingComma() {
    let src = write_script("trailing_comma.scad", "cube([1, 1, 1],);\n");
    let out = scratch("trailing_comma_out.stl");
    {
        let r = run(&[&src, "-o", &out, "--strict-commas"]);
        assert_eq!(r.code, 1);
        assert!(!exists(&out));
        assert!(!r.err.is_empty());
    }
    {
        let r = run(&[&src, "-o", &out]);
        assert_eq!(r.code, 0);
        assert!(exists(&out));
    }
}

#[test]
fn CliUseStatement__InjectsModuleAndExports() {
    let lib = write_script("use_lib.scad", "module lib_cube(s) { cube(s); }\n");
    let main = write_script("use_main.scad", &format!("use <{lib}>\nlib_cube(5);\n"));
    let out = scratch("use_main_out.stl");
    let r = run(&[&main, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliErrorHandling__SyntaxErrorReturns1() {
    let src = write_script("bad.scad", "cube([10,10,10]\n");
    let out = scratch("bad_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 1);
    assert!(!exists(&out));
}

#[test]
fn CliErrorHandling__EvalErrorReturns1AndPrintsToStderr() {
    let src = write_script("err.scad", "assert(false, \"boom\");\n");
    let out = scratch("err_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("boom"));
}

#[test]
fn CliErrorHandling__TwoDimensionalModelToStlReturns1() {
    let src = write_script("flat.scad", "square(5);\n");
    let out = scratch("flat_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 1);
    assert_eq!(r.err, "ERROR: Current top level object is not a 3D object.\n");
    assert!(!r.out.contains("Exported to"));
}

#[test]
fn CliErrorHandling__ExportWarningsGoToStderrAndStillExport() {
    let src = write_script("open_surface.scad", "polyhedron([[0,0,0],[1,0,0],[0,1,0]], [[0,1,2]]);\n");
    let out = scratch("open_surface_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(r.err.contains("WARNING: export: part 1 is not a closed solid"));
    assert!(r.out.contains(&format!("Exported to {out}")));
    assert!(exists(&out));
}

#[test]
fn CliErrorHandling__EchoGoesToStdout() {
    let src = write_script("echo.scad", MODULE);
    let out = scratch("echo_out.stl");
    let r = run(&[&src, "-o", &out]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("ECHO: \"hi\""));
}

// A run stops at its first statement.
#[test]
fn CliDebugRepl__BreakpointThenContinueExports() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["break 2", "run", "continue", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliDebugRepl__PrintShowsVariableAfterAssignment() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "next", "print width", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("$1 = 10"));
}

#[test]
fn CliDebugRepl__QuitMidDebugAbortsWithoutExporting() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 1);
    assert!(!exists(&out));
}

#[test]
fn CliDebugRepl__QuitBeforeRunExitsCleanlyWithoutExporting() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(!exists(&out));
}

#[test]
fn CliDebugRepl__SetOverridesVariableOnResume() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.off");
    let input = ["break 2", "run", "continue", "set width=2", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);

    let off = read(&out);
    let coordinates = off.lines().skip(2).filter(|l| !l.starts_with("3 ")).flat_map(str::split_whitespace);
    let largest = coordinates.map(|v| v.parse::<f64>().unwrap().abs()).fold(0.0, f64::max);
    assert_eq!(largest, 2.0); // 10 is what the script says
}

#[test]
fn CliDebugRepl__ErrorBreakLetsUserInspectThenAborts() {
    let src = write_script("err.scad", "assert(false, \"boom\");\n");
    let out = scratch("err_out.stl");
    let input = ["run", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("boom"));
}

// `cube(s);` is only in the used file.
#[test]
fn CliDebugRepl__ListShowsSourceFromUseInjectedFileWhenPausedThere() {
    let lib = write_script("dbg_lib.scad", "module lib_cube(s) {\n    cube(s);\n}\n");
    let src = write_script("dbg_main.scad", &format!("use <{lib}>\nlib_cube(5);\n"));
    let out = scratch("dbg_main_out.stl");
    let input = [&format!("break {lib}:2"), "run", "continue", "list", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("cube(s);"));
}

#[test]
fn CliDebugRepl__PreRunEofExitsCleanlyWithoutExporting() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input: [&str; 0] = [];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(!exists(&out));
}

#[test]
fn CliDebugRepl__PreRunCommandDispatchCoversAllBranches() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = [
        "break bogus", "delete bogus", "break 2", "info breakpoints", "delete 2", "info breakpoints",
        "delete", "info bogus_sub_command", "list 2", "list abc", "help", "totally_unknown_command", "quit",
    ];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains("Usage: break [file:]line"));
    assert!(log.contains("Usage: delete [file:]line"));
    assert!(log.contains("Breakpoint set at"));
    assert!(log.contains("breakpoint at"));
    assert!(log.contains("No breakpoints set."));
    assert!(log.contains("All breakpoints deleted"));
    assert!(log.contains("Undefined info command: \"bogus_sub_command\""));
    assert!(log.contains("Commands (before"));
    assert!(log.contains("Undefined command: \"totally_unknown_command\""));
    assert!(!exists(&out));
}

#[test]
fn CliDebugRepl__PausedEofAbortsWithoutExporting() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 1);
    assert!(!exists(&out));
}

#[test]
fn CliDebugRepl__PausedCommandDispatchCoversAllBranches() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = [
        "run", "print", "print does_not_exist", "set", "set width=\"hi\"", "set width=not_a_number", "delete",
        "info bogus_sub_command", "help", "totally_unknown_command", "continue",
    ];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains("Usage: print <name>"));
    assert!(log.contains("No symbol \"does_not_exist\" in current context."));
    assert!(log.contains("Usage: set <name>=<value>"));
    assert!(log.contains("width will be set to"));
    assert!(log.contains("All breakpoints deleted"));
    assert!(log.contains("Undefined info command: \"bogus_sub_command\""));
    assert!(log.contains("Commands (while paused)"));
    assert!(log.contains("Undefined command: \"totally_unknown_command\""));
    assert!(exists(&out));
}

#[test]
fn CliDebugRepl__StepEntersNextStatement() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "step", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains("Breakpoint hit at m.scad:1"));
    assert!(log.contains("Breakpoint hit at m.scad:2"));
}

#[test]
fn CliDebugRepl__NextLeavesAModuleOfAnotherFile() {
    let lib = write_script("dbg_next_lib.scad", "module inner(n) {\n    cube(n);\n    cube(n+1);\n}\n");
    let src = write_script("dbg_next_main.scad", &format!("use <{lib}>\ninner(3);\nsphere(4);\n"));
    let out = scratch("dbg_next_out.stl");
    let input = [&format!("break {lib}:3"), "run", "continue", "next", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("Breakpoint hit at dbg_next_main.scad:3"), "{}", r.out);
    // From an included file to the one that includes it the depth stays.
    write_script("dbg_next_lib.scad", "cube(1);\ncube(2);\n");
    write_script("dbg_next_main.scad", &format!("include <{lib}>\nsphere(4);\n"));
    let input = [&format!("break {lib}:2"), "run", "next", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("Breakpoint hit at dbg_next_main.scad:2"), "{}", r.out);
}

#[test]
fn CliDebugRepl__NextPassesOverAFileThatIsNotReturnedTo() {
    let lib = write_script(
        "dbg_pass_lib.scad",
        "module inner() {\n    union() children();\n}\nmodule outer() {\n    inner() children();\n    cube(1);\n}\n",
    );
    let out = scratch("dbg_pass_out.stl");
    // Where `next` stops after line `from` of the main script.
    let next = |script: &str, from: usize| {
        let src = write_script("dbg_pass_main.scad", script);
        let r = run_with(&[&src, "-o", &out, "--debug"], &[&format!("break {from}"), "run", "continue", "next", "quit"]);
        r.out.rsplit("Breakpoint hit at ").next().unwrap().lines().next().unwrap().to_string()
    };
    // The library that ran the child just left.
    let script = format!("use <{lib}>\nouter()\n    cube(7);\nsphere(4);\n");
    assert_eq!(next(&script, 3), "dbg_pass_main.scad:4");
    // An include ahead.
    write_script("dbg_pass_lib.scad", "cube(1);\n");
    let script = format!("cube(1);\ncube(2);\ninclude <{lib}>\nsphere(4);\n");
    assert_eq!(next(&script, 2), "dbg_pass_main.scad:4");
    // But a library that called another's module is returned to.
    let lib2 = write_script("dbg_pass_lib2.scad", "module b() {\n    cube(1);\n}\n");
    write_script("dbg_pass_lib.scad", &format!("use <{lib2}>\nmodule a() {{\n    b();\n    cube(2);\n}}\n"));
    let src = write_script("dbg_pass_main.scad", &format!("use <{lib}>\na();\n"));
    let r = run_with(&[&src, "-o", &out, "--debug"], &[&format!("break {lib2}:2"), "run", "continue", "next", "quit"]);
    assert!(r.out.contains("Breakpoint hit at dbg_pass_lib.scad:4"), "{}", r.out);
}

#[test]
fn CliDebugRepl__FinishInsideFunctionPrintsReturnedValueAndBacktraceShowsCallFrame() {
    let src = write_script("fn.scad", "function f(x) = x + 1;\ny = f(2);\necho(y);\ncube(1);\n");
    let out = scratch("fn_out.stl");
    let input = ["break 1", "run", "continue", "backtrace", "finish", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains("#0  f() at fn.scad:1"));
    assert!(log.contains("#1  <toplevel> at fn.scad:2"));
    assert!(log.contains("Value returned is $1 = 3"));
    assert!(exists(&out));
}

// From the call on line 4 to its child on line 5, and not to `children();` on line 2.
#[test]
fn CliDebugRepl__ChildStepsToChildrenCallForwardedStatement() {
    let src = write_script("children.scad", concat!(
            "module wrapper() {\n",
            "    children();\n",
            "}\n",
            "wrapper() {\n",
            "    cube(1);\n",
            "    sphere(1);\n",
            "}\n",
        ));
    let out = scratch("children_out.stl");
    let input = ["break 4", "run", "child", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains("Breakpoint hit at children.scad:5"));
    assert!(log.contains("cube(1);"));
}

#[test]
fn CliDebugRepl__ChildFallsBackToCallReturnWhenChildrenNeverInvoked() {
    let src = write_script("noop.scad", "module noop() {\n}\nnoop() {\n    cube(1);\n}\nsphere(1);\n");
    let out = scratch("noop_out.stl");
    let input = ["break 3", "run", "child", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(exists(&out));
}

#[test]
fn CliDebugRepl__RequestPauseCausesNextDebugHookCallToPauseLikeABreakpoint() {
    // In another file, so not because it is the first statement.
    let src = write_script("m.scad", MODULE);
    let out = Rc::new(RefCell::new(vec![]));
    let mut repl = DebugRepl::new(&src, feed_input(&["continue"], out.clone()), out.clone());
    repl.pause.store(true, Ordering::Relaxed);
    let action = repl.debug_hook(&DebugStop {
        line: 5,
        depth: 0,
        forced: false,
        expr_level: false,
        origin: "/some/other/file.scad",
        call_stack: &[],
        frames: &Vec::new,
        children_positions: None,
        generate_partial: &|| Ok(vec![]),
        set_fast_continue: &|_, _, _| {},
    });
    assert!(!action.stop);
    assert!(String::from_utf8(out.take()).unwrap().contains("Interrupted at"));
}

#[test]
fn CliDebugRepl__StopReturnsToPreRunPromptThenRunExports() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "stop", "run", "continue", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("Evaluation stopped."));
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliDebugRepl__StopThenQuitAbortsWithoutExporting() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "stop", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(!exists(&out));
}

// Two stops for each run: the first statement and the breakpoint.
#[test]
fn CliDebugRepl__RestartWhilePausedAbortsAndRunsAgainFromStart() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["break 2", "run", "continue", "restart", "continue", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert_eq!(text.matches("Breakpoint hit").count(), 4);
    assert!(exists(&out));
    assert!(file_size(&out) > 0);
}

#[test]
fn CliDebugRepl__RestartAcceptedAtPreRunPromptAfterStop() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "stop", "restart", "continue", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(!r.out.contains("Undefined command"));
    assert!(exists(&out));
}

#[test]
fn CliDebugRepl__ExitAliasWorksLikeQuitBeforeAndDuringRun() {
    let src = write_script("m.scad", MODULE);
    let out1 = scratch("m_out1.stl");
    let out2 = scratch("m_out2.stl");
    {
        let input = ["exit"];
        let r = run_with(&[&src, "-o", &out1, "--debug"], &input);
    assert_eq!(r.code, 0);
        assert!(!exists(&out1));
    }
    {
        let input = ["run", "exit"];
        let r = run_with(&[&src, "-o", &out2, "--debug"], &input);
    assert_eq!(r.code, 1);
        assert!(!exists(&out2));
    }
}

#[test]
fn CliDebugRepl__InfoFunctionsAndModulesListUserDeclarationsBeforeAndDuringRun() {
    let src = write_script(
        "m.scad",
        concat!(
            "function fib(n) = n < 2 ? n : fib(n-1) + fib(n-2);\n",
            "module wrapper(s) {\n",
            "    children();\n",
            "}\n",
            "wrapper(1) {\n",
            "    cube(1);\n",
            "}\n",
        ));
    let out = scratch("m_out.stl");
    let input = ["info functions", "info modules", "run", "info functions", "info modules", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert!(text.contains("User-defined functions:"));
    assert!(text.contains("fib(n) at "));
    assert!(text.contains("m.scad:1"));
    assert!(text.contains("User-defined modules:"));
    assert!(text.contains("wrapper(s) at "));
    assert!(text.contains("m.scad:2"));
}

#[test]
fn CliDebugRepl__InfoFunctionsAndModulesReportNoneWhenScriptDeclaresNeither() {
    let src = write_script("m.scad", CUBE);
    let out = scratch("m_out.stl");
    let input = ["info functions", "info modules", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert!(text.contains("No user-defined functions."));
    assert!(text.contains("No user-defined modules."));
}

#[test]
fn CliDebugRepl__InfoVariablesShowsCurrentlyVisibleVariablesOnlyWhilePaused() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["info variables", "run", "next", "info variables", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert!(text.contains("No variables to show before \"run\"."));
    assert!(text.contains("width = 10"));
}

#[test]
fn CliDebugRepl__BlankLineRepeatsLastStepCommand() {
    let src = write_script("m.scad", "a = 1;\nb = 2;\nc = 3;\ncube(1);\n");
    let out = scratch("m_out.stl");
    let input = ["run", "next", "", "", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert!(text.contains("m.scad:1"));
    assert!(text.contains("m.scad:2"));
    assert!(text.contains("m.scad:3"));
    assert!(text.contains("m.scad:4"));
    assert!(exists(&out));
}

#[test]
fn CliDebugRepl__BlankLineBeforeAnyRepeatableCommandIsANoOp() {
    let src = write_script("m.scad", MODULE);
    let out = scratch("m_out.stl");
    let input = ["run", "", "print width", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(!r.out.contains("Undefined command"));
}

#[test]
fn CliDebugRepl__ListByNameJumpsToUnambiguousDeclaration() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["list thing", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("module thing(x) {"));
}

#[test]
fn CliDebugRepl__ListByAmbiguousNameReportsBothNamespacesAndListsNothing() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["list fib", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let text = r.out;
    assert!(text.contains("Both a function and a module are named \"fib\""));
    assert!(text.contains("list function:fib"));
    assert!(text.contains("list module:fib"));
    assert!(!text.contains("function fib(n)"));
    assert!(!text.contains("module fib() {"));
}

#[test]
fn CliDebugRepl__ListWithFunctionQualifierDisambiguatesFromModule() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["list function:fib", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("function fib(n)"));
}

#[test]
fn CliDebugRepl__ListWithModuleQualifierDisambiguatesFromFunction() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["list module:fib", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("module fib() {"));
}

#[test]
fn CliDebugRepl__ListByUnknownNameReportsNoSymbol() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["list bogus_name", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("No symbol \"bogus_name\" in current context."));
}

#[test]
fn CliDebugRepl__ListByNameWorksFromPausedPromptToo() {
    let src = write_script("m.scad", AMBIGUOUS_NAME);
    let out = scratch("m_out.stl");
    let input = ["run", "list thing", "continue"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("module thing(x) {"));
}

#[test]
fn CliDebugRepl__UpDownAndFrameMoveTheInspectedFrame() {
    let src = write_script("frames.scad", "function f(x) = x + 1;\ny = f(2);\necho(y);\ncube(1);\n");
    let out = scratch("frames_out.stl");
    let input = [
        "break 1", "run", "continue", "up", "up", "print x", "down", "down", "print x", "frame", "frame 1",
        "frame 7", "frame x", "info breakpoints", "break 3", "continue", "continue",
    ];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let expected = concat!(
            "(scad-dbg) #1  <toplevel> at frames.scad:2\n",
            "(scad-dbg) Already at the outermost frame.\n",
            "(scad-dbg) No symbol \"x\" in current context.\n",
            "(scad-dbg) #0  f() at frames.scad:1\n",
            "(scad-dbg) Already at the innermost frame.\n",
            "(scad-dbg) $1 = 2\n",
            "(scad-dbg) #0  f() at frames.scad:1\n",
            "(scad-dbg) #1  <toplevel> at frames.scad:2\n",
            "(scad-dbg) No frame #7 (have 0..1).\n",
            "(scad-dbg) Usage: frame <n>\n",
            "(scad-dbg) breakpoint at frames.scad:1\n",
            "(scad-dbg) Breakpoint set at frames.scad:3\n",
            "(scad-dbg) \n",
            "Breakpoint hit at frames.scad:3\n",
        );
    assert!(r.out.contains(expected));
    assert!(r.out.contains("ECHO: 3"));
    assert!(exists(&out));
}

#[test]
fn CliDebugRepl__BlankLineAtThePreRunPromptRepeatsList() {
    let src = write_script("prerun_repeat.scad", "a = 1;\ncube(a);\n");
    let out = scratch("prerun_repeat_out.stl");
    let input = ["list", "", "quit"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let listing = "     1\ta = 1;\n     2\tcube(a);\n";
    assert!(r.out.contains(&format!("(scad-dbg) {listing}(scad-dbg) {listing}(scad-dbg) ")));
    assert!(!exists(&out));
}
// Assignments run first, so "next" goes from line 5 back to line 4.
#[test]
fn CliDebugRepl__AliasesAndStepsThroughCallsInOneSession() {
    let src = write_script("alias.scad", concat!(
            "function f(x) = x + 1;\n",
            "module m() { cube(1); children(); }\n",
            "a = f(1);\n",
            "m() sphere(1);\n",
            "b = [for (i=[0:1]) f(i)];\n",
            "echo(a, b);\n",
        ));
    let out = scratch("alias_out.stl");
    let input = [
        "b 6", "d 6", "d nowhere.scad:3", "l 1", "h", "r", "info variables", "s", "bt", "where", "f", "f 0",
        "fin", "n", "sc", "n", "p a", "set a=true", "set q=undef", "set z=false", "l", "b 6", "d 6", "h", "c",
    ];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 0);
    let log = r.out;
    assert!(log.contains(concat!(
            "(scad-dbg) Breakpoint set at alias.scad:6\n",
            "(scad-dbg) (scad-dbg) (scad-dbg)      1\tfunction",
        )));
    assert!(log.contains("Commands (before \"run\")"));
    assert!(log.contains(concat!(
            "->   3\ta = f(1);\n",
            "     4\tm() sphere(1);\n",
            "     5\tb = [for (i=[0:1]) f(i)];\n",
            "     6\techo(a, b);\n",
            "(scad-dbg) $_BELFRYSCAD = ",
        )));
    assert!(log.contains(concat!(
            "(scad-dbg) #0  f() at alias.scad:1\n",
            "#1  <toplevel> at alias.scad:3\n",
            "(scad-dbg) #0  f() at alias.scad:1\n",
            "#1  <toplevel> at alias.scad:3\n",
            "(scad-dbg) #0  f() at alias.scad:1\n",
            "(scad-dbg) #0  f() at alias.scad:1\n",
            "(scad-dbg) Value returned is $1 = 2\n",
            "\n",
            "Breakpoint hit at alias.scad:5\n",
        )));
    let at4 = log.find("Breakpoint hit at alias.scad:4");
    assert!(at4.is_some(), "{log}");
    assert!(log[at4.unwrap() + 1..].contains("Breakpoint hit at alias.scad:4"), "{log}");
    assert!(log.contains(concat!(
            "(scad-dbg) $2 = 2\n",
            "(scad-dbg) a will be set to true on resume\n",
            "(scad-dbg) q will be set to undef on resume\n",
            "(scad-dbg) z will be set to false on resume\n",
        )));
    assert!(log.contains("Commands (while paused)"));
    assert!(log.contains("ECHO: true, [1, 2]"));
    assert!(exists(&out));
}
// g(), called by f(), returns first and is not reported.
#[test]
fn CliDebugRepl__FinishPastANestedReturnAndShortAliases() {
    let src = write_script("fin.scad", concat!(
            "function g(x) = x * 2;\n",
            "function f(x) = g(x) + 1;\n",
            "a = f(1);\n",
            "echo(a);\n",
        ));
    let out = scratch("fin_out.stl");
    let input = ["", "b 2", "r", "c", "fin", "set p=\"abc", "set q=abc\"", "p p", "r", "q"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    assert_eq!(r.code, 1);
    let log = r.out;
    assert!(log.contains("(scad-dbg) Value returned is $1 = 3\n"));
    assert!(!log.contains("Value returned is $2"));
    assert!(log.contains(concat!(
            "p will be set to undef on resume\n",
            "(scad-dbg) q will be set to undef on resume\n",
        )));
    let first = log.find("Breakpoint hit at fin.scad:3");
    assert!(first.is_some(), "{log}");
    assert!(log[first.unwrap() + 1..].contains("Breakpoint hit at fin.scad:3"), "{log}");
    assert!(!exists(&out));
}
#[test]
fn CliDebugRepl__BreakpointBuiltinStopsAContinue() {
    let src = write_script("forced.scad", "a = 1;\nbreakpoint();\necho(a);\n");
    let out = scratch("forced_out.stl");
    let input = ["r", "c", "c"];
    let r = run_with(&[&src, "-o", &out, "--debug"], &input);
    let log = r.out;
    assert!(log.contains("Breakpoint hit at forced.scad:1"));
    assert!(log.contains("Breakpoint hit at forced.scad:2"));
    assert!(log.contains("ECHO: 1"));
}

// -- small corners --

#[test]
fn Cli__AFolderIsNoScript() {
    let folder = scratch("folder.scad");
    std::fs::create_dir_all(&folder).unwrap();
    let r = run(&[&folder, "-o", &scratch("a.stl")]);
    assert_eq!(r.code, 1);
    assert!(r.err.starts_with("ERROR: "), "{}", r.err);
}

// -- the C++ tests of test_bcov_d.cpp --

#[test]
fn BcovCli__AnOptionWithoutItsValueIsNotTakenAsOne() {
    for opt in [
        "-o",
        "--format",
        "--profile",
        "--profile-format",
        "--profile-sort",
        "--profile-min-self",
        "--profile-min-calls",
    ] {
        let r = run(&[opt]);
        assert_eq!(r.code, 1, "{opt}");
        assert!(r.err.starts_with("usage: "), "{opt}: {}", r.err);
    }
}
#[test]
fn BcovCli__OnlyTheFirstPlainArgumentIsTheInput() {
    let (src, out) = (write_script("a.scad", "cube(1);"), scratch("a.stl"));
    let r = run(&[&src, "no_such_file.scad", "-o", &out]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out, format!("Exported to {out}\n"));
}
#[test]
fn BcovCli__InfoShowsEveryParameterWithItsDefault() {
    let text = "function area(w, h=2) = w * h;\nmodule plate(w, h, t=1) cube([w, h, t]);\n";
    let src = write_script("a.scad", text);
    let input = ["info functions", "info modules", "quit"];
    let r = run_with(&[&src, "-o", &scratch("a.stl"), "--debug"], &input);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("area(w, h=2) at "), "{}", r.out);
    assert!(r.out.contains("plate(w, h, t=1) at "), "{}", r.out);
}

// The rows of functions in a profile of a.scad, holding `code`, as name@line, with "lib" before the line for b.scad's.
fn function_rows(code: &str, sort: &str) -> Vec<String> {
    let (src, out, report) = (write_script("a.scad", code), scratch("a.stl"), scratch("a.csv"));
    let r = run(&[&src, "-o", &out, "--profile", &report, "--profile-format", "csv", "--profile-sort", sort]);
    assert_eq!(r.code, 0, "{}", r.err);
    let rows = csv_rows(&read(&report)).into_iter().filter(|c| c[0] == "function");
    rows.map(|c| format!("{}@{}{}", c[1], if c[3].contains("b.scad") { "lib" } else { "" }, c[4])).collect()
}

#[test]
fn BcovCli__ProfileRowsThatTieAreOrderedByPlace() {
    // Every site here is called once. By count they go by file, line and
    // column, not by name; by name, two calls of `same` go by file and line.
    write_script("b.scad", "function same(x) = x;\nfunction inner(x) = same(x);\n");
    let code = "use <b.scad>\nfunction zz(x) = x;\nfunction yy(x) = x;\n\
                a = zz(1) + yy(2);\nb = inner(3);\nc = same(4);\nd = same(5);\ncube(a + b + c + d);\n";
    assert_eq!(function_rows(code, "calls"), ["zz@4", "yy@4", "inner@5", "same@6", "same@7", "same@lib2"]);
    assert_eq!(function_rows(code, "name"), ["inner@5", "same@6", "same@7", "same@lib2", "yy@4", "zz@4"]);
}
#[test]
fn BcovCli__ProfileTimesThatTieAreOrderedByPlace() {
    // A function called in tail position runs in its caller's time, so zz's and
    // yy's own is exactly 0.
    let code = "function xx(x) = zz(x);\nfunction zz(x) = yy(x);\nfunction yy(x) = x;\ncube(xx(1));\n";
    for sort in ["self", "cumulative"] {
        assert_eq!(function_rows(code, sort), ["xx@4", "zz@1", "yy@2"], "{sort}");
    }
}
#[test]
fn BcovCli__ProfileRowsAtOnePlaceAreOrderedByName() {
    // Both calls of make(1)(2) start where it does.
    let code = "function make(a) = function(b) a + b;\ncube(make(1)(2));\n";
    assert_eq!(function_rows(code, "calls"), ["<function literal>@2", "make@2"]);
}

// -- the program itself --

#[cfg(unix)]
mod program {
    use super::*;
    use std::fs::File;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::process::{Command, Stdio};

    fn program(script: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_openscad-rs-evaluator"));
        c.args([script, "-o", &scratch("a.stl"), "--debug"]).env("TERM", "xterm");
        c
    }
    #[test]
    fn Cli__TheProgramReadsItsInputToTheEnd() {
        let script = write_script("a.scad", CUBE);
        let mut p = program(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(b"run\ncontinue\n").unwrap();
        let out = p.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("Exported to "));
    }
    #[test]
    fn BcovCli__TheDebuggerReadsFromCinWhenItsOutputIsCaptured() {
        let script = write_script("a.scad", CUBE);
        let mut p = program(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(b"quit\n").unwrap();
        let out = p.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(!out.stdout.is_empty()); // the prompt
        assert!(!exists(&scratch("a.stl"))); // quit before anything ran
    }
    #[test]
    fn Cli__AnOffsetTellsHowLongItsPartsTake() {
        let script = write_script("a.scad", "offset(delta=1) cube(1);");
        let mut c = Command::new(env!("CARGO_BIN_EXE_openscad-rs-evaluator"));
        let out = c.args([&script, "-o", &scratch("a.stl")]).env("OFFSET3D_TIMING", "1").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stderr).contains("offset3d union "));
    }
    #[test]
    fn Cli__CtrlCPausesARun() {
        let script = write_script("a.scad", "function f(n) = n < 0 ? n : f(n + 1);\nx = echo(\"on\") f(0);\n");
        let mut p = program(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut input = p.stdin.take().unwrap();
        input.write_all(b"run\ncontinue\n").unwrap();
        let mut out = BufReader::new(p.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("ECHO: \"on\"") {
            line.clear();
            assert_ne!(out.read_line(&mut line).unwrap(), 0);
        }
        // SAFETY: only sends a signal to the program started above.
        assert_eq!(unsafe { libc::kill(p.id() as i32, libc::SIGINT) }, 0);
        input.write_all(b"quit\n").unwrap();
        out.read_to_string(&mut line).unwrap();
        assert!(line.contains("Interrupted at a.scad:"), "{line}");
        p.wait().unwrap();
    }
    #[test]
    fn BcovRepl__LineEditingReadsCommandsFromStandardInput() {
        let script = write_script("a.scad", CUBE);
        let mut p = program(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(b"break 2\n\ninfo breakpoints\n").unwrap();
        let out = p.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains("\nbreakpoint at a.scad:2\n"), "{said}");
        assert!(out.status.success() && !said.contains("Exported"), "{said}"); // the end of the input quits
    }
    #[test]
    fn BcovCli__TheDebuggerAtATerminalRecallsEarlierCommands() {
        let (mut ours, mut theirs) = (0, 0);
        let none = std::ptr::null_mut();
        // SAFETY: the two numbers are written by the call, and are owned by nobody else after it.
        let (mut ours, theirs) = unsafe {
            assert_eq!(libc::openpty(&mut ours, &mut theirs, none, none.cast(), none.cast()), 0);
            (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
        };
        let script = write_script("a.scad", "cube(1);\ncube(2);\n");
        let mut c = program(&script);
        let mut p = c.stdin(theirs.try_clone().unwrap()).stdout(theirs).spawn().unwrap();
        drop(c); // and with it this process's copies of the terminal
        let mut shown = String::new();
        let mut wait_for = |mut ours: &File, text: &str| {
            let mut buffer = [0; 4096];
            while !shown.contains(text) {
                let n = ours.read(&mut buffer).unwrap();
                shown += &String::from_utf8_lossy(&buffer[..n]);
            }
            shown = shown.split_once(text).unwrap().1.into();
        };
        // The arrow brings the last line back.
        for keys in ["break 2\r", "\x1b[A\r"] {
            wait_for(&ours, "(scad-dbg)");
            ours.write_all(keys.as_bytes()).unwrap();
            wait_for(&ours, "Breakpoint set at");
        }
        wait_for(&ours, "(scad-dbg)");
        ours.write_all(b"quit\r").unwrap();
        while ours.read(&mut [0; 4096]).is_ok_and(|n| n > 0) {} // Linux ends with an error
        assert!(p.wait().unwrap().success());
        assert!(!exists(&scratch("a.stl")));
    }
}
#[test]
fn Cli__TheDebuggerWithoutVariablesOrPlaces() {
    let script = write_script("a.scad", "function f() = 1;"); // with no end of its last line
    let tree = openscad_rs_parser::get_ast_from_file(&script, false, true).unwrap();
    let call = CallStackFrame {
        kind: FrameKind::Function,
        name: "f".into(),
        call: None,
        decl: tree[0].clone(),
        body_ctx: None,
    };
    let out = Rc::new(RefCell::new(vec![]));
    let input = ["info variables", "frame +1", "frame -1", "list", "quit"];
    let mut repl = DebugRepl::new(&script, feed_input(&input, out.clone()), out.clone());
    let stop = DebugStop {
        line: 1,
        depth: 1,
        forced: true,
        expr_level: false,
        origin: &script,
        call_stack: &[call],
        frames: &|| vec![DebugFrame::default(), DebugFrame::default()],
        children_positions: None,
        generate_partial: &|| Ok(vec![]),
        set_fast_continue: &|_, _, _| {},
    };
    assert!(repl.debug_hook(&stop).stop);
    let said = String::from_utf8(out.take()).unwrap();
    assert!(said.contains("No variables in current context."), "{said}");
    assert!(said.contains("#1  <toplevel> at a.scad:0"), "{said}");
    assert!(said.contains("No frame #-1 (have 0..1)."), "{said}");

    // After that it asks nothing more.
    assert!(repl.debug_hook(&stop).stop);
    repl.error_break(&ErrorStop {
        line: 1,
        header: "",
        origin: &script,
        call_stack: &[],
        frames: &Vec::new,
        generate_partial: &|| Ok(vec![]),
    });
    assert_eq!(out.take(), b"");
}

// -- the debugger's stops --

/// The code of a run of main.scad under --debug, what it printed, and where it stopped: "main:2 lib:1 ".
fn debug_session(commands: &[&str]) -> (Ran, String) {
    let r = run_with(&[&scratch("main.scad"), "-o", &scratch("out.off"), "--debug"], commands);
    let stops = r.out.lines().filter_map(|l| l.strip_prefix("Breakpoint hit at "));
    let stops = stops.map(|s| s.replace(".scad", "") + " ").collect();
    (r, stops)
}
fn stops_of(commands: &[&str]) -> String {
    debug_session(commands).1
}

/// A debugger driven by hand, for what no script run by the program brings about.
struct Hand {
    script: String,
    out: Rc<RefCell<Vec<u8>>>,
    repl: DebugRepl,
}
impl Hand {
    fn new(commands: &[&str]) -> Hand {
        let script = write_script("repl.scad", "a = 1;\nb = 2;\nc = 3;\n");
        let out = Rc::new(RefCell::new(vec![]));
        let repl = DebugRepl::new(&script, feed_input(commands, out.clone()), out.clone());
        Hand { script, out, repl }
    }
    fn stop(&mut self, line: i32, origin: &str, expr_level: bool, stack: &[CallStackFrame], frames: usize) -> DebugAction {
        self.repl.debug_hook(&DebugStop {
            line,
            depth: stack.len(),
            forced: false,
            expr_level,
            origin,
            call_stack: stack,
            frames: &|| (0..frames).map(|_| DebugFrame::default()).collect(),
            children_positions: None,
            generate_partial: &|| Ok(vec![]),
            set_fast_continue: &|_, _, _| {},
        })
    }
    /// At `line` of the script itself.
    fn hook(&mut self, line: i32) -> DebugAction {
        self.stop(line, &self.script.clone(), false, &[], 0)
    }
    fn text(&self) -> String {
        String::from_utf8(self.out.borrow().clone()).unwrap()
    }
    fn said(&self, text: &str) -> bool {
        self.text().contains(text)
    }
}

// Assignments run before the statements around them, so line 4 comes first. The bodies of the
// ifs, on lines 3 and 8, each have a marker of their own that is not a statement.
const STEPS: &str = "function f(x) = x + 1;
if (f(1) > 0)
    cube(2);
y = 3; z = 4;
w();
module w() {
    if (y > 0)
        cube(y);
    sphere(y);
}
sphere(1);
";

#[test]
fn BcovRepl__StepVisitsEveryStatementOnce() {
    write_script("main.scad", STEPS);
    let (r, stops) = debug_session(&["run", "step", "step", "step", "step", "step", "step", "step", "step", "step"]);
    assert_eq!(r.code, 0);
    assert_eq!(stops, "main:4 main:2 main:1 main:3 main:5 main:7 main:8 main:9 main:11 ");
}

#[test]
fn BcovRepl__NextFinishAndBreakpointsPassOverABodysMarker() {
    write_script("main.scad", STEPS);
    assert_eq!(stops_of(&["run", "next", "next", "next", "next", "next"]), "main:4 main:2 main:3 main:5 main:11 ");
    // One pass through line 3 is one stop there.
    assert_eq!(stops_of(&["break 3", "run", "continue", "continue"]), "main:4 main:3 ");
    let (r, stops) = debug_session(&["break 1", "run", "continue", "finish", "print y", "continue"]);
    assert_eq!(stops, "main:4 main:1 main:3 ");
    assert!(r.out.contains("Value returned is $1 = 2\n"), "{}", r.out);
    assert!(r.out.contains("$2 = 3\n"), "{}", r.out);
}

#[test]
fn BcovRepl__ChildStopsInTheCallerWhenTheModuleRunsNoChildren() {
    write_script("main.scad", STEPS);
    // From line 7, inside w(): past the rest of its body, out to the next line.
    let (r, stops) = debug_session(&["break 7", "run", "continue", "child", "child"]);
    assert_eq!(stops, "main:4 main:7 main:11 "); // the last child, on sphere(1), has nothing to stop at
    assert_eq!(r.code, 0);
}

#[test]
fn BcovRepl__StepStopsOnTheSameLineNumberOfAnotherFile() {
    let lib = write_script("lib.scad", "module inner(s) {\n    cube(s);\n}\n");
    write_script("main.scad", &format!("use <{lib}>\ninner(3);\n"));
    assert_eq!(stops_of(&["run", "step", "continue"]), "main:2 lib:2 ");
}

#[test]
fn BcovRepl__TheFirstStopIsInTheScriptAndNotInAFileItIncludes() {
    let lib = write_script("lib.scad", "a = 1;\nb = 2;\n");
    write_script("main.scad", &format!("include <{lib}>\nc = 3;\ncube(c);\n"));
    assert_eq!(stops_of(&["run", "print a", "continue"]), "main:2 ");
}

#[test]
fn BcovRepl__QQuitsBeforeTheRun() {
    write_script("main.scad", "cube(1);\n");
    let (r, stops) = debug_session(&["q", "run", "continue"]);
    assert_eq!(r.code, 0);
    assert!(!r.out.contains("Exported"));
    assert_eq!(stops, "");
}

#[test]
fn BcovRepl__SettingAVariableToOneCharacterThatIsNoValueGivesUndef() {
    let mut r = Hand::new(&["set a=z", "set a=\"", "set a=", "set a=7", "continue"]);
    let action = r.hook(1);
    assert_eq!(r.text().matches("a will be set to undef on resume").count(), 3);
    assert_eq!(fmt_value(&action.mods["a"]), "7");
}

#[test]
fn BcovRepl__AFrameWithNothingInItSaysSo() {
    // The first line is blank with no command to repeat yet: nothing but another prompt.
    let mut r = Hand::new(&["", "info variables", "frame 3", "print a", "child"]);
    assert!(!r.hook(1).stop);
    assert!(r.said("(scad-dbg) (scad-dbg) No variables in current context.\n"));
    assert!(r.said("No frame #3 (have 0..0).\n"));
    assert!(r.said("No symbol \"a\" in current context.\n"));
}

/// A call in the first statement of `code`, which `origin` names the file of.
fn frame(kind: FrameKind, name: &str, call: Option<(&str, &str)>) -> CallStackFrame {
    let node = |code, origin| openscad_rs_parser::get_ast_from_string(code, false, origin).unwrap().remove(0);
    let decl = node("function f() = 1;", "repl.scad");
    CallStackFrame { kind, name: name.into(), call: call.map(|(code, origin)| node(code, origin)), decl, body_ctx: None }
}

#[test]
fn BcovRepl__CodeWithNoFileNameIsTheScript() {
    let mut r = Hand::new(&["backtrace", "frame", "up", "continue"]);
    let call = frame(FrameKind::Module, "m", Some(("\n\n\n\n\n\nm();", "")));
    r.repl.pause.store(true, Ordering::Relaxed);
    r.stop(2, "", false, &[call], 2);
    assert!(r.said("Interrupted at repl.scad:2\n"));
    assert!(r.said("->   2\tb = 2;\n")); // and lists the script's own line
    assert!(r.said("#0  m() at repl.scad:2\n#1  <toplevel> at ?:7\n"), "{}", r.text());
    assert!(r.said("(scad-dbg) #1  <toplevel> at ?:7\n")); // up, to a call from code of no known file
}

#[test]
fn BcovRepl__AFrameWhoseCallHasNoPositionIsPlacedInTheScript() {
    // A function the host calls itself has no line that calls it.
    let mut r = Hand::new(&["backtrace", "next", "continue"]);
    let (script, hosted) = (r.script.clone(), [frame(FrameKind::Function, "f", None)]);
    r.stop(2, &script, false, &hosted, 2);
    assert!(r.said("#0  f() at repl.scad:2\n#1  <toplevel> at repl.scad:0\n"), "{}", r.text());
    assert!(!r.said(":3\n"));
    r.stop(3, &script, false, &hosted, 2); // `next` still works from there
    assert!(r.said("at repl.scad:3\n"));
}

#[test]
fn BcovRepl__NextOverChildrenDoesNotStopInTheBlockItRuns() {
    let lib = write_script("lib.scad", "module w() {\n    children();\n    sphere(1);\n}\n");
    write_script("main.scad", &format!("use <{lib}>\nw()\n    cube(1);\n"));
    // children() runs line 3 of the script at the same depth, and `next` goes on to the library's.
    assert_eq!(stops_of(&["run", "step", "next", "continue"]), "main:2 lib:2 lib:3 ");
}

#[test]
fn BcovRepl__TheFirstStopIsNeverInsideAnExpression() {
    let mut r = Hand::new(&["continue"]);
    r.stop(1, &r.script.clone(), true, &[], 0);
    assert_eq!(r.text(), "");
    r.hook(2);
    assert!(r.said("Breakpoint hit at repl.scad:2"));
}

#[test]
fn BcovRepl__AfterQuitNothingPausesUntilTheNextRun() {
    let mut r = Hand::new(&["quit", "continue"]);
    assert!(r.hook(1).stop);
    assert_eq!(r.repl.take_post_run_action(), PostRunAction::Quit);
    let before = r.text();
    assert!(r.hook(2).stop);
    r.repl.error_break(&ErrorStop {
        line: 2,
        header: "ERROR: late",
        origin: &r.script.clone(),
        call_stack: &[],
        frames: &Vec::new,
        generate_partial: &|| Ok(vec![]),
    });
    assert_eq!(r.text(), before);
    r.repl.prepare_for_run();
    assert!(!r.hook(3).stop);
    assert!(r.said("Breakpoint hit at repl.scad:3"));
}

#[test]
fn BcovRepl__CtrlCPausesAtTheNextStatement() {
    let mut r = Hand::new(&["continue", "continue"]);
    r.hook(1); // the first stop
    r.repl.pause.store(true, Ordering::Relaxed); // what the key does: see Cli__CtrlCPausesARun
    r.hook(3);
    assert!(r.said("Interrupted at repl.scad:3\n"));
}

#[test]
fn BcovRepl__ABreakpointInAnImpossiblePathIsKeptAsTyped() {
    let name = "n".repeat(5000); // longer than any filesystem allows
    let mut r = Hand::new(&[&format!("break {name}:3"), "quit"]);
    assert!(!r.repl.run_prompt());
    assert!(r.said(&format!("Breakpoint set at {name}:3\n")));
}
