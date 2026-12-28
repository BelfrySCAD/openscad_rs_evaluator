//! Calls of the script's own functions and modules, and children().

use crate::call_args::*;
use crate::debug_profile::ProfileHandle;
use crate::dispatch::{resolve_fn, ResolveFn};
use crate::eval_context::{CtxOverrides, EvalContext};
use crate::eval_error::*;
use crate::evaluator::{function_reference, module_reference, Evaluator};
use crate::function_builtins as fb;
use crate::scope_trail::{DynEntry, TrailView};
use crate::value::*;
use crate::vm::{run_function, run_module_body, VmFrame};
use openscad_rs_parser::*;
use std::rc::Rc;
use std::sync::Arc;

/// How deep calls may nest through native code.
const MAX_NATIVE_CALL_DEPTH: usize = 30;
pub const MAX_MODULE_CALL_DEPTH: usize = 16384;
/// How many tail calls one call may turn into.
const MAX_TAIL_CALLS: u32 = 1_000_000;

/// What to put back when a call ends.
pub struct UserCallHandle {
    profile: Option<ProfileHandle>,
    prev_ctx: Option<EvalContext>,
    kind: FrameKind,
    counted: bool,
}

/// What children() runs, and in which context.
pub struct ChildrenForward {
    pub ctx: EvalContext,
    pub nodes: NodeList,
    pub separate: bool,
    /// Which of the children, not counting assignments and declarations.
    pub picked: Vec<usize>,
}

pub fn is_declaration(n: &Node) -> bool {
    matches!(n.kind(), NodeKind::ModuleDeclaration | NodeKind::FunctionDeclaration)
}
/// Whether children() counts the statement.
pub fn is_geometry_statement(n: &Node) -> bool {
    n.kind() != NodeKind::Assignment && !is_declaration(n)
}

/// Whether a function or module declaration sits in a module.
pub fn declared_in_module(decl: &Node, scopes: &ScopeTable) -> bool {
    scopes.get(decl).is_some_and(|s| scopes.parent(s).is_some())
}
/// A reference to a function or module declared in a module keeps the variables visible in `ctx`,
/// as a literal written there would.
pub(crate) fn bind_reference(v: Value, ctx: &EvalContext) -> Value {
    let Value::Closure(c) = &v else { return v };
    let nested = c.decl.as_ref().or(c.module_decl.as_ref()).is_some_and(|d| declared_in_module(d, &ctx.scopes.borrow()));
    if !nested {
        return v;
    }
    Value::Closure(Rc::new(Closure { captured_let: Some(ctx.let_.open_child(false)), ..(**c).clone() }))
}

/// Whether the call is children() with a `separate` argument.
pub fn is_separating_children_call(stmt: &Node) -> bool {
    let Some(call) = stmt.cast::<ModularCall>() else { return false };
    call.receiver.is_none()
        && call.name.name == *"children"
        && (call.arguments.iter().any(|a| arg_name(a).is_some_and(|n| *n == *"separate"))
            || call.arguments.iter().filter(|a| arg_name(a).is_none()).count() >= 2)
}

/// `children(index);` in the place of `origin`.
fn children_index_call(origin: &NodeRef, index: usize) -> NodeRef {
    let at = || origin.position.clone();
    let node = |kind, data: NodeData| Node::new(kind, at(), data);
    let number = node(NodeKind::NumberLiteral, NumberLiteral { val: index as f64 }.into());
    let arg = node(NodeKind::PositionalArgument, PositionalArgument { expr: number }.into());
    let name = node(NodeKind::Identifier, Identifier { name: "children".into() }.into());
    let call = ModularCall { name: Typed::new(name), arguments: vec![arg], children: vec![], receiver: None };
    node(NodeKind::ModularCall, call.into())
}

impl Evaluator {
    // --- binding ---

