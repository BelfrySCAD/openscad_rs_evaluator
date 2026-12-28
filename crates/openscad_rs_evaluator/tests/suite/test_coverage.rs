//! Which statements, branches and bodies ran.

use crate::common::*;
use crate::test_use::{Dir, FileRun};
use openscad_rs_evaluator::coverage::*;
use std::collections::BTreeMap;
use CoverageKind::*;

fn with_coverage() -> EvalOptions {
    EvalOptions { coverage: true, ..Default::default() }
}
fn cover_and_log(code: &str) -> (CoverageResult, Vec<String>) {
    let mut e = prepare(code, with_coverage());
    e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), false).unwrap_or_else(|e| panic!("{e}"));
    (e.ev.coverage_result.take().expect("coverage is on"), e.messages())
}
pub fn cover(code: &str) -> CoverageResult {
    cover_and_log(code).0
}
fn cover_file(path: &str) -> CoverageResult {
    let ast = openscad_rs_parser::get_ast_from_file(path, false, true).unwrap();
    let mut run = FileRun::new(&ast, path, with_coverage());
    run.run(false);
    run.ev.coverage_result.expect("coverage is on")
}
fn hits_on(r: &CoverageResult, line: i32, kind: CoverageKind) -> Vec<u32> {
    r.spans.iter().filter(|s| s.position.line == line && s.kind == kind).map(|s| s.hits).collect()
}
/// Of the first one on the line.
fn hits(r: &CoverageResult, line: i32, kind: CoverageKind) -> Option<u32> {
    hits_on(r, line, kind).first().copied()
}
fn arm_hits(r: &CoverageResult, line: i32) -> Option<u32> {
    r.spans.iter().find(|s| s.position.line == line && s.kind == Statement && s.arm).map(|s| s.hits)
}
fn branch_hits(r: &CoverageResult, line: i32, column: i32) -> Option<u32> {
    let at = |s: &&CoverageSpan| s.position.line == line && s.position.column == column && s.kind == Branch;
    r.spans.iter().find(at).map(|s| s.hits)
}
fn count(r: &CoverageResult, kind: CoverageKind) -> usize {
    r.spans.iter().filter(|s| s.kind == kind).count()
}
fn file_name(origin: &str) -> &str {
    origin.rsplit('/').next().unwrap()
}

#[test]
fn Coverage__OffByDefaultAndEmptyWhenOff() {
    let e = evaluate_src("cube(1);");
    assert!(!EvalOptions::default().coverage);
    assert!(e.ev.coverage_result.is_none());
}

#[test]
fn Coverage__StatementsAndIfArms() {
    let r = cover(
        "a = 1;\nif (a > 0) {\n    cube(1);\n} else {\n    sphere(1);\n}\nfor (i = [0:2]) cube(i + 1);\n",
    );
    assert_eq!(hits(&r, 1, Statement), Some(1));
    assert_eq!(hits(&r, 2, Statement), Some(1));
    assert_eq!(arm_hits(&r, 3), Some(1));
    assert_eq!(arm_hits(&r, 5), Some(0));
    assert_eq!(hits(&r, 7, Statement), Some(1), "the for itself");
    assert_eq!(hits_on(&r, 7, Statement)[1], 3, "its body, once a turn");
}

#[test]
fn Coverage__TernaryArmsAndShortCircuit() {
    let r = cover(
        "function f(x) = x > 0 ? 1 : 2;\na = f(1);\nb = false && f(2);\nc = true || f(3);\nd = true && f(4);\n",
    );
    assert_eq!(hits(&r, 1, Body), Some(2), "f entered by a and d");
    assert_eq!(branch_hits(&r, 1, 25), Some(2), "true arm `1`");
    assert_eq!(branch_hits(&r, 1, 29), Some(0), "false arm `2`");
    assert_eq!(hits(&r, 3, Branch), Some(0));
    assert_eq!(hits(&r, 4, Branch), Some(0));
    assert_eq!(hits(&r, 5, Branch), Some(1));
}

#[test]
fn Coverage__BodiesForModulesFunctionsAndLiterals() {
    let r = cover(
        "module used() { cube(1); }\nmodule unused() { sphere(1); }\nfunction g() = 3;\n\
         h = function(x) x * 2;\nused();\nk = [h(1), h(2)];\n",
    );
    assert_eq!(hits(&r, 1, Body), Some(1));
    assert_eq!(hits(&r, 1, Statement), Some(1), "the cube inside used()");
    assert_eq!(hits(&r, 2, Body), Some(0));
    assert_eq!(hits(&r, 2, Statement), Some(0), "the sphere inside unused()");
    assert_eq!(hits(&r, 3, Body), Some(0));
    assert_eq!(hits(&r, 4, Body), Some(2));
}

