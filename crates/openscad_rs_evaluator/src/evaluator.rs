//! One run of a script: its state, and evaluating names, operators and members.

use crate::bytecode::{assert_arguments, AssertLayout, CompiledChunk};
use crate::call_args::{arg_expr, arg_name, CallArgs, NamedValue};
use crate::colored_body::{ColoredBody, Rgba};
use crate::coverage::{CoverageRecorder, CoverageResult};
use crate::csg_node::CsgRef;
use crate::debug_hooks::*;
use crate::debug_profile::Profiler;
use crate::eval_context::{CtxOverrides, EvalContext, ScopeCell};
use crate::eval_error::*;
use crate::eval_use::UsedFileGlobals;
use crate::font_provider::{FontProvider, SystemFontProvider};
use crate::format_closure::format_expression;
use crate::manifold_cache::ManifoldCache;
use crate::profile::ProfileResult;
use crate::reassign::merge_reassignments;
use crate::scope_trail::TrailView;
use crate::utf8::utf8_char_at;
use crate::value::*;
use crate::vm::{run_expr_chunk, run_module_body, VmFrame};
use openscad_rs_parser::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Nodes are kept alive by whatever is keyed by them, so an address is never used twice.
pub type NodeKey = *const Node;
pub fn key(n: &NodeRef) -> NodeKey {
    Arc::as_ptr(n)
}
/// Something kept for each list of statements. The key is the first statement and the length; lists
/// that share it, as `children([0,1])` and `children([0,2])` do, are told apart by the whole list.
struct ListCache<T>(FxHashMap<(NodeKey, usize), Vec<(NodeList, T)>>);
impl<T> Default for ListCache<T> {
    fn default() -> Self {
        ListCache(FxHashMap::default())
    }
}
impl<T: Clone> ListCache<T> {
    fn get(&self, list: &[NodeRef]) -> Option<T> {
        let same = |l: &NodeList| l.iter().zip(list).all(|(a, b)| Arc::ptr_eq(a, b));
        self.0.get(&(key(&list[0]), list.len()))?.iter().find(|(l, _)| same(l)).map(|(_, v)| v.clone())
    }
    fn insert(&mut self, list: &[NodeRef], v: T) {
        self.0.entry((key(&list[0]), list.len())).or_default().push((list.to_vec(), v));
    }
}

/// One call site on the way to a piece of geometry.
#[derive(Clone)]
pub struct CallChainEntry {
    pub site: NodeRef,
    /// The next one out.
    pub parent: Option<u32>,
    pub is_module: bool,
}

/// Which of an object's members a name may mean.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemberUse {
    Value,
    Function,
    Module,
}

/// What an evaluator is made with; everything is optional.
#[derive(Clone, Default)]
pub struct EvalOptions {
    pub echo: Option<EchoFn>,
    pub fonts: Option<Rc<dyn FontProvider>>,
    pub cache: Option<Arc<ManifoldCache>>,
    pub hooks: DebugHooks,
    pub profiling: bool,
    pub coverage: bool,
}

#[derive(Default)]
pub struct Evaluator {
    pub(crate) echo_fn: Option<EchoFn>,
    fonts: Option<Rc<dyn FontProvider>>,
    pub(crate) cache: Option<Arc<ManifoldCache>>,
    pub(crate) hooks: DebugHooks,
    pub(crate) coverage: bool,
    /// Counts rands() calls: geometry made with one is not cached.
    pub rands_calls: u64,

    // What the last evaluate() left.
    pub profile_result: Option<ProfileResult>,
    pub coverage_result: Option<CoverageResult>,
    pub csg_tree: Vec<CsgRef>,

    // Where each piece of geometry came from, by its mesh id.
    pub id_to_node: FxHashMap<u32, NodeRef>,
    pub id_to_call_chain: FxHashMap<u32, Option<u32>>,
    pub id_to_color: FxHashMap<u32, Option<Rgba>>,
    pub call_chains: Vec<CallChainEntry>,
    chain_index: FxHashMap<(Option<u32>, NodeKey), u32>,
    /// How many nodes were generated, not taken from the cache.
    pub generated_node_count: usize,
    pub(crate) mint_log: Vec<(u32, CsgRef)>,
    pub(crate) id_to_minter: FxHashMap<u32, CsgRef>,
    pub(crate) preorder_nodes: Vec<CsgRef>,
    pub(crate) cache_producer: HashMap<Rc<str>, NodeRef>,

    // The state of generation.
    pub generate_warn_entry: Option<NodeRef>,
    pub(crate) generate_call_chain: Option<u32>,
    pub(crate) generating_node: Option<CsgRef>,
    pub(crate) warn_capture: Option<Vec<String>>,
    pub inside_hull: bool,
    pub keep_minuend_color: bool,
    pub(crate) generate_off: bool,
    pub(crate) profile_node_count: usize,

    // The state of resolving.
    pub tree_stack: Vec<Vec<CsgRef>>,
    /// Whether the last `if` ran its body.
    pub last_if_taken: bool,
    /// Within render_module(): no geometry of it is drawn.
    pub(crate) measuring: bool,
    pub(crate) in_resolve_pass: bool,
    pub(crate) call_name_overrides: Vec<(NodeRef, SharedString)>,
    pub(crate) root_ctx: Option<EvalContext>,
    pub(crate) scopes: Option<ScopeCell>,

