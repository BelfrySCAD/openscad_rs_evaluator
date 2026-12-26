use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_scope.py.
//
// Note: Scope::__repr__ (Python's debug repr, e.g. "vars=[x] funcs=[none]
// mods=[none]") has no C++ equivalent -- it's a pure debug-string
// convenience with no behavioral content, so test_repr_empty/
// test_repr_with_bindings aren't ported. Everything else is.

// -- Scope basics (Scope class in isolation) -------------------------

#[test]
fn ScopeBasics__EmptyScope() {
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    assert!(table.parent(scope).is_none());
    assert!(table.lookup_variable(scope, "x").is_none());
    assert!(table.lookup_function(scope, "f").is_none());
    assert!(table.lookup_module(scope, "m").is_none());
}

#[test]
fn ScopeBasics__LookupVariableNotFound() {
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    assert!(table.lookup_variable(scope, "x").is_none());
}
#[test]
fn ScopeBasics__LookupFunctionNotFound() {
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    assert!(table.lookup_function(scope, "f").is_none());
}
#[test]
fn ScopeBasics__LookupModuleNotFound() {
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    assert!(table.lookup_module(scope, "m").is_none());
}

#[test]
fn ScopeBasics__ChildScope() {
    let mut table = ScopeTable::new();
    let parent = table.new_root();
    let child = table.child_scope(parent);
    assert_eq!(table.parent(child), Some(parent));
    assert!(table.lookup_variable(child, "x").is_none());
}

#[test]
fn ScopeBasics__DefineAndLookupVariable() {
    let ast = parse_src("x = 1;");
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    table.define_variable(scope, "x", &ast[0]);
    assert_node!(table.lookup_variable(scope, "x"), ast[0]);
}
#[test]
fn ScopeBasics__DefineAndLookupFunction() {
    let ast = parse_src("function f(a) = a;");
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    table.define_function(scope, "f", &ast[0]);
    assert_node!(table.lookup_function(scope, "f"), ast[0]);
}
#[test]
fn ScopeBasics__DefineAndLookupModule() {
    let ast = parse_src("module m() { cube(1); }");
    let mut table = ScopeTable::new();
    let scope = table.new_root();
    table.define_module(scope, "m", &ast[0]);
    assert_node!(table.lookup_module(scope, "m"), ast[0]);
}

#[test]
fn ScopeBasics__LookupVariableInParent() {
    let ast = parse_src("x = 1;");
    let mut table = ScopeTable::new();
    let parent = table.new_root();
    let child = table.child_scope(parent);
    table.define_variable(parent, "x", &ast[0]);
    assert_node!(table.lookup_variable(child, "x"), ast[0]);
}
#[test]
fn ScopeBasics__LookupFunctionInParent() {
    let ast = parse_src("function f(a) = a;");
    let mut table = ScopeTable::new();
    let parent = table.new_root();
    let child = table.child_scope(parent);
    table.define_function(parent, "f", &ast[0]);
    assert_node!(table.lookup_function(child, "f"), ast[0]);
}
#[test]
fn ScopeBasics__LookupModuleInParent() {
    let ast = parse_src("module m() { cube(1); }");
    let mut table = ScopeTable::new();
    let parent = table.new_root();
    let child = table.child_scope(parent);
    table.define_module(parent, "m", &ast[0]);
    assert_node!(table.lookup_module(child, "m"), ast[0]);
}

// -- build_scopes basics --------------------------------------------

#[test]
fn ScopeBuilderBasics__EmptyAst() {
    let scope = build_scopes(&[]);
    assert!(scope.lookup_variable("x").is_none());
}

#[test]
fn ScopeBuilderBasics__SimpleAssignment() {
    let ast = parse_src("x = 42;");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_variable("x").is_some());
    assert_node!(scope.lookup_variable("x"), ast[0]);
}

#[test]
fn ScopeBuilderBasics__AssignmentScopeAttached() {
    let ast = parse_src("x = 42;");
    let scope = build_scopes(&ast);
    assert_eq!(scope_of(&scope, &ast[0]), scope);
}

