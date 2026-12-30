use crate::common::*;

// Evaluates `code` as a bare expression (`x = {code};`) against a fresh
// root EvalContext built from the wrapped AST's own scope.


// -- Literals -------------------------------------------------------------

#[test]
fn ExprEvalLiterals__NumberBoolStringUndef() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("42", &mut ev)), 42.0);
    assert!(as_bool(ev_expr("true", &mut ev)));
    assert!(!(as_bool(ev_expr("false", &mut ev))));
    assert_eq!(ev_expr("\"hi\"", &mut ev).as_str().unwrap(), "hi");
    assert!(ev_expr("undef", &mut ev).is_undef());
}

#[test]
fn ExprEvalLiterals__PiConstant() {
    let mut ev = Evaluator::default();
    assert_near!(as_num(ev_expr("PI", &mut ev)), 3.14159265358979, 1e-12);
}

// -- Identifiers ------------------------------------------------------------

#[test]
fn ExprEvalIdentifiers__UnknownVariableWarnsAndIsUndef() {
    let (log, mut ev) = logged_ev();
    let v = ev_expr("nope", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("Ignoring unknown variable \"nope\""));
}

#[test]
fn ExprEvalIdentifiers__UndefinedDollarVariableIsUndefAndWarns() {
    // A never-assigned $-name reads as undef and warns, exactly like a
    // never-declared bare identifier.
    //
    // This test used to assert the opposite, on the strength of BOSL2's
    // constants.scad -- `function get_slop() = is_undef($slop) ? 0 : $slop;`
    // with $slop never assigned -- being silent in real OpenSCAD. It is,
    // but not because $-reads are exempt: is_undef() does not warn about the
    // name it probes, and the else branch never runs while is_undef() is
    // true. Measured against the reference, a PLAIN read warns in every
    // context tried -- echo, assignment, function body, module body,
    // comparison -- so the old blanket exemption was over-generalised from
    // one guarded expression.
    let (log, mut ev) = logged_ev();
    let v = ev_expr("$slop", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("Ignoring unknown variable \"$slop\""));
}

#[test]
fn ExprEvalIdentifiers__TheBoslGetSlopIdiomStaysSilent() {
    // The case the old exemption existed for, kept as a test in its own
    // right: it must remain silent through the is_undef() probe alone.
    let (log, mut ev) = logged_ev();
    let v = ev_expr("is_undef($slop) ? 0 : $slop", &mut ev);
    assert!(log.last().is_empty());
    assert_eq!(v.as_num().unwrap(), 0.0);
}

#[test]
fn ExprEvalIdentifiers__ResolvesViaScopeFallbackWhenNotEagerlyBound() {
    // "a" is a real top-level declaration but evalChildren() was never run,
    // so ctx.let_ has no eager binding for it -- this exercises
    // scope->lookupVariable()'s lazy-evaluation fallback path, distinct
    // from the eager ctx.let_ path exercised by test_scoping.cpp.
    let mut ev = Evaluator::default();
    let ast = parse_src("a = 5;\nb = a + 1;");
    let scope = build_scopes(&ast);
    let assign_b = cast!(Assignment, ast[1]);
    let ctx = EvalContext::make_root(&scope);
    let v = ev.eval_expr(&assign_b.expr, &ctx).unwrap();
    assert_double_eq!(as_num(v), 6.0);
}

// -- Arithmetic -------------------------------------------------------------

#[test]
fn ExprEvalArithmetic__OperatorPrecedence() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("1 + 2 * 3", &mut ev)), 7.0);
}

#[test]
fn ExprEvalArithmetic__DivisionByZeroIsIeee754() {
    let mut ev = Evaluator::default();
    assert!(as_num(ev_expr("0 / 0", &mut ev)).is_nan());
    let pos_inf = ev_expr("1 / 0", &mut ev);
    assert!(as_num(&pos_inf).is_infinite() && as_num(pos_inf) > 0.0);
    let neg_inf = ev_expr("-1 / 0", &mut ev);
    assert!(as_num(&neg_inf).is_infinite() && as_num(neg_inf) < 0.0);
}

