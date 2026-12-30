//! Builtin functions, values and what a loop runs over, colours, the debugger's stops and frames, the
//! profile's tree of calls and coverage. The debugger at the command line is tested with the program.

use crate::common::*;
use crate::test_coverage::cover;
use crate::test_use::{Dir, FileRun};
use openscad_rs_evaluator::call_args::CallArgs;
use openscad_rs_evaluator::coverage::{build_coverage_result, CoverageFileSummary, CoverageRecorder};
use openscad_rs_evaluator::css_colors::parse_color;
use openscad_rs_evaluator::debug_hooks::*;
use openscad_rs_evaluator::function_builtins::eval_builtin;
use openscad_rs_evaluator::profile::ProfileResult;
use openscad_rs_parser::*;

/// Everything the script prints, without the places.
fn printed(code: &str) -> Vec<String> {
    echoes(code).iter().map(|m| m.split(" in file ").next().unwrap().into()).collect()
}
fn check(cases: &[(&str, &[&str])]) {
    for (code, expected) in cases {
        assert_eq!(printed(code), *expected, "{code}");
    }
}

// -- builtin functions --
// Expected values and texts of these are OpenSCAD 2026.11-RC1's own.

#[test]
fn BcovFunctions__CrossChecksEachElementOfBothVectors() {
    check(&[
        ("echo(cross([1,\"a\"], [2,3]));", &["ECHO: 3"]), // in 2D anything but a number counts as 0
        (
            "echo(cross([1,2,3], [1,2,\"a\"]));",
            &["WARNING: Invalid value in parameter vector for cross()", "ECHO: undef"],
        ),
        (
            "echo(cross([1,2,3], [1,2,0/0]));",
            &["WARNING: Invalid value (NaN) in parameter vector for cross()", "ECHO: undef"],
        ),
        (
            "echo(cross([1,2,3], [1,1/0,3]));",
            &["WARNING: Invalid value (INF) in parameter vector for cross()", "ECHO: undef"],
        ),
    ]);
}

#[test]
fn BcovFunctions__TrigOfANonFiniteAngleIsNan() {
    check(&[("echo(sin(1/0), cos(-1/0), tan(0/0));", &["ECHO: nan, nan, nan"])]);
}

#[test]
fn BcovFunctions__TanOfAnOddHalfTurnIsNegativeZero() {
    // Only 1/x can tell -0 from 0.
    check(&[("echo(1/tan(180), 1/tan(360), 1/tan(-180));", &["ECHO: -inf, inf, -inf"])]);
}

#[test]
fn BcovFunctions__SearchForTextHandlesEmptyStrings() {
    check(&[
        ("echo(search(\"\", [[\"a\",1]]), search(\"\", \"abc\"));", &["ECHO: [], []"]),
        ("echo(search(\"\", [7]));", &["ECHO: []"]), // nothing to look for: the entries are not checked
        ("echo(search(\"a\", [[\"\",1], [\"a\",2]]));", &["ECHO: [1]"]),
    ]);
}

#[test]
fn BcovFunctions__LookupSkipsRowsWithoutANumericKey() {
    check(&[("echo(lookup(1, [[0,0], [\"a\",5], [2,20]]));", &["ECHO: 10"])]);
}

#[test]
fn BcovFunctions__ChrOfAFractionBelowOneIsEmpty() {
    check(&[("echo(chr(0.5), chr([65, 0.5, 66]), chr(1.5) == chr(1));", &["ECHO: \"\", \"AB\", true"])]);
}

#[test]
fn BcovFunctions__HasKeyWithAMissingArgumentIsUndef() {
    let log = printed("a = object(x=1); echo(has_key(a), has_key(), has_key(a, \"x\"));");
    assert_eq!(log.last().unwrap(), "ECHO: undef, undef, true");
}

#[test]
fn BcovFunctions__TextmetricsOfANonStringMeasuresNothing() {
    assert_eq!(printed("echo(textmetrics(text=5).advance);").last().unwrap(), "ECHO: [0, 0]");
}

// Our own error: OpenSCAD 2026.11-RC1 aborts on this one.
#[test]
fn BcovFunctions__RandsRefusesMoreResultsThanAListCanHold() {
    check(&[("echo(rands(0, 1, 1e300));", &["ERROR: rands() cannot create 1e+300 results", "ECHO: undef"])]);
}