    // Calls.
    pub call_stack: Vec<CallStackFrame>,
    pub(crate) native_call_depth: usize,
    pub(crate) module_call_depth: usize,
    /// The declarations running, each with how many times.
    pub(crate) active_decls: Vec<(NodeRef, usize)>,
    pub(crate) vm_call_stack: Vec<Box<VmFrame>>,
    pub(crate) vm_native_depth: usize,
    pub(crate) vm_frame_pool: Vec<Box<VmFrame>>,
    /// The context being run, kept only for hooks.
    pub(crate) last_ctx: Option<EvalContext>,

    // Compiled code.
    /// Empty; it keeps its room for the next call of a builtin function.
    pub(crate) spare_args: CallArgs,
    pub(crate) chunks: FxHashMap<NodeKey, Rc<CompiledChunk>>,
    stmt_chunks: FxHashMap<NodeKey, (NodeRef, Rc<CompiledChunk>)>,
    list_chunks: ListCache<Rc<CompiledChunk>>,
    merged_lists: ListCache<Option<Rc<NodeList>>>,
    uses_self: FxHashMap<NodeKey, (NodeRef, bool)>,

    // Files the script uses or imports.
    pub(crate) used_files: Vec<Rc<UsedFileGlobals>>,
    pub(crate) libraries: Vec<Rc<UsedFileGlobals>>,
    library_roots: FxHashSet<ScopeId>,
    used_file_ctx: HashMap<ScopeId, EvalContext>,

    // Pausing and stopping.
    pub(crate) fast_breakpoints: Option<HashMap<String, BTreeSet<i32>>>,
    pub(crate) fast_hook_skippable: bool,
    pub(crate) fast_step_depth: Option<usize>,
    pub(crate) fast_interrupt: Option<Arc<AtomicBool>>,
    cancel: Option<Arc<AtomicBool>>,
    checkpoint: Option<Rc<dyn Fn() -> EvalResult<()>>>,
    cancel_ticks: u32,
    pub(crate) last_stmt_by_depth: Vec<(i32, String)>,
    /// (file, line) of the children of the call paused at.
    pub last_children_positions: Option<Vec<(String, i32)>>,

    pub(crate) profiler: Option<Profiler>,
    pub(crate) recorder: CoverageRecorder,
}

pub const ASSERT_PARAMS: &[&str] = &["condition", "message"];

/// Which argument is the condition and which the message.
pub fn assert_layout(arguments: &[NodeRef]) -> AssertLayout {
    let mut l = AssertLayout::default();
    let mut positional_seen = false;
    for (i, a) in arguments.iter().enumerate() {
        let Some(name) = arg_name(a) else {
            positional_seen = true;
            continue;
        };
        let slot = match &**name {
            "condition" => &mut l.cond,
            "message" => &mut l.msg,
            _ => {
                l.warns |= !is_config_variable(name);
                continue;
            }
        };
        l.warns |= slot.is_some() || positional_seen;
        *slot = Some(i);
    }
    for (n, (i, _)) in arguments.iter().enumerate().filter(|(_, a)| arg_name(a).is_none()).enumerate() {
        if n == 0 && l.cond.is_none() {
            l.cond = Some(i);
        } else if n == 1 && l.msg.is_none() {
            l.msg = Some(i);
        }
        l.warns |= n >= ASSERT_PARAMS.len();
    }
    l
}

/// The name in `is_undef(name)`, which must not warn when there is no such variable.
pub fn undef_probe_target(call: &PrimaryCall) -> Option<&NodeRef> {
    let [arg] = &call.arguments[..] else { return None };
    let probes = call.left.cast::<Identifier>().is_some_and(|i| i.name == *"is_undef");
    let target = arg_expr(arg);
    (probes && arg_name(arg).is_none() && target.kind() == NodeKind::Identifier).then_some(target)
}

/// The function `name` as seen from `scope`: the script's own, or a builtin.
pub fn function_reference(name: &str, scope: Option<ScopeId>, scopes: &ScopeTable) -> Option<Rc<Closure>> {
    let decl = scope.and_then(|s| scopes.lookup_function(s, name));
    let mut c = Closure { scope, ..Default::default() };
    match decl.filter(|d| d.kind() == NodeKind::FunctionDeclaration) {
        Some(d) => c.decl = Some(d.clone()),
        None if crate::function_builtins::is_builtin_function(name) => c.builtin = name.into(),
        None => return None,
    }
    Some(Rc::new(c))
}
pub fn module_reference(name: &str, scope: Option<ScopeId>, scopes: &ScopeTable) -> Option<Rc<Closure>> {
    let decl = scope.and_then(|s| scopes.lookup_module(s, name));
    let mut c = Closure { scope, ..Default::default() };
    match decl.filter(|d| d.kind() == NodeKind::ModuleDeclaration) {
        Some(d) => c.module_decl = Some(d.clone()),
        None if crate::dispatch::resolve_fn(name).is_some() => c.builtin_module = name.into(),
        None => return None,
    }
    Some(Rc::new(c))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Lt,
    Gt,
    Le,
    Ge,
}
impl Order {
    fn holds<T: PartialOrd + ?Sized>(self, x: &T, y: &T) -> bool {
        match self {
            Order::Lt => x < y,
            Order::Gt => x > y,
            Order::Le => x <= y,
            Order::Ge => x >= y,
        }
    }
    fn symbol(self) -> &'static str {
        match self {
            Order::Lt => "<",
            Order::Gt => ">",
            Order::Le => "<=",
            Order::Ge => ">=",
        }
    }
}
/// The inner error is the warning for two values that have no order.
type Ordered = EvalResult<Result<bool, String>>;

