//! `lib = import("lib.scad")`: a library as object(_type="lib", val=..., fn=..., mod=...), with the
//! shortcuts that let `lib.shape();` and `lib.foo()` reach into mod and fn.

use crate::common::*;
use crate::test_include_cache::alone;
use crate::test_use::{Dir, FileRun};
use openscad_rs_parser::{get_ast_from_file, get_program_from_file};

struct Run {
    /// What it said, each line ended.
    out: String,
    bodies: Vec<ColoredBody>,
}
fn run_nodes(nodes: &[NodeRef], path: &str, runs: usize) -> Run {
    let mut run = FileRun::new(nodes, path, EvalOptions::default());
    let mut bodies = vec![];
    for _ in 0..runs {
        run.ctx = EvalContext::make_root(&run.used.root_scope);
        bodies = run.run(true);
    }
    let out = run.log.borrow().iter().map(|l| format!("{l}\n")).collect();
    std::fs::remove_file(path).unwrap();
    Run { out, bodies }
}
fn main_file(code: &str) -> String {
    let path = temp_path("main.scad");
    std::fs::write(&path, code).unwrap();
    path
}
fn run(main: &str) -> Run {
    let path = main_file(main);
    run_nodes(&get_ast_from_file(&path, false, true).unwrap(), &path, 1)
}
/// The includes come from the cache of parsed files, so that the main program and a library can hold
/// the very same nodes.
fn run_shared(main: &str, runs: usize) -> Run {
    let path = main_file(main);
    run_nodes(&get_program_from_file(&path, false).unwrap().nodes, &path, runs)
}
fn echoes(src: &str) -> String {
    run(src).out
}

const LIB: &str = r#"
UP = [0, 0, 1];
_hidden = 5;
$special = 6;
r = rands(0, 1, 1)[0];
function box(x) = x * 2;
module box(x) cube(x);
function getr() = r;
function _priv() = 1;
cube = 99;
module usesCube() cube(1);
"#;

#[test]
fn ImportLibrary__ShapeAndExplicitForms() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!(
        "lib = import(\"{lib}\");\necho(lib._type, lib.val);\necho(lib.fn.box(3), \
        is_function(lib.fn.box), is_module(lib.mod.box), is_function(lib.mod.box));\necho([for (k = lib.fn) k], [for \
        (k = lib.mod) k]);\n"
    ));
    let out = &r.out;
    assert!(out.contains("ECHO: \"lib\", { UP : [0, 0, 1], r : "));
    assert!(out.contains(", cube : 99 }"));
    assert!(out.contains("ECHO: 6, true, true, false"));
    assert!(out.contains("ECHO: [\"box\", \"getr\"], [\"box\", \"usesCube\"]"));
}

#[test]
fn ImportLibrary__PrivatesAndDollarNames() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!(
        "a = import(\"{lib}\"); b = import(\"{lib}\", privates=true);\n\
        echo(is_undef(a.val._hidden), b.val._hidden, b.fn._priv(), is_undef(b.val[\"$special\"]));\n"
    ));
    assert!(r.out.contains("ECHO: true, 5, 1, true"));
}

#[test]
fn ImportLibrary__GlobalsOnceAndSharedScope() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!(
        "use <{lib}>\na = import(\"{lib}\"); b = import(\"{lib}\");\necho(a == b, a.val.r \
        == b.val.r, a.fn.getr() == a.val.r, getr() == a.val.r);\n"
    ));
    assert!(r.out.contains("ECHO: true, true, true, true"));
}

// The caller's own `wall`, set after the library was loaded, used to hide the
// library's from the library's own code.
#[test]
fn ImportLibrary__TheCallersVariablesNeverHideTheLibrarys() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "wall = 2; function w() = wall; module m() cube(wall); module e() echo(wall);");
    let r = run(&format!("b = import(\"{lib}\"); wall = 9;\necho(b.w(), wall); b.e(); b.m();"));
    assert_eq!(r.out, "ECHO: 2, 9\nECHO: 2\n");
    assert_eq!(r.bodies.len(), 1);
    assert_near!(r.bodies[0].solid().volume(), 8.0, 1e-9);
    // A used file's globals are read once too, here by x.
    let u = run(&format!("use <{lib}>\nx = w(); wall = 9;\necho(x, w(), wall);"));
    assert_eq!(u.out, "ECHO: 2, 2, 9\n");
}

// The library's own names, its globals and helper modules, still resolve there.
#[test]
fn ImportLibrary__RenderModuleMeasuresALibraryModule() {
    let dir = Dir::new();
    let lib = dir.write("measured.scad", "wall = 2;\nmodule _slab(s) cube([s, s, wall]);\nmodule plate(s) _slab(s);\n");
    let r = run(&format!(
        "b = import(\"{lib}\"); wall = 9;\necho(render_module(b.mod.plate, 5).volume, \
        render_module(b.mod.plate, s=1).volume);"
    ));
    assert_eq!(r.out, "ECHO: 50, 2\n");
    assert!(r.bodies.is_empty());
}

