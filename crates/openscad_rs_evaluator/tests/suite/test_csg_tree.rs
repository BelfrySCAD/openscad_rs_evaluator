//! The tree a script resolves to, and what is generated from it.

use crate::common::*;

/// The first thing a script says.
fn first_message(code: &str) -> String {
    echoes(code).into_iter().next().unwrap_or_default()
}

// -- Tree shape -----------------------------------------------------------

#[test]
fn CsgTree__OneModularCallProducesOneTreeNode() {
    let e = eval_src("cube(1);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "cube");
    assert!(!e.tree[0].is_group);
    assert!(e.tree[0].children.is_empty());
}

#[test]
fn CsgTree__TransformNestsItsChildUnderneath() {
    let e = eval_src("translate([1,0,0]) cube(2);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "translate");
    assert_eq!(e.tree[0].children.len(), 1);
    assert_eq!(e.tree[0].children[0].kind, "cube");
}

#[test]
fn CsgTree__UnionNestsBothChildren() {
    let e = eval_src("union() { cube(1); translate([2,0,0]) cube(1); }");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "union");
    assert_eq!(e.tree[0].children.len(), 2);
    assert_eq!(e.tree[0].children[0].kind, "cube");
    assert_eq!(e.tree[0].children[1].kind, "translate");
}

// -- Generated geometry -----------------------------------------------------

#[test]
fn CsgTree__CubeDefaultSizeAndPosition() {
    let e = eval_src("cube(2);");
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().num_tri(), 12); // 2 triangles/face * 6 faces
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.min.x, 0.0);
    assert_double_eq!(bbox.max.x, 2.0);
}

#[test]
fn CsgTree__CubeCenteredStraddlesOrigin() {
    let e = eval_src("cube(2, center=true);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.min.x, -1.0);
    assert_double_eq!(bbox.max.x, 1.0);
}

#[test]
fn CsgTree__CubeNonUniformSizeVector() {
    let e = eval_src("cube([1,2,3]);");
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.max.x, 1.0);
    assert_double_eq!(bbox.max.y, 2.0);
    assert_double_eq!(bbox.max.z, 3.0);
}

#[test]
fn CsgTree__TranslateMovesTheCube() {
    // Phase 2's own exit-criterion fixture.
    let e = eval_src("translate([1,0,0]) cube(2);");
    assert_eq!(e.bodies.len(), 1);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.min.x, 1.0);
    assert_double_eq!(bbox.max.x, 3.0);
    assert_double_eq!(bbox.min.y, 0.0);
    assert_double_eq!(bbox.max.y, 2.0);
}

#[test]
fn CsgTree__UnionOfDisjointCubesMergesIntoOneBodyCoveringBoth() {
    let e = eval_src("union() { cube(2); translate([3,0,0]) cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_eq!(e.bodies[0].solid().num_tri(), 24); // disjoint, so no faces merge away
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.min.x, 0.0);
    assert_double_eq!(bbox.max.x, 5.0);
}

#[test]
fn CsgTree__UnionOfOverlappingCubesMergesVolumeCorrectly() {
    // Overlapping cubes: a real boolean union's volume is |A| + |B| -
    // |A ∩ B|, not |A| + |B| (which a naive concat/compose would give) --
    // the most reliable way to confirm this is a genuine Manifold boolean,
    // not just two solids placed side by side. Both cubes have volume 8;
    // A = [0,2]^3, B = [1,3]x[0,2]x[0,2], overlap = [1,2]x[0,2]x[0,2] = 4,
    // so the union should be 8+8-4 = 12.
    let e = eval_src("union() { cube(2); translate([1,0,0]) cube(2); }");
    assert_eq!(e.bodies.len(), 1);
    assert_near!(e.bodies[0].solid().volume(), 12.0, 1e-6);
    let bbox = e.bodies[0].solid().bounding_box();
    assert_double_eq!(bbox.min.x, 0.0);
    assert_double_eq!(bbox.max.x, 3.0);
}

