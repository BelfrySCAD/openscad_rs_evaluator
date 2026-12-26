use crate::common::*;

#[test]
fn Smoke__ParsesSimpleAssignment() {
    let ast = parse_ast("x = 42;", "<string>", None).unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "x");
    let num = cast!(NumberLiteral, a.expr);
    assert_eq!(num.val, 42.0);
}

#[test]
fn Smoke__OperatorPrecedence() {
    // 1 + 2 * 3 should parse as 1 + (2 * 3), not (1 + 2) * 3.
    let ast = parse_ast("x = 1 + 2 * 3;", "<string>", None).unwrap();
    let a = cast!(Assignment, ast[0]);
    let add = cast!(AdditionOp, a.expr);
    let left = cast!(NumberLiteral, add.left);
    assert_eq!(left.val, 1.0);
    let _right = cast!(MultiplicationOp, add.right);
}

#[test]
fn Smoke__ExponentBindsTighterThanUnaryMinus() {
    // -2^2 == -(2^2), matching Python's operator precedence.
    let ast = parse_ast("x = -2^2;", "<string>", None).unwrap();
    let a = cast!(Assignment, ast[0]);
    let neg = cast!(UnaryMinusOp, a.expr);
    let _exp = cast!(ExponentOp, neg.expr);
}

#[test]
fn Smoke__ModuleCallWithBlockChildrenKeepsAllStatements() {
    // Highest-risk finding from the plan: a `{ ... }` body must not be
    // truncated to a single statement.
    let ast = parse_ast("for (i = [0:2]) { cube(1); sphere(1); }", "<string>", None).unwrap();
    assert_eq!(ast.len(), 1);
    let for_node = cast!(ModularFor, ast[0]);
    assert_eq!(for_node.body.len(), 2);
}

#[test]
fn Smoke__DanglingElseAttachesToInnerIf() {
    let ast = parse_ast("if (true) if (false) cube(1); else sphere(1);", "<string>", None).unwrap();
    assert_eq!(ast.len(), 1);
    let outer_if = cast!(ModularIf, ast[0]);
    assert_eq!(outer_if.true_branch.len(), 1);
    let _inner_if_else = cast!(ModularIfElse, outer_if.true_branch[0]);
}

#[test]
fn Smoke__ParameterDefaultResolvesInCallerScope() {
    let ast = parse_ast("y = 10;\nfunction f(a = y) = a;", "<string>", None).unwrap();
    assert_eq!(ast.len(), 2);
    let root = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    assert_eq!(func.parameters.len(), 1);
    let default_expr = &func.parameters[0].default_value;
    assert!(default_expr.is_some());
    assert!(scope_of(&root, &default_expr).lookup_variable("y").is_some());
}

#[test]
fn Smoke__LetOpSequentialSelfReferentialBinding() {
    let ast = parse_ast("z = let(x = 1, y = x + 1) y;", "<string>", None).unwrap();
    let root = build_scopes(&ast);
    let assign = cast!(Assignment, ast[0]);
    let let_ = cast!(LetOp, assign.expr);
    assert_eq!(let_.assignments.len(), 2);
    // y's RHS (x + 1) should resolve `x` to the first let-assignment.
    let y_rhs = cast!(AdditionOp, let_.assignments[1].expr);
    assert_node!(scope_of(&root, &y_rhs).lookup_variable("x"), let_.assignments[0]);
}

#[test]
fn Smoke__ModularIfElseBranchesAreIndependentScopes() {
    let ast = parse_ast("if (true) { a = 1; } else { a = 2; }", "<string>", None).unwrap();
    let root = build_scopes(&ast);
    let if_else = cast!(ModularIfElse, ast[0]);
    let true_scope = scope_of(&root, &if_else.true_branch[0]);
    let false_scope = scope_of(&root, &if_else.false_branch[0]);
    assert_ne!(true_scope, false_scope);
    assert_eq!(true_scope.parent(), false_scope.parent());
}

#[test]
fn Smoke__HeterogeneousVectorElements() {
    let ast = parse_ast("x = [1, for (i = [1, 2]) i, 3];", "<string>", None).unwrap();
    let a = cast!(Assignment, ast[0]);
    let vec = cast!(ListComprehension, a.expr);
    assert_eq!(vec.elements.len(), 3);
    assert_eq!(vec.elements[0].kind(), NodeKind::NumberLiteral);
    assert_eq!(vec.elements[1].kind(), NodeKind::ListCompFor);
    assert_eq!(vec.elements[2].kind(), NodeKind::NumberLiteral);
}
