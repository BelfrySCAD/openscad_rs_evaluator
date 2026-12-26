// Constructs AST nodes directly (not via parsing) and checks their text.
use crate::common::*;
use NodeKind as K;

fn node(kind: NodeKind, data: impl Into<NodeData>) -> NodeRef {
    Node::new(kind, Position::new("<test>", 1, 1, 0, 0), data)
}
fn name(s: &str) -> Typed<Identifier> {
    Typed::new(node(K::Identifier, Identifier { name: s.into() }))
}
fn ident(s: &str) -> NodeRef {
    name(s).node().clone()
}
fn num(val: f64) -> NodeRef {
    node(K::NumberLiteral, NumberLiteral { val })
}
fn string(s: &str) -> NodeRef {
    node(K::StringLiteral, StringLiteral { val: s.into() })
}
fn boolean(val: bool) -> NodeRef {
    node(K::BooleanLiteral, BooleanLiteral { val })
}
fn assign(n: &str, expr: NodeRef) -> Typed<Assignment> {
    Typed::new(node(K::Assignment, Assignment { name: name(n), expr }))
}
fn param(n: &str, default_value: Option<NodeRef>) -> Typed<ParameterDeclaration> {
    let p = ParameterDeclaration { name: name(n), default_value, leading_comments: vec![], trailing_comments: vec![] };
    Typed::new(node(K::ParameterDeclaration, p))
}
fn positional(expr: NodeRef) -> NodeRef {
    node(K::PositionalArgument, PositionalArgument { expr })
}
fn cube_call() -> NodeRef {
    let arguments = vec![positional(num(1.0))];
    node(K::ModularCall, ModularCall { name: name("cube"), arguments, children: vec![], receiver: None })
}

// -- Basic literals -----------------------------------------------------

#[test]
fn NodeStr__BasicLiterals() {
    assert_eq!(node(K::CommentLine, CommentLine { text: " hello".into() }).to_string(), "// hello");
    assert_eq!(node(K::CommentSpan, CommentSpan { text: " block ".into() }).to_string(), "/* block */");
    assert_eq!(ident("foo").to_string(), "foo");
    assert_eq!(string("bar").to_string(), "\"bar\"");
    assert_eq!(num(1.5).to_string(), "1.5");
    assert_eq!(num(1.0).to_string(), "1");
    assert_eq!(num(0.0).to_string(), "0");
    assert_eq!(boolean(true).to_string(), "true");
    assert_eq!(boolean(false).to_string(), "false");
    assert_eq!(node(K::UndefinedLiteral, NodeData::UndefinedLiteral).to_string(), "undef");
}

// -- Params / args / assignments -----------------------------------------

#[test]
fn NodeStr__ParamsArgsAssignments() {
    assert_eq!(param("x", Some(num(1.0))).to_string(), "x=1");
    assert_eq!(param("y", None).to_string(), "y");
    assert_eq!(positional(num(3.0)).to_string(), "3");
    assert_eq!(node(K::NamedArgument, NamedArgument { name: name("r"), expr: num(5.0) }).to_string(), "r = 5");
    assert_eq!(assign("a", num(10.0)).to_string(), "a = 10");

    let let_op = node(K::LetOp, LetOp { assignments: vec![assign("x", num(1.0))], body: ident("x") });
    assert_eq!(let_op.to_string(), "let(x = 1) x");
    let echo_op = node(K::EchoOp, ArgsBody { arguments: vec![positional(num(1.0))], body: num(2.0) });
    assert_eq!(echo_op.to_string(), "echo(1) 2");
    let assert_op = node(K::AssertOp, ArgsBody { arguments: vec![positional(boolean(true))], body: num(3.0) });
    assert_eq!(assert_op.to_string(), "assert(true) 3");
}

// -- Operators ------------------------------------------------------------

#[test]
fn NodeStr__Operators() {
    for (kind, text) in [(K::UnaryMinusOp, "-1"), (K::BitwiseNotOp, "~1"), (K::LogicalNotOp, "!1")] {
        assert_eq!(node(kind, UnaryOp { expr: num(1.0) }).to_string(), text);
    }
    for (kind, text) in [
        (K::AdditionOp, "1 + 2"),
        (K::SubtractionOp, "1 - 2"),
        (K::MultiplicationOp, "1 * 2"),
        (K::DivisionOp, "1 / 2"),
        (K::ModuloOp, "1 % 2"),
        (K::ExponentOp, "1 ^ 2"),
        (K::BitwiseAndOp, "1 & 2"),
        (K::BitwiseOrOp, "1 | 2"),
        (K::BitwiseShiftLeftOp, "1 << 2"),
        (K::BitwiseShiftRightOp, "1 >> 2"),
        (K::LogicalAndOp, "1 && 2"),
        (K::LogicalOrOp, "1 || 2"),
        (K::EqualityOp, "1 == 2"),
        (K::InequalityOp, "1 != 2"),
        (K::GreaterThanOp, "1 > 2"),
        (K::GreaterThanOrEqualOp, "1 >= 2"),
        (K::LessThanOp, "1 < 2"),
        (K::LessThanOrEqualOp, "1 <= 2"),
    ] {
        assert_eq!(node(kind, BinaryOp { left: num(1.0), right: num(2.0) }).to_string(), text);
    }
    let ternary = TernaryOp { condition: num(1.0), true_expr: num(2.0), false_expr: num(3.0) };
    assert_eq!(node(K::TernaryOp, ternary).to_string(), "1 ? 2 : 3");
}

// -- Primary and range ------------------------------------------------