fn list_less(a: &List, b: &List, depth: usize) -> Ordered {
    let depth = depth + 1;
    check_value_depth(depth)?;
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        if let (Value::Num(x), Value::Num(y)) = (x, y) {
            if x < y {
                return Ok(Ok(true));
            }
            if y < x {
                return Ok(Ok(false));
            }
            continue;
        }
        match compare(Order::Lt, x, y, depth)? {
            Err(e) => return Ok(Err(format!("{e}\n\tin vector comparison at index {i}"))),
            Ok(true) => return Ok(Ok(true)),
            Ok(false) => {}
        }
        if compare(Order::Lt, y, x, depth)? == Ok(true) {
            return Ok(Ok(false));
        }
    }
    Ok(Ok(a.len() < b.len()))
}
fn compare(op: Order, a: &Value, b: &Value, depth: usize) -> Ordered {
    let types = || format!("({} {} {})", osc_type_name(a), op.symbol(), osc_type_name(b));
    Ok(Ok(match (a, b) {
        (Value::Num(x), Value::Num(y)) => op.holds(x, y),
        (Value::Bool(x), Value::Bool(y)) => op.holds(x, y),
        (Value::Str(x), Value::Str(y)) => op.holds::<str>(x, y),
        (Value::List(x), Value::List(y)) => {
            let swap = matches!(op, Order::Gt | Order::Le);
            let less = if swap { list_less(y, x, depth)? } else { list_less(x, y, depth)? };
            return Ok(less.map(|l| l == matches!(op, Order::Lt | Order::Gt)));
        }
        _ if std::mem::discriminant(a) != std::mem::discriminant(b) => {
            return Ok(Err(format!("undefined operation {}", types())))
        }
        _ => return Ok(Err(format!("operation undefined {}", types()))),
    }))
}

impl Evaluator {
    pub fn new(o: EvalOptions) -> Self {
        Evaluator {
            echo_fn: o.echo,
            fonts: o.fonts,
            cache: o.cache,
            hooks: o.hooks,
            coverage: o.coverage,
            profiler: o.profiling.then(Profiler::default),
            ..Default::default()
        }
    }
    pub fn with_echo(echo: impl Fn(&str) + 'static) -> Self {
        Evaluator::new(EvalOptions { echo: Some(Rc::new(echo)), ..Default::default() })
    }
    pub fn fonts(&mut self) -> Rc<dyn FontProvider> {
        self.fonts.get_or_insert_with(|| Rc::new(SystemFontProvider::default())).clone()
    }
    pub fn debugging(&self) -> bool {
        self.hooks.debug.is_some()
    }
    /// Whether a hook may ask what variables there are.
    pub(crate) fn hooked(&self) -> bool {
        self.hooks.debug.is_some() || self.hooks.error_break.is_some()
    }
    /// Nothing will ever draw what is being built, nor does a cache keep it: where it came from and
    /// what colours it has are not worked out.
    pub fn measuring(&self) -> bool {
        self.measuring && self.cache.is_none()
    }
    pub fn active_declaration_count(&self) -> usize {
        self.active_decls.len()
    }
    pub fn set_used_file_globals(&mut self, files: Vec<Rc<UsedFileGlobals>>) {
        self.used_files = files;
    }

    // --- messages ---

