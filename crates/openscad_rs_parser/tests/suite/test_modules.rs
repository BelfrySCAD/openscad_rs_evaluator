use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_modules.py.

// -- Module declarations --------------------------------------------

#[test]
fn ModuleDeclarationTest__Simple() {
    let ast = parse_src("module foo() { cube(1); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.name.name, "foo");
    assert_eq!(m.parameters.len(), 0);
    assert_eq!(m.children.len(), 1);
}

#[test]
fn ModuleDeclarationTest__WithParams() {
    let ast = parse_src("module box(size, center=true) { cube(size, center=center); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 2);
    assert_eq!(m.parameters[0].name.name, "size");
    assert_eq!(m.parameters[1].name.name, "center");
    assert!(m.parameters[1].default_value.is_some());
}

#[test]
fn ModuleDeclarationTest__EmptyBody() {
    let ast = parse_src("module empty() { }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 0);
}

#[test]
fn ModuleDeclarationTest__SingleStatementBody() {
    let ast = parse_src("module foo() cube(1);");
    assert!(is!(ModuleDeclaration, ast[0]));
}

#[test]
fn ModuleDeclarationTest__Str() {
    let ast = parse_src("module foo(x) { cube(x); }");
    let s = ast[0].to_string();
    assert!(s.contains("module"));
    assert!(s.contains("foo"));
}

#[test]
fn ModuleDeclarationTest__MultipleParametersTrailingComma() {
    let ast = parse_src("module test(x, y,) {}");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 2);
}

#[test]
fn ModuleDeclarationTest__NamedParameters() {
    let ast = parse_src("module test(x=1, y=2) {}");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 2);
    assert!(m.parameters[0].default_value.is_some());
    assert!(m.parameters[1].default_value.is_some());
}

#[test]
fn ModuleDeclarationTest__WithBody() {
    let ast = parse_src("module test() { cube(10); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 1);
}

#[test]
fn ModuleDeclarationTest__MultipleStatements() {
    let ast = parse_src("module test() { cube(10); sphere(5); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 2);
}

#[test]
fn ModuleDeclarationTest__MixedStatements() {
    let ast = parse_src("module test(a, b=2) { s = 3 * a + b; cube(s); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 2);
    assert!(is!(Assignment, m.children[0]));
    assert!(is!(ModularCall, m.children[1]));
}

#[test]
fn ModuleDeclarationTest__Nested() {
    let ast = parse_src("module outer() { module inner() {} }");
    let outer = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(outer.name.name, "outer");
    assert_eq!(outer.children.len(), 1);
    let inner = cast!(ModuleDeclaration, outer.children[0]);
    assert_eq!(inner.name.name, "inner");
}

#[test]
fn ModuleDeclarationTest__WithComment() {
    let code = "module test() {\nsphere(5);\n// comment\ncube(10);}";
    parse_src(code);
    let ast = parse_src(code);
    assert!(is!(ModuleDeclaration, ast[0]));
    get_ast_from_string(code, /*includeComments=*/true, "<string>").unwrap();
}

// -- Modular calls ------------------------------------------------------

#[test]
fn ModularCallTest__SimpleCall() {
    let ast = parse_src("cube(10);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.name.name, "cube");
}

#[test]
fn ModularCallTest__WithPositionalArgs() {
    let ast = parse_src("translate([1, 2, 3]) cube(1);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.name.name, "translate");
    assert_eq!(c.children.len(), 1);
}

#[test]
fn ModularCallTest__WithNamedArgs() {
    let ast = parse_src("cube(size=10, center=true);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 2);
    assert!(is!(NamedArgument, c.arguments[0]));
    assert!(is!(NamedArgument, c.arguments[1]));
}

#[test]
fn ModularCallTest__WithMixedArgs() {
    let ast = parse_src("foo(1, b=2);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 2);
    assert!(is!(PositionalArgument, c.arguments[0]));
    assert!(is!(NamedArgument, c.arguments[1]));
}

#[test]
fn ModularCallTest__NestedCalls() {
    let ast = parse_src("translate([1,0,0]) rotate([0,0,45]) cube(1);");
    let outer = cast!(ModularCall, ast[0]);
    assert_eq!(outer.name.name, "translate");
    assert_eq!(outer.children.len(), 1);
    let inner = cast!(ModularCall, outer.children[0]);
    assert_eq!(inner.name.name, "rotate");
}

// Not from the Python suite (which never exercises str() with non-empty
// children on ModularCall) -- regression test for a deliberate C++ deviation
// from nodes.py, see the comment on ModularCall::toString() in
// module_instantiation.cpp.
#[test]
fn ModularCallTest__StrRendersChildren() {
    let ast = parse_src("translate([1,0,0]) cube(1);");
    assert_eq!(ast[0].to_string(), "translate([1, 0, 0]) cube(1)");
}

#[test]
fn ModularCallTest__WithBlockChildren() {
    let ast = parse_src("union() { cube(1); sphere(2); }");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.children.len(), 2);
}

#[test]
fn ModularCallTest__EmptyStatement() {
    let ast = parse_src("cube(1);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.children.len(), 0);
}

#[test]
fn ModularCallTest__SingleArg() {
    let ast = parse_src("cube(10);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 1);
}

#[test]
fn ModularCallTest__VectorArgIsSingleArgument() {
    let ast = parse_src("cube([10, 20, 30]);");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 1);
}

// -- Modifiers ------------------------------------------------------

#[test]
fn ModifiersTest__ShowOnly() {
    let ast = parse_src("!cube(1);");
    let m = cast!(ModularModifierShowOnly, ast[0]);
    assert!(is!(ModularCall, m.child));
}
#[test]
fn ModifiersTest__Highlight() {
    assert!(is!(ModularModifierHighlight, parse_src("#cube(1);")[0]));
}
#[test]
fn ModifiersTest__Background() {
    assert!(is!(ModularModifierBackground, parse_src("%cube(1);")[0]));
}
#[test]
fn ModifiersTest__Disable() {
    assert!(is!(ModularModifierDisable, parse_src("*cube(1);")[0]));
}
#[test]
fn ModifiersTest__Nested() {
    let ast = parse_src("!#cube(1);");
    let outer = cast!(ModularModifierShowOnly, ast[0]);
    assert!(is!(ModularModifierHighlight, outer.child));
}
#[test]
fn ModifiersTest__Str() {
    let ast = parse_src("!cube(1);");
    assert_eq!(ast[0].to_string(), "!cube(1)");
}
#[test]
fn ModifiersTest__WithTransform() {
    let ast = parse_src("!translate([1, 2, 3]) cube(10);");
    let m = cast!(ModularModifierShowOnly, ast[0]);
    let call = cast!(ModularCall, m.child);
    assert_eq!(call.name.name, "translate");
}

// -- Complex module bodies ------------------------------------------------

#[test]
fn ModuleComplexTest__WithVariables() {
    let ast = parse_src("module test() { x = 10; cube(x); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 2);
}
#[test]
fn ModuleComplexTest__WithConditionals() {
    let ast = parse_src("module test() { if (true) cube(10); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 1);
    assert!(is!(ModularIf, m.children[0]));
}
#[test]
fn ModuleComplexTest__WithLoops() {
    let ast = parse_src("module test() { for (i = [0:5]) translate([i, 0, 0]) cube(1); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 1);
    assert!(is!(ModularFor, m.children[0]));
}
#[test]
fn ModuleComplexTest__InstantiationInExpression() {
    parse_src("x = cube(10);");
}

// -- child_statement block-children regression tests ---------------------

#[test]
fn ChildStatementMultipleChildren__ModularCallBlockAllChildrenReturned() {
    let ast = parse_src("\ntranslate([1, 2, 3])\n    rotate([4, 5, 6]) {\n        cube([7, 7, 7]);\n        cube([8, 8, 8]);\n        cube([9, 9, 9]);\n    }\n");
    let translate = cast!(ModularCall, ast[0]);
    assert_eq!(translate.name.name, "translate");
    assert_eq!(translate.children.len(), 1);
    let rotate = cast!(ModularCall, translate.children[0]);
    assert_eq!(rotate.name.name, "rotate");
    assert_eq!(rotate.children.len(), 3);
    for c in &rotate.children {
        let call = cast!(ModularCall, c);
        assert_eq!(call.name.name, "cube");
    }
}

#[test]
fn ChildStatementMultipleChildren__ForBlockAllChildrenReturned() {
    let ast = parse_src("for (i = [0:2]) { cube(i); sphere(i); }");
    let for_node = cast!(ModularFor, ast[0]);
    assert_eq!(for_node.body.len(), 2);
    assert_eq!(cast!(ModularCall, for_node.body[0]).name.name, "cube");
    assert_eq!(cast!(ModularCall, for_node.body[1]).name.name, "sphere");
}

#[test]
fn ChildStatementMultipleChildren__IfBlockAllChildrenReturned() {
    let ast = parse_src("if (true) { cube(1); sphere(2); cylinder(3); }");
    let if_node = cast!(ModularIf, ast[0]);
    assert_eq!(if_node.true_branch.len(), 3);
}

#[test]
fn ChildStatementMultipleChildren__IfElseBlockBothBranchesComplete() {
    let ast = parse_src("if (true) { cube(1); sphere(2); } else { cylinder(3); cube(4); }");
    let if_node = cast!(ModularIfElse, ast[0]);
    assert_eq!(if_node.true_branch.len(), 2);
    assert_eq!(if_node.false_branch.len(), 2);
}

#[test]
fn ChildStatementMultipleChildren__SingleChildStatementStillWorks() {
    let ast = parse_src("translate([1, 0, 0]) cube(5);");
    let translate = cast!(ModularCall, ast[0]);
    assert_eq!(translate.children.len(), 1);
    assert_eq!(cast!(ModularCall, translate.children[0]).name.name, "cube");
}

// -- Module declaration detailed ------------------------------------------

#[test]
fn ModuleDeclarationDetailed__NoParams() {
    let ast = parse_src("module foo() {}");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 0);
    assert_eq!(m.children.len(), 0);
}
#[test]
fn ModuleDeclarationDetailed__OneParamNoDefault() {
    let ast = parse_src("module foo(x) { cube(x); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 1);
    assert_eq!(m.parameters[0].name.name, "x");
    assert!(m.parameters[0].default_value.is_none());
}
#[test]
fn ModuleDeclarationDetailed__OneParamWithDefault() {
    let ast = parse_src("module foo(x=10) { cube(x); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    let n = cast!(NumberLiteral, m.parameters[0].default_value);
    assert_eq!(n.val, 10.0);
}
#[test]
fn ModuleDeclarationDetailed__ThreeParamsNoDefaults() {
    let ast = parse_src("module foo(x, y, z) { cube([x, y, z]); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 3);
    assert_eq!(m.parameters[0].name.name, "x");
    assert_eq!(m.parameters[1].name.name, "y");
    assert_eq!(m.parameters[2].name.name, "z");
}
#[test]
fn ModuleDeclarationDetailed__ThreeParamsWithDefaults() {
    let ast = parse_src("module foo(x=1, y=2, z=3) { cube([x, y, z]); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 3);
    assert_eq!(cast!(NumberLiteral, m.parameters[0].default_value).val, 1.0);
    assert_eq!(cast!(NumberLiteral, m.parameters[1].default_value).val, 2.0);
    assert_eq!(cast!(NumberLiteral, m.parameters[2].default_value).val, 3.0);
}
#[test]
fn ModuleDeclarationDetailed__MixedParams() {
    let ast = parse_src("module foo(x, y=2, z) { cube([x, y, z]); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.parameters.len(), 3);
    assert!(m.parameters[0].default_value.is_none());
    assert!(m.parameters[1].default_value.is_some());
    assert!(m.parameters[2].default_value.is_none());
}
#[test]
fn ModuleDeclarationDetailed__MultipleChildren() {
    let ast = parse_src("module foo() { cube(10); sphere(5); translate([1,2,3]) cylinder(1, 2); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.children.len(), 3);
    assert_eq!(cast!(ModularCall, m.children[0]).name.name, "cube");
    assert_eq!(cast!(ModularCall, m.children[1]).name.name, "sphere");
    let translate = cast!(ModularCall, m.children[2]);
    assert_eq!(translate.name.name, "translate");
    assert_eq!(translate.children.len(), 1);
}
#[test]
fn ModuleDeclarationDetailed__NoArgsCall() {
    let ast = parse_src("cube();");
    let c = cast!(ModularCall, ast[0]);
    assert_eq!(c.arguments.len(), 0);
}
#[test]
fn ModuleDeclarationDetailed__ChainedCalls() {
    let ast = parse_src("translate([1, 2, 3]) rotate([0, 0, 45]) cube(10);");
    let outer = cast!(ModularCall, ast[0]);
    assert_eq!(outer.name.name, "translate");
    assert_eq!(outer.children.len(), 1);
    let mid = cast!(ModularCall, outer.children[0]);
    assert_eq!(mid.name.name, "rotate");
    assert_eq!(mid.children.len(), 1);
    let inner = cast!(ModularCall, mid.children[0]);
    assert_eq!(inner.name.name, "cube");
}

// OpenSCAD's grammar (child_statements) lets a child block hold module calls
// and assignments, never a declaration: each of these is a parse error in
// OpenSCAD 2026.11-RC1 ("Parser error: syntax error"). We accepted them.
#[test]
fn ChildBlocks__RejectDeclarations() {
    for src in [
             "translate([1,0,0]) { module m() cube(1); m(); }",
             "union() { function f() = 1; cube(f()); }",
             "if (true) { module m() cube(1); }",
             "if (true) cube(1); else { function f() = 1; }",
             "for (i = [0:1]) { module m() cube(1); }",
             "let (a = 1) { function f() = a; }",
             "intersection_for (i = [0:1]) { module m() cube(1); }",
             "translate([1,0,0]) module m() cube(1);",
             "translate([1,0,0]) { { module m() cube(1); } }",
         ] {
        assert!(try_parse(src).is_err());
    }
}

// ...while a file, a module body and a plain { } block may still declare,
// and a child block may still assign (all accepted by RC1).
#[test]
fn ChildBlocks__AcceptDeclarationsElsewhereAndAssignmentsInChildren() {
    for src in [
             "{ module m() cube(1); m(); }",
             "module o() { module m() cube(1); m(); }",
             "module o() { { function f() = 1; } }",
             "translate([1,0,0]) { a = 1; cube(a); }",
             "if (true) { a = 2; { b = a; cube(b); } }",
         ] {
        parse_src(src);
    }
}
