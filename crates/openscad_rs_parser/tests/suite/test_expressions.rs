use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_expressions.py.

// -- Arithmetic ops -----------------------------------------------------

#[test]
fn Expr_Arithmetic__Addition() {
    let e = cast!(AdditionOp, E("1 + 2"));
    assert!(is!(NumberLiteral, e.left));
    assert!(is!(NumberLiteral, e.right));
}
#[test]
fn Expr_Arithmetic__Subtraction() { assert!(is!(SubtractionOp, E("5 - 3"))); }
#[test]
fn Expr_Arithmetic__Multiplication() { assert!(is!(MultiplicationOp, E("2 * 3"))); }
#[test]
fn Expr_Arithmetic__Division() { assert!(is!(DivisionOp, E("10 / 2"))); }
#[test]
fn Expr_Arithmetic__Modulo() { assert!(is!(ModuloOp, E("10 % 3"))); }
#[test]
fn Expr_Arithmetic__Exponent() { assert!(is!(ExponentOp, E("2 ^ 3"))); }
#[test]
fn Expr_Arithmetic__UnaryMinus() { assert!(is!(UnaryMinusOp, E("-5"))); }
#[test]
fn Expr_Arithmetic__AdditionStr() { assert_eq!(E("1 + 2").to_string(), "1 + 2"); }
#[test]
fn Expr_Arithmetic__SubtractionStr() { assert_eq!(E("5 - 3").to_string(), "5 - 3"); }

#[test]
fn Expr_Arithmetic__ChainedOperationsLeftAssoc() {
    let e = cast!(AdditionOp, E("1 + 2 + 3"));
    assert!(is!(AdditionOp, e.left));
}

#[test]
fn Expr_Arithmetic__MixedOperationsPrecedence() {
    let e = cast!(AdditionOp, E("1 + 2 * 3"));
    assert!(is!(MultiplicationOp, e.right));
}

// -- Precedence -----------------------------------------------------------

#[test]
fn Expr_Precedence__MulBeforeAdd() {
    let e = cast!(AdditionOp, E("1 + 2 * 3"));
    assert!(is!(MultiplicationOp, e.right));
}
#[test]
fn Expr_Precedence__ParenOverride() {
    let e = cast!(MultiplicationOp, E("(1 + 2) * 3"));
    assert!(is!(AdditionOp, e.left));
}
#[test]
fn Expr_Precedence__LeftAssociativity() {
    let e = cast!(SubtractionOp, E("1 - 2 - 3"));
    assert!(is!(SubtractionOp, e.left));
}
#[test]
fn Expr_Precedence__RightAssociativityExponent() {
    let e = cast!(ExponentOp, E("2 ^ 3 ^ 4"));
    assert!(is!(ExponentOp, e.right));
}
#[test]
fn Expr_Precedence__ExponentiationBeforeMultiplication() {
    let e = cast!(MultiplicationOp, E("2 * 3 ^ 2"));
    assert!(is!(ExponentOp, e.right));
}
#[test]
fn Expr_Precedence__NestedParentheses() {
    let e = cast!(DivisionOp, E("((1 + 2) * 3) / 4"));
    assert!(is!(MultiplicationOp, e.left));
}
#[test]
fn Expr_Precedence__UnaryBindsTighterThanMul() {
    let e = cast!(MultiplicationOp, E("-2 * 3"));
    assert!(is!(UnaryMinusOp, e.left));
}

// -- Comparison ---------------------------------------------------------

#[test]
fn Expr_Comparison__EqualityIdent() { assert!(is!(EqualityOp, E("a == b"))); }
#[test]
fn Expr_Comparison__InequalityIdent() { assert!(is!(InequalityOp, E("a != b"))); }
#[test]
fn Expr_Comparison__GreaterThanIdent() { assert!(is!(GreaterThanOp, E("a > b"))); }
#[test]
fn Expr_Comparison__GreaterThanOrEqualIdent() { assert!(is!(GreaterThanOrEqualOp, E("a >= b"))); }
#[test]
fn Expr_Comparison__LessThanIdent() { assert!(is!(LessThanOp, E("a < b"))); }
#[test]
fn Expr_Comparison__LessThanOrEqualIdent() { assert!(is!(LessThanOrEqualOp, E("a <= b"))); }
#[test]
fn Expr_Comparison__LessEqualNumeric() { assert!(is!(LessThanOrEqualOp, E("1 <= 2"))); }
#[test]
fn Expr_Comparison__GreaterEqualNumeric() { assert!(is!(GreaterThanOrEqualOp, E("2 >= 1"))); }
#[test]
fn Expr_Comparison__EqualNumeric() { assert!(is!(EqualityOp, E("1 == 2"))); }
#[test]
fn Expr_Comparison__NotEqualNumeric() { assert!(is!(InequalityOp, E("1 != 2"))); }