    pub fn echo_line(&self, line: &str) {
        if let Some(echo) = &self.echo_fn {
            echo(line);
        }
    }
    pub fn warn(&mut self, message: &str, pos: Option<&Position>) {
        if self.echo_fn.is_none() {
            return;
        }
        let entry = self.generate_warn_entry.as_ref().filter(|_| self.call_stack.is_empty());
        let text = match entry.map(|n| &n.position) {
            Some(from) => {
                let mut text = format_warning(message, pos, &[]);
                if !pos.is_some_and(|p| p.origin == from.origin && p.line == from.line) {
                    text += &format!(", from {}, line {}", relative_to(&from.origin, &document_root()), from.line);
                }
                text
            }
            None => format_warning(message, pos, &self.call_stack),
        };
        self.emit_warning(text);
    }
    /// A warning already worded. It is given again when its geometry comes from the cache.
    pub fn emit_warning(&mut self, text: String) {
        self.echo_line(&text);
        if let Some(c) = &mut self.warn_capture {
            c.push(text);
        }
    }
    pub fn non_fatal_error(&mut self, message: &str, pos: Option<&Position>) {
        self.emit_warning(format!("ERROR: {message}{}", loc_suffix(pos)));
    }
    /// The error to return for something that ends the run.
    pub fn error(&mut self, msg: &str, node: &NodeRef) -> EvalError {
        self.error_in(msg, node, "")
    }
    pub fn error_in(&mut self, msg: &str, node: &NodeRef, innermost: &str) -> EvalError {
        let pos = &node.position;
        self.break_on_error(msg, pos);
        EvalError::new(format_error(msg, Some(pos), &self.call_stack, innermost))
    }
    pub fn emit_echo(&self, pairs: &[NamedValue]) {
        if self.echo_fn.is_none() {
            return;
        }
        let one = |(name, v): &NamedValue| match name {
            Some(n) => format!("{n} = {}", fmt_value(v)),
            None => fmt_value(v),
        };
        self.echo_line(&format!("ECHO: {}", pairs.iter().map(one).collect::<Vec<_>>().join(", ")));
    }
    pub fn warn_duplicate_let(&mut self, name: &str, v: &Value, pos: Option<&Position>) {
        self.warn(&format!("Ignoring duplicate variable assignment \"{name}\" = {}", fmt_value(v)), pos);
    }
    pub fn warn_named_arg(&mut self, w: NamedArgWarning, name: &str, pos: Option<&Position>) {
        if let Some(text) = w.message(name) {
            self.warn(&text, pos);
        }
    }
    /// `order`: the parameters that arguments without a name go to, when those are not `params`.
    pub fn warn_unexpected_args(&mut self, params: &[&str], arguments: &[NodeRef], order: Option<&[&str]>) {
        let order = order.unwrap_or(params);
        let mut tracker = ArgWarningTracker::default();
        let (mut next, mut positional) = (0, 0);
        for a in arguments {
            if let Some(name) = arg_name(a) {
                let w = tracker.named(name, params.contains(&&**name));
                self.warn_named_arg(w, name, Some(&a.position));
                continue;
            }
            while next < order.len() && tracker.is_named(order[next]) {
                next += 1;
            }
            if let Some(p) = order.get(next) {
                tracker.positional(p);
            }
            next += 1;
            if positional == params.len() {
                self.warn(TOO_MANY_POSITIONAL, Some(&a.position));
            }
            positional += 1;
        }
    }
    pub fn warn_assert_args(&mut self, node: &NodeRef, layout: &AssertLayout) {
        if layout.warns {
            self.warn_unexpected_args(ASSERT_PARAMS, assert_arguments(node), None);
        }
    }
    pub fn fail_assert(&mut self, node: &NodeRef, layout: &AssertLayout, message: Option<&Value>) -> EvalError {
        self.warn_assert_args(node, layout);
        let mut text = String::from("Assertion");
        if let Some(i) = layout.cond {
            text += &format!(" '{}'", format_expression(arg_expr(&assert_arguments(node)[i])));
        }
        text += " failed";
        if let Some(m) = message {
            text += &format!(": {}", fmt_value(m));
        }
        self.error_in(&text, node, "assert")
    }

    // --- stopping ---

