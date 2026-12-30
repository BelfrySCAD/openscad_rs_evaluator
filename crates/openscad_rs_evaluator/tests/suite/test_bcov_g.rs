//! The language core: operators, argument binding, calls, children(), imported libraries, rarer paths of the
//! compiler and the machine, and the scope trails. Expected echoes and warnings are OpenSCAD's.

use crate::common::*;
use crate::test_use::Dir;
use openscad_rs_evaluator::call_args::CallArgs;
use openscad_rs_evaluator::compiler::{compile_expr, compile_function, Setup};
use openscad_rs_evaluator::coverage::CoverageFileSummary;
use openscad_rs_evaluator::eval_use::{normal_use_path, resolve_library_scopes, resolve_use_scopes};
use openscad_rs_parser::*;

/// Everything a script prints, without the TRACE lines.
fn log_of(code: &str) -> Vec<String> {
    without_trace(echoes(code))
}
fn without_trace(log: Vec<String>) -> Vec<String> {
    log.iter().map(|m| m.split("\nTRACE").next().unwrap().into()).collect()
}
fn expect_logs(cases: &[(&str, &[&str])]) {
    for (code, expected) in cases {
        assert_eq!(log_of(code), *expected, "{code}");
    }
}
fn volume_of(bodies: &[ColoredBody]) -> f64 {
    bodies.iter().map(|b| b.solid().volume()).sum()
}
fn total_volume(code: &str) -> f64 {
    volume_of(&eval_src(code).bodies)
}
/// The context of a host that built no scopes.
fn ctx_without_scopes() -> EvalContext {
    EvalContext { scope: None, ..EvalContext::make_root(&build_scopes(&[])) }
}
fn evaluate(ev: &mut Evaluator, ast: &[NodeRef], ctx: &EvalContext) -> EvalResult<Vec<ColoredBody>> {
    ev.evaluate(ast, ctx, &Default::default(), true)
}

// -- operators --

#[test]
fn BcovOperators__OrderingComparesStringsBooleansAndVectors() {
    expect_logs(&[
        (
            r#"echo("a" <= "a", true <= true, "b" >= "a", true >= false, "a" >= "b");"#,
            &["ECHO: true, true, true, true, false"],
        ),
        // Vectors compare element by element: the first that differs decides.
        (
            "echo([2] > [1], [1] > [2], [2,1] < [1,5], [1,2] < [1,2], [1] <= [1], [1] < [1,0]);",
            &["ECHO: true, false, false, false, true, true"],
        ),
        ("echo([[2]] < [[1]], [[1]] < [[2]], [[1],0] < [[1],1]);", &["ECHO: false, true, true"]),
    ]);
}

#[test]
fn BcovOperators__ANanInAVectorIsLikeAnEqualElement() {
    // Alone it makes all four false; between two vectors the next element, or the length, decides.
    expect_logs(&[
        (
            "n = 0/0; echo(n < 1, n > 1, n <= 1, n >= 1);",
            &["ECHO: false, false, false, false"],
        ),
        (
            "n = 0/0; echo([n] < [1], [n] > [1], [n] <= [1], [n] >= [1]);",
            &["ECHO: false, false, true, true"],
        ),
        (
            "n = 0/0; echo([n,1] < [1,2], [1,n] > [2], [n] < [1,1], [[n],2] >= [[1],1]);",
            &["ECHO: true, false, true, true"],
        ),
    ]);
}

#[test]
fn BcovOperators__RangesAreOrdered() {
    // An empty one is least; then begin, step and number of values decide.
    expect_logs(&[
        (
            "echo([0:2] < [1:2], [0:2:2] > [0:3], [0:2] < [0:3], [0:2] >= [0:1:2.5]);",
            &["ECHO: true, true, true, true"],
        ),
        (
            "e = [5:-1:6]; echo(e < [-9:0], [0:2] <= e, e < e, e >= [7:-1:9]);",
            &["ECHO: true, false, false, true"],
        ),
        (
            "echo([1:0:1] > [0:9], [1:0:1] < [1:2], [1:0:1] <= [1:0:5], [1:0:1] >= [1:0:5]);",
            &["ECHO: true, true, true, true"],
        ),
        (
            "echo([[0:2]] < [[0:3]], [0:1:2.5] == [0:2], [0:1:3] == [0:2]);",
            &["ECHO: true, true, false"],
        ),
    ]);
}

#[test]
fn BcovOperators__AWarningNamesTheOperandsAsTheyWereCompared() {
    // `>` and `<=` compare the elements of two vectors the other way round.
    expect_logs(&[
        (
            "echo([1] > [\"a\"]);",
            &["WARNING: undefined operation (string < number)\n\tin vector comparison at index 0 in file <string>, line 1", "ECHO: undef"],
        ),
        (
            "echo([1] >= [\"a\"]);",
            &["WARNING: undefined operation (number < string)\n\tin vector comparison at index 0 in file <string>, line 1", "ECHO: undef"],
        ),
        (
            "echo([0,[[1,true]]] <= [0,[[1,undef]]]);",
            &["WARNING: undefined operation (undefined < bool)\n\tin vector comparison at index 1\n\tin vector comparison at index 0\n\tin vector comparison at index 1 in file <string>, line 1", "ECHO: undef"],
        ),
        (
            "echo([[1]] < [1]);",
            &["WARNING: undefined operation (vector < number)\n\tin vector comparison at index 0 in file <string>, line 1", "ECHO: undef"],
        ),
        (
            "echo([1] <= [0:2]);",
            &["WARNING: undefined operation (vector <= range) in file <string>, line 1", "ECHO: undef"],
        ),
        (
            "f = function(x) x; echo(f > f);",
            &["WARNING: operation undefined (function > function) in file <string>, line 1", "ECHO: undef"],
        ),
    ]);
}

#[test]
fn BcovOperators__UndefinedOperandTypesWarnAndGiveUndef() {
    expect_logs(&[
        (
            r#"echo(5 / "a");"#,
            &["WARNING: undefined operation (number / string) in file <string>, line 1", "ECHO: undef"],
        ),
        (
            r#"for (i = [0 : "a"]) echo(i);"#,
            &["WARNING: Unable to convert [0:...:\"a\"] to a range in file <string>, line 1"],
        ),
    ]);
}

// -- binding arguments --

#[test]
fn BcovArgs__SurplusPositionalArgumentsWarnOncePerCall() {
    let w = "WARNING: Too many unnamed arguments supplied in file <string>, line 1";
    expect_logs(&[
        ("module m(a) echo(a); m(1, 2, 3);", &[w, "ECHO: 1"]),
        ("g = function(a) a; echo(g(1, 2, 3));", &[w, "ECHO: 1"]),
        ("function f(a, b) = [a, b]; echo(f(1, 2, 3, 4));", &[w, "ECHO: [1, 2]"]),
    ]);
}

