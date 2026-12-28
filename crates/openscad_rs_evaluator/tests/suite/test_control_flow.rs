use crate::common::*;
use std::sync::atomic::{AtomicBool, Ordering};


// Runs `code` as a full top-level script (all statements, not just a bare
// expression) and returns the root EvalContext's final `let_` bindings --
// lets a test inspect an assignment's final value the way a script author
// would, without needing echo() output capture.
// -- for loops (statement) -------------------------------------------------

#[test]
fn ForLoop__ProducesOneCubePerIteration() {
    let e = eval_src("for (i = [0:2]) translate([i*3,0,0]) cube(1);");
    assert_eq!(e.tree.len(), 3); // transparent -- 3 sibling translate nodes, no wrapping "for" node
    assert_eq!(e.bodies.len(), 3);
    let b0 = e.bodies[0].solid().bounding_box();
    let b2 = e.bodies[2].solid().bounding_box();
    assert_near!(b0.min.x, 0.0, 1e-9);
    assert_near!(b2.min.x, 6.0, 1e-9);
}

#[test]
fn ForLoop__MultipleVariablesProduceCartesianProduct() {
    let e = eval_src("for (i = [0:1], j = [0:1]) translate([i,j,0]) cube(1);");
    assert_eq!(e.bodies.len(), 4); // 2x2
}

// A later `for`-clause dimension's own range CAN depend on an earlier
// dimension's current binding (a standard triangular-loop idiom) --
// verified directly against real OpenSCAD.app: `for (i=[0:2], j=[0:i])`
// produces (0,0)(1,0)(1,1)(2,0)(2,1)(2,2), NOT a flat 3x3 product and NOT
// an "unknown variable \"i\"" warning. Regression test for a real bug: this
// used to evaluate every dimension's own range expression exactly once,
// upfront, against the ORIGINAL (pre-loop) ctx, so `j`'s own `[0:i]` never
// saw `i` at all.
#[test]
fn ForLoop__LaterDimensionRangeCanDependOnEarlierBindingCompiled() {
    let echoed = run_script("for (i = [0:2], j = [0:i]) echo(i, j);").messages();
    assert_eq!(echoed, ["ECHO: 0, 0", "ECHO: 1, 0", "ECHO: 1, 1", "ECHO: 2, 0", "ECHO: 2, 1",
                                                 "ECHO: 2, 2"]);
}

#[test]
fn ForLoop__IteratesOverAPlainList() {
    let e = eval_src("for (r = [1,2,3]) translate([r*10,0,0]) sphere(r=r, $fn=8);");
    assert_eq!(e.bodies.len(), 3);
}

#[test]
fn ForLoop__ScalarIterableIsTreatedAsSingleElement() {
    // The statement-form `for` (distinct from a list-comprehension `for`
    // clause, which never reaches this since scalars there are handled by
    // expandIterable's own bare-scalar fallback tested in test_value.cpp)
    // -- a bare scalar iterable produces exactly one iteration.
    let echoed = run_script("for (x = 5) { echo(x); }").messages();
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0], "ECHO: 5");
}

#[test]
fn ForLoop__UndefIterableProducesNoIterations() {
    let echoed = run_script("for (x = undef) { echo(x); }").messages();
    assert!(echoed.is_empty());
}

#[test]
fn ForLoop__BodyLocalVariableVisibleToSiblingStatementsInBody() {
    let echoed = run_script("for (a = [1:3]) { x = a * 2; echo(x); }").messages();
    assert_eq!(echoed.len(), 3);
    assert_eq!(echoed[0], "ECHO: 2");
    assert_eq!(echoed[1], "ECHO: 4");
    assert_eq!(echoed[2], "ECHO: 6");
}

// -- if / if-else -----------------------------------------------------------

#[test]
fn IfStatement__TrueBranchProducesGeometry() {
    let e = eval_src("if (true) cube(1);");
    assert_eq!(e.bodies.len(), 1);
}

#[test]
fn IfStatement__FalseBranchProducesNothing() {
    let e = eval_src("if (false) cube(1);");
    assert!(e.bodies.is_empty());
}