// -- Provenance (id_to_node) --------------------------------------------

#[test]
fn CsgTree__TagGeneratedRecordsProvenanceForACube() {
    let e = eval_src("cube(1);");
    assert!(!e.ev.id_to_node.is_empty());
    for node in e.ev.id_to_node.values() {
        assert_eq!(node.kind(), NodeKind::ModularCall);
    }
}

// -- Not-yet-implemented builtins/ops fail loudly ----------------------------

#[test]
fn CsgTree__UnknownModuleWarnsAndContinues() {
    // Real OpenSCAD issues a WARNING for an unknown module name and simply
    // produces no geometry for that call, continuing to evaluate everything
    // else -- verified directly against the Python reference (returns 1
    // body for this exact script, no TRACE lines at top level since the
    // call stack is empty there). Previously this port threw and aborted
    // the whole evaluation instead.
    let e = eval_src("sphere_typo(1); cube(2);");
    let echoed = e.messages();
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "cube");
    assert_eq!(echoed.len(), 1);
    assert!(echoed[0].contains("WARNING: Ignoring unknown module 'sphere_typo'"));
}

#[test]
fn CsgTree__UnknownModuleInsideUserModuleWarnsWithTrace() {
    // Same fallback, but from inside an active user-module call -- TRACE
    // lines walk the call stack exactly like an error's would (verified
    // against the Python reference: "TRACE: call of 'm()'..." + "TRACE:
    // called by 'm'...").
    let e = eval_src("module m() { sphere_typo(1); } m(); cube(2);");
    let echoed = e.messages();
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "cube");
    assert_eq!(echoed.len(), 1);
    assert!(echoed[0].contains("WARNING: Ignoring unknown module 'sphere_typo'"));
    assert!(echoed[0].contains("TRACE: call of 'm()'"));
    assert!(echoed[0].contains("TRACE: called by 'm'"));
}

#[test]
fn CsgTree__HullNestsBothChildrenLikeUnion() {
    // hull() splices its children transparently, same tree shape as
    // union/difference/intersection -- see test_extrude_roof.cpp for its
    // actual geometric-correctness coverage (Phase 6).
    let e = eval_src("hull() { cube(2); cube(1); }");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "hull");
    assert_eq!(e.tree[0].children.len(), 2);
}

#[test]
fn CsgTree__LinearExtrudeNestsItsChildUnderneath() {
    let e = eval_src("linear_extrude(height=1) circle(1);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "linear_extrude");
    assert_eq!(e.tree[0].children.len(), 1);
    assert_eq!(e.tree[0].children[0].kind, "circle");
}

// -- CSGNode::treeDepth / Evaluator::kMaxCsgTreeDepth ----------------------
//
// A recursive user-module call that wraps only a SINGLE spliced child
// (spliceModuleChildren collapses it away, no extra
// CSGNode) can recurse arbitrarily deep (bounded only by kMaxUserCallDepth/
// kMaxVmCallStackDepth, the CALL-depth guards) without the resulting TREE
// ever getting any deeper. A recursive module that instead adds its OWN
// incremental geometry each level -- an ordinary "chain/spiral of shapes"
// pattern, not exotic -- makes each level's own splice see >1 child, so it
// gets wrapped in a synthetic "union" CSGNode instead of collapsing away,
// and the TREE genuinely grows one level per call. Before this guard, a
// long enough chain resolved fine (the call-depth guards don't bound tree
// depth at all) and then segfaulted the instant the resulting CSGNode
// tree -- built, never walked -- went out of scope: std::unique_ptr<
// CSGNode>'s own default recursive destructor is itself an un-guardable
// native-stack risk once such a tree exists at all, so this has to be
// caught DURING resolve, at tree-construction time, not by a later walk.

#[test]
fn CsgTree__BareModuleRecursionStaysTreeDepthOneRegardlessOfCallDepth() {
    // Splicing collapses every level away -- 16,000 calls deep (just under
    // kMaxModuleCallDepth), but the
    // FINAL tree is still just the one leaf cube. Proves the new guard
    // (kMaxCsgTreeDepth = 5000) doesn't false-positive on the shape Stage
    // 2's own deep-recursion tests already rely on.
    let e = eval_src("module recur(n) { if (n>0) recur(n-1); else cube(1); }\nrecur(16000);");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "cube");
    assert_eq!(e.tree[0].tree_depth, 1);
}

