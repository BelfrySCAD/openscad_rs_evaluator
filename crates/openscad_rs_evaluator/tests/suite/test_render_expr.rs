use crate::common::*;
use openscad_rs_evaluator::bytecode::Op;
use openscad_rs_evaluator::compiler::*;

// `render()` in EXPRESSION position -- `obj = render() { cube(10); };`
//
// It measures and returns; it never draws. Most of these tests therefore
// assert on TWO things at once: the object's contents, and that the drawn
// body count is unchanged.

// Every measurement assertion reads the echoes back, since the object only
// exists inside the script.
struct Measured {
    e: Evaluated,
    echoes: Vec<String>,
}

fn run_script(code: &str) -> Measured {
    let e = eval_src(code);
    let echoes = e.messages();
    Measured { e, echoes }
}

fn drawn_bodies(e: &Evaluated) -> usize {
    let solid = |b: &&ColoredBody| b.body.as_ref().is_some_and(|b| !b.is_empty()) || b.section.is_some();
    e.bodies.iter().filter(|b| solid(b) || b.is_display_only()).count()
}

// -- Measurements against known solids ------------------------------------

#[test]
fn RenderExpr__MeasuresACube() {
    let r = run_script("o = render() { cube(10); };\necho(o.volume, o.area, o.genus, o.dim);\necho(o.boundingbox);\necho(len(o.vertices), len(o.faces));");
    assert_eq!(r.echoes.len(), 3);
    assert_eq!(r.echoes[0], "ECHO: 1000, 600, 0, 3");
    assert_eq!(r.echoes[1], "ECHO: [[0, 0, 0], [10, 10, 10]]");
    // 8 and 12, not 24 and 12: the exact-position weld ran. Without it the
    // round-trip below would build an OPEN mesh.
    assert_eq!(r.echoes[2], "ECHO: 8, 12");
}

#[test]
fn RenderExpr__MeasuresABooleanResult() {
    let r = run_script("o = render() { difference() { cube(10); cube(5); } };\necho(o.volume, o.genus);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 875, 0");
}

// Two halves of a cube touching on a face that is coplanar only to rounding
// (each tilted by its own rotation): the measurement is of the solid, so the
// shared face is not counted twice and there is one shell, not two.
#[test]
fn RenderExpr__MeasuresTouchingPartsAsOneSolid() {
    let r = run_script("o = render() { rotate([8,0,0]) {\n  difference() { cube(10); rotate(36) translate([0,-1,-1]) cube(20); }\n  intersection() { cube(10); rotate(36) translate([0,-1,-1]) cube(20); }\n} };\necho(round(o.area * 1e6) / 1e6, o.genus, len(o.faces));");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 600, 0, 12");
}

#[test]
fn RenderExpr__ReportsGenusOfATorus() {
    // genus is the one measurement no other code path in this repo produces,
    // so it gets its own case. A torus is genus 1 however coarsely faceted.
    let r = run_script("o = render() { rotate_extrude($fn=24) translate([5,0]) circle(1,$fn=12); };\necho(o.genus, o.dim);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 1, 3");
}

#[test]
fn RenderExpr__HonoursDollarVariableArguments() {
    let coarse = run_script("o = render($fn=8) { sphere(10); };\necho(len(o.faces));");
    let fine = run_script("o = render($fn=64) { sphere(10); };\necho(len(o.faces));");
    assert_eq!(coarse.echoes.len(), 1);
    assert_eq!(fine.echoes.len(), 1);
    assert_ne!(coarse.echoes[0], fine.echoes[0]);
}

#[test]
fn RenderExpr__AcceptsAndIgnoresConvexity() {
    let r = run_script("o = render(convexity=4) { cube(2); };\necho(o.volume);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 8");
}

// -- The mesh round-trips -------------------------------------------------

