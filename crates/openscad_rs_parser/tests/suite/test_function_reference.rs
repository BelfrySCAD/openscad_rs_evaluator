use crate::common::*;

// `function NAME`: a declared or builtin function as a value (BelfrySCAD
// #1190). `function (` starts a literal and `function NAME` a reference, so
// the two never conflict; like the literal, a reference is only ever the
// whole of `expr`.

fn ref_of(ast: &[NodeRef]) -> Typed<Reference> {
    cast!(FunctionReference, cast!(Assignment, ast[0]).expr)
}

#[test]
fn FunctionReference__ParsesAName() {
    let ast = parse_src("c = function cos;");
    let r = ref_of(&ast);
    assert_eq!(r.kind(), NodeKind::FunctionReference);
    assert_eq!(r.name, "cos");
}

#[test]
fn FunctionReference__SitsBesideTheLiteralAndTheDeclaration() {
    parse_src("function f(x) = x; g = function(x) x; h = function f;");
    parse_src("fs = [function sin, function cos]; t = c ? function sin : function cos;");
    parse_src("y = apply(function sq, 3);");
}

#[test]
fn FunctionReference__IsTheWholeOfAnExpressionLikeTheLiteral() {
    assert!(try_parse("x = function cos == c;").is_err());
    assert!(try_parse("x = function cos(60);").is_err());
    parse_src("x = (function cos) == c;");
}

#[test]
fn FunctionReference__ToStringRoundTrips() {
    let ast = parse_src("c = function cos;");
    assert_eq!(ast[0].to_string(), "c = function cos");
    ref_of(&parse_src(format!("{};", ast[0])));
    // Parenthesized as an operand, as a literal is.
    assert_eq!(parse_src("x = (function cos) == c;")[0].to_string(), "x = (function cos) == c");
}

#[test]
fn FunctionReference__JsonRoundTrips() {
    let back = ast_from_json_string(&ast_to_json_string(&parse_src("c = function cos;"), true, 2)).unwrap();
    let r = ref_of(&back);
    assert_eq!(r.name, "cos");
}

#[test]
fn FunctionReference__PrettyPrintReparses() {
    let out = to_openscad(&parse_src("c = function cos;"), 4);
    assert!(out.contains("function cos"));
}