#[test]
fn ScopeBuilderBasics__MultipleAssignments() {
    let ast = parse_src("x = 1;\ny = 2;\nz = 3;");
    let scope = build_scopes(&ast);
    assert_node!(scope.lookup_variable("x"), ast[0]);
    assert_node!(scope.lookup_variable("y"), ast[1]);
    assert_node!(scope.lookup_variable("z"), ast[2]);
}

// Raw-pointer overload: builds one scope over nodes owned by two separate
// AST vectors, matching how a caller combining declarations pulled in from
// another already-parsed file (e.g. `use <file>` resolution) needs to.
#[test]
fn ScopeBuilderBasics__RawPointerOverloadCombinesTwoOwningVectors() {
    let ast_a = parse_src("x = 1;");
    let ast_b = parse_src("y = 2;");
    let combined = [ast_a[0].clone(), ast_b[0].clone()];
    let scope = build_scopes(&combined);
    assert_node!(scope.lookup_variable("x"), ast_a[0]);
    assert_node!(scope.lookup_variable("y"), ast_b[0]);
    assert_eq!(scope_of(&scope, &ast_a[0]), scope);
    assert_eq!(scope_of(&scope, &ast_b[0]), scope);
}

// -- Function scope -----------------------------------------------------

#[test]
fn FunctionScopeTest__InRoot() {
    let ast = parse_src("function add(a, b) = a + b;");
    let scope = build_scopes(&ast);
    assert_node!(scope.lookup_function("add"), ast[0]);
}

#[test]
fn FunctionScopeTest__ParametersInFunctionScope() {
    let ast = parse_src("function add(a, b) = a + b;");
    let scope = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[0]);
    let body_scope = scope_of(&scope, &func.expr);
    assert!(body_scope.parent().is_some());
    assert!(body_scope.lookup_variable("a").is_some());
    assert!(body_scope.lookup_variable("b").is_some());
}

#[test]
fn FunctionScopeTest__SeesOuterVars() {
    let ast = parse_src("x = 10;\nfunction f(a) = a + x;");
    let scope = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    assert!(scope_of(&scope, &func.expr).lookup_variable("x").is_some());
}

#[test]
fn FunctionScopeTest__ParameterWithDefault() {
    let ast = parse_src("function f(a=5) = a;");
    let func = cast!(FunctionDeclaration, ast[0]);
    assert!(func.parameters[0].default_value.is_some());
}

#[test]
fn FunctionScopeTest__ParameterDefaultVisitedInCallerScope() {
    // "Parameter defaults are evaluated in the caller scope, not the
    // function body scope" -- the single highest-value scope test.
    let ast = parse_src("x = 10;\nfunction f(a=x) = a;");
    let scope = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    let param = &func.parameters[0];
    let default_scope = scope_of(&scope, &param.default_value);
    assert!(default_scope.lookup_variable("x").is_some());
    // Strengthened beyond the Python original: confirm the default's scope
    // really is the caller scope, not the function's own body scope (which
    // would additionally see `a`).
    assert_ne!(default_scope, scope_of(&scope, &func.expr));
    assert!(default_scope.lookup_variable("a").is_none());
}

// -- Module scope -------------------------------------------------------

#[test]
fn ModuleScopeTest__InRoot() {
    let ast = parse_src("module box(size) { cube(size); }");
    let scope = build_scopes(&ast);
    assert_node!(scope.lookup_module("box"), ast[0]);
}

#[test]
fn ModuleScopeTest__ParametersInModuleScope() {
    let ast = parse_src("module box(size) { cube(size); }");
    let scope = build_scopes(&ast);
    let module = cast!(ModuleDeclaration, ast[0]);
    let child_scope = scope_of(&scope, &module.children[0]);
    assert!(child_scope.lookup_variable("size").is_some());
}

#[test]
fn ModuleScopeTest__ParameterWithDefault() {
    let ast = parse_src("module box(size=10) { cube(size); }");
    let module = cast!(ModuleDeclaration, ast[0]);
    assert!(module.parameters[0].default_value.is_some());
}

