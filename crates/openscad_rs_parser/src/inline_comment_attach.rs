//! Attaches the comments that share a line with code. The tree is fresh from the parser, so no
//! node is shared yet and each can be changed in place.

use crate::ast::*;
use std::sync::Arc;

/// Comments still to place; a claimed one leaves None.
type Pending = Vec<Option<NodeRef>>;

fn fresh(node: &mut NodeRef) -> &mut Node {
    Arc::get_mut(node).expect("a fresh tree is not shared")
}
fn start_of(n: &Node) -> i32 {
    n.position.start_offset
}
fn end_of(n: &Node) -> i32 {
    n.position.end_offset
}

/// A node's direct children: the expressions a comment may wrap, and the other nodes.
///
/// An argument, assignment or parameter hands up its value directly: its own span starts at the
/// value, so the comment in `cube(/* n */ 5)` lies outside it and only the call's wider span can
/// match it. A name is never offered.
#[derive(Default)]
struct Children<'a> {
    exprs: Vec<&'a mut NodeRef>,
    others: Vec<&'a mut NodeRef>,
}
impl<'a> Children<'a> {
    fn expr(&mut self, n: &'a mut NodeRef) {
        if n.kind() != NodeKind::CommentedExpr {
            self.exprs.push(n);
        }
    }
    fn any(&mut self, n: &'a mut NodeRef) {
        if n.kind().is_expression() && n.kind() != NodeKind::CommentedExpr {
            self.exprs.push(n);
        } else {
            self.others.push(n);
        }
    }
    fn all(&mut self, list: &'a mut [NodeRef]) {
        list.iter_mut().for_each(|n| self.any(n));
    }
    fn arguments(&mut self, list: &'a mut [NodeRef]) {
        for a in list {
            match &mut fresh(a).data {
                NodeData::PositionalArgument(p) => self.expr(&mut p.expr),
                NodeData::NamedArgument(p) => self.expr(&mut p.expr),
                _ => {}
            }
        }
    }
    fn assignments(&mut self, list: &'a mut Assignments) {
        list.iter_mut().for_each(|a| self.expr(&mut a.get_mut().expr));
    }
    fn parameters(&mut self, list: &'a mut Parameters) {
        list.iter_mut().filter_map(|p| p.get_mut().default_value.as_mut()).for_each(|d| self.expr(d));
    }

