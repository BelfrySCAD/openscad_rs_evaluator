//! Where a debugger is asked, what it sees there and what it can change.

use crate::common::*;
use crate::test_use::{Dir, FileRun};
use openscad_rs_evaluator::debug_hooks::*;
use openscad_rs_parser::get_ast_from_file;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

type Hook = dyn Fn(&DebugStop) -> DebugAction;
fn with_hook(hook: impl Fn(&DebugStop) -> DebugAction + 'static) -> EvalOptions {
    let debug: Rc<Hook> = Rc::new(hook);
    EvalOptions { hooks: DebugHooks { debug: Some(debug), ..Default::default() }, ..Default::default() }
}
fn evaluate(e: &mut Evaluated) -> EvalResult<()> {
    e.bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true)?;
    Ok(())
}
fn run(code: &str, options: EvalOptions) -> (Evaluated, EvalResult<()>) {
    let mut e = prepare(code, options);
    let r = evaluate(&mut e);
    (e, r)
}
fn set(name: &str, value: f64) -> DebugAction {
    DebugAction { stop: false, mods: Vars::from([(name.into(), num(value))]) }
}
/// A list that a hook can add to.
fn shared<T>() -> (Rc<RefCell<Vec<T>>>, Rc<RefCell<Vec<T>>>) {
    let all = Rc::new(RefCell::new(vec![]));
    (all.clone(), all)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Stop {
    line: i32,
    expr_level: bool,
    forced: bool,
}
fn at(line: i32) -> Stop {
    Stop { line, expr_level: false, forced: false }
}
/// Within an expression, or where a branch or loop body begins. Debuggers do not pause there.
fn within(line: i32) -> Stop {
    Stop { line, expr_level: true, forced: false }
}
fn record_stops(code: &str) -> Vec<Stop> {
    let (stops, to) = shared();
    let options = with_hook(move |s| {
        to.borrow_mut().push(Stop { line: s.line, expr_level: s.expr_level, forced: s.forced });
        DebugAction::default()
    });
    run(code, options).1.unwrap();
    stops.take()
}
/// Those at a statement, where stepping pauses.
fn stmt_stops(stops: &[Stop]) -> Vec<Stop> {
    stops.iter().filter(|s| !s.expr_level).copied().collect()
}
fn stops_on_lines(stops: &[Stop], lines: &[i32]) -> Vec<Stop> {
    stops.iter().filter(|s| lines.contains(&s.line)).copied().collect()
}
fn count_on_line(stops: &[Stop], line: i32) -> usize {
    stops.iter().filter(|s| s.line == line).count()
}

#[test]
fn DebugHooks__StopAbortsEvaluation() {
    let options = with_hook(|s| DebugAction { stop: s.line == 2, ..Default::default() });
    assert!(run("cube(1);\nsphere(r=1,$fn=8);", options).1.is_err());
}

#[test]
fn DebugHooks__ModsOverrideVariableForThatScope() {
    let options = with_hook(|s| if s.line == 2 { set("width", 2.0) } else { DebugAction::default() });
    let (e, r) = run("width = 10;\ncube([width, width, width]);", options);
    r.unwrap();
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    let bbox = e.bodies[0].body.as_ref().unwrap().bounding_box();
    assert_near!(bbox.max.x, 2.0, 1e-9);
}

#[test]
fn DebugHooks__FiresInsideModuleBodyWithCorrectDepthAndLocals() {
    let (hits, to) = shared();
    let options = with_hook(move |s| {
        if s.line == 3 {
            let h = (s.frames)().first().and_then(|f| f.locals.get("h").cloned());
            to.borrow_mut().push((s.line, s.depth, h.map(|h| h.as_num().unwrap())));
        }
        DebugAction::default()
    });
    run("module bracket(w) {\n  h = w * 2;\n  cube([w, h, 3]);\n}\nbracket(10);", options).1.unwrap();
    let (line, depth, h) = *hits.borrow().last().unwrap();
    assert_eq!(line, 3);
    assert_eq!(depth, 1);
    assert!(h.is_some());
    assert_double_eq!(h.unwrap(), 20.0);
}

/// How often a run asked the hook: by breakpoint(), and otherwise.
fn calls(code: &str, prepare_run: impl Fn(&mut Evaluator)) -> (i32, i32) {
    let count = Rc::new(Cell::new((0, 0)));
    let to = count.clone();
    let options = with_hook(move |s| {
        let (forced, normal) = to.get();
        to.set(if s.forced { (forced + 1, normal) } else { (forced, normal + 1) });
        DebugAction::default()
    });
    let mut e = prepare(code, options);
    prepare_run(&mut e.ev);
    evaluate(&mut e).unwrap();
    count.get()
}

#[test]
fn DebugHooks__ForcedBreakpointFiresExactlyOnce() {
    let (forced, normal) = calls("cube(1);\nbreakpoint();\nsphere(r=1,$fn=8);", |_| {});
    assert_eq!(forced, 1);
    assert_eq!(normal, 3); // breakpoint() is a statement as well
}

#[test]
fn DebugHooks__BreakpointConditionFalseSkipsThePause() {
    assert_eq!(calls("breakpoint(false);", |_| {}).0, 0);
}

#[test]
fn DebugHooks__ErrorBreakFiresBeforeThrowingOnAssertFailure() {
    let (headers, to) = shared();
    let error_break: Option<Rc<dyn Fn(&ErrorStop)>> =
        Some(Rc::new(move |s| to.borrow_mut().push(s.header.to_string())));
    let options = EvalOptions { hooks: DebugHooks { error_break, ..Default::default() }, ..Default::default() };
    assert!(run("assert(false, \"boom\");", options).1.is_err());
    assert_eq!(headers.borrow().len(), 1);
    assert!(headers.borrow()[0].contains("boom"));
}

#[test]
fn DebugHooks__ReturnHookFiresForUserFunctionCallsWithCorrectValue() {
    let (returns, to) = shared();
    let on_return: Option<Rc<dyn Fn(&str, &Value, usize)>> =
        Some(Rc::new(move |name, v, _| to.borrow_mut().push((name.to_string(), v.as_num().unwrap()))));
    let options = EvalOptions { hooks: DebugHooks { on_return, ..Default::default() }, ..Default::default() };
    run("function sq(x) = x * x;\nresult = sq(6);", options).1.unwrap();
    let returns = returns.borrow();
    assert_eq!(returns.len(), 1);
    assert_eq!(returns[0].0, "sq");
    assert_double_eq!(returns[0].1, 36.0);
}

#[test]
fn DebugHooks__NoHooksInstalledMeansZeroOverheadCodePathStillWorks() {
    assert_eq!(eval_src("cube(2);").bodies.len(), 1);
}

// While a debugger waits for a breakpoint, its hook need not be asked at every statement.

const THREE_LINES: &str = "cube(1);\ntranslate([1,0,0]) sphere(r=1,$fn=8);\necho(\"x\");";
fn breakpoints(lines: &[i32]) -> Option<Breakpoints> {
    let lines: BTreeSet<i32> = lines.iter().copied().collect();
    Some(if lines.is_empty() { Breakpoints::new() } else { Breakpoints::from([("<string>".into(), lines)]) })
}
/// The lines where a run of `THREE_LINES` asked the hook.
fn fired_lines(prepare_run: impl Fn(&mut Evaluator)) -> Vec<i32> {
    let (lines, to) = shared();
    let options = with_hook(move |s| {
        to.borrow_mut().push(s.line);
        DebugAction::default()
    });
    let mut e = prepare(THREE_LINES, options);
    prepare_run(&mut e.ev);
    evaluate(&mut e).unwrap();
    lines.take()
}

#[test]
fn DebugHooks__FastContinueHookSkippableSkipsCheckpointsWithNoMatchingBreakpoint() {
    assert_eq!(fired_lines(|ev| ev.set_fast_continue(breakpoints(&[]), true, None)).len(), 0);
}

#[test]
fn DebugHooks__FastContinueHookSkippableStillFiresAtMatchingBreakpointLine() {
    // The translate and the sphere. [1,0,0] is compiled, which stops at statements only.
    assert_eq!(fired_lines(|ev| ev.set_fast_continue(breakpoints(&[2]), true, None)), [2, 2]);
}

#[test]
fn DebugHooks__FastContinueNotHookSkippableStillFiresEveryCheckpoint() {
    // As a step over or out needs it.
    assert_eq!(fired_lines(|ev| ev.set_fast_continue(breakpoints(&[]), false, None)).len(), 4);
}

#[test]
fn DebugHooks__FastContinueInterruptFlagForcesTheNextCheckpointThrough() {
    let flag = Arc::new(AtomicBool::new(true));
    let fired = fired_lines(|ev| {
        ev.set_fast_continue(breakpoints(&[]), true, None);
        ev.set_fast_continue_interrupt(Some(flag.clone()));
    });
    assert_eq!(fired, [1]); // the first takes the flag down
    assert!(!flag.load(Ordering::Relaxed));
}

#[test]
fn DebugHooks__ForcedBreakpointBuiltinAlwaysFiresEvenInHookSkippableMode() {
    let code = "cube(1);\nbreakpoint();\nsphere(r=1,$fn=8);";
    let (forced, normal) = calls(code, |ev| ev.set_fast_continue(breakpoints(&[]), true, None));
    assert_eq!(forced, 1);
    assert_eq!(normal, 0);
}

#[test]
fn DebugHooks__GetFrameDoesNotCrashWalkingACompiledCallerAboveAForcedInterpretedCallee() {
    let (counts, to) = shared();
    let options = with_hook(move |s| {
        if s.line == 1 && s.depth == 2 && !s.expr_level {
            to.borrow_mut().push((s.frames)().len());
            assert_eq!(s.call_stack.len(), 2);
        }
        DebugAction::default()
    });
    let code = "function heavy(n) = [for (i=[0:1:n-1]) i*i];\n\
                function stepped_over() = let(r = heavy(3)) len(r);\n\
                b = stepped_over();\n";
    let mut e = prepare(code, options);
    e.ev.set_fast_continue(breakpoints(&[1]), false, None);
    evaluate(&mut e).unwrap();
    let counts = counts.borrow();
    assert!(!counts.is_empty());
    for count in counts.iter() {
        assert_eq!(*count, counts[0]);
    }
    assert!(counts[0] > 0);
}

// Every stop of a run, as the Python evaluator, the first of its kind, made them.

#[test]
fn DebugHooksParity__ModularIfFiresExprLevelBranchEntryMarker() {
    assert_eq!(record_stops("if (true)\n  echo(\"yes\");\n"), [at(1), within(2), at(2)]);
}

#[test]
fn DebugHooksParity__ModularIfElseMarksWhicheverBranchWasChosen() {
    let stops = record_stops("if (false)\n  echo(\"yes\");\nelse\n  echo(\"no\");\n");
    assert_eq!(stops, [at(1), within(4), at(4)]);
}

#[test]
fn DebugHooksParity__BreakpointStillForcesExactlyOnePauseAfterItsOwnStatementStop() {
    // Assignments run first.
    let forced = Stop { forced: true, ..at(2) };
    assert_eq!(record_stops("a = 1;\nbreakpoint();\nb = 2;\n"), [at(1), at(3), at(2), forced]);
}

#[test]
fn DebugHooksParity__ModularForStopsAtEachVariableBindingAndEachBodyEntry() {
    let stops = record_stops("for(\ni=[0:2],\nj=[0:1]\n)\necho(i*3+j);\n");
    assert_eq!(count_on_line(&stmt_stops(&stops), 2), 3);
    assert_eq!(count_on_line(&stmt_stops(&stops), 3), 6);
    assert_eq!(stops_on_lines(&stops, &[2, 3]), [at(2), at(3), at(3)].repeat(3));
    assert_eq!(stops.iter().filter(|s| **s == within(5)).count(), 6);
}

#[test]
fn DebugHooksParity__IntersectionForMarksBodyEntryOnlyNotEachBinding() {
    let stops = record_stops("intersection_for(\ni=[0:1]\n)\ncube(1);\n");
    assert_eq!(stops, [at(1), within(4), at(4), within(4), at(4)]);
}

#[test]
fn DebugHooksParity__LetBlockStopsAtEachAssignment() {
    assert_eq!(record_stops("let(a = 1, b = 2)\n  echo(a + b);\n"), [at(1), at(1), at(2)]);
}

#[test]
fn DebugHooksParity__EchoAndAssertExpressionFormsEachAddOneStatementStop() {
    assert_eq!(record_stops("a = echo(\"hi\") 42;\n"), [at(1), at(1)]);
    assert_eq!(record_stops("a = assert(true) 42;\n"), [at(1), at(1)]);
}

// A call on the line of its own statement is no stop of its own, or a breakpoint there would pause
// twice for one run of the line.
#[test]
fn DebugHooksParity__UserFunctionCallSiteStopsBeforeDescendingIntoTheCallee() {
    assert_eq!(record_stops("function double(x) = x * 2;\na = double(5);\n"), [at(2), at(1)]);
}

#[test]
fn DebugHooksParity__FunctionLiteralCallSiteAlsoStops() {
    assert_eq!(record_stops("f = function(x) x * 2;\na = f(5);\n"), [at(1), at(2), at(1)]);
}

#[test]
fn DebugHooksParity__CallSiteOnItsOwnLineStillStops() {
    let code = "function fx(x) = x*2;\na = [\n    for (i = [0:1])\n        fx(i)\n];\n";
    assert_eq!(count_on_line(&stmt_stops(&record_stops(code)), 4), 2);
}

// `children()` has no children of its own: a step into it aims at those it runs.
#[test]
fn DebugHooksChildren__ChildrenCallForwardsItsCallersChildrenAsStepTargets() {
    let code = "module framed(gap) {\n    children();\n}\nframed(20)\n    leaf();\nmodule leaf() { cube(1); }\n";
    let (seen, to) = shared();
    let options = with_hook(move |s| {
        if let Some(positions) = s.children_positions.filter(|_| !s.expr_level) {
            to.borrow_mut().push((s.line, positions.to_vec()));
        }
        DebugAction::default()
    });
    run(code, options).1.unwrap();
    let mut found = false;
    for (_, positions) in seen.borrow().iter().filter(|s| s.0 == 2) {
        found = true;
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0].1, 5);
    }
    assert!(found);
}

