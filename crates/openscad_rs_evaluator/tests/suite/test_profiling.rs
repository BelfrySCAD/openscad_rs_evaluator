use crate::common::*;
use openscad_rs_evaluator::profile::*;

fn find_site<'a>(r: &'a ProfileResult, kind: &str, name: &str) -> Option<&'a CallSiteProfile> {
    r.call_sites.iter().find(|s| s.kind == kind && s.name == name)
}

/// Runs `code` with profiling on.
fn profile_src(code: &str) -> ProfileResult {
    let ast = parse_src(code);
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let mut ev = Evaluator::new(EvalOptions { profiling: true, ..Default::default() });
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    ev.profile_result.expect("a profile")
}

#[test]
fn Profiling__DisabledByDefaultLeavesProfileResultEmpty() {
    let mut ev = Evaluator::default(); // profiling=false by default
    let ast = parse_src("cube(1);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    assert!(ev.profile_result.is_none());
}

#[test]
fn Profiling__ArithmeticIdentityAlwaysHolds() {
    // resolveTime == sum(selfTime) + unattributedTime is an exact
    // arithmetic identity by construction (unattributedTime =
    // max(0, resolveTime - selfSum)), not a timing-dependent assertion --
    // verified regardless of how long the real evaluate() call actually
    // took. Mirrors the reference's own
    // test_self_times_plus_unattributed_equal_resolve_time.
    let r = profile_src("module m(n) { cube(n); } m(1); m(2); translate([1,0,0]) sphere(r=1,$fn=8);");
    let mut self_sum = 0.0;
    for s in &r.call_sites {
        self_sum += s.self_time;
    }
    assert!(r.unattributed_time >= 0.0);
    if self_sum <= r.resolve_time {
        assert_near!(self_sum + r.unattributed_time, r.resolve_time, 1e-9);
    } else {
        assert_double_eq!(r.unattributed_time, 0.0);
    }
}

#[test]
fn Profiling__RecursiveFunctionNotDoubleCounted() {
    let r = profile_src("function fact(n) = n <= 1 ? 1 : n * fact(n - 1);\nresult = fact(15);");
    // Two distinct call SITES for "fact" -- aggregation is per source
    // location, not per declaration (see CallSiteProfile's own doc
    // comment): the initial call at `result = fact(15)`'s line (1
    // invocation) and the recursive `fact(n - 1)` call inside the
    // function body's own line (14 invocations, for n=15 down to n=2 --
    // the n<=1 base case makes no further call). 1 + 14 = 15 total.
    let mut total_calls = 0;
    let mut recursive_site: Option<&CallSiteProfile> = None;
    for s in &r.call_sites {
        if s.kind == "function" && s.name == "fact" {
            total_calls += s.call_count;
            if s.call_count > 1 { recursive_site = Some(s); }
        }
    }
    assert_eq!(total_calls, 15);
    let recursive_site = recursive_site.unwrap();
    assert_eq!(recursive_site.call_count, 14);
    // The recursion guard must keep cumulative_time from ballooning past
    // total elapsed resolve time (each recursive re-entry's own elapsed
    // is already included in the outermost invocation's, via child-time
    // propagation) -- a real bug would multiply this well past resolveTime.
    assert!(recursive_site.cumulative_time <= r.resolve_time + 1e-6);
    assert!(recursive_site.self_time >= 0.0);
}

#[test]
fn Profiling__CallSiteAggregatesRepeatedInvocationsAtSameCallExpression() {
    let r = profile_src("module leaf() { cube(1); } for (i = [0:4]) leaf();");
    let site = find_site(&r, "module", "leaf");
    let site = site.unwrap();
    assert_eq!(site.call_count, 5); // [0:4] is 5 iterations, same AST call node re-executed
}

#[test]
fn Profiling__CallerNameReflectsEnclosingScope() {
    let r = profile_src("module inner() { cube(1); } module outer() { inner(); } outer();");
    let outer_site = find_site(&r, "module", "outer");
    let inner_site = find_site(&r, "module", "inner");
    let outer_site = outer_site.unwrap();
    let inner_site = inner_site.unwrap();
    assert_eq!(outer_site.caller_name, "<toplevel>");
    assert_eq!(inner_site.caller_name, "outer");
}

#[test]
fn Profiling__GenerateTimeAndTotalTimeAreNonNegative() {
    let r = profile_src("cube(2); sphere(r=1, $fn=16);");
    assert!(r.generate_time >= 0.0);
    assert!(r.resolve_time >= 0.0);
    assert_near!(r.total_time, r.resolve_time + r.generate_time, 1e-9);
}

// -- Calling-context tree (per-path attribution) ---------------------------

fn child_named<'a>(r: &'a ProfileResult, parent: &ProfilePathNode, name: &str) -> Option<&'a ProfilePathNode> {
    parent.children.iter().map(|i| &r.paths[*i as usize]).find(|n| n.name == name)
}