#[test]
fn CsgTree__IncrementalGeometryChainHitsTheDepthGuardCleanlyInsteadOfCrashing() {
    // Compiled module recursion is not capped at kMaxUserCallDepth (30), so
    // this tests THIS guard (kMaxCsgTreeDepth=5000).
    // Each level adds its own cube(0.1) alongside the recursive call, so
    // the tree grows one level per call -- 8000 is comfortably past
    // kMaxCsgTreeDepth (5000). Before this guard, a script shaped exactly
    // like this segfaulted (confirmed directly: resolveTree() itself
    // returned successfully and printed its own result; the crash was
    // purely from destroying the resulting tree afterward, generateTree()
    // never even reached).
    let error = eval_error("module recur(n) { if (n>0) { cube(0.1); recur(n-1); } else { cube(1); } }\nrecur(8000);");
    assert!(error.contains("Recursion too deep"));
}

/// Runs `f` on a thread with a stack of 256 KB.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(256 * 1024).spawn(f).unwrap().join().unwrap();
}

#[test]
fn CsgTree__AFullDepthTreeNeedsNoDeepNativeStack() {
    // Every walk over the tree (resolve, cache keys, generate, export_as and
    // profile_time checks, cache-hit touches, teardown) keeps its own heap
    // stack, so a tree at kMaxCsgTreeDepth runs in 256 KB. Recursive, these
    // walks took about 1 KB per level and crashed here.
    let src =
        "module m(n) { if (n > 0) translate([0, 0, 0.001]) m(n - 1); else cube(1); }\nexport_as(\"a\") profile_time(\"p\") m(4990);";
    on_small_stack(move || {
        assert_eq!(evaluate_src(src).bodies.len(), 1);
        let cache = Arc::new(ManifoldCache::new(0));
        assert_eq!(eval_src_with_cache(src, &cache).bodies.len(), 1);
        assert_eq!(eval_src_with_cache(src, &cache).bodies.len(), 1); // a cache hit
    });
}

#[test]
fn CsgTree__DeepNonTailChainErrorTraceStaysBoundedInsteadOfMegabytes() {
    // Same shape as IncrementalGeometryChainHitsTheDepthGuardCleanlyInstead
    // OfCrashing, above, but asserting on the TRACE itself: before
    // traceLines() (eval_error.cpp) bounded it, this exact error carried
    // one "TRACE:" pair per real (non-tail) call stack frame -- ~6000
    // lines, several megabytes, for a script that isn't doing anything
    // unusual by this session's own new standards (Stage 1/2 make exactly
    // this depth of real recursion routine). Checks the marker line
    // appears and the total TRACE-line count stays small regardless of
    // how deep the actual chain was.
    let msg = eval_error("module recur(n) { if (n>0) { cube(0.1); recur(n-1); } else { cube(1); } }\nrecur(8000);");
    assert!(msg.contains("TRACE: ... "));
    assert!(msg.contains(" more frames ..."));
    assert!(msg.matches("TRACE:").count() <= 41); // 40 shown (20 each end, 2 lines/Module frame) + 1 marker
}

// -- Warning call-site attribution ----------------------------------------