#[test]
fn ImportLibrary__NoLeakageEitherWay() {
    let dir = Dir::new();
    let lib = dir.write(
        "lib.scad",
        r#"
k = 1;
function readsK() = k;
function readsCallerOnly() = callerOnly;
module drawsCube() cube(2);
"#,
    );
    let r = run(&format!(
        "module cube(s) sphere(s);\nk = 100; callerOnly = 7;\nlib = import(\"{lib}\");\n\
        echo(lib.fn.readsK(), is_undef(lib.fn.readsCallerOnly()));\necho(is_undef(readsK));\nm = lib.mod.drawsCube; \
        m();\n"
    ));
    let out = &r.out;
    assert!(out.contains("ECHO: 1, true"));
    assert_eq!(r.bodies.len(), 1);
    // The library's cube(2) is the builtin, not the caller's sphere-drawing cube.
    assert_near!(r.bodies[0].solid().volume(), 8.0, 1e-9);
}

#[test]
fn ImportLibrary__IncludesAreExportedUsesAreNot() {
    let dir = Dir::new();
    let inner = dir.write("inner.scad", "function inc() = 1; INC = 2;");
    let used = dir.write("used.scad", "function usedFn() = 3;");
    let lib = dir.write("lib.scad", &format!("include <{inner}>\nuse <{used}>\nfunction own() = usedFn();"));
    let r = run(&format!("lib = import(\"{lib}\");\necho([for (k = lib.fn) k], lib.val.INC, lib.fn.own());\n"));
    assert!(r.out.contains("ECHO: [\"inc\", \"own\"], 2, 3"));
}

#[test]
fn ImportLibrary__ASyntaxErrorIsAnImportError() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "function f( = 1;");
    let main = main_file(&format!("lib = import(\"{lib}\");"));
    let ast = get_ast_from_file(&main, false, true).unwrap();
    let mut run = FileRun::new(&ast, &main, EvalOptions::default());
    match run.ev.evaluate(&run.used.processed_nodes, &run.ctx, &Default::default(), true) {
        Ok(_) => panic!("no error"),
        Err(e) => assert!(e.to_string().contains("import: Syntax error in "), "{e}"),
    }
    std::fs::remove_file(main).unwrap();
}

// -- Shortcuts --------------------------------------------------------------

#[test]
fn LibraryShortcuts__PositionPicksTheNamespace() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!(
        "lib = import(\"{lib}\");\necho(lib.box(3), lib.UP, lib[\"UP\"]);\nlib.box(2);\n\
        lib.mod.box(1);\n"
    ));
    assert!(r.out.contains("ECHO: 6, [0, 0, 1], undef"));
    assert_eq!(r.bodies.len(), 2);
}

#[test]
fn LibraryShortcuts__OwnKeysComeFirst() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!(
        "lib0 = import(\"{lib}\");\nlib = object(lib0, box=function(x) -x, UP=\"own\", \
        shape=module() {{ sphere(1); }});\necho(lib.box(3), lib.UP, lib.fn.box(3));\nlib.box(2);\nlib.shape();\n"
    ));
    assert!(r.out.contains("ECHO: -3, \"own\", 6"));
    // The own `box` is a function, so the statement call still finds lib.mod.box.
    assert_eq!(r.bodies.len(), 2);
}

#[test]
fn LibraryShortcuts__ValHoldsCallables() {
    let r = run("o = object(val=object(f=function(x) x+1, m=module() { cube(1); }));\necho(o.f(1));\no.m();\n");
    assert!(r.out.contains("ECHO: 2"));
    assert_eq!(r.bodies.len(), 1);
}

#[test]
fn LibraryShortcuts__AnObjectWithoutSectionsBehavesAsBefore() {
    let r = run("o = object(f=function(x) x*10, m=module(s) { cube(s); });\necho(o.f(2), is_undef(o.nope));\n\
        o.m(2);\n");
    assert!(r.out.contains("ECHO: 20, true"));
    assert_eq!(r.bodies.len(), 1);
    assert_near!(r.bodies[0].solid().volume(), 8.0, 1e-9);
}

#[test]
fn LibraryShortcuts__AMissNamesTheMember() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!("lib = import(\"{lib}\");\nx = lib.nope(1);\nlib.mod.nope();\ny = lib.mod.box(1);\n"));
    let out = &r.out;
    assert!(out.contains("Ignoring unknown function 'lib.nope'"));
    assert!(out.contains("Ignoring unknown module 'lib.mod.nope'"));
    assert!(out.contains("A module cannot be called as a function"));
}

