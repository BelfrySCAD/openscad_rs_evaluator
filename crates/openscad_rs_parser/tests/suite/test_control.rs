use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_control.py.

// -- ModularIf / ModularIfElse -------------------------------------------

#[test]
fn ModularIfTest__IfStatement() {
    assert!(is!(ModularIf, parse_src("if (x > 0) cube(x);")[0]));
}
#[test]
fn ModularIfTest__IfWithBlock() {
    assert!(is!(ModularIf, parse_src("if (x > 0) { cube(x); sphere(1); }")[0]));
}
#[test]
fn ModularIfTest__IfElseStatement() {
    assert!(is!(ModularIfElse, parse_src("if (x > 0) cube(x); else sphere(5);")[0]));
}
#[test]
fn ModularIfTest__IfElseWithBlocks() {
    assert!(is!(ModularIfElse, parse_src("if (x > 0) { cube(x); } else { sphere(5); }")[0]));
}
#[test]
fn ModularIfTest__IfNested() {
    // Dangling else binds to the inner if -- outer statement is a plain ModularIf.
    assert!(is!(ModularIf, parse_src("if (true) if (false) cube(10); else sphere(5);")[0]));
}
#[test]
fn ModularIfTest__IfWithExpression() {
    assert!(is!(ModularIf, parse_src("if (x > 0 && y < 10) cube(10);")[0]));
}

// -- ModularFor -----------------------------------------------------------

#[test]
fn ModularForTest__Simple() {
    let ast = parse_src("for (i=[0:5]) cube(i);");
    let f = cast!(ModularFor, ast[0]);
    assert_eq!(f.assignments.len(), 1);
    assert_eq!(f.assignments[0].name.name, "i");
}
#[test]
fn ModularForTest__MultiVariable() {
    let ast = parse_src("for (i=[0:2], j=[0:2]) translate([i,j,0]) cube(1);");
    let f = cast!(ModularFor, ast[0]);
    assert_eq!(f.assignments.len(), 2);
}
#[test]
fn ModularForTest__RangeWithStep() {
    assert!(is!(ModularFor, parse_src("for (i=[0:2:10]) translate([i, 0, 0]) cube(1);")[0]));
}
#[test]
fn ModularForTest__ForVector() {
    assert!(is!(ModularFor, parse_src("for (i=[1, 2, 3]) translate([i, 0, 0]) cube(1);")[0]));
}
#[test]
fn ModularForTest__WithBlock() {
    assert!(is!(ModularFor, parse_src("for (i=[0:5]) { translate([i,0,0]) cube(1); }")[0]));
}

// -- ModularIntersectionFor -----------------------------------------------

#[test]
fn ModularIntersectionForTest__Basic() {
    let ast = parse_src("intersection_for (i=[0:3]) rotate([0,0,i*90]) cube(10);");
    let f = cast!(ModularIntersectionFor, ast[0]);
    assert_eq!(f.assignments.len(), 1);
}
#[test]
fn ModularIntersectionForTest__WithBlock() {
    assert!(is!(ModularIntersectionFor, parse_src("intersection_for(i=[0:5]) { translate([i, 0, 0]) cube(1); }")[0]));
}
#[test]
fn ModularIntersectionForTest__MultipleVars() {
    let ast = parse_src("intersection_for(i=[0:5], j=[0:3]) translate([i, j, 0]) cube(1);");
    let f = cast!(ModularIntersectionFor, ast[0]);
    assert_eq!(f.assignments.len(), 2);
}

// -- ModularLet -------------------------------------------------------