#[test]
fn RenderExpr__VnfRoundTripsThroughPolyhedron() {
    // THE winding test. A reversed mesh still builds -- Manifold reports
    // Status()==NoError -- but its volume comes back NEGATIVE. So assert a
    // POSITIVE volume, never abs(): the sign is the whole signal.
    let r = run_script("o = render() { sphere(10, $fn=16); };\npolyhedron(o.vertices, o.faces);");
    assert_eq!(drawn_bodies(&r.e), 1);
    let b = &r.e.bodies[0];
    assert!(b.body.is_some());
    assert_eq!(b.solid().status(), manifold_rust::types::Error::NoError);
    assert!(b.solid().volume() > 0.0);

    // Fidelity: against the SAME sphere drawn directly, not against echo
    // output (which rounds to 6 significant digits).
    let direct = eval_src("sphere(10, $fn=16);");
    assert_eq!(drawn_bodies(&direct), 1);
    assert_near!(b.solid().volume(), direct.bodies[0].solid().volume(), 1e-9);
    assert_eq!(b.solid().num_tri(), direct.bodies[0].solid().num_tri());
}

#[test]
fn RenderExpr__PolyhedronAcceptsTheObjectDirectly() {
    let r = run_script("o = render() { difference() { cube(10); cube(5); } };\npolyhedron(o);");
    assert_eq!(drawn_bodies(&r.e), 1);
    let b = &r.e.bodies[0];
    assert!(b.body.is_some());
    assert_eq!(b.solid().status(), manifold_rust::types::Error::NoError);
    assert_near!(b.solid().volume(), 875.0, 1e-6);
}

#[test]
fn RenderExpr__PolyhedronAcceptsAnyObjectWithTheKeys() {
    // Nothing about this is render()-specific -- a script can build its own.
    let r = run_script("v = [[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1]];\nf = [[0,1,2,3],[7,6,5,4],[0,4,5,1],[1,5,6,2],[2,6,7,3],[3,7,4,0]];\npolyhedron(object(vertices=v, faces=f));");
    assert_eq!(drawn_bodies(&r.e), 1);
    assert_near!(r.e.bodies[0].solid().volume(), 1.0, 1e-9);
}

#[test]
fn RenderExpr__PolyhedronNamesTheMissingKey() {
    assert!(fails("polyhedron(object(vertices=[[0,0,0]]));"));
    assert!(fails("polyhedron(object(faces=[[0,1,2]]));"));
}

#[test]
fn RenderExpr__ExposesVnfAsTheTwoList() {
    // BOSL2 functions take the 2-list, not two arguments.
    let r = run_script("o = render() { cube(3); };\necho(len(o.vnf), o.vnf[0] == o.vertices, o.vnf[1] == o.faces);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 2, true, true");
}

// -- 2D -------------------------------------------------------------------

#[test]
fn RenderExpr__MeasuresA2dShape() {
    let r = run_script("o = render() { square([4,3]); };\necho(o.dim, o.area, o.perimeter);\necho(o.boundingbox);\necho(len(o.vertices), len(o.paths));");
    assert_eq!(r.echoes.len(), 3);
    assert_eq!(r.echoes[0], "ECHO: 2, 12, 14");
    assert_eq!(r.echoes[1], "ECHO: [[0, 0], [4, 3]]");
    assert_eq!(r.echoes[2], "ECHO: 4, 1");
}

#[test]
fn RenderExpr__TwoDShapeWithAHoleHasTwoPaths() {
    // The inner square must be strictly INSIDE: at the origin it would cut a
    // corner notch, which is still a single contour.
    let r = run_script("o = render() { difference() { square(10); translate([4,4]) square(2); } };\necho(o.area, len(o.paths));");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 96, 2");
}

#[test]
fn RenderExpr__PolygonAcceptsTheObjectDirectly() {
    let r = run_script("o = render() { difference() { square(10); translate([4,4]) square(2); } };\npolygon(o);");
    assert_eq!(drawn_bodies(&r.e), 1);
    assert!(r.e.bodies[0].section.is_some());
    assert_near!(r.e.bodies[0].flat().area(), 96.0, 1e-9);
}

// -- Degenerate input -----------------------------------------------------

