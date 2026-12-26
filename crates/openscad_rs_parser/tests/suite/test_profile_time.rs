use crate::common::*;

// `profile_time()`: the statement form times its children, the expression
// form (`x = profile_time("label") expr;`) its body. `profile_time` is a
// reserved keyword only because the expression form would otherwise be
// indistinguishable from a function call; the statement form is a plain
// ModularCall, so builtin dispatch downstream sees an ordinary module.

fn profile_of(ast: &[NodeRef]) -> Typed<ArgsBody> {
    cast!(ProfileTimeOp, cast!(Assignment, ast[0]).expr)
}

#[test]
fn ProfileTime__StatementFormIsAPlainModularCall() {
    let ast = parse_src("profile_time(\"gears\") { cube(1); sphere(2); }");
    assert_eq!(ast.len(), 1);
    let call = cast!(ModularCall, ast[0]);
    assert_eq!(call.name.name, "profile_time");
    assert_eq!(call.arguments.len(), 1);
    assert_eq!(call.children.len(), 2);
}

#[test]
fn ProfileTime__ExpressionFormWrapsItsBody() {
    let ast = parse_src("x = profile_time(\"sum\") 1 + 2;");
    let p = profile_of(&ast);
    assert_eq!(p.kind(), NodeKind::ProfileTimeOp);
    assert_eq!(p.arguments.len(), 1);
    assert_eq!(p.body.kind(), NodeKind::AdditionOp);
}

#[test]
fn ProfileTime__ExpressionFormAllowsNoLabel() {
    let ast = parse_src("x = profile_time() f(3);");
    let p = profile_of(&ast);
    assert!(p.arguments.is_empty());
}

#[test]
fn ProfileTime__ExpressionFormNeedsABody() {
    assert!(try_parse("x = profile_time(\"a\");").is_err());
}

#[test]
fn ProfileTime__IsReserved() {
    assert!(try_parse("profile_time = 1;").is_err());
    assert!(try_parse("function profile_time() = 1;").is_err());
    assert!(try_parse("module profile_time() {}").is_err());
    // `$profile_time` is a different identifier and stays usable.
    parse_src("$profile_time = 1;");
}

#[test]
fn ProfileTime__ToStringRoundTrips() {
    let ast = parse_src("x = profile_time(\"a\") 1 + 2;");
    assert_eq!(ast[0].to_string(), "x = profile_time(\"a\") 1 + 2");
    profile_of(&parse_src(format!("{};", ast[0])));
}

#[test]
fn ProfileTime__JsonRoundTrips() {
    let ast = parse_src("x = profile_time(\"a\") 1 + 2;");
    let back = ast_from_json_string(&ast_to_json_string(&ast, true, 2)).unwrap();
    let p = profile_of(&back);
    assert_eq!(p.body.kind(), NodeKind::AdditionOp);
}

#[test]
fn ProfileTime__PrettyPrintReparses() {
    for src in ["x = profile_time(\"a\") 1 + 2;",
                            "profile_time(\"g\") { cube(1); }"] {
        let ast = parse_src(src);
        let out = to_openscad(&ast, 4);
        assert!(out.contains("profile_time(\""));
        parse_src(out);
    }
}
