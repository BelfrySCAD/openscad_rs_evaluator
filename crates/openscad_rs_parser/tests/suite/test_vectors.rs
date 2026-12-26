use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_vectors.py.

// -- Vectors --------------------------------------------------------------

#[test]
fn Vectors__EmptyVector() {
    let lc = cast!(ListComprehension, E("[]"));
    assert_eq!(lc.elements.len(), 0);
}
#[test]
fn Vectors__SimpleVector() {
    let lc = cast!(ListComprehension, E("[1, 2, 3]"));
    assert_eq!(lc.elements.len(), 3);
}
#[test]
fn Vectors__NestedVector() {
    let lc = cast!(ListComprehension, E("[[1, 2], [3, 4]]"));
    assert_eq!(lc.elements.len(), 2);
    assert!(is!(ListComprehension, lc.elements[0]));
}
#[test]
fn Vectors__TrailingComma() {
    let lc = cast!(ListComprehension, E("[1, 2, 3,]"));
    assert_eq!(lc.elements.len(), 3);
}
#[test]
fn Vectors__VectorStr() {
    assert_eq!(E("[1, 2, 3]").to_string(), "[1, 2, 3]");
}
#[test]
fn Vectors__SingleElement() {
    let lc = cast!(ListComprehension, E("[1]"));
    assert_eq!(lc.elements.len(), 1);
}
#[test]
fn Vectors__MixedTypes() {
    let lc = cast!(ListComprehension, E("[1, \"hello\", true]"));
    assert_eq!(lc.elements.len(), 3);
    assert!(is!(NumberLiteral, lc.elements[0]));
    assert!(is!(StringLiteral, lc.elements[1]));
    assert!(is!(BooleanLiteral, lc.elements[2]));
}
#[test]
fn Vectors__WithExpressions() {
    let lc = cast!(ListComprehension, E("[1 + 2, 3 * 4, 5 / 6]"));
    assert_eq!(lc.elements.len(), 3);
}

// -- Ranges -----------------------------------------------------------

#[test]
fn Ranges__TwoPart() {
    let r = cast!(RangeLiteral, E("[0:10]"));
    assert_eq!(cast!(NumberLiteral, r.start).val, 0.0);
    assert_eq!(cast!(NumberLiteral, r.end).val, 10.0);
    assert_eq!(cast!(NumberLiteral, r.step).val, 1.0);
}
#[test]
fn Ranges__ThreePart() {
    let r = cast!(RangeLiteral, E("[0:2:10]"));
    assert_eq!(cast!(NumberLiteral, r.start).val, 0.0);
    assert_eq!(cast!(NumberLiteral, r.step).val, 2.0);
    assert_eq!(cast!(NumberLiteral, r.end).val, 10.0);
}
#[test]
fn Ranges__Str() {
    let s = E("[0:2:10]").to_string();
    assert!(s.contains('0'));
    assert!(s.contains("10"));
}
#[test]
fn Ranges__Negative() {
    assert!(is!(RangeLiteral, E("[-5:5]")));
}
#[test]
fn Ranges__Expressions() {
    assert!(is!(RangeLiteral, E("[0:2*5:10]")));
}

// -- List comprehensions --------------------------------------------------

