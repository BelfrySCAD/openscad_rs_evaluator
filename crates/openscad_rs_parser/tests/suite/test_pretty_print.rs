use crate::common::*;

// Idempotency is a strong, cheap proxy for round-trip correctness: if
// print(parse(src)) reparses to a tree that prints identically again, the
// formatter and parser agree with each other (matches the reference
// library's own round-trip test strategy in test_pretty_print.py).
fn expect_stable_print(src: &str) {
    let ast1 = parse_ast(&src, "<string>", None).unwrap();
    let printed1 = to_openscad(&ast1, 4);
    let ast2 = parse_ast(&printed1, "<string>", None).unwrap();
    let printed2 = to_openscad(&ast2, 4);
    assert_eq!(printed1, printed2);
    // Re-parsing must also preserve the top-level node count/shape.
    assert_eq!(ast1.len(), ast2.len());
}

// Same idea, but with comment attachment enabled -- exercises the
// terminator-placement fixes around trailing `//` line comments (a `//`
// runs to end-of-line, so a naively-appended `;`/`,`/`)` right after one
// would be silently swallowed into the comment and break re-parsing).
fn expect_stable_print_with_comments(src: &str) {
    let ast1 = get_ast_from_string(src, /*includeComments=*/true, "<string>").unwrap();
    let printed1 = to_openscad(&ast1, 4);
    let ast2 = get_ast_from_string(&printed1, /*includeComments=*/true, "<string>").unwrap();
    let printed2 = to_openscad(&ast2, 4);
    assert_eq!(printed1, printed2);
    assert_eq!(ast1.len(), ast2.len());
}

#[test]
fn PrettyPrint__SimpleAssignment() {
    let ast = parse_ast("x = 42;", "<string>", None).unwrap();
    assert_eq!(to_openscad(&ast, 4), "x = 42;");
}

#[test]
fn PrettyPrint__ModuleDeclaration() {
    expect_stable_print("module box(w, h) { cube([w, h, 1]); }");
}

#[test]
fn PrettyPrint__FunctionDeclaration() {
    expect_stable_print("function add(a, b) = a + b;");
}

#[test]
fn PrettyPrint__IfElse() {
    expect_stable_print("if (true) { cube(1); } else { sphere(1); }");
}

#[test]
fn PrettyPrint__ForLoop() {
    expect_stable_print("for (i = [0:5]) cube(i);");
}

#[test]
fn PrettyPrint__ListComprehension() {
    expect_stable_print("x = [for (i = [0:5]) i * 2];");
}

#[test]
fn PrettyPrint__LetExpression() {
    expect_stable_print("x = let(a = 1, b = a + 1) a + b;");
}

#[test]
fn PrettyPrint__Modifiers() {
    expect_stable_print("#!cube(1);");
}

#[test]
fn PrettyPrint__TernaryChain() {
    expect_stable_print("x = a ? 1 : b ? 2 : 3;");
}

#[test]
fn PrettyPrint__ComplexModel() {
    expect_stable_print(
        "module shelf(width=60, depth=30, thickness=3) {\n    cube([width, depth, thickness]);\n    translate([0, 0, thickness]) cube([thickness, depth, 40]);\n}\nfunction vol(w, d, t) = w * d * t;\nshelf(width=80);\n");
}

#[test]
fn PrettyPrint__LongCallWrapsMultiline() {
    // Force the >80-char multiline path.
    expect_stable_print(
        "translate([100, 200, 300]) rotate([10, 20, 30]) some_really_long_module_name(alpha=1, beta=2, gamma=3, delta=4, epsilon=5);");
}

#[test]
fn PrettyPrint__TrailingLineCommentOnAssignmentDoesNotSwallowSemicolon() {
    expect_stable_print_with_comments("x = 1; // meaning of x\n");
}

#[test]
fn PrettyPrint__TrailingLineCommentOnLastCallArgumentDoesNotSwallowCloseParen() {
    expect_stable_print_with_comments("cube(5 // last arg comment\n);\n");
}

#[test]
fn PrettyPrint__TrailingLineCommentMidVectorDoesNotSwallowComma() {
    expect_stable_print_with_comments("x = [1, 2 // note\n, 3];\n");
}

#[test]
fn PrettyPrint__TrailingLineCommentOnFunctionBodyDoesNotSwallowSemicolon() {
    expect_stable_print_with_comments("function f() = 1; // comment\n");
}

// --- Coverage gap-fill: every binary/unary operator kind ------------------