    /// Set to true, it ends the run with "Render cancelled".
    pub fn set_cancel_flag(&mut self, flag: Option<Arc<AtomicBool>>) {
        self.cancel = flag;
    }
    /// Called often during a run. Its error ends the run.
    pub fn set_checkpoint_hook(&mut self, f: Option<Rc<dyn Fn() -> EvalResult<()>>>) {
        self.checkpoint = f;
    }
    pub fn check_cancel(&self) -> EvalResult<()> {
        if self.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(EvalError::new("Render cancelled"));
        }
        self.checkpoint.as_ref().map_or(Ok(()), |f| f())
    }
    pub(crate) fn poll_cancel(&mut self) -> EvalResult<()> {
        self.cancel_ticks = self.cancel_ticks.wrapping_add(1);
        if self.cancel_ticks & 0x3FF == 0 { self.check_cancel() } else { Ok(()) }
    }
    /// While a debugger only waits for these breakpoints, its hook is not called elsewhere.
    pub fn set_fast_continue(
        &mut self,
        breakpoints: Option<HashMap<String, BTreeSet<i32>>>,
        hook_skippable: bool,
        step_depth: Option<usize>,
    ) {
        self.fast_breakpoints = breakpoints;
        self.fast_hook_skippable = hook_skippable;
        self.fast_step_depth = step_depth;
    }
    /// Set to true, it makes the next statement call the hook all the same.
    pub fn set_fast_continue_interrupt(&mut self, flag: Option<Arc<AtomicBool>>) {
        self.fast_interrupt = flag;
    }
    pub fn cover_hit(&mut self, node: &Node) {
        if self.coverage {
            self.recorder.hit(node);
        }
    }

    // --- compiled code ---

    fn keep_chunk(&mut self, mut chunk: CompiledChunk) -> Rc<CompiledChunk> {
        let mut nested = std::mem::take(&mut chunk.nested_literals);
        while let Some((node, c)) = nested.pop() {
            // Nobody else has it yet.
            let mut c = Rc::into_inner(c).expect("a fresh chunk");
            nested.append(&mut c.nested_literals);
            self.chunks.insert(key(&node), Rc::new(c));
        }
        Rc::new(chunk)
    }
    fn compiler(&self) -> crate::compiler::Setup {
        crate::compiler::Setup { scopes: self.scopes.clone(), coverage: self.coverage }
    }
    /// Of a function or module declaration.
    pub(crate) fn decl_chunk(&mut self, decl: &NodeRef) -> Rc<CompiledChunk> {
        if let Some(c) = self.chunks.get(&key(decl)) {
            return c.clone();
        }
        let setup = self.compiler();
        let chunk = match decl.kind() {
            NodeKind::ModuleDeclaration => crate::compiler::compile_module_body(decl, &setup),
            _ => crate::compiler::compile_function(decl, &setup),
        };
        let chunk = self.keep_chunk(chunk);
        self.chunks.insert(key(decl), chunk.clone());
        chunk
    }
    /// Of a function literal, compiled together with the code around it.
    pub(crate) fn literal_chunk(&mut self, node: &NodeRef) -> EvalResult<Rc<CompiledChunk>> {
        match self.chunks.get(&key(node)) {
            Some(c) => Ok(c.clone()),
            None => Err(self.error("internal error: this code could not be compiled", node)),
        }
    }
    fn scope_of(&self, node: &Node) -> Option<ScopeId> {
        self.scopes.as_ref().and_then(|s| s.borrow().get(node))
    }
    pub(crate) fn list_chunk(&mut self, stmts: &[NodeRef]) -> Rc<CompiledChunk> {
        if let Some(c) = self.list_chunks.get(stmts) {
            return c;
        }
        let chunk = crate::compiler::compile_statements(stmts, self.scope_of(&stmts[0]), &self.compiler());
        let chunk = self.keep_chunk(chunk);
        self.list_chunks.insert(stmts, chunk.clone());
        chunk
    }
    pub(crate) fn clear_pass_caches(&mut self) {
        self.stmt_chunks.clear();
        self.list_chunks.0.clear();
        self.merged_lists.0.clear();
    }
    /// Outside a run, what was compiled for one call is not kept for the next.
    fn in_pass<T>(&mut self, f: impl FnOnce(&mut Self) -> EvalResult<T>) -> EvalResult<T> {
        if self.in_resolve_pass {
            return f(self);
        }
        self.clear_pass_caches();
        self.in_resolve_pass = true;
        let r = f(self);
        self.in_resolve_pass = false;
        self.clear_pass_caches();
        r
    }
    pub fn eval_expr(&mut self, node: &NodeRef, ctx: &EvalContext) -> EvalResult<Value> {
        self.in_pass(|ev| {
            let chunk = match ev.stmt_chunks.get(&key(node)) {
                Some((_, c)) => c.clone(),
                None => {
                    let c = crate::compiler::compile_expr(node, ev.scope_of(node), &ev.compiler());
                    let c = ev.keep_chunk(c);
                    ev.stmt_chunks.insert(key(node), (node.clone(), c.clone()));
                    c
                }
            };
            run_expr_chunk(ev, chunk, ctx)
        })
    }

    // --- statements ---

    pub fn eval_children(&mut self, children: &[NodeRef], ctx: &EvalContext) -> EvalResult<()> {
        self.in_pass(|ev| {
            if children.is_empty() {
                return Ok(());
            }
            let merged = match ev.merged_lists.get(children) {
                Some(m) => m,
                None => {
                    let m = merge_reassignments(children, None).map(Rc::new);
                    ev.merged_lists.insert(children, m.clone());
                    m
                }
            };
            let stmts = merged.as_deref().map_or(children, |m| m);
            let saved = ev.last_ctx.clone();
            if ev.hooked() {
                ev.last_ctx = Some(ctx.clone());
            }
            let chunk = ev.list_chunk(stmts);
            let r = run_module_body(ev, chunk, ctx);
            ev.last_ctx = saved;
            r
        })
    }
    pub fn eval_assignment(&mut self, node: &NodeRef, ctx: &EvalContext) -> EvalResult<()> {
        self.warn_overwritten(node, ctx);
        let v = self.eval_expr(&node.as_::<Assignment>().expr, ctx)?;
        self.assign(node, v, ctx);
        Ok(())
    }
    /// The variable of an assignment statement gets its value.
    pub(crate) fn assign(&mut self, node: &NodeRef, v: Value, ctx: &EvalContext) {
        let name = &node.as_::<Assignment>().name.name;
        if name.starts_with('$') {
            ctx.dyn_.assign(name, v);
            return;
        }
        ctx.let_.set(name, v);
        ctx.dyn_positions.set(name, node.clone());
    }
    pub(crate) fn warn_overwritten(&mut self, node: &NodeRef, ctx: &EvalContext) {
        let name = &node.as_::<Assignment>().name.name;
        if name.starts_with('$') {
            return;
        }
        if let Some(first) = ctx.dyn_positions.find(name) {
            let text = format!("\"{name}\" was assigned on line {} but was overwritten", first.position.line);
            self.warn(&text, Some(&node.position));
        }
    }

    // --- names ---

    pub(crate) fn unknown_variable(&mut self, name: &str, pos: Option<&Position>) {
        let mut text = format!("Ignoring unknown variable \"{name}\"");
        if name == "self" {
            text += ": a function or module literal has self only when read from an object";
        }
        self.warn(&text, pos);
    }
    pub fn eval_identifier(
        &mut self,
        name: &str,
        pos: Option<&Position>,
        ctx: &EvalContext,
        warn_if_undef: bool,
    ) -> EvalResult<Value> {
        if let Some(v) = ctx.let_.find(name) {
            return Ok(v);
        }
        if name.starts_with('$') {
            let set = ctx.dyn_.find(name);
            if let Some(v) = set.map_or_else(|| self.library_dollar_default(name, ctx), |v| Ok(Some(v)))? {
                return Ok(v);
            }
        } else if name == "PI" {
            return Ok(std::f64::consts::PI.into());
        } else {
            let (decl, at_root) = {
                let scopes = ctx.scopes.borrow();
                let decl = ctx.scope.and_then(|s| scopes.lookup_variable(s, name)).cloned();
                let scope = decl.as_ref().and_then(|d| scopes.get(d));
                (decl, scope.filter(|s| scopes.parent(*s).is_none()))
            };
            if let Some(decl) = decl {
                let Some(a) = decl.cast::<Assignment>() else { return Ok(Value::Undef) };
                let global = match at_root.filter(|_| self.root_ctx.is_some()) {
                    Some(root) => self.file_global(root, name)?,
                    None => None,
                };
                match global {
                    Some(Some(v)) => return Ok(v),
                    // Its file's globals are being evaluated, and this one comes later.
                    Some(None) => {}
                    None => return self.eval_expr(&a.expr, ctx),
                }
            }
        }
        if warn_if_undef {
            self.unknown_variable(name, pos);
        }
        Ok(Value::Undef)
    }
    /// A global of the script or of a file it uses, whose globals are evaluated the first time.
    /// `None`: that is no file of this run. `Some(None)`: the variable has no value.
    fn file_global(&mut self, root: ScopeId, name: &str) -> EvalResult<Option<Option<Value>>> {
        let Some(main) = &self.root_ctx else { return Ok(None) };
        if main.scope == Some(root) {
            return Ok(Some(main.let_.find(name)));
        }
        if let Some(c) = self.used_file_ctx.get(&root) {
            return Ok(Some(c.let_.find(name)));
        }
        let mut files = self.used_files.iter().chain(&self.libraries);
        let Some(file) = files.find(|f| f.root == root).cloned() else { return Ok(None) };
        let ctx = main.call_ctx(CtxOverrides::from(Some(root)));
        self.used_file_ctx.insert(root, ctx.clone());
        for a in &file.assignments {
            self.cover_hit(a);
            self.eval_assignment(a, &ctx)?;
        }
        Ok(Some(ctx.let_.find(name)))
    }
    /// The value a $-variable has at the top of the imported library that `ctx` runs code of.
    pub(crate) fn library_dollar_default(&mut self, name: &str, ctx: &EvalContext) -> EvalResult<Option<Value>> {
        if self.library_roots.is_empty() {
            return Ok(None);
        }
        let Some(root) = ctx.scope.map(|s| ctx.scopes.borrow().root_of(s)) else { return Ok(None) };
        if !self.library_roots.contains(&root) {
            return Ok(None);
        }
        self.file_global(root, name)?;
        Ok(self.used_file_ctx.get(&root).and_then(|c| c.dyn_.find(name)))
    }
    pub(crate) fn forget_files(&mut self) {
        self.used_file_ctx.clear();
        self.libraries.clear();
        self.library_roots.clear();
        self.uses_self.clear();
    }

    /// `import("lib.scad")`: the library as an object with its variables, functions and modules.
    pub fn import_library(&mut self, path: &str, privates: bool, node: &NodeRef) -> EvalResult<Value> {
        let file = crate::eval_use::normal_use_path(path);
        let known = self.used_files.iter().chain(&self.libraries).find(|f| f.path == file).cloned();
        let lib = match known {
            Some(l) => l,
            None => {
                let (Some(cell), true) = (self.scopes.clone(), self.root_ctx.is_some()) else {
                    return Err(self.error("import: a library can only be imported while a script runs", node));
                };
                let mut failed = |e: Error| match e {
                    Error::Parse(_) => self.error(&format!("import: {e}"), node),
                    e => EvalError::new(format!("ERROR: {e}")),
                };
                let mut nodes = get_program_from_file(path, false).map_err(&mut failed)?.nodes;
                // The parser's own copy can sit in one place of the scope tree only.
                if nodes.iter().any(|n| cell.borrow().get(n).is_some()) {
                    nodes = get_ast_from_file(path, false, true).map_err(&mut failed)?;
                }
                let preloaded: Vec<_> = self.used_files.iter().chain(&self.libraries).cloned().collect();
                let log = |line: &str| self.echo_line(line);
                let mut table = cell.borrow_mut();
                let table = Arc::make_mut(&mut table);
                let files = crate::eval_use::resolve_library_scopes(&nodes, path, table, &preloaded, &log)?;
                self.libraries.extend(files);
                self.libraries.last().expect("the library itself").clone()
            }
        };
        self.library_roots.insert(lib.root);
        let (mut val, mut func, mut module) = (Section::default(), Section::default(), Section::default());
        for n in &lib.own {
            let name = match &n.data {
                NodeData::Assignment(a) => &a.name.name,
                NodeData::FunctionDeclaration(f) => &f.name.name,
                NodeData::ModuleDeclaration(m) => &m.name.name,
                _ => continue,
            };
            if name.is_empty() || name.starts_with('$') || (!privates && name.starts_with('_')) {
                continue;
            }
            let cell = self.scopes.clone();
            let reference = |find: fn(&str, Option<ScopeId>, &ScopeTable) -> Option<Rc<Closure>>| {
                cell.as_ref().and_then(|c| find(name, Some(lib.root), &c.borrow())).map(Value::Closure)
            };
            match n.kind() {
                NodeKind::Assignment => {
                    let v = self.file_global(lib.root, name)?.flatten();
                    val.put(name, v.unwrap_or(Value::Undef));
                }
                NodeKind::FunctionDeclaration => reference(function_reference).into_iter().for_each(|v| func.put(name, v)),
                _ => reference(module_reference).into_iter().for_each(|v| module.put(name, v)),
            }
        }
        Ok(Value::object(vec![
            ("_type".into(), "lib".into()),
            ("val".into(), Value::object(val.items)),
            ("fn".into(), Value::object(func.items)),
            ("mod".into(), Value::object(module.items)),
        ]))
    }

    // --- operators ---

    pub fn apply_range(
        &mut self,
        (start, step, end): (&Value, &Value, &Value),
        implicit_step: bool,
        pos: Option<&Position>,
    ) -> Value {
        let (Value::Num(start), Value::Num(end)) = (start, end) else {
            let text = format!("Unable to convert [{}:...:{}] to a range", fmt_value(start), fmt_value(end));
            self.warn(&text, pos);
            return Value::Undef;
        };
        if !implicit_step && step.as_num().is_none() {
            self.warn(&format!("Unable to convert [...:{}:...] to a step value", fmt_value(step)), pos);
            return Value::Undef;
        }
        if implicit_step && start - end > 1e-10 {
            self.warn("begin is greater than the end, but step is positive", pos);
        }
        Value::Range(OscRange { start: *start, step: step.as_num().unwrap_or(1.0), end: *end })
    }

    pub fn apply_binary(&mut self, kind: NodeKind, a: &Value, b: &Value, pos: Option<&Position>) -> EvalResult<Value> {
        use NodeKind as K;
        let order = match kind {
            K::LessThanOp => Some(Order::Lt),
            K::GreaterThanOp => Some(Order::Gt),
            K::LessThanOrEqualOp => Some(Order::Le),
            K::GreaterThanOrEqualOp => Some(Order::Ge),
            _ => None,
        };
        if let Some(op) = order {
            return Ok(match compare(op, a, b, 0)? {
                Ok(r) => Value::Bool(r),
                Err(text) => {
                    self.warn(&text, pos);
                    Value::Undef
                }
            });
        }
        let r = match (kind, a, b) {
            (K::EqualityOp, ..) => Value::Bool(osc_equal(a, b)?),
            (K::InequalityOp, ..) => Value::Bool(!osc_equal(a, b)?),
            (_, Value::Num(x), Value::Num(y)) => {
                let (x, y) = (*x, *y);
                Value::Num(match kind {
                    K::AdditionOp => x + y,
                    K::SubtractionOp => x - y,
                    K::MultiplicationOp => x * y,
                    K::DivisionOp => x / y,
                    K::ModuloOp => x % y,
                    K::ExponentOp => x.powf(y),
                    K::BitwiseOrOp => (x as i64 | y as i64) as f64,
                    K::BitwiseAndOp => (x as i64 & y as i64) as f64,
                    _ => {
                        let by = y as i64;
                        if !(0..64).contains(&by) {
                            self.warn(if by < 0 { "negative shift" } else { "shift too large" }, pos);
                            return Ok(Value::Undef);
                        }
                        (if kind == K::BitwiseShiftLeftOp { (x as i64) << by } else { x as i64 >> by }) as f64
                    }
                })
            }
            (K::AdditionOp, ..) => vec_add(a, b)?,
            (K::SubtractionOp, ..) => vec_sub(a, b)?,
            (K::MultiplicationOp, Value::List(_), Value::List(_)) => match matmul(a, b) {
                Ok(v) => v,
                Err(text) if text.is_empty() => Value::Undef,
                Err(text) => {
                    self.warn(&text, pos);
                    return Ok(Value::Undef);
                }
            },
            (K::MultiplicationOp, Value::List(_), Value::Num(n)) => return scale(*n, a),
            (K::MultiplicationOp, Value::Num(n), Value::List(_)) => return scale(*n, b),
            (K::DivisionOp, Value::List(_), Value::Num(n)) => return div_scale(a, *n),
            (K::DivisionOp, Value::Num(n), Value::List(_)) => return div_into(*n, b),
            _ => Value::Undef,
        };
        if r.is_undef() {
            let (l, r) = (osc_type_name(a), osc_type_name(b));
            self.warn(&format!("undefined operation ({l} {} {r})", operator_symbol(kind)), pos);
        }
        Ok(r)
    }

    pub fn apply_unary(&mut self, kind: NodeKind, v: &Value, pos: Option<&Position>) -> EvalResult<Value> {
        Ok(match (kind, v) {
            (NodeKind::LogicalNotOp, _) => Value::Bool(!truthy(v)),
            (NodeKind::UnaryMinusOp, Value::List(_)) => scale(-1.0, v)?,
            (NodeKind::UnaryMinusOp, Value::Num(n)) => Value::Num(-n),
            (NodeKind::BitwiseNotOp, Value::Num(n)) => Value::Num(!(*n as i64) as f64),
            _ => {
                let sign = if kind == NodeKind::UnaryMinusOp { '-' } else { '~' };
                self.warn(&format!("undefined operation ({sign}{})", osc_type_name(v)), pos);
                Value::Undef
            }
        })
    }

    // --- members ---

    /// The value of `obj.member`. `library_miss` is set when `obj` is a library and has no such
    /// variable.
    pub fn apply_member(&mut self, obj: &Value, member: &str, usage: MemberUse, library_miss: Option<&mut bool>) -> Value {
        let o = match obj {
            Value::List(l) => {
                let i = ["x", "y", "z", "w"].iter().position(|m| *m == member);
                return i.and_then(|i| l.get(i)).cloned().unwrap_or(Value::Undef);
            }
            Value::Object(o) => o,
            _ => return Value::Undef,
        };
        let in_section = |s: &str| o.find(s).and_then(Value::as_object).and_then(|s| s.find(member));
        let callable = |v: &Option<&Value>| {
            let c = v.and_then(Value::as_closure);
            c.is_some_and(|c| c.is_module() == (usage == MemberUse::Module))
        };
        let own = o.find(member);
        let found = if usage == MemberUse::Value {
            own.or_else(|| in_section("val"))
        } else {
            let section = if usage == MemberUse::Module { "mod" } else { "fn" };
            let own_callable = Some(own).filter(callable).flatten();
            own_callable
                .or_else(|| in_section(section))
                .or_else(|| Some(in_section("val")).filter(callable).flatten())
                .or(own)
        };
        if let Some(v) = found {
            return self.bind_self(v, o);
        }
        if let Some(miss) = library_miss.filter(|_| usage == MemberUse::Value) {
            *miss |= ["val", "fn", "mod"].iter().any(|s| o.find(s).is_some_and(|s| s.as_object().is_some()));
        }
        Value::Undef
    }
    /// A function or module literal read from an object sees the object as `self`.
    fn bind_self(&mut self, v: &Value, receiver: &ObjectRef) -> Value {
        let Value::Closure(c) = v else { return v.clone() };
        let Some(literal) = c.node.as_ref().or(c.module_literal.as_ref()) else { return v.clone() };
        if c.self_object.is_some() {
            return v.clone();
        }
        let mentions = || (literal.clone(), crate::eval_use::mentions_name(literal, "self"));
        if !self.uses_self.entry(key(literal)).or_insert_with(mentions).1
            || c.captured_let.as_ref().is_some_and(|l| l.inside_bound_method())
        {
            return v.clone();
        }
        let trail = c.captured_let.as_ref().map_or_else(TrailView::make_root, |l| l.open_child(false));
        trail.mark_binds_self();
        trail.set("self", Value::Object(receiver.clone()));
        let bound = Closure { captured_let: Some(trail), self_object: Some(receiver.clone()), ..(**c).clone() };
        Value::Closure(Rc::new(bound))
    }

    // --- call chains ---

    /// The node of the outermost running call.
    pub fn current_warn_entry(&self) -> Option<NodeRef> {
        self.call_stack.first().and_then(|f| f.call.clone())
    }
    /// The calls running now, as an index into `call_chains` of the innermost.
    pub(crate) fn intern_call_chain(&mut self) -> Option<u32> {
        let mut parent = None;
        for f in &self.call_stack {
            let Some(site) = &f.call else { continue };
            let chains = &mut self.call_chains;
            let at = *self.chain_index.entry((parent, key(site))).or_insert_with(|| {
                chains.push(CallChainEntry { site: site.clone(), parent, is_module: f.kind == FrameKind::Module });
                chains.len() as u32 - 1
            });
            parent = Some(at);
        }
        parent
    }
}