    fn of(node: &'a mut Node) -> Self {
        use NodeData as D;
        let mut c = Children::default();
        match &mut node.data {
            D::CommentLine(_) | D::BlankLine | D::CommentSpan(_) | D::CommentedExpr(_) | D::Identifier(_)
            | D::Reference(_) | D::StringLiteral(_) | D::NumberLiteral(_) | D::BooleanLiteral(_)
            | D::UndefinedLiteral | D::FileStatement(_) => {}
            D::RangeLiteral(n) => {
                c.expr(&mut n.start);
                c.expr(&mut n.end);
                c.expr(&mut n.step);
            }
            D::ParameterDeclaration(n) => n.default_value.iter_mut().for_each(|d| c.expr(d)),
            D::PositionalArgument(n) => c.expr(&mut n.expr),
            D::NamedArgument(n) => c.expr(&mut n.expr),
            D::Assignment(n) => c.expr(&mut n.expr),
            D::LetOp(n) => {
                c.assignments(&mut n.assignments);
                c.expr(&mut n.body);
            }
            D::ArgsBody(n) => {
                c.arguments(&mut n.arguments);
                c.expr(&mut n.body);
            }
            D::ModuleLiteral(n) => {
                let d = n.decl.get_mut();
                c.parameters(&mut d.parameters);
                c.all(&mut d.children);
            }
            D::FunctionLiteral(n) => {
                c.parameters(&mut n.parameters);
                c.expr(&mut n.body);
            }
            D::UnaryOp(n) => c.expr(&mut n.expr),
            D::BinaryOp(n) => {
                c.expr(&mut n.left);
                c.expr(&mut n.right);
            }
            D::TernaryOp(n) => {
                c.expr(&mut n.condition);
                c.expr(&mut n.true_expr);
                c.expr(&mut n.false_expr);
            }
            D::PrimaryCall(n) => {
                c.expr(&mut n.left);
                c.arguments(&mut n.arguments);
            }
            D::PrimaryIndex(n) => {
                c.expr(&mut n.left);
                c.expr(&mut n.index);
            }
            D::PrimaryMember(n) => c.expr(&mut n.left),
            D::ListCompLet(n) => {
                c.assignments(&mut n.assignments);
                c.any(&mut n.body);
            }
            D::ListCompEach(n) => c.any(&mut n.body),
            D::ListCompCFor(n) => {
                c.assignments(&mut n.inits);
                c.expr(&mut n.condition);
                c.assignments(&mut n.incrs);
                c.any(&mut n.body);
            }
            D::ListCompIf(n) => {
                c.expr(&mut n.condition);
                c.any(&mut n.true_expr);
            }
            D::ListCompIfElse(n) => {
                c.expr(&mut n.condition);
                c.any(&mut n.true_expr);
                c.any(&mut n.false_expr);
            }
            D::ListComprehension(n) => c.all(&mut n.elements),
            D::RenderExpression(n) => {
                c.arguments(&mut n.arguments);
                c.all(&mut n.children);
            }
            D::ModularCall(n) => {
                n.receiver.iter_mut().for_each(|r| c.expr(r));
                c.arguments(&mut n.arguments);
                c.all(&mut n.children);
            }
            D::ModularFor(n) => {
                c.assignments(&mut n.assignments);
                c.all(&mut n.body);
            }
            D::ModularArgs(n) => {
                c.arguments(&mut n.arguments);
                c.all(&mut n.children);
            }
            D::ModularIf(n) => {
                c.expr(&mut n.condition);
                c.all(&mut n.true_branch);
            }
            D::ModularIfElse(n) => {
                c.expr(&mut n.condition);
                c.all(&mut n.true_branch);
                c.all(&mut n.false_branch);
            }
            D::Modifier(n) => c.others.push(&mut n.child),
            D::ModuleDeclaration(n) => {
                c.parameters(&mut n.parameters);
                c.all(&mut n.children);
            }
            D::FunctionDeclaration(n) => {
                c.parameters(&mut n.parameters);
                c.expr(&mut n.expr);
            }
        }
        c
    }
}

fn wrap(slot: &mut NodeRef, leading_comments: NodeList, trailing_comments: NodeList) {
    let expr = slot.clone();
    let pos = expr.position.clone();
    *slot = Node::new(NodeKind::CommentedExpr, pos, CommentedExpr { leading_comments, trailing_comments, expr });
}

/// Gives every pending comment inside `node`'s span to the expression it stands before, or to
/// the last one if it stands after them all.
fn walk_attach(node: &mut NodeRef, pending: &mut Pending) {
    if matches!(node.kind(), NodeKind::CommentedExpr | NodeKind::CommentLine | NodeKind::CommentSpan) {
        return;
    }
    let span = start_of(node)..end_of(node);
    let mut c = Children::of(fresh(node));
    let relevant = |p: &Option<NodeRef>| p.as_ref().is_some_and(|p| span.contains(&start_of(p)));
    if !pending.iter().any(relevant) {
        c.others.into_iter().chain(c.exprs).for_each(|n| walk_attach(n, pending));
        return;
    }
    c.exprs.sort_by_key(|n| start_of(n));
    let mut placed: Vec<(NodeList, NodeList)> = c.exprs.iter().map(|_| Default::default()).collect();
    for p in pending.iter_mut().filter(|p| relevant(p)) {
        let at = start_of(p.as_ref().unwrap());
        if let Some(i) = c.exprs.iter().position(|e| at < start_of(e)) {
            placed[i].0.extend(p.take());
        } else if c.exprs.last().is_some_and(|e| at >= end_of(e)) {
            placed.last_mut().unwrap().1.extend(p.take());
        } // else it is inside an expression: the walk into that one finds its place
    }
    for (slot, (leading, trailing)) in c.exprs.iter_mut().zip(placed) {
        if !leading.is_empty() || !trailing.is_empty() {
            wrap(slot, leading, trailing);
        }
    }
    for slot in c.exprs {
        match slot.kind() {
            NodeKind::CommentedExpr => match &mut fresh(slot).data {
                NodeData::CommentedExpr(n) => walk_attach(&mut n.expr, pending),
                _ => unreachable!(),
            },
            _ => walk_attach(slot, pending),
        }
    }
    c.others.into_iter().for_each(|n| walk_attach(n, pending));
}