#[test]
fn ExprEvalArithmetic__ModuloTakesDividendSign() {
    // C's fmod, so the result carries the LEFT operand's sign -- NOT a
    // floored/Python modulo, which this used to (wrongly) assert. Checked
    // against OpenSCAD 2026.02.01: -7 % 3 is -1 there, 7 % -3 is 1.
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("-1 % 3", &mut ev)), -1.0);
    assert_double_eq!(as_num(ev_expr("-7 % 3", &mut ev)), -1.0);
    assert_double_eq!(as_num(ev_expr("7 % -3", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("7.5 % 2", &mut ev)), 1.5);
}

#[test]
fn ExprEvalArithmetic__ExponentZeroToNegativeIsInf() {
    // pow() straight through, no zero special-case -- the reference has no
    // ZeroDivisionError to translate here (verified: OpenSCAD 2026.02.01
    // echoes inf).
    let mut ev = Evaluator::default();
    assert!(as_num(ev_expr("0 ^ -1", &mut ev)).is_infinite());
}

#[test]
fn ExprEvalArithmetic__BoolOperandsAreUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("true + 1", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__VectorPlusVector() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[1,2,3] + [10,20,30]", &mut ev);
    let items = as_list(v);
    assert_double_eq!(as_num(&items[0]), 11.0);
    assert_double_eq!(as_num(&items[2]), 33.0);
}

#[test]
fn ExprEvalArithmetic__StringPlusStringIsUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("\"ab\" + \"cd\"", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__ScalarTimesVector() {
    let mut ev = Evaluator::default();
    let v = ev_expr("2 * [1,2,3]", &mut ev);
    let items = as_list(v);
    assert_double_eq!(as_num(&items[1]), 4.0);
}

#[test]
fn ExprEvalArithmetic__VectorDotVectorIsScalar() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("[1,2,3] * [4,5,6]", &mut ev)), 32.0);
}

#[test]
fn ExprEvalArithmetic__ScalarTimesMatrixAndMatrixTimesScalar() {
    // End-to-end expression-evaluator dispatch for both multiplication
    // directions -- matmul()/scale()'s own nested-list recursion is
    // unit-tested directly in test_value.cpp, but neither direction was
    // exercised via the real `*` operator dispatch (isNumber/isList
    // branch selection in expr_eval.cpp's MultiplicationOp case).
    let mut ev = Evaluator::default();
    let a = ev_expr("2 * [[1,2],[3,4]]", &mut ev);
    let b = ev_expr("[[1,2],[3,4]] * 2", &mut ev);
    let rows_a = as_list(a);
    let rows_b = as_list(b);
    assert_double_eq!(as_num(&rows_a[0].as_list().unwrap()[0]), 2.0);
    assert_double_eq!(as_num(&rows_a[1].as_list().unwrap()[1]), 8.0);
    assert_double_eq!(as_num(&rows_b[0].as_list().unwrap()[0]), 2.0);
    assert_double_eq!(as_num(&rows_b[1].as_list().unwrap()[1]), 8.0);
}

#[test]
fn ExprEvalArithmetic__MatrixTimesVectorAndVectorTimesMatrix() {
    let mut ev = Evaluator::default();
    // [[1,2],[3,4]] * [1,1] -> row-wise dot products: [3, 7]
    let mv = ev_expr("[[1,2],[3,4]] * [1,1]", &mut ev);
    let mv_items = as_list(mv);
    assert_eq!(mv_items.len(), 2);
    assert_double_eq!(as_num(&mv_items[0]), 3.0);
    assert_double_eq!(as_num(&mv_items[1]), 7.0);
    // [1,1] * [[1,2],[3,4]] -> column-wise dot products: [4, 6]
    let vm = ev_expr("[1,1] * [[1,2],[3,4]]", &mut ev);
    let vm_items = as_list(vm);
    assert_eq!(vm_items.len(), 2);
    assert_double_eq!(as_num(&vm_items[0]), 4.0);
    assert_double_eq!(as_num(&vm_items[1]), 6.0);
}