#[test]
fn BcovArgs__ADollarParameterNotPassedIsUndefWithoutAWarning() {
    expect_logs(&[("module m($q) echo($q); m(); m(3);", &["ECHO: undef", "ECHO: 3"])]);
}

#[test]
fn BcovArgs__ExtraArgumentsToAReferenceWarnOnce() {
    expect_logs(&[(
        "function f(a) = a; r = function_ref(\"f\"); echo(r(1, 2, 3));",
        &["WARNING: Too many unnamed arguments supplied in file <string>, line 1", "ECHO: 1"],
    )]);
}

#[test]
fn BcovArgs__ChildrenCountIsNotAConfigurationVariable() {
    // The one $-name a call warns about, though it is still set.
    expect_logs(&[(
        "module m() echo($children); m($children = 5); m($other = 1);",
        &["WARNING: variable \"$children\" not specified as parameter in file <string>, line 1", "ECHO: 5", "ECHO: 0"],
    )]);
}

#[test]
fn BcovArgs__ANamedArgumentAfterPositionalOnesOnABuiltinWithNone() {
    // union() takes no positional argument, but $fn still reaches its children: a "cylinder" of four
    // sides, 2 r^2 h.
    let e = eval_src("union(5, $fn = 4) cylinder(r = 1, h = 1);");
    assert_near!(volume_of(&e.bodies), 2, 1e-9);
    assert_eq!(e.messages(), ["WARNING: Too many unnamed arguments supplied in file <string>, line 1"]);
}

#[test]
fn BcovArgs__AssertArgumentsNamedTwiceWarn() {
    expect_logs(&[
        (
            "assert(true, condition = true);",
            &["WARNING: argument \"condition\" overrides positional argument in file <string>, line 1"],
        ),
        (
            "assert(condition = true, condition = true, \"m\");",
            &["WARNING: argument \"condition\" supplied more than once in file <string>, line 1"],
        ),
        (
            "assert(true, \"x\", message = \"y\");",
            &["WARNING: argument \"message\" overrides positional argument in file <string>, line 1"],
        ),
        ("assert(true, $foo = 3); echo(1);", &["ECHO: 1"]), // $-names never warn
    ]);
}

// -- calls --

#[test]
fn BcovCalls__CallingWhatIsNotAFunctionGivesUndef() {
    let log = log_of("function t(x) = [1][0](x); echo([function(a) a + 1][0](4), t(3), [1][0](4));");
    assert_eq!(log.last().unwrap(), "ECHO: 5, undef, undef");
}

#[test]
fn BcovCalls__ParentModuleCountsModulesNotTheFunctionsBetween() {
    expect_logs(&[(
        "module a() b(); module b() echo(f(), g()); function f() = parent_module(0); function g() = parent_module(1); a();",
        &["ECHO: \"b\", \"a\""],
    )]);
    let log = log_of("module a() echo(parent_module(-1)); a();");
    assert!(any_contains(&log, "WARNING: Negative parent module index (-1) not allowed"));
    assert_eq!(log.last().unwrap(), "ECHO: undef");
}

#[test]
fn BcovCalls__ANestedTailRecursiveFunctionSeesItsModulesVariables() {
    // f is declared inside M, so its tail call keeps M's scope; the surplus arguments warn once per
    // call, not again when they are bound.
    let log = log_of(
        "module M(n) { function f(k) = k <= 0 ? n : f(k - 1, 7, 8); function g(k) = k <= 0 ? n : 1 + g(k - 1); \
         function h() = f(1) + g(2); echo(f(3), g(3), h()); } M(5);",
    );
    // The same by name.
    expect_logs(&[(
        "module M(n) { function f(k) = k <= 0 ? n : f(k = k - 1); echo(f(3)); } M(5);",
        &["ECHO: 5"],
    )]);
    assert_eq!(log.last().unwrap(), "ECHO: 5, 8, 12");
    // f(3) recurses three times, f(1) once.
    assert_eq!(log.iter().filter(|m| m.contains("Too many unnamed")).count(), 4);
}

#[test]
fn BcovCalls__AModuleValueInADollarVariableIsCalledByName() {
    assert_near!(total_volume("$m = module(s) { cube(s); }; $m(2);"), 8, 1e-9);
    expect_logs(&[("$nope(3);", &["WARNING: Ignoring unknown module '$nope' in file <string>, line 1"])]);
}

#[test]
fn BcovCalls__AVariableReadBeforeItsAssignmentInAModuleIsUnknown() {
    let log = log_of("module m() { a = b; b = 1; echo(a, b); } m();");
    assert_eq!(log.len(), 2);
    assert!(log[0].contains("WARNING: Ignoring unknown variable \"b\""));
    assert_eq!(log[1], "ECHO: undef, 1");
}

// -- children() --

#[test]
fn BcovChildren__IndexIsAcceptedByName() {
    expect_logs(&[(
        "module p() { children(index = 1); children([2 : -1 : 0]); } p() { echo(0); echo(1); echo(2); }",
        &["ECHO: 1", "ECHO: 2", "ECHO: 1", "ECHO: 0"],
    )]);
}

#[test]
fn BcovChildren__OutsideAModuleThereAreNone() {
    assert_near!(total_volume("children(); children(0); children(separate = true); cube(1);"), 1, 1e-9);
}

#[test]
fn BcovChildren__SeparateFalseForwardsOneOperand() {
    // One operand: the difference keeps both cubes. Two: the second is cut from the first.
    for (code, volume) in [
        ("module d(s) difference() children(separate = s); d(false)", 8),
        ("module d(s) difference() children(separate = s); d(true)", 4),
        ("module d() difference() children(index = 0); d()", 8),
    ] {
        assert_near!(total_volume(&format!("{code} {{ cube(2); cube([2, 2, 1]); }}")), volume, 1e-9);
    }
}

#[test]
fn BcovChildren__SeparateFalseInAPlainBlockCountsAsOneChild() {
    expect_logs(&[(
        "module n() echo($children); module p(s) { n() { children(separate = s); } } \
         p(false) { cube(1); cube(2); } p(true) { cube(1); cube(2); }",
        &["ECHO: 1", "ECHO: 2"],
    )]);
}

#[test]
fn BcovChildren__TheBlocksVariablesAreSetEachTimeAChildIsDrawn() {
    let code = "module m() { children(0); translate([20, 0, 0]) children(0); } m() { a = 3; b = a + 1; cube(a + b); }";
    assert_near!(total_volume(code), 2 * 343, 1e-9);
}

// -- function_ref() and module_ref() --

