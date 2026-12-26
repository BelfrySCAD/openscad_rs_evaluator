use crate::common::*;

// Ported from openscad_lalr_parser/tests/test_lexical.py: comments, number
// literals, string literals, booleans, undef, identifiers.

// -- Comments ---------------------------------------------------------

#[test]
fn LexicalComments__SingleLineComment() {
    parse_src("// This is a comment");
}

#[test]
fn LexicalComments__SingleLineCommentWithCode() {
    let ast = parse_src("x = 5; // comment");
    assert_eq!(ast.len(), 1);
    assert!(is!(Assignment, ast[0]));
}

#[test]
fn LexicalComments__MultiLineComment() {
    parse_src("/* This is a\nmulti-line comment */");
}

#[test]
fn LexicalComments__MultiLineCommentSingleLine() {
    parse_src("/* comment */");
}

#[test]
fn LexicalComments__CommentsInExpressions() {
    let ast = parse_src("x = 1 + /* comment */ 2;");
    assert_eq!(ast.len(), 1);
    assert!(is!(Assignment, ast[0]));
}

#[test]
fn LexicalComments__BlockCommentFollowedByBlockComment() {
    parse_src("/* comment *//* another comment */");
}

#[test]
fn LexicalComments__BlockCommentFollowedByInlineComment() {
    parse_src("/* comment */// another comment");
}

#[test]
fn LexicalComments__InlineCommentWithNestedInline() {
    parse_src("// comment // the same comment");
}

#[test]
fn LexicalComments__InlineCommentWithNestedBlockComment() {
    parse_src("// comment /* the same comment */");
}

#[test]
fn LexicalComments__InlineCommentWithNestedUnclosedBlockComment() {
    parse_src("// comment /* the same comment");
}

#[test]
fn LexicalComments__BlockCommentWithUnclosedNestedBlockComment() {
    // Block comments don't nest: the first `*/` closes the comment, so the
    // whole thing is one valid (if oddly-worded) comment.
    parse_src("/* comment /* the same comment */");
}

#[test]
fn LexicalComments__BlockCommentWithNestedBlockCommentFailsToParse() {
    // Because block comments don't nest, the first `*/` closes the comment
    // after "the same comment", leaving a stray trailing `*/` that's a
    // syntax error.
    assert!(try_parse("/* comment /* the same comment */*/").is_err());
}

#[test]
fn LexicalComments__SingleLineCommentWithIncludeComments() {
    let ast = get_ast_from_string("// This is a comment", /*includeComments=*/true, "<string>").unwrap();
    let count = ast.iter().filter(|n| n.kind() == NodeKind::CommentLine).count();
    assert!(count >= 1);
}

#[test]
fn LexicalComments__MultiLineCommentWithIncludeComments() {
    let ast = get_ast_from_string("/* block comment */", /*includeComments=*/true, "<string>").unwrap();
    let count = ast.iter().filter(|n| n.kind() == NodeKind::CommentSpan).count();
    assert!(count >= 1);
}

#[test]
fn LexicalComments__CommentsAtVariousPositions() {
    parse_src("// leading comment\nx = 1;");
    parse_src("x = 1; // trailing comment");
    parse_src("x = 1; /* between */ y = 2;");
    parse_src("module test() { // inside\n  cube(1); }");
    parse_src("cube(/* size */ 10);");
    parse_src("module test() { cube(1); // end\n}");
}

// -- Number literals ----------------------------------------------------

#[test]
fn LexicalNumberLiterals__Integer() {
    let e = E("42");
    let n = cast!(NumberLiteral, e);
    assert_eq!(n.val, 42.0);
}

#[test]
fn LexicalNumberLiterals__Float() {
    let n = cast!(NumberLiteral, E("3.14"));
    assert_eq!(n.val, 3.14);
}

#[test]
fn LexicalNumberLiterals__ScientificNotation() {
    let n = cast!(NumberLiteral, E("1e10"));
    assert_eq!(n.val, 1e10);
}

#[test]
fn LexicalNumberLiterals__ScientificNotationNegativeExponent() {
    let n = cast!(NumberLiteral, E("1.5e-3"));
    assert_eq!(n.val, 1.5e-3);
}

#[test]
fn LexicalNumberLiterals__ScientificPositiveExponent() {
    let n = cast!(NumberLiteral, E("1e+10"));
    assert_eq!(n.val, 1e10);
}

