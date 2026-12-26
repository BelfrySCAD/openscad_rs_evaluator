//! Lexical scopes. Three namespaces (variables, functions, modules), last write wins, lookups
//! walk outwards. Every scope of one resolution lives in one `ScopeTable`, named by a `ScopeId`,
//! together with the scope each node sits in.

use crate::ast::*;
use crate::SharedString;
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScopeId(u32);

type Names = FxHashMap<SharedString, NodeRef>;

#[derive(Clone, Default)]
struct ScopeData {
    parent: Option<ScopeId>,
    variables: Names,
    functions: Names,
    modules: Names,
}

#[derive(Clone, Default)]
pub struct ScopeTable {
    scopes: Vec<ScopeData>,
    /// [tree id][slot]: the scope of that node.
    trees: Vec<Vec<Option<ScopeId>>>,
}

impl ScopeTable {
    pub fn new() -> Self {
        Self::default()
    }
    fn add(&mut self, parent: Option<ScopeId>) -> ScopeId {
        self.scopes.push(ScopeData { parent, ..Default::default() });
        ScopeId(self.scopes.len() as u32 - 1)
    }
    pub fn new_root(&mut self) -> ScopeId {
        self.add(None)
    }
    pub fn child_scope(&mut self, parent: ScopeId) -> ScopeId {
        self.add(Some(parent))
    }
    pub fn parent(&self, s: ScopeId) -> Option<ScopeId> {
        self.scopes[s.0 as usize].parent
    }
    pub fn root_of(&self, mut s: ScopeId) -> ScopeId {
        while let Some(p) = self.parent(s) {
            s = p;
        }
        s
    }
    fn lookup(&self, s: ScopeId, name: &str, names: impl Fn(&ScopeData) -> &Names) -> Option<&NodeRef> {
        let mut at = Some(s);
        while let Some(s) = at {
            let data = &self.scopes[s.0 as usize];
            if let Some(n) = names(data).get(name) {
                return Some(n);
            }
            at = data.parent;
        }
        None
    }
    pub fn lookup_variable(&self, s: ScopeId, name: &str) -> Option<&NodeRef> {
        self.lookup(s, name, |d| &d.variables)
    }
    pub fn lookup_function(&self, s: ScopeId, name: &str) -> Option<&NodeRef> {
        self.lookup(s, name, |d| &d.functions)
    }
    pub fn lookup_module(&self, s: ScopeId, name: &str) -> Option<&NodeRef> {
        self.lookup(s, name, |d| &d.modules)
    }
    pub fn define_variable(&mut self, s: ScopeId, name: impl Into<SharedString>, node: &NodeRef) {
        self.scopes[s.0 as usize].variables.insert(name.into(), node.clone());
    }
    pub fn define_function(&mut self, s: ScopeId, name: impl Into<SharedString>, node: &NodeRef) {
        self.scopes[s.0 as usize].functions.insert(name.into(), node.clone());
    }
    pub fn define_module(&mut self, s: ScopeId, name: impl Into<SharedString>, node: &NodeRef) {
        self.scopes[s.0 as usize].modules.insert(name.into(), node.clone());
    }

    /// The scope `node` sits in, if `build_scope` has seen it.
    pub fn get(&self, node: &Node) -> Option<ScopeId> {
        *self.trees.get(node.tree_id() as usize)?.get(node.slot() as usize)?
    }
    pub fn set(&mut self, node: &Node, scope: ScopeId) {
        let tree = node.tree_id() as usize;
        if tree >= self.trees.len() {
            self.trees.resize_with(tree + 1, Vec::new);
        }
        let slots = &mut self.trees[tree];
        let slot = node.slot() as usize;
        if slot >= slots.len() {
            slots.resize(slot + 1, None);
        }
        slots[slot] = Some(scope);
    }

    /// Declares every Assignment/FunctionDeclaration/ModuleDeclaration of a block before the
    /// block itself is walked: OpenSCAD's forward references.
    pub fn collect_hoisted_declarations(&mut self, nodes: &[NodeRef], scope: ScopeId) {
        for n in nodes {
            match &n.data {
                NodeData::Assignment(a) => self.define_variable(scope, a.name.name.clone(), n),
                NodeData::FunctionDeclaration(d) => self.define_function(scope, d.name.name.clone(), n),
                NodeData::ModuleDeclaration(d) => self.define_module(scope, d.name.name.clone(), n),
                _ => {}
            }
        }
    }