#[test]
fn RenderExpr__EmptyGeometryYieldsDimZeroAndUndefBounds() {
    // boundingbox must be undef, NOT Manifold's empty Box -- that is
    // {+inf, -inf} and would poison any arithmetic downstream.
    for src in ["o = render() { };", "o = render() { if (false) cube(1); };"] {
        let r = run_script(&(String::from(src) + "\necho(o.dim, o.volume, o.boundingbox, len(o.vertices));"));
        assert_eq!(r.echoes.len(), 1);
        assert_eq!(r.echoes[0], "ECHO: 0, 0, undef, 0");
    }
}

// -- The headline property: nothing is drawn ------------------------------

#[test]
fn RenderExpr__DrawsNothing() {
    let r = run_script("o = render() { cube(100); };\ncube(1);");
    assert_eq!(drawn_bodies(&r.e), 1);
    assert_near!(r.e.bodies[0].solid().volume(), 1.0, 1e-9);
}

#[test]
fn RenderExpr__DrawsNothingFromAnyContext() {
    // Same rule everywhere -- no special case for functions, loops, or
    // branches, precisely because there are no side effects to sequence.
    let cases = [
        "module m() { o = render() { cube(100); }; } m();",
        "function f() = render() { cube(100); }.volume; x = f();",
        "v = [for (i = [0:2]) render() { cube(i + 1); }];",
        "x = true ? render() { cube(100); }.volume : 0;",
        "o = render() { cube(100); };",
    ];
    for src in cases {
        let r = run_script(&(String::from(src) + "\ncube(1);"));
        assert_eq!(drawn_bodies(&r.e), 1);
    }
}

#[test]
fn RenderExpr__EvaluatesOncePerEvaluationInAComprehension() {
    let r = run_script("v = [for (i = [0:2]) render() { cube(i + 1); }];\necho(len(v), v[0].volume, v[2].volume);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 3, 1, 27");
}

#[test]
fn RenderExpr__WorksInsideAFunctionBody() {
    // Function purity is preserved because nothing is drawn -- this is the
    // use case that a draw-and-measure design would have had to forbid.
    let r = run_script("function fits(w) = render() { cube(w); }.volume < 500;\necho(fits(5), fits(10));");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: true, false");
}

// -- Provenance is not polluted -------------------------------------------

#[test]
fn RenderExpr__LeavesNoProvenanceEntriesBehind() {
    // Discarded geometry must not register originalID -> AST node entries:
    // those tables are cleared once per pass, so a leak here is permanent
    // and shows up much later as wrong click-to-source. This fails if ANY
    // of the four guards in csg_generate.cpp is missed.
    let without = eval_src("sphere(5);");
    let with = eval_src("o = render() { cube(10); };\nsphere(5);");
    assert_eq!(with.ev.id_to_node.len(), without.ev.id_to_node.len());
    assert_eq!(with.ev.id_to_color.len(), without.ev.id_to_color.len());
}

#[test]
fn RenderExpr__LeavesNoProvenanceEntriesBehindWithACache() {
    let without = eval_src_with_cache("sphere(5);", &Default::default());
    let code = "o = render() { color(\"red\") cube(10); sphere(5); };\nsphere(5);";
    let with = eval_src_with_cache(code, &Default::default());
    assert_eq!(with.ev.id_to_node.len(), without.ev.id_to_node.len());
    assert_eq!(with.ev.id_to_color.len(), without.ev.id_to_color.len());
}

#[test]
fn RenderExpr__RestoresItsInternalStateAfterAThrow() {
    // A throw inside the measured children must unwind the pushed
    // treeStack_ frame AND clear measuring_, or every later resolve
    // accumulates into a dead level and provenance stays suppressed.
    let e = prepare("cube(1);", EvalOptions::default());
    let depth_before = e.ev.tree_stack.len();
    assert!(!(e.ev.measuring()));

    assert!(fails("o = render() { assert(false); cube(1); };"));
    assert!(fails("translate([5,0,0]) { o = render() { assert(false); }; }"));

    // And the machine still works afterwards.
    let after = run_script("o = render() { cube(3); };\necho(o.volume);");
    assert_eq!(after.echoes.len(), 1);
    assert_eq!(after.echoes[0], "ECHO: 27");
    assert_eq!(after.e.ev.tree_stack.len(), depth_before);
    assert!(!(after.e.ev.measuring()));
}