#[test]
fn Coverage__ModuleLiteralsAreBodies() {
    let r = cover("a = object(m = module() { cube(1); });\nb = module(x = true ? 1 : 2) { sphere(x); };\na.m();\n");
    assert_eq!(hits(&r, 1, Body), Some(1));
    assert_eq!(hits(&r, 2, Body), Some(0));
    assert_eq!(count(&r, Body), 2);
    assert_eq!(count(&r, Branch), 2, "the ternary in the second one's default");
    let statements: Vec<u32> = r.spans.iter().filter(|s| s.kind == Statement).map(|s| s.hits).collect();
    assert_eq!(statements, [1, 1, 1, 0, 1], "a, its cube, b, its sphere, the call");
}

#[test]
fn Coverage__ComprehensionArms() {
    let r = cover("a = [for (i = [0:3]) if (i % 2 == 0) i else -i];\nb = [for (i = [0:3]) if (i > 10) i];\n");
    assert_eq!(count(&r, Branch), 3);
    assert_eq!(hits_on(&r, 1, Branch).iter().sum::<u32>(), 4, "two even, two odd");
    assert_eq!(hits_on(&r, 2, Branch).iter().sum::<u32>(), 0);
}

#[test]
fn Coverage__ModifiedStatementIsOneStatement() {
    let r = cover("%cube(1);\n#sphere(1);\n*cylinder(1);\n");
    assert_eq!(count(&r, Statement), 3);
    assert_eq!(hits(&r, 1, Statement), Some(1));
    assert_eq!(hits(&r, 2, Statement), Some(1));
    assert_eq!(hits(&r, 3, Statement), Some(1), "a disabled statement is still visited");
}

#[test]
fn Coverage__TailCalledBodyIsCounted() {
    let r = cover(
        "function inner(i) = i == 0 ? \"done\" : inner(i-1);\nfunction tail_caller(i) = inner(i);\n\
         echo(tail_caller(2));\n",
    );
    let inner_body = hits(&r, 1, Body).unwrap();
    let arms: u32 = hits_on(&r, 1, Branch).iter().sum();
    assert!(inner_body > 0, "a body reached only by tail calls still ran");
    assert_eq!(inner_body, arms, "every entry takes exactly one arm");
}

#[test]
fn Coverage__PerFilePercentages() {
    let r = cover(
        "function f(x) = x > 0 ? 1 : 2;\nmodule unused() { cube(1); }\na = f(1);\n\
         if (a == 1) sphere(1); else cube(1);\n",
    );
    assert_eq!(r.files.len(), 1);
    let f = &r.files[0];
    assert_eq!(f.bodies, 2);
    assert_eq!(f.bodies_hit, 1);
    assert_eq!(f.statements, 5, "cube in unused, a, if, sphere arm, cube arm");
    assert_eq!(f.statements_hit, 3);
    assert_eq!(f.branches, 4, "two ternary arms and two if arms");
    assert_eq!(f.branches_hit, 2);
    assert_eq!(f.spans, 9);
    assert_eq!(f.spans_hit, 5);
    assert_near!(f.percent(), 100.0 * 5.0 / 9.0, 1e-9);
    assert_near!(f.statement_percent(), 60.0, 1e-9);
    assert_near!(f.branch_percent(), 50.0, 1e-9);
    assert_near!(f.body_percent(), 50.0, 1e-9);
    assert_eq!(r.total.spans, f.spans);
    assert_eq!(r.total.spans_hit, f.spans_hit);
    assert_eq!(CoverageFileSummary::default().percent(), 100.0, "nothing to cover is fully covered");
}

#[test]
fn Coverage__IncludedAndUsedFilesCarryTheirOwnOrigin() {
    let dir = Dir::new();
    dir.write("inc.scad", "function inc_fn(x) = x + 1;\nfunction inc_unused() = 0;\n");
    dir.write("used.scad", "used_global = 5;\nfunction used_fn() = used_global;\nfunction used_unused() = 1;\n");
    let main = dir.write("main.scad", "include <inc.scad>\nuse <used.scad>\necho(inc_fn(1), used_fn());\n");
    let r = cover_file(&main);
    let of = |file: &str, kind| -> Vec<(i32, u32)> {
        let here = |s: &&CoverageSpan| s.kind == kind && file_name(&s.position.origin) == file;
        r.spans.iter().filter(here).map(|s| (s.position.line, s.hits)).collect()
    };
    let body = |file, line| of(file, Body).iter().find(|(l, _)| *l == line).unwrap().1;
    assert_eq!(body("inc.scad", 1), 1);
    assert_eq!(body("inc.scad", 2), 0);
    assert_eq!(body("used.scad", 2), 1);
    assert_eq!(body("used.scad", 3), 0);
    let statements = of("used.scad", Statement);
    assert_eq!(statements.len(), 1, "the used file's own variable can run too");
    assert_eq!(statements[0].1, 1, "and it did, when used_fn() first read it");
    let pct: BTreeMap<&str, f64> = r.files.iter().map(|f| (file_name(&f.origin), f.body_percent())).collect();
    assert_eq!(pct.len(), 3, "main, include and used file each get a summary");
    assert_near!(pct["inc.scad"], 50.0, 1e-9);
    assert_near!(pct["used.scad"], 50.0, 1e-9);
}