#[test]
fn ModuleScopeTest__NestedFunctionInModule() {
    let ast = parse_src("module m() {\n  function helper(x) = x * 2;\n  cube(helper(5));\n}");
    let scope = build_scopes(&ast);
    let module = cast!(ModuleDeclaration, ast[0]);
    let body_scope = scope_of(&scope, &module.children[0]);
    assert!(body_scope.lookup_function("helper").is_some());
}

// -- Hoisting -------------------------------------------------------

#[test]
fn HoistingTest__AssignmentHoistedInModule() {
    let ast = parse_src("module m() {\n  cube(val);\n  val = 10;\n}");
    let scope = build_scopes(&ast);
    let module = cast!(ModuleDeclaration, ast[0]);
    let call_node = module.children[0].clone();
    assert!(scope_of(&scope, &call_node).lookup_variable("val").is_some());
}

// -- Let expressions ------------------------------------------------

#[test]
fn LetExpressionsTest__LetOpCreatesScope() {
    let ast = parse_src("x = let(a=1, b=2) a + b;");
    let scope = build_scopes(&ast);
    let let_node = cast!(LetOp, cast!(Assignment, ast[0]).expr);
    let body_scope = scope_of(&scope, &let_node.body);
    assert!(body_scope.lookup_variable("a").is_some());
    assert!(body_scope.lookup_variable("b").is_some());
}

#[test]
fn LetExpressionsTest__LetVarsNotInOuterScope() {
    let ast = parse_src("x = let(a=1) a;");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_variable("a").is_none());
    assert!(scope.lookup_variable("x").is_some());
}

// -- Modular constructs -----------------------------------------------

#[test]
fn ModularConstructsTest__ForCreatesScope() {
    let ast = parse_src("for (i=[0:5]) cube(i);");
    let scope = build_scopes(&ast);
    let for_node = cast!(ModularFor, ast[0]);
    assert!(!(for_node.body.is_empty()));
    assert!(scope_of(&scope, &for_node.body[0]).lookup_variable("i").is_some());
    assert!(scope.lookup_variable("i").is_none());
}

#[test]
fn ModularConstructsTest__IfCreatesScope() {
    let ast = parse_src("if (true) cube(1);");
    let scope = build_scopes(&ast);
    let if_node = cast!(ModularIf, ast[0]);
    assert!(!(if_node.true_branch.is_empty()));
    assert_eq!(scope_of(&scope, &if_node.true_branch[0]).parent(), Some(scope.clone()));
}

#[test]
fn ModularConstructsTest__LetCreatesScope() {
    let ast = parse_src("let (x=5) cube(x);");
    let scope = build_scopes(&ast);
    let let_node = cast!(ModularLet, ast[0]);
    assert!(!(let_node.body.is_empty()));
    assert!(scope_of(&scope, &let_node.body[0]).lookup_variable("x").is_some());
}

#[test]
fn ModularConstructsTest__IfSingleBranch() {
    let ast = parse_src("if (x) cube(1);");
    let scope = build_scopes(&ast);
    let if_node = cast!(ModularIf, ast[0]);
    scope_of(&scope, &if_node.true_branch[0]);
}

#[test]
fn ModularConstructsTest__IfElseSingleBranches() {
    let ast = parse_src("if (x) cube(1); else sphere(2);");
    let scope = build_scopes(&ast);
    let ie_node = cast!(ModularIfElse, ast[0]);
    let true_scope = scope_of(&scope, &ie_node.true_branch[0]);
    let false_scope = scope_of(&scope, &ie_node.false_branch[0]);
    assert_ne!(true_scope, false_scope);
}

#[test]
fn ModularConstructsTest__ForListBody() {
    let ast = parse_src("for (i=[0:3]) { cube(i); sphere(i); }");
    let scope = build_scopes(&ast);
    let for_node = cast!(ModularFor, ast[0]);
    for child in &for_node.body {
        assert!(scope_of(&scope, &child).lookup_variable("i").is_some());
    }
}

