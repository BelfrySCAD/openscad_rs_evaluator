use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_ast_generation.py.
//
// This file heavily overlaps with test_expressions.py, test_vectors.py,
// test_modules.py, test_control.py, and test_functions.py (many identical
// test names/cases). Rather than duplicate those, this file ports only the
// coverage that's genuinely NEW here: source-position tracking, detailed
// logical/bitwise-not precedence, argument/parameter/element COUNT SWEEPS
// (0-3 patterns for PrimaryCall/ModularCall/EchoOp/ModularEcho/
// ModularAssert/ListComprehension/LetOp not exercised as systematically
// elsewhere), and multi-node integration scenarios.

// -- Position tracking --------------------------------------------------

#[test]
fn PositionASTNodes__DefaultOrigin() {
    let ast = parse_src("x = 42;");
    assert_eq!(ast[0].position().origin, "<string>");
    assert!(ast[0].position().line >= 1);
    assert!(ast[0].position().column >= 1);
}

#[test]
fn PositionASTNodes__CustomOrigin() {
    let ast = parse_ast("x = 42;", "test.scad", None).unwrap();
    assert_eq!(ast[0].position().origin, "test.scad");
}

#[test]
fn PositionASTNodes__EveryNodeSharesOneOriginBuffer() {
    // A path past every std::string inline buffer, so a copy would show.
    let path = "/a/path/long/enough/to/need/the/heap/test.scad";
    let ast = parse_ast("x = 42;\ny = x + 1;", &path, None).unwrap();
    assert_eq!(ast.len(), 2);
    assert_eq!(ast[0].position().origin, path);
    assert_eq!(ast[0].position().origin.as_ptr(), ast[1].position().origin.as_ptr());
}

#[test]
fn PositionASTNodes__LineColumn() {
    let ast = parse_src("x = 42;");
    assert_eq!(ast[0].position().line, 1);
    assert!(ast[0].position().column >= 1);
}

#[test]
fn PositionASTNodes__Multiline() {
    let ast = parse_src("x = 1;\ny = 2;");
    assert_eq!(ast[0].position().line, 1);
    assert_eq!(ast[1].position().line, 2);
}

#[test]
fn PositionASTNodes__PreservesAcrossExpressions() {
    let ast = parse_src("x = 1 + 2;");
    let a = cast!(Assignment, ast[0]);
    // Position is a value member, always present; this just confirms the
    // expr's own span was populated (non-default), matching the source.
    assert!(a.expr.position().line >= 1);
}

#[test]
fn PositionASTNodes__OnModuleDeclaration() {
    let ast = parse_src("module foo() { cube(1); }");
    assert_eq!(ast[0].position().line, 1);
}

#[test]
fn PositionASTNodes__OnFunctionDeclaration() {
    let ast = parse_src("function add(a, b) = a + b;");
    assert_eq!(ast[0].position().line, 1);
}

#[test]
fn PositionASTNodes__OnModularCall() {
    let ast = parse_src("cube(10);");
    assert!(ast[0].position().line >= 1);
}

#[test]
fn PositionASTNodes__OriginAppliesToAllNodes() {
    let ast = parse_ast("x = 1;\ny = 2;", "test.scad", None).unwrap();
    for node in ast {
        assert_eq!(node.position().origin, "test.scad");
    }
}

// -- Complex integration scenarios ---------------------------------------

#[test]
fn ComplexASTNodes__NestedArithmetic() {
    let e = cast!(MultiplicationOp, E("(a + b) * (c - d)"));
    assert!(is!(AdditionOp, e.left));
    assert!(is!(SubtractionOp, e.right));
}

#[test]
fn ComplexASTNodes__DeeplyNestedExpression() {
    let e = cast!(AdditionOp, E("a + b * c + d"));
    let inner = cast!(AdditionOp, e.left);
    assert!(is!(MultiplicationOp, inner.right));
}

#[test]
fn ComplexASTNodes__ChainedFunctionCalls() {
    let e = cast!(PrimaryCall, E("foo(1)(2)(3)"));
    let mid = cast!(PrimaryCall, e.left);
    assert!(is!(PrimaryCall, mid.left));
}

#[test]
fn ComplexASTNodes__ComplexModule() {
    let ast = parse_src("module box(size, center=true) {\n    cube(size, center=center);\n    translate([0, 0, size])\n        sphere(r=size/2);\n}");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.name.name, "box");
    assert_eq!(m.parameters.len(), 2);
    assert_eq!(m.children.len(), 2);
}

#[test]
fn ComplexASTNodes__ComplexFunction() {
    let ast = parse_src("function dist(a, b) = sqrt((a[0]-b[0])^2 + (a[1]-b[1])^2);");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.name.name, "dist");
    assert_eq!(f.parameters.len(), 2);
}