#[test]
fn BcovRefs__WrongArgumentsWarnAndGiveUndef() {
    for (f, what) in [("function_ref", "a function's"), ("module_ref", "a module's")] {
        let warning = format!("WARNING: {f}() takes one argument, {what} name as a string in file <string>, line 1");
        for args in ["()", "(\"sin\", 1)", "(3)", "(name = \"sin\")"] {
            let log = log_of(&format!("echo({f}{args});"));
            assert_eq!(log.last().unwrap(), "ECHO: undef", "{f}{args}");
            assert!(any_contains(&log, &warning), "{f}{args}");
        }
    }
}

#[test]
fn BcovRefs__ReferencesToTheReferenceFunctionsWork() {
    let code = "module plate(s) cube([s, s, 1]); \
                fr = function_ref(\"function_ref\"); mr = function_ref(\"module_ref\"); \
                sine = fr(\"sin\"); echo(sine(90)); pl = mr(\"plate\"); pl(3);";
    assert_near!(total_volume(code), 9, 1e-9);
    expect_logs(&[("fr = function_ref(\"function_ref\"); s = fr(\"sin\"); echo(s(90));", &["ECHO: 1"])]);
}

// -- values read by name --

#[test]
fn BcovMembers__ObjectMembersByName() {
    expect_logs(&[
        (
            "o = object(a = object(b = 3), val = [1, 2, 3]); echo(o.a.b, o.a.c, o.val.z, o.val.zz);",
            &["ECHO: 3, undef, 3, undef"],
        ),
        // A key that is there holding undef is no miss, and neither is a miss on an object that is not
        // shaped like a library.
        ("o = object(val = object(k = undef)); echo(o.val.k);", &["ECHO: undef"]),
        ("o = object(val = 3); echo(o.zork);", &["ECHO: undef"]),
        (
            "o = object(val = object(k = 1)); echo(o.zork);",
            &["WARNING: Ignoring unknown variable \"o.zork\" in file <string>, line 1", "ECHO: undef"],
        ),
    ]);
}

#[test]
fn BcovMembers__AMemberNamedChildrenIsNotTheBuiltin() {
    let code = "o = object(children = module(s = 2) { cube(s); }); difference() { o.children(3); o.children(); }";
    assert_near!(total_volume(code), 27 - 8, 1e-9);
}

// -- what the compiler handles specially --

#[test]
fn BcovCompile__LetInAParameterDefault() {
    expect_logs(&[(
        "function f(x = let(q = 2) q * 3, y = [for (i = [0 : 2]) i]) = [x, y]; echo(f(), f(1, 2));",
        &["ECHO: [6, [0, 1, 2]], [1, 2]"],
    )]);
}

#[test]
fn BcovCompile__LetInAListComprehension() {
    let w = "WARNING: Ignoring duplicate variable assignment \"a\" = 5 in file <string>, line 1";
    expect_logs(&[
        ("echo([for (i = [1, 2]) let(a = i, a = 5) a]);", &[w, w, "ECHO: [1, 2]"]),
        ("function q() = $q; echo([for (i = [1, 2]) let($q = i * 2) q()]);", &["ECHO: [2, 4]"]),
        ("echo([for (i = 0; i < 2; i = i + 1) let(k = i * 2) k]);", &["ECHO: [0, 2]"]),
        // The same before an if, which is parsed as a comprehension of its own.
        ("echo([for (i = [1, 2]) let(a = i, a = 5) if (a > 1) a]);", &[w, w, "ECHO: [2]"]),
        ("function q() = $q; echo([for (i = [1, 2]) let($q = i * 2) if (i > 1) q()]);", &["ECHO: [4]"]),
    ]);
}

#[test]
fn BcovCompile__AnEmptyIfBranchDrawsNothing() {
    assert_near!(total_volume("if (false) {} else cube(2); if (true) {} else cube(1);"), 8, 1e-9);
}

#[test]
fn BcovCompile__ClosuresCaptureFromEveryEnclosingLevel() {
    expect_logs(&[
        // k needs a and b, from two different functions further out.
        (
            "g = function(a) let(h = function(b) let(k = function(c) [a, b, c]) k) h; echo(g(1)(2)(3));",
            &["ECHO: [1, 2, 3]"],
        ),
        // Module variables, read by a nested literal's body and by its default.
        (
            "module m(p) { v = 10; h = function(x, d = p + v) let(i = function(y) x + y + d + v) i(1); echo(h(100)); \
             f = function(q = v) q; echo(f()); } m(1000);",
            &["ECHO: 1121", "ECHO: 10"],
        ),
        ("module m(p) { v = 10; f = function(a = 1) function(q = v) q + a; echo(f()()); } m(1);", &["ECHO: 11"]),
        ("module m() { v = 10; f = function(a) let(z = v) function(b) a + b + z; echo(f(1)(2)); } m();", &["ECHO: 13"]),
        (
            "f = function(a) function(b) function(c) function(d) [a, b, c, d]; echo(f(1)(2)(3)(4));",
            &["ECHO: [1, 2, 3, 4]"],
        ),
    ]);
}

#[test]
fn BcovCompile__AModuleLiteralInANestedFunctionSeesWhatThatFunctionCaptured() {
    let code = "f = function(a) function(b) let(z = a) module(s) { cube([a, b, s]); }; m = f(2)(3); m(4);";
    assert_near!(total_volume(code), 24, 1e-9);
}

#[test]
fn BcovCompile__AssertAndStrPrintDefaultsAndLets() {
    expect_logs(&[(
        "echo(function(a = 1, b) a + b, function(x) [for (i = [1]) let(a = i) a]);",
        &["ECHO: function(a = 1, b) (a + b), function(x) [for(i = [1]) (let(a = i) a)]"],
    )]);
}

#[test]
fn BcovCompile__AFunctionEndingInACallOfItsModulesLiteral() {
    expect_logs(&[
        (
            "module m() { f = function(x) x + 1; function g(n) = n > 5 ? f(n) : g(n + 1); echo(g(1)); } m();",
            &["ECHO: 7"],
        ),
        (
            "module m(k) { f = function(x) x + k; function g(n) = f(n); echo(g(1), g(2)); } m(10);",
            &["ECHO: 11, 12"],
        ),
    ]);
}

#[test]
fn BcovCompile__AFunctionPrintsEveryKindOfComprehension() {
    expect_logs(&[
        (
            "echo(function(n) [for (i = 0; i < n; i = i + 1) i]);",
            &["ECHO: function(n) [for(i = 0;(i < n);i = (i + 1)) i]"],
        ),
        (
            "echo(function(n) [for (i = [0:n]) if (i > 1) i else -i]);",
            &["ECHO: function(n) [for(i = [0 : n]) (if((i > 1)) (i) else (-i))]"],
        ),
        (
            "echo(function(n) [for (i = [0:n]) let(a = i) let(b = a) if (b > 1) a]);",
            &["ECHO: function(n) [for(i = [0 : n]) (let(a = i) (let(b = a) (if((b > 1)) (a))))]"],
        ),
        // Not OpenSCAD's: printed as written.
        ("echo(function() function sin);", &["ECHO: function() function sin"]),
    ]);
}