    /// Which parameter the next value goes to, if any, and OpenSCAD's warning about it.
    fn bind_one(
        params: &[Typed<ParameterDeclaration>],
        state: &mut Binding,
        name: Option<&SharedString>,
    ) -> (Option<SharedString>, Option<String>) {
        if let Some(name) = name {
            let w = state.tracker.named(name, declares_param(params, name));
            return (Some(name.clone()), w.message(name));
        }
        while state.next < params.len() && state.bound.has(&params[state.next].name.name) {
            state.next += 1;
        }
        let to = params.get(state.next).map(|p| p.name.name.clone());
        state.next += 1;
        if let Some(p) = &to {
            state.tracker.positional(p);
            return (to, None);
        }
        let first = !std::mem::replace(&mut state.warned_extra, true);
        (None, first.then(|| TOO_MANY_POSITIONAL.into()))
    }
    /// The arguments of a call, evaluated and bound. All are evaluated, even one too many, before
    /// any is warned about.
    pub fn bind_args(
        &mut self,
        params: &[Typed<ParameterDeclaration>],
        arguments: &[NodeRef],
        ctx: &EvalContext,
    ) -> EvalResult<BoundArgs> {
        let mut state = Binding::default();
        let mut warnings = vec![];
        for a in arguments {
            let (to, warning) = Self::bind_one(params, &mut state, arg_name(a));
            warnings.extend(warning.map(|w| (w, a)));
            let v = self.eval_expr(arg_expr(a), ctx)?;
            if let Some(name) = to {
                state.bound.set(&name, v);
            }
        }
        for (w, a) in warnings {
            self.warn(&w, Some(&a.position));
        }
        Ok(state.bound)
    }
    pub fn bind_values(
        &mut self,
        params: &[Typed<ParameterDeclaration>],
        args: Vec<NamedValue>,
        pos: Option<&Position>,
    ) -> BoundArgs {
        let mut state = Binding::default();
        for (name, v) in args {
            let (to, warning) = Self::bind_one(params, &mut state, name.as_ref());
            if let Some(w) = warning {
                self.warn(&w, pos);
            }
            if let Some(name) = to {
                state.bound.set(&name, v);
            }
        }
        state.bound
    }

    // --- contexts ---

    /// The context of the body of `decl`. A declaration within a running one sees that one's
    /// variables; the second result says so.
    pub(crate) fn call_ctx_for(
        &self,
        decl: &NodeRef,
        ctx: &EvalContext,
        captured: Option<&TrailView<Value>>,
        mut o: CtxOverrides,
    ) -> (EvalContext, bool) {
        let (scope, top_level) = {
            let scopes = ctx.scopes.borrow();
            let s = scopes.get(decl);
            (s, s.is_some_and(|s| scopes.parent(s).is_none()))
        };
        o.scope = scope.or(ctx.scope);
        if let Some(captured) = captured {
            return (ctx.call_ctx_from_captured_let(captured, o), false);
        }
        let p = &decl.position;
        let encloses = |(d, _): &(NodeRef, usize)| {
            let q = &d.position;
            (q.start_offset, q.end_offset) != (p.start_offset, p.end_offset)
                && q.start_offset <= p.start_offset
                && p.end_offset <= q.end_offset
                && q.origin == p.origin
        };
        if !top_level && self.active_decls.iter().any(encloses) {
            return (ctx.child_ctx(o), true);
        }
        (ctx.call_ctx(o), false)
    }
    /// `None` when the body must see the variables of a running call, so that call must go on.
    pub(crate) fn isolated_call_ctx(
        &self,
        decl: &NodeRef,
        ctx: &EvalContext,
        captured: Option<&TrailView<Value>>,
    ) -> Option<EvalContext> {
        let (c, shares) = self.call_ctx_for(decl, ctx, captured, CtxOverrides::default());
        (!shares).then_some(c)
    }
    /// The context of a module's body: its parameters, $children and $parent_modules.
    pub(crate) fn module_ctx(
        &mut self,
        decl: &NodeRef,
        children: &[NodeRef],
        ctx: &EvalContext,
        bound: BoundArgs,
        captured: Option<&TrailView<Value>>,
    ) -> EvalResult<EvalContext> {
        let children = Rc::new(self.expand_child_statements(children, ctx)?);
        let count = children.iter().filter(|c| is_geometry_statement(c)).count();
        let o = CtxOverrides {
            children_nodes: Some(children),
            children_caller_ctx: Some(Rc::new(ctx.clone())),
            ..Default::default()
        };
        let mut inner = self.call_ctx_for(decl, ctx, captured, o).0;
        inner.via_children = ctx.via_children;
        inner.dyn_.set("$children", Value::Num(count as f64));
        let set = |name: &SharedString, v: Value| {
            if name.starts_with('$') { inner.dyn_.set(name, v) } else { inner.let_.set(name, v) }
        };
        for (name, v) in &bound.0 {
            set(name, v.clone());
        }
        // A default sees the caller's $-variables, but no variables and no other parameters.
        let mut default_ctx = None;
        for p in &decl.as_::<ModuleDeclaration>().parameters {
            let name = &p.name.name;
            if bound.has(name) {
                continue;
            }
            let Some(default) = &p.default_value else {
                set(name, Value::Undef);
                continue;
            };
            let c = default_ctx.get_or_insert_with(|| EvalContext {
                dyn_: ctx.dyn_.clone(),
                let_: inner.let_.open_child(true),
                dyn_positions: ctx.dyn_positions.clone(),
                via_children: false,
                ..inner.clone()
            });
            let v = self.eval_expr(default, c)?;
            set(name, v);
        }
        inner.dyn_.set("$parent_modules", Value::Num((self.module_call_depth + 1) as f64));
        Ok(inner)
    }