#[test]
fn ExprEvalArithmetic__MatrixTimesMatrix() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[[1,2],[3,4]] * [[5,6],[7,8]]", &mut ev);
    let rows = as_list(v);
    // Standard matrix product: [[1*5+2*7, 1*6+2*8], [3*5+4*7, 3*6+4*8]] = [[19,22],[43,50]]
    assert_double_eq!(as_num(&rows[0].as_list().unwrap()[0]), 19.0);
    assert_double_eq!(as_num(&rows[0].as_list().unwrap()[1]), 22.0);
    assert_double_eq!(as_num(&rows[1].as_list().unwrap()[0]), 43.0);
    assert_double_eq!(as_num(&rows[1].as_list().unwrap()[1]), 50.0);
}

#[test]
fn ExprEvalArithmetic__UnaryMinusOnListNegatesElementwise() {
    let mut ev = Evaluator::default();
    let v = ev_expr("-[1,-2,3]", &mut ev);
    let items = as_list(v);
    assert_double_eq!(as_num(&items[0]), -1.0);
    assert_double_eq!(as_num(&items[1]), 2.0);
}

#[test]
fn ExprEvalArithmetic__UnaryMinusOnStringIsUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("-\"abc\"", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__SubtractionNumericAndVector() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("5 - 3", &mut ev)), 2.0);
    let v = ev_expr("[10,20,30] - [1,2,3]", &mut ev);
    let items = as_list(v);
    assert_double_eq!(as_num(&items[0]), 9.0);
    assert_double_eq!(as_num(&items[2]), 27.0);
}

#[test]
fn ExprEvalArithmetic__MultiplicationBoolOperandIsUndef() {
    // Neither operand is number/number, list*list, list*number, or
    // number*list -- the multiplication case's final catch-all undef.
    let mut ev = Evaluator::default();
    assert!(ev_expr("true * 2", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__DivisionNumeric() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("10 / 4", &mut ev)), 2.5);
}

#[test]
fn ExprEvalArithmetic__DivisionListByNumberScalesElementwise() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[10,20] / 2", &mut ev);
    let items = as_list(v);
    assert_double_eq!(as_num(&items[0]), 5.0);
    assert_double_eq!(as_num(&items[1]), 10.0);
}

#[test]
fn ExprEvalArithmetic__DivisionBoolOperandIsUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("true / 1", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__DivisionListByListIsUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("[1,2] / [3,4]", &mut ev).is_undef());
}

#[test]
fn ExprEvalArithmetic__ModuloByZeroIsNan() {
    // fmod(x, 0) is nan, and the reference passes it through unchanged --
    // it is NOT undef (verified against OpenSCAD 2026.02.01).
    let mut ev = Evaluator::default();
    assert!(as_num(ev_expr("5 % 0", &mut ev)).is_nan());
}

#[test]
fn ExprEvalArithmetic__ExponentNumeric() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("2 ^ 10", &mut ev)), 1024.0);
}

#[test]
fn ExprEvalArithmetic__ExponentNonNumericIsUndef() {
    let mut ev = Evaluator::default();
    assert!(ev_expr("\"a\" ^ 2", &mut ev).is_undef());
}

// -- Logical operators (short-circuit) --------------------------------------

#[test]
fn ExprEvalLogical__AndOrNot() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("true && true", &mut ev)));
    assert!(!(as_bool(ev_expr("true && false", &mut ev))));
    assert!(as_bool(ev_expr("false || true", &mut ev)));
    assert!(as_bool(ev_expr("!false", &mut ev)));
}

#[test]
fn ExprEvalLogical__RightSideNotEvaluatedWhenShortCircuited() {
    // `&&`/`||` must short-circuit: the reference's
    // `bool(eval(left)) and bool(eval(right))` relies on Python's own
    // `and`/`or` not evaluating the right operand once the left one already
    // decides the result -- previously mis-ported as "always evaluate both
    // sides," which broke the extremely common BOSL2 idiom
    // `is_undef(x) || (assert(is_num(x)) ...)` (the assert would always run).
    // Verified via an unknown-variable warning that would fire on the right
    // side of `false && nope`/`true || nope` if it were ever evaluated.
    let (log, mut ev) = logged_ev();
    assert!(!(as_bool(ev_expr("false && nope", &mut ev))));
    assert!(!log.last().contains("nope"));
    assert!(as_bool(ev_expr("true || nope", &mut ev)));
    assert!(!log.last().contains("nope"));
}

// -- Comparisons ------------------------------------------------------------

