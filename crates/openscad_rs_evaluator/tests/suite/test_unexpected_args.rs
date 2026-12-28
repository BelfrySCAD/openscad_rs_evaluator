use crate::common::*;

// Real OpenSCAD (Parameters.cc's parse_without_defaults) warns for a named
// argument the callee doesn't declare, and once per call for positional
// arguments past the last parameter. Every expectation below was checked
// against a real OpenSCAD 2022.08.22 run of the same script -- same message
// text, same set of calls warned about.
//
// User calls bind through buildBoundArgs, and the transform/color/hull/
// extrude/CSG builtins bypass callBuiltinModule entirely
// (Op::PushBuiltinWrap/Op::PushCsgWrap). Any of those
// paths missing the check is exactly the bug this file exists to catch.

#[test]
fn UnexpectedArgs__UserModuleNamedArgNotAParameter() {
    let w = warnings_for("module m(a=1) { } m(a=2, b=3);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: variable \"b\" not specified as parameter"));
}

#[test]
fn UnexpectedArgs__UserFunctionNamedArgNotAParameter() {
    let w = warnings_for("function f(x=1) = x; echo(f(x=2, y=3));");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: variable \"y\" not specified as parameter"));
}

// A call from inside another function, through the VM's Op::CallFn
// (buildBoundArgs).
#[test]
fn UnexpectedArgs__NestedUserFunctionCallStillWarns() {
    let w = warnings_for("function inner(n=1) = n; function outer(k) = inner(n=k, bogus=1); echo(outer(2));");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: variable \"bogus\" not specified as parameter"));
}

#[test]
fn UnexpectedArgs__FunctionLiteralWarnsToo() {
    let w = warnings_for("g = function(p) p * 2; echo(g(3, extra=9));");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: variable \"extra\" not specified as parameter"));
}

#[test]
fn UnexpectedArgs__TooManyPositionalArgsWarnsExactlyOnce() {
    // One warning for the whole call, however many extra arguments -- the
    // reference's own warned_for_extra_arguments latch.
    let w = warnings_for("module m(a) { } m(1, 2, 3);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: Too many unnamed arguments supplied"));
}

#[test]
fn UnexpectedArgs__DollarVariablesAreNeverUnexpected() {
    // ContextFrame::is_config_variable: a $-name is a dynamic-scope
    // override, not a parameter, so passing one to anything is fine.
    assert!(warnings_for("module m(a=1) { } m(a=2, $custom=3, $fn=8);").is_empty());
    assert!(warnings_for("function f(x=1) = x; echo(f(x=2, $custom=3));").is_empty());
    assert!(warnings_for("sphere(r=1, $fn=8);").is_empty());
}

#[test]
fn UnexpectedArgs__DeclaredParametersNeverWarn() {
    assert!(warnings_for("module m(a, b=2) { } m(1, b=3);").is_empty());
    assert!(warnings_for("cylinder(h=2, r1=1, r2=0, center=true);").is_empty());
    assert!(warnings_for("linear_extrude(height=1, twist=10, convexity=2) square(1);").is_empty());
}

#[test]
fn UnexpectedArgs__BuiltinPrimitiveWarns() {
    let w = warnings_for("cube(size=2, bogus=9);");
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("WARNING: variable \"bogus\" not specified as parameter"));
}

// The transform/color/hull/CSG family never reaches callBuiltinModule:
// the bytecode compiler turns it into Op::PushBuiltinWrap/Op::PushCsgWrap,
// which must warn too.
#[test]
fn UnexpectedArgs__BuiltinsWithChildrenWarnOnBothPaths() {
    assert!(any_contains(&warnings_for("translate([1,0,0], junk=1) cube(1);"), "variable \"junk\""));
    assert!(any_contains(&warnings_for("color(\"red\", junk=1) cube(1);"), "variable \"junk\""));
    assert!(any_contains(&warnings_for("hull(junk=1) cube(1);"), "variable \"junk\""));
    assert!(any_contains(&warnings_for("union(junk=1) cube(1);"), "variable \"junk\""));
    assert!(any_contains(&warnings_for("difference(junk=1) { cube(1); }"), "variable \"junk\""));
    assert!(any_contains(&warnings_for("offset(r=1, junk=1) square(1);"), "variable \"junk\""));
}

// The `#`/`%`/`!` modifiers share BuiltinWrapSite with the transforms but
// carry no argument list at all -- must not trip the ModularCall cast.
#[test]
fn UnexpectedArgs__ModifiersAreNotCalls() {
    assert!(warnings_for("#translate([1,0,0]) cube(1);").is_empty());
    assert!(warnings_for("%cube(1);").is_empty());
}