#[test]
fn DebugHooksParity__ModifierAndItsWrappedChildBothStop() {
    assert_eq!(record_stops("#cube(1);\n"), [at(1), at(1)]);
}

#[test]
fn DebugHooksParity__EnclosingCompiledFrameLocalsSurviveCtxChainGrowth() {
    let code = "module inner(b) { c = b; }\n\
                module mid(a) { translate([a,0,0]) inner(a); }\n\
                module top() { mid(7); }\n\
                top();\n";
    let saw_mid = Rc::new(Cell::new(false));
    let to = saw_mid.clone();
    let options = with_hook(move |s| {
        if !s.expr_level && s.line == 1 {
            for a in (s.frames)().iter().filter_map(|f| f.locals.get("a")) {
                to.set(true);
                assert_eq!(a.as_num().unwrap(), 7.0);
            }
        }
        DebugAction::default()
    });
    let mut e = prepare(code, options);
    e.ev.set_fast_continue(breakpoints(&[1]), false, None);
    e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    assert!(saw_mid.get());
}

// Compiled code stops at statements, and once for each time it comes to a line.

struct VmStop {
    line: i32,
    depth: usize,
    /// Of the running call, without the $ ones.
    locals: BTreeMap<String, String>,
}
fn record_vm_stops(code: &str) -> Vec<VmStop> {
    let (stops, to) = shared();
    let options = with_hook(move |s| {
        if !s.expr_level {
            let scope = &(s.frames)()[0].local_scope;
            let named = scope.iter().filter(|(k, _)| !k.starts_with('$'));
            let locals = named.map(|(k, v)| (k.to_string(), fmt_value(v))).collect();
            to.borrow_mut().push(VmStop { line: s.line, depth: s.depth, locals });
        }
        DebugAction::default()
    });
    run(code, options).1.unwrap();
    stops.take()
}
fn line_at_depth(code: &str) -> String {
    record_vm_stops(code).iter().map(|s| format!("{}@{} ", s.line, s.depth)).collect()
}