#[test]
fn LibraryShortcuts__ReceiverFromAParameterAndALoop() {
    let r = run("module drawAll(objs) for (o = objs) o.m();\nfunction callIt(o) = o.f(1);\na = object(m=module() { \
        cube(1); }, f=function(x) x+1);\ndrawAll([a, a]);\necho(callIt(a), let(b = a) b.f(5));\n");
    assert!(r.out.contains("ECHO: 2, 6"));
    assert_eq!(r.bodies.len(), 2);
}

// -- self -------------------------------------------------------------------

#[test]
fn Self__FunctionalUpdateChains() {
    let out = echoes(
        "o = object(_type=\"incr\", x=0, incr=function(y=1) object(self, x=self.x+y));\no2 = o.incr(); \
        o3 = o.incr().incr(); o4 = o3.incr(10);\necho(o2.x, o3.x, o4.x, o4._type);\n",
    );
    assert!(out.contains("ECHO: 1, 2, 12, \"incr\""));
}

#[test]
fn Self__ADetachedMethodKeepsItsObject() {
    let r = run("c = object(r=2, area=function() self.r*self.r, draw=module(h) { cylinder(r=self.r, h=h); });\na = \
        c.area; d = c.draw;\necho(a());\nd(1);\n");
    assert!(r.out.contains("ECHO: 4"));
    assert_eq!(r.bodies.len(), 1);
}

#[test]
fn Self__ACopyRebinds() {
    let out = echoes("c = object(r=2, area=function() self.r*self.r);\necho(object(c, r=3).area(), c.area());\n");
    assert!(out.contains("ECHO: 9, 4"));
}

#[test]
fn Self__ABoundMethodStaysBound() {
    let out = echoes("c = object(r=2, area=function() self.r*self.r);\nk = object(r=5, m=c.area);\necho(k.m());\n");
    assert!(out.contains("ECHO: 4"));
}

#[test]
fn Self__BracketsAreRaw() {
    let out = echoes("c = object(r=2, area=function() self.r*self.r);\nf = c[\"area\"];\necho(is_undef(f()));\n");
    assert!(out.contains(
        "Ignoring unknown variable \"self\": a function or module literal has self only when read \
        from an object"
    ));
    assert!(out.contains("ECHO: true"));
}

#[test]
fn Self__Equality() {
    let out = echoes(
        "c = object(r=2, area=function() self.r, plain=function() 1);\nd = object(c);\necho(c.area == \
        c.area, c.area == d.area, c.plain == d.plain, c.plain == c[\"plain\"], c.area == c[\"area\"]);\n",
    );
    assert!(out.contains("ECHO: true, false, true, true, false"));
}

#[test]
fn Self__TheReceiverIsTheObjectReadFrom() {
    let out = echoes(
        "lib = object(tag=\"outer\", val=object(tag=\"inner\", who=function() self.tag));\n\
        echo(lib.who(), lib.val.who());\n",
    );
    assert!(out.contains("ECHO: \"outer\", \"inner\""));
}

#[test]
fn Self__NestedLiteralsCaptureLexically() {
    let out = echoes(
        "c = object(r=2, adder=function() function(y) self.r + y);\nother = object(r=100, \
        f=c.adder());\necho(c.adder()(1), other.f(1));\n",
    );
    assert!(out.contains("ECHO: 3, 3"));
}

#[test]
fn Self__ChildrenSeeTheCallersSelf() {
    let r = run("inner = object(s=1, wrap=module() { echo(\"in\", self.s); children(); });\nouter = object(s=2, \
        go=module() { inner.wrap() echo(\"child\", self.s); });\nouter.go();\n");
    let out = &r.out;
    assert!(out.contains("ECHO: \"in\", 1"));
    assert!(out.contains("ECHO: \"child\", 2"));
}

#[test]
fn Self__ALocalNamedSelfShadowsIt() {
    let out = echoes(
        "c = object(r=2, f=function(self) self, g=function() let(self = 7) self);\necho(c.f(5), \
        c.g());\n",
    );
    assert!(out.contains("ECHO: 5, 7"));
}

#[test]
fn Self__RecursionThroughSelf() {
    let out = echoes("m = object(fact=function(n) n <= 1 ? 1 : n * self.fact(n - 1));\necho(m.fact(5));\n");
    assert!(out.contains("ECHO: 120"));
}

#[test]
fn Self__NamedDeclarationsAndPlainLiteralsAreUnchanged() {
    let out = echoes(
        "function f() = 1;\ng = function(x) x;\no = object(f=function_ref(\"f\"), g=g);\necho(o.f == \
        function_ref(\"f\"), o.g == g, is_function(o.g));\n",
    );
    assert!(out.contains("ECHO: true, true, true"));
}