// -- The statement form is untouched --------------------------------------

#[test]
fn RenderExpr__StatementFormStillDraws() {
    let e = eval_src("render() cube(2);");
    assert_eq!(drawn_bodies(&e), 1);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
}

#[test]
fn RenderExpr__MeasuredSubtreeUsesItsOwnCoordinates() {
    // An enclosing transform applies to what is DRAWN, not to what a
    // render() expression measures -- the expression resolves its own
    // children in its own frame.
    //
    // The echo is INSIDE the braces deliberately: an operator's child block
    // is its own scope, so `o` does not exist after the closing brace. This
    // test used to read it from outside and pass, which was only possible
    // because assignments in such a block leaked into the enclosing scope
    // (fixed in resolveCallArgs / emitBuiltinWrap -- see IfBranchScope and
    // OperatorBlockScope in test_control_flow.cpp).
    let r = run_script("translate([5,0,0]) { o = render() { cube(2); }; echo(o.boundingbox); cube(o.volume); }\n");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: [[0, 0, 0], [2, 2, 2]]");
}

// -- Compiled render expressions ------------------------------------------
//
// The VM compiles a render expression to a real Kind::Measure bracket
// (Op::PushBuiltinWrap/PopBuiltinWrap).

#[test]
fn RenderExprEngines__DrawsNothing() {
    let e = eval_src("function f(w) = render() { cube(w); }.volume;\nx = f(9);\ncube(1);");
    assert_eq!(drawn_bodies(&e), 1);
    assert_near!(e.bodies[0].solid().volume(), 1.0, 1e-9);
}

#[test]
fn RenderExprEngines__TheDeclarationActuallyCompiles() {
    // The regression guard for "someone made render() uncompilable": if
    // compileExpr ever declines a RenderExpression, these chunks come back
    // null.
    let e = eval_src("function f(w) = render() { cube(w); }.volume;\nmodule m() { o = render() { cube(2); }; }\nx = f(3);\nm();");
    let [f, m] = [NodeKind::FunctionDeclaration, NodeKind::ModuleDeclaration]
        .map(|kind| e.ast.iter().find(|n| n.kind() == kind).expect("declared"));
    let setup = Setup { scopes: Some(e.ctx.scopes.clone()), coverage: false };
    for chunk in [compile_function(f, &setup), compile_module_body(m, &setup)] {
        assert!(!chunk.body.is_empty());
        assert!(chunk.body.iter().all(|i| i.op != Op::NativeStatement));
    }
}

#[test]
fn RenderExprEngines__CapturedLocalsReachTheChildren() {
    // A compiled function keeps parameters and lets in frame SLOTS, which
    // the children's EvalContext cannot see -- Kind::Measure republishes
    // them. Without that, every one of these measures an undef-sized shape.
    let r = run_script("function f(w) = render() { cube(w); }.volume;\nfunction g(a, b) = let (s = a * b) render() { cube(s); }.volume;\necho(f(2), f(3), g(2, 2));");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 8, 27, 64");
}

#[test]
fn RenderExprEngines__UnwindsCleanlyUnderTheVm() {
    // Both nesting orders, plus a throw originating DEEP inside a nested
    // module frame so teardownVmCallStackDownTo's multi-frame loop runs --
    // that is the path where a mismatched pop would corrupt treeStack_.
    let throwing = [
        "o = render() { assert(false); cube(1); };",
        "o = render() { translate([1,0,0]) { assert(false); } };",
        "translate([5,0,0]) { o = render() { assert(false); }; }",
        "module deep(n) { if (n > 0) deep(n - 1); else assert(false); }\no = render() { deep(20); };",
        "function f(w) = render() { assert(false); cube(w); }.volume;\nx = f(2);",
    ];
    for src in throwing {
        assert!(try_eval_src(src, EvalOptions::default()).1.is_err());
    }
    // The machine still works, and both invariants are back where they started.
    let after = run_script("o = render() { cube(3); };\necho(o.volume);");
    assert_eq!(after.echoes.len(), 1);
    assert_eq!(after.echoes[0], "ECHO: 27");
    assert_eq!(after.e.ev.tree_stack.len(), 0);
    assert!(!(after.e.ev.measuring()));
}