#[test]
fn DebugHooksVm__StopsOncePerVisitToALine() {
    assert_eq!(
        line_at_depth(
            "function f(n) =\n  n <= 0\n    ? 0\n    : let(m = n - 1)\n      f(m) + 1;\nx = f(2);\n"
        ),
        "6@0 2@1 4@1 5@1 2@2 4@2 5@2 2@3 "
    );
    // The `for` and the `if` both stop, each time round.
    assert_eq!(
        line_at_depth("a = [\n    for (i = [0:2])\n        if (i <= 1)\n            i * 10\n];\n"),
        "1@0 2@0 3@0 2@0 3@0 2@0 3@0 "
    );
    assert_eq!(line_at_depth("a = [for (i = 0; i < 3; i = i + 1) i];\n"), "1@0 1@0 1@0 1@0 ");
    // The call is on its statement's line.
    assert_eq!(line_at_depth("function d(x) = x * 2;\na = d(5);\n"), "2@0 1@1 ");
    assert_eq!(line_at_depth("if (true)\n  echo(\"yes\");\n"), "1@0 2@0 ");
    assert_eq!(line_at_depth("intersection_for(\ni=[0:1]\n)\ncube(1);\n"), "1@0 4@0 4@0 ");
    assert_eq!(line_at_depth("module foo() { cube(1); }\nfoo();\n"), "2@0 1@1 ");
    // What `*` turns off does not run.
    assert_eq!(line_at_depth("*\necho(1);\necho(2);\n"), "1@0 3@0 ");
}

