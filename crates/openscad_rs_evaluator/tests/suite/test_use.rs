//! `use <file>` and `include <file>`, over real files.

use crate::common::*;
use openscad_rs_evaluator::eval_use::{resolve_use_scopes, ResolvedUseScopes};
use openscad_rs_parser::get_ast_from_file;

/// A directory of one test's own, gone when the test ends.
pub struct Dir(String);
impl Dir {
    pub fn new() -> Self {
        let dir = temp_path("dir");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
    pub fn path(&self) -> &str {
        &self.0
    }
    pub fn write(&self, name: &str, content: &str) -> String {
        let path = format!("{}/{name}", self.0);
        std::fs::write(&path, content).unwrap();
        path
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A script file ready to run.
pub struct FileRun {
    pub used: ResolvedUseScopes,
    pub ev: Evaluator,
    pub ctx: EvalContext,
    pub log: Log,
}
impl FileRun {
    pub fn new(nodes: &[NodeRef], path: &str, options: EvalOptions) -> Self {
        let (log, echo) = new_log();
        let used = resolve_use_scopes(nodes, path, &*echo).unwrap();
        let mut ev = Evaluator::new(EvalOptions { echo: Some(echo), ..options });
        ev.set_used_file_globals(used.used_file_globals.clone());
        let ctx = EvalContext::make_root(&used.root_scope);
        FileRun { used, ev, ctx, log }
    }
    pub fn run(&mut self, generate: bool) -> Vec<ColoredBody> {
        self.ev.evaluate(&self.used.processed_nodes, &self.ctx, &Default::default(), generate).unwrap()
    }
}

struct UseEvaluated {
    ast: NodeList,
    used: ResolvedUseScopes,
    bodies: Vec<ColoredBody>,
    echoed: Vec<String>,
}
fn eval_file(path: &str) -> UseEvaluated {
    let ast = get_ast_from_file(path, false, true).unwrap();
    let mut run = FileRun::new(&ast, path, EvalOptions::default());
    let bodies = run.run(true);
    let echoed = run.log.borrow().clone();
    UseEvaluated { ast, used: run.used, bodies, echoed }
}
/// What `main` says, run beside `files`.
pub fn said(files: &[(&str, &str)], main: &str) -> Vec<String> {
    let dir = Dir::new();
    for (name, content) in files {
        dir.write(name, content);
    }
    eval_file(&dir.write("main.scad", main)).echoed
}

#[test]
fn UseStatement__InjectsFunctionAndModuleButNotVariables() {
    let dir = Dir::new();
    let lib = dir.write(
        "lib1.scad",
        "lib_var = 100;\nfunction lib_add(a, b) = a + b + lib_var;\nmodule lib_cube(s) { cube(s); }\n",
    );
    let main = dir.write(
        "main1.scad",
        &format!("use <{lib}>\necho(lib_add(1, 2));\necho(is_undef(lib_var));\nlib_cube(5);\n"),
    );
    let e = eval_file(&main);
    assert_eq!(e.echoed.len(), 2);
    assert_eq!(e.echoed[0], "ECHO: 103"); // lib_add reads lib_var in its own file
    assert_eq!(e.echoed[1], "ECHO: true"); // which the main file does not see
    assert_eq!(e.bodies.len(), 1);
}

#[test]
fn UseStatement__NestedUseNotReExported() {
    let echoed = said(
        &[
            ("base2.scad", "function base_fn(x) = x * 10;\n"),
            ("mid2.scad", "use <base2.scad>\nfunction mid_fn(x) = base_fn(x) + 1;\n"),
        ],
        "use <mid2.scad>\necho(mid_fn(5));\necho(is_undef(base_fn(5)));\n",
    );
    assert_eq!(echoed.len(), 3);
    assert_eq!(echoed[0], "ECHO: 51");
    assert!(echoed[1].contains("WARNING: Ignoring unknown function 'base_fn'"));
    assert_eq!(echoed[2], "ECHO: true");
}

#[test]
fn UseStatement__MissingFileSilentlySkipped() {
    let dir = Dir::new();
    let e = eval_file(&dir.write("main3.scad", "use <does_not_exist_xyz_12345.scad>\ncube(2);\n"));
    assert!(e.echoed.is_empty());
    assert_eq!(e.bodies.len(), 1);
}

// Whatever its name: only a file that is not there is passed over in silence.
#[test]
fn UseStatement__AnErrorInAUsedFileNamedNotFoundIsReported() {
    for name in ["part not found.scad", "No such file.scad"] {
        let echoed = said(&[(name, "x = ;\n")], &format!("use <{name}>\ncube(2);\n"));
        assert_eq!(echoed.len(), 1, "{name}");
        assert!(echoed[0].starts_with("use error: Syntax error in "), "{}", echoed[0]);
    }
}

// Only what is missing is left out, as in OpenSCAD -- a file its include
// includes counts too. (The main file's own missing include stays an error.)
#[test]
fn UseStatement__MissingIncludeInAUsedFileWarnsAndKeepsTheRest() {
    let dir = Dir::new();
    dir.write("incmid.scad", "include <does_not_exist_b.scad>\nfunction mid() = 2;\n");
    dir.write(
        "inclib.scad",
        "function first() = 1;\ninclude <does_not_exist_a.scad>\ninclude <incmid.scad>\ninclude <incmid.scad>\n\
         module zz() cube(mid());\n",
    );
    let e = eval_file(&dir.write(
        "incmain.scad",
        "use <inclib.scad>\nuse <inclib.scad>\necho(first(), mid());\nzz();\n",
    ));
    assert_eq!(e.echoed.len(), 3);
    assert!(e.echoed[0].starts_with("WARNING: Can't find include file 'does_not_exist_a.scad'. in file "));
    assert!(e.echoed[0].contains("inclib.scad, line 2"));
    assert!(e.echoed[1].starts_with("WARNING: Can't find include file 'does_not_exist_b.scad'. in file "));
    assert!(e.echoed[1].contains("incmid.scad, line 1"));
    assert_eq!(e.echoed[2], "ECHO: 1, 2");
    assert_eq!(e.bodies.len(), 1);
}

#[test]
fn UseStatement__SyntaxErrorInUsedFileLogsAndContinues() {
    let dir = Dir::new();
    dir.write("bad4.scad", "this is not valid scad ((((\n");
    let e = eval_file(&dir.write("main4.scad", "use <bad4.scad>\ncube(2);\n"));
    assert_eq!(e.echoed.len(), 1);
    assert!(e.echoed[0].contains("use error:"));
    assert_eq!(e.bodies.len(), 1);
}

#[test]
fn UseStatement__NoUseStatementsLeavesOwnNodesUnchanged() {
    let dir = Dir::new();
    let e = eval_file(&dir.write("main5.scad", "cube(3);\n"));
    assert_eq!(e.used.processed_nodes.len(), e.ast.len());
    assert_eq!(e.bodies.len(), 1);
}

/// OpenSCAD evaluates them again at every call into the file.
#[test]
fn UseStatement__UsedFileGlobalsEvaluatedOncePerRun() {
    let echoed = said(
        &[("lib.scad", "r = rands(0, 1, 1);\nfunction g() = r;\nfunction h() = r;\n")],
        "use <lib.scad>\necho(g() == g(), g() == h());\n",
    );
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0], "ECHO: true, true");
}

#[test]
fn UseStatement__UsedFileForwardReadIsUndef() {
    let echoed = said(
        &[("lib.scad", "q = is_undef(w) ? \"early\" : w;\nw = 5;\nfunction uq() = q;\nfunction uw() = w;\n")],
        "use <lib.scad>\necho(uq(), uw(), uq());\n",
    );
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0], "ECHO: \"early\", 5, \"early\"");
}

