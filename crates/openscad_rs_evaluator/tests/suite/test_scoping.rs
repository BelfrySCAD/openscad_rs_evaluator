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
