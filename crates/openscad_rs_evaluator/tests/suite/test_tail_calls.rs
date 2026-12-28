use crate::common::*;

// Tail-call optimization (TCO) and call-depth tests. Both the VM's tail
// hops and its explicit frame stack (see bytecode_vm.cpp's driveVm) keep
// deep recursion off the native C++ stack; evalUserFunctionCore's own depth
// guard (evaluator.hpp) turns whatever native recursion remains into a
// controlled EvalError.


#[test]
fn TailCalls__DeepSelfTailRecursionDoesNotOverflowTheNativeStack() {
    // n*(n+1)/2 via an accumulator-style tail call -- the recursive call
    // IS the ternary's whole false-branch, a genuine tail position. Before
    // this trampoline existed, this depth reliably segfaulted (real C++
    // recursion, ~5-6 native frames
    // per OpenSCAD-level call).
    let script = "function sum(n, acc=0) = n == 0 ? acc : sum(n - 1, acc + n);\necho(sum(200000));";
    // n*(n+1)/2 = 20000100000 -- OpenSCAD's own number formatting switches
    // to scientific notation past a magnitude threshold, matching every
    // other echo-format test in this suite.
    assert_eq!(run_capturing_echo(script), "ECHO: 2.00001e+10");
}

#[test]
fn TailCalls__MutualTailRecursionAtDepthDoesNotOverflowTheNativeStack() {
    let script = "function is_even(n) = n == 0 ? true : is_odd(n - 1);\nfunction is_odd(n) = n == 0 ? false : is_even(n - 1);\necho(is_even(100000));";
    assert_eq!(run_capturing_echo(script), "ECHO: true");
}

#[test]
fn TailCalls__ClosureNestedTailCallFallsBackToRealRecursionAndStillResolves() {
    // g's own tail call is lexically nested inside make's body -- a
    // closure over `x`. The VM's tail call does not reuse the frame for
    // this hop (callCtxFor's usedChildCtx==true, so isolatedCallCtxFor
    // refuses). This script once came back "undef" instead of 15 through
    // an EvalContext lifetime bug.
    let script = "function make(x) = let(g = function(y) y + x) g(5);\necho(make(10));";
    assert_eq!(run_capturing_echo(script), "ECHO: 15");
}

#[test]
fn TailCalls__LetLetLetChainWithinOneTailStepKeepsEveryLevelReadable() {
    // Multiple LetOp unwraps within ONE logical call's own tail-position
    // chain, each opening a new (non-isolated) trail level -- regression
    // test for the "reused ctx variable destroys an ancestor level's
    // shared_ptr, popping bindings a later step still needs" bug fixed
    // alongside the original tail-call trampoline. Every let()-bound name must stay readable by the
    // final body expression regardless of how many Let unwraps preceded it.
    let script = "function f() = let(a = 1) let(b = 2) let(c = 3) a + b + c;\necho(f());";
    assert_eq!(run_capturing_echo(script), "ECHO: 6");
}

#[test]
fn TailCalls__DollarVarSetEarlyInATailChainStaysVisibleManyHopsLater() {
    // $-vars stay dynamically scoped THROUGH an isolated call (callCtx()'s
    // dyn uses isolate=false, unlike let_'s isolate=true) -- a $fn set via
    // let() before a long tail-recursive chain begins must still resolve
    // deep inside it. This is exactly the property the "keep every
    // EvalContext alive for the whole trampoline run" fix (as opposed to
    // dropping earlier levels at each isolated-call boundary) protects.
    let script = "function depth(n) = n == 0 ? $fn : depth(n - 1);\necho(let($fn = 77) depth(50000));";
    assert_eq!(run_capturing_echo(script), "ECHO: 77");
}

#[test]
fn TailCalls__DollarParameterThreadsThroughCompiledTailRecursion() {
    // $fn declared as its own PARAMETER (not just read as an ambient dyn
    // var, unlike the test above) rebinds via childCtx.dyn at every tail
    // hop -- compileFunctionLike no longer bails on a $-prefixed parameter
    // (see its own doc comment, bytecode_compiler.cpp). No tail-call-
    // specific hazard: every hop's bindCompiledArgs call is identical to
    // what a genuine non-tail call already does, and dyn already threads
    // correctly across hops (proved by the test above).
    let script =
        "function sum_with_fn($fn, n, acc=0) = n == 0 ? $fn + acc : sum_with_fn($fn, n - 1, acc + n);\necho(sum_with_fn(1000, 50000));";
    assert_eq!(run_capturing_echo(script), "ECHO: 1.25003e+9");
}