#[test]
fn ModularConstructsTest__EchoWithChildren() {
    let ast = parse_src("echo(\"test\") cube(1);");
    let scope = build_scopes(&ast);
    let echo_node = cast!(ModularEcho, ast[0]);
    assert_eq!(scope_of(&scope, &echo_node), scope);
    for child in &echo_node.children {
        scope_of(&scope, &child);
    }
}

#[test]
fn ModularConstructsTest__AssertWithChildren() {
    let ast = parse_src("assert(x > 0) cube(x);");
    let scope = build_scopes(&ast);
    let assert_node = cast!(ModularAssert, ast[0]);
    assert_eq!(scope_of(&scope, &assert_node), scope);
}

#[test]
fn ModularConstructsTest__CallEmptyChildren() {
    let ast = parse_src("cube(1);");
    let scope = build_scopes(&ast);
    assert_eq!(scope_of(&scope, &ast[0]), scope);
}

#[test]
fn ModularConstructsTest__ModifierShowOnly() {
    let ast = parse_src("! cube(1);");
    let scope = build_scopes(&ast);
    let module = cast!(ModularModifierShowOnly, ast[0]);
    scope_of(&scope, &module.child);
    assert_eq!(scope_of(&scope, &module), scope);
}
#[test]
fn ModularConstructsTest__ModifierHighlight() {
    let ast = parse_src("# cube(1);");
    let scope = build_scopes(&ast);
    let module = cast!(ModularModifierHighlight, ast[0]);
    assert_eq!(scope_of(&scope, &module), scope);
}
#[test]
fn ModularConstructsTest__ModifierBackground() {
    let ast = parse_src("% cube(1);");
    let scope = build_scopes(&ast);
    let module = cast!(ModularModifierBackground, ast[0]);
    assert_eq!(scope_of(&scope, &module), scope);
}
#[test]
fn ModularConstructsTest__ModifierDisable() {
    let ast = parse_src("* cube(1);");
    let scope = build_scopes(&ast);
    let module = cast!(ModularModifierDisable, ast[0]);
    assert_eq!(scope_of(&scope, &module), scope);
}

// -- FunctionLiteral recursion --------------------------------------

#[test]
fn FunctionLiteralRecursionTest__SeesAssignedVariable() {
    let ast = parse_src("f = function(x) x + 1;");
    let scope = build_scopes(&ast);
    let func_lit = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert!(scope_of(&scope, &func_lit.body).lookup_variable("x").is_some());
}

#[test]
fn FunctionLiteralRecursionTest__WithDefaultParameter() {
    let ast = parse_src("f = function(x=5) x;");
    let scope = build_scopes(&ast);
    let func_lit = cast!(FunctionLiteral, cast!(Assignment, ast[0]).expr);
    assert!(func_lit.parameters[0].default_value.is_some());
    assert!(scope_of(&scope, &func_lit.body).lookup_variable("x").is_some());
}