#[test]
fn ComplexASTNodes__NestedModuleCalls() {
    let ast = parse_src("difference() { cube(10); translate([2,2,2]) cube(6); }");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.name.name, "difference");
    assert_eq!(c.children.len(), 2);
}

#[test]
fn ComplexASTNodes__ForWithIf() {
    let ast = parse_src("for (i=[0:10]) if (i > 5) cube(i);");
    let f = cast!(ModularFor, ast[0]);
    assert_eq!(f.body.len(), 1);
    assert!(is!(ModularIf, f.body[0]));
}

#[test]
fn ComplexASTNodes__MixedStatements() {
    let ast = parse_src("use <BOSL2/std.scad>\nx = 10;\nmodule foo() { cube(x); }\nfunction bar(a) = a * 2;\nfoo();");
    assert_eq!(ast.len(), 5);
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(Assignment, ast[1]));
    assert!(is!(ModuleDeclaration, ast[2]));
    assert!(is!(FunctionDeclaration, ast[3]));
    assert!(is!(ModularCall, ast[4]));
}

// -- Logical not (detailed precedence) ------------------------------------

#[test]
fn LogicalNotAST__NotTrue() {
    let e = cast!(LogicalNotOp, E("!true"));
    let b = cast!(BooleanLiteral, e.expr);
    assert!(b.val);
}
#[test]
fn LogicalNotAST__NotFalse() {
    let e = cast!(LogicalNotOp, E("!false"));
    assert!(!(cast!(BooleanLiteral, e.expr).val));
}
#[test]
fn LogicalNotAST__NotIdentifier() {
    let e = cast!(LogicalNotOp, E("!x"));
    assert_eq!(cast!(Identifier, e.expr).name, "x");
}
#[test]
fn LogicalNotAST__NotDouble() {
    let e = cast!(LogicalNotOp, E("!!x"));
    let inner = cast!(LogicalNotOp, e.expr);
    assert!(is!(Identifier, inner.expr));
}
#[test]
fn LogicalNotAST__NotEquality() {
    let e = cast!(LogicalNotOp, E("!(a == b)"));
    assert!(is!(EqualityOp, e.expr));
}
#[test]
fn LogicalNotAST__NotInequality() {
    let e = cast!(LogicalNotOp, E("!(a != b)"));
    assert!(is!(InequalityOp, e.expr));
}
#[test]
fn LogicalNotAST__NotComparison() {
    let e = cast!(LogicalNotOp, E("!(a > b)"));
    assert!(is!(GreaterThanOp, e.expr));
}
#[test]
fn LogicalNotAST__NotBindsTighterThanAnd() {
    let e = cast!(LogicalAndOp, E("!a && b"));
    assert!(is!(LogicalNotOp, e.left));
    assert!(is!(Identifier, e.right));
}
#[test]
fn LogicalNotAST__NotBindsTighterThanOr() {
    let e = cast!(LogicalOrOp, E("!a || b"));
    assert!(is!(LogicalNotOp, e.left));
}
#[test]
fn LogicalNotAST__NotBothSidesOfAnd() {
    let e = cast!(LogicalAndOp, E("!a && !b"));
    assert!(is!(LogicalNotOp, e.left));
    assert!(is!(LogicalNotOp, e.right));
}
#[test]
fn LogicalNotAST__NotInTernaryCondition() {
    let e = cast!(TernaryOp, E("!a ? b : c"));
    assert!(is!(LogicalNotOp, e.condition));
}
#[test]
fn LogicalNotAST__NotInTernaryBranch() {
    let e = cast!(TernaryOp, E("a ? !b : !c"));
    assert!(is!(LogicalNotOp, e.true_expr));
    assert!(is!(LogicalNotOp, e.false_expr));
}
#[test]
fn LogicalNotAST__NotInIfCondition() {
    let ast = parse_src("if (!x) cube(1);");
    let if_node = cast!(ModularIf, ast[0]);
    assert!(is!(LogicalNotOp, if_node.condition));
}
#[test]
fn LogicalNotAST__StrSimple() { assert_eq!(E("!x").to_string(), "!x"); }
#[test]
fn LogicalNotAST__StrDouble() { assert_eq!(E("!!x").to_string(), "!!x"); }

// -- Bitwise not (detailed precedence) ------------------------------------