#[test]
fn Coverage__AFileUsedTwiceIsListedOnce() {
    let dir = Dir::new();
    dir.write("lib.scad", "function hit(x) = x;\nfunction miss(x) = x;\n");
    dir.write("a.scad", "use <lib.scad>\nfunction fa() = hit(1);\n");
    dir.write("b.scad", "use <lib.scad>\nfunction fb() = hit(2);\n");
    let main = dir.write("main.scad", "include <a.scad>\ninclude <b.scad>\necho(fa(), fb());\n");
    let mut r = cover_file(&main);
    let lib = r.files.iter().find(|f| file_name(&f.origin) == "lib.scad").unwrap().clone();
    r.spans.retain(|s| s.position.origin == lib.origin);
    let (first, second) = (hits_on(&r, 1, Body), hits_on(&r, 2, Body));
    assert_eq!(first.len(), 1, "one span per position, not one per parse");
    assert_eq!(first[0], 2);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0], 0);
    assert_eq!(lib.bodies, 2);
    assert_near!(lib.body_percent(), 50.0, 1e-9);
}

#[test]
fn Coverage__AFileReachedByNestedUseIsListed() {
    let dir = Dir::new();
    dir.write("lib.scad", "g = 1;\nfunction hit(x) = x + g;\nfunction miss(x) = x;\n");
    dir.write("mid.scad", "use <lib.scad>\nfunction f() = hit(1);\n");
    let mut r = cover_file(&dir.write("main.scad", "use <mid.scad>\necho(f(), f());\n"));
    r.spans.retain(|s| file_name(&s.position.origin) == "lib.scad");
    assert_eq!(hits_on(&r, 2, Body), [2]);
    assert_eq!(hits_on(&r, 3, Body), [0]);
    assert_eq!(hits_on(&r, 1, Statement), [1]);
}

#[test]
fn Coverage__KindNames() {
    assert_eq!(Statement.name(), "statement");
    assert_eq!(Branch.name(), "branch");
    assert_eq!(Body.name(), "body");
}

/// Each line hides one `?:` in another construct, and both its arms must be listed.
#[test]
fn Coverage__TernaryArmsFoundInsideEveryConstruct() {
    let lines = [
        "x = [0 : T : 9];",
        "x = -T;",
        "x = ~T;",
        "x = !T;",
        "x = T + 1;", "x = T - 1;", "x = T * 1;", "x = T / 1;", "x = T % 2;", "x = T ^ 2;",
        "x = T & 1;", "x = T | 1;", "x = T << 1;", "x = T >> 1;",
        "x = T == 1;", "x = T != 1;", "x = T > 1;", "x = T >= 1;", "x = T < 1;", "x = T <= 1;",
        "x = max(T, 0);",
        "x = [5, 6, 7][T];",
        "x = [T, 2, 3].x;",
        "x = let (a = T) a;",
        "x = echo(T) 1;",
        "x = assert(T) 1;",
        "x = profile_time(\"p\") T;",
        "x = [let (a = T) a];",
        "x = [each [T]];",
        "x = [for (i = [T]) i];",
        "x = [for (i = T; i < 2; i = i + 1) i];",
        "x = [let (a = T) each [a]];",
        "x = render() { cube(T); };",
        "intersection_for (i = [T]) cube(1);",
        "let (a = T) cube(a);",
        "echo(T) cube(1);",
        "assert(T) cube(1);",
        "!cube(T);",
        "cube(size = T);",
        "if (T == 1) cube(1);",
        "module m(a = T) cube(a); m();",
    ];
    let mut code = String::from("c = true;\n");
    for (i, line) in lines.iter().enumerate() {
        let line = line.replacen('T', "(c ? 1 : 2)", 1);
        // Each variable has a name of its own.
        code += &match line.strip_prefix("x = ") {
            Some(rest) => format!("x{i} = {rest}\n"),
            None => line + "\n",
        };
    }
    let (r, log) = cover_and_log(&code);
    for m in log {
        assert!(!m.contains("WARNING"), "{m}");
        assert!(!m.contains("ERROR"), "{m}");
    }
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(hits_on(&r, i as i32 + 2, Branch), [1, 0], "{line}");
    }
}

#[test]
fn Coverage__WalkSeesThroughCommentedExpressions() {
    let ast = get_ast_from_string("// lead\nx = /* c */ (true ? 1 : 2);\n", true, "<string>").unwrap();
    let found = collect_coverable(&ast, &[]);
    let count = |kind| found.iter().filter(|c| c.kind == kind).count();
    assert_eq!(count(Statement), 1, "the assignment; a comment is no statement");
    assert_eq!(count(Branch), 2);
}