#[test]
fn BcovFunctions__LinearSolveRefusesWhatIsNotAMatrix() {
    let not_matrix = "WARNING: linear_solve() requires a matrix of numbers";
    let not_finite = "WARNING: linear_solve() matrix contains a non-finite value";
    let bad_rhs =
        "WARNING: linear_solve() right-hand side must be a vector of 2 numbers, or a matrix with that many rows";
    check(&[
        ("echo(linear_solve([]));", &[not_matrix, "ECHO: undef"]),
        ("echo(linear_solve([[], []]));", &[not_matrix, "ECHO: undef"]),
        ("echo(linear_solve([[1,0], [0,1/0]]));", &[not_finite, "ECHO: undef"]),
        ("echo(linear_solve([[1,0], [0,1]], 5));", &[bad_rhs, "ECHO: undef"]),
        ("echo(linear_solve([[1,0], [0,1]], []));", &[bad_rhs, "ECHO: undef"]),
        ("echo(linear_solve([[1,0], [0,1]], [[1,2]]));", &[bad_rhs, "ECHO: undef"]), // one row, not two
        ("echo(linear_solve([[1,0], [0,2]], [[1,2], [4,6]]).x);", &["ECHO: [[1, 2], [2, 3]]"]),
    ]);
}

#[test]
fn BcovFunctions__TheGenericEntryPointLeavesOtherNamesAlone() {
    // object() has a route of its own.
    let call = expr_src("object(a=1)");
    let v = eval_builtin(&mut Evaluator::default(), "object", &CallArgs::default(), &call).unwrap();
    assert!(is_undef(v));
}

// -- values --

#[test]
fn BcovValues__AFunctionValueThatNamesNothingStillPrints() {
    assert_eq!(fmt_value(&Value::Closure(Rc::default())), "<function-literal>");
}

#[test]
fn BcovValues__AListWithNoBufferOfItsOwnGrowsAtEitherEnd() {
    let empty = List::default();
    let two = || vec![num(1.0), num(2.0)];
    assert_eq!(fmt_value(&Value::List(empty.append(two()))), "[1, 2]");
    assert_eq!(fmt_value(&Value::List(empty.prepend(two()))), "[1, 2]");
    assert_eq!(fmt_value(&Value::List(empty)), "[]");
}

#[test]
fn BcovValues__RangesThatYieldNothingAreEqual() {
    // OpenSCAD compares element counts first, so what an empty range was written as is lost.
    check(&[
        ("echo([0/0:1:5] == [5:1:0], [0:1:0/0] == [5:1:0], [5:0:0] == [5:1:0]);", &["ECHO: true, true, true"]),
        ("echo([0:1:2] == [5:1:0], [5:1:0] == [0:1:2]);", &["ECHO: false, false"]),
        (
            "echo([0:1:2] == [0:1:2], [0:1:2] == [1:1:2], [0:1:2] == [0:0.5:2], [0:1:2] == [0:1:3]);",
            &["ECHO: true, false, false, false"],
        ),
    ]);
}

#[test]
fn BcovValues__AnObjectNeverEqualsAnythingButAnObject() {
    check(&[(
        "a = object(x=1); echo(a == 5, 5 == a, a == object(x=1), a == object(y=1));",
        &["ECHO: false, false, true, false"],
    )]);
}

#[test]
fn BcovValues__AnObjectIsTrueOnlyWithMembers() {
    check(&[("echo(object() ? 1 : 2, object(a=1) ? 1 : 2);", &["ECHO: 2, 1"])]);
}

#[test]
fn BcovValues__FunctionAndModuleValuesAreEqualOnlyToThemselves() {
    check(&[
        (
            "function f() = 1; function g() = 2;\
             echo(function_ref(\"f\") == function_ref(\"f\"), function_ref(\"f\") == function_ref(\"g\"));",
            &["ECHO: true, false"],
        ),
        (
            "module a() cube(1); module b() cube(1);\
             echo(module_ref(\"a\") == module_ref(\"a\"), module_ref(\"a\") == module_ref(\"b\"));",
            &["ECHO: true, false"],
        ),
    ]);
}

#[test]
fn BcovValues__AnUndefinedOperationNamesAModuleOperand() {
    check(&[(
        "module a() cube(1); echo(module_ref(\"a\") + 1);",
        &["WARNING: undefined operation (module + number)", "ECHO: undef"],
    )]);
}