#[test]
fn TailCalls__NonTailRecursionIsUnaffectedByTheTrampoline() {
    // `n * fact(n-1)` is NOT a tail position -- the multiply happens after
    // the recursive call returns -- so this must keep working exactly as
    // it always has, via genuine (bounded-depth) recursion. Matches real
    // upstream OpenSCAD's own identical limitation for the identical
    // reason (simplify_function_body's `else` branch is a real recursive
    // evaluate() call too).
    let script = "function fact(n) = n <= 1 ? 1 : n * fact(n - 1);\necho(fact(10));";
    assert_eq!(run_capturing_echo(script), "ECHO: 3.6288e+6");
}

#[test]
fn TailCalls__InfiniteTailRecursionHitsTheIterationCapInsteadOfHanging() {
    let mut ev = Evaluator::default();
    let ast = parse_src("function loop(n) = loop(n + 1);\nresult = loop(0);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    // Mirrors upstream's own 1,000,000-iteration RecursionException cap
    // (Expression.cc) -- a tail-recursive function with no base case must
    // eventually fail with a controlled error, not hang or silently loop
    // forever in O(1) stack space.
    assert!(ev.resolve_tree(&ast, &ctx).is_err());
}

#[test]
fn TailCalls__InfiniteTailRecursionErrorMentionsTheFunctionName() {
    let mut ev = Evaluator::default();
    let ast = parse_src("function loop(n) = loop(n + 1);\nresult = loop(0);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let e = ev.resolve_tree(&ast, &ctx).err().unwrap();
    assert!(e.message().contains("loop"));
    assert!(e.message().contains("Recursion detected"));
}

#[test]
fn TailCalls__InfiniteTailRecursionHitsTheCapInBoundedWallTime() {
    // Regression tripwire for issue #50: the tail-call trampoline's own
    // `chain` (every hop's EvalContext, kept alive for $-var ancestry)
    // used to rely on std::vector<EvalContext>'s
    // OWN destructor to tear itself down, whose element-destruction order
    // is unspecified by the standard. libstdc++ (GCC) and, per CI evidence,
    // MSVC destroy front-to-back -- the adversarial order for
    // ScopeTrailStorage::popLevel's "scan from the back" optimization
    // (its own doc comment), turning an intended O(N) teardown into a
    // real, measured O(N^2): the exact same 1,000,000-iteration script
    // below took 25-50+ minutes on GCC/MSVC CI runners before the fix
    // (an explicit back-to-front teardown, immune to the underlying
    // vector's own unspecified order), vs ~1s on Clang/libc++ throughout.
    // ponytail: generous fixed ceiling, not a strict perf target -- trips
    // only on a real regression (this exact O(N^2) reintroduced), not
    // machine noise; raise if a slower CI runner ever needs it.
    let mut ev = Evaluator::default();
    let ast = parse_src("function loop(n) = loop(n + 1);\nresult = loop(0);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let start = std::time::Instant::now();
    assert!(ev.resolve_tree(&ast, &ctx).is_err());
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    let k_ceiling_ms = 30000.0;
    assert!(ms < k_ceiling_ms);
}

#[test]
fn TailCalls__ErrorThrownDeepInATailChainProducesABoundedTrace() {
    let mut ev = Evaluator::default();
    // assert() past n==0 always fails -- the error fires after a real tail
    // chain of several thousand hops. Since the trampoline mutates ONE
    // CallStackFrame in place per hop (never pushes), the resulting TRACE
    // must stay small regardless of how deep the chain was -- proportional
    // to actual C++/module call nesting (here: none), not to the number of
    // tail-call iterations that happened before the error.
    let ast = parse_src("function f(n) = n == 0 ? assert(false, \"boom\") 0 : f(n - 1);\nresult = f(5000);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let e = ev.resolve_tree(&ast, &ctx).err().unwrap();
    let msg = e.message().to_string();
    let count = msg.matches("TRACE:").count();
    assert!(count <= 2);
}

#[test]
fn TailCalls__TailRecursiveProfilingCallCountIsAccuratePerSite() {
    let mut ev = Evaluator::new(EvalOptions { profiling: true, ..Default::default() });
    let ast = parse_src("function is_even(n) = n == 0 ? true : is_odd(n - 1);\nfunction is_odd(n) = n == 0 ? false : is_even(n - 1);\nresult = is_even(200);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();

    let result = ev.profile_result.as_ref().unwrap();
    // Every hop through the tail chain is a DIFFERENT call site
    // (is_even's own call to is_odd, and vice versa) -- profileRecordTailHop
    // must bump each site's callCount even though only ONE real
    // profileEnter/profileExit bracket (the outermost is_even(200) call)
    // ever runs. Sequence: is_even(200), is_odd(199), is_even(198), ...,
    // is_even(0) -- n=200,198,...,0 is 101 is_even invocations (the
    // initial outer call plus 100 recursive hops back into it), n=199,
    // 197,...,1 is 100 is_odd invocations.
    let (mut is_odd_calls, mut is_even_calls) = (0, 0);
    for s in &result.call_sites {
        if s.kind != "function" { continue; }
        if s.name == "is_odd" { is_odd_calls += s.call_count; }
        if s.name == "is_even" { is_even_calls += s.call_count; }
    }
    assert_eq!(is_odd_calls, 100);
    assert_eq!(is_even_calls, 101);
}

#[test]
fn TailCalls__DeepNonTailRecursionUnderVmDoesNotHitTheNativeDepthGuard() {
    // This is exactly the
    // case the explicit frame-stack VM (see bytecode_vm.cpp's driveVm)
    // exists to fix: a NON-tail call between two compiled chunks
    // (Op::CallFn, via pushBracketedCallFrame) no longer makes a genuine
    // native C++ call -- it's pushed onto vmCallStack_ and serviced by
    // driveVm's own loop instead, so kMaxUserCallDepth (50, a NATIVE
    // stack margin -- see its own doc comment) no longer applies here at
    // all (enterUserCall's skipDepthGuard=true, set only by
    // pushBracketedCallFrame). f(500) now succeeds where it used to throw
    // -- the direct, measurable proof the redesign works, not just "no
    // regression." Bounded only by the new, much larger
    // kMaxVmCallStackDepth (1,000,000, a memory/runaway guard, not a
    // stack-safety one).
    let mut ev = Evaluator::default();
    let ast = parse_src("function f(n) = n <= 0 ? 0 : 1 + f(n - 1);\necho(f(500));");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.resolve_tree(&ast, &ctx).unwrap();
}

#[test]
fn TailCalls__DeepNonTailRecursionUnderVmSucceedsWellPastTheOldNativeLimit() {
    // 10,000 is two orders of magnitude past the old native-stack-bound
    // kMaxUserCallDepth=50 -- the explicit-stack VM (vmCallStack_, heap-
    // allocated) has no trouble with it.
    let script = "function f(n) = n <= 0 ? 0 : 1 + f(n - 1);\necho(f(10000));";
    assert_eq!(run_capturing_echo(script), "ECHO: 10000");
}

#[test]
fn TailCalls__DeepNonTailRecursionThrowingPartwayUnwindsCleanly() {
    // An assert() partway down a long NON-tail compiled call chain throws
    // through N pushed, bracketed VmFrames -- driveVm's own outer
    // try/catch (teardownVmCallStackDownTo) must walk vmCallStack_ back
    // to the floor, releasing every VmFrame to the pool and closing out
    // every callStack_/profiling bracket WITHOUT firing returnHook,
    // exactly mirroring the pre-redesign per-frame native unwind. Proven
    // not by inspecting internals directly but by running a second,
    // unrelated script on the SAME Evaluator afterward -- if any frame,
    // pool slot, or callStack_ entry leaked, this second run would either
    // crash, wrongly inherit stale state, or the pool would be visibly
    // exhausted/corrupted.
    let mut ev = Evaluator::default();
    let ast = parse_src("function f(n) = n <= 0 ? assert(false, \"boom\") : 1 + f(n - 1);\necho(f(5000));");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    assert!(ev.resolve_tree(&ast, &ctx).is_err());

    let ast2 = parse_src("function g(n) = n <= 0 ? 0 : 1 + g(n - 1);\necho(g(2000));");
    let scope2 = build_scopes(&ast2);
    let ctx2 = EvalContext::make_root(&scope2);
    ev.resolve_tree(&ast2, &ctx2).unwrap();
}

#[test]
fn TailCalls__DollarVarSetEarlyInANonTailCompiledChainStaysVisibleManyLevelsDeep() {
    // The ctxChain analog of DollarVarSetEarlyInATailChainStaysVisible
    // ManyHopsLater above, but for a NON-tail chain -- each level is a
    // genuine pushBracketedCallFrame push (its own VmFrame, its own
    // ctxChain entry), not a tail hop mutating one frame in place. $probe
    // (dyn, isolate=false) must still resolve 2000 real pushes deep.
    let script = "function depth(n) = n <= 0 ? $probe : 1 + depth(n - 1);\necho(let($probe = 77) depth(2000));";
    assert_eq!(run_capturing_echo(script), "ECHO: 2077");
}

#[test]
fn TailCalls__CollatzStepsRecursesFromBothTernaryBranchesCompiled() {
    let script =
        "function collatz_steps(n, steps=0) = n == 1 ? steps : (n % 2 == 0 ? collatz_steps(n / 2, steps + 1) : collatz_steps(3 * n + 1, steps + 1));\nlengths = [for (i = [1:10000]) collatz_steps(i)];\necho(max(lengths));";
    assert_eq!(run_capturing_echo(script), "ECHO: 261");
}

#[test]
fn TailCalls__ShallowNonTailRecursionStillWorksUnderTheDepthGuard() {
    // The guard must not fire for perfectly ordinary, shallow non-tail
    // recursion -- the overwhelmingly common real-world shape (a handful
    // to a few dozen levels, e.g. walking a small nested data structure).
    let script = "function fact(n) = n <= 1 ? 1 : n * fact(n - 1);\necho(fact(10));";
    assert_eq!(run_capturing_echo(script), "ECHO: 3.6288e+6");
}

// Building a list at either end, by concat() or by `each`, in both
// execution paths: correct elements, and linear (quadratic took ~90 s at
// this size for the prepending forms before listPrepend).
#[test]
fn TailCalls__AccumulatorListsGrowLinearlyAtEitherEnd() {
    let forms = [
        ("concat(acc, [i])", true), ("[each acc, i]", true), ("concat([i], acc)", false), ("[i, each acc]", false)];
    for (form, appends) in forms {
        let script =
            format!("function f(i, acc) = i == 200000 ? acc : f(i + 1, {form});\nr = f(0, []);\necho(len(r), r[0], r[199999]);");
        let start = std::time::Instant::now();
        let want = if appends { "ECHO: 200000, 0, 199999" } else { "ECHO: 200000, 199999, 0" };
        assert_eq!(run_capturing_echo(&script), want);
        let ms =
            start.elapsed().as_secs_f64() * 1000.0;
        assert!(ms < 15000.0);
    }
}

#[test]
fn TailCalls__ListsPrependedToTheSameListDoNotSeeEachOther() {
    let script = "function f(i, acc) = i == 20 ? acc : f(i + 1, [i, each acc]);\na = f(0, []);\nb = concat([100], a);\nc = [200, each a];\nd = concat(a, [300]);\necho(b[0], c[0], d[0], d[20], len(a), a[0], b[1], c[1]);";
    assert_eq!(run_capturing_echo(script), "ECHO: 100, 200, 19, 300, 20, 19, 19, 19");
}

// Each read walked up through every call still running: half a minute here, and hours for a runaway
// recursion before its error.
#[test]
fn TailCalls__ReadingADollarVariableTakesNoLongerInADeepRecursion() {
    let script = "$x = 1;
        function tail(n, d = $x) = n == 0 ? d : tail(n - 1);
        function deep(n) = n == 0 ? 0 : $x + deep(n - 1);
        echo(tail(200000), deep(100000));";
    let start = std::time::Instant::now();
    assert_eq!(run_capturing_echo(script), "ECHO: 1, 100000");
    assert!(start.elapsed().as_secs() < 8);
}