    // --- entering and leaving ---

    fn enter_decl(&mut self, decl: &NodeRef) {
        match self.active_decls.iter_mut().rev().find(|(d, _)| Arc::ptr_eq(d, decl)) {
            Some((_, n)) => *n += 1,
            None => self.active_decls.push((decl.clone(), 1)),
        }
    }
    fn exit_decl(&mut self, decl: &NodeRef) {
        let i = self.active_decls.iter().rposition(|(d, _)| Arc::ptr_eq(d, decl)).expect("it was entered");
        self.active_decls[i].1 -= 1;
        if self.active_decls[i].1 == 0 {
            self.active_decls.remove(i);
        }
    }
    /// `counted`: the call nests native code, of which there may be only so much.
    pub(crate) fn enter_user_call(
        &mut self,
        name: &SharedString,
        decl: &NodeRef,
        ctx: &mut EvalContext,
        call: Option<&NodeRef>,
        counted: bool,
        kind: FrameKind,
    ) -> EvalResult<UserCallHandle> {
        let is_module = kind == FrameKind::Module;
        if (counted && self.native_call_depth >= MAX_NATIVE_CALL_DEPTH)
            || (is_module && self.module_call_depth >= MAX_MODULE_CALL_DEPTH)
        {
            let what = if is_module { "module" } else { "function" };
            return Err(self.error(&format!("Recursion detected calling {what} '{name}'"), decl));
        }
        self.cover_hit(decl);
        self.native_call_depth += counted as usize;
        let via_children = std::mem::take(&mut ctx.via_children);
        let site = match (is_module, via_children) {
            (true, true) => "child",
            (true, false) => "module",
            _ => "function",
        };
        let profile = self.profile_enter(site, name, call, decl);
        self.call_stack.push(CallStackFrame {
            kind,
            name: name.clone(),
            call: call.cloned(),
            decl: decl.clone(),
            body_ctx: self.hooked().then(|| ctx.clone()),
        });
        self.module_call_depth += is_module as usize;
        self.enter_decl(decl);
        let mut prev_ctx = None;
        if self.hooked() {
            prev_ctx = self.last_ctx.replace(ctx.clone());
        }
        Ok(UserCallHandle { profile, prev_ctx, kind, counted })
    }
    /// The call returned a value.
    pub(crate) fn exit_user_call_with(&mut self, name: &str, h: UserCallHandle, result: &Value) {
        if let Some(hook) = self.hooks.on_return.clone() {
            hook(name, result, self.call_stack.len());
        }
        self.exit_user_call(h);
    }
    pub(crate) fn exit_user_call(&mut self, h: UserCallHandle) {
        let frame = self.call_stack.pop().expect("a running call");
        self.exit_decl(&frame.decl);
        self.module_call_depth -= (h.kind == FrameKind::Module) as usize;
        self.native_call_depth -= h.counted as usize;
        if let Some(p) = h.profile {
            self.profile_exit(p);
        }
        self.last_ctx = h.prev_ctx;
    }
    /// The running call becomes a call of `decl`.
    pub(crate) fn record_tail_call(
        &mut self,
        name: &SharedString,
        decl: &NodeRef,
        call: &NodeRef,
        hops: &mut u32,
    ) -> EvalResult<()> {
        *hops += 1;
        if *hops > MAX_TAIL_CALLS {
            return Err(self.error(&format!("Recursion detected calling function '{name}'"), decl));
        }
        let old = self.call_stack.last().expect("a running call").decl.clone();
        if !Arc::ptr_eq(&old, decl) {
            self.exit_decl(&old);
            self.enter_decl(decl);
        }
        self.cover_hit(decl);
        let frame = self.call_stack.last_mut().unwrap();
        frame.name = name.clone();
        frame.decl = decl.clone();
        frame.call = Some(call.clone());
        self.profile_tail_call("function", name, call, decl);
        Ok(())
    }
    pub(crate) fn acquire_frame(&mut self) -> Box<VmFrame> {
        self.vm_frame_pool.pop().unwrap_or_default()
    }