#[test]
fn BcovCompile__ALetVariableIsUnknownToAFunctionCalledBeforeItsAssignment() {
    // The literal reads b, assigned after x: called for x it is not there yet.
    let direct = "echo(let(a = function() b(), x = a(), b = function() 5) x);";
    for code in [direct, "echo(let(a = function() function() b(), x = a()(), b = function() 5) x);"] {
        assert_eq!(log_of(code).last().unwrap(), "ECHO: undef", "{code}");
    }
    assert!(any_contains(&log_of(direct), "WARNING: Ignoring unknown function 'b' in file <string>, line 1"));
    expect_logs(&[
        // Made for x, but called after b was assigned.
        ("m = let(a = function() module() { echo(b); }, x = a(), b = function() 5) x; m();", &["ECHO: function() 5"]),
        // Of two literals only one reads b, whichever is chosen.
        (
            "function f(c) = let(a = c ? function() b() : function() 1, b = function() 5) a(); echo(f(true), f(false));",
            &["ECHO: 5, 1"],
        ),
    ]);
}

#[test]
fn BcovCompile__AnExpressionOfAnUnknownKindIsAnInternalErrorAtItsLine() {
    // A statement where an expression belongs, which no script can bring about.
    fn edit<T: NodeType>(n: &mut NodeRef) -> &mut T {
        T::from_data_mut(&mut Arc::get_mut(n).expect("nobody else has it yet").data).unwrap()
    }
    fn spoil(e: &mut NodeRef) {
        let at = || e.position.clone();
        let filepath = Typed::new(Node::new(NodeKind::StringLiteral, at(), StringLiteral { val: "x".into() }));
        *e = Node::new(NodeKind::UseStatement, at(), FileStatement { filepath });
    }
    let cases: [(&str, fn(&mut NodeRef)); 5] = [
        ("x = 1;", |n| spoil(&mut edit::<Assignment>(n).expr)),
        ("x = function() 1;", |n| spoil(&mut edit::<FunctionLiteral>(&mut edit::<Assignment>(n).expr).body)),
        ("function f() = 1;\nx = f();", |n| spoil(&mut edit::<FunctionDeclaration>(n).expr)),
        ("module m() { v = 1; }\nm();", |n| {
            spoil(&mut edit::<Assignment>(&mut edit::<ModuleDeclaration>(n).children[0]).expr)
        }),
        ("cube(1);", |n| spoil(&mut edit::<PositionalArgument>(&mut edit::<ModularCall>(n).arguments[0]).expr)),
    ];
    for (code, change) in cases {
        let mut ast = parse_src(code);
        change(&mut ast[0]);
        let ctx = EvalContext::make_root(&build_scopes(&ast));
        let e = evaluate(&mut Evaluator::default(), &ast, &ctx).err().map(|e| e.to_string());
        let start = "ERROR: internal error: this code could not be compiled in file <string>, line 1";
        assert!(e.as_ref().is_some_and(|e| e.starts_with(start)), "{code}: {e:?}");
    }
}

#[test]
fn BcovCompile__WithoutAScopeTableALiteralKeepsItsDefiningScope() {
    // Which names are file globals cannot be told then.
    let ast = parse_src("g = 2; a = function(x) x + g; function h(p) = p;");
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let literal = &ast[1].as_::<Assignment>().expr;
    for scopes in [Some(ctx.scopes.clone()), None] {
        let known = scopes.is_some();
        let chunk = compile_expr(literal, ctx.scope, &Setup { scopes, coverage: false });
        assert_eq!(chunk.closures.len(), 1);
        assert_eq!(chunk.closures[0].capture_let, !known);
    }
    assert_eq!(compile_function(&ast[2], &Setup { scopes: None, coverage: false }).params.len(), 1);
}

#[test]
fn BcovCompile__CommentsKeptInTheTreeChangeNothing() {
    let code = "f = /* a */ function(n) /* b */ n <= 0 ? 0 : /* c */ n + f(n - 1) /* d */;\n\
                echo(let(g = /* e */ function(n) n <= 0 ? 0 : 1 + g(n - 1) /* h */) g(4));\n\
                x = [/* i */ 1 /* j */, 2]; echo(x /* k */, 3 /* l */ + 4);\n\
                assert(/* m */ x == [1, 2] /* n */); echo(str(function(a) /* o */ a /* p */ + 1));";
    for comments in [true, false] {
        let ast = get_ast_from_string(code, comments, "<string>").unwrap();
        let (said, mut ev) = logged_ev();
        evaluate(&mut ev, &ast, &EvalContext::make_root(&build_scopes(&ast))).unwrap();
        assert_eq!(said.all(), ["ECHO: 4", "ECHO: [1, 2], 7", "ECHO: \"function(a) (a + 1)\""], "{comments}");
    }
}

// -- limits --

fn expect_error(code: &str, start: &str) {
    let e = eval_error(code);
    assert!(e.starts_with(start), "{e}");
}

#[test]
fn BcovLimits__RunawayRecursionIsALocatedError() {
    let r = "function r(n) = n <= 0 ? 0 : 1 + function_ref(\"r\")(n - 1);\n";
    assert_eq!(log_of(&format!("{r}echo(r(20));")), ["ECHO: 20"]);
    expect_error(
        &format!("{r}echo(r(1000));"),
        "ERROR: Recursion detected calling function 'r' in file <string>, line 1",
    );

    let m = "module m(n) { v = n > 0 ? render_module(\"m\", n - 1).volume : 0; cube(1 + v); }\n";
    expect_error(&format!("{m}m(1000);"), "ERROR: Recursion detected calling module 'm' in file <string>, line 1");

    // Each level's cube size is evaluated on the native stack.
    let c = "module c(n) { cube(n > 0 ? render() { c(n - 1); }.volume : 1); }\n";
    assert_near!(total_volume(&format!("{c}c(10);")), 1, 1e-9);
    let too_deep = "ERROR: Recursion too deep (native call stack) in file <string>, line";
    expect_error(&format!("{c}c(1000);"), &format!("{too_deep} 1"));

    // With no call running, the operator nearest to where it stopped says where.
    let nested = (0..100).fold("1".to_string(), |inner, _| format!("render() {{ cube({inner}); }}.volume"));
    expect_error(&format!("\n\nx = {nested};"), &format!("{too_deep} 3"));
}

#[test]
fn BcovLimits__TooDeepWithNothingToPointAtIsStillAnError() {
    // Each echo() runs its child on the native stack; the innermost draws nothing, so there is no
    // instruction to take a line from.
    let code = "echo() ".repeat(60) + "*cube(1);";
    assert_eq!(eval_error(&code), "ERROR: Recursion too deep (native call stack)");
}