#[test]
fn BitwiseNotAST__NotNumber() {
    let e = cast!(BitwiseNotOp, E("~42"));
    assert_eq!(cast!(NumberLiteral, e.expr).val, 42.0);
}
#[test]
fn BitwiseNotAST__NotIdentifier() {
    let e = cast!(BitwiseNotOp, E("~x"));
    assert_eq!(cast!(Identifier, e.expr).name, "x");
}
#[test]
fn BitwiseNotAST__NotDouble() {
    let e = cast!(BitwiseNotOp, E("~~x"));
    assert!(is!(BitwiseNotOp, e.expr));
}
#[test]
fn BitwiseNotAST__NotParenthesizedAddition() {
    let e = cast!(BitwiseNotOp, E("~(a + b)"));
    assert!(is!(AdditionOp, e.expr));
}
#[test]
fn BitwiseNotAST__NotParenthesizedShift() {
    let e = cast!(BitwiseNotOp, E("~(a << b)"));
    assert!(is!(BitwiseShiftLeftOp, e.expr));
}
#[test]
fn BitwiseNotAST__NotBindsTighterThanBitwiseAnd() {
    let e = cast!(BitwiseAndOp, E("~a & b"));
    assert!(is!(BitwiseNotOp, e.left));
}
#[test]
fn BitwiseNotAST__NotBindsTighterThanBitwiseOr() {
    let e = cast!(BitwiseOrOp, E("~a | b"));
    assert!(is!(BitwiseNotOp, e.left));
}
#[test]
fn BitwiseNotAST__NotBothSidesOfAnd() {
    let e = cast!(BitwiseAndOp, E("~a & ~b"));
    assert!(is!(BitwiseNotOp, e.left));
    assert!(is!(BitwiseNotOp, e.right));
}
#[test]
fn BitwiseNotAST__StrSimple() { assert_eq!(E("~x").to_string(), "~x"); }
#[test]
fn BitwiseNotAST__StrDouble() { assert_eq!(E("~~x").to_string(), "~~x"); }

// -- Mixed logical/bitwise not --------------------------------------------

#[test]
fn MixedNotOperatorsAST__BitwiseNotOfLogicalNot() {
    let e = cast!(BitwiseNotOp, E("~!x"));
    let inner = cast!(LogicalNotOp, e.expr);
    assert!(is!(Identifier, inner.expr));
}
#[test]
fn MixedNotOperatorsAST__LogicalNotOfBitwiseNot() {
    let e = cast!(LogicalNotOp, E("!~x"));
    let inner = cast!(BitwiseNotOp, e.expr);
    assert!(is!(Identifier, inner.expr));
}
#[test]
fn MixedNotOperatorsAST__ThreeLevelsOfNesting() {
    let e = cast!(BitwiseNotOp, E("~!~x"));
    let mid = cast!(LogicalNotOp, e.expr);
    assert!(is!(BitwiseNotOp, mid.expr));
}

// -- Argument/parameter/element count sweeps (0-3) -----------------------

#[test]
fn PrimaryCallArguments__Zero() { assert_eq!(cast!(PrimaryCall, E("foo()")).arguments.len(), 0); }
#[test]
fn PrimaryCallArguments__OnePositional() {
    let c = cast!(PrimaryCall, E("foo(1)"));
    assert_eq!(c.arguments.len(), 1);
    assert!(is!(PositionalArgument, c.arguments[0]));
}
#[test]
fn PrimaryCallArguments__TwoPositional() { assert_eq!(cast!(PrimaryCall, E("foo(1, 2)")).arguments.len(), 2); }
#[test]
fn PrimaryCallArguments__ThreePositional() {
    assert_eq!(cast!(PrimaryCall, E("foo(1, 2, 3)")).arguments.len(), 3);
}
#[test]
fn PrimaryCallArguments__OneNamed() {
    let c = cast!(PrimaryCall, E("foo(a=1)"));
    assert_eq!(c.arguments.len(), 1);
    assert!(is!(NamedArgument, c.arguments[0]));
}
#[test]
fn PrimaryCallArguments__TwoNamed() {
    let c = cast!(PrimaryCall, E("foo(a=1, b=2)"));
    assert_eq!(c.arguments.len(), 2);
    assert!(is!(NamedArgument, c.arguments[0]));
    assert!(is!(NamedArgument, c.arguments[1]));
}
#[test]
fn PrimaryCallArguments__MixedPositionalAndNamed() {
    let c = cast!(PrimaryCall, E("foo(1, a=2)"));
    assert_eq!(c.arguments.len(), 2);
    assert!(is!(PositionalArgument, c.arguments[0]));
    assert!(is!(NamedArgument, c.arguments[1]));
}

fn call_of(code: &str) -> Typed<ModularCall> {
    cast!(ModularCall, parse_src(code)[0])
}