#[test]
fn ModularLetTest__Basic() {
    let ast = parse_src("let (x=10) cube(x);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.assignments.len(), 1);
    assert_eq!(l.assignments[0].name.name, "x");
}
#[test]
fn ModularLetTest__Multiple() {
    let ast = parse_src("let(x=10, y=20) cube([x, y, 10]);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.assignments.len(), 2);
}
#[test]
fn ModularLetTest__WithBlock() {
    assert!(is!(ModularLet, parse_src("let(x=10) { cube(x); }")[0]));
}
#[test]
fn ModularLetTest__Nested() {
    let ast = parse_src("let(x=10) let(y=x*2) cube(y);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.body.len(), 1);
    assert!(is!(ModularLet, l.body[0]));
}

// -- ModularEcho ------------------------------------------------------

#[test]
fn ModularEchoTest__Basic() {
    let ast = parse_src("echo(\"hello\") cube(1);");
    let e = cast!(ModularEcho, ast[0]);
    assert_eq!(e.arguments.len(), 1);
}
#[test]
fn ModularEchoTest__MultipleArgs() {
    let ast = parse_src("echo(\"Hello\", \"World\") cube(10);");
    let e = cast!(ModularEcho, ast[0]);
    assert_eq!(e.arguments.len(), 2);
}
#[test]
fn ModularEchoTest__WithBlock() {
    assert!(is!(ModularEcho, parse_src("echo(\"Hello\") { cube(10); }")[0]));
}

// -- ModularAssert ------------------------------------------------------

#[test]
fn ModularAssertTest__Basic() {
    let ast = parse_src("assert(x > 0) cube(x);");
    let a = cast!(ModularAssert, ast[0]);
    assert_eq!(a.arguments.len(), 1);
}
#[test]
fn ModularAssertTest__WithMessage() {
    let ast = parse_src("assert(true, \"Error message\") cube(10);");
    let a = cast!(ModularAssert, ast[0]);
    assert_eq!(a.arguments.len(), 2);
}
#[test]
fn ModularAssertTest__WithBlock() {
    assert!(is!(ModularAssert, parse_src("assert(true) { cube(10); }")[0]));
}

// -- LetOp (expression-position let_) -------------------------------------

#[test]
fn LetExprTest__Basic() {
    let ast = parse_src("x = let(a=1, b=2) a + b;");
    let a = cast!(Assignment, ast[0]);
    let let_ = cast!(LetOp, a.expr);
    assert_eq!(let_.assignments.len(), 2);
}
#[test]
fn LetExprTest__Nested() {
    let ast = parse_src("x = let(a=1) let(b=2) a + b;");
    let a = cast!(Assignment, ast[0]);
    let let_ = cast!(LetOp, a.expr);
    assert!(is!(LetOp, let_.body));
}

// -- EchoOp / AssertOp (expression-position) ------------------------------

#[test]
fn EchoExprTest__Basic() {
    let ast = parse_src("x = echo(\"val\", y) y;");
    let a = cast!(Assignment, ast[0]);
    let echo = cast!(EchoOp, a.expr);
    assert_eq!(echo.arguments.len(), 2);
}
#[test]
fn EchoExprTest__NoBodyDefaultsToUndefined() {
    let ast = parse_src("x = echo(\"val\");");
    let a = cast!(Assignment, ast[0]);
    let echo = cast!(EchoOp, a.expr);
    assert!(is!(UndefinedLiteral, echo.body));
}

#[test]
fn AssertExprTest__Basic() {
    let ast = parse_src("x = assert(y > 0) y;");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(AssertOp, a.expr));
}
#[test]
fn AssertExprTest__NoBodyDefaultsToUndefined() {
    let ast = parse_src("x = assert(y > 0);");
    let a = cast!(Assignment, ast[0]);
    let assert_op = cast!(AssertOp, a.expr);
    assert!(is!(UndefinedLiteral, assert_op.body));
}

// -- Argument/assignment count sweeps -------------------------------------

#[test]
fn ModularEchoArgCounts__Zero() {
    let ast = parse_src("echo();");
    let e = cast!(ModularEcho, ast[0]);
    assert_eq!(e.arguments.len(), 0);
}
#[test]
fn ModularEchoArgCounts__Two() {
    let ast = parse_src("echo(1, 2);");
    let e = cast!(ModularEcho, ast[0]);
    assert_eq!(e.arguments.len(), 2);
}
#[test]
fn ModularEchoArgCounts__Three() {
    let ast = parse_src("echo(1, 2, 3);");
    let e = cast!(ModularEcho, ast[0]);
    assert_eq!(e.arguments.len(), 3);
}

#[test]
fn ModularAssertArgCounts__Two() {
    let ast = parse_src("assert(true, \"msg\");");
    let a = cast!(ModularAssert, ast[0]);
    assert_eq!(a.arguments.len(), 2);
}

#[test]
fn ModularLetAssignmentCounts__Zero() {
    let ast = parse_src("let() cube(1);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.assignments.len(), 0);
}
#[test]
fn ModularLetAssignmentCounts__Two() {
    let ast = parse_src("let(x=1, y=2) cube(x);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.assignments.len(), 2);
}
#[test]
fn ModularLetAssignmentCounts__Three() {
    let ast = parse_src("let(x=1, y=2, z=3) cube(x);");
    let l = cast!(ModularLet, ast[0]);
    assert_eq!(l.assignments.len(), 3);
}

#[test]
fn ModularForAssignmentCounts__Two() {
    let ast = parse_src("for (i=[0:3], j=[0:2]) cube(i);");
    let f = cast!(ModularFor, ast[0]);
    assert_eq!(f.assignments.len(), 2);
}
#[test]
fn ModularForAssignmentCounts__Three() {
    let ast = parse_src("for (i=[0:3], j=[0:2], k=[0:1]) cube(i);");
    let f = cast!(ModularFor, ast[0]);
    assert_eq!(f.assignments.len(), 3);
}

#[test]
fn ModularIntersectionForCounts__Two() {
    let ast = parse_src("intersection_for (i=[0:3], j=[0:2]) cube(i);");
    let f = cast!(ModularIntersectionFor, ast[0]);
    assert_eq!(f.assignments.len(), 2);
}

// -- each (shallow smoke tests, matching the reference) -------------------

#[test]
fn EachTest__InListcomp() {
    let ast = parse_src("x = [each [1, 2, 3]];");
    assert!(is!(Assignment, ast[0]));
}
#[test]
fn EachTest__Nested() {
    let ast = parse_src("x = [each [each [1, 2, 3]]];");
    assert!(is!(Assignment, ast[0]));
}