#[test]
fn BcovLimits__ATooDeepValueIsReportedAtTheCallThatWalkedIt() {
    let nest = "function nest(n, a = []) = n <= 0 ? a : nest(n - 1, [a]);\n";
    let start = "ERROR: a list or object nested more than 1000 levels deep in file <string>, line 2";
    expect_error(&format!("{nest}function cmp(a, b) = a == b;\necho(cmp(nest(2000), nest(2000)));"), start);
    expect_error(&format!("{nest}function cmp(a, b) = a < b;\necho(cmp(nest(2000), nest(2000)));"), start);
    expect_error(&format!("{nest}module cmp(a, b) echo(a == b);\ncmp(nest(2000), nest(2000));"), start);
}

#[test]
fn BcovLimits__AnErrorInACallStillEndsItsProfileEntry() {
    let mut ev = Evaluator::new(EvalOptions { profiling: true, ..Default::default() });
    let ast = parse_src("function bad(x) = assert(false) x; module m() echo(bad(1)); m();");
    assert!(evaluate(&mut ev, &ast, &EvalContext::make_root(&build_scopes(&ast))).is_err());
    // The next run on the same evaluator starts clean: m() is profiled as a call of its own.
    let ast = parse_src("module m() cube(1); m(); m();");
    evaluate(&mut ev, &ast, &EvalContext::make_root(&build_scopes(&ast))).unwrap();
    let sites = ev.profile_result.unwrap().call_sites;
    let calls: usize =
        sites.iter().filter(|s| s.kind == "module" && s.name == "m").map(|s| s.call_count as usize).sum();
    assert_eq!(calls, 2);
}

#[test]
fn BcovLimits__TheCheckpointHookRunsAndCanStopARender() {
    let ast = parse_src("function f(n) = n <= 0 ? 0 : f(n - 1); x = f(5000); cube(x + 1);");
    let scope = build_scopes(&ast);
    let mut ev = Evaluator::default();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    ev.set_checkpoint_hook(Some(Rc::new(move || {
        count.set(count.get() + 1);
        Ok(())
    })));
    assert_eq!(evaluate(&mut ev, &ast, &EvalContext::make_root(&scope)).unwrap().len(), 1);
    assert!(calls.get() > 0);
    ev.set_checkpoint_hook(Some(Rc::new(|| Err(EvalError::new("stopped by the host")))));
    let stopped = evaluate(&mut ev, &ast, &EvalContext::make_root(&scope)).err().expect("no error");
    assert_eq!(stopped.to_string(), "stopped by the host");
}

// -- warnings raised while geometry is built --

const INSIDE_OUT: &str = "polyhedron([[0,0,0],[1,0,0],[0,1,0],[0,0,1]], [[2,1,0],[1,3,0],[3,2,0],[2,3,1]]);";

#[test]
fn BcovWarnings__AGenerateTimeWarningNamesTheCallOnlyWhenItIsOnAnotherLine() {
    let expect = |code: &str, place: &str| {
        let log = log_of(code);
        let warning = log.iter().find(|m| m.contains("inside out")).expect("no warning");
        assert_eq!(&warning[warning.find(" in file").unwrap()..], place);
    };
    expect(INSIDE_OUT, " in file <string>, line 1");
    expect(&format!("module m() {INSIDE_OUT} m();"), " in file <string>, line 1");
    expect(&format!("module m()\n{INSIDE_OUT}\nm();"), " in file <string>, line 2, from <string>, line 3");
}

#[test]
fn BcovWarnings__AWarningWithNoPlaceOfItsOwnNamesTheCall() {
    let dir = Dir::new();
    let call = format!("surface(\"{}\");", dir.write("bad.dat", "1 2\n3 x\n"));
    let expect = |code: &str, end: &str| {
        let log = log_of(code);
        let last = log.last().expect("no warning");
        assert_eq!(&last[last.rfind("target").unwrap_or(0)..], end);
    };
    expect(&call, "target");
    expect(&format!("module s()\n{call}\ns();"), "target, from <string>, line 3");
}

// -- used files and imported libraries --

/// Runs `main` from a file of its own, as the command line does. `tell` is false for a host that never
/// says which files are used, `quiet` for one with no log.
fn run_file_as(dir: &Dir, main: &str, tell: bool, quiet: bool) -> (Vec<String>, f64) {
    let path = dir.write("main.scad", main);
    let ast = get_ast_from_file(&path, false, true).unwrap();
    let (log, echo) = new_log();
    let used = resolve_use_scopes(&ast, &path, if quiet { &|_| () } else { &*echo }).unwrap();
    let mut ev = Evaluator::new(EvalOptions { echo: (!quiet).then(|| echo.clone()), ..Default::default() });
    if tell {
        ev.set_used_file_globals(used.used_file_globals.clone());
    }
    let bodies = evaluate(&mut ev, &used.processed_nodes, &EvalContext::make_root(&used.root_scope)).unwrap();
    (without_trace(log.take()), volume_of(&bodies))
}
fn run_file(dir: &Dir, main: &str) -> (Vec<String>, f64) {
    run_file_as(dir, main, true, false)
}

#[test]
fn BcovLibraries__TheLastDefinitionOfAnExportWins() {
    let dir = Dir::new();
    let a = dir.write(
        "a.scad",
        "w = 2;\nw = 3;\nfunction g() = 1; function g() = 2;\nmodule b() cube(1); module b() cube(2);\n",
    );
    let b = dir.write("b.scad", "k = 11; function gk() = k;");
    let main = format!(
        "a = import(\"{a}\"); b = import(\"{b}\"); c = import(\"{b}\");\necho(a.g(), a.w, b.gk(), b == c); a.b();"
    );
    let (log, volume) = run_file(&dir, &main);
    assert_eq!(log.len(), 2, "{log:?}");
    // The library's parse-time warnings, printed as it is loaded.
    assert!(log[0].starts_with("WARNING: \"w\" was assigned on line 1"), "{}", log[0]);
    assert!(log[0].contains("but was overwritten in file "), "{}", log[0]);
    assert_eq!(log[1], "ECHO: 2, 3, 11, true");
    assert_near!(volume, 8, 1e-9);
    assert_near!(run_file_as(&dir, &main, true, true).1, 8, 1e-9);
}

#[test]
fn BcovLibraries__ALibrarysDollarDefaultsReachItsNestedModules() {
    let dir = Dir::new();
    let a = dir.write(
        "a.scad",
        "$size = 7; $shape = module(s) { cube(s); };\n\
         module outer() { module inner() { $shape(2); echo($size); } inner(); }\n",
    );
    let (log, volume) = run_file(&dir, &format!("a = import(\"{a}\"); a.outer();"));
    assert_eq!(log, ["ECHO: 7"]);
    assert_near!(volume, 8, 1e-9);
    // The caller's own value comes before the library's default.
    assert_eq!(run_file(&dir, &format!("a = import(\"{a}\"); $size = 1; a.outer();")).0, ["ECHO: 1"]);
}