#[test]
fn BcovValues__ListProductsNameTheElementThatDoesNotMultiply() {
    check(&[
        ("echo([1,2] * [[1,2], 3]);", &["WARNING: Matrix must be rectangular. Problem at row 1", "ECHO: undef"]),
        ("echo([1] * []);", &["WARNING: Multiplication is undefined on empty vectors", "ECHO: undef"]),
        ("echo([1,2] * [1,\"a\"]);", &["WARNING: undefined operation (number * string)", "ECHO: undef"]),
    ]);
}

#[test]
fn BcovValues__DividingAListLeavesUndefWhereAnElementIsNotANumber() {
    check(&[("echo([\"a\",4] / 2, 2 / [\"a\",4]);", &["ECHO: [undef, 2], [undef, 0.5]"])]);
}

#[test]
fn BcovValues__AnEscapeWithACharacterThatIsNotAHexDigitIsUndefined() {
    // '/' and ' ' sort before the digits, ':' between them and the letters, 'G' after F.
    for tail in ["x/1", "x4:", "u00 1", "x4G", "x4g", "x4@"] {
        assert_eq!(unescape_string_literal(&format!("\\{tail}")), (tail.to_string(), 1));
    }
    check(&[("echo(\"\\x4:\");", &["WARNING: Undefined escape sequence", "ECHO: \"x4:\""])]);
}

#[test]
fn BcovValues__SubnormalNumbersRoundOnTheirSeventhDigit() {
    assert_eq!(format_number(1.2345654e-310), "1.23457e-310");
    assert_eq!(format_number(1.2345644e-310), "1.23456e-310");
}

#[test]
fn BcovValues__EachOfAnEmptyListAddsNothing() {
    check(&[("echo([each [1,2], each []], [each [], 1, each []], [1, each []]);", &["ECHO: [1, 2], [1], [1]"])]);
}

#[test]
fn BcovValues__AppendEachIntoCopiesAListsElements() {
    let mut out = vec![num(1.0)];
    append_each_into(&mut out, &Value::list(vec![num(2.0), Value::nums([3.0])]));
    assert_eq!(fmt_value(&Value::list(out)), "[1, 2, [3]]");
}

#[test]
fn BcovValues__OnlyValuesOfOneOrderedTypeAreComparable() {
    let (b, n, s, l) = (&true.into(), &num(1.0), &"a".into(), &Value::nums([1.0]));
    let r = &Value::Range(OscRange { start: 0.0, step: 1.0, end: 0.0 });
    for (x, y, comparable) in [
        (b, b, true),
        (b, n, false),
        (n, b, false),
        (n, n, true),
        (n, s, false),
        (s, s, true),
        (l, l, true),
        (l, n, false),
        (r, r, true),
        (r, l, false),
    ] {
        assert_eq!(osc_comparable(x, y), comparable, "{x:?} {y:?}");
    }
}

#[test]
fn BcovValues__ListAtThrowsPastTheEnd() {
    let l = List::new(vec![num(7.0)]);
    assert_eq!(as_num(l.get(0).unwrap()), 7.0);
    assert!(l.get(1).is_none());
}

#[test]
fn BcovValues__ADeepListWithScalarsBesideItsNestingIsFreedWhole() {
    // Past 64 levels a dying list sets its nested elements aside; what is not nested dies in place.
    let leaf = Rc::new(ValueObject::new(vec![("k".into(), num(1.0))]));
    let alive = Rc::downgrade(&leaf);
    let mut v = Value::Object(leaf);
    for i in 0..300 {
        v = Value::list(vec![num(f64::from(i)), v, "x".into()]);
    }
    assert!(alive.upgrade().is_some());
    drop(v);
    assert!(alive.upgrade().is_none());
}

fn iterated(v: Value) -> String {
    expand_iterable(&v, |_| ()).iter().map(|v| fmt_value(&v) + " ").collect()
}

#[test]
fn BcovValues__IteratingWalksEveryKindOfSource() {
    assert_eq!(iterated(Value::Undef), "");
    assert_eq!(iterated(Value::list(vec![num(1.0), true.into()])), "1 true ");
    assert_eq!(iterated("ab".into()), "\"a\" \"b\" ");
    assert_eq!(iterated(range(3.0, -1.0, 1.0)), "3 2 1 ");
}