#[test]
fn ExprEvalComparisons__NumbersAndStrings() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("1 == 1", &mut ev)));
    assert!(as_bool(ev_expr("1 != 2", &mut ev)));
    assert!(as_bool(ev_expr("2 > 1", &mut ev)));
    assert!(as_bool(ev_expr("1 <= 1", &mut ev)));
    assert!(as_bool(ev_expr("\"a\" < \"b\"", &mut ev)));
}

#[test]
fn ExprEvalComparisons__BoolIsNotEqualToNumber() {
    let mut ev = Evaluator::default();
    assert!(!(as_bool(ev_expr("1 == true", &mut ev))));
}

#[test]
fn ExprEvalComparisons__MismatchedTypesWarnAndUndef() {
    let (log, mut ev) = logged_ev();
    let v = ev_expr("true > 0", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("undefined operation (bool > number)"));
}

#[test]
fn ExprEvalComparisons__VectorLexicographic() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("[1,2] < [1,3]", &mut ev)));
    assert!(as_bool(ev_expr("[1] < [1,2]", &mut ev))); // shorter prefix-equal list is less
}

#[test]
fn ExprEvalComparisons__GreaterThanOrEqual() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("2 >= 1", &mut ev)));
    assert!(as_bool(ev_expr("1 >= 1", &mut ev))); // equal branch
    assert!(!(as_bool(ev_expr("0 >= 1", &mut ev))));
}

#[test]
fn ExprEvalComparisons__MismatchedTypesWarnAndUndefForGreaterEqual() {
    let (log, mut ev) = logged_ev();
    let v = ev_expr("true >= 0", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("undefined operation (bool >= number)"));
}

#[test]
fn ExprEvalComparisons__MismatchedTypesWarnAndUndefForLessThan() {
    let (log, mut ev) = logged_ev();
    let v = ev_expr("true < 0", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("undefined operation (bool < number)"));
}

#[test]
fn ExprEvalComparisons__MismatchedTypesWarnAndUndefForLessThanOrEqual() {
    let (log, mut ev) = logged_ev();
    let v = ev_expr("true <= 0", &mut ev);
    assert!(v.is_undef());
    assert!(log.last().contains("undefined operation (bool <= number)"));
}

// -- Ternary ------------------------------------------------------------

#[test]
fn ExprEvalTernary__PicksCorrectBranch() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("true ? 1 : 2", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("false ? 1 : 2", &mut ev)), 2.0);
}

#[test]
fn ExprEvalTernary__OnlyChosenBranchEvaluates() {
    let (log, mut ev) = logged_ev();
    ev_expr("true ? 1 : nope", &mut ev);
    assert!(log.last().is_empty());
}

// -- Ranges -------------------------------------------------------------

#[test]
fn ExprEvalRanges__StartStepEnd() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[2:3:11]", &mut ev);
    let Value::Range(r) = v else { panic!("{v:?}") };
    assert_double_eq!(r.start, 2.0);
    assert_double_eq!(r.step, 3.0);
    assert_double_eq!(r.end, 11.0);
}

#[test]
fn ExprEvalRanges__DefaultStepIsOne() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[1:5]", &mut ev);
    let Value::Range(r) = v else { panic!("{v:?}") };
    assert_double_eq!(r.step, 1.0);
}

// -- Vector literals ----------------------------------------------------

#[test]
fn ExprEvalVectorLiterals__PlainElements() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[1, 2, 3]", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[2]), 3.0);
}

#[test]
fn ExprEvalVectorLiterals__NestedAndMixedTypes() {
    let mut ev = Evaluator::default();
    let v = ev_expr("[1, \"a\", [2, 3]]", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 3);
    assert_eq!(items[1].as_str().unwrap(), "a");
    let nested = as_list(&items[2]);
    assert_double_eq!(as_num(&nested[0]), 2.0);
}

// -- Math builtin dispatch (Phase 5) -----------------------------------

#[test]
fn ExprEvalMathBuiltins__SinAtExactMultipleOfNinety() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("sin(0)", &mut ev)), 0.0);
    assert_double_eq!(as_num(ev_expr("cos(90)", &mut ev)), 0.0); // not 6.12e-17
}