// A warning raised inside a module reports where it happened AND which
// top-level line reached it. Without the latter, a warning from library
// code names only the library's own line, which the reader can neither act
// on nor trace back to their own script.
//
// Deliberately richer than real OpenSCAD, which prints the raising location
// alone and no trace (verified against 2022.08.22).
#[test]
fn WarningTrace__EvalTimeWarningNamesTheTopLevelCallSite() {
    let warning = first_message("function helper(n) = n + nope;\nmodule inner(v) { x = helper(v); cube(1); }\nmodule outer(q) { inner(q); }\nouter(2);\n");

    assert!(warning.contains("Ignoring unknown variable \"nope\""));
    assert!(warning.contains("line 1")); // where it happened
    assert!(warning.contains("from <string>, line 4")); // who caused it
                                                        // Full chain follows, same shape as an error's trace.
    assert!(warning.contains("TRACE:"));
}

// A GenerateFn runs after resolve has unwound the call stack, so this case
// has no live frames to walk -- the entry position is captured onto the
// CSGNode at resolve time instead (CSGNode::warnEntry). This is the case
// that motivated the whole change: an open polyhedron() inside BOSL2 used
// to report only "BOSL2/vnf.scad, line 1624".
#[test]
fn WarningTrace__GenerateTimeWarningNamesTheTopLevelCallSite() {
    let warning = first_message("module openbox() {\n  polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                     [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n             faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3]]);\n}\nopenbox();\n");

    assert!(warning.contains("mesh is not closed"));
    assert!(warning.contains("from <string>, line 6"));
}

// A warning with nothing above it stays exactly one line. The overwhelmingly
// common case, and the reason the "from" clause and TRACE are conditional --
// ordinary warnings must not sprout a trace nobody needs.
#[test]
fn WarningTrace__TopLevelWarningStaysASingleLineWithNoTrace() {
    let warning = first_message("x = nope;\n");

    assert!(warning.contains("Ignoring unknown variable \"nope\""));
    assert!(!warning.contains("TRACE:"));
    assert!(!warning.contains(", from "));
    assert!(!warning.contains('\n'));
}

// The clause names the OUTERMOST frame, not the immediate caller: the
// question being answered is "which line of mine started this", and the
// intermediate frames are already in the TRACE below.
#[test]
fn WarningTrace__FromClauseNamesOutermostFrameNotImmediateCaller() {
    let warning = first_message("module a() { y = nope; cube(1); }\nmodule b() { a(); }\nb();\n");

    assert!(warning.contains("from <string>, line 3"));
    assert!(!warning.contains("from <string>, line 2"));
}

// -- hull() over an open mesh ------------------------------------------
//
// A convex hull needs only its input's POINTS; whether the mesh that
// carried them is closed is irrelevant. BOSL2 leans on this hard:
// hull_points(pts, fast=true) hands polyhedron() a deliberately garbage
// face list purely as a vehicle for the vertices, and
// spheroid(circum=true, style="icosa") goes through that path. Treating
// the open mesh as display-only left the loose triangles to fall out of
// hull() un-hulled -- the model rendered as a scatter of shards where the
// reference produced a solid.

#[test]
fn HullOpenMesh__HullsThePointsOfAMeshThatDoesNotClose() {
    let e = eval_src(
        "pts = [[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n       [0,0,10],[10,0,10],[10,10,10],[0,10,10]];\nhull() polyhedron(points=pts, faces=[[0,1,2],[3,4,5],[6,7,0]]);\n");

    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert!(!e.bodies[0].is_display_only());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    assert_near!(e.bodies[0].solid().volume(), 1000.0, 1e-6);
}

#[test]
fn HullOpenMesh__AnOpenMeshAndASolidHullTogether() {
    // The solid's own vertices must survive the switch to the point-based
    // hull: hulling only the loose points would silently shrink the result.
    let e = eval_src(
        "hull() {\n  polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0]], faces=[[0,1,2]]);\n  translate([0,0,10]) cube(10);\n}\n");

    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].body.is_some());
    assert_eq!(e.bodies[0].solid().status(), MeshError::NoError);
    // Hull of the z=0 square and the 10..20 cube: a prism, strictly larger
    // than the cube alone.
    assert!(e.bodies[0].solid().volume() > 1000.0);
}