#[test]
fn BcovValues__AListIsIndexedInPlace() {
    let list = Value::list(vec![num(4.0), Value::nums([1.0, 2.0])]);
    let second = expand_iterable(&list, |_| ()).get(1).unwrap();
    assert!(second.as_list().unwrap().same(list.as_list().unwrap()[1].as_list().unwrap()));
    assert_eq!(fmt_value(&expand_iterable(&"ab".into(), |_| ()).get(1).unwrap()), "\"b\"");
}

#[test]
fn BcovValues__ARangeIndexedOutOfOrderRestartsFromItsStart() {
    let it = expand_iterable(&range(10.0, 5.0, 40.0), |_| ());
    for (i, want) in [(0, 10.0), (3, 25.0), (3, 25.0), (1, 15.0), (6, 40.0)] {
        assert_eq!(as_num(it.get(i).unwrap()), want, "{i}");
    }
}

// -- colours --

#[test]
fn BcovColors__AnUnknownXkcdNameIsNotAColor() {
    assert!(parse_color("xkcd:nosuch").is_none());
    assert!(parse_color("xkcd:aliceblue").is_none()); // a CSS name, not one of the survey's; as OpenSCAD
    assert!(parse_color("aliceblue").is_some());
}

// -- where a debugger stops, and what it sees there --

#[derive(Clone)]
struct Stop {
    line: i32,
    expr_level: bool,
    frames: Vec<DebugFrame>,
    /// The lines a step to a child aims at.
    targets: Option<Vec<i32>>,
}
/// Options with a hook that records every stop.
fn recording() -> (Rc<RefCell<Vec<Stop>>>, EvalOptions) {
    let stops = Rc::new(RefCell::new(vec![]));
    let to = stops.clone();
    let mut options = EvalOptions::default();
    options.hooks.debug = Some(Rc::new(move |s| {
        to.borrow_mut().push(Stop {
            line: s.line,
            expr_level: s.expr_level,
            frames: (s.frames)(),
            targets: s.children_positions.map(|p| p.iter().map(|(_, line)| *line).collect()),
        });
        DebugAction::default()
    }));
    (stops, options)
}
/// Runs `code` as a file, so that it can use and import libraries.
fn stops_with(code: &str, set_up: impl Fn(&mut Evaluator)) -> Vec<Stop> {
    let dir = Dir::new();
    let path = dir.write("stops.scad", code);
    let (stops, options) = recording();
    let mut run = FileRun::new(&get_ast_from_file(&path, false, true).unwrap(), &path, options);
    set_up(&mut run.ev);
    run.run(false);
    stops.take()
}
fn stops_of(code: &str) -> Vec<Stop> {
    stops_with(code, |_| ())
}
fn stop_at(stops: &[Stop], line: i32) -> &Stop {
    stops.iter().find(|s| s.line == line && !s.expr_level).expect("no stop there")
}

#[test]
fn BcovDebug__StepToChildAimsAtStatementsAndNotAssignments() {
    let stops = stops_of("module w() { children(); }\nw() {\n    a = 1;\n    cube(a);\n    sphere(a);\n}\n");
    assert_eq!(stop_at(&stops, 2).targets, Some(vec![4, 5]));
}

#[test]
fn BcovDebug__StepToChildOfALibraryModuleAimsAtItsBlock() {
    let lib = temp_path("aim_lib.scad");
    std::fs::write(&lib, "module w() { children(); }\n").unwrap();
    let stops = stops_of(&format!("lib = import(\"{lib}\");\nlib.w()\n    cube(1);\n"));
    std::fs::remove_file(&lib).unwrap();
    assert_eq!(stop_at(&stops, 2).targets, Some(vec![3]));
}

#[test]
fn BcovDebug__ChildrenOutsideAModuleHasNothingToAimAt() {
    assert_eq!(stop_at(&stops_of("children();\n"), 1).targets, None);
}

#[test]
fn BcovDebug__AnInnerLetHidesTheOuterVariableOnce() {
    let stops =
        stops_of("function g(q) =\n    q;\nfunction f() = let(x = 1) let(x = 2) g(x) + 1;\ny = f();\n");
    // Paused in g(), so frame 1 is f() at its call.
    let f = &stops.iter().rfind(|s| s.frames.len() == 3).expect("no stop in g()").frames[1];
    assert_eq!(fmt_value(&f.local_scope["x"]), "2");
    assert_eq!(f.dyn_names.iter().filter(|n| **n == *"x").count(), 1);
}