#[test]
fn FunctionLiteralRecursionTest__InExpression() {
    let ast = parse_src("x = [1, function(a) a];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let func_lit = cast!(FunctionLiteral, lc.elements[1]);
    assert!(scope_of(&scope, &func_lit.body).lookup_variable("a").is_some());
}

#[test]
fn FunctionLiteralRecursionTest__InTernaryRhs() {
    let ast = parse_src("x = true ? 1 : function(a) a;");
    let scope = build_scopes(&ast);
    let ternary = cast!(TernaryOp, cast!(Assignment, ast[0]).expr);
    let func_lit = cast!(FunctionLiteral, ternary.false_expr);
    assert!(scope_of(&scope, &func_lit.body).lookup_variable("a").is_some());
}

// -- ModularCall children -------------------------------------------

#[test]
fn ModularCallChildrenTest__WithNamedArgument() {
    let ast = parse_src("cube(size=10);");
    let scope = build_scopes(&ast);
    let call = cast!(ModularCall, ast[0]);
    let named = cast!(NamedArgument, call.arguments[0]);
    assert_eq!(scope_of(&scope, &named), scope);
    assert_eq!(scope_of(&scope, &named.name), scope);
    assert_eq!(scope_of(&scope, &named.expr), scope);
}

#[test]
fn ModularCallChildrenTest__PrimaryCallNamedArgumentVisitsName() {
    let ast = parse_src("x = f(a=1);");
    let scope = build_scopes(&ast);
    let pcall = cast!(PrimaryCall, cast!(Assignment, ast[0]).expr);
    let named = cast!(NamedArgument, pcall.arguments[0]);
    assert_eq!(scope_of(&scope, &named.name), scope);
}

#[test]
fn ModularCallChildrenTest__CallChildrenScope() {
    let ast = parse_src("translate([0,0,0]) { cube(1); sphere(2); }");
    let scope = build_scopes(&ast);
    let call = cast!(ModularCall, ast[0]);
    for child in &call.children {
        scope_of(&scope, &child);
        assert_eq!(scope_of(&scope, &child).parent(), Some(scope.clone()));
    }
}

// -- Scope lookup / shadowing -----------------------------------------

#[test]
fn ScopeLookupTest__AncestorScopeFunctionAndModule() {
    let ast = parse_src("x = 1;\nfunction f() = x;\nmodule m() { cube(x); }");
    let scope = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    assert!(scope_of(&scope, &func.expr).lookup_variable("x").is_some());
    let module = cast!(ModuleDeclaration, ast[2]);
    assert!(scope_of(&scope, &module.children[0]).lookup_variable("x").is_some());
}

#[test]
fn ScopeLookupTest__LookupInParent() {
    let ast = parse_src("x = 1;");
    let mut table = ScopeTable::new();
    let parent = table.new_root();
    let child = table.child_scope(parent);
    table.define_variable(parent, "x", &ast[0]);
    assert_node!(table.lookup_variable(child, "x"), ast[0]);
}

#[test]
fn ScopeLookupTest__Shadowing() {
    let ast = parse_src("x = 1;\nfunction f(x) = x;");
    let scope = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    let body_scope = scope_of(&scope, &func.expr);
    let found = body_scope.lookup_variable("x").unwrap();
    assert!(is!(ParameterDeclaration, found));
    assert!(!Arc::ptr_eq(found, &ast[0]));
}

// -- Three namespaces -------------------------------------------------

#[test]
fn ThreeNamespacesTest__SameNameInAllThree() {
    let ast = parse_src("thing = 42;\nfunction thing() = 1;\nmodule thing() { cube(1); }");
    let scope = build_scopes(&ast);
    let var = scope.lookup_variable("thing").unwrap();
    let func = scope.lookup_function("thing").unwrap();
    let module = scope.lookup_module("thing").unwrap();
    assert!(is!(Assignment, var));
    assert!(is!(FunctionDeclaration, func));
    assert!(is!(ModuleDeclaration, module));
    assert!(!Arc::ptr_eq(var, &func));
    assert!(!Arc::ptr_eq(var, &module));
    assert!(!Arc::ptr_eq(func, &module));
}

// -- List comprehension scope -------------------------------------------

#[test]
fn ListComprehensionScopeTest__ForScope() {
    let ast = parse_src("x = [for (i=[0:3]) i];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    assert!(scope_of(&scope, &for_elem.body).lookup_variable("i").is_some());
    assert!(scope.lookup_variable("i").is_none());
}

#[test]
fn ListComprehensionScopeTest__CForScope() {
    let ast = parse_src("x = [for (i=0; i<5; i=i+1) i];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let cfor_elem = cast!(ListCompCFor, lc.elements[0]);
    assert!(scope_of(&scope, &cfor_elem.body).lookup_variable("i").is_some());
    // Not checked by the Python original, but symmetric with the plain-for
    // case and worth locking down: c-style-for's loop var must not leak.
    assert!(scope.lookup_variable("i").is_none());
}

#[test]
fn ListComprehensionScopeTest__LetScope() {
    let ast = parse_src("x = [let(a=5) for(i=[0:a]) i];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let let_elem = cast!(ListCompLet, lc.elements[0]);
    assert!(scope_of(&scope, &let_elem.body).lookup_variable("a").is_some());
}

#[test]
fn ListComprehensionScopeTest__IfScope() {
    let ast = parse_src("x = [for (i=[0:5]) if (i > 2) i];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    let if_elem = cast!(ListCompIf, for_elem.body);
    scope_of(&scope, &if_elem);
    scope_of(&scope, &if_elem.true_expr);
}

#[test]
fn ListComprehensionScopeTest__IfElseScope() {
    let ast = parse_src("x = [for (i=[0:5]) if (i > 2) i else -i];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let for_elem = cast!(ListCompFor, lc.elements[0]);
    let if_else_elem = cast!(ListCompIfElse, for_elem.body);
    scope_of(&scope, &if_else_elem.true_expr);
    scope_of(&scope, &if_else_elem.false_expr);
    // Unlike ModularIfElse, ListCompIfElse's branches are plain
    // expressions (not statement blocks that could contain hoistable
    // declarations), so build_scope legitimately does NOT create a new
    // scope per branch here -- both share parent_scope directly. Matches
    // the reference exactly; do not "strengthen" this into a distinctness
    // check (an earlier version of this test incorrectly did).
    assert_eq!(scope_of(&scope, &if_else_elem.true_expr), scope_of(&scope, &if_else_elem.false_expr));
}

#[test]
fn ListComprehensionScopeTest__EachScope() {
    let ast = parse_src("x = [each [1, 2, 3]];");
    let scope = build_scopes(&ast);
    let lc = cast!(ListComprehension, cast!(Assignment, ast[0]).expr);
    let each_elem = cast!(ListCompEach, lc.elements[0]);
    scope_of(&scope, &each_elem);
}

// -- Expression-operator build_scope sweep -------------------------------
// Mechanical check: every expression node type gets .scope() populated by
// build_scope(), and simple operators don't introduce a new scope level
// (their scope() is identity-equal to the enclosing scope).

#[test]
fn ExpressionOpBuildScope__EchoOp() {
    let ast = parse_src("x = echo(\"val\") 1;");
    let scope = build_scopes(&ast);
    let echo = cast!(EchoOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &echo), scope);
    assert_eq!(scope_of(&scope, &echo.body), scope);
}
#[test]
fn ExpressionOpBuildScope__AssertOp() {
    let ast = parse_src("x = assert(true) 1;");
    let scope = build_scopes(&ast);
    let a = cast!(AssertOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &a), scope);
    assert_eq!(scope_of(&scope, &a.body), scope);
}
#[test]
fn ExpressionOpBuildScope__DivisionOp() {
    let ast = parse_src("x = 10 / 2;");
    let scope = build_scopes(&ast);
    let d = cast!(DivisionOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &d), scope);
    assert_eq!(scope_of(&scope, &d.left), scope);
    assert_eq!(scope_of(&scope, &d.right), scope);
}
#[test]
fn ExpressionOpBuildScope__ModuloOp() {
    let ast = parse_src("x = 10 % 3;");
    let scope = build_scopes(&ast);
    let m = cast!(ModuloOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &m.left), scope);
    assert_eq!(scope_of(&scope, &m.right), scope);
}
#[test]
fn ExpressionOpBuildScope__ExponentOp() {
    let ast = parse_src("x = 2 ^ 3;");
    let scope = build_scopes(&ast);
    let e = cast!(ExponentOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &e.left), scope);
    assert_eq!(scope_of(&scope, &e.right), scope);
}
#[test]
fn ExpressionOpBuildScope__BitwiseAndOp() {
    let ast = parse_src("x = 5 & 3;");
    let scope = build_scopes(&ast);
    let op = cast!(BitwiseAndOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__BitwiseOrOp() {
    let ast = parse_src("x = 5 | 3;");
    let scope = build_scopes(&ast);
    let op = cast!(BitwiseOrOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__BitwiseNotOp() {
    let ast = parse_src("x = ~5;");
    let scope = build_scopes(&ast);
    let op = cast!(BitwiseNotOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.expr), scope);
}
#[test]
fn ExpressionOpBuildScope__BitwiseShiftLeftOp() {
    let ast = parse_src("x = 1 << 4;");
    let scope = build_scopes(&ast);
    let op = cast!(BitwiseShiftLeftOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__BitwiseShiftRightOp() {
    let ast = parse_src("x = 16 >> 2;");
    let scope = build_scopes(&ast);
    let op = cast!(BitwiseShiftRightOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__LogicalAndOp() {
    let ast = parse_src("x = true && false;");
    let scope = build_scopes(&ast);
    let op = cast!(LogicalAndOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__LogicalOrOp() {
    let ast = parse_src("x = true || false;");
    let scope = build_scopes(&ast);
    let op = cast!(LogicalOrOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__LogicalNotOp() {
    let ast = parse_src("x = !true;");
    let scope = build_scopes(&ast);
    let op = cast!(LogicalNotOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.expr), scope);
}
#[test]
fn ExpressionOpBuildScope__InequalityOp() {
    let ast = parse_src("x = 1 != 2;");
    let scope = build_scopes(&ast);
    let op = cast!(InequalityOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__GreaterThanOrEqualOp() {
    let ast = parse_src("x = 1 >= 2;");
    let scope = build_scopes(&ast);
    let op = cast!(GreaterThanOrEqualOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__LessThanOrEqualOp() {
    let ast = parse_src("x = 1 <= 2;");
    let scope = build_scopes(&ast);
    let op = cast!(LessThanOrEqualOp, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &op.left), scope);
    assert_eq!(scope_of(&scope, &op.right), scope);
}
#[test]
fn ExpressionOpBuildScope__PrimaryIndex() {
    let ast = parse_src("x = v[0];");
    let scope = build_scopes(&ast);
    let idx = cast!(PrimaryIndex, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &idx), scope);
    assert_eq!(scope_of(&scope, &idx.left), scope);
    assert_eq!(scope_of(&scope, &idx.index), scope);
}
#[test]
fn ExpressionOpBuildScope__PrimaryMember() {
    let ast = parse_src("x = v.x;");
    let scope = build_scopes(&ast);
    let mem = cast!(PrimaryMember, cast!(Assignment, ast[0]).expr);
    assert_eq!(scope_of(&scope, &mem), scope);
    assert_eq!(scope_of(&scope, &mem.left), scope);
    assert_eq!(scope_of(&scope, &mem.member), scope);
}

// -- intersection_for build_scope ----------------------------------------

#[test]
fn IntersectionForBuildScope__Scope() {
    let ast = parse_src("intersection_for (i=[0:3]) cube(i);");
    let scope = build_scopes(&ast);
    let ifor = cast!(ModularIntersectionFor, ast[0]);
    assert!(!(ifor.body.is_empty()));
    assert!(scope_of(&scope, &ifor.body[0]).lookup_variable("i").is_some());
    assert!(scope.lookup_variable("i").is_none());
}

#[test]
fn IntersectionForBuildScope__BlockBody() {
    let ast = parse_src("intersection_for (i=[0:3]) { cube(i); sphere(i); }");
    let scope = build_scopes(&ast);
    let ifor = cast!(ModularIntersectionFor, ast[0]);
    for child in &ifor.body {
        assert!(scope_of(&scope, &child).lookup_variable("i").is_some());
    }
}

// -- Hoisted module declaration -------------------------------------

#[test]
fn HoistedModuleDeclarationTest__NestedModuleIsHoisted() {
    let ast = parse_src("module outer() {\n  inner();\n  module inner() { cube(1); }\n}");
    let scope = build_scopes(&ast);
    let outer = cast!(ModuleDeclaration, ast[0]);
    let call_node = cast!(ModularCall, outer.children[0]);
    assert!(scope_of(&scope, &call_node).lookup_module("inner").is_some());
}

#[test]
fn HoistedModuleDeclarationTest__NestedModuleNotVisibleInOuterScope() {
    let ast = parse_src("module outer() {\n  module inner() { cube(1); }\n}");
    let scope = build_scopes(&ast);
    assert!(scope.lookup_module("inner").is_none());
    assert!(scope.lookup_module("outer").is_some());
}