#[test]
fn BcovLibraries__AUsedFilesGlobalsAreReadEvenByAHostThatDoesNotListThem() {
    let dir = Dir::new();
    let a = dir.write("a.scad", "k = 5; j = k + 1; function gj() = j; module m() cube(k);");
    for tell in [true, false] {
        let (log, volume) = run_file_as(&dir, &format!("k = 1; use <{a}>\necho(gj()); m();"), tell, false);
        assert_eq!(log, ["ECHO: 6"], "{tell}");
        assert_near!(volume, 125, 1e-9);
    }
}

#[test]
fn BcovLibraries__AnEmptyOrBrokenUsedFileAddsNothing() {
    let dir = Dir::new();
    let empty = dir.write("empty.scad", "");
    let broken = format!("use <{}>\ncube(2);", dir.write("broken.scad", "module ("));
    let (log, volume) = run_file(&dir, &format!("use <{empty}>\ncube(2);"));
    assert_eq!(log, [""; 0]);
    assert_near!(volume, 8, 1e-9);
    let (log, volume) = run_file(&dir, &broken);
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("use error: "));
    assert_near!(volume, 8, 1e-9);
    assert_near!(run_file_as(&dir, &broken, true, true).1, 8, 1e-9);
}

#[test]
fn BcovLibraries__ANestedFunctionKeepsItsModulesVariablesWhenAnotherFilesModuleIsRunning() {
    // wrap() is still running, from another file, at offsets that enclose f's in this one.
    let dir = Dir::new();
    let a = dir.write("a.scad", &format!("module wrap() {{{}children();}}", " ".repeat(400)));
    let main = format!(
        "use <{a}>\nmodule before() {{ children(); }}\n\
         module M(n) {{ v = n; function f(k) = k <= 0 ? v : 1 + f(k - 1); echo(f(3)); }}\n\
         module after() {{ children(); }}\nwrap() before() after() M(5);"
    );
    assert_eq!(run_file(&dir, &main).0, ["ECHO: 8"]);
}

#[test]
fn BcovLibraries__OffsetsInAnotherFileNeverCountAsNesting() {
    // f starts where wrap() does in the other file; one is longer, then they span the same offsets
    // exactly, then the other is longer.
    let dir = Dir::new();
    let (before, f) = ("module M(n) { v = n; ", "function f(k) = k <= 0 ? v : 1 + f(k - 1);");
    let (head, tail) = ("module wrap() {", "children();}");
    for length in [f.len() + 9, f.len(), f.len() - 1] {
        let name = format!("wrap{length}.scad");
        let use_ = format!("use <{}>\n", dir.write(&name, ""));
        let (ahead, inside) = (" ".repeat(use_.len() + before.len()), " ".repeat(length - head.len() - tail.len()));
        dir.write(&name, &format!("{ahead}{head}{inside}{tail}"));
        assert_eq!(run_file(&dir, &format!("{use_}{before}{f} echo(f(3)); }} wrap() M(5);")).0, ["ECHO: 8"], "{length}");
    }
}

#[test]
fn BcovLibraries__AWarningInALibrarysModuleNamesTheCallInTheMainFile() {
    let dir = Dir::new();
    let a = dir.write("a.scad", &format!("module bad() {INSIDE_OUT}"));
    let (log, _) = run_file(&dir, &format!("use <{a}>\nbad();"));
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("a.scad, line 1, from "), "{}", log[0]);
    assert!(log[0].contains("main.scad, line 2"), "{}", log[0]);
}

#[test]
fn BcovLibraries__AUseInASourceWithNoFileOfItsOwnIsFoundBesideTheMainFile() {
    let dir = Dir::new();
    dir.write("a.scad", "module m() cube(2);");
    let main = dir.write("main.scad", "");
    let ast = get_ast_from_string("use <a.scad>\nm();", false, "").unwrap();
    let used = resolve_use_scopes(&ast, &main, &|_| ()).unwrap();
    let mut ev = Evaluator::default();
    ev.set_used_file_globals(used.used_file_globals.clone());
    let bodies = evaluate(&mut ev, &used.processed_nodes, &EvalContext::make_root(&used.root_scope)).unwrap();
    assert_eq!(bodies.len(), 1);
    assert_near!(volume_of(&bodies), 8, 1e-9);
}

#[test]
fn BcovLibraries__ABadEscapeBesideACommentStillWarns() {
    let dir = Dir::new();
    let path = dir.write("main.scad", "x = /* c */ \"a\\qb\" /* d */;\n");
    let (log, echo) = new_log();
    resolve_use_scopes(&get_ast_from_file(&path, true, true).unwrap(), &path, &*echo).unwrap();
    let log = log.take();
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("WARNING: Undefined escape sequence"), "{}", log[0]);
}

#[test]
fn BcovLibraries__AHostWithNoRootScopeStillImports() {
    // An unset $-variable asks the library's defaults only in the library's own code.
    let dir = Dir::new();
    let a = dir.write("a.scad", "$q = 7; k = 5;");
    let ast = parse_src(&format!("a = import(\"{a}\"); x = is_undef($q) ? a.k : 0; echo(x);"));
    let (said, mut ev) = logged_ev();
    evaluate(&mut ev, &ast, &EvalContext { scope: None, ..EvalContext::make_root(&build_scopes(&ast)) }).unwrap();
    assert_eq!(said.all(), ["ECHO: 5"]);
}

#[test]
fn BcovLibraries__ScopesAreResolvedWithNoLog() {
    let dir = Dir::new();
    let path = dir.write("a.scad", "k = 5; k = 6; function f() = k;");
    let ast = get_ast_from_file(&path, false, true).unwrap();
    let files = resolve_library_scopes(&ast, &path, &mut ScopeTable::new(), &[], &|_| ()).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, normal_use_path(&path));
    assert_eq!(files[0].assignments.len(), 1); // the two are merged
}

#[test]
fn BcovLibraries__ImportingALibraryNeedsARunningScript() {
    let dir = Dir::new();
    let e = expr_src(&format!("import(\"{}\")", dir.write("a.scad", "k = 5;")));
    let error = Evaluator::default().eval_expr(&e, &ctx_without_scopes()).err().expect("no error").to_string();
    assert!(error.contains("import: a library can only be imported while a script runs"), "{error}");
}

// -- a host that built no scopes --