#[test]
fn ModularCallArguments__Zero() {
    assert_eq!(call_of("foo();").arguments.len(), 0);
}
#[test]
fn ModularCallArguments__OnePositional() {
    let c = call_of("foo(1);");
    assert_eq!(c.arguments.len(), 1);
    assert!(is!(PositionalArgument, c.arguments[0]));
}
#[test]
fn ModularCallArguments__TwoPositional() {
    assert_eq!(call_of("foo(1, 2);").arguments.len(), 2);
}
#[test]
fn ModularCallArguments__ThreePositional() {
    assert_eq!(call_of("foo(1, 2, 3);").arguments.len(), 3);
}
#[test]
fn ModularCallArguments__OneNamed() {
    let c = call_of("foo(a=1);");
    assert_eq!(c.arguments.len(), 1);
    assert!(is!(NamedArgument, c.arguments[0]));
}
#[test]
fn ModularCallArguments__TwoNamed() {
    assert_eq!(call_of("foo(a=1, b=2);").arguments.len(), 2);
}
#[test]
fn ModularCallArguments__MixedPositionalAndNamed() {
    let c = call_of("foo(1, a=2);");
    assert_eq!(c.arguments.len(), 2);
    assert!(is!(PositionalArgument, c.arguments[0]));
    assert!(is!(NamedArgument, c.arguments[1]));
}

#[test]
fn EchoArguments__EchoOpZeroToThree() {
    assert_eq!(cast!(EchoOp, E("echo() x")).arguments.len(), 0);
    assert_eq!(cast!(EchoOp, E("echo(\"a\") x")).arguments.len(), 1);
    assert_eq!(cast!(EchoOp, E("echo(\"a\", \"b\") x")).arguments.len(), 2);
    assert_eq!(cast!(EchoOp, E("echo(\"a\", \"b\", \"c\") x")).arguments.len(), 3);
}
#[test]
fn EchoArguments__ModularEchoZeroToThree() {
    assert_eq!(cast!(ModularEcho, parse_src("echo() cube(1);")[0]).arguments.len(), 0);
    assert_eq!(cast!(ModularEcho, parse_src("echo(\"a\") cube(1);")[0]).arguments.len(), 1);
    assert_eq!(cast!(ModularEcho, parse_src("echo(\"a\", \"b\") cube(1);")[0]).arguments.len(), 2);
    assert_eq!(cast!(ModularEcho, parse_src("echo(\"a\", \"b\", \"c\") cube(1);")[0]).arguments.len(), 3);
}
#[test]
fn EchoArguments__ModularAssertOneToThree() {
    assert_eq!(cast!(ModularAssert, parse_src("assert(x > 0) cube(x);")[0]).arguments.len(), 1);
    assert_eq!(cast!(ModularAssert, parse_src("assert(x > 0, \"positive\") cube(x);")[0]).arguments.len(), 2);
    assert_eq!(cast!(ModularAssert, parse_src("assert(x > 0, \"positive\", \"extra\") cube(x);")[0]).arguments.len(), 3);
}

#[test]
fn ListComprehensionElements__ZeroToThree() {
    assert_eq!(cast!(ListComprehension, E("[]")).elements.len(), 0);
    assert_eq!(cast!(ListComprehension, E("[1]")).elements.len(), 1);
    assert_eq!(cast!(ListComprehension, E("[1, 2]")).elements.len(), 2);
    assert_eq!(cast!(ListComprehension, E("[1, 2, 3]")).elements.len(), 3);
}
#[test]
fn ListComprehensionElements__ForElements() {
    let lc1 = cast!(ListComprehension, E("[for (i=[0:5]) i]"));
    assert_eq!(lc1.elements.len(), 1);
    assert!(is!(ListCompFor, lc1.elements[0]));
    let lc2 = cast!(ListComprehension, E("[for (i=[0:5]) i, for (j=[0:5]) j]"));
    assert_eq!(lc2.elements.len(), 2);
    assert!(is!(ListCompFor, lc2.elements[0]));
    assert!(is!(ListCompFor, lc2.elements[1]));
}
#[test]
fn ListComprehensionElements__IfElement() {
    let lc = cast!(ListComprehension, E("[for (i=[0:5]) if (i > 2) i]"));
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert!(is!(ListCompIf, for_elem.body));
}
#[test]
fn ListComprehensionElements__IfElseElement() {
    let lc = cast!(ListComprehension, E("[for (i=[0:5]) if (i > 2) i else 0]"));
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert!(is!(ListCompIfElse, for_elem.body));
}
#[test]
fn ListComprehensionElements__Str() {
    assert_eq!(E("[1, 2, 3]").to_string(), "[1, 2, 3]");
    assert_eq!(E("[]").to_string(), "[]");
}

#[test]
fn LetAssignments__LetOpZeroToThree() {
    assert_eq!(cast!(LetOp, E("let() x")).assignments.len(), 0);
    assert_eq!(cast!(LetOp, E("let(a=1) a")).assignments.len(), 1);
    assert_eq!(cast!(LetOp, E("let(a=1, b=2) a + b")).assignments.len(), 2);
    assert_eq!(cast!(LetOp, E("let(a=1, b=2, c=3) a + b + c")).assignments.len(), 3);
}