#[test]
fn RenderExprEngines__ProvenanceStaysCleanUnderTheVm() {
    // The RestoreMeasuring guard in Op::PopBuiltinWrap must wrap the
    // generate, not precede it. Restoring measuring_ early leaves the
    // provenance guards inert on the VM path ONLY -- no crash, no wrong
    // geometry, just silently wrong click-to-source. This is the only test
    // that catches that.
    let without = eval_src("sphere(5);");
    let with = eval_src("function f(w) = render() { cube(w); }.volume;\nx = f(9);\nsphere(5);");
    assert_eq!(with.ev.id_to_node.len(), without.ev.id_to_node.len());
    assert_eq!(with.ev.id_to_color.len(), without.ev.id_to_color.len());
}

// -- Touching shells must not be welded together ---------------------------
//
// Regression for a silent, geometry-destroying bug. Welding coincident
// vertices is a REPAIR for meshes whose seams carry duplicates (BOSL2 VNFs
// routinely do). Applied blindly it destroys a mesh that was already sound:
// a solid whose shells TOUCH has genuinely distinct vertices at identical
// positions, and merging those fuses the shells into edges with four faces.
//
// Measured on the case below: welding turned a watertight manifold mesh of
// 104 vertices into a 72-vertex one with 32 non-manifold edges. Both the
// exporter and polyhedron() now weld only when it provably does no harm.

// A block with a rod through it, XORed: the rod's protruding stubs touch the
// block's faces exactly, so the shells share vertex positions.
const K_TOUCHING_SHELLS: &str = "union() {\n  difference(){ cube([20,20,20],center=true); cylinder(d=8,h=60,center=true,$fn=16); }\n  difference(){ cylinder(d=8,h=60,center=true,$fn=16); cube([20,20,20],center=true); }\n}\n";

#[test]
fn RenderExpr__DoesNotWeldTouchingShellsTogether() {
    let r = run_script(&("o = render() { ".to_owned() + K_TOUCHING_SHELLS + " };\necho(o.volume, o.genus, len(o.vertices));"));
    assert_eq!(r.echoes.len(), 1);
    // 104, not 72: the 32 coincident-but-distinct vertices are kept apart.
    // A negative genus is the signal that this solid has several shells.
    assert_eq!(r.echoes[0], "ECHO: 8979.67, -1, 104");
}

#[test]
fn RenderExpr__TouchingShellsSurviveThePolyhedronRoundTrip() {
    // The end-to-end symptom: volume silently dropped on the way back
    // through polyhedron(), and the viewport showed backfaces where the
    // fused shells had inverted.
    let r = run_script(&("o = render() { ".to_owned() + K_TOUCHING_SHELLS + " };\nrt = render() { polyhedron(o); };\necho(o.volume == rt.volume, o.genus == rt.genus,\n     len(o.vertices) == len(rt.vertices));"));
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: true, true, true");
}

#[test]
fn RenderExpr__WeldingStillHappensWhenItIsSafe() {
    // The weld must not be abandoned wholesale -- Manifold splits
    // property-vertices, so a plain cube arrives as 24 vertices and a script
    // reading obj.vertices should still see 8.
    let r = run_script("o = render() { cube(10); };\necho(len(o.vertices), len(o.faces));");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 8, 12");
}