// -- Bitwise operators ----------------------------------------------------

// Real OpenSCAD added |, &, ~, <<, >> in PR #4833 (merged 2025-03-14, "Fixes
// #3345"). Semantics/test cases here are ported directly from that PR's own
// tests/data/scad/functions/bitwise-operators.scad: truncate-to-int64
// operands, int64 two's-complement arithmetic, cast back to double.

#[test]
fn ExprEvalBitwiseOps__BasicOperations() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("12 & 5", &mut ev)), 4.0);
    assert_double_eq!(as_num(ev_expr("12 | 5", &mut ev)), 13.0);
    assert_double_eq!(as_num(ev_expr("2 << 3", &mut ev)), 16.0);
    assert_double_eq!(as_num(ev_expr("16 >> 2", &mut ev)), 4.0);
    assert_double_eq!(as_num(ev_expr("~0", &mut ev)), -1.0);
    assert_double_eq!(as_num(ev_expr("~-1", &mut ev)), 0.0);
    assert_double_eq!(as_num(ev_expr("~5", &mut ev)), -6.0);
}

#[test]
fn ExprEvalBitwiseOps__Precedence() {
    // Shift binds tighter than binary-and/or but looser than addition;
    // binary-and binds tighter than binary-or but looser than shift;
    // binary-or binds tighter than comparison -- real OpenSCAD's grammar
    // deliberately differs from C here specifically to avoid `x & 1 == 0`
    // meaning `x & (1 == 0)`. Each pair below is the same assertion style
    // the real PR's own regression test uses: the explicitly-parenthesized
    // form must equal the bare form, and the *other* grouping must not.
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("1 << 3 + 1", &mut ev)), as_num(ev_expr("1 << (3 + 1)", &mut ev)));
    assert_double_eq!(as_num(ev_expr("3 << 1 & 14", &mut ev)), as_num(ev_expr("(3 << 1) & 14", &mut ev)));
    assert_double_eq!(as_num(ev_expr("1 & 2 | 3", &mut ev)), as_num(ev_expr("(1 & 2) | 3", &mut ev)));
    assert!(as_bool(ev_expr("(1 | 2 > 3) == ((1 | 2) > 3)", &mut ev)));
}

#[test]
fn ExprEvalBitwiseOps__NegativeNumbersAndFractions() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("-1 | 0", &mut ev)), -1.0);
    assert_double_eq!(as_num(ev_expr("1.4 | 0", &mut ev)), 1.0);  // trunc, not round
    assert_double_eq!(as_num(ev_expr("1.6 | 0", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("-1.4 & 3", &mut ev)), 3.0);
    assert_double_eq!(as_num(ev_expr("-1.6 & 3", &mut ev)), 3.0);
}

#[test]
fn ExprEvalBitwiseOps__ShiftOverflowWrapsLike64BitTwosComplement() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("1 << 32 << 32", &mut ev)), 0.0);
    assert_double_eq!(as_num(ev_expr("1 >> 1", &mut ev)), 0.0);
}

#[test]
fn ExprEvalBitwiseOps__OutOfRangeShiftIsUndefAndWarns() {
    let (log, mut ev) = logged_ev();
    assert!(ev_expr("1 << 64", &mut ev).is_undef());
    assert!(ev_expr("1 << -1", &mut ev).is_undef());
    assert!(ev_expr("1 >> 64", &mut ev).is_undef());
    assert!(ev_expr("1 >> -1", &mut ev).is_undef());
    assert_eq!(log.all().len(), 4);
    assert!(log.all()[0].contains("WARNING: shift too large"));
    assert!(log.all()[1].contains("WARNING: negative shift"));
    assert!(log.all()[2].contains("WARNING: shift too large"));
    assert!(log.all()[3].contains("WARNING: negative shift"));
}

#[test]
fn ExprEvalBitwiseOps__NonNumericOperandIsUndefAndWarns() {
    let (log, mut ev) = logged_ev();
    assert!(ev_expr("1 | \"hello\"", &mut ev).is_undef());
    assert!(ev_expr("1 & true", &mut ev).is_undef());
    assert!(ev_expr("1 << \"hello\"", &mut ev).is_undef());
    assert!(ev_expr("1 >> \"hello\"", &mut ev).is_undef());
    assert!(ev_expr("~\"hello\"", &mut ev).is_undef());
    assert_eq!(log.all().len(), 5);
    assert!(log.all()[0].contains("WARNING: undefined operation (number | string)"));
    assert!(log.all()[1].contains("WARNING: undefined operation (number & bool)"));
    assert!(log.all()[4].contains("WARNING: undefined operation (~string)"));
}