#[test]
fn PrettyPrint__AllBinaryOperators() {
    let ops = ["+", "-", "*", "/", "%", "^", "&", "|", "<<", ">>",
                                           "&&", "||", "==", "!=", ">", ">=", "<", "<="];
    for op in ops {
        expect_stable_print(&format!("x = a {op} b;"));
    }
}

#[test]
fn PrettyPrint__AllUnaryOperators() {
    expect_stable_print("x = -a;");
    expect_stable_print("x = !a;");
    expect_stable_print("x = ~a;");
}

#[test]
fn PrettyPrint__BinaryOpWithMultilineLeftOperand() {
    let out = to_openscad(&parse_ast("x = [very_long_element_name_a, very_long_element_name_b, very_long_element_name_c, very_long_element_name_d] + y;", "<string>", None).unwrap(), 4);
    assert!(out.starts_with("x = [\n"));
    assert!(out.contains("] + y;"));
}

// --- Coverage gap-fill: expression forms besides plain literals/calls -----

#[test]
fn PrettyPrint__BareLetEchoAssertFunctionLiteralExpressions() {
    expect_stable_print("x = let(a = 1) a;");
    expect_stable_print("x = echo(\"hi\") 1;");
    expect_stable_print("x = assert(true) 1;");
    expect_stable_print("x = function(a) a;");
}

#[test]
fn PrettyPrint__PrimaryCallIndexMemberExpressions() {
    expect_stable_print("x = foo(1);");
    expect_stable_print("x = v[0];");
    expect_stable_print("x = v.x;");
}

#[test]
fn PrettyPrint__RangeLiteralWithStep() {
    expect_stable_print("x = [1:2:5];");
}

// --- Coverage gap-fill: list-comprehension clause formatting --------------

#[test]
fn PrettyPrint__ListCompCForShortHeaderStaysOneLine() {
    let out = to_openscad(&parse_ast("x = [for (i = 0; i < 3; i = i + 1) i];", "<string>", None).unwrap(), 4);
    assert!(out.contains("for (i = 0; i < 3; i = i + 1)\n"));
    assert!(!out.contains("for (\n"));
}

#[test]
fn PrettyPrint__ListCompCForLongHeaderWraps() {
    expect_stable_print(
        "x = [for (i = 0; i < very_long_condition_limit_value_maximum_xx; i = i + step_increment_value) i];");
}

#[test]
fn PrettyPrint__ListCompLetFormatting() {
    // `let(...)` immediately followed by another comprehension clause
    // parses as ListCompLet, not a bare LetOp list element (below).
    expect_stable_print("x = [let(a = 1) for (i = [1:3]) i + a];");
    expect_stable_print("x = [let(a = 1, b = 2) for (i = [1:3]) i + a + b];");
}

#[test]
fn PrettyPrint__LetAsListElementFormatting() {
    expect_stable_print("x = [let(a = 1) a];");
    expect_stable_print("x = [let(a = 1, b = 2) a + b];");
    expect_stable_print("x = [let(a = 1) very_long_variable_name_alpha_beta_gamma_delta_epsilon_zeta_theta + a];");
}

#[test]
fn PrettyPrint__NestedListComprehensionElement() {
    expect_stable_print("x = [each [for (i = [1:3]) i]];");
}

#[test]
fn PrettyPrint__ListCompIfIfElseEach() {
    expect_stable_print("x = [for (i = [0:9]) if (i % 2 == 0) i];");
    expect_stable_print("x = [for (i = [0:9]) if (i % 2 == 0) i else -i];");
    expect_stable_print("x = [each [1, 2, 3]];");
}

// --- Coverage gap-fill: statement-form multiline wrapping ------------------

#[test]
fn PrettyPrint__ModularForIntersectionForMultilineWrap() {
    expect_stable_print("for (very_long_variable_name_alpha = [0:100], very_long_variable_name_beta = [0:50]) cube(1);");
    expect_stable_print(
        "intersection_for (very_long_variable_name_alpha = [0:100], very_long_variable_name_beta = [0:50]) cube(1);");
}

#[test]
fn PrettyPrint__ModularLetMultiAssignmentWraps() {
    let out = to_openscad(&parse_ast("let (x = 1, y = 2) cube(1);", "<string>", None).unwrap(), 4);
    assert_eq!(out, "let (\n    x = 1,\n    y = 2\n)\n    cube(1);");
}