#[test]
fn HullOpenMesh__AnOpenMeshOutsideAHullStillPassesThroughUntouched() {
    let e = eval_src("polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0]], faces=[[0,1,2]]);\n");

    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].is_display_only());
}

#[test]
fn HullOpenMesh__NoWarningForAnOpenMeshInsideAHull() {
    // The reference is silent here, and BOSL2 reaches this on an everyday
    // spheroid(circum=true, style="icosa") -- warning would cry wolf.
    let warning = first_message("hull() polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                          [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n                  faces=[[0,1,2],[3,4,5],[6,7,0]]);\n");
    assert_eq!(warning, "");
}

#[test]
fn HullOpenMesh__SuppressionCoversTheWholeSubtreeNotJustDirectChildren() {
    let warning = first_message("hull() { translate([0,0,1]) polyhedron(\n    points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0]], faces=[[0,1,2]]); cube(1); }\n");
    assert_eq!(warning, "");
}

#[test]
fn HullOpenMesh__ASiblingAfterAHullStillWarns() {
    // The flag is restored on the way out; an open mesh that is NOT hulled
    // is still a real mistake.
    let warning =
        first_message("hull() cube(1);\npolyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0]], faces=[[0,1,2]]);\n");
    assert!(warning.contains("mesh is not closed"));
}

// A count alone is actionable on a hand-written face list and useless on
// generated geometry: three bad edges in a few thousand triangles cannot be
// found by eye. The message names one of them. Issue #187, from BelfrySCAD
// #521, where the author searched the render, hunted for magenta backfaces
// and opened the model in OpenSCAD without ever locating the hole.
#[test]
fn OpenMeshWarning__NamesACoordinateOfOneBoundaryEdge() {
    // The lid is missing, so the four top edges are open. Every one of them
    // has z=10, whichever the map happens to name first.
    let warning = first_message("polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n           faces=[[0,1,2,3],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]]);\n");

    assert!(warning.contains("4 boundary edge(s)"));
    assert!(warning.contains("first at ["));
    assert!(warning.contains(" - ["));
    // Both endpoints of an open edge here lie on the missing lid.
    // Vertices 4..7 are the missing lid's corners, so the open edges are
    // (4,5) (5,6) (6,7) (4,7); std::map names (4,5) first.
    assert!(warning.contains("first at [0, 0, 10] - [10, 0, 10]"));
}

// The named edge must not move between runs. An identifier that changes
// render to render is worse than none -- it sends the author somewhere new
// each time they look.
#[test]
fn OpenMeshWarning__TheNamedEdgeIsStableAcrossRuns() {
    let src = "polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n           faces=[[0,1,2,3],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]]);\n";
    let first = first_message(src);
    let second = first_message(src);
    assert_eq!(first, second);
}

// A closed mesh says nothing at all: the coordinate clause must not appear,
// and no warning should be raised to carry it.
#[test]
fn OpenMeshWarning__AClosedMeshStaysSilent() {
    let warning = first_message("polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n           faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],\n                  [2,6,7,3],[3,7,4,0]]);\n");
    assert_eq!(warning, "");
}

// The wording matters, and got this wrong once. "drawing it as a surface"
// was read by the reporter of BelfrySCAD #521 as the HOLE being surfaced
// over -- automatic repair hiding their defect -- which is the opposite of
// what happens, and it cost them a second round of confusion after the
// warning itself was fixed. The message must name the OBJECT as the thing
// drawn, and say outright that nothing is patched.
#[test]
fn OpenMeshWarning__SaysTheObjectIsDrawnOpenAndNothingIsPatched() {
    let warning = first_message("polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],\n                   [0,0,10],[10,0,10],[10,10,10],[0,10,10]],\n           faces=[[0,1,2,3],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]]);\n");

    assert!(warning.contains("drawing the object as an open surface"));
    assert!(warning.contains("nothing is patched"));
    // The ambiguous phrasing must not come back: "it" has no clear referent
    // here, and readers resolved it to the hole.
    assert!(!warning.contains("drawing it as a surface"));
}
