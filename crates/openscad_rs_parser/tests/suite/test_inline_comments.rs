use crate::common::*;

#[test]
fn InlineComments__TrailingLineCommentWrapsAssignmentExpr() {
    let ast = get_ast_from_string("x = 1; // meaning\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    let wrapped = cast!(CommentedExpr, a.expr);
    assert_eq!(wrapped.trailing_comments.len(), 1);
    assert_eq!(wrapped.trailing_comments[0].kind(), NodeKind::CommentLine);
    let inner = cast!(NumberLiteral, wrapped.expr);
    assert_eq!(inner.val, 1.0);
}

#[test]
fn InlineComments__LeadingBlockCommentWrapsArgument() {
    let ast = get_ast_from_string("cube(/* size */ 5);\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let call = cast!(ModularCall, ast[0]);
    assert_eq!(call.arguments.len(), 1);
    let pos_arg = cast!(PositionalArgument, call.arguments[0]);
    let wrapped = cast!(CommentedExpr, pos_arg.expr);
    assert_eq!(wrapped.leading_comments.len(), 1);
    assert_eq!(wrapped.leading_comments[0].kind(), NodeKind::CommentSpan);
}

#[test]
fn InlineComments__CommentBetweenVectorElementsAttachesToNearestExpr() {
    let ast = get_ast_from_string("x = [1, /* mid */ 2, 3];\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    let vec = cast!(ListComprehension, a.expr);
    assert_eq!(vec.elements.len(), 3);
    // element[0] is a plain NumberLiteral (nothing precedes it to attach to)
    assert_eq!(vec.elements[0].kind(), NodeKind::NumberLiteral);
    // element[1] should be wrapped since the comment precedes it
    let wrapped = cast!(CommentedExpr, vec.elements[1]);
    assert_eq!(wrapped.leading_comments.len(), 1);
}

#[test]
fn InlineComments__NoCommentsWithoutFlagStaysUnwrapped() {
    let ast = get_ast_from_string("x = 1; // meaning\n", /*includeComments=*/false, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.expr.kind(), NodeKind::NumberLiteral);
}

#[test]
fn InlineComments__ModuleNameIsNotWrapped() {
    // Declarative-identity fields (names) are deliberately never wrap
    // targets -- the comment should fall through to a nearby expression
    // (or be dropped) rather than corrupt the module's own `name` field.
    let ast = get_ast_from_string("module foo(/* w */ w) { cube(w); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.name.kind(), NodeKind::Identifier);
}

#[test]
fn InlineComments__RoundTripThroughJsonPreservesCommentedExpr() {
    let ast = get_ast_from_string("x = 1; // meaning\n", /*includeComments=*/true, "<string>").unwrap();
    let j = ast_list_to_json(&ast, true);
    let rebuilt = ast_from_json_array(&j).unwrap();
    assert_eq!(rebuilt.len(), 1);
    let a = cast!(Assignment, rebuilt[0]);
    let wrapped = cast!(CommentedExpr, a.expr);
    assert_eq!(wrapped.trailing_comments.len(), 1);
}

// --- Coverage gap-fill: classifyNode branches not exercised above ---------

#[test]
fn InlineComments__NamedArgumentValueWrapped() {
    // addArgumentExprList's NamedArgument branch specifically -- every
    // comment test above uses a positional argument.
    let ast = get_ast_from_string("x = foo(a=/* c */ 1);\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    let call = cast!(PrimaryCall, a.expr);
    assert_eq!(call.arguments.len(), 1);
    let named_arg = cast!(NamedArgument, call.arguments[0]);
    let wrapped = cast!(CommentedExpr, named_arg.expr);
    assert_eq!(wrapped.leading_comments.len(), 1);
}

#[test]
fn InlineComments__ListCompLetWithComment() {
    // `let(...)` immediately followed by another comprehension clause
    // parses as ListCompLet (classifyNode's own dedicated case), not the
    // bare-LetOp-as-list-element shape every other let-in-a-list test here
    // uses.
    let ast = get_ast_from_string("x = [let(a = /* c */ 1) for (i = [1:3]) i + a];\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    let vec = cast!(ListComprehension, a.expr);
    assert_eq!(vec.elements.len(), 1);
    let let_elem = cast!(ListCompLet, vec.elements[0]);
    assert_eq!(let_elem.assignments.len(), 1);
    let wrapped = cast!(CommentedExpr, let_elem.assignments[0].expr);
    assert_eq!(wrapped.leading_comments.len(), 1);
}

#[test]
fn InlineComments__ModularIfElseConditionWrapped() {
    let ast = get_ast_from_string("if (/* c */ true) cube(1); else cube(2);\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let if_else = cast!(ModularIfElse, ast[0]);
    let wrapped = cast!(CommentedExpr, if_else.condition);
    assert_eq!(wrapped.leading_comments.len(), 1);
}

#[test]
fn InlineComments__CommentFreeSiblingSubtreeDoesNotCrashRecursion() {
    // A module with two children: the first subtree (translate->cube) has
    // no comment in it at all (walkAttach's !hasRelevant fast path, which
    // still needs to recurse into non-expression children to reach the
    // second subtree, where the comment actually is).
    let ast = get_ast_from_string("module m() { translate([1,2,3]) cube(1); sphere(/* c */ 2); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.children.len(), 2);
    let sphere = cast!(ModularCall, decl.children[1]);
    assert_eq!(sphere.arguments.len(), 1);
    let wrapped = cast!(CommentedExpr, cast!(PositionalArgument, sphere.arguments[0]).expr);
    assert_eq!(wrapped.leading_comments.len(), 1);
}

#[test]
fn InlineComments__TrailingCommentAfterUseStatementFallsThroughWithoutCrashing() {
    // attachTrailingToLastExpr's own "no wrappable expression field at all"
    // no-op branch -- UseStatement has no Expression field (classifyNode's
    // no-op case group), so a comment whose nearest preceding node is a
    // UseStatement can't attach anywhere and is simply dropped.
    let ast = get_ast_from_string("use <foo.scad> // trail\ncube(1);\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 2);
    assert!(is!(UseStatement, ast[0]));
    assert!(is!(ModularCall, ast[1]));
}

// --- Declaration signature comments (preNameComments/postNameComments/
// postParamsComments/ParameterDeclaration.leadingComments/trailingComments)
// -- previously declared, serialized, and rendered, but never populated by
// the comment-attachment pipeline. See claimDeclSignatureComments
// (inline_comment_attach.cpp) for the fix.

#[test]
fn InlineComments__ParameterWithNoDefaultGetsLeadingComment() {
    // The case the old generic exprField mechanism could never reach at
    // all: a parameter with no default value is never a wrappable
    // Expression slot (addParameterExprList only adds parameters that HAVE
    // a defaultValue), so this comment used to fall through onto the
    // function body instead.
    let ast = get_ast_from_string("function f(/* lead */ x) = x;\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(decl.parameters.len(), 1);
    assert_eq!(decl.parameters[0].leading_comments.len(), 1);
    assert_eq!(decl.expr.kind(), NodeKind::Identifier);
}

#[test]
fn InlineComments__PreNameCommentPopulatesField() {
    let ast = get_ast_from_string("function /* pre */ f(x) = x;\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(decl.pre_name_comments.len(), 1);
}

#[test]
fn InlineComments__PostNameCommentPopulatesFieldViaParenScan() {
    // Requires locating the real '(' token by scanning raw source (the
    // grammar captures no location for it) -- exercises that scan directly,
    // not just via the rendered/round-tripped output.
    let ast = get_ast_from_string("function f /* post-name */ (x) = x;\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(decl.post_name_comments.len(), 1);
}

#[test]
fn InlineComments__PostParamsCommentPopulatesField() {
    let ast = get_ast_from_string("module m(x) /* post-params */ { cube(x); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.post_params_comments.len(), 1);
}

#[test]
fn InlineComments__TrailingCommentOnLastParameterPopulatesField() {
    let ast = get_ast_from_string("module m(x /* trail */) { cube(x); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.parameters.len(), 1);
    assert_eq!(decl.parameters[0].trailing_comments.len(), 1);
}

#[test]
fn InlineComments__EmptyParameterListCommentFallsIntoPostParams() {
    // ponytail case: no parameter exists to own a comment inside `()`, so
    // it's folded into postParamsComments rather than a dedicated field.
    let ast = get_ast_from_string("module m(/* empty */) { cube(1); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert!(decl.parameters.is_empty());
    assert_eq!(decl.post_params_comments.len(), 1);
}

#[test]
fn InlineComments__CommentBetweenTwoParametersAttachesToSecondsLeading() {
    let ast = get_ast_from_string("module m(x, /* mid */ y) { cube(x + y); }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let decl = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(decl.parameters.len(), 2);
    assert!(decl.parameters[0].trailing_comments.is_empty());
    assert_eq!(decl.parameters[1].leading_comments.len(), 1);
}

#[test]
fn InlineComments__NestedModuleDeclarationInsideModuleBodyStillGetsOwnComments() {
    // Confirms walkAttachDeclComments' recursion reaches a declaration
    // nested inside another declaration's body, not just top-level ones.
    let ast = get_ast_from_string("module outer() { module inner(/* lead */ x) { cube(x); } }\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 1);
    let outer = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(outer.children.len(), 1);
    let inner = cast!(ModuleDeclaration, outer.children[0]);
    assert_eq!(inner.parameters.len(), 1);
    assert_eq!(inner.parameters[0].leading_comments.len(), 1);
}

#[test]
fn InlineComments__TwoStatementsEachWithOwnCommentSkipsAlreadyConsumedSlot() {
    // walkAttach's own per-comment classification loop re-scans the *whole*
    // shared comments vector at every node it visits -- so once the first
    // statement's own comment is consumed (moved out, leaving a null
    // entry), the second statement's walkAttach pass must skip that null
    // slot (rather than dereferencing it) while also skipping the first
    // statement's own comment on ITS first pass for being out of that
    // statement's span. A single-comment-per-statement test doesn't
    // exercise either "skip" branch; two statements with two separate
    // comments does.
    let ast = get_ast_from_string("x = /* a */ 1;\ny = foo(/* b */ 2);\n", /*includeComments=*/true, "<string>").unwrap();
    assert_eq!(ast.len(), 2);
    let x = cast!(Assignment, ast[0]);
    let x_wrapped = cast!(CommentedExpr, x.expr);
    assert_eq!(x_wrapped.leading_comments.len(), 1);

    let y = cast!(Assignment, ast[1]);
    let call = cast!(PrimaryCall, y.expr);
    let pos_arg = cast!(PositionalArgument, call.arguments[0]);
    let y_wrapped = cast!(CommentedExpr, pos_arg.expr);
    assert_eq!(y_wrapped.leading_comments.len(), 1);
}