#[test]
fn PrettyPrint__ModularEchoAssertLongArgsWrap() {
    expect_stable_print(
        "echo(long_arg_a, long_arg_b, long_arg_c, long_arg_d, long_arg_e, long_arg_f, long_arg_g, long_arg_h) cube(1);");
    expect_stable_print(
        "assert(long_arg_a, long_arg_b, long_arg_c, long_arg_d, long_arg_e, long_arg_f, long_arg_g, long_arg_h) cube(1);");
}

#[test]
fn PrettyPrint__ModularIfWithoutElse() {
    expect_stable_print("if (true) cube(1);");
}

#[test]
fn PrettyPrint__ModularIfElseStatement() {
    expect_stable_print("if (true) cube(1); else cube(2);");
}

#[test]
fn PrettyPrint__AllModifierPrefixes() {
    expect_stable_print("!cube(1);");
    expect_stable_print("#cube(1);");
    expect_stable_print("%cube(1);");
    expect_stable_print("*cube(1);");
}

#[test]
fn PrettyPrint__FunctionDeclarationLongParametersWrap() {
    expect_stable_print(
        "function f(very_long_param_alpha, very_long_param_beta, very_long_param_gamma, very_long_param_delta) = 1;");
}

#[test]
fn PrettyPrint__ModuleDeclarationLongParametersWrap() {
    expect_stable_print(
        "module m(very_long_param_alpha, very_long_param_beta, very_long_param_gamma, very_long_param_delta) { cube(1); }");
}

#[test]
fn PrettyPrint__LongAssignmentRhsWrapsToNewLine() {
    let out =
        to_openscad(&parse_ast("some_very_long_variable_name_xxxxxxxxxx = another_long_expression_value_yyyyyyy + 1;", "<string>", None).unwrap(), 4);
    let (first, _) = out.split_once('\n').unwrap();
    assert!(first.ends_with('='));
}

#[test]
fn PrettyPrint__StandaloneTopLevelCommentsAndBlankLines() {
    expect_stable_print_with_comments("// standalone\ncube(1);\n\nsphere(1);\n");
}

// --- Coverage gap-fill: inline comments across every classifyNode branch --

#[test]
fn PrettyPrint__InlineCommentsAcrossManyConstructs() {
    expect_stable_print_with_comments("x = /* c */ 1 + 2;\n");
    expect_stable_print_with_comments("x = -/* c */ 1;\n");
    expect_stable_print_with_comments("x = !/* c */ true;\n");
    expect_stable_print_with_comments("x = ~/* c */ 1;\n");
    expect_stable_print_with_comments("x = [/* s */ 1 : /* e */ 5];\n");
    expect_stable_print_with_comments("function f(x = /* d */ 1) = x;\n");
    expect_stable_print_with_comments("x = let(a = /* c */ 1) a;\n");
    expect_stable_print_with_comments("x = echo(/* c */ \"hi\") 1;\n");
    expect_stable_print_with_comments("x = assert(/* c */ true) 1;\n");
    expect_stable_print_with_comments("x = function(a = /* d */ 1) a;\n");
    expect_stable_print_with_comments("x = foo(/* c */ 1);\n");
    expect_stable_print_with_comments("x = v[/* c */ 0];\n");
    expect_stable_print_with_comments("x = /* c */ v.x;\n");
    expect_stable_print_with_comments("x = [let(a = /* c */ 1) a];\n");
    expect_stable_print_with_comments("x = [each /* c */ [1, 2]];\n");
    expect_stable_print_with_comments("x = [for (i = /* c */ [1:3]) i];\n");
    expect_stable_print_with_comments("x = [for (i = 0; i < /* c */ 3; i = i + 1) i];\n");
    expect_stable_print_with_comments("x = [if (/* c */ true) 1];\n");
    expect_stable_print_with_comments("x = [if (true) 1 else /* c */ 2];\n");
    expect_stable_print_with_comments("for (i = /* c */ [1:3]) cube(1);\n");
    expect_stable_print_with_comments("intersection_for (i = /* c */ [1:3]) cube(1);\n");
    expect_stable_print_with_comments("let (a = /* c */ 1) cube(a);\n");
    expect_stable_print_with_comments("echo(/* c */ 1) cube(1);\n");
    expect_stable_print_with_comments("assert(/* c */ true) cube(1);\n");
    expect_stable_print_with_comments("if (/* c */ true) cube(1);\n");
    expect_stable_print_with_comments("!cube(/* c */ 1);\n");
    expect_stable_print_with_comments("#cube(/* c */ 1);\n");
    expect_stable_print_with_comments("%cube(/* c */ 1);\n");
    expect_stable_print_with_comments("*cube(/* c */ 1);\n");
}