#[test]
fn LexicalNumberLiterals__Hex() {
    let n = cast!(NumberLiteral, E("0xFF"));
    assert_eq!(n.val, 255.0);
}

#[test]
fn LexicalNumberLiterals__HexLowercase() {
    let n = cast!(NumberLiteral, E("0xff"));
    assert_eq!(n.val, 255.0);
}

#[test]
fn LexicalNumberLiterals__LeadingDot() {
    let n = cast!(NumberLiteral, E(".5"));
    assert_eq!(n.val, 0.5);
}

#[test]
fn LexicalNumberLiterals__NegativeIntegerIsUnaryMinusWrapper() {
    let e = E("-42");
    assert!(is!(UnaryMinusOp, e));
}

#[test]
fn LexicalNumberLiterals__PositiveIntegerIsPassThrough() {
    // Unary + is a no-op: no wrapper node, just the literal itself.
    let n = cast!(NumberLiteral, E("+42"));
    assert_eq!(n.val, 42.0);
}

#[test]
fn LexicalNumberLiterals__NumberStr() {
    assert_eq!(E("42").to_string(), "42");
}

#[test]
fn LexicalNumberLiterals__FloatStr() {
    assert_eq!(E("3.14").to_string(), "3.14");
}

// -- String literals ------------------------------------------------------

#[test]
fn LexicalStringLiterals__SimpleString() {
    let s = cast!(StringLiteral, E("\"hello\""));
    assert_eq!(s.val, "hello");
}

#[test]
fn LexicalStringLiterals__EmptyString() {
    let s = cast!(StringLiteral, E("\"\""));
    assert_eq!(s.val, "");
}

