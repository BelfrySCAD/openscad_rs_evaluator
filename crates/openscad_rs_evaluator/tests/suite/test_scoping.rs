//! Which binding a name means, statement by statement.

use crate::common::*;

fn run_statements(code: &str) -> Evaluated {
    let mut e = prepare(code, EvalOptions::default());
    e.ev.eval_children(&e.ast, &e.ctx).unwrap();
    e
}
/// What the script says when only its tree is made.
fn resolved(code: &str) -> Vec<String> {
    let mut e = prepare(code, EvalOptions::default());
    e.tree = e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    e.messages()
}
fn variable(e: &Evaluated, name: &str) -> f64 {
    e.ctx.let_.find(name).unwrap().as_num().unwrap()
}

#[test]
fn Scoping__SequentialAssignmentVisibility() {
    let e = run_statements("a = 1 + 2 * 3;\nb = a * 2;");
    assert_double_eq!(variable(&e, "a"), 7.0);
    assert_double_eq!(variable(&e, "b"), 14.0);
}

#[test]
fn Scoping__DoubleAssignmentInSameScopeWarnsWithExactFormatAndLastWins() {
    let e = run_statements("a = 1;\na = 2;");
    assert_double_eq!(variable(&e, "a"), 2.0);
    assert_eq!(
        e.messages().last().unwrap(),
        "WARNING: \"a\" was assigned on line 1 but was overwritten in file <string>, line 2"
    );
}

#[test]
fn Scoping__DollarVarAssignmentGoesToDynNotLet() {
    let e = run_statements("$fn = 64;");
    assert_double_eq!(e.ctx.dyn_.find("$fn").unwrap().as_num().unwrap(), 64.0);
    assert!(!e.ctx.let_.has("$fn"));
    assert!(e.ctx.dyn_.is_explicit("$fn")); // the script assigned it, it is no default
}

#[test]
fn Scoping__SelfReferentialParameterDefaultDoesNotInfinitelyRecurse() {
    // The `x` on the right is the parameter, not the assignment being made.
    let said = resolved("module m(x) { x = is_undef(x) ? 5 : x; echo(x); }\nm();");
    assert_eq!(said.last().unwrap(), "ECHO: 5");
}

#[test]
fn Scoping__SelfReferentialParameterDefaultDoesNotWarnAboutOverwriting() {
    // A parameter assigned once is no variable assigned twice.
    for w in resolved("module m(x) { x = is_undef(x) ? 5 : x; } m();") {
        assert!(!w.contains("was overwritten"));
    }
}

#[test]
fn Scoping__FunctionForwardReferenceResolves() {
    let said = resolved("echo(double(5));\nfunction double(x) = x * 2;");
    assert_eq!(said.last().unwrap(), "ECHO: 10");
}

#[test]
fn Scoping__ModuleForwardReferenceResolves() {
    let e = eval_src("box(3);\nmodule box(s) { cube(s); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].body.as_ref().unwrap().volume(), 27.0, 1e-9);
}

#[test]
fn Scoping__DollarArgUndeclaredByCalleeFunctionDoesNotLeakToCallerDyn() {
    let e = run_statements("function f(x) = x;\na = f(x=1, $fn=99);\nb = $fn;");
    assert_double_eq!(variable(&e, "b"), 0.0);
    assert_double_eq!(e.ctx.dyn_.find("$fn").unwrap().as_num().unwrap(), 0.0);
}

#[test]
fn Scoping__ModuleLocalVariableDoesNotLeakToOuterScope() {
    let echoed = resolved("x = 10;\nmodule m() { x = 20; echo(x); }\nm();\necho(x);");
    assert_eq!(echoed.len(), 2);
    assert_eq!(echoed[0], "ECHO: 20");
    assert_eq!(echoed[1], "ECHO: 10");
}

#[test]
fn Scoping__ChildrenForwardedThroughIsolatedCallWithSameNamedParamStillSeesAncestorBinding() {
    // echo(path) stands in outer(), so it means outer()'s path, although wrapper(), which has a
    // `path` of its own, is still running when it is reached.
    let echoed = resolved(
        "module leaf() { children(0); }\n\
         module wrapper(path) { leaf() children(0); }\n\
         module outer() {\n    path = [1, 2, 3];\n    wrapper() echo(path);\n}\nouter();\n",
    );
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0], "ECHO: [1, 2, 3]");
}