#[test]
fn PrettyPrint__MultipleLeadingLineCommentsOnExpression() {
    // Two leading `//` comments, each on its own argument (both classified
    // inline since something precedes each on its own line) -- exercises
    // the multi-comment leading-line-comment path in fmtCommentedExpr, not
    // just a single one.
    //
    // This used to NOT be idempotent: fmtMultilineArgsGeneric printed each
    // leading line-comment on its own fresh line ("foo(\n    a,\n    //
    // one\n    b,\n..."), which re-parses wrong -- a `//` comment with
    // nothing before it on its own line is classified *standalone*, not
    // inline, so re-parsing split it off into its own top-level node
    // instead of keeping it attached to `b`. Fixed by moving a leading
    // "//..."  line onto the end of the *previous* argument's own line
    // instead (mirrors how fmtListComprehension already handles the same
    // situation for list elements) -- see fmtMultilineArgsGeneric's own
    // comment for the full story.
    expect_stable_print_with_comments("foo(a // one\n, b // two\n, c);\n");
    let out = to_openscad(&get_ast_from_string("foo(a // one\n, b // two\n, c);\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("a,  // one"));
    assert!(out.contains("b,  // two"));
}

#[test]
fn PrettyPrint__TernaryNestedInTrueBranch() {
    expect_stable_print("x = a ? (b ? c : d) : e;");
}

#[test]
fn PrettyPrint__TernaryCommentBeforeNestedFalseBranch() {
    expect_stable_print_with_comments("x = c1 ? a : /* mid */ c2 ? b : d;\n");
}

#[test]
fn PrettyPrint__LetBlockWithListCompBodyCoalescesParenBracket() {
    let out = to_openscad(&parse_ast("x = let(a = 1, b = 2) [for (i = [0:5]) i + a];", "<string>", None).unwrap(), 4);
    assert!(out.contains(") [\n"));
}

// --- Coverage gap-fill, round 2: remaining pretty_print.cpp branches ------

#[test]
fn PrettyPrint__BareEchoAssertExpressionsWithNoTrailingBody() {
    // echo()/assert() used as a *value* with no trailing expression --
    // the body defaults to UndefinedLiteral, taking the short-circuit
    // "no body" branch instead of appending a body expression.
    expect_stable_print("x = echo(1);");
    expect_stable_print("x = assert(true);");
}

#[test]
fn PrettyPrint__PrimaryCallExpressionWrapsWhenTrailingLineCommentForcesIt() {
    // A short call-as-expression whose last argument carries a trailing
    // `//` comment must still take the multiline path (the inline form
    // would silently swallow the closing `)` into the comment).
    let out = to_openscad(&get_ast_from_string("x = foo(5 // last arg comment\n);\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("foo(\n"));
    assert!(out.contains("// last arg comment"));
}

#[test]
fn PrettyPrint__LongPrimaryCallExpressionWraps() {
    expect_stable_print(
        "x = some_really_long_function_name(alpha=1, beta=2, gamma=3, delta=4, epsilon=5, zeta=6);");
}

// ParameterDeclaration::leadingComments/trailingComments and
// FunctionDeclaration/ModuleDeclaration's preNameComments/postNameComments/
// postParamsComments (rendered by fmtParameter/joinComments) are real AST
// fields -- declared, JSON-serialized, and read by the pretty-printer --
// but nothing in this port's comment-attachment pipeline (comments.cpp/
// inline_comment_attach.cpp) ever actually populates them: neither is
// listed in classifyNode's switch, so a comment textually positioned near
// a parameter or the function/module name instead falls through and
// attaches to the function/module's own body expression, same as any
// other "couldn't match a nearby field" comment. Confirmed via direct AST
// inspection (`openscad-cpp-parser -j -C` on both scripts below). Not a
// bug introduced here and out of scope to fix (matching real per-parameter/
// per-name comment placement -- mirroring whatever the reference actually
// does -- is a real feature gap, not a coverage gap); documented via the
// actual observed behavior rather than asserting the field population
// that doesn't happen. joinComments'/fmtParameter's own leading/trailing-
// comment loops stay permanently unreachable as a result.
#[test]
fn PrettyPrint__ParameterAdjacentCommentAttachesToParameter() {
    // Used to fall through to the function BODY's own leading comment
    // (ParameterDeclaration.leadingComments was declared, serialized, and
    // rendered, but never populated by the comment-attachment pipeline --
    // addParameterExprList only treats a parameter as a wrappable
    // Expression slot when it HAS a default value, so a bare `x` was never
    // even a candidate). Fixed by claimDeclSignatureComments
    // (inline_comment_attach.cpp), which claims signature-gap comments
    // before the generic exprField-based mechanism ever sees them.
    expect_stable_print_with_comments("function f(/* lead */ x) = x;\n");
    let out = to_openscad(&get_ast_from_string("function f(/* lead */ x) = x;\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("(/* lead */ x)"));
}

#[test]
fn PrettyPrint__DeclarationNameAdjacentCommentAttachesNearName() {
    // Used to fall through to the function body for the same reason as
    // above -- preNameComments/postNameComments/postParamsComments were
    // also declared-but-never-populated. This exercises postNameComments
    // specifically (a comment between the name and '(' -- claimed via a
    // raw-text scan for the '(' token, since the grammar doesn't capture
    // its own position).
    expect_stable_print_with_comments("function f /* post-name */ (x) = x;\n");
    let out = to_openscad(&get_ast_from_string("function f /* post-name */ (x) = x;\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("function f /* post-name */("));
}

#[test]
fn PrettyPrint__PreNameCommentAttachesBeforeName() {
    expect_stable_print_with_comments("function /* pre */ f(x) = x;\n");
    let out = to_openscad(&get_ast_from_string("function /* pre */ f(x) = x;\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("function /* pre */ f"));
}

#[test]
fn PrettyPrint__PostParamsCommentAttachesAfterCloseParen() {
    expect_stable_print_with_comments("module m(x) /* post-params */ { cube(x); }\n");
    let out = to_openscad(&get_ast_from_string("module m(x) /* post-params */ { cube(x); }\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains(") /* post-params */"));
}

#[test]
fn PrettyPrint__TrailingCommentOnLastParameterAttachesToParameter() {
    expect_stable_print_with_comments("module m(x /* trail */) { cube(x); }\n");
    let out = to_openscad(&get_ast_from_string("module m(x /* trail */) { cube(x); }\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("x /* trail */)"));
}

#[test]
fn PrettyPrint__CommentInEmptyParameterListAttachesToPostParams() {
    // No parameter exists to own this comment, so it's folded into
    // postParamsComments (rendered after the closing paren) rather than
    // some dedicated "inside empty parens" slot -- see
    // claimDeclSignatureComments' own ponytail comment.
    expect_stable_print_with_comments("module m(/* empty */) { cube(1); }\n");
    let out = to_openscad(&get_ast_from_string("module m(/* empty */) { cube(1); }\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("m() /* empty */ {"));
}

#[test]
fn PrettyPrint__CommentBetweenTwoParametersAttachesToSecond() {
    expect_stable_print_with_comments("module m(x, /* mid */ y) { cube(x + y); }\n");
    let out = to_openscad(&get_ast_from_string("module m(x, /* mid */ y) { cube(x + y); }\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains(", /* mid */ y"));
}

#[test]
fn PrettyPrint__ListCompForLongAssignmentsWrap() {
    expect_stable_print(
        "x = [for (very_long_variable_name_alpha = [0:100], very_long_variable_name_beta = [0:50]) very_long_variable_name_alpha];");
}

#[test]
fn PrettyPrint__ModularForBlockWithMultipleChildren() {
    expect_stable_print("for (i = [0:3]) { cube(1); sphere(1); }");
}

#[test]
fn PrettyPrint__EmptyModuleBody() {
    expect_stable_print("module m() {}");
}

#[test]
fn PrettyPrint__AssignmentAsControlFlowChild() {
    expect_stable_print("for (i = [0:3]) { x = i; cube(x); }");
}

#[test]
fn PrettyPrint__StandaloneBlockCommentAtTopLevel() {
    expect_stable_print_with_comments("/* standalone */\ncube(1);\n");
}

#[test]
fn PrettyPrint__BlankLinePreservedBetweenCommentBlocks() {
    // BlankLine nodes are only ever produced *between consecutive
    // single-line comment blocks* -- not between arbitrary statements.
    expect_stable_print_with_comments("// one\n\n// two\ncube(1);\n");
}

#[test]
fn PrettyPrint__LeadingCommentSpanThenCommentLineOnListElement() {
    // A list element with both a leading CommentSpan *and* a leading
    // CommentLine (CommentSpan first) -- exercises splitLcs's "rest
    // non-empty" branch, distinct from the CommentLine-only case already
    // covered by InlineCommentsAcrossManyConstructs.
    expect_stable_print_with_comments(
        "x = [very_long_element_name_a, /* two */ // one\nvery_long_element_name_b, very_long_element_name_c, very_long_element_name_d];\n");
}

#[test]
fn PrettyPrint__ForLoopAssignmentEndingWithLineCommentForcesWrap() {
    // A short `for (...)` header whose single assignment's formatted value
    // itself ends with a `//` comment must still wrap (anyEndsWithLineComment),
    // not just when the header is over the length limit.
    let out = to_openscad(&get_ast_from_string("for (i = 1 // comment\n) cube(1);\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("for (\n"));
    assert!(out.contains("// comment"));
}

#[test]
fn PrettyPrint__LeadingLineCommentFollowedByAnotherLeadingComment() {
    // A leading CommentLine that is *not* the last leading comment (a
    // CommentSpan follows it, still before the value) -- exercises the
    // "inline_part after the last CommentLine" loop in fmtCommentedExpr,
    // distinct from the single-leading-comment case elsewhere.
    let out =
        to_openscad(&get_ast_from_string("x = // one\n/* two */ 1 /* three */;\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("// one"));
    assert!(out.contains("/* two */"));
    assert!(out.contains("/* three */"));
}

#[test]
fn PrettyPrint__LeadingCommentLineAndTrailingCommentOnLastListElement() {
    // Only the *last* element in a list/args can receive a trailing
    // comment (anything between two non-last elements attaches leading to
    // the next one instead -- see LeadingCommentSpanThenCommentLineOnListElement's
    // own comment for the general shape). Combining a leading CommentLine
    // with a trailing comment needs the comment-bearing element to be last.
    expect_stable_print_with_comments(
        "x = [very_long_element_name_a, very_long_element_name_b, very_long_element_name_c, // one\nvery_long_element_name_d /* two */];\n");
}

#[test]
fn PrettyPrint__LeadingCommentOnFirstListElement() {
    // A leading CommentLine on the *first* element (nothing yet accumulated
    // in `lines` to append it onto) takes a different branch than a later
    // element's leading comment.
    let out = to_openscad(&get_ast_from_string("x = [ // header\nvery_long_element_name_a, very_long_element_name_b, very_long_element_name_c, very_long_element_name_d];\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("// header"));
    assert!(out.starts_with("x = [\n"));
}

#[test]
fn PrettyPrint__AssignmentRhsWithLeadingCommentAndTrailingLineComment() {
    // fmtValueBeforeTerminator's own leadingPart loop -- needs a CommentedExpr
    // with *both* a leading comment (any kind) and a trailing CommentLine
    // (the condition that routes through this function's special terminator-
    // placement path at all).
    let out = to_openscad(&get_ast_from_string("x = /* lead */ 1 // trail\n;\n", /*includeComments=*/true, "<string>").unwrap(), 4);
    assert!(out.contains("/* lead */"));
    assert!(out.contains("// trail"));
}

// Note: fmtNode's/fmtInst's/fmtArgument's own final node.toString()
// fallbacks (and isModuleInstantiationKind's `default: return false;`) are
// genuinely unreachable through real parsing -- every concrete node kind
// that can appear where each is called is already handled explicitly
// upstream -- but unlike the equivalent Python-side fallbacks, these can't
// be exercised by a direct call either: fmtNode/fmtInst/fmtArgument/etc.
// all live in this file's own anonymous namespace (internal linkage), so
// no other translation unit -- including this test file -- can name them.
// Left as a known, permanent coverage ceiling rather than weakening the
// encapsulation just to reach 100%.

// The two-argument range keeps its shape through a print/reparse cycle.
// It would be easy to always print the synthesized step, and the result
// would still be a correct program -- but `[5:0]` and `[5:1:0]` mean
// different things to the evaluator's backwards-range warning, so
// reformatting a file must not quietly convert one into the other.
#[test]
fn PrettyPrint__ImplicitRangeStepSurvivesRoundTrip() {
    let ast = parse_ast("a = [5:0];\nb = [5:1:0];\n", "<string>", None).unwrap();
    let printed = to_openscad(&ast, 4);
    assert!(printed.contains("[5 : 0]"));
    assert!(printed.contains("[5 : 1 : 0]"));
    expect_stable_print("a = [5:0];\nb = [5:1:0];\n");
}