    // --- calling ---

    /// Calls a FunctionDeclaration or FunctionLiteral from native code.
    fn call_function(
        &mut self,
        name: &SharedString,
        decl: &NodeRef,
        captured: Option<&TrailView<Value>>,
        bound: BoundArgs,
        ctx: &EvalContext,
        call: &NodeRef,
    ) -> EvalResult<Value> {
        let mut inner = self.call_ctx_for(decl, ctx, captured, CtxOverrides::default()).0;
        let chunk = match decl.kind() {
            NodeKind::FunctionLiteral => self.literal_chunk(decl)?,
            _ => self.decl_chunk(decl),
        };
        let h = self.enter_user_call(name, decl, &mut inner, Some(call), true, FrameKind::Function)?;
        match run_function(self, chunk, bound, &inner, ctx) {
            Ok(v) => {
                self.exit_user_call_with(name, h, &v);
                Ok(v)
            }
            Err(e) => {
                self.exit_user_call(h);
                Err(e)
            }
        }
    }
    /// Calls any function value.
    pub fn call_closure(
        &mut self,
        c: &Closure,
        args: Vec<NamedValue>,
        ctx: &EvalContext,
        call: &NodeRef,
    ) -> EvalResult<Value> {
        let pos = Some(&call.position);
        if c.is_module() {
            self.warn("A module cannot be called as a function; call it as a statement", pos);
            return Ok(Value::Undef);
        }
        if let Some(node) = &c.node {
            let bound = self.bind_values(&node.as_::<FunctionLiteral>().parameters, args, pos);
            return self.call_function(&"<function literal>".into(), node, c.captured_let.as_ref(), bound, ctx, call);
        }
        if let Some(decl) = &c.decl {
            let f = decl.as_::<FunctionDeclaration>();
            let bound = self.bind_values(&f.parameters, args, pos);
            return self.call_function(&f.name.name, decl, c.captured_let.as_ref(), bound, ctx, call);
        }
        match &*c.builtin {
            "object" => return Ok(fb::merge_object_args(self, &args, pos)),
            "render_module" => return self.eval_render_module(args, ctx, call, c.scope),
            "function_ref" => return Ok(self.eval_function_ref(&args, ctx, call, c.scope)),
            "module_ref" => return Ok(self.eval_module_ref(&args, ctx, call, c.scope)),
            _ => {}
        }
        let mut call_args = CallArgs::default();
        for (name, v) in args {
            match name {
                Some(n) => call_args.set_named(&n, v),
                None => call_args.positional.push((call_args.positional.len(), v)),
            }
        }
        if c.builtin == *"fragments" {
            return Ok(fb::builtin_fragments(self, &call_args, ctx, call));
        }
        fb::eval_builtin(self, &c.builtin, &call_args, call)
    }
    /// Runs a module's body, from native code.
    pub(crate) fn run_user_module(
        &mut self,
        decl: &NodeRef,
        ctx: &mut EvalContext,
        call: &NodeRef,
        name: &SharedString,
    ) -> EvalResult<()> {
        let chunk = self.decl_chunk(decl);
        let h = self.enter_user_call(name, decl, ctx, Some(call), true, FrameKind::Module)?;
        let r = run_module_body(self, chunk, ctx);
        self.exit_user_call(h);
        r
    }