/// There is no preview here, but the variable exists: scripts often say `$preview ? cheap : real`.
#[test]
fn SpecialVariables__PreviewIsAlwaysFalse() {
    let msgs = echoes("echo($preview, is_bool($preview), $preview ? \"p\" : \"r\");");
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0], "ECHO: false, true, \"r\"");
}

#[test]
fn Scoping__ReassignedVariableTakesItsLastValueAtItsFirstPosition() {
    let out = evaluate_src(
        "x = 1;\ny = x * 10;\nx = 2;\necho(y = y);\n\
         module m() {\n  u = 1;\n  v = u * 10;\n  u = 2;\n  echo(v = v);\n}\nm();\n\
         if (true) { a = 1; b = a + 1; a = 5; echo(b = b); }\n",
    )
    .messages();
    assert!(any_contains(&out, "ECHO: y = 20"));
    assert!(any_contains(&out, "ECHO: v = 20"));
    assert!(any_contains(&out, "ECHO: b = 6"));
    assert_eq!(out.iter().filter(|m| m.contains("but was overwritten")).count(), 3);
}

#[test]
fn Scoping__IndexedChildrenSeeTheirBlocksAssignments() {
    let out = evaluate_src(
        "module one() children(0);\nmodule both() { children(1); children([0:1]); }\n\
         one() { n = 2; for (i = [0:n]) echo(a = i); }\n\
         both() { k = 3; echo(b = k); echo(c = k + 1); }\n",
    )
    .messages();
    assert!(any_contains(&out, "ECHO: a = 2"));
    assert!(any_contains(&out, "ECHO: b = 3"));
    assert!(any_contains(&out, "ECHO: c = 4"));
    assert!(!any_contains(&out, "unknown variable"));
}

/// What the script prints, message by message. OpenSCAD's answers, where it can say.
#[track_caller]
fn expect_prints(src: &str, expected: &[&str]) {
    let said = evaluate_src(src).messages();
    let said: Vec<&str> = said.iter().map(|m| m.split("\nTRACE").next().unwrap()).collect();
    assert_eq!(said, expected, "{src}");
}

/// The let is in the slots of the module's frame, which are told by the module's declaration.
#[test]
fn Scoping__ALiteralInAModuleKeepsTheLetAroundIt() {
    expect_prints("module M() { f = let(k=3) function() k; echo(f()); } M();", &["ECHO: 3"]);
    expect_prints(
        "module M(p, k=1) {
           f = let(k=3) function() k; echo(f());
           g = [for(k=[4,5]) function(x) x+k+p]; echo(g[0](10), g[1](10));
           h = let(k=6) let(j=k+1) function() [j,k,p]; echo(h());
           i = [for(k=7,n=0;n<2;n=n+1,k=k+1) function() k]; echo(i[0](), i[1]());
           j = let(k=8) function() function() k; echo(j()());
           l = let(k=2, F=function() k, G=function() F()+k) G; echo(l());
           for(k=[12]) { m = let(z=1) function() k+z; echo(m()); }
         }
         M(100);",
        &["ECHO: 3", "ECHO: 114, 115", "ECHO: [7, 6, 100]", "ECHO: 7, 8", "ECHO: 8", "ECHO: 4", "ECHO: 13"],
    );
    // Passed on, and in a module literal, which OpenSCAD does not have.
    expect_prints("module K(F) echo(F());\nmodule T(a) K(let(b=a+1) function() [a,b]);\nT(5);", &["ECHO: [5, 6]"]);
    expect_prints("module M(p, k=1) { m = let(k=3) module() { echo(k,p); }; m(); }\nM(2);", &["ECHO: 3, 2"]);
}