#[test]
fn IfElseStatement__PicksCorrectBranch() {
    let e = eval_src("if (1 > 2) cube(1); else sphere(1, $fn=8);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "sphere");
}

// An if/else branch body is its own scope in OpenSCAD: assignments inside
// it are visible for the rest of the branch, but must NOT survive the
// closing brace. Regression tests for a real bug -- the branch used to be
// evaluated against the ENCLOSING context, so its writes escaped and
// silently changed later geometry. BOSL2's half_of() hit exactly this:
// it reassigns `v` inside an `else if`, which clobbered the outer `v` for
// everything after it, and also produced a bogus "assigned on line N but
// was overwritten" warning for what is really a shadow.
//
// Every case below was verified against real OpenSCAD 2026.02.01 first.

fn check_branch_is_its_own_scope() {
    let echoed = run_script("a = 1;\nif (true) { a = 2; if (true) { a = 3; echo(deep=a); } echo(mid=a); }\necho(outer=a);\n").messages();
    // Each nesting level shadows independently: the inner writes are gone
    // by the time control leaves each brace.
    assert_eq!(echoed, ["ECHO: deep = 3", "ECHO: mid = 2", "ECHO: outer = 1"]);
}

fn check_branch_dollar_var_does_not_escape() {
    let echoed = run_script("$fn = 8;\nif (true) { $fn = 64; echo(inside=$fn); }\necho(after=$fn);\n").messages();
    // `$`-vars are scoped by the branch too, not just plain names.
    assert_eq!(echoed, ["ECHO: inside = 64", "ECHO: after = 8"]);
}

fn check_double_assignment_within_one_branch_still_warns() {
    let messages = run_script("if (true) { z = 1; z = 2; echo(z=z); }\n").messages();
    // The branch gets a FRESH dynPositions level, so shadowing an outer
    // name is not reported -- but two assignments to the same name inside
    // the one branch share that level and must still warn, exactly as
    // OpenSCAD does. Guards against "fixing" the leak by disabling the
    // check outright.
    let warned = any_contains(&messages, "\"z\" was assigned on line 1 but was overwritten");
    assert!(warned);
    assert!(messages.iter().any(|m| m == "ECHO: z = 2"));
}

fn check_shadowing_an_outer_name_does_not_warn() {
    let messages = run_script("y = 1;\nif (true) { y = 99; }\n").messages();
    let warned = any_contains(&messages, "was overwritten");
    assert!(!(warned));
}

fn check_else_if_branch_is_its_own_scope() {
    // The shape BOSL2's half_of() has: a module-body assignment, then a
    // reassignment of the same name inside an `else if` branch.
    let echoed = run_script("module m(v=1) {\n    v = v + 1;\n    if (false) { echo(unused=v); } else if (true) { v = v * 10; echo(inner=v); }\n    echo(outer=v);\n}\nm(2);\n").messages();
    assert_eq!(echoed, ["ECHO: inner = 30", "ECHO: outer = 3"]);
}

#[test]
fn IfBranchScope__BranchIsItsOwnScopeCompiled() { check_branch_is_its_own_scope(); }

#[test]
fn IfBranchScope__DollarVarDoesNotEscapeCompiled() { check_branch_dollar_var_does_not_escape(); }

#[test]
fn IfBranchScope__DoubleAssignmentWithinOneBranchStillWarnsCompiled() {
    check_double_assignment_within_one_branch_still_warns();
}

#[test]
fn IfBranchScope__ShadowingAnOuterNameDoesNotWarnCompiled() { check_shadowing_an_outer_name_does_not_warn(); }

#[test]
fn IfBranchScope__ElseIfBranchIsItsOwnScopeCompiled() { check_else_if_branch_is_its_own_scope(); }

// A builtin operator's braced child block is its own scope too -- the same
// OpenSCAD rule as an if-branch, on a different code path (an
// Op::OpenLetScope/Op::CloseExprScope bracket inside emitBuiltinWrap /
// emitCsgWrap). Regression tests for the same class of bug: these writes
// used to escape into the enclosing scope.
//
// User-module child blocks were always correct (their children are
// evaluated through childrenCallerCtx), and are pinned here so that stays
// true.

fn check_operator_block_is_its_own_scope(op_call: &str) {
    let echoed = run_script(&format!("a = 1;\n{op_call} {{ a = 99; cube(1); }}\necho(after=a);\n")).messages();
    assert_eq!(echoed, ["ECHO: after = 1"]);
}

fn check_operator_block_dollar_var_does_not_escape() {
    let echoed = run_script("$fn = 8;\ntranslate([0,0,0]) { $fn = 64; echo(inside=$fn); cube(1); }\necho(after=$fn);\n").messages();
    assert_eq!(echoed, ["ECHO: inside = 64", "ECHO: after = 8"]);
}

fn check_operator_block_assignment_is_visible_within_the_block() {
    // Scoping the block must not break the ordinary case: a name assigned
    // in the block is still visible to the rest of it (and, for a CSG
    // operator, across resolveCsg's assignment/geometry two-pass split).
    let echoed = run_script("union() { s = 3; echo(seen=s); cube(s); }\n").messages();
    assert_eq!(echoed, ["ECHO: seen = 3"]);
}

fn check_block_assignment_cannot_feed_back_into_operator_arguments() {
    // The operator's own arguments are resolved against the OUTER ctx,
    // before the block scope opens -- so this translates by 1, not by 99.
    // (That is why the compiled bracket sits INSIDE Push/PopBuiltinWrap.)
    let r = run_script("d = 1;\ntranslate([d,0,0]) { d = 99; cube(1); }\n");
    assert_double_eq!(as_num(var_value(&r, "d")), 1.0);
}

fn check_user_module_child_block_is_its_own_scope() {
    let echoed = run_script("c = 1;\nmodule wrap() { children(); }\nwrap() { c = 99; cube(1); }\necho(after=c);\n").messages();
    assert_eq!(echoed, ["ECHO: after = 1"]);
}

#[test]
fn OperatorBlockScope__TransformBlockIsItsOwnScopeCompiled() {
    check_operator_block_is_its_own_scope("translate([0,0,0])");
}

#[test]
fn OperatorBlockScope__CsgBlockIsItsOwnScopeCompiled() { check_operator_block_is_its_own_scope("union()"); }

#[test]
fn OperatorBlockScope__ColorBlockIsItsOwnScopeCompiled() { check_operator_block_is_its_own_scope("color(\"red\")"); }

#[test]
fn OperatorBlockScope__DollarVarDoesNotEscapeCompiled() { check_operator_block_dollar_var_does_not_escape(); }

#[test]
fn OperatorBlockScope__AssignmentVisibleWithinTheBlockCompiled() {
    check_operator_block_assignment_is_visible_within_the_block();
}

#[test]
fn OperatorBlockScope__BlockAssignmentCannotFeedBackIntoArgumentsCompiled() {
    check_block_assignment_cannot_feed_back_into_operator_arguments();
}

#[test]
fn OperatorBlockScope__UserModuleChildBlockIsItsOwnScopeCompiled() { check_user_module_child_block_is_its_own_scope(); }

// A function literal declared in a MODULE body captures that body's
// bindings, including the module's own parameters, and keeps them when it
// escapes -- passed to another module and called there.
//
// The VM tries to snapshot only the names it can resolve, and inside a module body
// it can resolve none: module parameters are bound natively into ctx.let_
// rather than slot-addressed, and a module chunk compiles with no enclosing
// level. So the literal was frozen as a captureless constant and its free
// names resolved against whatever ctx CALLED it -- silently undef.
//
// Verified against real OpenSCAD 2026.02.01: every case below echoes 20.

fn check_escaping_closure_keeps_its_defining_scope(body: &str) {
    let echoed = run_script(body).messages();
    assert_eq!(echoed, ["ECHO: r = 20"]);
}

#[test]
fn EscapingClosure__CapturesModuleParameterCompiled() {
    check_escaping_closure_keeps_its_defining_scope(
        "module callee(fn) { echo(r = fn(2)); }\nmodule caller(s=100) { f = function (x) s / 8 * x; callee(f); }\ncaller(80);\n");
}

// BOSL2's attachable(override=...) shape: the closure travels inside a list.
#[test]
fn EscapingClosure__SurvivesInsideAListCompiled() {
    check_escaping_closure_keeps_its_defining_scope(
        "module callee(spec) { echo(r = spec[0](2)); }\nmodule caller(s=100) { f = function (x) s / 8 * x; callee([f]); }\ncaller(80);\n");
}

// The callee has its OWN `s`. The closure must still see the one it was
// written next to -- this is what proves it captures rather than merely
// resolving late.
#[test]
fn EscapingClosure__IsNotCapturedByTheCallersOwnBindingCompiled() {
    check_escaping_closure_keeps_its_defining_scope(
        "module callee(fn, s=999) { echo(r = fn(2)); }\nmodule caller(s=100) { f = function (x) s / 8 * x; callee(f); }\ncaller(80);\n");
}

// A literal closing over nothing keeps the cheap frozen-constant path.
#[test]
fn EscapingClosure__CapturelessLiteralStillWorksCompiled() {
    let echoed = run_script("module callee(fn) { echo(r = fn(4)); }\nmodule caller() { callee(function (x) x * 5); }\ncaller();\n").messages();
    assert_eq!(echoed, ["ECHO: r = 20"]);
}

// -- let (statement + expression forms) --------------------------------

// The let STATEMENT form has the same sequential visibility as the
// expression form: a later binding sees an earlier one. Verified against
// real OpenSCAD 2026.02.01, which echoes 2 for both forms below.
//
// This was wrong for a long time, described in-source as a deliberate port
// of "the reference's _eval_let_block" -- that reference being this
// project's own earlier implementation, which had the same bug. BOSL2 leans
// on it: isosurface.scad chains five bindings where each uses the previous,
// and rounding.scad's join_prism examples do too.

fn check_let_statement_is_sequential() {
    let echoed = run_script("let (a = 1, b = a + 1) echo(b = b);\n").messages();
    assert_eq!(echoed, ["ECHO: b = 2"]);
}

fn check_let_statement_shadows_without_escaping() {
    // The inner a=2 is what b sees, and it does not survive the block.
    let echoed = run_script("a = 1;\nlet (a = 2, b = a + 1) echo(inside_a = a, inside_b = b);\necho(after_a = a);\n").messages();
    assert_eq!(echoed, ["ECHO: inside_a = 2, inside_b = 3",
                                                 "ECHO: after_a = 1"]);
}

fn check_let_statement_chains_several_bindings() {
    // The isosurface.scad shape: each binding built from the previous.
    let echoed = run_script("let (a = 2, b = a * 3, c = b + a, d = c * b) echo(d = d);\n").messages();
    assert_eq!(echoed, ["ECHO: d = 48"]);
}

#[test]
fn LetStatementScope__IsSequentialCompiled() { check_let_statement_is_sequential(); }

#[test]
fn LetStatementScope__ShadowsWithoutEscapingCompiled() { check_let_statement_shadows_without_escaping(); }

#[test]
fn LetStatementScope__ChainsSeveralBindingsCompiled() { check_let_statement_chains_several_bindings(); }

#[test]
fn LetStatement__BindsVisibleInsideBlockOnly() {
    let e = eval_src("let(s=3) cube(s);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 3.0, 1e-9);
}

#[test]
fn LetExpression__SequentialBindingsSeeEarlierOnes() {
    let r = run_script("x = let(a=1, b=a+1, c=b+1) c;");
    assert_double_eq!(as_num(var_value(&r, "x")), 3.0);
}

#[test]
fn LetStatementForm__BindingsDoNotEscapeTheBlock() {
    let r = run_script("a = 100;\nlet(a=1, b=a+1) { x = b; }");
    assert_double_eq!(as_num(var_value(&r, "a")), 100.0);
}

// -- echo / assert --------------------------------------------------------

#[test]
fn Echo__FormatsArgumentsCommaSeparated() {
    let captured = run_script("echo(1, \"a\", true);").last_message();
    assert_eq!(captured, "ECHO: 1, \"a\", true");
}

#[test]
fn Echo__FormatsListValue() {
    // fmtValue's own ListPtr branch -- every other echo test in this file
    // uses only scalar arguments.
    let captured = run_script("echo([1, 2, 3]);").last_message();
    assert_eq!(captured, "ECHO: [1, 2, 3]");
}

#[test]
fn Echo__FormatsRangeValue() {
    let captured = run_script("echo([2:1:10]);").last_message();
    assert_eq!(captured, "ECHO: [2 : 1 : 10]");
}

#[test]
fn Echo__FormatsNonEmptyObjectValue() {
    let captured = run_script("echo(object(a=1, b=2));").last_message();
    assert_eq!(captured, "ECHO: { a : 1, b : 2 }");
}

#[test]
fn Echo__FormatsEmptyObjectValue() {
    let captured = run_script("echo(object());").last_message();
    assert_eq!(captured, "ECHO: { }");
}

#[test]
fn Echo__FormatsFunctionLiteralValue() {
    // The reference prints a function literal as its own source, and this
    // used to assert "<function-literal>" while claiming that matched it.
    // It does not: `echo(function(x) x);` run through the real binary
    // prints `ECHO: function(x) x`, byte for byte what is expected here.
    // See format_closure.cpp.
    let captured = run_script("echo(function(x) x);").last_message();
    assert_eq!(captured, "ECHO: function(x) x");
}

#[test]
fn Echo__FormatsEveryKindOfExpressionInAFunctionLiteral() {
    // Every expression kind format_closure.cpp prints. Expected output is
    // OpenSCAD 2026.11-RC1's for the same lines, byte for byte.
    let cases = [
        ("echo(function(x) -x + !x);",
         "ECHO: function(x) (-x + !x)"),
        ("echo(function(x) ~x);",
         "ECHO: function(x) ~x"),
        ("echo(function(a, b) a - b / 2 % 3 ^ 2);",
         "ECHO: function(a, b) (a - ((b / 2) % (3 ^ 2)))"),
        ("echo(function(a, b) (a & b) | (a << 1) | (b >> 2));",
         "ECHO: function(a, b) (((a & b) | (a << 1)) | (b >> 2))"),
        ("echo(function(a, b) a && b || !a);",
         "ECHO: function(a, b) ((a && b) || !a)"),
        ("echo(function(a, b) [a != b, a >= b, a < b, a <= b]);",
         "ECHO: function(a, b) [(a != b), (a >= b), (a < b), (a <= b)]"),
        ("echo(function(x) [0 : x], function(x) [0 : 2 : x]);",
         "ECHO: function(x) [0 : x], function(x) [0 : 2 : x]"),
        ("echo(function(v) v[0] + v.x + norm(v) + max(v, 1));",
         "ECHO: function(v) (((v[0] + v.x) + norm(v)) + max(v, 1))"),
        ("echo(function(x) round(x, n = 2));",
         "ECHO: function(x) round(x, n = 2)"),
        ("echo(function(x) let(y = x + 1, z = y * 2) z);",
         "ECHO: function(x) let(y = (x + 1), z = (y * 2)) z"),
        ("echo(function(x) assert(x > 0, \"neg\") x);",
         "ECHO: function(x) assert((x > 0), \"neg\") x"),
        ("echo(function(x) [for (i = [0 : x]) i * 2]);",
         "ECHO: function(x) [for(i = [0 : x]) ((i * 2))]"),
        ("echo(function(x) [for (i = 0; i < x; i = i + 1) i]);",
         "ECHO: function(x) [for(i = 0;(i < x);i = (i + 1)) i]"),
        ("echo(function(x) [for (i = [0 : x]) if (i % 2) i]);",
         "ECHO: function(x) [for(i = [0 : x]) (if((i % 2)) (i))]"),
        ("echo(function(x) [for (i = [0 : x]) if (i % 2) i else -i]);",
         "ECHO: function(x) [for(i = [0 : x]) (if((i % 2)) (i) else (-i))]"),
        ("echo(function(x) [each x, for (i = x) each i]);",
         "ECHO: function(x) [each (x), for(i = x) (each (i))]"),
        ("echo(function(x) [for (i = [0 : x]) let(j = i * i) j]);",
         "ECHO: function(x) [for(i = [0 : x]) (let(j = (i * i)) j)]"),
        // A let is wrapped around a clause, not around a plain value.
        ("echo(function(x) [for (i = [0:x]) let(a = i) if (a > 0) a]);",
         "ECHO: function(x) [for(i = [0 : x]) (let(a = i) (if((a > 0)) (a)))]"),
        ("echo(function(x) [let(a = 1) let(b = 2) each a]);",
         "ECHO: function(x) [let(a = 1) (let(b = 2) (each (a)))]"),
        ("echo(function(x) [for (i = 0; i < x; i = i + 1) let(a = i) for (j = a) j]);",
         "ECHO: function(x) [for(i = 0;(i < x);i = (i + 1)) let(a = i) (for(j = a) (j))]"),
        ("echo(function(x) [let(a = 1) let(b = 2) a]);",
         "ECHO: function(x) [let(a = 1) let(b = 2) a]"),
        ("echo(function(x) /* note */ x);",
         "ECHO: function(x) x"),
    ];
    for (script, expected) in cases {
        let captured = run_script(script).last_message();
        assert_eq!(captured, expected);
    }
}

#[test]
fn Echo__FormatsProfileTimeInAFunctionLiteral() {
    // profile_time() is ours, so there is no OpenSCAD output to match;
    // it prints like let() and assert().
    let captured = run_script("echo(function(x) profile_time(\"t\") x + 1);").last_message();
    assert_eq!(captured, "ECHO: function(x) profile_time(\"t\") (x + 1)");
}

#[test]
fn AssertStatement__PassingAssertionIsANoOp() {
    run_script("assert(1 == 1);");
}

#[test]
fn AssertStatement__FailingAssertionThrowsWithExactMessageFormat() {
    let e = eval_failure("assert(1 == 2, \"nope\");");
    assert!(e.message().contains("Assertion '(1 == 2)' failed: \"nope\""));
}

#[test]
fn AssertExpression__FailingAssertionThrows() {
    assert!(fails("x = assert(false) 1;"));
}

// -- list comprehensions -------------------------------------------------

#[test]
fn ListComprehension__ForClauseExpandsRange() {
    let r = run_script("x = [for (i = [0:4]) i];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 5);
    assert_double_eq!(as_num(&items[4]), 4.0);
}

// Same "later dimension depends on earlier one" fix as ForLoop's own
// but for the list-comprehension sibling (compileListElement's ListCompFor
// case) -- this exact shape (`p` bound by the first clause, referenced by
// the second clause's own RHS) is a real, common BOSL/BOSL2 idiom (e.g.
// snappy-reprap's wiring.scad `fillet_path`). Verified against real
// OpenSCAD.app: `[for (p=[1:3], pt=p*10) pt]` == `[10,20,30]`.
#[test]
fn ListComprehension__LaterForClauseCanDependOnEarlierBindingCompiled() {
    let r = run_script("x = [for (p = [1:3], pt = p*10) pt];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 10.0);
    assert_double_eq!(as_num(&items[1]), 20.0);
    assert_double_eq!(as_num(&items[2]), 30.0);
}

#[test]
fn ListComprehension__ForIfFiltersElements() {
    let r = run_script("x = [for (i = [0:4]) if (i % 2 == 0) i];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 0.0);
    assert_double_eq!(as_num(&items[1]), 2.0);
    assert_double_eq!(as_num(&items[2]), 4.0);
}

#[test]
fn ListComprehension__ForIfElseMapsBothBranches() {
    let r = run_script("x = [for (i = [0:3]) i % 2 == 0 ? \"even\" : \"odd\"];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].as_str().unwrap(), "even");
    assert_eq!(items[1].as_str().unwrap(), "odd");
}

// The two tests above assert only the resulting LIST, which an eager
// implementation -- one that evaluated an `if` body whose condition failed,
// or both sides of an `if`/`else` -- would still get right. So they cannot
// fail if compileListElement's ListCompIf/ListCompIfElse cases lose their
// laziness, the way
// `&&`/`||` demonstrably once did (see expr_eval.cpp's LogicalAndOp comment).
// These four watch for a marker echo() from the branch that must never run.

// Every echo() the script emits, newline-joined -- the surrounding tests'
// own `captured = msg` lambdas keep only the last one, which is no use when
// the point of the test is exactly how MANY echoes happened.
fn echoes_from(code: &str) -> String {
    run_capturing_echo(code)
}

#[test]
fn ListComprehension__ForIfSkipsBodyWhenConditionFailsCompiled() {
    assert_eq!(echoes_from("function mark(i) = echo(str(\"BODY\", i)) i;\nfunction mk() = [for (i = [0:2]) if (i == 1) mark(i)];\nx = mk();"), "ECHO: \"BODY1\"");
}

#[test]
fn ListComprehension__ForIfElseEvaluatesOnlyTheChosenBranchCompiled() {
    assert_eq!(echoes_from("function yes() = echo(\"TRUE-BRANCH\") 1;\nfunction no() = echo(\"FALSE-BRANCH\") 2;\nfunction mk() = [for (i = [0:1]) if (i == 0) yes() else no()];\nx = mk();"), "ECHO: \"TRUE-BRANCH\"\nECHO: \"FALSE-BRANCH\"");
}

#[test]
fn ListComprehension__EachFlattensNestedLists() {
    let r = run_script("x = [each [1,2], each [3,4]];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 4);
    assert_double_eq!(as_num(&items[3]), 4.0);
}

#[test]
fn ListComprehension__LetClauseBindsIntoBody() {
    // Note: `for (...) let (...) sq` parses `let (...) sq` as a plain
    // expression-level LetOp (not a ListCompLet clause) -- ListCompLet is a genuinely
    // different AST node that only arises when `let(...)` is immediately
    // followed by ANOTHER comprehension clause (see
    // ListCompLetPrecedingForBindsIntoLaterClause below for that shape).
    let r = run_script("x = [for (i = [0:2]) let (sq = i*i) sq];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[2]), 4.0);
}

#[test]
fn ListComprehension__ListCompLetPrecedingForBindsIntoLaterClause() {
    // The real ListCompLet AST node shape: `let(...)` directly followed by
    // another clause (here `for`), both inside the same `[...]` -- confirmed
    // via the parser's own JSON AST dump that only THIS shape produces
    // NodeKind::ListCompLet (LetClauseBindsIntoBody above's `for (...) let
    // (...) body` shape produces a plain LetOp instead).
    let r = run_script("x = [let (a = 1) for (i = [0:2]) i + a];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[2]), 3.0);
}

#[test]
fn ListComprehension__CStyleForAccumulates() {
    let r = run_script("x = [for (a = 0, i = 0; i < 5; a = a + i, i = i + 1) a];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 5);
    assert_double_eq!(as_num(&items[0]), 0.0);
    assert_double_eq!(as_num(&items[4]), 6.0); // 0,0,1,3,6
}

#[test]
fn ListComprehension__IfElseClauseSyntax() {
    // The real `if (cond) a else b` clause shape (a distinct ListCompIfElse
    // AST node) -- ForIfElseMapsBothBranches above exercises the same
    // per-element branching via a plain ternary expression instead, which
    // is a different NodeKind and never reaches ListCompIfElse's own
    // compileListElement case.
    let r = run_script("x = [for (i = [0:3]) if (i % 2 == 0) \"even\" else \"odd\"];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].as_str().unwrap(), "even");
    assert_eq!(items[1].as_str().unwrap(), "odd");
}

#[test]
fn ListComprehension__EachWrappingAForClauseFlattensIt() {
    // isListCompClauseKind's own dispatch: `each` directly wrapping a
    // for/if/let CLAUSE (not a plain list literal, which
    // EachFlattensNestedLists above already covers) takes a different path
    // in compileListElement's own ListCompEach case.
    let r = run_script("x = [each for (i = [0:2]) i];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[2]), 2.0);
}

#[test]
fn ListComprehension__EachWrappingAnIfOnlyClauseFlattensIt() {
    let r = run_script("x = [each if (true) 5];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 1);
    assert_double_eq!(as_num(&items[0]), 5.0);
}

#[test]
fn ListComprehension__EachWrappingAnIfElseClauseFlattensIt() {
    let r = run_script("x = [each if (false) 5 else 6];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 1);
    assert_double_eq!(as_num(&items[0]), 6.0);
}

#[test]
fn ListComprehension__EachOnScalarAppendsSingleValue() {
    let r = run_script("x = [each 5, each 6];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 5.0);
    assert_double_eq!(as_num(&items[1]), 6.0);
}

#[test]
fn ListComprehension__EachOnUndefDropsIt() {
    let r = run_script("x = [1, each undef, 2];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[1]), 2.0);
}

#[test]
fn ListComprehension__ForClauseWithNestedListLiteralBody() {
    // The body of a `for` clause can itself be a plain vector literal
    // (also NodeKind::ListComprehension) rather than a scalar expression or
    // another comprehension clause -- a separate code path from the
    // ordinary scalar body every other `for` test here takes.
    let r = run_script("x = [for (i = [0:1]) [i, i * 2]];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    let first = as_list(&items[0]);
    assert_double_eq!(as_num(&first[0]), 0.0);
    assert_double_eq!(as_num(&first[1]), 0.0);
    let second = as_list(&items[1]);
    assert_double_eq!(as_num(&second[0]), 1.0);
    assert_double_eq!(as_num(&second[1]), 2.0);
}

#[test]
fn ListComprehension__CStyleForWithNestedListLiteralBody() {
    let r = run_script("x = [for (a = 0; a < 2; a = a + 1) [a, a]];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    let second = as_list(&items[1]);
    assert_double_eq!(as_num(&second[0]), 1.0);
    assert_double_eq!(as_num(&second[1]), 1.0);
}

#[test]
fn ListComprehension__CStyleForExceedingMaxIterationsThrows() {
    // A condition that never becomes false hits the C-style for's
    // 1,000,000-iteration safety guard.
    assert!(fails("x = [for (a = 0; true; a = a + 1) a];"));
}

#[test]
fn ListComprehension__ForClauseWithEachScalarBody() {
    // The opposite nesting from EachWrappingAForClauseFlattensIt above:
    // `for` is the OUTER clause here, and each iteration's own BODY is
    // `each i` (a scalar) -- appendEach's scalar-append branch, reached
    // from a ListCompFor body this time.
    let r = run_script("x = [for (i = [1:3]) each i];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[2]), 3.0);
}

#[test]
fn ListComprehension__ForUndefIterableProducesEmptyList() {
    let r = run_script("x = [for (i = undef) i];");
    assert!(var_value(&r, "x").as_list().unwrap().is_empty());
}

#[test]
fn ListComprehension__ForOverUndefBodyKeepsUndefAsAnElement() {
    // Unlike a for-BODY that IS undef being an iterable (dropped, above),
    // a for clause whose per-iteration BODY EXPRESSION evaluates to undef
    // must keep that undef as a real list element, not drop it -- distinct
    // from `each`'s own drop-undef rule (EachOnUndefDropsIt).
    let r = run_script("x = [for (i = [1,2]) undef];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    assert!(items[0].is_undef());
    assert!(items[1].is_undef());
}

#[test]
fn ListComprehension__ZeroStepRangeIterationYieldsNothing() {
    let r = run_script("x = [for (i = [1:0:5]) i];");
    assert!(var_value(&r, "x").as_list().unwrap().is_empty());
}

// Checked against OpenSCAD: a zero step makes an empty range, equal to any
// other, only when it starts past its end.
#[test]
fn ExprEvalComparison__ZeroStepRangeIsEmptyOnlyWhenItStartsPastItsEnd() {
    let code = "echo([0:0:5] == [5:1:0], [0:0:0] == [5:1:0], [5:0:0] == [5:1:0], [0:0:5] == [0:0:5],
                     [0:0:5] == [1:0:6], [0:0:1/0] == [0:0:1/0], [0:0:0] == [0:0:0]);";
    assert_eq!(run_script(code).last_message(), "ECHO: false, false, true, true, false, true, true");
}

#[test]
fn Echo__FormatsZeroStepRangeValue() {
    let captured = run_script("echo([1:0:5]);").last_message();
    assert_eq!(captured, "ECHO: [1 : 0 : 5]");
}

#[test]
fn ExprEvalFunctionCall__CallingANonFunctionVariableWarnsAndIsUndef() {
    let r = run_script("x = [1,2,3];\ny = x();");
    let warnings = r.messages();
    assert!(var_value(&r, "y").is_undef());
    assert!(!(warnings.is_empty()));
    assert!(warnings.last().unwrap().contains("Ignoring unknown function 'x'"));
}

// Checked against OpenSCAD: a callee that is not a name is described by its type.
#[test]
fn ExprEvalFunctionCall__CallingAComputedNonFunctionNamesItsType() {
    let code = "echo((5)(4), (undef)(4), (\"a\")(4), (true)(4), ([1])(4), ([0:1])(4), (object(a=1))(4));
                function f(q) = q ? 3 : [1, 2][0](1);
                echo(f(false), (5)(1)(2));";
    let out: Vec<String> =
        run_script(code).messages().iter().map(|m| m.split(" in file ").next().unwrap().into()).collect();
    assert_eq!(out, [
        "WARNING: Can't call function on number",
        "WARNING: Can't call function on undefined",
        "WARNING: Can't call function on string",
        "WARNING: Can't call function on bool",
        "WARNING: Can't call function on vector",
        "WARNING: Can't call function on range",
        "WARNING: Can't call function on object",
        "ECHO: undef, undef, undef, undef, undef, undef, undef",
        "WARNING: Can't call function on number",
        "WARNING: Can't call function on number",
        "WARNING: Can't call function on undefined",
        "ECHO: undef, undef",
    ]);
}

#[test]
fn EchoStatement__RendersItsChildren() {
    // `echo("x") cube();` -- echo used as a statement PREFIX. The reference
    // echoes and then renders the child; we echoed and dropped it, on the
    // stated assumption that the grammar never produced children here. It
    // does. BOSL2's debug_region() draws its whole region through
    // `for(...) echo(...) linear_extrude(...) region(...)` and came out as
    // labels with nothing under them.
    let cases = [
        "echo(\"hi\") cube(10);",
        "echo(\"hi\") { cube(10); }",
        "echo(\"a\") echo(\"b\") cube(10);",
        "for (i = [0:1]) echo(\"hi\") translate([i*20,0,0]) cube(10);",
        "union() { echo(\"hi\") cube(10); }",
    ];
    for src in cases {
        let e = eval_src(src);
        let any_volume = e.bodies.iter().any(|b| b.body.as_ref().is_some_and(|b| !b.is_empty()));
        assert!(any_volume);
    }
}

#[test]
fn EchoStatement__StillEchoesAndKeepsArgumentsSeparateFromChildren() {
    let e = eval_src("echo(\"fired\") cube(2);");
    let captured = e.last_message();
    assert_eq!(captured, "ECHO: \"fired\"");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn Intersection__EchoInADisabledStatementStillFires() {
    // echo() runs during resolve, so its side effect happens whatever the
    // geometry does. The result is the cube(2): neither the disabled
    // statement nor the echo statement is an operand.
    let e = eval_src("intersection() { *cube(10); echo(\"fired\"); cube(2); }");
    let captured = e.last_message();
    assert_eq!(captured, "ECHO: \"fired\"");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-6);
}

#[test]
fn ListComprehension__IfClauseWithNestedListLiteralBody() {
    // A plain vector literal as an `if` clause's body (see also
    // ForClauseWithNestedListLiteralBody, the `for` clause's).
    let r = run_script("x = [for (i = [0:2]) if (i > 0) [i, i]];");
    let items = as_list(var_value(&r, "x"));
    assert_eq!(items.len(), 2);
    let first = as_list(&items[0]);
    assert_double_eq!(as_num(&first[0]), 1.0);
    let second = as_list(&items[1]);
    assert_double_eq!(as_num(&second[0]), 2.0);
}

// -- Indexing / member access: remaining fallback branches -----------------

#[test]
fn ExprIndexingFallbacks__NonNumericIndexOnListOrStringIsUndef() {
    let r = run_script("a = [1,2,3][\"bad\"];\nb = \"abc\"[\"bad\"];");
    assert!(var_value(&r, "a").is_undef());
    assert!(var_value(&r, "b").is_undef());
}

#[test]
fn ExprIndexingFallbacks__IndexingANonIndexableTypeIsUndef() {
    let r = run_script("a = (5)[0];");
    assert!(var_value(&r, "a").is_undef());
}

#[test]
fn ExprIndexingFallbacks__UnrecognizedSwizzleLetterIsUndef() {
    let r = run_script("a = [1,2,3].q;");
    assert!(var_value(&r, "a").is_undef());
}

#[test]
fn ExprIndexingFallbacks__SwizzleLetterOutOfRangeForShortListIsUndef() {
    let r = run_script("a = [1,2].z;"); // .z is index 2, list has only 2 elements
    assert!(var_value(&r, "a").is_undef());
}

#[test]
fn ExprIndexingFallbacks__MemberAccessOnANonMemberTypeIsUndef() {
    let r = run_script("a = (5).x;");
    assert!(var_value(&r, "a").is_undef());
}

// -- user functions: recursion, defaults, closures -----------------------

#[test]
fn UserFunction__RecursiveFactorial() {
    let r = run_script("function fact(n) = n <= 1 ? 1 : n * fact(n - 1);\nx = fact(5);");
    assert_double_eq!(as_num(var_value(&r, "x")), 120.0);
}

#[test]
fn UserFunction__DefaultParameterEvaluatedLexicallyNotAgainstCaller() {
    // Verified directly against real OpenSCAD (doc: docs/evaluator.md,
    // "Assignment execution order"): a default expression resolves against
    // the function's own declaration scope, ignoring a caller's let()
    // shadow of the same name -- `k` in `y=k`'s default is the global 100,
    // not the caller's let-bound 1.
    let r = run_script("function f(x, y=k) = x + y;\nk = 100;\nfunction g() = let(k=1) f(1);\nresult = g();");
    assert_double_eq!(as_num(var_value(&r, "result")), 101.0);
}

#[test]
fn UserFunction__DollarVarLetOverridePropagatesIntoCalledFunction() {
    // The doc's own shipped-bug regression (evaluator.md line ~239):
    // let($fn=99) must remain visible to a function CALLED from inside the
    // let, not just the let's own body -- $-vars are dynamically scoped
    // down the call chain, not lexically scoped to the let block itself.
    let r = run_script("function f() = $fn;\n$fn = 10;\nfunction g() = let($fn=99) f();\ny = g();\nz = f();"); // no leak-back: a bare f() after g() still sees the outer $fn=10
    assert_double_eq!(as_num(var_value(&r, "y")), 99.0);
    assert_double_eq!(as_num(var_value(&r, "z")), 10.0);
}

#[test]
fn LetStatementForm__DollarVarOverridePropagatesIntoCalledModuleAndFunction() {
    // Same shipped-bug regression as DollarVarLetOverridePropagatesInto-
    // CalledFunction above, but for the STATEMENT form of let (`let (...)
    // { ... }`) rather than the expression form -- a genuinely different
    // code path (Op::OpenLetScope vs. the expression let).
    let captured: String = run_script("function f() = $fn;\nmodule m() { echo($fn); }\nlet ($fn=99) { m(); echo(f()); }").messages().iter().map(|m| m.clone() + ";").collect();
    assert_eq!(captured, "ECHO: 99;ECHO: 99;");
}

#[test]
fn UserFunction__DollarVarLetAsAssignmentRhsDoesNotLeak() {
    // The let-expression-as-assignment-RHS shape specifically (distinct
    // from DollarVarLetOverridePropagatesIntoCalledFunction's inline-call
    // shape): the override must still be scoped to evaluating that one
    // RHS, not leak into subsequent statements.
    let r = run_script("function f() = $fn;\n$fn = 10;\nv1 = let($fn=55) f();\nv2 = f();");
    assert_double_eq!(as_num(var_value(&r, "v1")), 55.0);
    assert_double_eq!(as_num(var_value(&r, "v2")), 10.0);
}

#[test]
fn UserFunction__RecursiveSumOverAVectorWithoutLen() {
    // len() isn't ported until Phase 5, so this recurses on a fixed
    // 3-element vector with an explicit base case instead of the more
    // natural `i >= len(v)` -- still exercises real recursion + indexing
    // together, which is the point.
    let r = run_script("function sum3(v, i=0) = i > 2 ? 0 : v[i] + sum3(v, i + 1);\nx = sum3([10, 20, 30]);");
    assert_double_eq!(as_num(var_value(&r, "x")), 60.0);
}

#[test]
fn UserFunction__VectorIndexingWorks() {
    let r = run_script("v = [10, 20, 30];\nx = v[1] + v[2];");
    assert_double_eq!(as_num(var_value(&r, "x")), 50.0);
}

#[test]
fn UserFunction__SwizzleMemberAccess() {
    let r = run_script("v = [1, 2, 3];\nx = v.x;\ny = v.z;");
    assert_double_eq!(as_num(var_value(&r, "x")), 1.0);
    assert_double_eq!(as_num(var_value(&r, "y")), 3.0);
}

#[test]
fn UserFunction__UnboundParameterWithNoDefaultIsUndef() {
    // bindArgs/applyDefaults' own "no default value at all" branch --
    // DefaultParameterApplied/NamedAndPositionalArgumentsBind-shaped tests
    // elsewhere always either supply every argument or give every
    // unsupplied one a default; this leaves `b` genuinely unbound.
    let r = run_script("function f(a, b) = is_undef(b);\nx = f(1);");
    assert!(var_value(&r, "x").as_bool().unwrap());
}

#[test]
fn UserFunction__DollarPrefixedParameterBindsIntoDynNotLet() {
    // Regression test: applyDefaults used to check ONLY childCtx.let_ for
    // "already bound", regardless of a param's $-prefix -- so a $-prefixed
    // param bound into ctx.dyn (by the loop just above applyDefaults'
    // call) still looked "unbound" to it, and its own no-default branch
    // clobbered the real value with a fresh undef written into ctx.let_.
    // Since evalIdentifier checks let_ before dyn, that stray undef then
    // shadowed the correct dyn value for any bare `$fn` reference in the
    // body -- even though geometry builtins reading ctx.dyn directly
    // (sphere's own $fn lookup) never noticed, since they never go through
    // evalIdentifier at all. Fixed by making applyDefaults check dyn (not
    // let_) for $-prefixed parameter names.
    let r = run_script("function f($fn) = $fn;\nx = f($fn=16);");
    assert_double_eq!(as_num(var_value(&r, "x")), 16.0);
}

#[test]
fn UserFunction__DollarPrefixedParameterDefaultValueAppliesToDyn() {
    // Same bug, the OTHER trigger: a $-prefixed parameter's OWN declared
    // default (not overridden by the caller at all) used to be evaluated
    // and written into let_ instead of dyn, so it never reached
    // evalIdentifier's dyn fallback either.
    let r = run_script("function f($fn=16) = $fn;\nx = f();");
    assert_double_eq!(as_num(var_value(&r, "x")), 16.0);
}

#[test]
fn UserFunction__ExceptionInsideBodyPropagatesThroughCallStackCleanup() {
    // A user function call's catch(...)/rethrow cleanup path (pops
    // callStack_/profiling before rethrowing) -- every other assert-failure
    // test in this suite fails at the TOP level, never from inside a user
    // function's own body, so this path was otherwise dead in the suite.
    assert!(fails("function f() = assert(false, \"boom\") 1;\nx = f();"));
}

#[test]
fn FunctionLiteral__CanBeStoredAndCalledAsAValue() {
    let r = run_script("g = function(x) x * 2;\nresult = g(21);");
    assert_double_eq!(as_num(var_value(&r, "result")), 42.0);
}

#[test]
fn FunctionLiteral__DollarPrefixedParameterBindsIntoDynNotLet() {
    // Same applyDefaults bug as UserFunction's own regression test above --
    // a function literal shares the identical bindArgs+applyDefaults shape.
    let r = run_script("g = function($fn) $fn;\nx = g($fn=16);");
    assert_double_eq!(as_num(var_value(&r, "x")), 16.0);
}

#[test]
fn FunctionLiteral__ExceptionInsideBodyStillPopsCallStack() {
    assert!(fails("g = function() assert(false, \"boom\") 1;\nx = g();"));
}

// -- user modules: nested closures, children(), recursion ------------------

#[test]
fn UserModule__NestedModuleSeesReassignedParameterViaClosure() {
    // BOSL2's cuboid()-shaped pattern: a module reassigns its own
    // parameter, then a module declared *inside its body* references that
    // name -- must see the reassignment (closure over the enclosing call's
    // locals), not recurse back into the parameter's own declaration via
    // plain scope lookup. Exercises callCtxFor's span-containment
    // closure detection directly.
    let e = eval_src("module outer(edges) {  edges = edges * 2;  module inner() { cube(edges); }  inner();}outer(3);");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 6.0, 1e-9); // edges = 3*2 = 6, not the original 3
}

#[test]
fn UserModule__ChildrenForwardsCallSiteGeometry() {
    let e = eval_src("module wrapper() { color(\"red\") children(); }\nwrapper() cube(2);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].color.is_some());
    assert_float_eq!(e.bodies[0].color.unwrap()[0], 1.0); // red
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
}

#[test]
fn UserModule__ChildrenWithNoChildrenPassedProducesNoGeometry() {
    let e = eval_src("module m() { children(); }\nm();");
    assert!(e.bodies.is_empty());
}

#[test]
fn UserModule__ColorWrappingChildrenInsideModuleForwardsGeometry() {
    // Regression shape: color()'s own child_ctx(color=rgba) call used to
    // reset childrenNodes/childrenCallerCtx to their defaults instead of
    // inheriting them, silently swallowing children()'s own forwarded
    // geometry the moment a module wrapped children() in color(c).
    let e = eval_src("module m(c) { color(c) children(); }\nm(\"blue\") cube(5);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].color.is_some());
    assert_float_eq!(e.bodies[0].color.unwrap()[2], 1.0); // blue
    assert_near!(e.bodies[0].solid().volume(), 125.0, 1e-6);
}

#[test]
fn UserModule__DollarVarNamedArgOverrideWrappingChildrenForwardsGeometry() {
    // Same root cause as ColorWrappingChildrenInsideModuleForwardsGeometry
    // above, via transform()'s own $fn-named-arg dyn-override branch
    // instead of color()'s -- translate(..., $fn=8) still must forward
    // children() geometry, not swallow it.
    let e = eval_src("module m() { translate([0,0,0], $fn=8) children(); }\nm() cube(5);");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 125.0, 1e-6);
}

#[test]
fn UserModule__ChildrenWithIndexSelectsOneStatement() {
    let e = eval_src("module first_only() { children(0); }\nfirst_only() { cube(1); translate([5,0,0]) cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 1.0, 1e-9); // the first cube, not the translated second one
}

#[test]
fn UserModule__DollarChildrenCountsStatementsNotBodies() {
    // 2 child *statements* regardless of the 2nd producing 0 bodies (a
    // false if() forwards no geometry but still counts as one child).
    let captured = run_script("module counter() { echo($children); }\ncounter() { cube(1); if (false) cube(1); }").last_message();
    assert_eq!(captured, "ECHO: 2");
}

#[test]
fn UserModule__GuardedIndexedChildrenForwardingThroughWrapperPreservesRealChildrenCount() {
    // Regression: prepareChildrenForward's dyn-copy loop (meant only to
    // forward $fn/$fa/$fs/$t-style overrides) used to also overwrite
    // $children/$parent_modules with the WRAPPER module's ("left" here) own
    // single-statement bookkeeping instead of preserving the real target's
    // ("outer()"'s actual call site) count already inherited via
    // callerCtx. A bare children() forwarding chain through ANY
    // intermediate wrapper silently corrupted $children, so a guard like
    // `if ($children > N) children(N)` (a standard BOSL/BOSL2 idiom, e.g.
    // GDMUtils.scad's left()/right()/up()) evaluated false and dropped
    // geometry with no warning at all. Found via a real user project.
    let e = eval_src("module left(x=0) { translate([-x,0,0]) children(); }\nmodule outer() {\n    left(10) { if ($children > 0) children(0); }\n    left(20) { if ($children > 1) children(1); }\n}\nouter() { cube(101); cube(102); }");
    assert_eq!(e.bodies.len(), 2);
    let bbox0 = e.bodies[0].solid().bounding_box();
    let bbox1 = e.bodies[1].solid().bounding_box();
    assert_near!(bbox0.max.x - bbox0.min.x, 101.0, 1e-9);
    assert_near!(bbox1.max.x - bbox1.min.x, 102.0, 1e-9);
}

#[test]
fn UserModule__RecursiveModuleCall() {
    let e = eval_src("module stack(n) {  if (n > 0) {    cube(1);    translate([0,0,1]) stack(n - 1);  }}stack(3);");
    assert_eq!(e.bodies.len(), 3);
}

// #554: a module recursing without end used to run to kMaxVmCallStackDepth
// (a million frames, 3.3 GB); OpenSCAD stops it near 14,000.
#[test]
fn UserModule__EndlessModuleRecursionStopsAtTheModuleDepthLimit() {
    let e = try_eval_src("module m() { m(); }\nm();", EvalOptions::default()).1.unwrap_err();
    assert!(e.message().contains("Recursion detected calling module 'm'"));
}

#[test]
fn UserModule__ModuleRecursionJustUnderTheLimitSucceeds() {
    let e = eval_src(&("module recur(n) { if (n>0) recur(n-1); else cube(1); }\nrecur(".to_owned() + &(openscad_rs_evaluator::user_calls::MAX_MODULE_CALL_DEPTH - 2).to_string() + ");"));
    assert_eq!(e.bodies.len(), 1);
}

// -- Evaluator::setCancelFlag (#554) ---------------------------------------

fn cancelled_message(src: &str, flag: Arc<AtomicBool>) -> String {
    let mut e = prepare(src, EvalOptions::default());
    e.ev.set_cancel_flag(Some(flag));
    let r = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true);
    r.err().map(|e| e.message().to_string()).unwrap_or_default()
}

#[test]
fn Cancel__StopsTheGeneratePass() {
    let ast = parse_src("cube(1);\nsphere(1);");
    let scope = build_scopes(&ast);
    let mut ev = Evaluator::default();
    let flag = new_flag();
    ev.set_cancel_flag(Some(flag.clone()));
    let ctx = EvalContext::make_root(&scope);
    let tree = ev.resolve_tree(&ast, &ctx).unwrap();
    flag.store(true, Ordering::Relaxed);
    assert!(ev.generate_tree(&tree).is_err());
}

#[test]
fn Cancel__AnotherThreadStopsARunningExpression() {
    // ~minutes of silent work uncancelled; must stop within moments of the request.
    let flag = new_flag();
    let canceller = std::thread::spawn({
        let flag = flag.clone();
        move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            flag.store(true, Ordering::Relaxed);
        }
    });
    let t0 = std::time::Instant::now();
    let msg = cancelled_message("function f(n) = n <= 0 ? 0 : 1 + f(n - 1);\nx = [for (i = [0:99999], j = [0:9999]) f(20)];", flag);
    let elapsed = t0.elapsed();
    canceller.join().unwrap();
    assert_eq!(msg, "Render cancelled");
    assert!(elapsed < std::time::Duration::from_secs(2));
}

#[test]
fn UserModule__DefaultParameterApplied() {
    let e = eval_src("module box(size=5) { cube(size); }\nbox();");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 5.0, 1e-9);
}

#[test]
fn UserModule__NamedAndPositionalArgumentsBind() {
    let e = eval_src("module box(w, h, d) { cube([w,h,d]); }\nbox(1, d=3, h=2);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 1.0, 1e-9);
    assert_near!(bbox.max.y, 2.0, 1e-9);
    assert_near!(bbox.max.z, 3.0, 1e-9);
}

#[test]
fn UserModule__DollarPrefixedParameterBindsIntoDynNotLet() {
    // A user module's "$-prefixed bound arg goes to ctx.dyn" branch --
    // distinct from a caller-side let($fn=...) override (already tested
    // elsewhere): here the MODULE's own parameter declaration is itself
    // $-prefixed. If the binding landed in ctx.let_ instead, sphere()'s own
    // $fn lookup (which only ever reads ctx.dyn) wouldn't see it, and the
    // triangle count would match the default $fn instead of 6.
    let with_module = eval_src("module s($fn) { sphere(r=2); }\ns($fn=6);");
    let direct = eval_src("sphere(r=2, $fn=6);");
    assert_eq!(with_module.bodies.len(), 1);
    assert_eq!(direct.bodies.len(), 1);
    assert_eq!(with_module.bodies[0].solid().get_mesh_gl(-1).num_tri(), direct.bodies[0].solid().get_mesh_gl(-1).num_tri());
}

#[test]
fn UserModule__DollarPrefixedParameterBoundValueVisibleAsPlainIdentifier() {
    // Same applyDefaults regression as UserFunction's own test, but for a
    // module body that references the $-prefixed parameter by name (via
    // echo) rather than only through a builtin that reads ctx.dyn
    // directly -- exercises evalIdentifier's own let_-before-dyn lookup
    // order for a module call specifically.
    let captured = run_script("module m($fn) { echo($fn); }\nm($fn=16);").last_message();
    assert_eq!(captured, "ECHO: 16");
}

#[test]
fn UserModule__DollarPrefixedParameterDefaultValueVisibleAsPlainIdentifier() {
    let captured = run_script("module m($fn=16) { echo($fn); }\nm();").last_message();
    assert_eq!(captured, "ECHO: 16");
}

#[test]
fn UserModule__ExceptionInsideBodyPropagatesThroughCallStackCleanup() {
    assert!(fails("module m() { assert(false, \"boom\"); }\nm();"));
}

// -- Error call-chain message content (TRACE lines, not just "it throws") --

#[test]
fn ModuleErrorCallChain__SingleModuleFrameNamedInTrace() {
    let e = try_eval_src("module bad() { assert(false, \"boom\"); }\nbad();", EvalOptions::default()).1.unwrap_err();
    assert!(e.message().contains("called by 'bad'"));
}

#[test]
fn ModuleErrorCallChain__NestedModulesBothNamedInTrace() {
    let e = try_eval_src("module inner() { assert(false, \"boom\"); }\nmodule outer() { inner(); }\nouter();", EvalOptions::default()).1.unwrap_err();
    let what = e.message().to_string();
    assert!(what.contains("called by 'inner'"));
    assert!(what.contains("called by 'outer'"));
}

#[test]
fn ModuleErrorCallChain__FunctionCalledFromModuleBothNamedInTrace() {
    let e = try_eval_src("function bad() = assert(false, \"boom\") 1;\nmodule m() { echo(bad()); }\nm();", EvalOptions::default()).1.unwrap_err();
    let what = e.message().to_string();
    assert!(what.contains("called by 'bad'"));
    assert!(what.contains("called by 'm'"));
}

#[test]
fn FunctionBuiltins__ParentModuleReturnsInnermostEnclosingModuleName() {
    let captured = run_script("module m() { echo(parent_module(0)); }\nm();").last_message();
    assert_eq!(captured, "ECHO: \"m\"");
}

#[test]
fn FunctionBuiltins__ParentModuleOutOfRangeIndexIsUndef() {
    let captured = run_script("module m() { echo(parent_module(5)); }\nm();").last_message();
    assert_eq!(captured, "ECHO: undef");
}

#[test]
fn FunctionBuiltins__ParentModuleAtTopLevelIsUndef() {
    // No enclosing module call at all (an empty call stack) -- distinct
    // from the out-of-range-index case above, which still has one frame.
    let captured = run_script("echo(parent_module(0));").last_message();
    assert_eq!(captured, "ECHO: undef");
}

// -- intersection_for -----------------------------------------------------

// Same "later dimension depends on earlier one" fix as ForLoop's own, for
// intersection_for's own cartesian loop (compileIntersectionForLoop). Verified against real OpenSCAD.app:
// `intersection_for(i=[0:1], j=[0:i]) { echo(i,j); cube(1); }` fires the
// body (and its echo) exactly 3 times, for (0,0),(1,0),(1,1) -- a flat
// 2x2 product (4 firings) or an "unknown variable \"i\"" warning would both
// be wrong.
#[test]
fn IntersectionFor__LaterDimensionRangeCanDependOnEarlierBindingCompiled() {
    let echoed = run_script("intersection_for (i = [0:1], j = [0:i]) { echo(i, j); cube(1); }").messages();
    assert_eq!(echoed, ["ECHO: 0, 0", "ECHO: 1, 0", "ECHO: 1, 1"]);
}

#[test]
fn IntersectionFor__IntersectsAllIterations() {
    // Each iteration cube(2) is centered at a different offset; the
    // intersection of all 3 should be a smaller sub-region than any one.
    let e = eval_src("intersection_for (i = [0,1,2]) translate([i,0,0]) cube(3);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "intersection_for");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    // cubes span [0,3],[1,4],[2,5] on x -- intersection is [2,3].
    assert_near!(bbox.min.x, 2.0, 1e-6);
    assert_near!(bbox.max.x, 3.0, 1e-6);
}

#[test]
fn IntersectionFor__TwoDeeChildrenExerciseSectionPath() {
    // combineBodies/generateIntersectionFor's 2D CrossSection branch --
    // every other intersection_for test here uses 3D cube() children.
    let e = eval_src("intersection_for (i = [0,1]) translate([i,0]) square(3);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    // squares span x in [0,3] and [1,4]; intersection is [1,3] x [0,3].
    let bounds = e.bodies[0].flat().bounds();
    assert_near!(bounds.min.x, 1.0, 1e-6);
    assert_near!(bounds.max.x, 3.0, 1e-6);
}

#[test]
fn IntersectionFor__EveryStatementOfEveryIterationIsAnOperand() {
    // Upstream instantiates the children straight into the intersection
    // node, so every child statement of every iteration is intersected --
    // they are NOT unioned per iteration first, as this used to do.
    // Checked against OpenSCAD 2026.02.01: two disjoint statements per
    // iteration intersect to nothing.
    let e = eval_src("intersection_for (i = [0,1]) { translate([i,0,0]) cube(3); translate([i,0,0]) cube(3); }");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.min.x, 1.0, 1e-6);
    assert_near!(bbox.max.x, 3.0, 1e-6);
    let disjoint = eval_src(
        "intersection_for (i = [0:1]) { translate([i*0.5,0,0]) cube(1); translate([3,0,0]) cube(1); }");
    for b in &disjoint.bodies {
        assert!(b.body.as_ref().is_none_or(|b| b.is_empty()));
    }
}

// -- render() ---------------------------------------------------------------

#[test]
fn Render__PassesChildrenThroughUnchanged() {
    // render() is a display hint only -- no registered generate function,
    // so its result must be identical to the bare child geometry.
    let e = eval_src("render() cube(2);");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 2.0, 1e-9);
}

// -- breakpoint() -------------------------------------------------------

#[test]
fn ControlBreakpoint__TruthyConditionStillForcesPause() {
    let forced_calls = count_forced("breakpoint(true);");
    assert_eq!(forced_calls, 1);
}

fn count_forced(src: &str) -> i32 {
    count_stops(src, |stop| stop.forced)
}

#[test]
fn ControlBreakpoint__NumericZeroAndOneCoerceLikeBooleans() {
    assert_eq!(count_forced("breakpoint(0);"), 0);
    assert_eq!(count_forced("breakpoint(1);"), 1);
}

#[test]
fn ControlBreakpoint__NamedConditionArgument() {
    assert_eq!(count_forced("breakpoint(condition=true);"), 1);
    assert_eq!(count_forced("breakpoint(condition=false);"), 0);
}

#[test]
fn ControlBreakpoint__VariableCondition() {
    assert_eq!(count_forced("x = 5;\nbreakpoint(x > 3);"), 1);
    assert_eq!(count_forced("x = 5;\nbreakpoint(x < 3);"), 0);
}

#[test]
fn ControlBreakpoint__NoArgumentProducesNoGeometry() {
    let e = eval_src("breakpoint();");
    assert!(e.bodies.is_empty());
}

#[test]
fn ControlBreakpoint__MultipleBreakpointsEachPauseOnce() {
    assert_eq!(count_forced("breakpoint();\ncube(1);\nbreakpoint();"), 2);
}

#[test]
fn ControlBreakpoint__ConditionalInsideForLoopPausesOnlyWhenTrue() {
    assert_eq!(count_forced("for (i = [0:4]) { breakpoint(i >= 3); }"), 2); // i=3,4
}

// -- $-var visibility through children() -----------------------------------

#[test]
fn DollarVarChildren__SetInsideModuleVisibleToCallSiteChildren() {
    let captured = run_script("module m() { $x = 42; children(); }\nm() echo($x);").last_message();
    assert_eq!(captured, "ECHO: 42");
}

#[test]
fn DollarVarChildren__PerIterationForLoopVarVisibleToChildrenProducesDistinctGeometry() {
    // xcopies()-shaped pattern: each iteration's own $idx must be visible
    // to children() called from inside that same iteration, producing 3
    // spheres of 3 different sizes (d=$idx+1).
    let e = eval_src("module xcopies(spacing, n=2) {  for ($idx = [0:1:n-1]) {    translate([($idx - n/2 + 0.5) * spacing, 0, 0]) children();  }}xcopies(10, n=3) sphere(d=$idx+1, $fn=16);");
    assert_eq!(e.bodies.len(), 3);
    let mut widths = vec![];
    for b in &e.bodies {
        let bbox = b.solid().bounding_box();
        widths.push(bbox.max.x - bbox.min.x);
    }
    widths.sort_by(f64::total_cmp);
    assert!(widths[0] < widths[1]);
    assert!(widths[1] < widths[2]);
}

#[test]
fn DollarVarChildren__AssignmentInForBodyVisiblePerIterationToChildren() {
    let echoed = run_script("module m() { for (i = [0:2]) { $val = i * 10; children(); } }\nm() echo($val);").messages();
    assert_eq!(echoed.len(), 3);
    assert_eq!(echoed[0], "ECHO: 0");
    assert_eq!(echoed[1], "ECHO: 10");
    assert_eq!(echoed[2], "ECHO: 20");
}

#[test]
fn DollarVarChildren__InnermostNestedModuleOverrideWins() {
    let captured = run_script("module outer() { $x = 1; children(); }\nmodule inner() { $x = 2; children(); }\nouter() inner() echo($x);").last_message();
    assert_eq!(captured, "ECHO: 2");
}

#[test]
fn DollarVarChildren__TopLevelValueVisibleWithoutModuleOverride() {
    let captured = run_script("module m() { children(); }\n$x = 99;\nm() echo($x);").last_message();
    assert_eq!(captured, "ECHO: 99");
}

#[test]
fn DollarVarChildren__ChildrenInForLoopProducesOneBodyPerIteration() {
    let e = eval_src("module triple() { for (i = [0:2]) { translate([i*10,0,0]) children(); } }\ntriple() cube(1);");
    assert_eq!(e.bodies.len(), 3);
}

#[test]
fn DollarVarChildren__ChildrenInLetBlockPreservesDollarVars() {
    let captured = run_script("module m() { $v = 5; let (x = 1) { children(); } }\nm() echo($v);").last_message();
    assert_eq!(captured, "ECHO: 5");
}

#[test]
fn DollarVarChildren__ChildrenIndexedWithModuleSetDollarVar() {
    let e = eval_src("module m() { $x = 10; children(0); }\nm() { cube($x); cube(1); }");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_near!(bbox.max.x, 10.0, 1e-9);
}

#[test]
fn DollarVarChildren__ChildrenNIndexesStatementNotOutputBodyWhenAnEarlierStatementProducesZeroBodies() {
    // children(N) must count child *statements*, not output geometry
    // bodies -- a disabled (*-prefixed) earlier statement still occupies
    // its own statement slot. children(1) here must select cube(2), NOT
    // cube(3) (which a body-index-based scheme would incorrectly select
    // since *cube(1) contributes 0 bodies).
    let e = eval_src("module m() { children(1); }\nm() { *cube(1); cube(2); cube(3); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9); // cube(2)
}

// -- children(index): number, vector or range -----------------------------
//
// children() takes a number, a VECTOR of numbers, or a RANGE, so
// children([3:1:5]) is children(3); children(4); children(5), and
// children([3:-1:1]) is 3, 2, 1 in that order.
//
// Only a plain number used to be handled. toDoubleLenient collapses a list
// or a range to 0, so every vector/range form silently rendered child 0 --
// wrong geometry, no warning. Every case below was diffed against OpenSCAD
// 2026.02.01.

// Which children ran, in order, as "c3,c2,c1". Each child echoes its own
// index, which survives ordering where a union of overlapping bodies would
// not -- and unlike geometry it also shows duplicates.
fn child_order(picker: &str) -> String {
    let src = format!("module pick() {{ {picker} }}\npick() {{ echo(\"c0\"); echo(\"c1\"); echo(\"c2\"); echo(\"c3\"); echo(\"c4\"); echo(\"c5\"); }}\n");
    let said = run_script(&src).messages();
    said.iter().filter_map(|m| m.strip_prefix("ECHO: \"")?.split('"').next()).collect::<Vec<_>>().join(",")
}

fn child_warnings(picker: &str) -> Vec<String> {
    script_warnings(&format!("module pick() {{ {picker} }}\npick() {{ echo(\"c0\"); echo(\"c1\"); echo(\"c2\"); }}\n"))
}

fn script_warnings(src: &str) -> Vec<String> {
    let mut all = run_script(src).messages();
    all.retain(|m| m.starts_with("WARNING:"));
    all
}

#[test]
fn ChildrenIndex__PlainNumberStillWorks() {
    assert_eq!(child_order("children(2);"), "c2");
    assert_eq!(child_order("children();"), "c0,c1,c2,c3,c4,c5");
}

#[test]
fn ChildrenIndex__AscendingRangeSelectsEachInTurn() {
    assert_eq!(child_order("children([3:1:5]);"), "c3,c4,c5");
    assert_eq!(child_order("children([1:3]);"), "c1,c2,c3");  // implicit step
}

#[test]
fn ChildrenIndex__DescendingRangeRunsBackwards() {
    // The sign of the step decides direction, exactly as in a for-loop.
    assert_eq!(child_order("children([3:-1:1]);"), "c3,c2,c1");
    assert_eq!(child_order("children([5:-1:3]);"), "c5,c4,c3");
    assert_eq!(child_order("children([2:-1:0]);"), "c2,c1,c0");
}

#[test]
fn ChildrenIndex__RangeStepIsHonoured() {
    assert_eq!(child_order("children([5:-2:0]);"), "c5,c3,c1");
    assert_eq!(child_order("children([0:2:5]);"), "c0,c2,c4");
}

#[test]
fn ChildrenIndex__SingleElementRange() {
    assert_eq!(child_order("children([3:-1:3]);"), "c3");
    assert_eq!(child_order("children([3:1:3]);"), "c3");
}

#[test]
fn ChildrenIndex__VectorSelectsInTheGivenOrder() {
    assert_eq!(child_order("children([3,4,5]);"), "c3,c4,c5");
    assert_eq!(child_order("children([5,0,2]);"), "c5,c0,c2");
}

#[test]
fn ChildrenIndex__DuplicatesAreKept() {
    // children([2,2,2]) really does evaluate child 2 three times.
    assert_eq!(child_order("children([2,2,2]);"), "c2,c2,c2");
}

#[test]
fn ChildrenIndex__FractionalIndicesTruncate() {
    assert_eq!(child_order("children([1.7]);"), "c1");
    assert_eq!(child_order("children([0:0.5:2]);"), "c0,c0,c1,c1,c2");
}

#[test]
fn ChildrenIndex__EmptySelectionsProduceNothing() {
    assert_eq!(child_order("children([]);"), "");
    // Wrong direction for the step -- naturally empty, same as a for-loop.
    assert_eq!(child_order("children([1:0]);"), "");
    assert_eq!(child_order("children([3:1:1]);"), "");
}

#[test]
fn ChildrenIndex__AnOutOfRangeIndexIsSkippedNotFatal() {
    // children([0,99]) still draws child 0.
    assert_eq!(child_order("children([0,99]);"), "c0");
    assert_eq!(child_order("children([99,1]);"), "c1");
    assert_eq!(child_order("children([-1,0]);"), "c0");
}

#[test]
fn ChildrenIndex__OutOfRangeWarns() {
    // This used to return silently, for the plain-number form too.
    let w = child_warnings("children(99);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("Children index (99) out of bounds (3 children)"));
}

#[test]
fn ChildrenIndex__NegativeIndexWarns() {
    let w = child_warnings("children(-1);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("out of bounds"));
}

#[test]
fn ChildrenIndex__EachBadIndexInAVectorWarnsSeparately() {
    let w = child_warnings("children([99,98]);");
    assert_eq!(w.len(), 2);
}

#[test]
fn ChildrenIndex__BadParameterTypeWarns() {
    // Quoted verbatim from the reference: a bad element of a vector gets a
    // trailing full stop and prints unquoted; a bad whole argument does not.
    for src in ["children([\"a\"]);", "children([true]);"] {
        let w = child_warnings(src);
        assert!(!(w.is_empty()));
        assert!(w[0].contains("for children, only accept: empty, number, vector, range."));
    }
    for src in ["children(\"a\");", "children(true);", "children(undef);"] {
        let w = child_warnings(src);
        assert!(!(w.is_empty()));
        assert!(w[0].contains("for children, only accept: empty, number, vector, range in"));
    }
    assert!(child_warnings("children([\"a\"]);")[0].contains("type (a)"));
}

#[test]
fn ChildrenIndex__GeometryFollowsTheSelection() {
    // The echo-based checks above prove ordering; this one proves the
    // geometry really is the selected children and not child 0.
    // Written out rather than looped: children are counted as STATEMENTS,
    // and a for-loop is one statement however many bodies it emits.
    let e = eval_src(
        "module pick() { children([3:1:5]); }\npick() {\n  translate([0,0,0]) cube(1);  translate([2,0,0]) cube(1);\n  translate([4,0,0]) cube(1);  translate([6,0,0]) cube(1);\n  translate([8,0,0]) cube(1);  translate([10,0,0]) cube(1);\n}\n");
    let solids: Vec<_> = e.bodies.iter().filter_map(|b| b.body.as_ref()).filter(|b| !b.is_empty()).collect();
    let total: f64 = solids.iter().map(|b| b.volume()).sum();
    let all = solids.iter().map(|b| b.bounding_box()).reduce(|a, b| a.union_box(&b)).unwrap();
    assert_near!(total, 3.0, 1e-9);      // three unit cubes
    assert_near!(all.min.x, 6.0, 1e-9);  // children 3, 4, 5 sit at x = 6, 8, 10
    assert_near!(all.max.x, 11.0, 1e-9);
}

// -- range direction warnings ---------------------------------------------
//
// A range whose step points away from its end is naturally empty. The
// reference warns rather than iterating zero times in silence, since it is
// almost always a typo -- [1:0] where [1:-1:0] was meant. We did not warn
// anywhere. Wired into expandIterable, so every construct that iterates a
// range gets it: for, list comprehensions, intersection_for, children().


fn has_warning(w: impl AsRef<[String]>, needle: &str) -> bool {
    any_contains(w.as_ref(), needle)
}

const K_GREATER: &str = "begin is greater than the end, but step is positive";
const K_SMALLER: &str = "begin is smaller than the end, but step is negative";

#[test]
fn RangeDirection__ImplicitStepPastTheEndWarns() {
    assert!(has_warning(script_warnings("for (i=[1:0]) echo(i);"), K_GREATER));
    assert!(has_warning(script_warnings("for (i=[3:1]) echo(i);"), K_GREATER));
}

#[test]
fn RangeDirection__AnExplicitStepIsTakenAsDeliberate() {
    // Divergence from the reference, which warns for both of these. Writing
    // the step out is a statement of intent; the warning exists for the
    // author who wrote [3:1] meaning [3:-1:1] and got an empty loop.
    for src in ["for (i=[3:1:1]) echo(i);", "for (i=[0:-1:3]) echo(i);"] {
        assert!(script_warnings(src).is_empty());
    }
}

#[test]
fn RangeDirection__TheNegativeStepWordingIsUnreachable() {
    // An implicit step is always exactly 1, so no input can produce the
    // reference's second message. If this ever fires, the gate has been
    // widened back to explicit steps and this port needs that wording back.
    for src in ["for (i=[0:-1:3]) echo(i);", "for (i=[3:1]) echo(i);",
                             "x = [5:0];", "echo(chr([70:65]));"] {
        assert!(!(has_warning(script_warnings(src), K_SMALLER)));
    }
}

#[test]
fn RangeDirection__AWellFormedRangeIsSilent() {
    for src in ["for (i=[1:1:3]) echo(i);", "for (i=[3:-1:1]) echo(i);",
                             "for (i=[3:3]) echo(i);", "for (i=[0:0.5:2]) echo(i);",
                             "for (i=[1:3]) echo(i);"] {
        assert!(script_warnings(src).is_empty());
    }
}

#[test]
fn RangeDirection__AZeroStepIsNotReportedAsADirectionProblem() {
    // Different failure entirely -- the reference calls it "too many
    // elements". It shares rangeElementCount's nullopt with the
    // wrong-direction case only by coincidence.
    let w = script_warnings("for (i=[0:0:3]) echo(i);");
    assert!(!(has_warning(&w, K_GREATER)));
    assert!(!(has_warning(&w, K_SMALLER)));
}

#[test]
fn RangeDirection__WarnsWhereTheRangeIsBuiltNotWhereItIsIterated() {
    // The reference reports this against the range literal, so a range that
    // is assigned and never iterated still warns -- matched here.
    assert!(has_warning(script_warnings("r = [5:0];\ncube(1);"), K_GREATER));
    // And a range built once, iterated twice, warns once.
    let w =
        script_warnings("r = [5:0];\nfor (i=r) echo(i);\nfor (j=r) echo(j);");
    assert_eq!(w.len(), 1);
}

#[test]
fn RangeDirection__EveryRangeBuildingConstructWarns() {
    // Construction is one shared site, but each of these reaches it by its
    // own route -- a literal, the VM's Range op, and the
    // argument-evaluation path into a builtin.
    {
        let w = script_warnings("x = [for (i=[3:1]) i];");
        assert!(has_warning(&w, K_GREATER));
    }
    assert!(has_warning(script_warnings("intersection_for (i=[3:1]) cube(1);"), K_GREATER));
    assert!(has_warning(script_warnings("echo(chr([70:65]));"), K_GREATER));
    assert!(has_warning(script_warnings(
        "module p() { children([1:0]); }\np() { cube(1); cube(2); }"), K_GREATER));
    assert!(has_warning(script_warnings("function f() = [5:0];\nx = f();"), K_GREATER));
}

// `[each acc, ...]` starts from acc itself and appends (ListBuilder). These pin the cases where it must NOT, or
// where the result could go wrong if it did.
#[test]
fn ListComprehension__EachSeedingKeepsEveryShapeOfEachRight() {
    let code =
        concat!(
        "acc = [1, 2];\na = [each acc, 3];\nb = [each acc, 4];\n",
        // a second branch from the same list
        "echo(acc, a, b);\necho([each acc]);\n",
        // nothing after the seed
        "echo([each \"ab\", 1]);\n",
        // a string expands, it does not seed
        "echo([each [0:2], 9]);\n",
        // so does a range
        "echo([each undef, 5]);\n",
        // undef contributes nothing
        "echo([5, each acc]);\n",
        // not first: an ordinary each
        "echo([each acc, each [7, 8], for (i = [0:1]) i]);\necho([for (k = [0:1]) each [k, k]]);\n",
        // comprehension each (AccumMergeEach)
        "function g(i, l) = i >= 5 ? l : g(i + 1, [each l, i]);\necho(g(0, []));\n",
    );
    let expected = [
        "ECHO: [1, 2], [1, 2, 3], [1, 2, 4]",
        "ECHO: [1, 2]",
        "ECHO: [\"a\", \"b\", 1]",
        "ECHO: [0, 1, 2, 9]",
        "ECHO: [5]",
        "ECHO: [5, 1, 2]",
        "ECHO: [1, 2, 7, 8, 0, 1]",
        "ECHO: [0, 0, 1, 1]",
        "ECHO: [0, 1, 2, 3, 4]",
    ];
    let out = run_script(code).messages();
    assert_eq!(out, expected);
}