    fn walk<'a>(&mut self, nodes: impl IntoIterator<Item = &'a NodeRef>, scope: ScopeId) {
        for n in nodes {
            self.build_scope(n, scope);
        }
    }
    fn block(&mut self, nodes: &[NodeRef], scope: ScopeId) {
        self.collect_hoisted_declarations(nodes, scope);
        self.walk(nodes, scope);
    }
    /// A call's children get a scope of their own, if there are any.
    fn children(&mut self, nodes: &[NodeRef], parent: ScopeId) {
        if !nodes.is_empty() {
            let s = self.child_scope(parent);
            self.block(nodes, s);
        }
    }
    /// `let`: each name is declared before its own right-hand side is walked, so that sees itself.
    fn let_assignments(&mut self, list: &Assignments, scope: ScopeId) {
        for a in list {
            self.define_variable(scope, a.name.name.clone(), a.node());
            self.build_scope(a.node(), scope);
        }
    }
    /// `for`: the name is in the loop's scope, its right-hand side sees only the outer one.
    fn for_assignments(&mut self, list: &Assignments, scope: ScopeId, outer: ScopeId) {
        for a in list {
            self.define_variable(scope, a.name.name.clone(), a.node());
            self.set(a.node(), scope);
            self.build_scope(a.name.node(), scope);
            self.build_scope(&a.expr, outer);
        }
    }
    fn comments(&mut self, list: &Comments, scope: ScopeId) {
        self.walk(list.iter().map(Typed::node), scope);
    }
    fn parameters(&mut self, list: &Parameters, scope: ScopeId) {
        for p in list {
            self.define_variable(scope, p.name.name.clone(), p.node());
            self.build_scope(p.node(), scope);
        }
    }

    /// Records the scope of `node` and everything under it, making child scopes as it goes.
    pub fn build_scope(&mut self, node: &NodeRef, parent: ScopeId) {
        use NodeData as D;
        self.set(node, parent);
        match &node.data {
            D::CommentLine(_) | D::BlankLine | D::CommentSpan(_) | D::Identifier(_) | D::StringLiteral(_)
            | D::NumberLiteral(_) | D::BooleanLiteral(_) | D::UndefinedLiteral | D::Reference(_)
            | D::FileStatement(_) => {}
            D::CommentedExpr(n) => {
                self.walk(n.leading_comments.iter().chain(&n.trailing_comments), parent);
                self.build_scope(&n.expr, parent);
            }
            D::RangeLiteral(n) => self.walk([&n.start, &n.end, &n.step], parent),
            D::ParameterDeclaration(n) => {
                self.comments(&n.leading_comments, parent);
                self.build_scope(n.name.node(), parent);
                self.comments(&n.trailing_comments, parent);
                if let Some(d) = &n.default_value {
                    // A default belongs to the scope around the declaration, not the body's.
                    self.build_scope(d, self.parent(parent).unwrap_or(parent));
                }
            }
            D::PositionalArgument(n) => self.build_scope(&n.expr, parent),
            D::NamedArgument(n) => self.walk([n.name.node(), &n.expr], parent),
            D::Assignment(n) => self.walk([n.name.node(), &n.expr], parent),
            D::LetOp(n) => {
                let s = self.child_scope(parent);
                self.let_assignments(&n.assignments, s);
                self.build_scope(&n.body, s);
            }
            D::ArgsBody(n) => self.walk(n.arguments.iter().chain([&n.body]), parent),
            D::FunctionLiteral(n) => {
                let s = self.child_scope(parent);
                self.parameters(&n.parameters, s);
                self.build_scope(&n.body, s);
            }
            D::ModuleLiteral(n) => self.build_scope(n.decl.node(), parent),
            D::UnaryOp(n) => self.build_scope(&n.expr, parent),
            D::BinaryOp(n) => self.walk([&n.left, &n.right], parent),
            D::TernaryOp(n) => self.walk([&n.condition, &n.true_expr, &n.false_expr], parent),
            D::PrimaryCall(n) => self.walk([&n.left].into_iter().chain(&n.arguments), parent),
            D::PrimaryIndex(n) => self.walk([&n.left, &n.index], parent),
            D::PrimaryMember(n) => self.walk([&n.left, n.member.node()], parent),
            D::RenderExpression(n) => {
                self.walk(&n.arguments, parent);
                self.children(&n.children, parent);
            }
            D::ListCompLet(n) => {
                let s = self.child_scope(parent);
                if node.kind() == NodeKind::ListCompFor {
                    self.for_assignments(&n.assignments, s, parent);
                } else {
                    self.let_assignments(&n.assignments, s);
                }
                self.build_scope(&n.body, s);
            }
            D::ListCompEach(n) => self.build_scope(&n.body, parent),
            D::ListCompCFor(n) => {
                // Unlike a plain for, an init sees the ones before it.
                let s = self.child_scope(parent);
                self.let_assignments(&n.inits, s);
                self.build_scope(&n.condition, s);
                self.walk(n.incrs.iter().map(Typed::node), s);
                self.build_scope(&n.body, s);
            }
            D::ListCompIf(n) => self.walk([&n.condition, &n.true_expr], parent),
            D::ListCompIfElse(n) => self.walk([&n.condition, &n.true_expr, &n.false_expr], parent),
            D::ListComprehension(n) => self.walk(&n.elements, parent),
            D::ModularCall(n) => {
                self.walk(n.receiver.iter().chain([n.name.node()]).chain(&n.arguments), parent);
                self.children(&n.children, parent);
            }
            D::ModularFor(n) => {
                let s = self.child_scope(parent);
                if node.kind() == NodeKind::ModularLet {
                    self.let_assignments(&n.assignments, s);
                } else {
                    self.for_assignments(&n.assignments, s, parent);
                }
                self.block(&n.body, s);
            }
            D::ModularArgs(n) => {
                self.walk(&n.arguments, parent);
                self.children(&n.children, parent);
            }
            D::ModularIf(n) => {
                self.build_scope(&n.condition, parent);
                let s = self.child_scope(parent);
                self.block(&n.true_branch, s);
            }
            D::ModularIfElse(n) => {
                self.build_scope(&n.condition, parent);
                for branch in [&n.true_branch, &n.false_branch] {
                    let s = self.child_scope(parent);
                    self.block(branch, s);
                }
            }
            D::Modifier(n) => self.build_scope(&n.child, parent),
            D::ModuleDeclaration(n) => {
                self.comments(&n.pre_name_comments, parent);
                self.build_scope(n.name.node(), parent);
                self.comments(&n.post_name_comments, parent);
                let s = self.child_scope(parent);
                self.parameters(&n.parameters, s);
                self.comments(&n.post_params_comments, s);
                self.block(&n.children, s);
            }
            D::FunctionDeclaration(n) => {
                self.comments(&n.pre_name_comments, parent);
                self.build_scope(n.name.node(), parent);
                self.comments(&n.post_name_comments, parent);
                let s = self.child_scope(parent);
                self.parameters(&n.parameters, s);
                self.comments(&n.post_params_comments, s);
                self.build_scope(&n.expr, s);
            }
        }
    }
}