/// Not the variables of whoever calls it, and those of the very call of the module it belongs to.
#[test]
fn Scoping__ANestedDeclarationReadsTheVariablesAroundItNotItsCallers() {
    expect_prints("module M(p) { function f() = p; module N(p) echo(f()); N(9); } M(5);", &["ECHO: 5"]);
    expect_prints("module M(p) { module O() echo(p); module N(p) O(); N(9); } M(5);", &["ECHO: 5"]);
    // From a block, a loop, a let and an if that have their own.
    expect_prints(
        "module M(p) {
           x = 1; function f() = [x, p];
           translate([0,0,0]) { x = 2; echo(f()); }
           for (p = [7]) echo(f());
           let (p = 8) echo(f());
           if (true) { p = 3; echo(f()); }
         }
         M(5);",
        &["ECHO: [1, 5]"; 4],
    );
    // Three levels, the same names at each.
    expect_prints(
        "module A(p) {
           function f() = p;
           module B(p) { function g() = [f(), p]; module C(p) echo(g(), p); C(3); }
           B(2);
         }
         A(1);",
        &["ECHO: [1, 2], 3"],
    );
    // Each call of a recursive module has its own.
    expect_prints(
        "module M(p) {
           function f() = p; module N(p) { echo(f(), p); children(); }
           if (p > 0) M(p-1) { N(10+p) echo(f()); children(); } else children();
         }
         M(2);",
        &["ECHO: 1, 11", "ECHO: 1", "ECHO: 2, 12", "ECHO: 2"],
    );
    // $-variables stay the caller's.
    expect_prints(
        "module M() {
           $d = 1; function f() = $d; module N($d) echo(f());
           N(4); echo(f()); echo(let($d=8) f());
         }
         M();",
        &["ECHO: 4", "ECHO: 1", "ECHO: 8"],
    );
}

/// Not its sibling parameters.
#[test]
fn Scoping__ANestedModulesDefaultReadsTheVariablesAroundIt() {
    expect_prints(
        "p = 0;
         module M(p) {
           b = p + 1; function h() = p;
           module N(q = p, r = b, s = h(), p = 8) echo(q, r, s, p);
           N();
         }
         M(5);",
        &["ECHO: 5, 6, 5, 8"],
    );
}

/// It may call them, probe them with is_undef(), or name them in a render()'s statements.
#[test]
fn Scoping__ALiteralKeepsEveryKindOfNameItsModuleGivesIt() {
    let k = "module K(L, F = 0, p = 77) echo(L());\n";
    expect_prints(
        &format!("{k}module M(F, p) {{ K(function() F()); K(function() is_undef(p)); }}\nM(function() 2);"),
        &["ECHO: 2", "ECHO: true"],
    );
    expect_prints(
        &format!(
            "{k}module M(p) {{
               module N() cube(p);
               K(function() render() {{ cube(p); }}.volume); K(function() render() {{ N(); }}.volume);
             }}
             M(2);"
        ),
        &["ECHO: 8"; 2],
    );
}

/// Not those of the block it is written in.
#[test]
fn Scoping__AReferenceReadsTheVariablesAroundItsDeclaration() {
    for f in ["function f", "function_ref(\"f\")"] {
        expect_prints(
            &format!("module M(p) {{ function f() = p; for (p = [7]) {{ g = {f}; echo(g()); }} }}\nM(5);"),
            &["ECHO: 5"],
        );
    }
    for m in ["module N", "module_ref(\"N\")"] {
        expect_prints(
            &format!("module M(p) {{ module N() echo(p); for (p = [7]) {{ m = {m}; m(); }} }}\nM(5);"),
            &["ECHO: 5"],
        );
    }
}

/// As every other block is. What is expected is OpenSCAD's, here and below.
#[test]
fn Scoping__ABlockUnderEchoAssertOrLetIsItsOwnScope() {
    expect_prints("a = 1; echo(\"x\") { a = 2; echo(a); } echo(a);", &["ECHO: \"x\"", "ECHO: 2", "ECHO: 1"]);
    expect_prints("a = 1; assert(a == 1) { a = 2; echo(a); } echo(a);", &["ECHO: 2", "ECHO: 1"]);
    expect_prints("a = 1; let(a = 3) { a = a + 1; echo(a); } echo(a);", &["ECHO: 4", "ECHO: 1"]);
    expect_prints(
        "a = 1; echo(\"x\") assert(true) { a = a + 5; echo(a); } echo(a);",
        &["ECHO: \"x\"", "ECHO: 6", "ECHO: 1"],
    );
    expect_prints("$x = 1; module s() echo($x); assert(true) { $x = 2; s(); } s();", &["ECHO: 2", "ECHO: 1"]);
    // A function of the module reads the module's variable, not the block's.
    expect_prints(
        "module m() { a = 1; function f() = a; assert(true) { a = 2; echo(a, f()); } echo(a, f()); } m();",
        &["ECHO: 2, 1", "ECHO: 1, 1"],
    );
    expect_prints(
        "module w() { a = 9; assert(true) { a = 7; children(); echo(a); } echo(a); } a = 1; w() echo(a);",
        &["ECHO: 1", "ECHO: 7", "ECHO: 9"],
    );
}