#[test]
fn BcovNoScopes__BuiltinsAndLiteralsWorkWithoutAScopeTree() {
    // Named functions and modules, and globals read inside a function, need the scope tree to be
    // found; builtins and function or module literals do not.
    let ast = parse_src(
        "f = function(n) n <= 0 ? 0 : 2 + f(n - 1); g = function(x, y = 3) [x, y]; s = function_ref(\"sin\");\
         echo(g(1), s(90), let(h = function(n, a) n <= 0 ? a : h(n - 1, a * 2)) h(3, 1));\
         m = module(s) { translate([1, 0, 0]) cube(s); }; m(2);\
         c = module_ref(\"cube\"); translate([9, 0, 0]) c(1);\
         y = let(h = function(n) n + 1) h(4); echo(y); *cube(50);\
         nosuch(); echo(nosuch(1));",
    );
    let (said, mut ev) = logged_ev();
    assert_near!(volume_of(&evaluate(&mut ev, &ast, &ctx_without_scopes()).unwrap()), 9, 1e-9);
    assert_eq!(
        without_trace(said.all()),
        [
            "ECHO: [1, 3], 1, 8",
            "ECHO: 5",
            "WARNING: Ignoring unknown module 'nosuch' in file <string>, line 1",
            "WARNING: Ignoring unknown function 'nosuch' in file <string>, line 1",
            "ECHO: undef",
        ]
    );
}

#[test]
fn BcovNoScopes__ALiteralReadsAGlobalWhereItWasWritten() {
    let ast = parse_src("k = 3; f = function(x) x + k; echo(f(1));");
    let (said, mut ev) = logged_ev();
    evaluate(&mut ev, &ast, &ctx_without_scopes()).unwrap();
    assert_eq!(said.all(), ["ECHO: 4"]);
}

