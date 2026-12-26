//! What an expression or statement is evaluated against.

use crate::scope_trail::{DynView, TrailView};
use crate::value::Value;
use openscad_rs_parser::{Node, NodeList, NodeRef, Scope, ScopeId, ScopeTable};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub type Color = [f64; 4];

/// Every node's lexical scope, for one run. It grows when the script imports a library.
pub type ScopeCell = Rc<RefCell<Arc<ScopeTable>>>;

/// Copying one shares its bindings: an assignment made through either is seen by both.
#[derive(Clone)]
pub struct EvalContext {
    pub scope: Option<ScopeId>,
    pub scopes: ScopeCell,
    /// The $-variables, which reach from a caller into what it calls.
    pub dyn_: DynView,
    pub let_: TrailView<Value>,
    /// Where each $-variable of this scope was assigned.
    pub dyn_positions: TrailView<NodeRef>,
    pub color: Option<Color>,
    /// The children the running module was called with, and the context they belong to.
    pub children_nodes: Rc<NodeList>,
    pub children_caller_ctx: Option<Rc<EvalContext>>,
    /// Inside statements that children() forwarded: a module called here is profiled as a "child".
    pub via_children: bool,
}

/// What a derived context is given of its own; the rest it takes from the one it derives from.
#[derive(Default)]
pub struct CtxOverrides {
    pub scope: Option<ScopeId>,
    pub color: Option<Color>,
    pub children_nodes: Option<Rc<NodeList>>,
    pub children_caller_ctx: Option<Rc<EvalContext>>,
}
thread_local! {
    /// Saves making one for each call. No tree node or value holds it, so it stays on its thread.
    static NO_CHILDREN: Rc<NodeList> = Rc::default();
}
impl From<Option<ScopeId>> for CtxOverrides {
    fn from(scope: Option<ScopeId>) -> Self {
        CtxOverrides { scope, ..Default::default() }
    }
}

impl EvalContext {
    /// The context of a run: OpenSCAD's own $-variables and nothing else.
    pub fn make_root(scope: &Scope) -> EvalContext {
        let ctx = EvalContext {
            scope: Some(scope.id),
            scopes: Rc::new(RefCell::new(scope.table.clone())),
            dyn_: DynView::make_root(),
            let_: TrailView::make_root(),
            dyn_positions: TrailView::make_root(),
            color: None,
            children_nodes: Rc::default(),
            children_caller_ctx: None,
            via_children: false,
        };
        // No $parent_modules: OpenSCAD leaves it unset at the top level.
        for (name, v) in [("$fn", 0.0), ("$fa", 12.0), ("$fs", 2.0), ("$t", 0.0)] {
            ctx.dyn_.set(name, Value::Num(v));
        }
        // Always false: every render here is a full one. But it must exist, or `$preview ? a : b`
        // would warn.
        ctx.dyn_.set("$preview", Value::Bool(false));
        // Says supported_feature() can be called. An implementation that has it sets this, so a
        // script can ask `!is_undef($_SUPPORTED_FEATURE) && supported_feature("x")` anywhere.
        ctx.dyn_.set("$_SUPPORTED_FEATURE", Value::Bool(true));
        // Present only here, so a script can tell which evaluator runs it. Shaped like version().
        ctx.dyn_.set("$_BELFRYSCAD", Value::nums(crate::VERSION.map(f64::from)));
        ctx
    }

    pub fn scope_of(&self, node: &Node) -> Option<ScopeId> {
        self.scopes.borrow().get(node)
    }

    /// The same context for a statement of another scope: one block, one set of bindings.
    pub fn with_scope(&self, scope: Option<ScopeId>) -> EvalContext {
        EvalContext { scope, ..self.clone() }
    }

    fn derive(&self, let_: TrailView<Value>, o: CtxOverrides) -> EvalContext {
        EvalContext {
            scope: o.scope.or(self.scope),
            scopes: self.scopes.clone(),
            dyn_: self.dyn_.open_child(),
            let_,
            dyn_positions: self.dyn_positions.open_child(true),
            color: o.color.or(self.color),
            children_nodes: o.children_nodes.unwrap_or_else(|| NO_CHILDREN.with(Rc::clone)),
            children_caller_ctx: o.children_caller_ctx,
            via_children: false,
        }
    }

    /// A scope inside this one. It sees everything here, and what is not given is inherited,
    /// the children included.
    pub fn child_ctx(&self, mut o: CtxOverrides) -> EvalContext {
        o.children_nodes.get_or_insert_with(|| self.children_nodes.clone());
        o.children_caller_ctx = o.children_caller_ctx.or_else(|| self.children_caller_ctx.clone());
        EvalContext { via_children: self.via_children, ..self.derive(self.let_.open_child(false), o) }
    }

    /// The body of a call: the caller's $-variables, but none of its others, nor its children.
    pub fn call_ctx(&self, o: CtxOverrides) -> EvalContext {
        self.derive(self.let_.open_child(true), o)
    }

    /// The body of a call to a closure that has outlived its maker: it sees what it captured,
    /// and the $-variables of whoever calls it.
    pub fn call_ctx_from_captured_let(&self, captured: &TrailView<Value>, o: CtxOverrides) -> EvalContext {
        self.derive(captured.open_child(false), o)
    }

    /// A let(): its own bindings, $-variables too, end with it.
    pub fn let_child_ctx(&self) -> EvalContext {
        EvalContext {
            dyn_: self.dyn_.open_child(),
            let_: self.let_.open_child(false),
            dyn_positions: self.dyn_positions.open_child(false),
            ..self.clone()
        }
    }
}