#[test]
fn DebugHooksVm__ATernaryOnItsStatementsLineIsNotASecondStop() {
    assert_eq!(line_at_depth("a = 1;\nb = a > 0 ? 1 : 2;\ncube(b);\n"), "1@0 2@0 3@0 ");
    assert_eq!(line_at_depth("function f(x) = x;\nb = true ? false ? 1 : f(2) : 3;\n"), "2@0 1@1 ");
    assert_eq!(line_at_depth("b = true ? echo(\"hi\") 1 : 2;\n"), "1@0 ");
    // In arguments and a condition.
    assert_eq!(line_at_depth("cube(true ? 1 : 2);\nif (true ? true : false)\n  cube(1);\n"), "1@0 2@0 3@0 ");
    // On a line of its own it stops.
    assert_eq!(line_at_depth("b =\n  true\n    ? 1 : 2;\n"), "1@0 2@0 ");
    // Each time round a loop is one stop.
    let code = "module m() {\n  for (i = [0:2]) {\n    b = i > 0 ? 1 : 2;\n    cube(1);\n  }\n}\nm();\n";
    assert_eq!(line_at_depth(code), "7@0 2@1 2@1 3@1 4@1 2@1 3@1 4@1 2@1 3@1 4@1 ");
}

#[test]
fn DebugHooksVm__ALineReachedAgainStopsAgainWithATernaryOnIt() {
    // The loop comes back to its condition, on the statement's line.
    let code = "a = [for (i = 0; i > 2 ? false : true; i = i + 1)\n  i];\n";
    assert_eq!(line_at_depth(code), "1@0 1@0 1@0 1@0 1@0 ");
    let code = "function n() = 3;\na = [for (i = 0; i < n(); i = i + 1)\n  i];\n";
    assert_eq!(line_at_depth(code), "2@0 2@0 1@1 2@0 1@1 2@0 1@1 2@0 1@1 ");
    // Each call of a one-line function stops in it, whatever the last did.
    let code = "function f(n) = n > 0 ? [for (i = [0:n]) i] : 0;\nx = f(1);\ny = f(0);\n";
    assert_eq!(line_at_depth(code), "2@0 1@1 1@1 3@0 1@1 ");
    assert_eq!(line_at_depth("function f(n) = n > 0 ? 1 + f(n - 1) : 0;\nx = f(2);\n"), "2@0 1@1 1@2 1@3 ");
}