// -- Logical --------------------------------------------------------------

#[test]
fn Expr_Logical__And() { assert!(is!(LogicalAndOp, E("a && b"))); }
#[test]
fn Expr_Logical__Or() { assert!(is!(LogicalOrOp, E("a || b"))); }
#[test]
fn Expr_Logical__Not() { assert!(is!(LogicalNotOp, E("!a"))); }
#[test]
fn Expr_Logical__AndOrPrecedence() {
    let e = cast!(LogicalOrOp, E("a || b && c"));
    assert!(is!(LogicalAndOp, e.right));
}
#[test]
fn Expr_Logical__LogicalPrecedence() {
    let e = cast!(LogicalOrOp, E("true && false || true"));
    assert!(is!(LogicalAndOp, e.left));
}

// -- Bitwise --------------------------------------------------------------

#[test]
fn Expr_Bitwise__And() { assert!(is!(BitwiseAndOp, E("5 & 3"))); }
#[test]
fn Expr_Bitwise__Or() { assert!(is!(BitwiseOrOp, E("5 | 3"))); }
#[test]
fn Expr_Bitwise__Not() { assert!(is!(BitwiseNotOp, E("~5"))); }
#[test]
fn Expr_Bitwise__ShiftLeft() { assert!(is!(BitwiseShiftLeftOp, E("1 << 3"))); }
#[test]
fn Expr_Bitwise__ShiftRight() { assert!(is!(BitwiseShiftRightOp, E("8 >> 2"))); }
#[test]
fn Expr_Bitwise__BinaryShiftLeft() { assert!(is!(BitwiseShiftLeftOp, E("1 << 2"))); }

#[test]
fn Expr_Bitwise__ShiftLeftChained() {
    let e = cast!(BitwiseShiftLeftOp, E("1 << 2 << 3"));
    assert!(is!(BitwiseShiftLeftOp, e.left));
}
#[test]
fn Expr_Bitwise__ShiftRightChained() {
    let e = cast!(BitwiseShiftRightOp, E("64 >> 2 >> 1"));
    assert!(is!(BitwiseShiftRightOp, e.left));
}
#[test]
fn Expr_Bitwise__ShiftMixedLeftToRight() {
    let e = cast!(BitwiseShiftRightOp, E("1 << 2 >> 1"));
    assert!(is!(BitwiseShiftLeftOp, e.left));
}
#[test]
fn Expr_Bitwise__ShiftWithArithmetic() {
    let e = cast!(AdditionOp, E("(1 << 2) + 3"));
    assert!(is!(BitwiseShiftLeftOp, e.left));
}
#[test]
fn Expr_Bitwise__ShiftInExpressionIdents() {
    let e = cast!(BitwiseShiftRightOp, E("a << b >> c"));
    assert!(is!(BitwiseShiftLeftOp, e.left));
}
#[test]
fn Expr_Bitwise__NotWithExpression() {
    let e = cast!(BitwiseNotOp, E("~(1 + 2)"));
    assert!(is!(AdditionOp, e.expr));
}
#[test]
fn Expr_Bitwise__NotChained() {
    let e = cast!(BitwiseNotOp, E("~~5"));
    assert!(is!(BitwiseNotOp, e.expr));
}
#[test]
fn Expr_Bitwise__NotWithShift() {
    let e = cast!(BitwiseNotOp, E("~(1 << 2)"));
    assert!(is!(BitwiseShiftLeftOp, e.expr));
}

// -- Ternary ----------------------------------------------------------

#[test]
fn Expr_Ternary__Basic() {
    let e = cast!(TernaryOp, E("a > 0 ? a : -a"));
    assert!(is!(GreaterThanOp, e.condition));
}
#[test]
fn Expr_Ternary__Str() {
    let s = E("a > 0 ? a : b").to_string();
    assert!(s.contains('?'));
    assert!(s.contains(':'));
}
#[test]
fn Expr_Ternary__Simple() {
    let e = cast!(TernaryOp, E("true ? 1 : 2"));
    assert!(is!(BooleanLiteral, e.condition));
}
#[test]
fn Expr_Ternary__Nested() {
    let e = cast!(TernaryOp, E("true ? (false ? 1 : 2) : 3"));
    assert!(is!(TernaryOp, e.true_expr));
}
#[test]
fn Expr_Ternary__InExpression() {
    let e = cast!(MultiplicationOp, E("(true ? 1 : 2) * 3"));
    assert!(is!(TernaryOp, e.left));
}

