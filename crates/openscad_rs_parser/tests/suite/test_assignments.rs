use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_assignments.py.

// -- Assignments --------------------------------------------------------

#[test]
fn Assignments__SimpleAssignment() {
    let ast = parse_src("x = 10;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "x");
    let n = cast!(NumberLiteral, a.expr);
    assert_eq!(n.val, 10.0);
}

#[test]
fn Assignments__ExpressionAssignment() {
    let ast = parse_src("y = x + 5;");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(AdditionOp, a.expr));
}

#[test]
fn Assignments__MultipleAssignments() {
    let ast = parse_src("x = 1;\ny = 2;\nz = 3;");
    assert_eq!(ast.len(), 3);
    for n in ast {
        assert!(is!(Assignment, n));
    }
}

#[test]
fn Assignments__AssignmentStr() {
    let ast = parse_src("x = 10;");
    assert_eq!(ast[0].to_string(), "x = 10");
}

#[test]
fn Assignments__DollarVarAssignment() {
    let ast = parse_src("$fn = 64;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "$fn");
}

#[test]
fn Assignments__AssignmentPosition() {
    let ast = parse_src("x = 10;");
    assert_eq!(ast[0].position().line, 1);
}

#[test]
fn Assignments__AssignmentWithExpression() {
    let ast = parse_src("x = 1 + 2;");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(AdditionOp, a.expr));
}

#[test]
fn Assignments__AssignmentInBlock() {
    let ast = parse_src("module wrapper() { x = 1; y = 2; }");
    let decl = cast!(ModuleDeclaration, ast[0]);
    let count = decl.children.iter().filter(|n| is!(Assignment, n)).count();
    assert_eq!(count, 2);
}

#[test]
fn Assignments__AssignmentInModule() {
    let ast = parse_src("module test() { x = 1; }");
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.children.len(), 1);
    let a = cast!(Assignment, decl.children[0]);
    assert_eq!(a.name.name, "x");
}

// -- Statements -----------------------------------------------------------

#[test]
fn Statements__EmptyStatement() {
    parse_src("cube(1);;");
}

#[test]
fn Statements__MultipleEmptyStatements() {
    parse_src("cube(1);;;");
}

#[test]
fn Statements__BlockStatement() {
    parse_src("module wrapper() {}");
}

#[test]
fn Statements__BlockWithStatements() {
    let ast = parse_src("module wrapper() { x = 1; y = 2; }");
    assert!(is!(ModuleDeclaration, ast[0]));
}

#[test]
fn Statements__NestedBlocks() {
    let ast = parse_src("module outer() { module inner() { x = 1; } }");
    assert!(is!(ModuleDeclaration, ast[0]));
}

// -- Argument lists -----------------------------------------------------

#[test]
fn ArgumentLists__EmptyArguments() {
    let ast = parse_src("test();");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 0);
}

#[test]
fn ArgumentLists__ArgumentsTrailingComma() {
    let ast = parse_src("test(1, 2,);");
    assert!(is!(ModularCall, ast[0]));
}

#[test]
fn ArgumentLists__ArgumentsNamed() {
    let ast = parse_src("test(x=1, y=2);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 2);
}

#[test]
fn ArgumentLists__ArgumentsMixed() {
    let ast = parse_src("test(1, y=2);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 2);
}

// -- Assignment expressions (for/let clauses) ----------------------------

#[test]
fn AssignmentExpressions__Simple() {
    let ast = parse_src("for (i = [0:1]) cube(1);");
    assert!(is!(ModularFor, ast[0]));
}

#[test]
fn AssignmentExpressions__Multiple() {
    let ast = parse_src("for (i = [0:1], j = [0:1]) cube(1);");
    assert!(is!(ModularFor, ast[0]));
}

#[test]
fn AssignmentExpressions__InLet() {
    let ast = parse_src("let(x = 1, y = 2) cube(1);");
    assert!(is!(ModularLet, ast[0]));
}

// -- Scope analysis (mirrors TestScopeAnalysis) --------------------------

#[test]
fn AssignmentsScopeAnalysis__BuildScopes() {
    let ast = parse_src("x = 10;\ny = 20;");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_variable("x").is_some());
    assert!(scope.lookup_variable("y").is_some());
    assert!(scope.lookup_variable("z").is_none());
}

#[test]
fn AssignmentsScopeAnalysis__FunctionScope() {
    let ast = parse_src("function add(a, b) = a + b;");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_function("add").is_some());
    assert!(scope.lookup_variable("add").is_none());
}

#[test]
fn AssignmentsScopeAnalysis__ModuleScope() {
    let ast = parse_src("module box(size) { cube(size); }");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_module("box").is_some());
}