// The point of the tree: the same callee reached by two different callers
// gets two nodes with their own times, where callSites has one entry
// totalling both. Without that, a report can say "helper is expensive" but
// never "expensive *when called from here*".
#[test]
fn ProfilePaths__SameCalleeUnderTwoCallersGetsSeparateNodes() {
    let r = profile_src(
        // Depth stays under kMaxUserCallDepth (30) -- the native path
        // enforces it and only the VM may skip it, so a deeper fixture
        // passes with the VM on and dies with it off. The light/heavy
        // contrast comes from per-call work, not from depth.
        "function work(n) = n <= 0 ? 0 : work(n - 1) + len([for (i = [0:300]) i]);\nmodule light() { x = work(2); cube(1); }\nmodule heavy() { x = work(20); cube(1); }\nlight();\nheavy();\n");
    assert!(!(r.paths.is_empty()));
    let root = &r.paths[0];
    assert_eq!(root.name, "<toplevel>");

    let light = child_named(&r, root, "light");
    let heavy = child_named(&r, root, "heavy");
    let light = light.unwrap();
    let heavy = heavy.unwrap();

    let work_under_light = child_named(&r, light, "work");
    let work_under_heavy = child_named(&r, heavy, "work");
    let work_under_light = work_under_light.unwrap();
    let work_under_heavy = work_under_heavy.unwrap();
    // Two distinct nodes for the same callee -- the whole point.
    assert!(!std::ptr::eq(work_under_light, work_under_heavy));

    // ...and each carries its OWN attribution, which is the fact the
    // aggregated view cannot express at all.
    //
    // Asserted on call counts, not on elapsed time. The comparison here used
    // to be EXPECT_GT on cumulativeTime, and it was flaky: the ratio is
    // normally about 9x but was measured collapsing to 1.79x, and it failed
    // a macOS CI run outright. Wall-clock on a shared runner is not a thing
    // to assert an ordering on when an exact quantity is available.
    //
    // The recursion folds onto a child node (see RecursionFoldsOntoASingleNode),
    // and THAT is where the difference in work shows up: 2 recursive calls
    // under light against 20 under heavy. Exact.
    let folded_light = child_named(&r, work_under_light, "work");
    let folded_heavy = child_named(&r, work_under_heavy, "work");
    let folded_light = folded_light.unwrap();
    let folded_heavy = folded_heavy.unwrap();
    assert_eq!(folded_light.call_count, 2);
    assert_eq!(folded_heavy.call_count, 20);

    // Times are still recorded per path -- just not compared against each
    // other, since only their existence is deterministic.
    assert!(work_under_light.cumulative_time > 0.0);
    assert!(work_under_heavy.cumulative_time > 0.0);

    // The flat view still totals both, unchanged.
    let mut site_total = 0.0;
    for s in &r.call_sites {
        if s.name == "work" { site_total += s.cumulative_time; }
    }
    assert!(site_total > 0.0);
}

