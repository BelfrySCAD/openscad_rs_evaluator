use crate::common::*;

// Mirrors the reference's TestDynExplicit + TestVariables::
// test_animation_t_set_via_viewport_params: EvalContext::dynExplicit
// distinguishes "the script itself assigned this $-variable" from "this
// $-variable is merely present in `dyn`" (e.g. $vp* seeded from the
// current camera via Evaluator::evaluate()'s viewportParams parameter, or
// $fn/$fa/$fs/$t/$parent_modules seeded from EvalContext::makeRoot's own
// defaults) -- used by a GUI host to decide whether a script's $vp*
// assignment should move the viewport camera, vs. leaving a manually-
// adjusted camera alone.
//
// Unlike the reference (whose own `ctx` is constructed inside evaluate()
// itself, forcing it to expose a separate `_root_ctx` escape hatch for
// tests to inspect post-evaluate dyn/dynExplicit state), this port's `ctx`
// is always caller-owned already -- these tests just inspect the same
// `ctx` object passed into evaluate() directly.

fn vp_seed() -> std::collections::HashMap<openscad_rs_parser::SharedString, Value> {
    [
        ("$vpt", Value::nums([0.0, 0.0, 0.0])),
        ("$vpr", Value::nums([55.0, 0.0, 25.0])),
        ("$vpd", Value::Num(140.0)),
        ("$vpf", Value::Num(22.5)),
    ]
    .map(|(k, v)| (k.into(), v))
    .into()
}

#[test]
fn ViewportParams__SeededValueIsPresentButNotExplicit() {
    let mut ev = Evaluator::default();
    let ast = parse_src("cube(10);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &vp_seed(), true).unwrap();
    assert!(ctx.dyn_.find("$vpt").is_some());
    assert!(ctx.dyn_.explicit_names().is_empty());
}

#[test]
fn ViewportParams__ScriptAssignmentIsExplicit() {
    let mut ev = Evaluator::default();
    let ast = parse_src("$vpt = [1, 2, 3]; cube(10);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &vp_seed(), true).unwrap();
    let items = as_list(ctx.dyn_.find("$vpt").unwrap());
    assert_eq!(items.len(), 3);
    assert_double_eq!(items[0].as_num().unwrap(), 1.0);
    assert_double_eq!(items[1].as_num().unwrap(), 2.0);
    assert_double_eq!(items[2].as_num().unwrap(), 3.0);
    assert_eq!(ctx.dyn_.explicit_names(), ["$vpt"]);
}

#[test]
fn ViewportParams__OnlyTheAssignedNameIsExplicit() {
    let mut ev = Evaluator::default();
    let ast = parse_src("$vpd = 50; cube(10);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &vp_seed(), true).unwrap();
    assert_eq!(ctx.dyn_.explicit_names(), ["$vpd"]);
    assert!(!(ctx.dyn_.is_explicit("$vpt")));
    assert!(ctx.dyn_.find("$vpt").is_some()); // still present (seeded), just not explicit
}

#[test]
fn ViewportParams__RegularSpecialVarAssignmentAlsoTracked() {
    let mut ev = Evaluator::default();
    let ast = parse_src("$fn = 64; cube(10);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap(); // no viewportParams at all
    assert_eq!(ctx.dyn_.explicit_names(), ["$fn"]);
}

#[test]
fn ViewportParams__AnimationTSetViaViewportParams() {
    let (log, mut ev) = logged_ev();
    let ast = parse_src("echo($t);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &[("$t".into(), Value::Num(0.25))].into(), true).unwrap();
    assert_eq!(log.last(), "ECHO: 0.25");
}

#[test]
fn ViewportParams__NoViewportParamsLeavesDefaultsUntouched() {
    let (log, mut ev) = logged_ev();
    let ast = parse_src("echo($t);");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ev.evaluate(&ast, &ctx, &Default::default(), true).unwrap();
    assert_eq!(log.last(), "ECHO: 0");
}