#[test]
fn ListComprehensions__ForComprehension() {
    let lc = cast!(ListComprehension, E("[for (i=[0:5]) i]"));
    assert_eq!(lc.elements.len(), 1);
    assert!(is!(ListCompFor, lc.elements[0]));
}
#[test]
fn ListComprehensions__CForComprehension() {
    let lc = cast!(ListComprehension, E("[for (i=0; i<5; i=i+1) i]"));
    assert!(is!(ListCompCFor, lc.elements[0]));
}
#[test]
fn ListComprehensions__IfComprehension() {
    let lc = cast!(ListComprehension, E("[for (i=[0:5]) if (i > 2) i]"));
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert!(is!(ListCompIf, for_elem.body));
}
#[test]
fn ListComprehensions__IfElseComprehension() {
    let lc = cast!(ListComprehension, E("[for (i=[0:5]) if (i > 2) i else -i]"));
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert!(is!(ListCompIfElse, for_elem.body));
}
#[test]
fn ListComprehensions__LetComprehension() {
    let lc = cast!(ListComprehension, E("[let (a=1) for (i=[0:3]) i]"));
    assert!(is!(ListCompLet, lc.elements[0]));
}
#[test]
fn ListComprehensions__LetExprInVectorIsLetOp() {
    // A bare `let(...)` (no following `for`) is a LetOp, NOT ListCompLet.
    let lc = cast!(ListComprehension, E("[let (a=1) a]"));
    assert!(is!(LetOp, lc.elements[0]));
}
#[test]
fn ListComprehensions__EachComprehension() {
    let lc = cast!(ListComprehension, E("[each [1, 2, 3]]"));
    assert!(is!(ListCompEach, lc.elements[0]));
}
#[test]
fn ListComprehensions__MultipleAssignmentsFor() {
    let lc = cast!(ListComprehension, E("[for (i=[0:2], j=[0:2]) [i, j]]"));
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert_eq!(for_elem.assignments.len(), 2);
}
#[test]
fn ListComprehensions__EachAstDetail() {
    let outer = cast!(ListComprehension, E("[each [1, 2, 3]]"));
    assert_eq!(outer.elements.len(), 1);
    let each = cast!(ListCompEach, outer.elements[0]);
    let inner = cast!(ListComprehension, each.body);
    assert_eq!(inner.elements.len(), 3);
    for e in &inner.elements {
        assert!(is!(NumberLiteral, e));
    }
}
#[test]
fn ListComprehensions__EachStr() {
    assert_eq!(E("[each [1, 2, 3]]").to_string(), "[each [1, 2, 3]]");
}
#[test]
fn ListComprehensions__EachInFor() {
    let lc = cast!(ListComprehension, E("[for (i = [0:2]) each [i, i+1]]"));
    assert!(is!(ListCompFor, lc.elements[0]));
}
#[test]
fn ListComprehensions__NestedEach() {
    let outer = cast!(ListComprehension, E("[each [each [1, 2, 3]]]"));
    assert!(is!(ListCompEach, outer.elements[0]));
}
#[test]
fn ListComprehensions__ForIfComprehension() {
    assert!(is!(ListComprehension, E("[for (i = [0:10]) if (i % 2 == 0) i * 2]")));
}
#[test]
fn ListComprehensions__ForLetIfComprehension() {
    assert!(is!(ListComprehension, E("[for (i = [0:10]) let(j = i * 2) if (j > 5) j]")));
}
#[test]
fn ListComprehensions__ParenListcomp() {
    let lc = cast!(ListComprehension, E("[(for (i = [0:3]) i)]"));
    assert_eq!(lc.elements.len(), 1);
    assert!(is!(ListCompFor, lc.elements[0]));
}
#[test]
fn ListComprehensions__TwoForElements() {
    let lc = cast!(ListComprehension, E("[for (i = [0:3]) i, for (j = [0:2]) j]"));
    assert_eq!(lc.elements.len(), 2);
    for e in &lc.elements {
        assert!(is!(ListCompFor, e));
    }
}
#[test]
fn ListComprehensions__MixedElements() {
    let lc = cast!(ListComprehension, E("[1, for (i = [0:2]) i, 3]"));
    assert_eq!(lc.elements.len(), 3);
}
#[test]
fn ListComprehensions__ForExpression() {
    let lc = cast!(ListComprehension, E("[for (i = [0:5]) i * 2]"));
    assert!(is!(ListCompFor, lc.elements[0]));
}
#[test]
fn ListComprehensions__ForNested() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) [for (j = [0:3]) i + j]]")));
}
#[test]
fn ListComprehensions__IfNested() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) if (i > 0) if (i < 5) i]")));
}
#[test]
fn ListComprehensions__LetSimple() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) let(j = i * 2) j]")));
}
#[test]
fn ListComprehensions__LetMultiple() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) let(j = i * 2, k = j + 1) k]")));
}
#[test]
fn ListComprehensions__LetNested() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) let(j = i * 2) let(k = j + 1) k]")));
}
#[test]
fn ListComprehensions__NestedComplex() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) [for (j = [0:3]) if (i + j > 3) i + j]]")));
}
#[test]
fn ListComprehensions__Parentheses() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) (i * 2)]")));
}
#[test]
fn ListComprehensions__NestedParentheses() {
    assert!(is!(ListComprehension, E("[for (i = [0:5]) (for (j = [0:3]) i + j)]")));
}
#[test]
fn ListComprehensions__ParenExprAst() {
    let ast = parse_src("x = [(for (i = [0:3]) i)];");
    let a = cast!(Assignment, ast[0]);
    let comp = cast!(ListComprehension, a.expr);
    assert_eq!(comp.elements.len(), 1);
    assert!(is!(ListCompFor, comp.elements[0]));
}

// -- ListCompCFor inits/incrs counts -------------------------------------