// -- Indexing / member access ----------------------------------------------

#[test]
fn ExprEvalIndexing__StringIndexingValidAndOutOfRange() {
    let mut ev = Evaluator::default();
    assert_eq!(ev_expr("\"abc\"[1]", &mut ev).as_str().unwrap(), "b");
    assert!(ev_expr("\"abc\"[10]", &mut ev).is_undef());
    assert!(ev_expr("\"abc\"[-1]", &mut ev).is_undef());
}

#[test]
fn ExprEvalIndexing__RangeIndexingByComponent() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("[2:3:11][0]", &mut ev)), 2.0); // start
    assert_double_eq!(as_num(ev_expr("[2:3:11][1]", &mut ev)), 3.0); // step
    assert_double_eq!(as_num(ev_expr("[2:3:11][2]", &mut ev)), 11.0); // end
    assert!(ev_expr("[2:3:11][3]", &mut ev).is_undef());
}

#[test]
fn ExprEvalIndexing__ObjectIndexingByKey() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("object(a=1, b=2)[\"b\"]", &mut ev)), 2.0);
    assert!(ev_expr("object(a=1)[\"nope\"]", &mut ev).is_undef());
}

// -- object() entry lists -------------------------------------------------
//
// An unnamed list argument holds entries: [key, value] SETS, and the
// single-element [key] DELETES. Every value and every warning below was
// diffed character-for-character against OpenSCAD 2026.02.01 running with
// --enable=object-function.

// Renders an object as its key list, "a,c,d" -- enough to pin both which
// keys survived and their ORDER, which is observable (ValueObject is
// insertion-ordered and oscEqual is order-sensitive).
fn keys_of(v: Value) -> String {
    v.as_object().unwrap().items().iter().map(|(k, _)| &**k).collect::<Vec<_>>().join(",")
}

#[test]
fn ExprEvalObject__SingleElementEntryDeletesTheKey() {
    let mut ev = Evaluator::default();
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"d\",18],[\"b\"]])", &mut ev)), "a,c,d");
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"b\"]])", &mut ev)), "a,c");
}

#[test]
fn ExprEvalObject__TwoElementEntryStillSets() {
    let mut ev = Evaluator::default();
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"d\",18]])", &mut ev)), "a,b,c,d");
    assert_double_eq!(as_num(ev_expr("object(object(a=1), [[\"a\",9]]).a", &mut ev)), 9.0);
}

#[test]
fn ExprEvalObject__DeleteRemovesRatherThanBlanks() {
    // Observable through ORDER: a deleted key re-set afterwards lands at the
    // end, where an overwrite would have kept its original position.
    let mut ev = Evaluator::default();
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"b\"],[\"b\",99]])", &mut ev)), "a,c,b");
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"b\",99],[\"b\"]])", &mut ev)), "a,c");
    assert_double_eq!(as_num(ev_expr("object(object(a=42,b=53,c=8), [[\"b\"],[\"b\",99]]).b", &mut ev)), 99.0);
}

#[test]
fn ExprEvalObject__DeletingAnAbsentKeyIsASilentNoOp() {
    let (log, mut ev) = logged_ev();
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"zz\"]])", &mut ev)), "a,b,c");
    assert!(log.all().is_empty());
}

#[test]
fn ExprEvalObject__DeletingTwiceIsHarmless() {
    let mut ev = Evaluator::default();
    assert_eq!(keys_of(ev_expr("object(object(a=42,b=53,c=8), [[\"b\"],[\"b\"]])", &mut ev)), "a,c");
}