#[test]
fn DebugHooksVm__ShowsCompiledLocalsWhileTheyAreInScope() {
    let code = "function f(a, b) =\n  let(c = a + b)\n  [for (i = [0:1]) c * i][1];\nx = f(1, 2);\n";
    let stops = record_vm_stops(code);
    let locals = |all: &[(&str, &str)]| -> BTreeMap<String, String> {
        all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    };
    assert!(stops.len() >= 3);
    assert_eq!(stops[1].line, 2);
    assert_eq!(stops[1].locals, locals(&[("a", "1"), ("b", "2")]));
    assert_eq!(stops[2].line, 3);
    assert_eq!(stops[2].locals, locals(&[("a", "1"), ("b", "2"), ("c", "3"), ("i", "0")]));
}

// Once the parameter has its value, a variable of its default is gone.
#[test]
fn DebugHooksVm__ADefaultsOwnVariableIsNotALocalOfTheFunction() {
    let (frames, to) = shared();
    let options = with_hook(move |s| {
        if s.line == 1 {
            *to.borrow_mut() = (s.frames)();
        }
        DebugAction::default()
    });
    let code = "function g(q) = q;\nfunction f(b = let(t = 5) t + 1) =\n  let(c = b) g(c) + 1;\ny = f();\n";
    run(code, options).1.unwrap();
    let frames = frames.borrow();
    assert!(frames.len() >= 2);
    assert_eq!(fmt_value(&frames[1].locals["b"]), "6");
    assert_eq!(fmt_value(&frames[1].locals["c"]), "6");
    assert!(!frames[1].locals.contains_key("t"));
}