#[test]
fn UseStatement__MainFileGlobalReadFromFunctionIsStable() {
    let echoed = said(
        &[],
        "r = rands(0, 1, 1);\nfunction f() = r;\necho(f() == f(), f() == r);\n\
         x = g();\nfunction g() = y;\ny = 1;\necho(x);\n",
    );
    assert_eq!(echoed.len(), 3);
    assert!(echoed[0].contains("Ignoring unknown variable \"y\"")); // read before it is assigned
    assert_eq!(echoed[1], "ECHO: true, true");
    assert_eq!(echoed[2], "ECHO: undef");
}

#[test]
fn IncludeReassignment__MainFileOverrideReachesValuesTheLibraryDerives() {
    let out = said(
        &[("lib.scad", "x = 1;\ny = x * 10;\no = object(k = 5);\np = o.k;\n")],
        "include <lib.scad>\nx = 2;\no = object(k = 7);\necho(y = y, p = p);\n",
    );
    assert_eq!(out.len(), 1, "overriding an include is configuration, no mistake: {out:?}");
    assert_eq!(out[0], "ECHO: y = 20, p = 7");
}

#[test]
fn IncludeReassignment__IncludeOverwritingTheMainFileWarnsNamingIt() {
    let out = said(&[("lib2.scad", "a = 1;\n")], "a = 2;\ninclude <lib2.scad>\necho(a = a);\n");
    assert_eq!(out.len(), 2);
    assert_eq!(
        out[0],
        "WARNING: \"a\" was assigned on line 1 of \"main.scad\" but was overwritten in file lib2.scad, line 1"
    );
    assert_eq!(out[1], "ECHO: a = 1");
}