#[test]
fn ExprEvalObject__MalformedEntriesWarnAndYieldUndef() {
    // Each abandons the whole call at the first bad entry.
    let cases = [
        "object(object(a=1), [[]])",              // empty entry
        "object(object(a=1), [[\"a\",1,2]])",       // too long
        "object(object(a=1), [[5,1]])",           // non-string key, 2 elements
        "object(object(a=1), [[5]])",             // non-string key, 1 element
        "object(object(a=1), [\"b\"])",             // entry is not a list
        "object(object(a=1), 42)",                // argument is neither object nor list
    ];
    for src in cases {
        let (log, mut ev) = logged_ev();
        assert!(ev_expr(src, &mut ev).is_undef());
        assert_eq!(log.all().len(), 1);
    }
}

#[test]
fn ExprEvalObject__WarningTextMatchesTheReference() {
    // Quoted verbatim from OpenSCAD 2026.02.01, including its own
    // inconsistent spacing: the "not a list" case puts spaces inside the
    // parens where the others do not, and the "unnamed argument" case ends
    // with a trailing space before the position suffix.
    let cases = [
        ("object(object(a=1), [[]])",
         "object(Argument 1 [Element 0 []]) Entry is empty."),
        ("object(object(a=1), [[\"a\",1,2]])",
         "object(Argument 1 [Element 0 [...]]) Entry length is 3, must be 1 [key] or 2 [key,value]."),
        ("object(object(a=1), [[5,1]])",
         "object(Argument 1 [Element 0 [<number>,value]]) The key of the entry is not <string> but <number>."),
        ("object(object(a=1), [[5]])",
         "object(Argument 1 [Element 0 [<number>]]) The key of the entry is not <string> but <number>."),
        ("object(object(a=1), [\"b\"])",
         "object( Argument 1 [Element 0 <string>] ) Entry type is not a list, it is <string>."),
        ("object(object(a=1), 42)",
         "object(Argument 1 <number>) An unnamed argument must be either <object> or <list>, it is <number>. "),
    ];
    for (src, want) in cases {
        let (log, mut ev) = logged_ev();
        ev_expr(src, &mut ev);
        assert_eq!(log.all().len(), 1);
        assert!(log.all()[0].contains(want));
    }
}

#[test]
fn ExprEvalIndexing__ObjectMemberAccessByName() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("object(a=1, b=2).b", &mut ev)), 2.0);
    assert!(ev_expr("object(a=1).nope", &mut ev).is_undef());
}

#[test]
fn ExprEvalIndexing__ListSwizzleWComponent() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("[1,2,3,4].w", &mut ev)), 4.0);
}

// -- CommentedExpr unwrapping -----------------------------------------------

#[test]
fn ExprEvalCommentedExpr__LeadingCommentDoesNotAffectValue() {
    // Only reachable when the AST was parsed with includeComments=true
    // (getASTFromString's default is false, which every other test in this
    // file relies on implicitly via exprSrc/parseSrc) -- a CommentedExpr
    // just unwraps to the inner expression, otherwise untested anywhere in
    // this suite.
    let ast = get_ast_from_string("x = /* c */ 1;\n", /*includeComments=*/true, "<string>").unwrap();
    let scope = build_scopes(&ast);
    let mut ev = Evaluator::default();
    let ctx = EvalContext::make_root(&scope);
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.expr.kind(), NodeKind::CommentedExpr);
    let v = ev.eval_expr(&a.expr, &ctx).unwrap();
    assert_double_eq!(as_num(v), 1.0);
}

// -- assert() expression form: message formatting ---------------------------

#[test]
fn ExprEvalAssertExpression__StringMessageIsQuoted() {
    let mut ev = Evaluator::default();
    let e = try_ev_expr("assert(false, \"boom\") 1", &mut ev).unwrap_err();
    assert!(e.message().contains("failed: \"boom\""));
}

#[test]
fn ExprEvalAssertExpression__NonStringMessageUsesFmtValue() {
    // The message prints as echo() prints it: a number unquoted, as
    // OpenSCAD's "Assertion 'false' failed: 42".
    let mut ev = Evaluator::default();
    let e = try_ev_expr("assert(false, 42) 1", &mut ev).unwrap_err();
    assert!(e.message().contains("failed: 42"));
}