#[test]
fn BcovDebug__WhileADefaultIsEvaluatedTheBodysVariablesAreNotShown() {
    let stops = stops_of("function g(q) =\n    q;\nfunction f(b = g(5)) = let(x = 1) b + x;\ny = f();\n");
    let frames = &stop_at(&stops, 2).frames; // in g(), called for f()'s default
    assert_eq!(fmt_value(&frames[0].local_scope["q"]), "5");
    assert!(frames.iter().all(|f| !f.local_scope.contains_key("x")));
}

#[test]
fn BcovDebug__WithoutAListOfBreakpointsEveryStopIsReported() {
    let code = "a = 1;\nb = 2;\ncube(a);\n";
    let all = stops_of(code).len();
    assert!(all >= 3);
    assert_eq!(stops_with(code, |ev| ev.set_fast_continue(None, true, None)).len(), all);
    assert_eq!(stops_with(code, |ev| ev.set_fast_continue(Some(Breakpoints::new()), true, None)).len(), 0);
}

#[test]
fn BcovDebug__AFrameListsOnlyTheDynamicVariablesThatAreSpecial() {
    // A run is given whatever names the host likes; only a $-name is a script's to read.
    let (stops, options) = recording();
    let mut e = prepare("a = 1;", options);
    let given = [("$t".into(), num(0.5)), ("plain".into(), num(7.0)), ("".into(), num(8.0))].into();
    e.ev.evaluate(&e.ast, &e.ctx, &given, false).unwrap();
    let stops = stops.take();
    let scope = &stops.last().expect("no stop").frames[0].local_scope;
    assert_eq!(fmt_value(&scope["$t"]), "0.5");
    assert!(!scope.contains_key("plain"));
    assert!(!scope.contains_key(""));
}

#[test]
fn BcovDebug__AFunctionCalledOutsideARunShowsItsOwnVariablesOnly() {
    // A host may call a declared function with no script running, so there are no globals to show.
    let (stops, options) = recording();
    let mut e = prepare("function f(x) = x + 1;", options);
    let f = function_reference("f", e.ctx.scope, &e.ctx.scopes.borrow()).unwrap();
    let r = e.ev.call_closure(&f, vec![(Some("x".into()), num(2.0))], &e.ctx, &expr_src("f(2)")).unwrap();
    assert_eq!(fmt_value(&r), "3");
    let stops = stops.take();
    let frames = &stops.last().expect("no stop").frames;
    assert_eq!(frames.len(), 2);
    assert_eq!(fmt_value(&frames[0].local_scope["x"]), "2");
    assert!(frames[0].outer_scope.is_empty());
}

#[test]
fn BcovDebug__AForcedStopIsNeverTakenForItsStatementsOwn() {
    // A call's stop is dropped on the line its statement stopped on, unless it is forced.
    let (stops, options) = recording();
    let mut e = prepare("cube(1);", options);
    e.ev.check_debug(&e.ast[0], &e.ctx, false, false, false).unwrap();
    e.ev.check_debug(&e.ast[0], &e.ctx, false, false, true).unwrap();
    assert_eq!(stops.borrow().len(), 1);
    e.ev.check_debug(&e.ast[0], &e.ctx, true, false, true).unwrap();
    assert_eq!(stops.borrow().len(), 2);
}

#[test]
fn BcovDebug__AnErrorBeforeAnythingRanHasAnEmptyFrame() {
    let frames = Rc::new(RefCell::new(vec![]));
    let to = frames.clone();
    let mut options = EvalOptions::default();
    options.hooks.error_break = Some(Rc::new(move |s| *to.borrow_mut() = (s.frames)()));
    let mut e = prepare("cube(1);", options);
    assert_eq!(e.ev.error("too early", &e.ast[0]).to_string(), "ERROR: too early in file <string>, line 1");
    assert_eq!(frames.borrow().len(), 1);
    assert!(frames.borrow()[0].locals.is_empty());
}

// -- the profile's tree of calls --