#[test]
fn UseStatement__AFileUsingItselfIsQuietAndStillWorks() {
    assert_eq!(said(&[], "use <main.scad>\nfunction f() = 1;\necho(f());\n"), ["ECHO: 1"]);
}

#[test]
fn UseStatement__TwoFilesUsingEachOtherSeeEachOthersDeclarations() {
    let echoed = said(
        &[("c.scad", "use <main.scad>\ncv = 1;\nfunction fc() = fb() + cv;\n")],
        "use <c.scad>\nbv = 2;\nfunction fb() = bv;\necho(fc());\n",
    );
    assert_eq!(echoed, ["ECHO: 3"]);
}

#[test]
fn UseStatement__AUseBackToTheMainFileSeesItsDeclarations() {
    let echoed = said(
        &[("b.scad", "use <main.scad>\nfunction fb() = fa() + 1;\n")],
        "use <b.scad>\nfunction fa() = 10;\necho(fb());\n",
    );
    assert_eq!(echoed, ["ECHO: 11"]);
}

#[test]
fn UseStatement__UsesDoublingAtEveryLevelLoadEachFileOnce() {
    // f_k uses g_k and h_k, which both use f_{k+1}: 2^40 ways to the last.
    let levels = 40;
    let dir = Dir::new();
    for k in 0..levels {
        let next = k + 1;
        dir.write(&format!("f{k}.scad"), &format!("use <g{k}.scad>\nuse <h{k}.scad>\nfunction f{k}() = 1;\n"));
        dir.write(&format!("g{k}.scad"), &format!("use <f{next}.scad>\nfunction g{k}() = f{next}();\n"));
        dir.write(&format!("h{k}.scad"), &format!("use <f{next}.scad>\n"));
    }
    dir.write(&format!("f{levels}.scad"), &format!("function f{levels}() = 7;\n"));
    let e = eval_file(&dir.write("main.scad", "use <g0.scad>\necho(g0());\n"));
    assert_eq!(e.echoed, ["ECHO: 1"]);
    // g0, f1..f40, and g1..g39 and h1..h39.
    assert_eq!(e.used.used_file_globals.len(), 1 + levels + 2 * (levels - 1));
}