// -- Arithmetic diagnostics (reference parity) ---------------------------
//
// Every expectation below was read off OpenSCAD 2026.02.01, not inferred:
// the rule is "warn exactly when the top-level result is undef, never
// otherwise", checked over all 392 ordered type pairs for + - * / % ^ plus
// unary minus. Before this the arithmetic operators warned about nothing at
// all, for any bad type -- `ord(undef)`'s missing warning was one symptom of
// the same hole.

// Warnings carry a " in file <string>, line N" suffix; the messages are what
// these tests are about, so strip it.

#[test]
fn ExprEvalArithmeticWarnings__UndefinedOperationNamesBothOperandTypes() {
    assert_eq!(expr_warnings("undef + 1"), ["WARNING: undefined operation (undefined + number)"]);
    assert_eq!(expr_warnings("\"a\" - [1]"), ["WARNING: undefined operation (string - vector)"]);
    assert_eq!(expr_warnings("true % 2"), ["WARNING: undefined operation (bool % number)"]);
    assert_eq!(expr_warnings("[1] ^ 2"), ["WARNING: undefined operation (vector ^ number)"]);
    assert_eq!(expr_warnings("-\"a\""), ["WARNING: undefined operation (-string)"]);
    // Range and function are named too -- oscTypeName used to call both
    // "undefined", inventing a phantom undef operand in the message.
    assert_eq!(expr_warnings("[1] + [0:2]"), ["WARNING: undefined operation (vector + range)"]);
    assert_eq!(expr_warnings("1 * (function(x) x)"), ["WARNING: undefined operation (number * function)"]);
}

#[test]
fn ExprEvalArithmeticWarnings__SuccessfulOperationsStaySilent() {
    assert!(expr_warnings("1 + 2").is_empty());
    assert!(expr_warnings("[1,2] + [3,4,5]").is_empty()); // zips to the shorter length
    assert!(expr_warnings("5 / 0").is_empty());           // inf, not an error
    assert!(expr_warnings("5 % 0").is_empty());           // nan, not an error
    // An undef left INSIDE a list is not a top-level undef, so no warning --
    // matching the reference, which only reports on the returned value.
    assert!(expr_warnings("[1,\"a\"] * 2").is_empty());
}

#[test]
fn ExprEvalArithmeticWarnings__MultiplicationHasItsOwnVectorDiagnostics() {
    assert_eq!(expr_warnings("[] * []"), ["WARNING: Multiplication is undefined on empty vectors"]);
    assert_eq!(expr_warnings("[1,2] * [1,2,3]"), ["WARNING: vector*vector requires matching lengths (2 != 3)"]);
    assert_eq!(expr_warnings("[1,2,3] * [[1,2],[3,4]]"), [
                  "WARNING: vector*matrix requires vector length to match matrix row count (3 != 2)"]);
    assert_eq!(expr_warnings("[[1,2],[3,4]] * [1,2,3]"), [
                  "WARNING: matrix*vector requires matrix column count to match vector length (2 != 3)"]);
    assert_eq!(expr_warnings("[[1,2,3]] * [[1,2],[3,4]]"), ["WARNING: matrix*matrix requires left operand column count to match right operand row count (3 != 2)"]);
    assert_eq!(expr_warnings("[[1,2],[3,\"a\"]] * [1,2]"), [
                  "WARNING: Matrix must contain only numbers. Problem at row 1, col 1"]);
    // The dot-product element mismatch reports ELEMENT types, not operand types.
    assert_eq!(expr_warnings("[1,\"a\"] * [1,2]"), ["WARNING: undefined operation (string * number)"]);
}

#[test]
fn ExprEvalArithmetic__NumberDividedByVectorIsElementwise() {
    // The reference's NUMBER/VECTOR branch, which we simply did not have --
    // 5 / [1,2] was undef here and [5, 2.5] there.
    let mut ev = Evaluator::default();
    let v = ev_expr("5 / [1,2]", &mut ev);
    let items = v.as_list().unwrap();
    assert_eq!(items.len(), 2);
    assert_double_eq!(items[0].as_num().unwrap(), 5.0);
    assert_double_eq!(items[1].as_num().unwrap(), 2.5);
    // Division by a zero element follows IEEE, same as the scalar form.
    let inf = ev_expr("5 / [1,0]", &mut ev);
    assert!(is_inf(inf.as_list().unwrap()[1].as_num().unwrap()));
}