/// "name@file x calls(callees)" for what `at` calls, the file being "lib" or "main".
fn tree_of(r: &ProfileResult, at: usize) -> String {
    let one = |c: &usize| {
        let n = &r.paths[*c];
        let file = if n.call_origin.ends_with("lib.scad") { "lib" } else { "main" };
        format!("{}@{file}x{}({})", n.name, n.call_count, tree_of(r, *c))
    };
    r.paths[at].children.iter().map(one).collect()
}
fn profile_tree(lib: &str, code: &str) -> String {
    let dir = Dir::new();
    let lib = dir.write("lib.scad", lib);
    let path = dir.write("prof.scad", &format!("use <{lib}>\n{code}"));
    let options = EvalOptions { profiling: true, ..Default::default() };
    let mut run = FileRun::new(&get_ast_from_file(&path, false, true).unwrap(), &path, options);
    run.run(false);
    tree_of(run.ev.profile_result.as_ref().unwrap(), 0)
}

#[test]
fn BcovProfile__CallsOfOneNameFromTwoFilesAreTwoNodes() {
    // wrap() calls leaf() itself, then runs the leaf() the script gave it.
    assert_eq!(
        profile_tree("module leaf() cube(1);\nmodule wrap() { leaf(); children(); }\n", "wrap() leaf();\n"),
        "wrap@mainx1(leaf@libx1()leaf@mainx1())"
    );
}

#[test]
fn BcovProfile__ACallInsideOneOfTheSameNameFromAnotherFileIsNotRecursion() {
    assert_eq!(
        profile_tree("module leaf() children();\nmodule both() leaf() children();\n", "both() leaf() cube(1);\n"),
        "both@mainx1(leaf@libx1(leaf@mainx1()))"
    );
}

// -- coverage --

#[test]
fn BcovCoverage__AModifiedStatementCountsOnceWithWhatItHolds() {
    for (code, statements, hit) in [
        ("#cube(1);", 1, 1),
        ("#%cube(1);", 1, 1),
        ("#for (i = [0:1]) cube(1);", 2, 2),
        ("#intersection_for (i = [0:1]) cube(1);", 2, 2),
        ("#let (a = 1) cube(a);", 2, 2),
        ("#echo(\"x\") cube(1);", 2, 2),
        ("#assert(true) cube(1);", 2, 2),
        ("#if (true) cube(1);", 2, 2),
        ("#if (false) cube(1);", 2, 1),
        ("#if (true) cube(1); else sphere(1);", 3, 2),
    ] {
        let total = cover(code).total;
        assert_eq!((total.statements, total.statements_hit), (statements, hit), "{code}");
    }
}

#[test]
fn BcovCoverage__OnlyTheFirstStatementOfAnArmStandsForTheArm() {
    let total = cover("if (true) { cube(1); sphere(1); } else { cube(2); sphere(2); }").total;
    assert_eq!((total.statements, total.branches, total.branches_hit), (5, 2, 1));
}

#[test]
fn BcovCoverage__ACallThroughAnObjectIsAStatementLikeAnyOther() {
    let total = cover("module w() cube(1);\na = object(m = module_ref(\"w\"));\na.m();\n").total;
    // The assignment, the call, and cube(1).
    assert_eq!((total.statements, total.statements_hit, total.bodies_hit), (3, 3, 1));
}

#[test]
fn BcovCoverage__AFileParsedTwiceIsCountedOnceWithItsHitsAdded() {
    let parse = || get_ast_from_string("a = 1;\nif (a > 0) cube(a);\n", false, "f.scad").unwrap();
    let (one, two) = (parse(), parse());
    let mut recorder = CoverageRecorder::default();
    recorder.hit(&one[0]);
    recorder.hit(&two[0]);
    let r = build_coverage_result(&[one, two].concat(), &[], &recorder);
    let spans: Vec<_> = r.spans.iter().map(|s| (s.hits, s.arm)).collect();
    // The assignment, the if, and cube(), which is the if's arm.
    assert_eq!(spans, [(2, false), (0, false), (0, true)]);
    assert_eq!(r.total.statements, 3);
}

#[test]
fn BcovCoverage__ATreeNothingRanInHasNoHits() {
    let r = build_coverage_result(&parse_src("a = 1; cube(a);"), &[], &CoverageRecorder::default());
    assert_eq!((r.total.statements, r.total.statements_hit), (2, 0));
}

#[test]
fn BcovCoverage__AFileWithNoneOfAKindIsFullyCoveredInIt() {
    let none = CoverageFileSummary::default();
    let percents = [none.percent(), none.statement_percent(), none.branch_percent(), none.body_percent()];
    assert_eq!(percents, [100.0; 4]);
}