    /// function_ref("name"); `scope`: where to look, when that is not where the call is.
    pub(crate) fn eval_function_ref(
        &mut self,
        args: &[NamedValue],
        ctx: &EvalContext,
        node: &NodeRef,
        scope: Option<ScopeId>,
    ) -> Value {
        let pos = Some(&node.position);
        let [(None, Value::Str(name))] = args else {
            self.warn("function_ref() takes one argument, a function's name as a string", pos);
            return Value::Undef;
        };
        let found = function_reference(name, scope.or(ctx.scope), &ctx.scopes.borrow());
        if found.is_none() {
            self.warn(&format!("function_ref(): no function named '{name}'"), pos);
        }
        found.map_or(Value::Undef, |f| bind_reference(Value::Closure(f), ctx))
    }
    pub(crate) fn eval_module_ref(
        &mut self,
        args: &[NamedValue],
        ctx: &EvalContext,
        node: &NodeRef,
        scope: Option<ScopeId>,
    ) -> Value {
        let pos = Some(&node.position);
        let [(None, Value::Str(name))] = args else {
            self.warn("module_ref() takes one argument, a module's name as a string", pos);
            return Value::Undef;
        };
        let found = module_reference(name, scope.or(ctx.scope), &ctx.scopes.borrow());
        if found.is_none() {
            self.warn(&format!("module_ref(): no module named '{name}'"), pos);
        }
        found.map_or(Value::Undef, |f| bind_reference(Value::Closure(f), ctx))
    }
    /// parent_module(idx): 0 is the running module.
    pub(crate) fn parent_module_name(&self, idx: i32) -> Value {
        let mut modules = self.call_stack.iter().rev().filter(|f| f.kind == FrameKind::Module);
        let found = usize::try_from(idx).ok().and_then(|i| modules.nth(i));
        found.map_or(Value::Undef, |f| Value::Str(f.name.clone()))
    }

    /// Calls a builtin module that a variable holds.
    pub(crate) fn call_builtin_value(&mut self, name: &SharedString, call: &Call, ctx: &EvalContext) -> EvalResult<()> {
        let f = resolve_fn(name).expect("a builtin module");
        self.call_name_overrides.push((call.node().clone(), name.clone()));
        let r = self.call_builtin_module(f as ResolveFn, name, call, ctx);
        self.call_name_overrides.pop();
        r
    }
    /// The name of the module called, which for a variable is that of the builtin it holds.
    pub fn call_name(&self, call: &Call) -> SharedString {
        let held = self.call_name_overrides.iter().rev().find(|(n, _)| Arc::ptr_eq(n, call.node()));
        held.map_or_else(|| call.name.name.clone(), |(_, name)| name.clone())
    }

    // --- children() ---