// Recursion folds onto one node instead of unrolling into a chain per
// level, or a 400-deep recursion would be 400 nodes.
#[test]
fn ProfilePaths__RecursionFoldsOntoASingleNode() {
    let r = profile_src(
        // 20, not 200: see SameCalleeUnderTwoCallersGetsSeparateNodes on
        // kMaxUserCallDepth. Folding is just as visible at this depth --
        // 20 levels still must not become 20 nodes.
        "function down(n) = n <= 0 ? 0 : down(n - 1) + 1;\nx = down(20);\ncube(x > 0 ? 1 : 2);\n");
    assert!(!(r.paths.is_empty()));
    let mut down_nodes = 0;
    for n in &r.paths {
        if n.name == "down" { down_nodes += 1; }
    }
    // One node for the outer call plus one for the folded recursive site --
    // emphatically not one per level.
    assert!(down_nodes <= 2);
    assert!(r.paths.len() < 20);
}

// A node's cumulative time must cover its subtree, or percentages in a
// report are meaningless.
//
// The fixture deliberately RECURSES THROUGH A MODULE CALL, because that is
// what broke the first implementation and what a simple non-recursive
// fixture cannot catch. Recursion makes every level fold onto the same
// node for the sites inside the recursive body (here the `translate` and
// its internal `_translate`), so those nodes are entered many times while
// the calls each level makes still attach as their children. Measuring
// cumulative per entry -- counting only the outermost, to avoid double-
// counting nested time -- made the node read SMALLER than its own
// subtree. On a real model a `_translate` showed 22.85ms with 90.09ms of
// children. Cumulative is derived from the subtree now, so this holds by
// construction.
#[test]
fn ProfilePaths__CumulativeTimeContainsChildrenEvenThroughRecursion() {
    let r = profile_src(
        // work() is called from inside a module that itself recurses, so
        // the two depths ADD -- kMaxUserCallDepth counts the whole native
        // stack, not one function's own levels.
        "function work(n) = n <= 0 ? 0 : work(n - 1) + len([for (i = [0:200]) i]);\nmodule step(n) {\n    x = work(8);\n    cube(1);\n    if (n > 0) translate([0, 0, 2]) step(n - 1);\n}\nmodule outer() { step(6); }\nouter();\n");
    assert!(!(r.paths.is_empty()));
    assert!(r.paths[0].cumulative_time > 0.0);

    let mut multi_entry = 0;
    for n in &r.paths {
        let mut child_sum = 0.0;
        for c in &n.children {
            child_sum += r.paths[*c as usize].cumulative_time;
        }
        assert!(child_sum <= n.cumulative_time + 1e-9);
        assert!(n.cumulative_time >= n.self_time - 1e-9);
        if n.call_count > 1 { multi_entry += 1; }
    }
    // Guard the fixture itself: if nothing folded, this test would pass
    // without ever exercising the case it exists for.
    assert!(multi_entry > 0);
}

// A call site reached by exactly one path must show the same total in both
// views.
//
// The two are computed differently -- the flat view measures elapsed time
// across a site's entries, the tree derives cumulative bottom-up from what
// is actually beneath each node -- so they agree only if the tree really
// contains the work. Folding a re-entered site onto a DISTANT ancestor
// broke that: the subtree's time was credited up there and every node in
// between lost it. On a BOSL2 attachment chain, restore() read 226ms in the
// flat view and 2.5ms in the tree for the same call site.
//
// Restricted to single-node sites deliberately. A site that nests within
// itself has a node per level now, and summing those double-counts, while
// the flat view is recursion-guarded and counts only the outermost -- so
// the two legitimately differ there and comparing them proves nothing.
#[test]
fn ProfilePaths__TreeAndFlatAgreeForASiteReachedOneWay() {
    let r = profile_src(
        // m()'s call site sits inside step(), which inner() re-enters, so
        // the second m() finds an m() already open ABOVE inner() and step().
        // That is the shape that used to fold across, stripping the work
        // below out of both of them. Anything simpler never folds and so
        // passes either way -- the first fixture written here did exactly
        // that and proved nothing.
        "function work(n) = n <= 0 ? 0 : work(n - 1) + len([for (i = [0:400]) i]);\nmodule leaf() { x = work(10); cube(1); }\nmodule m() { children(); }\nmodule step(n) { m() inner(n); }\nmodule inner(n) { if (n > 0) step(n - 1); else leaf(); }\nstep(2);\n");
    assert!(!(r.paths.is_empty()));

    let mut checked = 0;
    for site in &r.call_sites {
        let mut tree_total = 0.0;
        let mut nodes = 0;
        for n in &r.paths {
            if n.name == site.name && n.kind == site.kind
                && n.call_origin == site.call_origin && n.call_line == site.call_line
                && n.call_column == site.call_column {
                tree_total += n.cumulative_time;
                nodes += 1;
            }
        }
        if nodes != 1 { continue; }
        checked += 1;
        assert_near!(tree_total, site.cumulative_time, 1e-6);
    }
    assert!(checked > 2);
}