#[test]
fn DebugHooksVm__EditingACompiledLocalWhilePausedChangesTheResult() {
    let options = with_hook(|s| if s.line == 2 { set("c", 100.0) } else { DebugAction::default() });
    let (e, r) = run("function f(a) = let(c = a + 1)\n  c > 0 ? c * 2 : 0;\necho(f(1));\n", options);
    r.unwrap();
    assert_eq!(e.messages(), ["ECHO: 200"]);
}

#[test]
fn DebugHooks__ErrorAfterACallReturnsShowsTheCallersContext() {
    let (frames, to) = shared();
    let error_break: Option<Rc<dyn Fn(&ErrorStop)>> =
        Some(Rc::new(move |s| *to.borrow_mut() = (s.frames)()));
    let options = EvalOptions { hooks: DebugHooks { error_break, ..Default::default() }, ..Default::default() };
    let code = "top = 7;\n\
                g = function(inner) inner * 2;\n\
                module m() { blockvar = 3; children(); }\n\
                y = [for (i = [0:1]) g(i)];\n\
                m() cube(1);\n\
                assert(false, \"boom\");\n";
    assert!(run(code, options).1.is_err());
    let frames = frames.borrow();
    assert!(!frames.is_empty());
    assert!(frames[0].locals.contains_key("top"));
    assert!(!frames[0].locals.contains_key("inner"));
    assert!(!frames[0].locals.contains_key("blockvar"));
}

#[test]
fn Corners__ACallOnTheSameLineOfAnotherFileIsAPlaceOfItsOwn() {
    let dir = Dir::new();
    dir.write("lib.scad", "function f() = 1;\nmodule m(x = f()) { cube(x); }\n");
    let main = dir.write("main.scad", "use <lib.scad>\nm();\n");
    let (places, to) = shared();
    let options = with_hook(move |s| {
        to.borrow_mut().push((s.origin.ends_with("lib.scad"), s.line));
        DebugAction::default()
    });
    let ast = get_ast_from_file(&main, false, true).unwrap();
    FileRun::new(&ast, &main, options).run(true);
    let places = places.take();
    assert!(places.starts_with(&[(false, 2), (true, 2)]), "{places:?}");
}