/// The name is unknown, or the file's variable of that name.
#[test]
fn Scoping__ANestedFunctionDoesNotSeeAVariableAssignedLater() {
    let unknown = "WARNING: Ignoring unknown variable \"v\" in file <string>, line 1";
    expect_prints("module m() { a = f(); v = 3; function f() = v; echo(a, f()); } m();", &[unknown, "ECHO: undef, 3"]);
    expect_prints("v = 9; module m() { a = f(); v = 3; function f() = v; echo(a, f()); } m();", &["ECHO: 9, 3"]);
    expect_prints("module m(v = 5) { a = f(); v = 3; function f() = v; echo(a, f()); } m();", &["ECHO: 5, 3"]);
    expect_prints(
        "module o() { v = 7; module m() { a = f(); v = 3; function f() = v; echo(a, f()); } m(); } o();",
        &["ECHO: 7, 3"],
    );
    expect_prints("module m() { a = f(); v = 3; function f(x = v) = x; echo(a, f()); } m();", &[unknown, "ECHO: undef, 3"]);
    expect_prints("module m() { a = f(); v = 3; function f() = is_undef(v); echo(a, f()); } m();", &["ECHO: true, false"]);
    expect_prints("module m() { f = function() v; a = f(); v = 3; echo(a, f()); } m();", &[unknown, "ECHO: undef, 3"]);
    expect_prints(
        "module m() { a = f(); v = function() 5; function f() = v(); echo(a, f()); } m();",
        &["WARNING: Ignoring unknown function 'v' in file <string>, line 1", "ECHO: undef, 5"],
    );
    // It used to call itself until it ran out of stack.
    expect_prints("module m() { v = f(); function f() = v; echo(v); } m();", &[unknown, "ECHO: undef"]);
    // A literal in a block, called before a variable of the block is assigned.
    expect_prints("q = 7; translate([0,0,0]) { f = function() q; a = f(); q = 1; echo(a, f()); }", &["ECHO: 7, 1"]);
    expect_prints("module m() { q = 7; if (true) { a = (function() q)(); q = 1; echo(a); } } m();", &["ECHO: 7"]);
    expect_prints("module m() { let(f = function() v, a = f(), v = 4) echo(a, f()); } m();", &[unknown, "ECHO: undef, 4"]);
    // At file level it was right already.
    expect_prints("a = f(); v = 3; function f() = v; echo(a, f());", &[unknown, "ECHO: undef, 3"]);
}

/// Its own name too.
#[test]
fn Scoping__ALiteralInALetListUsesTheNamesOfTheList() {
    expect_prints("echo(let(a = [function(n) n == 0 ? 0 : 1 + a[0](n - 1)]) a[0](3));", &["ECHO: 3"]);
    expect_prints(
        "module m(q) { x = let(a = [function(n) b + n + q], b = 4) a[0](3); echo(x); } m(7);",
        &["ECHO: 14"],
    );
    expect_prints("echo([for (i = [1:2]) let(z = [function() y + i], y = 5) z[0]()]);", &["ECHO: [6, 7]"]);
    expect_prints("i = 7; echo([for (f = [function() i], i = 0; i < 2; i = i + 1) f[0]()]);", &["ECHO: [0, 0]"]);
    expect_prints("echo(let(f = [function() g(1)], g = function(x) x + 1) f[0]());", &["ECHO: 2"]);
    expect_prints("echo(let(f = [function() b], b = 4) let(b = 5) [f[0](), b]);", &["ECHO: [4, 5]"]);
}