/// The next `ch` from `from` that is not inside a comment. The tree holds no position for a
/// parameter list's parentheses.
fn find_char(code: &[u8], from: i32, ch: u8, comments: &Pending) -> Option<i32> {
    let mut i = from;
    while (i as usize) < code.len() {
        if let Some(c) = comments.iter().flatten().find(|c| start_of(c) == i) {
            i = end_of(c);
        } else if code[i as usize] == ch {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

/// Moves every pending block comment that starts in [lo, hi) to `out`.
fn claim(lo: i32, hi: i32, out: &mut Comments, comments: &mut Pending) {
    for c in comments {
        if c.as_ref().is_some_and(|c| c.kind() == NodeKind::CommentSpan && (lo..hi).contains(&start_of(c))) {
            out.push(Typed::new(c.take().unwrap()));
        }
    }
}

struct Signature<'a> {
    start: i32,
    name: &'a Typed<Identifier>,
    parameters: &'a mut Parameters,
    body_start: i32,
    pre_name: &'a mut Comments,
    post_name: &'a mut Comments,
    post_params: &'a mut Comments,
}

/// Claims the comments in every gap of a declaration's signature.
fn claim_signature(s: Signature, code: &[u8], comments: &mut Pending) {
    let name_end = s.name.position().end_offset;
    claim(s.start, s.name.position().start_offset, s.pre_name, comments);
    let open = find_char(code, name_end, b'(', comments);
    claim(name_end, open.unwrap_or(name_end), s.post_name, comments);
    let mut cursor = open.map_or(name_end, |p| p + 1);
    for p in s.parameters.iter_mut() {
        let (start, end) = (p.position().start_offset, p.position().end_offset);
        claim(cursor, start, &mut p.get_mut().leading_comments, comments);
        cursor = end;
    }
    let close = find_char(code, cursor, b')', comments);
    let last = s.parameters.last_mut().map(|p| &mut p.get_mut().trailing_comments);
    claim(cursor, close.unwrap_or(cursor), last.unwrap_or(s.post_params), comments);
    claim(close.map_or(cursor, |p| p + 1), s.body_start, s.post_params, comments);
}

fn walk_declarations(node: &mut NodeRef, code: &[u8], comments: &mut Pending) {
    let (start, end) = (start_of(node), end_of(node));
    let node = fresh(node);
    match &mut node.data {
        NodeData::FunctionDeclaration(n) => {
            let s = Signature {
                start,
                name: &n.name,
                parameters: &mut n.parameters,
                body_start: start_of(&n.expr),
                pre_name: &mut n.pre_name_comments,
                post_name: &mut n.post_name_comments,
                post_params: &mut n.post_params_comments,
            };
            claim_signature(s, code, comments);
        }
        NodeData::ModuleDeclaration(n) => {
            let s = Signature {
                start,
                name: &n.name,
                parameters: &mut n.parameters,
                body_start: n.children.first().map_or(end, |c| start_of(c)),
                pre_name: &mut n.pre_name_comments,
                post_name: &mut n.post_name_comments,
                post_params: &mut n.post_params_comments,
            };
            claim_signature(s, code, comments);
        }
        _ => {}
    }
    let c = Children::of(node);
    c.others.into_iter().chain(c.exprs).for_each(|n| walk_declarations(n, code, comments));
}

pub fn attach_declaration_comments(nodes: &mut [NodeRef], code: &[u8], comments: &mut Pending) {
    nodes.iter_mut().for_each(|n| walk_declarations(n, code, comments));
}

pub fn attach_inline_comments(nodes: &mut [NodeRef], inline: NodeList) {
    let mut pending: Pending = inline.into_iter().map(Some).collect();
    if pending.is_empty() {
        return;
    }
    nodes.iter_mut().for_each(|n| walk_attach(n, &mut pending));
    // One that matched no expression trails the last expression of the nearest node before it,
    // and is dropped if there is none.
    for comment in pending.into_iter().flatten() {
        let at = start_of(&comment);
        if let Some(node) = nodes.iter_mut().rfind(|n| end_of(n) <= at) {
            if let Some(slot) = Children::of(fresh(node)).exprs.pop() {
                wrap(slot, vec![], vec![comment]);
            }
        }
    }
}