// Direct self-recursion still folds: the whole point of folding is that
// `f` calling `f` 400 deep is not 400 nodes.
#[test]
fn ProfilePaths__DirectSelfRecursionStillFolds() {
    let r = profile_src(
        "function down(n) = n <= 0 ? 0 : down(n - 1) + 1;\nx = down(20);\ncube(x >= 0 ? 1 : 2);\n");
    let mut down_nodes = 0;
    for n in &r.paths {
        if n.name == "down" { down_nodes += 1; }
    }
    assert!(down_nodes <= 2);
}

// The root accounts for essentially the whole resolve pass -- the gap is
// top-level work outside any user call, which is what unattributedTime is.
#[test]
fn ProfilePaths__RootCoversTheProfiledWork() {
    let r = profile_src(
        "module m() { cube(1); }\nm(); m(); m();\n");
    assert!(!(r.paths.is_empty()));
    assert!(r.paths[0].cumulative_time > 0.0);
    assert!(r.paths[0].cumulative_time <= r.resolve_time + 1e-9);
}

// Two calls to the same module on one line are two call sites. Without
// column in the key they aggregate into one entry whose times and call
// count belong to neither, and the tree shows one row where there are two.
#[test]
fn Profiling__TwoCallsOnOneLineAreSeparateCallSites() {
    let r = profile_src(
        "module m() { cube(1); }\nm(); m();\n");

    let mut columns = vec![];
    for s in &r.call_sites {
        if s.name == "m" {
            assert_eq!(s.call_line, 2);
            columns.push(s.call_column);
        }
    }
    assert_eq!(columns.len(), 2);
    assert_ne!(columns[0], columns[1]);

    let mut m_nodes = 0;
    for n in &r.paths {
        if n.name == "m" { m_nodes += 1; }
    }
    assert_eq!(m_nodes, 2);
}

// A module reached through children() is kind "child", not "module".
// Both shapes produce a foo->foo edge in the tree, but only one of them is
// recursion, and a profile that cannot tell them apart is misleading.
#[test]
fn Profiling__ChildForwardedCallIsKindChildNotModule() {
    let r = profile_src(
        "module recur(x) { cube(1); if (x < 3) recur(x + 1); }\nrecur(0);\nmodule wrap() { children(); }\nwrap() wrap() cube(1);\n");

    let (mut saw_recur, mut saw_child_wrap) = (false, false);
    for s in &r.call_sites {
        if s.name == "recur" {
            saw_recur = true;
            assert_eq!(s.kind, "module");
        }
        if s.name == "wrap" && s.kind == "child" { saw_child_wrap = true; }
    }
    assert!(saw_recur);
    assert!(saw_child_wrap);
}

// The flag is consumed on entry: a plain call sitting in the body of a
// module that was itself child-forwarded is an ordinary module call.
#[test]
fn Profiling__ChildKindDoesNotLeakIntoTheForwardedBody() {
    let r = profile_src(
        "module inner() { sphere(1); }\nmodule outer() { inner(); children(); }\nmodule wrap() { children(); }\nwrap() outer() cube(1);\n");

    let mut saw_inner = false;
    for s in &r.call_sites {
        if s.name == "inner" {
            saw_inner = true;
            assert_eq!(s.kind, "module");
        }
    }
    assert!(saw_inner);
}

// Profiling off must cost nothing and produce no tree.
#[test]
fn ProfilePaths__NoTreeWhenProfilingIsOff() {
    let mut ev = Evaluator::default();  // profiling off
    let ast = parse_src("module m() { cube(1); }\nm();");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    assert!(ev.profile_result.is_none());
}
