use crate::common::*;

#[test]
fn EvalContextRoot__SeedsDefaultDollarVars() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    assert_double_eq!(ctx.dyn_.find("$fn").unwrap().as_num().unwrap(), 0.0);
    assert_double_eq!(ctx.dyn_.find("$fa").unwrap().as_num().unwrap(), 12.0);
    assert_double_eq!(ctx.dyn_.find("$fs").unwrap().as_num().unwrap(), 2.0);
    assert_double_eq!(ctx.dyn_.find("$t").unwrap().as_num().unwrap(), 0.0);
    // Not seeded: OpenSCAD leaves $parent_modules unset at the top level.
    assert!(ctx.dyn_.find("$parent_modules").is_none());
    assert!(ctx.let_.items().is_empty());
}

#[test]
fn EvalContextWithScope__AliasesLetForSiblingVisibility() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let sibling1 = ctx.with_scope(Some(scope.id));
    let sibling2 = ctx.with_scope(Some(scope.id));

    sibling1.let_.set("a", Value::Num(5.0));
    // sibling2 shares the SAME underlying map (not a copy), so it must see
    // sibling1's write immediately -- the mechanism that makes
    // `a = 1; cube(a); a = 2;`-style sequential assignment visibility work.
    assert!(sibling2.let_.has("a"));
    assert_double_eq!(sibling2.let_.find("a").unwrap().as_num().unwrap(), 5.0);
    // ...and the root ctx itself, since withScope() aliases with `this`.
    assert_double_eq!(ctx.let_.find("a").unwrap().as_num().unwrap(), 5.0);
}

#[test]
fn EvalContextChildCtx__CopiesLetBreakingAliasingWithParent() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let child = ctx.child_ctx(CtxOverrides::default());
    child.let_.set("a", Value::Num(1.0));
    assert!(!(ctx.let_.has("a"))); // parent unaffected -- childCtx() snapshot-copies
}

#[test]
fn EvalContextChildCtx__ResetsDynPositionsButStillCopiesDyn() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ctx.dyn_positions.set("a", ast[0].clone()); // placeholder entry; only presence/absence matters here
    let child = ctx.child_ctx(CtxOverrides::default());
    assert!(child.dyn_positions.items().is_empty()); // fresh -- the reference's asymmetric child_ctx(CtxOverrides::default()) rule
    assert_double_eq!(child.dyn_.find("$fn").unwrap().as_num().unwrap(), 0.0); // dyn itself still copied
}

#[test]
fn EvalContextChildCtx__DefaultsToInheritingChildrenNodesNotResetting() {
    // Getting this backwards is a real shipped-bug class in the reference:
    // a children() forwarding chain silently swallowed under
    // `color(c) children();`-shaped user modules. See
    // openscad_evaluator/docs/evaluator.md's child_ctx(CtxOverrides::default()) entry.
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let mut ctx = EvalContext::make_root(&scope);
    let nodes = Rc::new(vec![ast[0].clone()]);
    ctx.children_nodes = nodes.clone();
    let child = ctx.child_ctx(CtxOverrides::default()); // no explicit override
    assert!(Rc::ptr_eq(&child.children_nodes, &nodes)); // same shared_ptr, inherited
}

#[test]
fn EvalContextCallCtx__IsolatesLetAndResetsChildrenNodes() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let mut ctx = EvalContext::make_root(&scope);
    ctx.let_.set("a", Value::Num(1.0));
    ctx.children_nodes = Rc::new(vec![ast[0].clone()]);

    let call = ctx.call_ctx(CtxOverrides::default());
    assert!(call.let_.items().is_empty());          // isolated variable scope
    assert!(call.children_nodes.is_empty()); // reset, NOT inherited (unlike childCtx())
    assert_double_eq!(call.dyn_.find("$fn").unwrap().as_num().unwrap(), 0.0); // $-vars stay dynamically scoped
}

#[test]
fn EvalContextChildCtx__ValueOnlyDynWriteDoesNotClearAncestorsExplicitFlag() {
    // dyn/dynExplicit now share one underlying trail (scope_trail.hpp's
    // DynValueView/DynExplicitView) purely to cut allocations -- this
    // must not change observable behavior. A value-only write (e.g. a
    // parameter default, or applyDefaults' own $fn={}) at a NESTED level
    // must not clobber an ANCESTOR's already-explicit flag for that same
    // name: dynExplicit's own ancestry-visible answer for "$fn" has to
    // stay true even though a later, deeper level only ever touched dyn.
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ctx.dyn_.set("$fn", Value::Num(64.0));
    ctx.dyn_.set_explicit("$fn", true); // script explicitly assigned $fn=64

    let child = ctx.child_ctx(CtxOverrides::default());
    child.dyn_.set("$fn", Value::Num(12.0)); // value-only write, e.g. a default -- dynExplicit untouched here

    assert_double_eq!(child.dyn_.find("$fn").unwrap().as_num().unwrap(), 12.0);   // new value visible
    assert!(child.dyn_.is_explicit("$fn"));                     // still explicit, inherited from ctx
}

#[test]
fn EvalContextLetChildCtx__CopiesLetIndependentlyOfParent() {
    let ast = parse_src("x = 1;");
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    ctx.let_.set("a", Value::Num(1.0));

    let let_ctx = ctx.let_child_ctx();
    let_ctx.let_.set("a", Value::Num(2.0));
    assert_double_eq!(ctx.let_.find("a").unwrap().as_num().unwrap(), 1.0); // parent's binding untouched
    assert_double_eq!(let_ctx.let_.find("a").unwrap().as_num().unwrap(), 2.0);
}