// Real OpenSCAD's builtin FUNCTIONS read their arguments positionally
// without Parameters::parse, so they warn about nothing -- verified against
// 2022.08.22, where both `sin(x=30)` and `sin(bogus=30)` return 0.5 in
// silence. textmetrics/fontmetrics are the exceptions that do parse.
#[test]
fn UnexpectedArgs__BuiltinFunctionsDoNotWarn() {
    assert!(warnings_for("echo(sin(bogus=30));").is_empty());
    assert!(warnings_for("echo(len(bogus=[1,2]));").is_empty());
}

#[test]
fn UnexpectedArgs__TextMetricsWarns() {
    let w = warnings_for("echo(textmetrics(text=\"hi\", size=5, nope=1));");
    assert!(any_contains(&w, "variable \"nope\" not specified as parameter"));
}

// An unparseable font spec: undef and nothing drawn, with the reference's
// warning (#1161).
#[test]
fn UnexpectedArgs__AnUnparseableFontWarns() {
    let mut w = warnings_for("echo(textmetrics(\"Hg\", font=\"Liberation Sans:bogus=3\"));");
    assert!(any_contains(&w, "Can't get font Liberation Sans:bogus=3"));
    w = warnings_for("text(\"Hg\", font=\"Liberation Sans:SLANT=italic\");");
    assert!(any_contains(&w, "Can't get font Liberation Sans:SLANT=italic"));
    w = warnings_for("echo(fontmetrics(font=\"Liberation Sans:weight=heavyish\"));");
    assert!(any_contains(&w, "Can't get font Liberation Sans:weight=heavyish"));
}

// A positional argument takes the next parameter not already bound, as in
// Parameters::parse: `f(a=1, b=2, 3)` binds c. It used to count only the
// positional arguments, so it bound a and silently replaced a=1
// (BelfrySCAD #1128). Expected values are OpenSCAD-dev 2026.02.01's.
#[test]
fn UnexpectedArgs__PositionalArgumentSkipsParametersAlreadyNamed() {
    let code = r#"
function f(a, b, c) = [a, b, c];
module m(a, b, c) echo(m=[a, b, c]);
g = function(a, b, c) [a, b, c];
function wrap(s, k) = s ? [f(a=1, b=2, k)] : [];
echo(f1=f(a=1, b=2, 3));
echo(f2=f(b=2, 3));
echo(f4=f(c=3, 1, 2));
echo(f5=f(b=2, 1, 3));
echo(g1=g(a=1, b=2, 3));
echo(w=wrap(true, 3));
m(a=1, b=2, 3);
m(b=2, 3);
echo(x=f(a=1, b=2, c=3, 4));
"#;
    let mut echoes = eval_src(code).messages();
    let mut warnings = echoes.clone();
    warnings.retain(|m| m.starts_with("WARNING: "));
    echoes.retain(|m| m.starts_with("ECHO: "));
    assert_eq!(echoes, [
        "ECHO: f1 = [1, 2, 3]", "ECHO: f2 = [3, 2, undef]", "ECHO: f4 = [1, 2, 3]",
        "ECHO: f5 = [1, 2, 3]", "ECHO: g1 = [1, 2, 3]", "ECHO: w = [[1, 2, 3]]",
        "ECHO: m = [1, 2, 3]", "ECHO: m = [3, 2, undef]", "ECHO: x = [1, 2, 3]"])
       ;
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Too many unnamed arguments supplied"));
}

// The same rule for builtin modules, whose arguments bind through CallArgs:
// `cylinder(h=10, 5)` is r1=5 in OpenSCAD, and lost the 5 to h here. The
// bounding boxes are OpenSCAD-dev 2026.02.01's for the same calls.
#[test]
fn UnexpectedArgs__BuiltinPositionalArgumentSkipsParametersAlreadyNamed() {
    let code = r#"
echo(cyl=render() { cylinder(h=10, 5); }.boundingbox);
echo(sq=render() { square(size=3, true); }.boundingbox);
echo(lx=render() { linear_extrude(height=6, [0,0,1], 2) square(2); }.boundingbox);
echo(rot=render() { rotate(v=[0,0,1], 90) cube([4,1,1]); }.boundingbox);
"#;
    let mut echoes = eval_src(code).messages();
    echoes.retain(|m| m.starts_with("ECHO: "));
    assert_eq!(echoes, [
        "ECHO: cyl = [[-5, -5, 0], [5, 5, 10]]", "ECHO: sq = [[-1.5, -1.5], [1.5, 1.5]]",
        "ECHO: lx = [[0, 0, 0], [4, 4, 6]]", "ECHO: rot = [[-1, 0, 0], [0, 4, 1]]"])
       ;
}

// OpenSCAD 2026.11's other two named-argument warnings, checked against
// 2026.11-RC1 with the same calls: a name given twice, and a name filling a
// parameter a positional argument already filled. The last value wins.

fn count(w: &[String], needle: &str) -> usize {
    w.iter().filter(|s| s.contains(needle)).count()
}