fn cfor_of(code: &str) -> Typed<ListCompCFor> {
    cast!(ListCompCFor, cast!(ListComprehension, E(code)).elements[0])
}

#[test]
fn ListCompCFor__OneInitOneIncr() {
    let c = cfor_of("[for (i = 0; i < 5; i = i + 1) i]");
    assert_eq!(c.inits.len(), 1);
    assert_eq!(c.incrs.len(), 1);
}
#[test]
fn ListCompCFor__TwoInits() {
    let c = cfor_of("[for (i = 0, j = 1; i < 5; i = i + 1) i]");
    assert_eq!(c.inits.len(), 2);
}
#[test]
fn ListCompCFor__TwoIncrs() {
    let c = cfor_of("[for (i = 0; i < 5; i = i + 1, j = i * 2) i]");
    assert_eq!(c.incrs.len(), 2);
}
#[test]
fn ListCompCFor__BothZero() {
    let c = cfor_of("[for ( ; i < 5 ; ) i]");
    assert_eq!(c.inits.len(), 0);
    assert_eq!(c.incrs.len(), 0);
}
#[test]
fn ListCompCFor__ZeroInits() {
    let c = cfor_of("[for ( ; i < 5 ; i = i + 1) i]");
    assert_eq!(c.inits.len(), 0);
}
#[test]
fn ListCompCFor__OneInit() {
    let c = cfor_of("[for (i = 0 ; i < 5 ; i = i + 1) i]");
    assert_eq!(c.inits.len(), 1);
}
#[test]
fn ListCompCFor__ThreeInits() {
    let c = cfor_of("[for (i = 0, j = 1, k = 2 ; i < 5 ; i = i + 1) i]");
    assert_eq!(c.inits.len(), 3);
}
#[test]
fn ListCompCFor__ZeroIncrs() {
    let c = cfor_of("[for (i = 0 ; i < 5 ; ) i]");
    assert_eq!(c.incrs.len(), 0);
}
#[test]
fn ListCompCFor__OneIncr() {
    let c = cfor_of("[for (i = 0 ; i < 5 ; i = i + 1) i]");
    assert_eq!(c.incrs.len(), 1);
}
#[test]
fn ListCompCFor__ThreeIncrs() {
    let c = cfor_of("[for (i = 0 ; i < 5 ; i = i + 1, j = i * 2, k = 3) i]");
    assert_eq!(c.incrs.len(), 3);
}

// -- ListCompFor assignment counts ---------------------------------------

fn for_of(code: &str) -> Typed<ListCompLet> {
    cast!(ListCompFor, cast!(ListComprehension, E(code)).elements[0])
}

#[test]
fn ListCompForAssignments__One() {
    assert_eq!(for_of("[for (i = [0:5]) i]").assignments.len(), 1);
}
#[test]
fn ListCompForAssignments__Two() {
    assert_eq!(for_of("[for (i = [0:5], j = [0:3]) i + j]").assignments.len(), 2);
}
#[test]
fn ListCompForAssignments__Three() {
    assert_eq!(for_of("[for (i = [0:5], j = [0:3], k = [0:2]) i + j + k]").assignments.len(), 3);
}

// -- ListCompLet assignment counts ---------------------------------------

fn let_of(code: &str) -> Typed<ListCompLet> {
    cast!(ListCompLet, cast!(ListComprehension, E(code)).elements[0])
}

#[test]
fn ListCompLetAssignments__One() {
    assert_eq!(let_of("[let(a = 1) for (i = [0:3]) a + i]").assignments.len(), 1);
}
#[test]
fn ListCompLetAssignments__Two() {
    assert_eq!(let_of("[let(a = 1, b = 2) for (i = [0:3]) a + b + i]").assignments.len(), 2);
}
#[test]
fn ListCompLetAssignments__Three() {
    assert_eq!(let_of("[let(a = 1, b = 2, c = 3) for (i = [0:3]) a + b + c + i]").assignments.len(), 3);
}

// -- Vector operations ------------------------------------------------

#[test]
fn VectorOperations__VectorAssignment() {
    let ast = parse_src("x = [1, 2, 3];");
    let a = cast!(Assignment, ast[0]);
    assert!(is!(ListComprehension, a.expr));
}
#[test]
fn VectorOperations__VectorInFunction() {
    parse_src("cube([10, 20, 30]);");
}
#[test]
fn VectorOperations__VectorInExpression() {
    parse_src("x = [1, 2, 3] + [4, 5, 6];");
}
#[test]
fn VectorOperations__VectorAccess() {
    let ast = parse_src("x = vec[0];");
    assert!(is!(Assignment, ast[0]));
}