#[test]
fn LexicalStringLiterals__EscapedQuotes() {
    let _s = cast!(StringLiteral, E(r#""say \"hi\"""#));
}

#[test]
fn LexicalStringLiterals__StringWithEscapes() {
    let _s = cast!(StringLiteral, E(r#""hello\nworld""#));
}

#[test]
fn LexicalStringLiterals__StringWithLeadingSpaces() {
    let s = cast!(StringLiteral, E("\"  foo\""));
    assert_eq!(s.val, "  foo");
}

#[test]
fn LexicalStringLiterals__StringWithOnlySpaces() {
    let s = cast!(StringLiteral, E("\"   \""));
    assert_eq!(s.val, "   ");
}

#[test]
fn LexicalStringLiterals__StringStr() {
    assert_eq!(E("\"hello\"").to_string(), "\"hello\"");
}

// -- Boolean literals -----------------------------------------------------

#[test]
fn LexicalBooleanLiterals__True() {
    let b = cast!(BooleanLiteral, E("true"));
    assert!(b.val);
}

#[test]
fn LexicalBooleanLiterals__False() {
    let b = cast!(BooleanLiteral, E("false"));
    assert!(!(b.val));
}

#[test]
fn LexicalBooleanLiterals__TrueStr() {
    assert_eq!(E("true").to_string(), "true");
}

#[test]
fn LexicalBooleanLiterals__FalseStr() {
    assert_eq!(E("false").to_string(), "false");
}

// -- undef ------------------------------------------------------------

#[test]
fn LexicalUndefinedLiteral__Undef() {
    assert!(is!(UndefinedLiteral, E("undef")));
}

#[test]
fn LexicalUndefinedLiteral__UndefStr() {
    assert_eq!(E("undef").to_string(), "undef");
}

// -- Identifiers ------------------------------------------------------

#[test]
fn LexicalIdentifiers__Simple() {
    let id = cast!(Identifier, E("foo"));
    assert_eq!(id.name, "foo");
}

#[test]
fn LexicalIdentifiers__UnderscorePrefix() {
    assert_eq!(cast!(Identifier, E("_private")).name, "_private");
}

#[test]
fn LexicalIdentifiers__DollarPrefix() {
    assert_eq!(cast!(Identifier, E("$fn")).name, "$fn");
}

#[test]
fn LexicalIdentifiers__Alphanumeric() {
    assert_eq!(cast!(Identifier, E("myVar123")).name, "myVar123");
}

#[test]
fn LexicalIdentifiers__DoubleUnderscore() {
    assert_eq!(cast!(Identifier, E("__internal")).name, "__internal");
}

#[test]
fn LexicalIdentifiers__DollarUnderscore() {
    assert_eq!(cast!(Identifier, E("$_special")).name, "$_special");
}

#[test]
fn LexicalIdentifiers__UnderscoreInFunctionName() {
    let ast = parse_src("function _helper(x) = x + 1;");
    let f = cast!(FunctionDeclaration, ast[0]);
    assert_eq!(f.name.name, "_helper");
}

#[test]
fn LexicalIdentifiers__UnderscoreInModuleName() {
    let ast = parse_src("module _internal() { cube(1); }");
    let m = cast!(ModuleDeclaration, ast[0]);
    assert_eq!(m.name.name, "_internal");
}

#[test]
fn LexicalIdentifiers__SimpleIdentifierAsTarget() {
    let ast = parse_src("x = 1;");
    assert!(is!(Assignment, ast[0]));
}

#[test]
fn LexicalIdentifiers__IdentifierWithUnderscore() {
    let ast = parse_src("my_var = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "my_var");
}

#[test]
fn LexicalIdentifiers__IdentifierWithNumbers() {
    let ast = parse_src("var1 = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "var1");
}

#[test]
fn LexicalIdentifiers__IdentifierDollarSignAsTarget() {
    let ast = parse_src("$var = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "$var");
}

#[test]
fn LexicalIdentifiers__IdentifierMixedCase() {
    let ast = parse_src("myVariable = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "myVariable");
}

#[test]
fn LexicalIdentifiers__IdentifierLeadingUnderscoreAsTarget() {
    let ast = parse_src("_private_var = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "_private_var");
}

#[test]
fn LexicalIdentifiers__IdentifierLeadingUnderscoreUppercase() {
    let ast = parse_src("_UNDEF = 1;");
    let a = cast!(Assignment, ast[0]);
    assert_eq!(a.name.name, "_UNDEF");
}

#[test]
fn LexicalIdentifiers__IdentifierStr() {
    assert_eq!(E("foo").to_string(), "foo");
}

// -- Source spans ---------------------------------------------------------

// The source text a node's own position spans -- what a consumer slicing
// by start/end_offset actually gets back.
fn spanned<'a>(src: &'a str, n: &Node) -> &'a str {
    let p = n.position();
    &src[p.start_offset as usize..p.end_offset as usize]
}

// A string is matched by SEVERAL lexer rules (opening quote, content runs,
// escapes, closing quote), and YY_USER_ACTION resets tokenStart on every
// one of them -- so building the token's location from currentTokenLoc() at
// the closing quote described just that one character. Every StringLiteral
// spanned a bare `"`, and so did anything wrapping it, which silently
// corrupted a downstream consumer that sliced source by those offsets.
#[test]
fn SourceSpans__StringLiteralSpansTheWholeLiteral() {
    let cases = [
        ("a = \"txt\";", "\"txt\""),
        ("a = \"\";", "\"\""),                                  // empty
        ("a = \"with \\\"quote\\\" in it\";", "\"with \\\"quote\\\" in it\""),
        ("a = \"esc \\n seq\";", "\"esc \\n seq\""),
        ("a = \"comma,inside\";", "\"comma,inside\""),
    ];
    for (src, want) in cases {
        let ast = parse_src(src);
        assert_eq!(ast.len(), 1);
        let assign = cast!(Assignment, ast[0]);
        assert_eq!(spanned(src, &assign.expr), want);
    }
}

// The enclosing node's span has to be right too -- that is how the bug
// actually did damage, by dragging an argument's end_offset into the
// middle of the string.
#[test]
fn SourceSpans__NodesWrappingAStringSpanCorrectly() {
    let src = "f(\"x,y\", b);";
    let ast = parse_src(src);
    let call = cast!(ModularCall, ast[0]);
    assert_eq!(call.arguments.len(), 2);
    assert_eq!(spanned(src, &call.arguments[0]), "\"x,y\"");
    assert_eq!(spanned(src, &call.arguments[1]), "b");
}

#[test]
fn SourceSpans__StringsInAVectorSpanCorrectly() {
    let src = "x = [\"a,b\",\"c\"];";
    let ast = parse_src(src);
    let assign = cast!(Assignment, ast[0]);
    let vec = cast!(ListComprehension, assign.expr);
    assert_eq!(vec.elements.len(), 2);
    assert_eq!(spanned(src, &vec.elements[0]), "\"a,b\"");
    assert_eq!(spanned(src, &vec.elements[1]), "\"c\"");
}

// Multi-line strings must still report the OPENING quote's line/column, not
// the closing one's.
#[test]
fn SourceSpans__MultiLineStringReportsItsStartingLine() {
    let src = "a = 1;\nb = \"one\ntwo\";\n";
    let ast = parse_src(src);
    assert_eq!(ast.len(), 2);
    let assign = cast!(Assignment, ast[1]);
    assert_eq!(assign.expr.position().line, 2);
    assert_eq!(spanned(src, &assign.expr), "\"one\ntwo\"");
}

// -- Backslash at end of line inside a string ---------------------------

// The lexer had no rule for a backslash followed by a newline: flex's `.`
// never matches a newline, so `\\.` could not, and the backslash fell
// through to flex's DEFAULT ECHO rule -- printed straight to stdout, a
// stray `\` on every parse of such a file. The newline was then swallowed
// by the content-run rule and became part of the string.
//
// The literal keeps both characters. Cooking happens where the literal is
// evaluated, not here, so a StringLiteral's text still reproduces the
// source it was parsed from -- which is what pretty-printing relies on.
#[test]
fn LexicalStrings__BackslashNewlineIsKeptVerbatimInTheLiteral() {
    let cases = [
        ("a = \"x \\\ny\";",   "x \\\ny",   "LF"),
        ("a = \"x \\\r\ny\";", "x \\\r\ny", "CRLF"),
    ];
    for (src, want, _what) in cases {
        let ast = parse_src(src);
        assert_eq!(ast.len(), 1);
        let assign = cast!(Assignment, ast[0]);
        let str = cast!(StringLiteral, assign.expr);
        assert_eq!(str.val, want);
    }
}

// The continued line still counts, or every position after a multi-line
// string would be reported one line short.
#[test]
fn LexicalStrings__BackslashNewlineStillAdvancesTheLineNumber() {
    let ast = parse_src("a = \"x \\\ny\";\nb = 2;\n");
    assert_eq!(ast.len(), 2);
    assert_eq!(ast[0].position().line, 1);
    assert_eq!(ast[1].position().line, 3);
}

// As in OpenSCAD's lexer: U+00A0, U+FEFF and a bare Latin-1 A0 are whitespace.
#[test]
fn LexicalWhitespace__NoBreakSpaceByteOrderMarkAndLatin1A0() {
    for ws in [&b"\xc2\xa0"[..], b"\xef\xbb\xbf", b"\xa0"] {
        let ast = parse_src([ws, b"a", ws, b"=", ws, b"1;", ws, b"\nb = 2;"].concat());
        assert_eq!(ast.len(), 2);
        assert_eq!(ast[1].position().line, 2);
    }
}

// U+2028/U+2029/U+0085 are whitespace that ends a line comment, without
// counting as a line (BelfrySCAD's editor numbers lines by block, and a
// U+2028 sits inside one).
#[test]
fn LexicalWhitespace__UnicodeLineSeparatorsEndACommentButNotALine() {
    for sep in ["\u{2028}", "\u{2029}", "\u{85}"] {
        let src = format!("a = 1;{sep}b = 2; // note{sep}c = 3;\nd = 4;");
        let ast = parse_src(&src);
        assert_eq!(ast.len(), 4);
        assert_eq!(ast[2].position().line, 1);
        assert_eq!(Some(ast[2].position().start_offset as usize), src.find("c = 3"));
        assert_eq!(ast[3].position().line, 2);
    }
    // Other multi-byte characters stay inside the comment.
    assert_eq!(parse_src("a = 1; // \u{2014} \u{a0} \u{20ac} c = 3;\nb = 2;").len(), 2);
}

// The message quotes a whole character, and names a byte that starts none,
// so it is always valid UTF-8.
#[test]
fn LexicalWhitespace__UnexpectedCharacterMessageIsValidUtf8() {
    for (src, want) in [
        (&b"a = 1 \xc3\xa9;"[..], "unexpected character '\u{e9}'"),
        (b"a = 1 \xc2;", "unexpected character '\\xC2'"),
        (b"a = 1 \xff;", "unexpected character '\\xFF'"),
    ] {
        match try_parse(src) {
            Err(Error::Parse(e)) => assert!(e.contains(want), "{e}"),
            _ => panic!("expected a parse error for {src:?}"),
        }
    }
}

// Not in the C++ tests: at the end of a file, an error points at the closing quote.
#[test]
fn SourceSpans__EndOfFileAfterAStringIsAtItsClosingQuote() {
    let said = try_parse("x=\"ab\"").unwrap_err().to_string();
    assert!(said.contains("line 1, column 6"), "{said}");
}