/// One scope together with the finished table it is in.
#[derive(Clone)]
pub struct Scope {
    pub table: Arc<ScopeTable>,
    pub id: ScopeId,
}

impl Scope {
    fn at(&self, id: ScopeId) -> Scope {
        Scope { table: self.table.clone(), id }
    }
    pub fn parent(&self) -> Option<Scope> {
        self.table.parent(self.id).map(|p| self.at(p))
    }
    pub fn lookup_variable(&self, name: &str) -> Option<&NodeRef> {
        self.table.lookup_variable(self.id, name)
    }
    pub fn lookup_function(&self, name: &str) -> Option<&NodeRef> {
        self.table.lookup_function(self.id, name)
    }
    pub fn lookup_module(&self, name: &str) -> Option<&NodeRef> {
        self.table.lookup_module(self.id, name)
    }
    /// The scope recorded for `node`. Any scope of the table will do to ask it.
    pub fn scope_of(&self, node: &Node) -> Option<Scope> {
        self.table.get(node).map(|s| self.at(s))
    }
}
impl PartialEq for Scope {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.table, &o.table) && self.id == o.id
    }
}
impl std::fmt::Debug for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.id.fmt(f)
    }
}

/// Builds the scope tree of a parsed program and returns its root.
pub fn build_scopes(ast: &[NodeRef]) -> Scope {
    let mut table = ScopeTable::new();
    let id = build_scopes_into(ast, &mut table);
    Scope { table: Arc::new(table), id }
}

/// The same, into a table the caller owns: several files read back through one evaluation need
/// all their nodes in one table.
pub fn build_scopes_into(ast: &[NodeRef], table: &mut ScopeTable) -> ScopeId {
    let root = table.new_root();
    table.block(ast, root);
    root
}
