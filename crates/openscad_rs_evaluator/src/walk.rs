//! Goes through a syntax tree.

use openscad_rs_parser::*;
use std::ops::ControlFlow;

pub enum Visit<'a> {
    Node(&'a NodeRef),
    /// A block: the statements in it are one scope.
    Block(&'a [NodeRef]),
}
/// Where a walk goes from what it has just visited.
pub enum Next {
    Into,
    Past,
    Stop,
}
type Visitor<'a> = dyn FnMut(Visit) -> Next + 'a;

fn walk_all<'a>(nodes: impl IntoIterator<Item = &'a NodeRef>, visit: &mut Visitor) -> ControlFlow<()> {
    nodes.into_iter().try_for_each(|n| walk(n, visit))
}
fn walk_block(stmts: &[NodeRef], visit: &mut Visitor) -> ControlFlow<()> {
    match visit(Visit::Block(stmts)) {
        Next::Into => walk_all(stmts, visit),
        Next::Past => ControlFlow::Continue(()),
        Next::Stop => ControlFlow::Break(()),
    }
}
/// Visits `n`, then everything under it in source order, but not the names in it that are no expressions.
pub fn walk(n: &NodeRef, visit: &mut Visitor) -> ControlFlow<()> {
    use NodeData as D;
    fn values(list: &Assignments) -> impl Iterator<Item = &NodeRef> {
        list.iter().map(|a| &a.expr)
    }
    fn defaults(list: &Parameters) -> impl Iterator<Item = &NodeRef> {
        list.iter().filter_map(|p| p.default_value.as_ref())
    }
    match visit(Visit::Node(n)) {
        Next::Into => {}
        Next::Past => return ControlFlow::Continue(()),
        Next::Stop => return ControlFlow::Break(()),
    }
    match &n.data {
        D::CommentLine(_) | D::BlankLine | D::CommentSpan(_) | D::Identifier(_) | D::StringLiteral(_)
        | D::NumberLiteral(_) | D::BooleanLiteral(_) | D::UndefinedLiteral | D::Reference(_) | D::FileStatement(_) => {
            ControlFlow::Continue(())
        }
        D::RangeLiteral(n) => walk_all([&n.start, &n.end, &n.step], visit),
        D::PositionalArgument(n) => walk(&n.expr, visit),
        D::NamedArgument(n) => walk(&n.expr, visit),
        D::ParameterDeclaration(n) => walk_all(&n.default_value, visit),
        D::Assignment(n) => walk(&n.expr, visit),
        D::CommentedExpr(n) => walk(&n.expr, visit),
        D::LetOp(n) => walk_all(values(&n.assignments).chain([&n.body]), visit),
        D::ArgsBody(n) => walk_all(n.arguments.iter().chain([&n.body]), visit),
        D::FunctionLiteral(n) => walk_all(defaults(&n.parameters).chain([&n.body]), visit),
        D::ModuleLiteral(n) => walk(n.decl.node(), visit),
        D::UnaryOp(n) => walk(&n.expr, visit),
        D::BinaryOp(n) => walk_all([&n.left, &n.right], visit),
        D::TernaryOp(n) => walk_all([&n.condition, &n.true_expr, &n.false_expr], visit),
        D::PrimaryCall(n) => walk_all([&n.left].into_iter().chain(&n.arguments), visit),
        D::PrimaryIndex(n) => walk_all([&n.left, &n.index], visit),
        D::PrimaryMember(n) => walk(&n.left, visit),
        D::RenderExpression(n) => {
            walk_all(&n.arguments, visit)?;
            walk_block(&n.children, visit)
        }
        D::ListCompLet(n) => walk_all(values(&n.assignments).chain([&n.body]), visit),
        D::ListCompEach(n) => walk(&n.body, visit),
        D::ListCompCFor(n) => {
            let head = values(&n.inits).chain([&n.condition]);
            walk_all(head.chain(values(&n.incrs)).chain([&n.body]), visit)
        }
        D::ListCompIf(n) => walk_all([&n.condition, &n.true_expr], visit),
        D::ListCompIfElse(n) => walk_all([&n.condition, &n.true_expr, &n.false_expr], visit),
        D::ListComprehension(n) => walk_all(&n.elements, visit),
        D::ModularCall(n) => {
            walk_all(n.receiver.iter().chain(&n.arguments), visit)?;
            walk_block(&n.children, visit)
        }
        D::ModularFor(n) => {
            walk_all(values(&n.assignments), visit)?;
            walk_block(&n.body, visit)
        }
        D::ModularArgs(n) => {
            walk_all(&n.arguments, visit)?;
            walk_block(&n.children, visit)
        }
        D::ModularIf(n) => {
            walk(&n.condition, visit)?;
            walk_block(&n.true_branch, visit)
        }
        D::ModularIfElse(n) => {
            walk(&n.condition, visit)?;
            walk_block(&n.true_branch, visit)?;
            walk_block(&n.false_branch, visit)
        }
        D::Modifier(n) => walk(&n.child, visit),
        D::ModuleDeclaration(n) => {
            walk_all(defaults(&n.parameters), visit)?;
            walk_block(&n.children, visit)
        }
        D::FunctionDeclaration(n) => walk_all(defaults(&n.parameters).chain([&n.expr]), visit),
    }
}