// -- Postfix --------------------------------------------------------------

#[test]
fn Expr_Postfix__FunctionCall() {
    let e = cast!(PrimaryCall, E("foo(1, 2)"));
    assert_eq!(cast!(Identifier, e.left).name, "foo");
    assert_eq!(e.arguments.len(), 2);
}
#[test]
fn Expr_Postfix__IndexAccess() {
    let e = cast!(PrimaryIndex, E("arr[0]"));
    assert_eq!(cast!(Identifier, e.left).name, "arr");
}
#[test]
fn Expr_Postfix__MemberAccess() {
    let e = cast!(PrimaryMember, E("obj.member"));
    assert_eq!(e.member.name, "member");
}
#[test]
fn Expr_Postfix__ChainedCalls() {
    let e = cast!(PrimaryCall, E("foo(1)(2)"));
    assert!(is!(PrimaryCall, e.left));
}
#[test]
fn Expr_Postfix__ChainedIndex() {
    let e = cast!(PrimaryIndex, E("arr[0][1]"));
    assert!(is!(PrimaryIndex, e.left));
}
#[test]
fn Expr_Postfix__MemberChained() {
    let e = cast!(PrimaryMember, E("obj.member.submember"));
    assert!(is!(PrimaryMember, e.left));
}
#[test]
fn Expr_Postfix__NoArgs() {
    let e = cast!(PrimaryCall, E("foo()"));
    assert_eq!(e.arguments.len(), 0);
}
#[test]
fn Expr_Postfix__NestedFunctionCalls() {
    let e = cast!(PrimaryCall, E("sin(cos(0))"));
    let arg0 = cast!(PositionalArgument, e.arguments[0]);
    assert!(is!(PrimaryCall, arg0.expr));
}
#[test]
fn Expr_Postfix__CallInExpression() {
    assert!(is!(AdditionOp, E("sin(0) + cos(0)")));
}
#[test]
fn Expr_Postfix__MemberAccessInExpression() {
    let e = cast!(AdditionOp, E("obj.member + 1"));
    assert!(is!(PrimaryMember, e.left));
}
#[test]
fn Expr_Postfix__ArrayAccessExpression() {
    let e = cast!(PrimaryIndex, E("arr[i + 1]"));
    assert!(is!(AdditionOp, e.index));
}
#[test]
fn Expr_Postfix__CallWithMember() {
    let e = cast!(PrimaryCall, E("obj.func(1, 2)"));
    assert!(is!(PrimaryMember, e.left));
}

// -- Unary ----------------------------------------------------------------

#[test]
fn Expr_Unary__PlusIsPassThrough() {
    let _n = cast!(NumberLiteral, E("+5"));
}
#[test]
fn Expr_Unary__Not() { assert!(is!(LogicalNotOp, E("!true"))); }

// -- Complex expressions -------------------------------------------------

#[test]
fn Expr_Complex__Case1() { assert!(is!(DivisionOp, E("(a + b) * (c - d) / (e % f)"))); }
#[test]
fn Expr_Complex__Case2() { assert!(is!(LogicalOrOp, E("a > b && c < d || e == f"))); }
#[test]
fn Expr_Complex__Case3() { assert!(is!(AdditionOp, E("sin(a) * cos(b) + tan(c)"))); }
#[test]
fn Expr_Complex__Case4() { assert!(is!(AdditionOp, E("arr[i] + arr[j] * arr[k]"))); }
#[test]
fn Expr_Complex__Case5() { assert!(is!(TernaryOp, E("a > b ? c + d : e - f"))); }
#[test]
fn Expr_Complex__MultipleUnary() {
    let e = cast!(UnaryMinusOp, E("--5"));
    assert!(is!(UnaryMinusOp, e.expr));
}
#[test]
fn Expr_Complex__UnaryWithExpression() {
    let e = cast!(UnaryMinusOp, E("-(1 + 2)"));
    assert!(is!(AdditionOp, e.expr));
}
