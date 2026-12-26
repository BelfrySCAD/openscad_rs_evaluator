use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_functions.py.

// -- Function declarations --------------------------------------------

#[test]
fn FunctionDeclarations__SimpleFunction() {
    let ast = parse_src("function add(a, b) = a + b;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.name.name, "add");
    assert_eq!(f.parameters.len(), 2);
    assert!(is!(AdditionOp, f.expr));
}

#[test]
fn FunctionDeclarations__FunctionWithDefaults() {
    let ast = parse_src("function foo(x, y=10) = x + y;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert!(f.parameters[0].default_value.is_none());
    assert!(f.parameters[1].default_value.is_some());
}

#[test]
fn FunctionDeclarations__FunctionNoParams() {
    let ast = parse_src("function pi() = 3.14159;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.parameters.len(), 0);
}

#[test]
fn FunctionDeclarations__FunctionStr() {
    let ast = parse_src("function add(a, b) = a + b;");
    let s = ast[0].to_string();
    assert!(s.contains("function"));
    assert!(s.contains("add"));
}

#[test]
fn FunctionDeclarations__FunctionComplexExpression() {
    let ast = parse_src("function complex(x) = x * 2 + sin(x) * cos(x);");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.name.name, "complex");
}

#[test]
fn FunctionDeclarations__FunctionTernary() {
    let ast = parse_src("function abs(x) = x >= 0 ? x : -x;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert!(is!(TernaryOp, f.expr));
}

#[test]
fn FunctionDeclarations__FunctionWithLet() {
    let ast = parse_src("function test(x) = let(y = x * 2) y + 1;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert!(is!(LetOp, f.expr));
}

// -- Function literals --------------------------------------------------

#[test]
fn FunctionLiteral__Basic() {
    let ast = parse_src("x = function(a) a * 2;");
    let a = cast!(Assignment, ast[0]);
    let fl = cast!(FunctionLiteral, a.expr);
    assert_eq!(fl.parameters.len(), 1);
    assert!(is!(MultiplicationOp, fl.body));
}

#[test]
fn FunctionLiteral__NoParams() {
    let ast = parse_src("x = function() 42;");
    let fl = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert_eq!(fl.parameters.len(), 0);
}

#[test]
fn FunctionLiteral__TwoParams() {
    let ast = parse_src("x = function(a, b) a + b;");
    let fl = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert_eq!(fl.parameters.len(), 2);
}

#[test]
fn FunctionLiteral__ThreeParams() {
    let ast = parse_src("x = function(a, b, c) a + b + c;");
    let fl = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert_eq!(fl.parameters.len(), 3);
}

#[test]
fn FunctionLiteral__ParamsWithDefaults() {
    let ast = parse_src("x = function(a, b=2, c=3) a + b + c;");
    let fl = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert_eq!(fl.parameters.len(), 3);
    assert!(fl.parameters[0].default_value.is_none());
    assert!(fl.parameters[1].default_value.is_some());
    assert!(fl.parameters[2].default_value.is_some());
}

#[test]
fn FunctionLiteral__Str() {
    let ast = parse_src("x = function(a) a;");
    let fl = cast!(Assignment, ast[0]).expr.clone();
    assert!(fl.to_string().contains("function"));
}

#[test]
fn FunctionLiteral__CallOnLiteral() {
    let ast = parse_src("x = (function(a) a * 2)(5);");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(PrimaryCall, a.expr));
}

// -- Function calls -----------------------------------------------------

#[test]
fn FunctionCall__NoArgs() {
    let ast = parse_src("x = test();");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(PrimaryCall, a.expr));
}

#[test]
fn FunctionCall__SingleArg() {
    let ast = parse_src("x = test(5);");
    assert!(is!(PrimaryCall, cast!(Assignment, ast[0]).expr));
}

#[test]
fn FunctionCall__MultipleArgs() {
    let ast = parse_src("x = add(1, 2);");
    assert!(is!(PrimaryCall, cast!(Assignment, ast[0]).expr));
}

#[test]
fn FunctionCall__NamedArgs() {
    let ast = parse_src("x = test(x=1, y=2);");
    assert!(is!(PrimaryCall, cast!(Assignment, ast[0]).expr));
}

#[test]
fn FunctionCall__MixedArgs() {
    let ast = parse_src("x = test(1, y=2);");
    assert!(is!(PrimaryCall, cast!(Assignment, ast[0]).expr));
}

#[test]
fn FunctionCall__Nested() {
    let ast = parse_src("x = add(multiply(2, 3), 4);");
    assert!(is!(PrimaryCall, cast!(Assignment, ast[0]).expr));
}

#[test]
fn FunctionCall__InExpression() {
    let ast = parse_src("x = add(1, 2) * 3;");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(MultiplicationOp, a.expr));
}

// -- Function declaration details ----------------------------------------

#[test]
fn FunctionDeclarationDetailed__OneParamNoDefault() {
    let ast = parse_src("function foo(x) = x;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.parameters.len(), 1);
    assert_eq!(f.parameters[0].name.name, "x");
    assert!(f.parameters[0].default_value.is_none());
    assert!(is!(Identifier, f.expr));
}

#[test]
fn FunctionDeclarationDetailed__OneParamWithDefault() {
    let ast = parse_src("function foo(x=10) = x;");
    let f = cast!(FunctionDeclaration, ast[0]);
    let n = cast!(NumberLiteral, f.parameters[0].default_value);
    assert_eq!(n.val, 10.0);
}

#[test]
fn FunctionDeclarationDetailed__TwoParamsNoDefaults() {
    let ast = parse_src("function foo(x, y) = x + y;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.parameters.len(), 2);
    assert!(f.parameters[0].default_value.is_none());
    assert!(f.parameters[1].default_value.is_none());
}

#[test]
fn FunctionDeclarationDetailed__TwoParamsWithDefaults() {
    let ast = parse_src("function foo(x=1, y=2) = x + y;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(cast!(NumberLiteral, f.parameters[0].default_value).val, 1.0);
    assert_eq!(cast!(NumberLiteral, f.parameters[1].default_value).val, 2.0);
}

#[test]
fn FunctionDeclarationDetailed__MixedParams() {
    let ast = parse_src("function foo(x, y=2, z) = x + y + z;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.parameters.len(), 3);
    assert!(f.parameters[0].default_value.is_none());
    assert!(f.parameters[1].default_value.is_some());
    assert!(f.parameters[2].default_value.is_none());
}
