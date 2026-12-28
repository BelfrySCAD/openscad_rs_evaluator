//! Prints a function literal as OpenSCAD does when a script echoes one. Unlike the parser's own
//! printer, which drops every parenthesis it can, this one puts them around every binary operator
//! and ternary: BOSL2's fnliterals tests compare these strings exactly.

use openscad_rs_parser::*;
use NodeData as D;

fn join<'a>(items: impl IntoIterator<Item = &'a NodeRef>) -> String {
    items.into_iter().map(|n| format_expression(n)).collect::<Vec<_>>().join(", ")
}
fn join_typed<T: NodeType>(items: &[Typed<T>]) -> String {
    join(items.iter().map(Typed::node))
}

/// A for, if or each, or a let around one. A let around a plain value is the ordinary let expression.
fn is_clause(n: &Node) -> bool {
    match &n.data {
        D::ListCompLet(l) => n.kind() == NodeKind::ListCompFor || is_clause(&l.body),
        D::ListCompCFor(_) | D::ListCompIf(_) | D::ListCompIfElse(_) | D::ListCompEach(_) => true,
        _ => false,
    }
}

pub fn format_function_literal(node: &Node) -> String {
    format_expression(node)
}

pub fn format_expression(n: &Node) -> String {
    let f = |n: &NodeRef| format_expression(n);
    match &n.data {
        D::Identifier(i) => i.name.to_string(),
        D::RangeLiteral(r) => {
            let step = if r.implicit_step { String::new() } else { f(&r.step) + " : " };
            format!("[{} : {step}{}]", f(&r.start), f(&r.end))
        }
        D::UnaryOp(e) => operator_symbol(n.kind()).to_string() + &f(&e.expr),
        D::BinaryOp(e) => format!("({} {} {})", f(&e.left), operator_symbol(n.kind()), f(&e.right)),
        D::TernaryOp(t) => format!("({} ? {} : {})", f(&t.condition), f(&t.true_expr), f(&t.false_expr)),
        D::PrimaryCall(c) => format!("{}({})", f(&c.left), join(&c.arguments)),
        D::PrimaryIndex(i) => format!("{}[{}]", f(&i.left), f(&i.index)),
        D::PrimaryMember(m) => format!("{}.{}", f(&m.left), m.member.name),
        D::PositionalArgument(a) => f(&a.expr),
        D::NamedArgument(a) => format!("{} = {}", a.name.name, f(&a.expr)),
        D::Assignment(a) => format!("{} = {}", a.name.name, f(&a.expr)),
        D::ParameterDeclaration(p) => match &p.default_value {
            Some(d) => format!("{} = {}", p.name.name, f(d)),
            None => p.name.name.to_string(),
        },
        D::FunctionLiteral(l) => format!("function({}) {}", join_typed(&l.parameters), f(&l.body)),
        D::LetOp(l) => format!("let({}) {}", join_typed(&l.assignments), f(&l.body)),
        D::ArgsBody(e) => {
            let name = match n.kind() {
                NodeKind::EchoOp => "echo",
                NodeKind::AssertOp => "assert",
                _ => "profile_time",
            };
            format!("{name}({}) {}", join(&e.arguments), f(&e.body))
        }
        D::ListComprehension(c) => format!("[{}]", join(&c.elements)),
        // The bodies of for, if and each are wrapped on top of what they print themselves, and so is
        // a clause that is the body of a let.
        D::ListCompLet(l) if n.kind() == NodeKind::ListCompFor => {
            format!("for({}) ({})", join_typed(&l.assignments), f(&l.body))
        }
        D::ListCompLet(l) if is_clause(&l.body) => format!("let({}) ({})", join_typed(&l.assignments), f(&l.body)),
        D::ListCompLet(l) => format!("let({}) {}", join_typed(&l.assignments), f(&l.body)),
        D::ListCompCFor(c) => format!(
            "for({};{};{}) {}",
            join_typed(&c.inits),
            f(&c.condition),
            join_typed(&c.incrs),
            f(&c.body)
        ),
        D::ListCompIf(i) => format!("if({}) ({})", f(&i.condition), f(&i.true_expr)),
        D::ListCompIfElse(i) => {
            format!("if({}) ({}) else ({})", f(&i.condition), f(&i.true_expr), f(&i.false_expr))
        }
        D::ListCompEach(e) => format!("each ({})", f(&e.body)),
        D::CommentedExpr(c) => f(&c.expr),
        _ => n.to_string(),
    }
}