#[test]
fn BcovNoScopes__AnExplicitScopeTableIsUsedAsGiven() {
    let ast = parse_src("a = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext { scope: None, ..EvalContext::make_root(&scope) };
    assert_eq!(ctx.scope_of(&ast[0]), Some(scope.id));
}

// -- the public operators and arguments --

#[test]
fn BcovApi__OperatorsTakeNumbersDirectly() {
    use NodeKind as K;
    let mut ev = Evaluator::default();
    let (a, b) = (num(6.0), num(4.0));
    for (kind, result) in
        [(K::AdditionOp, 10.0), (K::SubtractionOp, 2.0), (K::MultiplicationOp, 24.0), (K::DivisionOp, 1.5)]
    {
        assert_eq!(as_num(ev.apply_binary(kind, &a, &b, None).unwrap()), result);
    }
    for (kind, x, y, result) in
        [(K::GreaterThanOp, &a, &b, true), (K::LessThanOp, &a, &b, false), (K::GreaterThanOrEqualOp, &a, &a, true)]
    {
        assert_eq!(as_bool(ev.apply_binary(kind, x, y, None).unwrap()), result);
    }
    // No operator at all is a mistake of the host.
    fn panics(f: impl FnOnce(&mut Evaluator) -> EvalResult<Value>) -> bool {
        let run = std::panic::AssertUnwindSafe(|| f(&mut Evaluator::default()));
        std::panic::catch_unwind(run).is_err()
    }
    assert!(panics(|ev| ev.apply_binary(K::NumberLiteral, &num(6.0), &num(4.0), None)));
    assert!(panics(|ev| ev.apply_unary(K::NumberLiteral, &num(6.0), None)));
}

#[test]
fn BcovApi__AFunctionFromAnotherRunIsALocatedError() {
    let first = eval_src("f = function(x) x;");
    let f = var_value(&first, "f");
    let ast = parse_src("echo($f(1));");
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let given = [("$f".into(), f)].into();
    let e = Evaluator::default().evaluate(&ast, &ctx, &given, true).err().expect("no error").to_string();
    let start = "ERROR: internal error: this code could not be compiled in file <string>, line 1";
    assert!(e.starts_with(start), "{e}");
}

#[test]
fn BcovApi__IdentifiersReadOutsideACall() {
    let ast = parse_src("function f(p) = p;");
    let scope = build_scopes(&ast);
    let at = Some(&ast[0].position);
    let body = scope.table.get(&ast[0].as_::<FunctionDeclaration>().expr);
    let (said, mut ev) = logged_ev();
    // f's own scope, with f not running: there is no p.
    let ctx = EvalContext { scope: body, ..EvalContext::make_root(&scope) };
    assert!(is_undef(ev.eval_identifier("p", at, &ctx, true).unwrap()));
    assert_eq!(said.all(), ["WARNING: Ignoring unknown variable \"p\" in file <string>, line 1"]);
    // Nor has a variable a value when its file does not run: its expression is evaluated.
    let file = parse_src("k = 3;");
    let bare = EvalContext::make_root(&build_scopes(&file));
    assert_eq!(as_num(ev.eval_identifier("k", None, &bare, true).unwrap()), 3.0);
    ev.eval_identifier("$nope", at, &ctx, false).unwrap();
    assert_eq!(said.all().len(), 1);
    ev.eval_identifier("$nope", at, &ctx, true).unwrap();
    assert_eq!(said.last(), "WARNING: Ignoring unknown variable \"$nope\" in file <string>, line 1");
}

#[test]
fn BcovApi__AFileWithNothingToCoverIsFullyCovered() {
    let mut s = CoverageFileSummary::default();
    assert_eq!([s.percent(), s.statement_percent(), s.branch_percent(), s.body_percent()], [100.0; 4]);
    (s.statements, s.branches, s.statements_hit) = (4, 4, 1);
    assert_eq!([s.statement_percent(), s.branch_percent()], [25.0, 0.0]);
}

#[test]
fn BcovApi__ACallWithNoPositionHasNoLineInItsWarnings() {
    let decl = parse_src("function f() = 1;").remove(0);
    let frame = CallStackFrame { kind: FrameKind::Function, name: "f".into(), call: None, decl, body_ctx: None };
    assert_eq!(format_warning("w", None, &[frame]), "WARNING: w\nTRACE: called by 'f'");

    // A host's own call has a node to name it by, so its geometry carries the chain.
    let mut e = eval_src("function f() = render() { cube(2); }.volume;");
    let f = function_reference("f", e.ctx.scope, &e.ctx.scopes.borrow()).unwrap();
    e.ev.tree_stack.push(vec![]);
    let volume = e.ev.call_closure(&f, vec![], &e.ctx, &expr_src("f()")).unwrap();
    assert_near!(as_num(volume), 8, 1e-9);
    assert_eq!(e.ev.call_chains.len(), 1);
}

#[test]
fn BcovApi__AGenerateTimeWarningWithNoPositionNamesTheCall() {
    let (said, mut ev) = logged_ev();
    ev.generate_warn_entry = Some(get_ast_from_string("\n\n\nm();", false, "main.scad").unwrap().remove(0));
    ev.warn("w", None);
    assert_eq!(said.all(), ["WARNING: w, from main.scad, line 4"]);
}

#[cfg(unix)]
#[test]
fn BcovApi__APathTheSystemRefusesIsUsedAsGiven() {
    // With the current directory gone a relative name cannot be made absolute. That takes a process of
    // its own, which runs this test again.
    const GONE: &str = "OSCAD_RS_TEST_DIRECTORY_IS_GONE";
    if std::env::var_os(GONE).is_some() {
        assert_eq!(normal_use_path("sub/../x.scad"), "x.scad");
        return;
    }
    let base = std::env::temp_dir().to_str().unwrap().trim_end_matches('/').to_string();
    let too_long = format!("{base}/{}/a.scad", "x".repeat(5000));
    assert_eq!(relative_to(&too_long, &base), too_long);

    let dir = Dir::new();
    let out = std::process::Command::new("sh")
        .args(["-c", "rmdir \"$PWD\" && exec \"$0\" --exact \"$1\""])
        .arg(std::env::current_exe().unwrap())
        .arg(std::thread::current().name().unwrap())
        .current_dir(dir.path())
        .env(GONE, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}

#[test]
fn BcovApi__CallArgsSettersReplace() {
    let mut args = CallArgs { positional: vec![(0, num(2.0))], ..Default::default() };
    args.set_named(&"r".into(), num(3.0));
    args.set_named(&"r".into(), num(4.0));
    assert_eq!(args.named.len(), 1);
    assert_eq!(as_num(args.find_positional(0).unwrap()), 2.0);
    assert_eq!(as_num(args.find_named("r").unwrap()), 4.0);
    assert!(is_undef(args.positional_at(7)));
}

#[test]
fn BcovApi__CallArgsRoundTripAndMalformedValuesGiveNone() {
    let args = CallArgs { positional: vec![(1, num(5.0))], named: vec![("auto".into(), true.into())] };
    let back = CallArgs::from_value(&args.to_value());
    assert_eq!(back.positional.len(), 2); // place 0 comes back as undef
    assert_eq!(as_num(back.find_positional(1).unwrap()), 5.0);
    assert!(as_bool(back.find_named("auto").unwrap()));
    for bad in [num(1.0), Value::list(vec![]), Value::nums([1.0]), Value::nums([1.0, 1.0])] {
        let none = CallArgs::from_value(&bad);
        assert!(none.positional.is_empty() && none.named.is_empty(), "{bad:?}");
    }
}

#[test]
fn BcovApi__ACallContextTakesAColor() {
    let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let ctx = EvalContext { color: Some(blue), ..ctx_without_scopes() };
    let with_red = || CtxOverrides { color: Some(red), ..Default::default() };
    assert_eq!(ctx.call_ctx(with_red()).color, Some(red));
    assert_eq!(ctx.call_ctx(Default::default()).color, Some(blue));
    assert_eq!(ctx.call_ctx_from_captured_let(&ctx.let_, with_red()).color, Some(red));
    assert_eq!(ctx.call_ctx_from_captured_let(&ctx.let_, Default::default()).color, Some(blue));
}

#[test]
fn BcovApi__WithoutADocumentRootPathsPrintInFull() {
    let base = std::env::temp_dir().to_str().unwrap().trim_end_matches(['/', '\\']).replace('\\', "/");
    let file = format!("{base}/sub/x.scad");
    set_document_root(&format!("{base}/main.scad"));
    assert_eq!(relative_to(&file, &document_root()), "sub/x.scad");
    set_document_root("");
    assert_eq!(document_root(), "");
    assert_eq!(relative_to(&file, &document_root()), file);
}

// -- scope trails --

#[test]
fn BcovScopeTrail__CopyVisibleShowsOneLevelWhatAnotherSees() {
    let mut s = ScopeTrailStorage::new();
    let root = s.open_level(0);
    let _ = s.set("$shared", 1, root);
    let caller = s.open_level(root);
    let _ = s.set("$a", 2, caller);
    let _ = s.set("$skip", 3, caller);
    let copy_to = |s: &mut ScopeTrailStorage<i32>, dst: i32| {
        let merge = |src: &i32, old: Option<&i32>| old.map_or(*src, |old| 100 * src + old % 100);
        let _ = s.copy_visible(caller, dst, |n| n != "$skip", merge);
    };
    let sibling = s.open_level(root);
    let _ = s.set("$a", 5, sibling);
    let _ = s.set("$own", 6, sibling);
    copy_to(&mut s, sibling);
    assert_eq!(s.lookup("$a", sibling), Some(&205), "merged with the value already there");
    assert_eq!(s.lookup("$own", sibling), Some(&6));
    assert_eq!(s.lookup("$shared", sibling), Some(&1));
    assert_eq!(s.lookup("$skip", sibling), None);
    assert_eq!(s.debug_entry_count_for_testing("$shared"), 1, "seen by both already, so not copied");

    let between = s.open_level(root);
    let grandchild = s.open_level(between); // not opened straight off the shared level
    copy_to(&mut s, grandchild);
    assert_eq!(s.lookup("$a", grandchild), Some(&2));
    assert_eq!(s.debug_entry_count_for_testing("$shared"), 1);

    let isolated = s.open_level(0); // shares no level at all
    assert_eq!(s.lookup("$shared", isolated), None);
    copy_to(&mut s, isolated);
    assert_eq!(s.lookup("$shared", isolated), Some(&1));
    assert_eq!(s.lookup("$a", isolated), Some(&2));
    assert_eq!(s.lookup("$own", isolated), None);
}

#[test]
fn BcovScopeTrail__AChildContextTakesTheScopeItIsGiven() {
    let scope = Some(build_scopes(&parse_src("k = 3;")).id);
    let child = ctx_without_scopes().child_ctx(scope.into());
    assert_eq!(child.scope, scope);
    assert_eq!(child.child_ctx(Default::default()).scope, scope);
}

#[test]
fn BcovScopeTrail__ANameNeverSetIsNotExplicit() {
    let ctx = ctx_without_scopes();
    assert!(!ctx.dyn_.is_explicit("$nope"));
    assert!(!ctx.dyn_.is_explicit("$fn")); // only a default
    ctx.dyn_.set_explicit("$fn", true);
    assert!(ctx.dyn_.is_explicit("$fn"));
}

#[test]
fn BcovScopeTrail__DollarItemsListsOnlyVisibleDollarNames() {
    let root = TrailView::make_root();
    root.set("$a", 1);
    root.set("b", 2);
    let child = root.open_child(false);
    child.set("$c", 3);
    assert_eq!(child.dollar_items(), [("$a".into(), 1), ("$c".into(), 3)]);
    assert_eq!(root.dollar_items(), [("$a".into(), 1)]);
}