#[test]
fn NodeStr__PrimaryAndRange() {
    let literal = FunctionLiteral { parameters: vec![param("x", None)], body: num(4.0) };
    assert_eq!(node(K::FunctionLiteral, literal).to_string(), "function(x) 4");
    let call = PrimaryCall { left: ident("foo"), arguments: vec![positional(num(3.0))] };
    assert_eq!(node(K::PrimaryCall, call).to_string(), "foo(3)");
    assert_eq!(node(K::PrimaryIndex, PrimaryIndex { left: ident("arr"), index: num(1.0) }).to_string(), "arr[1]");
    assert_eq!(node(K::PrimaryMember, PrimaryMember { left: ident("obj"), member: name("x") }).to_string(), "obj.x");
    let range = RangeLiteral { start: num(0.0), end: num(5.0), step: num(1.0), implicit_step: false };
    assert_eq!(node(K::RangeLiteral, range).to_string(), "[0 : 1 : 5]");
}

// -- List comprehension elements -------------------------------------

#[test]
fn NodeStr__ListCompLetContainsLetSubstring() {
    let n = node(K::ListCompLet, ListCompLet { assignments: vec![assign("x", num(1.0))], body: ident("x") });
    assert!(n.to_string().contains("let"));
}

#[test]
fn NodeStr__ListCompEach() {
    assert_eq!(node(K::ListCompEach, ListCompEach { body: num(1.0) }).to_string(), "each 1");
}

#[test]
fn NodeStr__ListCompFor() {
    let n = node(K::ListCompFor, ListCompLet { assignments: vec![assign("i", ident("list"))], body: ident("i") });
    assert_eq!(n.to_string(), "for (i = list) i");
}

#[test]
fn NodeStr__ListCompCFor() {
    let n = ListCompCFor {
        inits: vec![assign("i", num(0.0))],
        condition: node(K::LessThanOp, BinaryOp { left: ident("i"), right: num(10.0) }),
        incrs: vec![assign("i", node(K::AdditionOp, BinaryOp { left: ident("i"), right: num(1.0) }))],
        body: ident("i"),
    };
    assert_eq!(node(K::ListCompCFor, n).to_string(), "for (i = 0; i < 10; i = i + 1) i");
}

#[test]
fn NodeStr__ListCompIf() {
    assert_eq!(node(K::ListCompIf, ListCompIf { condition: num(1.0), true_expr: num(5.0) }).to_string(), "if (1) 5");
}

#[test]
fn NodeStr__ListCompIfElse() {
    let n = ListCompIfElse { condition: num(1.0), true_expr: num(6.0), false_expr: num(7.0) };
    assert_eq!(node(K::ListCompIfElse, n).to_string(), "if (1) 6 else 7");
}

#[test]
fn NodeStr__ListComprehensionWrappingIf() {
    let inner = node(K::ListCompIf, ListCompIf { condition: num(1.0), true_expr: num(5.0) });
    assert_eq!(node(K::ListComprehension, ListComprehension { elements: vec![inner] }).to_string(), "[if (1) 5]");
}

// -- Modular and declaration nodes -------------------------------------

#[test]
fn NodeStr__ModularAndDeclarationNodes() {
    assert_eq!(cube_call().to_string(), "cube(1)");
    for (kind, var, value, text) in [
        (K::ModularFor, "i", ident("list"), "for (i = list) cube(1)"),
        (K::ModularIntersectionFor, "i", ident("list"), "intersection_for (i = list) cube(1)"),
        (K::ModularLet, "x", num(1.0), "let (x = 1) cube(1)"),
    ] {
        let n = ModularFor { assignments: vec![assign(var, value)], body: vec![cube_call()] };
        assert_eq!(node(kind, n).to_string(), text);
    }
    for (kind, arg, text) in [
        (K::ModularEcho, num(1.0), "echo(1) cube(1)"),
        (K::ModularAssert, boolean(true), "assert(true) cube(1)"),
    ] {
        let n = ModularArgs { arguments: vec![positional(arg)], children: vec![cube_call()] };
        assert_eq!(node(kind, n).to_string(), text);
    }
    let n = ModularIf { condition: num(1.0), true_branch: vec![cube_call()] };
    assert_eq!(node(K::ModularIf, n).to_string(), "if (1) cube(1)");
    let n = ModularIfElse { condition: num(1.0), true_branch: vec![cube_call()], false_branch: vec![cube_call()] };
    assert_eq!(node(K::ModularIfElse, n).to_string(), "if (1) cube(1) else cube(1)");
    for (kind, text) in [
        (K::ModularModifierShowOnly, "!cube(1)"),
        (K::ModularModifierHighlight, "#cube(1)"),
        (K::ModularModifierBackground, "%cube(1)"),
        (K::ModularModifierDisable, "*cube(1)"),
    ] {
        assert_eq!(node(kind, Modifier { child: cube_call() }).to_string(), text);
    }
    let n = ModuleDeclaration {
        name: name("m"),
        parameters: vec![],
        children: vec![cube_call()],
        pre_name_comments: vec![],
        post_name_comments: vec![],
        post_params_comments: vec![],
    };
    assert_eq!(node(K::ModuleDeclaration, n).to_string(), "module m() { cube(1) }");
    let n = FunctionDeclaration {
        name: name("f"),
        parameters: vec![],
        expr: num(2.0),
        pre_name_comments: vec![],
        post_name_comments: vec![],
        post_params_comments: vec![],
    };
    assert_eq!(node(K::FunctionDeclaration, n).to_string(), "function f() = 2;");
    for (kind, text) in [(K::UseStatement, "use <lib.scad>"), (K::IncludeStatement, "include <lib.scad>")] {
        assert_eq!(node(kind, FileStatement { filepath: Typed::new(string("lib.scad")) }).to_string(), text);
    }
}