/// A module literal may use any name of the list. A $-name is no such variable: it is the caller's.
#[test]
fn Scoping__AModuleLiteralInALetListUsesTheNamesOfTheList() {
    expect_prints("x = let(m = module() { echo($x, k); }, $x = 3, k = 2) m; $x = 1; x();", &["ECHO: 1, 2"]);
    expect_prints("x = let(m = module(n) { echo(n); if (n > 0) m(n - 1); }) m; x(1);", &["ECHO: 1", "ECHO: 0"]);
}

/// Until then it means what it does outside the list.
#[test]
fn Scoping__ALiteralInALetListDoesNotSeeANameBeforeItIsAssigned() {
    let unknown = "WARNING: Ignoring unknown variable \"b\" in file <string>, line 1";
    // The name being assigned: this used to call itself until the stack ran out.
    expect_prints("echo(let(b = (function() b)()) b);", &[unknown, "ECHO: undef"]);
    expect_prints("b = 1; echo(let(b = (function() b + 1)()) b);", &["ECHO: 2"]);
    expect_prints("function f(b) = let(b = (function() b + 1)()) b; echo(f(1));", &["ECHO: 2"]);
    expect_prints(
        "function f(b) = let(h = function(n) let(b = (function() b + n)()) b) h(10); echo(f(1));",
        &["ECHO: 11"],
    );
    expect_prints("echo([for (i = [1:3]) let(i = (function() i * 2)()) i]);", &["ECHO: [2, 4, 6]"]);
    // One further on, read before and after.
    expect_prints(
        "echo(let(f = [function() b], x = f[0](), b = 4, y = f[0]()) [x, y]);",
        &[unknown, "ECHO: [undef, 4]"],
    );
    expect_prints("b = 1; echo(let(f = [function() b], x = f[0](), b = 4, y = f[0]()) [x, y]);", &["ECHO: [1, 4]"]);
    expect_prints("function f(b) = let(a = [function() b], b = 4) a[0](); echo(f(9));", &["ECHO: 4"]);
    expect_prints(
        "g = function() 5; echo(let(f = function() g(), v = f(), g = function() 6) [v, f()]);",
        &["ECHO: [5, 6]"],
    );
}

#[test]
fn Scoping__ARenderInALiteralReadsTheVariablesAroundIt() {
    expect_prints(
        "function f(k) = let(m = [function() render() { cube(l); }.volume], l = k + 1) m[0](); echo(f(2));",
        &["ECHO: 27"],
    );
    expect_prints(
        "function f(k) = let(m = function() render() { q = k + 1; cube([k, q, 1]); }.volume) m(); echo(f(2));",
        &["ECHO: 6"],
    );
}

/// Only one of the ternary's literals names the function after it; choosing the other one crashed.
#[test]
fn Scoping__OneLiteralOfATernaryUsesTheNextFunctionOfTheList() {
    let script = |k: &str| format!("k = {k}; echo(let(a = k > 1 ? function() 1 : function() d(), d = function() 2) a());");
    expect_prints(&script("3"), &["ECHO: 1"]);
    expect_prints(&script("0"), &["ECHO: 2"]);
}

/// The condition of a ternary of literals runs before any of the list's later names is assigned.
#[test]
fn Scoping__TheConditionBeforeALiteralDoesNotSeeTheNamesOfTheList() {
    expect_prints(
        "b = 7; echo(let(a = b == 7 ? function() 1 : function() 2, b = function() 1) a());",
        &["ECHO: 1"],
    );
    expect_prints(
        "a = 7; echo(let(a = a == 7 ? function(n) n == 0 ? 0 : 1 + a(n - 1) : function() 2) a(4));",
        &["ECHO: 4"],
    );
    expect_prints(
        "g = function() 5; echo(let(f = function() g(), h = f() == 5 ? function() 1 : function() 2, \
         g = function() 3) [h(), f()]);",
        &["ECHO: [1, 3]"],
    );
}
#[test]
fn Scoping__ALiteralInAComprehensionsLetUsesTheNextFunctionOfTheList() {
    expect_prints(
        "echo([for(q = [1, 2]) let(a = [function() b()], b = function() q) each [a[0]()]]);",
        &["ECHO: [1, 2]"],
    );
}