#[test]
fn RenderExpr__XorChainMatchesTheSameGeometryBuiltDirectly() {
    // The reported failure, reduced: an XOR chain routed through render()
    // and polyhedron() must produce the same solid as building it inline.
    let shapes =
        "$fn=36;\nmodule geometry(o) { if (o.dim == 3) polyhedron(o); }\nA = [30,10,10]; B = [10,30,10];\n";
    let inline_xor = &(shapes.to_owned() + "x = render() { union() {\n  difference(){ cube(A,center=true); cube(B,center=true); }\n  difference(){ cube(B,center=true); cube(A,center=true); } } };\ny = render() { union() {\n  difference(){ polyhedron(x); rotate([90,0,0]) cylinder(d=5,h=30,center=true); }\n  difference(){ rotate([90,0,0]) cylinder(d=5,h=30,center=true); polyhedron(x); } } };\necho(y.volume);");
    let r = run_script(inline_xor);
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 3804.65");
}

// -- polyhedron() accepts a VNF 2-list ------------------------------------
//
// [vertices, faces] is what every BOSL2 function passes around and what
// obj.vnf holds, so it should go straight in without being split apart.

#[test]
fn RenderExpr__PolyhedronAcceptsAVnfTwoList() {
    let r = run_script(
        "o = render() { difference(){ cube(20,center=true); cylinder(d=8,h=40,center=true,$fn=16); } };\na = render() { polyhedron(o.vnf); };\nb = render() { polyhedron(o.vertices, o.faces); };\nc = render() { polyhedron(o); };\necho(a.volume == b.volume, b.volume == c.volume, a.genus == c.genus);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: true, true, true");
}

#[test]
fn RenderExpr__ExplicitFacesAlwaysWinOverVnfInterpretation() {
    // The 2-list form is only considered when `faces` was not supplied, so
    // the two-argument call can never be reinterpreted.
    let r = run_script("o = render() { cube(4); };\nx = render() { polyhedron(points=o.vertices, faces=o.faces); };\necho(x.volume);");
    assert_eq!(r.echoes.len(), 1);
    assert_eq!(r.echoes[0], "ECHO: 64");
}

#[test]
fn RenderExpr__TwoPointListIsNotMistakenForAVnf() {
    // A points list that happens to have length 2 has a POINT as its second
    // element -- bare numbers, not lists -- so it must not be taken over.
    // It is still not a valid polyhedron: with no faces it draws nothing,
    // with upstream's warning.
    let e = eval_src("polyhedron([[0,0,0],[1,1,1]]);");
    let log = e.messages();
    assert!(!(log.is_empty()));
    assert!(log[0].contains("Unable to convert faces = undef"));
    for b in &e.bodies {
        assert!(b.body.as_ref().is_none_or(|b| b.is_empty()));
    }
}

#[test]
fn RenderExpr__EveryResultIsTaggedAsGeometry() {
    // 3D, 2D and empty all lead with _type = "geom".
    let r = run_script("a = render() { cube(1); };\nb = render() { square(1); };\nc = render() { };\necho(a._type, b._type, c._type, [for (k = a) k][0]);\necho(supported_feature(\"render-expr\"));");
    assert_eq!(r.echoes.len(), 2);
    assert_eq!(r.echoes[0], "ECHO: \"geom\", \"geom\", \"geom\", \"_type\"");
    assert_eq!(r.echoes[1], "ECHO: 2");
}

#[test]
fn RenderExpr__OpenSurfaceStillReturnsItsMesh() {
    // A square pyramid with no base: four boundary edges, so no Manifold.
    // The mesh, bounds and dim still come back; volume is 0 and genus undef.
    let r = run_script("o = render() { polyhedron(points=[[0,0,0],[10,0,0],[10,10,0],[0,10,0],[5,5,10]], faces=[[0,1,4],[1,2,4],[2,3,4],[3,0,4]]); };\necho(o.dim, o.volume, o.genus, o.boundingbox, len(o.vertices), len(o.faces), len(o.vnf));");
    assert!(any_contains(&r.echoes, "render(): result is not a closed solid; volume and genus are unavailable"));
    assert!(any_contains(&r.echoes, "ECHO: 3, 0, undef, [[0, 0, 0], [10, 10, 10]], 5, 4, 2"));
    assert_eq!(drawn_bodies(&r.e), 0);
}