#[test]
fn UnexpectedArgs__RepeatedAndOverridingNamesWarnOnEveryPath() {
    let decls = "module m(a) echo(a);\nfunction f(a) = a;\ng = function(a) a;\nfunction viaPlan() = f(a=1, a=2);\n";  // a compiled call site
    for (code, needle, times) in [
             ("m(a=1, a=2);", "argument \"a\" supplied more than once", 1),
             ("m(a=1, a=2, a=3);", "argument \"a\" supplied more than once", 2),
             ("m(1, a=2);", "argument \"a\" overrides positional argument", 1),
             ("echo(f(a=1, a=2));", "argument \"a\" supplied more than once", 1),
             ("echo(f(1, a=2));", "argument \"a\" overrides positional argument", 1),
             ("echo(g(a=1, a=2));", "argument \"a\" supplied more than once", 1),
             ("echo(viaPlan());", "argument \"a\" supplied more than once", 1),
             ("m($fn=1, $fn=2);", "argument \"$fn\" supplied more than once", 1),
             ("cube(size=1, size=2);", "argument \"size\" supplied more than once", 1),
             ("cube(1, size=2);", "argument \"size\" overrides positional argument", 1),
             ("translate(v=[1,0,0], v=[2,0,0]) cube(1);", "argument \"v\" supplied more than once", 1),
             ("echo(fragments(r=1, r=10));", "argument \"r\" supplied more than once", 1),
             ("echo(fragments(1, r=10));", "argument \"r\" overrides positional argument", 1),
         ] {
        let w = warnings_for(&format!("{decls}{code}"));
        assert_eq!(count(&w, needle), times);
    }
    // Unknown AND repeated: "not specified" for the first, "more than once"
    // for the second -- never "not specified" twice.
    let w = warnings_for(&format!("{decls}m(b=1, b=2);"));
    assert_eq!(count(&w, "variable \"b\" not specified as parameter"), 1);
    assert_eq!(count(&w, "argument \"b\" supplied more than once"), 1);
    // A positional argument AFTER the name skips it, as before: no warning.
    assert!(warnings_for("module n(a, b) {}\nn(a=1, 2);").is_empty());
    // object() and str() take any names: nothing to repeat.
    assert!(warnings_for("echo(object(a=1, a=2), str(a=1, a=1));").is_empty());
}

#[test]
fn UnexpectedArgs__TheLastRepeatedValueWins() {
    let e = eval_src("cube(size=1, size=2);\ntranslate(v=[1,0,0], v=[5,0,0]) cube(1);");
    assert_eq!(e.bodies.len(), 2);
    assert_near!(e.bodies[0].solid().volume(), 8.0, 1e-9);
    assert_near!(e.bodies[1].solid().bounding_box().min.x, 5.0, 1e-9);
    let mut echoes = eval_src("module m(a) echo(a);\nm(a=1, a=2);\necho(fragments(r=1, r=10));\necho(textmetrics(text=\"a\", text=\"bb\").size == textmetrics(\"bb\").size);").messages();
    echoes.retain(|m| m.starts_with("ECHO: "));
    assert_eq!(echoes, ["ECHO: 2", "ECHO: 30", "ECHO: true"]);
}

// Every argument is evaluated, a surplus or unknown one too, and all of them
// before the call complains about any -- a builtin module's as well.
#[test]
fn UnexpectedArgs__EveryArgumentIsEvaluatedBeforeTheWarnings() {
    let lines = |code: &str| -> Vec<String> {
        echoes(code).iter().map(|m| m.split(" in file ").next().unwrap().into()).collect()
    };
    let many = "WARNING: Too many unnamed arguments supplied";
    let unknown = "WARNING: variable \"zz\" not specified as parameter";
    let no_variable = "WARNING: Ignoring unknown variable \"nope\"";
    assert_eq!(
        lines("module m(a) echo(a); m(1, 2, echo(\"late\") 3, nope, zz = echo(\"named\") 4);"),
        ["ECHO: \"late\"", no_variable, "ECHO: \"named\"", many, unknown, "ECHO: 1"]
    );
    assert_eq!(
        lines("module m(a) echo(a); m(1, 2, a = echo(\"last\") 5);"),
        ["ECHO: \"last\"", many, "WARNING: argument \"a\" overrides positional argument", "ECHO: 5"]
    );
    assert_eq!(lines("v = module(a) { echo(a); }; v(1, echo(\"late\") 2);"), ["ECHO: \"late\"", many, "ECHO: 1"]);
    for call in [
        "cube(1, true, ",
        "translate([1, 0, 0], ",
        "color(\"red\", 1, ",
        "union(",
        "hull(",
        "linear_extrude(1, [0, 0, 1], 1, false, 0, 1, 1, 1, 1, ",
    ] {
        let code = format!("{call}echo(\"late\") 3, zz = nope) square(1);");
        assert_eq!(lines(&code), ["ECHO: \"late\"", no_variable, many, unknown], "{call}");
    }
}