/// The members of one section of a library; a name declared twice keeps its place.
#[derive(Default)]
struct Section {
    items: Vec<(SharedString, Value)>,
    at: HashMap<SharedString, usize>,
}
impl Section {
    fn put(&mut self, name: &SharedString, v: Value) {
        if let Some(i) = self.at.get(name) {
            self.items[*i].1 = v;
        } else {
            self.at.insert(name.clone(), self.items.len());
            self.items.push((name.clone(), v));
        }
    }
}

/// `v[idx]`, undef for anything that has no such item.
pub fn apply_index(obj: &Value, idx: &Value) -> Value {
    let i = || idx.as_num().map(|d| d as i32).and_then(|i| usize::try_from(i).ok());
    match obj {
        Value::List(l) => i().and_then(|i| l.get(i)).cloned(),
        Value::Str(s) => i().and_then(|i| utf8_char_at(s, i)).map(Value::from),
        Value::Range(r) => i().and_then(|i| [r.start, r.step, r.end].get(i).copied()).map(Value::Num),
        Value::Object(o) => idx.as_str().and_then(|k| o.find(k)).cloned(),
        _ => None,
    }
    .unwrap_or(Value::Undef)
}

/// The bodies of several tree nodes together.
pub fn flatten_bodies(tree: &[CsgRef]) -> Vec<ColoredBody> {
    tree.iter().flat_map(|n| n.bodies.borrow().clone()).collect()
}
