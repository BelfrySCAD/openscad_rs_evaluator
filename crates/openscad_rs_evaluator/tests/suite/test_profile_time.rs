use crate::common::*;

// profile_time(): `profile_time(label) { ... }` prints its children's script
// and geometry time; `x = profile_time(label) expr;` prints how long `expr`
// took and evaluates to its value.

fn profile_lines(all: &[String]) -> Vec<String> {
    all.iter().filter(|m| m.starts_with("PROFILE: ")).cloned().collect()
}

#[test]
fn ProfileTime__ExpressionFormYieldsTheBodysValueAndReportsIt() {
    let e = eval_src("x = profile_time(\"sum\") 1 + 2; echo(x = x);");
    let msgs = e.messages();
    let p = profile_lines(&msgs);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("PROFILE: sum: "));
    assert!(p[0].contains(" ms") || p[0].contains(" \u{b5}s"));
    assert!(msgs.iter().any(|m| m == "ECHO: x = 3"));
}

#[test]
fn ProfileTime__ExpressionFormWorksInsideAFunction() {
    let e = eval_src("function f(n) = profile_time(\"f\") n * 2; echo(v = f(21));");
    let msgs = e.messages();
    assert_eq!(profile_lines(&msgs).len(), 1);
    assert!(msgs.iter().any(|m| m == "ECHO: v = 42"));
}

// As the statement form, and every other call: the last label counts, and a
// repeated, unknown or surplus argument warns.
#[test]
fn ProfileTime__ExpressionFormReadsItsArgumentsAsTheStatementFormDoes() {
    for (x, y, body) in [("x = ", "y = ", "3;"), ("", "", "cube(1);")] {
        let msgs = echoes(&format!(
            "{x}profile_time(label=\"a\", label=\"b\") {body} {y}profile_time(\"c\", 1, label=\"d\", zz=2) {body}"
        ));
        let warned: Vec<&str> =
            msgs.iter().filter_map(|m| m.strip_prefix("WARNING: ")?.split(" in file ").next()).collect();
        assert_eq!(warned, [
            "argument \"label\" supplied more than once",
            "Too many unnamed arguments supplied",
            "argument \"label\" overrides positional argument",
            "variable \"zz\" not specified as parameter",
        ]);
        let p = profile_lines(&msgs);
        assert_eq!(p.len(), 2);
        assert!(p[0].contains("PROFILE: b: "));
        assert!(p[1].contains("PROFILE: d: "));
    }
}

#[test]
fn ProfileTime__WithoutALabelItNamesTheLine() {
    let e = eval_src("\n\nx = profile_time() 1;");
    let msgs = e.messages();
    let p = profile_lines(&msgs);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("PROFILE: line 3"));
}

#[test]
fn ProfileTime__ModuleFormReportsScriptAndGeometry() {
    let e = eval_src("profile_time(\"parts\") { cube(1); translate([3,0,0]) sphere(1); }");
    let msgs = e.messages();
    let p = profile_lines(&msgs);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("PROFILE: parts: "));
    assert!(p[0].contains("(script "));
    assert!(p[0].contains(", geometry "));
    assert!(!(p[0].contains("cached")));
    // Its children's geometry passes straight through.
    assert_eq!(e.bodies.len(), 2);
}

#[test]
fn ProfileTime__NamedLabelIsAccepted() {
    let e = eval_src("profile_time(label=\"n\") cube(1);");
    let msgs = e.messages();
    let p = profile_lines(&msgs);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("PROFILE: n: "));
    for m in msgs {
        assert!(!(m.contains("WARNING")));
    }
}

#[test]
fn ProfileTime__ACacheHitSaysSo() {
    let cache = Arc::new(ManifoldCache::default());
    let src = "profile_time(\"c\") cube(2);";
    let first = eval_src_with_cache(src, &cache).messages();
    let second = eval_src_with_cache(src, &cache).messages();
    assert_eq!(profile_lines(&first).len(), 1);
    assert!(!(profile_lines(&first)[0].contains("cached")));
    assert_eq!(profile_lines(&second).len(), 1);
    assert!(profile_lines(&second)[0].contains("geometry cached"));
}

#[test]
fn ProfileTime__ACacheHitAboveItStillReportsIt() {
    // The hit is at translate(), so generation never reaches profile_time().
    let cache = Arc::new(ManifoldCache::default());
    let src = "translate([1,0,0]) profile_time(\"inner\") cube(2);";
    eval_src_with_cache(src, &cache);
    let second = eval_src_with_cache(src, &cache).messages();
    let p = profile_lines(&second);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("PROFILE: inner: "));
    assert!(p[0].contains("geometry cached"));
}

#[test]
fn ProfileTime__ResolveOnlyReportsScriptTimeAlone() {
    let ast = parse_src("profile_time(\"r\") cube(1);");
    let scope = build_scopes(&ast);
    let (log, mut ev) = logged_ev();
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), false).unwrap();
    let p = profile_lines(&log.all());
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("(no geometry built)"));
}

#[test]
fn ProfileTime__IsAFeature() {
    let e = eval_src("echo(supported_feature(\"profile-time\"));");
    let msgs = e.messages();
    assert!(msgs.iter().any(|m| m == "ECHO: 1"));
}

#[test]
fn ProfileTime__ExpressionFormRunsInsideAFunction() {
    let msgs = eval_src("function g(n) = n <= 0 ? 0 : profile_time(\"g\") n + g(n - 1); echo(v = g(4));").messages();
    assert_eq!(profile_lines(&msgs).len(), 4);
    assert!(msgs.iter().any(|m| m == "ECHO: v = 10"));
}

#[test]
fn ProfileTime__UnderAMillisecondIsInMicroseconds() {
    assert_eq!(openscad_rs_evaluator::csg_generate::format_ms(0.0047), "4.7 µs");   // UTF-8 bytes, not the literal: MSVC once wrote 0xB5
    assert_eq!(openscad_rs_evaluator::csg_generate::format_ms(0.5), "500.0 µs");
    assert_eq!(openscad_rs_evaluator::csg_generate::format_ms(12.4), "12.40 ms");
}