#[test]
fn UseStatement__AFileUsedAgainTakesItsPlaceAtItsLastUse() {
    let files = [("x.scad", "function n() = \"x\";\n"), ("y.scad", "function n() = \"y\";\n")];
    let a = said(&files, "use <x.scad>\nuse <y.scad>\nuse <x.scad>\necho(n());\n");
    let b = said(&files, "use <x.scad>\nuse <y.scad>\necho(n());\n");
    assert_eq!(a, ["ECHO: \"x\""]);
    assert_eq!(b, ["ECHO: \"y\""]);
}

#[test]
fn UseStatement__AFileReachedTwoWaysIsLoadedOnceWithOneSetOfGlobals() {
    let dir = Dir::new();
    dir.write("base.scad", "k = 5;\nfunction fbase() = k;\n");
    dir.write("l.scad", "use <base.scad>\nfunction fl() = fbase();\n");
    dir.write("r.scad", "use <base.scad>\nfunction fr() = fbase();\n");
    let e = eval_file(&dir.write("main.scad", "use <l.scad>\nuse <r.scad>\necho([fl(), fr()]);\n"));
    assert_eq!(e.echoed, ["ECHO: [5, 5]"]);
    assert_eq!(e.used.used_file_globals.len(), 3);
    let mut names: Vec<_> = e.used.used_file_globals.iter().map(|g| g.path.rsplit('/').next().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["base.scad", "l.scad", "r.scad"]);
}

#[test]
fn UseStatement__ACycleDoesNotPassNamesThrough() {
    let echoed = said(
        &[
            ("p.scad", "use <q.scad>\nfunction fp() = fq() * 2;\n"),
            ("q.scad", "use <p.scad>\nfunction fq() = 21;\n"),
        ],
        "use <p.scad>\necho(fp());\necho(fq());\n",
    );
    assert_eq!(echoed.len(), 3);
    assert_eq!(echoed[0], "ECHO: 42");
    assert!(echoed[1].contains("WARNING: Ignoring unknown function 'fq'"), "{}", echoed[1]);
    assert_eq!(echoed[2], "ECHO: undef");
}

/// What the parser would warn of, in its order, and who sees which declaration: no script is run.
#[test]
fn UseGraph__OrdersWarningsAndScopes() {
    let dir = Dir::new();
    dir.write("lib.scad", "k = 1;\nk = 2;\nfunction f() = k;\nmodule m() {}\n");
    dir.write("late.scad", "s = \"\\q\";\n");
    let main = dir.write(
        "main.scad",
        "use <lib.scad>\nuse <late.scad>\na = 1;\nmodule n() { b = \"\\q\\q\"; b = 3; }\na = 2;\nuse <gone.scad>\n",
    );
    let run = FileRun::new(&get_ast_from_file(&main, false, true).unwrap(), &main, EvalOptions::default());
    let undefined = "WARNING: Undefined escape sequence in file";
    let log = run.log.borrow();
    assert_eq!(log.len(), 6, "{log:?}");
    assert!(log[0].starts_with(undefined) && log[0].ends_with("main.scad, line 4"), "{}", log[0]);
    assert_eq!(log[0], log[1]);
    assert_eq!(log[2], "WARNING: \"b\" was assigned on line 4 but was overwritten in file main.scad, line 4");
    assert_eq!(log[3], "WARNING: \"a\" was assigned on line 3 but was overwritten in file main.scad, line 5");
    assert!(log[4].starts_with(undefined) && log[4].ends_with("late.scad, line 1"), "{}", log[4]);
    assert_eq!(
        log[5],
        "WARNING: \"k\" was assigned on line 1 of \"lib.scad\" but was overwritten in file lib.scad, line 2"
    );

    let root = &run.used.root_scope;
    let [lib, late] = &run.used.used_file_globals[..] else { panic!("two files") };
    assert_eq!((lib.assignments.len(), lib.declarations.len(), late.own.len()), (1, 2, 1));
    let f = root.lookup_function("f").unwrap();
    assert_eq!(root.table.get(f), Some(lib.root), "f belongs to its own file");
    assert!(root.lookup_variable("k").is_none());
    assert_eq!((run.used.processed_nodes.len(), run.used.own_nodes_filtered.len()), (4, 2));
}