#[test]
fn Self__IsAnOrdinaryNameOutsideALiteral() {
    let out = echoes("self = 3; echo(self);\n");
    assert!(out.contains("ECHO: 3"));
}

#[test]
fn ImportLibrary__FeaturesAreAdvertised() {
    let out = echoes("echo(supported_feature(\"import-library\"), supported_feature(\"self\"));");
    assert!(out.contains("ECHO: 1, 1"));
}

#[test]
fn ImportLibrary__FoundInTheLibrariesFolder() {
    // As `use <mylib/lib.scad>` would find it: through OPENSCADPATH.
    if !alone() {
        return;
    }
    let dir = Dir::new();
    std::fs::create_dir(format!("{}/mylib", dir.path())).unwrap();
    dir.write("mylib/lib.scad", LIB);
    std::env::set_var("OPENSCADPATH", dir.path());
    let r = run("lib = import(\"mylib/lib.scad\"); echo(lib.fn.box(1));");
    assert!(r.out.contains("ECHO: 2"));
}

#[test]
fn ImportLibrary__DollarDefaultsFromTheLibrarysTopLevel() {
    let dir = Dir::new();
    let lib = dir.write(
        "lib.scad",
        r#"
$mode = "lib default";
function mode() = $mode;
module show() echo($mode);
"#,
    );
    let out = echoes(&format!(
        "lib = import(\"{lib}\");\necho(lib.mode(), let($mode = \"caller\") lib.mode());\n\
        lib.show();\necho(is_undef($mode));\n"
    ));
    assert!(out.contains("ECHO: \"lib default\", \"caller\""));
    assert!(out.contains("ECHO: \"lib default\"\n"));
    assert!(out.contains("ECHO: true"));
}

// -- Review fixes -----------------------------------------------------------

#[test]
fn ImportLibrary__SharedIncludesKeepTheMainFilesScope() {
    let dir = Dir::new();
    // The library includes what main includes: importing it must not move
    // main's own copy of those nodes into the library's scope.
    let common = dir.write("common.scad", "size = 1; function sz() = size; module part() cube(sz());");
    let lib = dir.write("mylib.scad", &format!("include <{common}>\nmodule widget() part();"));
    let r =
        run_shared(&format!("include <{common}>\nsize = 2;\ns = sz();\nw = import(\"{lib}\");\npart();\necho(s);"), 2);
    assert_eq!(r.bodies.len(), 1);
    assert_near!(r.bodies[0].solid().volume(), 8.0, 1e-9);
    assert!(!r.out.contains("unknown variable"));
}

#[test]
fn ImportLibrary__ImportingTheMainFileLeavesItsGlobalsAlone() {
    let path = temp_path("main.scad");
    let r =
        run_shared(&format!("r = rands(0, 1, 1)[0]; function g() = r;\nme = import(\"{path}\");\necho(r == g());"), 1);
    assert!(r.out.contains("ECHO: true"));
}

#[test]
fn ImportLibrary__AFileUsedByMainAndByTheLibraryIsOneFile() {
    let dir = Dir::new();
    let x = dir.write("X.scad", "r = rands(0, 1, 1)[0]; function getr() = r;");
    let lib = dir.write("lib.scad", &format!("use <{x}>\nfunction lr() = getr();"));
    let r = run(&format!(
        "use <{x}>\nL = import(\"{lib}\");\nX = import(\"{x}\");\necho(getr() == \
        L.fn.lr(), getr() == X.fn.getr());"
    ));
    assert!(r.out.contains("ECHO: true, true"));
}

#[test]
fn ImportLibrary__AValueMissWarns() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", LIB);
    let r = run(&format!("L = import(\"{lib}\");\nx = L.NOPE;\ny = L.val.NOPE2;\no = object(a = 1);\nz = o.nope;"));
    let out = &r.out;
    assert!(out.contains("Ignoring unknown variable \"L.NOPE\""));
    assert!(out.contains("Ignoring unknown variable \"L.val.NOPE2\""));
    assert!(!out.contains("o.nope")); // a plain object stays silent
}

#[test]
fn ImportLibrary__DollarDefaultsDoNotDependOnAUseLine() {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", "$mode = \"lib default\"; function mode() = $mode;");
    let used = dir.write("used.scad", "$umode = \"used\"; function umode() = $umode;");
    let r = run(&format!("use <{lib}>\nuse <{used}>\nL = import(\"{lib}\");\necho(L.mode(), is_undef(umode()));"));
    assert!(r.out.contains("ECHO: \"lib default\", true"));
}
