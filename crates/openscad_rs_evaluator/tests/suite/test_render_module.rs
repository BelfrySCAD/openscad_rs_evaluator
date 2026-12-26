use crate::common::*;

// render_module("name", args...): render() in expression position, reached
// through an ordinary function call so a library that must also load in
// OpenSCAD can contain it (BelfrySCAD #1188).

fn echoes_of(code: &str) -> Vec<String> {
    eval_src(code).messages()
}
fn only(mut lines: Vec<String>, prefix: &str) -> Vec<String> {
    lines.retain(|l| l.starts_with(prefix));
    lines
}

#[test]
fn RenderModule__MatchesRenderExpression() {
    let e = only(echoes_of("module c(s) cube(s);\na = render_module(\"c\", 10);\nb = render() { c(10); };\necho(a.volume, a.vertices == b.vertices, a.faces == b.faces, a._type);"),
                        "ECHO");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0], "ECHO: 1000, true, true, \"geom\"");
}

#[test]
fn RenderModule__BindsArgumentsLikeAModuleCall() {
    let e = only(echoes_of("module m(a, b=1) cube([a, b, 1]);\necho(render_module(\"m\", 2).volume, render_module(\"m\", 2, b=3).volume, render_module(\"m\", b=3, 2).volume);"),  // positional takes the next unbound
                        "ECHO");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0], "ECHO: 2, 6, 6");
}

#[test]
fn RenderModule__PassesDollarVariables() {
    let e = only(echoes_of("module s() sphere(10);\necho(len(render_module(\"s\", $fn=8).faces) < len(render_module(\"s\", $fn=64).faces));\n$fn = 8; a = render_module(\"s\"); echo(len(a.faces) == len(render_module(\"s\", $fn=8).faces));"),
                        "ECHO");
    assert_eq!(e.len(), 2);
    assert_eq!(e[0], "ECHO: true");
    assert_eq!(e[1], "ECHO: true");
}

#[test]
fn RenderModule__MeasuresTwoDimensionalGeometry() {
    // BOSL2's case: an offset path, read back as vertices.
    let e = only(echoes_of("module _off(r, path) offset(delta=r) polygon(path);\no = render_module(\"_off\", 1, path=[[0,0],[10,0],[10,10],[0,10]]);\necho(o.dim, o.area);"),
                        "ECHO");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0], "ECHO: 2, 144");
}

#[test]
fn RenderModule__LooksTheModuleUpFromTheCallSite() {
    let lines = echoes_of("module outer() { module inner() cube(2); echo(render_module(\"inner\").volume); }\nouter();\nx = render_module(\"inner\");\necho(x);");
    let e = only(lines.clone(), "ECHO");
    assert_eq!(e.len(), 2);
    assert_eq!(e[0], "ECHO: 8");
    assert_eq!(e[1], "ECHO: undef");
    assert!(any_contains(&lines, "render_module(): no user-defined module named 'inner'"));
}

#[test]
fn RenderModule__DrawsNothing() {
    let e = eval_src("module c() cube(5);\nx = render_module(\"c\");\ncube(1);");
    let drawn = e.bodies.iter().filter(|b| b.body.as_ref().is_some_and(|b| !b.is_empty())).count();
    assert_eq!(drawn, 1);
}

#[test]
fn RenderModule__RejectsWhatItCannotRun() {
    let lines = echoes_of("module c() cube(1);\necho(render_module(), render_module(5), render_module(name=\"c\"), render_module(\"cube\"));");
    assert_eq!(only(lines.clone(), "ECHO"), ["ECHO: undef, undef, undef, undef"]);
    assert!(any_contains(&lines, "render_module(): the first argument must be a module or a module's name"));
    assert!(any_contains(&lines, "render_module(): no user-defined module named 'cube'"));
}

