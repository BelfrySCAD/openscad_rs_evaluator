//! The command line and its debugger, run in this process.
#![allow(non_snake_case)]

use openscad_rs_evaluator::debug_hooks::DebugStop;
use openscad_rs_evaluator::debug_repl::{DebugRepl, Input, Output};
use openscad_rs_evaluator::export::EXPORT_EXTENSIONS;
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
    SCRATCH.with(|s| s.0.join(name).to_str().unwrap().into())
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