    /// `None`: there is nothing to run.
    pub(crate) fn prepare_children(
        &mut self,
        args: &CallArgs,
        ctx: &EvalContext,
        pos: Option<&Position>,
    ) -> EvalResult<Option<ChildrenForward>> {
        let has_index = args.find_positional(0).is_some() || args.find_named("index").is_some();
        let index = args.get(0, "index");
        let separate = truthy(&args.get_or(1, "separate", false));
        if ctx.children_nodes.is_empty() && !has_index {
            return Ok(None);
        }
        let Some(caller) = ctx.children_caller_ctx.clone() else { return Ok(None) };
        let mut inner = caller.child_ctx(CtxOverrides::default());
        inner.via_children = true;
        let passes = |k: &str| k.starts_with('$') && k != "$children" && k != "$parent_modules";
        // Every context of a run has the same storage of $-variables.
        let merge = |src: &DynEntry, dst: Option<&DynEntry>| DynEntry {
            value: src.value.clone(),
            explicit: dst.is_some_and(|d| d.explicit),
        };
        ctx.dyn_.0.copy_visible_to(&inner.dyn_.0, passes, merge);
        for (k, v) in ctx.let_.dollar_items() {
            inner.let_.set(&k, v);
        }
        let geometry: Vec<&NodeRef> = ctx.children_nodes.iter().filter(|c| is_geometry_statement(c)).collect();
        if !has_index {
            let picked = (0..geometry.len()).collect();
            return Ok(Some(ChildrenForward { ctx: inner, nodes: (*ctx.children_nodes).clone(), separate, picked }));
        }
        let wanted: Vec<Value> = match &index {
            Value::Num(_) => vec![index.clone()],
            Value::List(_) | Value::Range(_) => {
                let mut too_many = None;
                let values = expand_iterable(&index, |n| too_many = Some(n));
                if let Some(n) = too_many {
                    self.warn(&format!("Bad range parameter for children: too many elements ({n})"), pos);
                    return Ok(None);
                }
                values.iter().collect()
            }
            _ => {
                let text = fmt_value(&index);
                self.warn(
                    &format!("Bad parameter type ({text}) for children, only accept: empty, number, vector, range"),
                    pos,
                );
                return Ok(None);
            }
        };
        let (mut nodes, mut picked) = (vec![], vec![]);
        for v in &wanted {
            let Value::Num(d) = v else {
                let text = v.as_str().map_or_else(|| fmt_value(v), |s| s.to_string());
                self.warn(
                    &format!("Bad parameter type ({text}) for children, only accept: empty, number, vector, range."),
                    pos,
                );
                continue;
            };
            let i = usize::try_from(*d as i64).ok().filter(|i| *i < geometry.len());
            let Some(i) = i else {
                let (v, n) = (fmt_value(v), geometry.len());
                self.warn(&format!("Children index ({v}) out of bounds ({n} children)"), pos);
                continue;
            };
            nodes.push(geometry[i].clone());
            picked.push(i);
        }
        if nodes.is_empty() {
            return Ok(None);
        }
        let assigned = |c: &&NodeRef| c.kind() == NodeKind::Assignment;
        let assignments: NodeList = ctx.children_nodes.iter().filter(assigned).cloned().collect();
        self.eval_children(&assignments, &inner)?;
        Ok(Some(ChildrenForward { ctx: inner, nodes, separate, picked }))
    }
    /// The statements of a block, with each `children(separate=true)` made one call per child.
    pub fn expand_child_statements(&mut self, block: &[NodeRef], ctx: &EvalContext) -> EvalResult<NodeList> {
        let mut out = Vec::with_capacity(block.len());
        for stmt in block {
            if !is_separating_children_call(stmt) {
                out.push(stmt.clone());
                continue;
            }
            let (args, inner) = resolve_call_args(self, &Call::new(stmt.clone()), ctx)?;
            match self.prepare_children(&args, &inner, Some(&stmt.position))? {
                Some(f) if !f.separate => out.push(stmt.clone()),
                Some(f) => out.extend(f.picked.iter().map(|i| children_index_call(stmt, *i))),
                None => {}
            }
        }
        Ok(out)
    }
}

#[derive(Default)]
struct Binding {
    bound: BoundArgs,
    tracker: ArgWarningTracker,
    next: usize,
    warned_extra: bool,
}