// A module value where the name goes (BelfrySCAD #1190).
#[test]
fn RenderModule__TakesAModuleValue() {
    assert_eq!(only(echoes_of("module c(s, h=1) cube([s, s, h]);\nm = module_ref(\"c\");\necho(render_module(m, 2).volume, render_module(module_ref(\"c\"), h=3, 2).volume);\no = object(draw=m); echo(render_module(o.draw, 5).volume);"), "ECHO"), (["ECHO: 4, 12", "ECHO: 25"]));
}

#[test]
fn RenderModule__AModuleLiteralKeepsTheVariablesItWasWrittenWith() {
    let lines = echoes_of("function make(w) = module(h) { cube([w, w, h]); };\nm = make(3);\necho(render_module(m, 2).volume);\nfunction size(w) = render_module(module(h) { cube([w, w, h]); }, 1).volume;\necho(size(4));\no = object(w=5, draw=module(h) { cube([self.w, self.w, h]); });\necho(render_module(o.draw, 1).volume);w = 9; echo(render_module(m, 2).volume);");
    assert_eq!(lines, ["ECHO: 18", "ECHO: 16", "ECHO: 25", "ECHO: 18"]);
}

#[test]
fn RenderModule__NamesALiteralInATrace() {
    let lines = echoes_of("x = render_module(module() { sphere(\"a\" + 1); echo(parent_module(0)); });");
    assert!(any_contains(&lines, "ECHO: \"<module literal>\""));
}

#[test]
fn RenderModule__RefusesABuiltinModuleValueByName() {
    let lines = echoes_of("echo(render_module(module_ref(\"cube\"), 2), render_module(function(x) x));");
    assert_eq!(only(lines.clone(), "ECHO"), ["ECHO: undef, undef"]);
    assert!(any_contains(&lines, "render_module(): no user-defined module named 'cube'"));
    assert!(any_contains(&lines, "render_module(): the first argument must be a module or a module's name"));
}

#[test]
fn RenderModule__WarnsAboutAnUndeclaredArgumentAsAModuleCallDoes() {
    let lines = echoes_of("module c(s) cube(s);\nx = render_module(\"c\", 1, q=2);");
    assert!(any_contains(&lines, "q"));
}

#[test]
fn RenderModule__IsAnnouncedAsAFeature() {
    assert_eq!(only(echoes_of("echo(supported_feature(\"render-module\"));"), "ECHO"), ["ECHO: 2"]);
}

#[test]
fn RenderModule__OutsideAnEvaluationWarnsAndIsUndef() {
    // A host evaluating an expression directly has no tree to build into.
    let (log, mut ev) = logged_ev();
    assert!(ev_expr("render_module(\"c\")", &mut ev).is_undef());
    assert!(any_contains(&log.all(), "render_module(): geometry is only available during evaluation"));
}

// Resolves `code` on `ev`, which is left for the caller to inspect.
fn resolve_on(ev: &mut Evaluator, code: &str) -> EvalResult<()> {
    let ast = parse_src(code);
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    ev.resolve_tree(&ast, &ctx).map(drop)
}

#[test]
fn RenderModule__RestoresItsStateWhenTheModuleBodyThrows() {
    let mut ev = Evaluator::default();
    assert!(resolve_on(&mut ev, "module m() { assert(false); cube(1); }\nx = render_module(\"m\");").is_err());
    assert!(!(ev.measuring()));
}

#[test]
fn RenderModule__RestoresItsStateWhenMeasuringThrows() {
    // The open polyhedron warns while its geometry is built for the
    // measurement; a host cancels from the echo callback there.
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    let mut ev = Evaluator::with_echo(move |m| {
        if m.contains("mesh is not closed") {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    ev.set_cancel_flag(Some(cancel));
    assert!(resolve_on(&mut ev, "module m() polyhedron(points=[[0,0,0],[10,0,0],[0,10,0],[0,0,10]], faces=[[0,1,2],[0,3,1],[0,2,3]]);\nx = render_module(\"m\");").is_err());
    assert!(!(ev.measuring()));
}
