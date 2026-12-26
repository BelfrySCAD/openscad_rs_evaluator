use crate::common::*;

// `render()` in EXPRESSION position: `obj = render() { cube(1); };`
//
// The statement form (`render() cube(1);`) is deliberately UNCHANGED -- it
// still parses to a plain ModularCall named "render", so everything
// downstream (builtin dispatch, the argument allowlist, json_io) sees what
// it always saw. Only the expression form is new, and it exists at all
// because LALR(1) cannot otherwise tell `render(` in expression position
// apart from a function call -- hence `render` being a reserved keyword.

fn render_expr_of(ast: &[NodeRef]) -> Typed<RenderExpression> {
    cast!(RenderExpression, cast!(Assignment, ast[0]).expr)
}

// -- The expression form --------------------------------------------------

#[test]
fn RenderExpression__ParsesInAssignment() {
    let ast = parse_src("obj = render() { cube(1); };");
    assert_eq!(ast.len(), 1);
    let r = render_expr_of(&ast);
    assert_eq!(r.kind(), NodeKind::RenderExpression);
    assert!(r.arguments.is_empty());
    assert_eq!(r.children.len(), 1);
    assert_eq!(r.children[0].kind(), NodeKind::ModularCall);
}

#[test]
fn RenderExpression__ParsesTheOriginalMotivatingExample() {
    // A trailing `}` child needs no `;` of its own, so this form -- unlike a
    // bare call -- terminates its enclosing assignment cleanly.
    let ast = parse_src("obj = render() difference() { cube(100); sphere(20); };");
    assert_eq!(ast.len(), 1);
    let r = render_expr_of(&ast);
    assert_eq!(r.children.len(), 1);
    let diff = cast!(ModularCall, r.children[0]);
    assert_eq!(diff.name.name, "difference");
    assert_eq!(diff.children.len(), 2);
}

#[test]
fn RenderExpression__SupportsMemberAccess() {
    // Lives in `primary`, not `expr`, precisely so the existing
    // `postfix "." NAME` rule applies.
    let ast = parse_src("v = render() { cube(1); }.volume;");
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    let member = cast!(PrimaryMember, a.expr);
    assert_eq!(member.member.name, "volume");
    assert_eq!(member.left.kind(), NodeKind::RenderExpression);
}

#[test]
fn RenderExpression__TakesArguments() {
    let ast = parse_src("obj = render($fn=32) { sphere(10); };");
    let r = render_expr_of(&ast);
    assert_eq!(r.arguments.len(), 1);
    let named = cast!(NamedArgument, r.arguments[0]);
    assert_eq!(named.name.name, "$fn");
}

#[test]
fn RenderExpression__AcceptsEmptyAndMultipleChildren() {
    assert_eq!(render_expr_of(&parse_src("e = render() { };")).children.len(), 0);
    assert_eq!(render_expr_of(&parse_src("m = render() { cube(1); sphere(2); cylinder(3); };")).children.len(), 3);
}

#[test]
fn RenderExpression__WorksAsArgumentAndListElement() {
    parse_src("echo(render() { cube(1); });");
    parse_src("v = [render() { cube(1); }, render() { sphere(2); }];");
    parse_src("v = 1 + render() { cube(1); }.volume;");
    parse_src("function f(a) = render() { cube(a); }.volume;");
    parse_src("v = [for (i = [0:2]) render() { cube(i); }];");
}

// -- The statement form is untouched --------------------------------------

#[test]
fn RenderExpression__StatementFormIsStillAModularCall() {
    let ast = parse_src("render() cube(1);");
    assert_eq!(ast.len(), 1);
    let call = cast!(ModularCall, ast[0]);
    assert_eq!(call.kind(), NodeKind::ModularCall);
    assert_eq!(call.name.name, "render");
    assert_eq!(call.children.len(), 1);
}

#[test]
fn RenderExpression__StatementFormKeepsArgumentsAndModifiers() {
    let ast = parse_src("render(convexity=4) cube(1);\n#render() sphere(2);\nrender() { cube(1); sphere(2); }");
    assert_eq!(ast.len(), 3);
    let with_args = cast!(ModularCall, ast[0]);
    assert_eq!(with_args.arguments.len(), 1);
    assert_eq!(ast[1].kind(), NodeKind::ModularModifierHighlight);
    let braced = cast!(ModularCall, ast[2]);
    assert_eq!(braced.children.len(), 2);
}

// -- The sharp edge, asserted on purpose ----------------------------------

#[test]
fn RenderExpression__BareCallChildDoesNotTerminateTheAssignment() {
    // `cube(1);` IS the child_statement, semicolon included, so the enclosing
    // assignment is left unterminated. Inherent to OpenSCAD's grammar, not a
    // choice this implementation makes. The braced form is the documented
    // idiom; this test exists so the behaviour is pinned rather than
    // rediscovered.
    assert!(try_parse("obj = render() cube(1);").is_err());
    parse_src("obj = render() { cube(1); };");
}

// -- Reserving the keyword has costs; pin them ----------------------------

#[test]
fn RenderExpression__RenderIsNowAReservedWord() {
    assert!(try_parse("render = 1;").is_err());
    assert!(try_parse("module render() { cube(1); }").is_err());
    assert!(try_parse("function render() = 1;").is_err());
    assert!(try_parse("cube(render=1);").is_err());
    assert!(try_parse("x = obj.render;").is_err());
}

#[test]
fn RenderExpression__DollarRenderIsStillAnOrdinaryName() {
    // keywordTable() is keyed on the full IDENT text, `$` included.
    parse_src("$render = 1;");
}

// -- Round-trips ----------------------------------------------------------

#[test]
fn RenderExpression__PrettyPrintOutputReparses() {
    // The whole point: emitted source must parse back. toString()'s own
    // child rendering follows the reference's terminator-free format, so
    // fmtExpr has a dedicated arm that uses fmtBlock instead -- if that arm
    // regresses, the second parse below throws.
    let src =
        "obj = render() difference() { cube(100); sphere(20); };\nv = render() { cube(1); }.volume;\nw = render($fn = 32) { x = 5; cube(x); };\ne = render() { };\nrender() cube(9);\n";
    let once = to_openscad(&parse_src(src), 4);
    let twice = to_openscad(&parse_src(&once), 4);
    assert_eq!(once, twice);
}

#[test]
fn RenderExpression__ToStringIsReparseable() {
    let ast = parse_src("obj = render($fn = 32) { cube(1); sphere(2); };");
    let r = render_expr_of(&ast);
    assert_eq!(r.to_string(), "render($fn = 32) { cube(1); sphere(2); }");
    parse_src(format!("y = {};", r.node()));
}

#[test]
fn RenderExpression__JsonRoundTrip() {
    let src =
        "obj = render() difference() { cube(100); sphere(20); };\nw = render($fn = 32) { x = 5; cube(x); };\ne = render() { };\n";
    let ast = parse_src(src);
    let before = to_openscad(&ast, 4);
    let rebuilt = ast_from_json_string(&ast_to_json_string(&ast, true, 2)).unwrap();
    assert_eq!(before, to_openscad(&rebuilt, 4));
}

// -- Scope ----------------------------------------------------------------

#[test]
fn RenderExpression__HoistsAssignmentsInItsChildBlock() {
    // buildScope() must call collectHoistedDeclarations, exactly as
    // ModularCall does, or `x` below resolves to nothing.
    parse_src("obj = render() { cube(x); x = 5; };");
}
