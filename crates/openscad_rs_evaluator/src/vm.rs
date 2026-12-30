//! Runs compiled code. A call in the code gets a frame here, not a native call, so recursion is
//! as deep as memory allows.

use crate::builtins::{self as b, WrapParams};
use crate::bytecode::*;
use crate::call_args::*;
use crate::csg_generate::{format_ms, profile_label};
use crate::csg_node::{CsgNode, CsgParams};
use crate::eval_context::{CtxOverrides, EvalContext};
use crate::eval_error::*;
use crate::evaluator::{apply_index, Evaluator, MemberUse};
use crate::function_builtins as fb;
use crate::list::ListBuilder;
use crate::scope_trail::TrailView;
use crate::user_calls::{bind_reference, UserCallHandle};
use crate::value::*;
use openscad_rs_parser::*;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// How deep runs of the machine may nest through native code.
const MAX_NATIVE_DEPTH: usize = 40;
const MAX_CALL_DEPTH: usize = 1_000_000;

/// A builtin whose children are running.
struct PendingWrap {
    params: CsgParams,
    rands_before: u64,
    saved_measuring: bool,
}
/// A boolean operation whose operands are running.
struct PendingCsg {
    rands_before: u64,
    group_sizes: Vec<Value>,
    empty_is_a_group: Vec<Value>,
    background_stmt: Vec<Value>,
    group_start: usize,
}

#[derive(Default)]
pub struct VmFrame {
    chunk: Option<Rc<CompiledChunk>>,
    /// The parameter whose default is running, instead of the body.
    pub code: Option<usize>,
    pub pc: usize,
    pub slots: Vec<Value>,
    /// Index in the evaluator's call stack.
    pub call_index: Option<usize>,
    stack: Vec<Value>,
    /// Which parameters were given.
    bound: Vec<bool>,
    /// The lists being built.
    accums: Vec<ListBuilder>,
    /// What each loop runs over, and how far it is.
    iters: Vec<(IterableValues, usize)>,
    /// The innermost last.
    ctx_chain: Vec<EvalContext>,
    tail_calls: u32,
    name: SharedString,
    /// It runs one call by itself, so a tail call can take its place.
    hop_eligible: bool,
    /// What it draws goes in the place of this call. With the count of rands() before it.
    splice: Option<(u64, NodeRef)>,
    wraps: Vec<PendingWrap>,
    csgs: Vec<PendingCsg>,
    bracket: Option<UserCallHandle>,
    /// Where a debugger last stopped.
    stop_line: i32,
    stop_pc: usize,
}
impl VmFrame {
    pub fn chunk(&self) -> &Rc<CompiledChunk> {
        self.chunk.as_ref().expect("a frame in use")
    }
    fn ctx(&self) -> &EvalContext {
        self.ctx_chain.last().expect("a context")
    }
    fn pop(&mut self) -> Value {
        self.stack.pop().expect("a value on the stack")
    }
    /// Ready to run the body of `chunk` from its start.
    fn load(&mut self, chunk: Rc<CompiledChunk>) {
        self.code = None;
        self.pc = 0;
        self.slots.clear();
        self.slots.resize(chunk.num_slots, Value::Undef);
        self.stack.clear();
        self.bound.clear();
        self.bound.resize(chunk.params.len(), false);
        self.accums.clear();
        self.iters.clear();
        self.iters.resize_with(chunk.num_iter_lists, Default::default);
        self.chunk = Some(chunk);
    }
    /// A context may only end after those made from it.
    fn drop_contexts(&mut self) {
        while self.ctx_chain.pop().is_some() {}
    }
    /// What a debugger needs to know of a frame that is running.
    fn snapshot(&self) -> Box<VmFrame> {
        Box::new(VmFrame {
            chunk: self.chunk.clone(),
            code: self.code,
            pc: self.pc,
            slots: self.slots.clone(),
            call_index: self.call_index,
            ..Default::default()
        })
    }
}

fn new_frame(ev: &mut Evaluator, chunk: &Rc<CompiledChunk>, ctx: EvalContext) -> Box<VmFrame> {
    let mut f = ev.acquire_frame();
    f.load(chunk.clone());
    f.ctx_chain.push(ctx);
    f.tail_calls = 0;
    f.name = SharedString::default();
    f.hop_eligible = false;
    start_frame(ev, &mut f);
    f
}
/// The frame belongs to the innermost call there is now.
fn start_frame(ev: &Evaluator, f: &mut VmFrame) {
    f.call_index = ev.call_stack.len().checked_sub(1);
    f.stop_line = -1;
    f.stop_pc = 0;
}
fn release(ev: &mut Evaluator, mut f: Box<VmFrame>) {
    const POOL_SIZE: usize = 64;
    f.drop_contexts();
    f.stack.clear();
    f.slots.clear();
    f.accums.clear();
    f.iters.clear();
    f.chunk = None;
    if ev.vm_frame_pool.len() < POOL_SIZE {
        ev.vm_frame_pool.push(f);
    }
}

/// While a debugger is attached, the running frame is among the suspended ones during anything
/// that can call its hooks, which also may change variables.
fn shown<T>(ev: &mut Evaluator, f: &mut VmFrame, run: impl FnOnce(&mut Evaluator, &mut VmFrame) -> T) -> T {
    if !ev.hooked() {
        return run(ev, f);
    }
    ev.vm_call_stack.push(f.snapshot());
    let r = run(ev, f);
    f.slots = ev.vm_call_stack.pop().expect("the frame just shown").slots;
    r
}

// --- arguments ---

enum Args<'a> {
    Planned(&'a CallSite, &'a mut [Value]),
    Bound(&'a BoundArgs),
}
fn named_values(site: &CallSite, args: impl Iterator<Item = Value>) -> Vec<NamedValue> {
    site.arg_names.iter().cloned().zip(args).collect()
}
fn call_args(site: &CallSite, args: impl Iterator<Item = Value>) -> CallArgs {
    let mut out = CallArgs::default();
    fill_args(&mut out, site, args);
    out
}
fn fill_args(out: &mut CallArgs, site: &CallSite, args: impl Iterator<Item = Value>) {
    for (name, v) in site.arg_names.iter().zip(args) {
        match name {
            Some(n) => out.named.push((n.clone(), v)),
            None => out.positional.push((out.positional.len(), v)),
        }
    }
}
fn warn_planned(ev: &mut Evaluator, site: &CallSite) {
    if !site.warns {
        return;
    }
    let pos = Some(&site.call.position);
    for (b, name) in site.binds.iter().flatten().zip(&site.arg_names) {
        if let (Some(w), Some(name)) = (b.named_warning, name) {
            ev.warn_named_arg(w, name, pos);
        }
        if b.too_many {
            ev.warn(TOO_MANY_POSITIONAL, pos);
        }
    }
}
fn bind(chunk: &CompiledChunk, args: Args, slots: &mut [Value], bound: &mut [bool], ctx: &EvalContext) {
    let mut set = |i: usize, v: Value| {
        let p = &chunk.params[i];
        if p.is_dyn {
            ctx.dyn_.set(&p.name, v);
        } else {
            slots[p.slot] = v;
        }
        bound[i] = true;
    };
    match args {
        Args::Planned(site, args) => {
            for ((b, name), v) in site.binds.iter().flatten().zip(&site.arg_names).zip(args) {
                let v = std::mem::take(v);
                b.also.iter().for_each(|i| set(*i, v.clone()));
                match (b.param, name) {
                    (Some(i), _) => set(i, v),
                    (None, Some(name)) if b.to_dyn => ctx.dyn_.set(name, v),
                    _ => {}
                }
            }
        }
        Args::Bound(args) => {
            for (i, p) in chunk.params.iter().enumerate() {
                if let Some(v) = args.find(&p.name) {
                    set(i, v.clone());
                }
            }
            for (k, v) in &args.0 {
                if k.starts_with('$') && !chunk.params.iter().any(|p| p.name == *k) {
                    ctx.dyn_.set(k, v.clone());
                }
            }
        }
    }
}
/// Parameters not given take their defaults, which see the caller's $-variables. `running`: the
/// frame is the one that runs now.
fn apply_defaults(ev: &mut Evaluator, f: &mut VmFrame, caller: &EvalContext, running: bool) -> EvalResult<()> {
    if f.bound.iter().all(|b| *b) {
        return Ok(());
    }
    let chunk = f.chunk().clone();
    // A copy: the defaults may use the frame.
    let bound = std::mem::take(&mut f.bound);
    for (i, p) in chunk.params.iter().enumerate().filter(|(i, _)| !bound[*i]) {
        let mut v = Value::Undef;
        if !chunk.default_code[i].is_empty() {
            let ctx = EvalContext { dyn_: caller.dyn_.clone(), ..f.ctx().clone() };
            let mut d = new_frame(ev, &chunk, ctx);
            d.code = Some(i);
            d.slots.clone_from(&f.slots);
            v = if running { shown(ev, f, |ev, _| drive(ev, d))? } else { drive(ev, d)? };
        }
        if p.is_dyn {
            f.ctx().dyn_.set(&p.name, v);
        } else {
            f.slots[p.slot] = v;
        }
    }
    f.bound = bound;
    Ok(())
}

// --- calls ---

struct Callee<'a> {
    name: &'a SharedString,
    decl: &'a NodeRef,
    captured: Option<&'a TrailView<Value>>,
    call: &'a NodeRef,
}
impl Callee<'_> {
    fn chunk(&self, ev: &mut Evaluator) -> EvalResult<Rc<CompiledChunk>> {
        match self.decl.kind() {
            NodeKind::FunctionLiteral => ev.literal_chunk(self.decl),
            _ => Ok(ev.decl_chunk(self.decl)),
        }
    }
}
fn check_depth(ev: &mut Evaluator, message: impl FnOnce() -> String, node: &NodeRef) -> EvalResult<()> {
    if ev.vm_call_stack.len() + ev.vm_native_depth >= MAX_CALL_DEPTH {
        return Err(ev.error(&message(), node));
    }
    Ok(())
}
fn function_frame(ev: &mut Evaluator, c: &Callee, args: Args, caller: &EvalContext) -> EvalResult<Box<VmFrame>> {
    let chunk = c.chunk(ev)?;
    check_depth(ev, || format!("Recursion detected calling function '{}'", c.name), c.decl)?;
    let ctx = ev.call_ctx_for(c.decl, caller, c.captured, CtxOverrides::default()).0;
    let mut f = new_frame(ev, &chunk, ctx);
    f.name = c.name.clone();
    f.hop_eligible = true;
    let frame = &mut *f;
    bind(&chunk, args, &mut frame.slots, &mut frame.bound, &frame.ctx_chain[0]);
    apply_defaults(ev, &mut f, caller, false)?;
    let kind = FrameKind::Function;
    f.bracket = Some(ev.enter_user_call(c.name, c.decl, &mut f.ctx_chain[0], Some(c.call), false, kind)?);
    start_frame(ev, &mut f);
    Ok(f)
}
/// The frame of a module's body. The call has put its own level on the tree.
fn module_frame(
    ev: &mut Evaluator,
    decl: &NodeRef,
    ctx: EvalContext,
    name: &SharedString,
    call: &NodeRef,
) -> EvalResult<Box<VmFrame>> {
    let rands_before = ev.rands_calls;
    let chunk = ev.decl_chunk(decl);
    check_depth(ev, || format!("Recursion detected calling module '{name}'"), decl)?;
    let mut f = new_frame(ev, &chunk, ctx);
    f.name = name.clone();
    let kind = FrameKind::Module;
    f.bracket = Some(ev.enter_user_call(name, decl, &mut f.ctx_chain[0], Some(call), false, kind)?);
    start_frame(ev, &mut f);
    f.splice = Some((rands_before, call.clone()));
    Ok(f)
}
/// The running call ends in another call, which takes over its frame.
fn hop(ev: &mut Evaluator, f: &mut VmFrame, c: &Callee, args_at: Option<(&CallSite, usize)>, bound: &BoundArgs, ctx: EvalContext) -> EvalResult<()> {
    let chunk = c.chunk(ev)?;
    let mut tail_calls = f.tail_calls;
    shown(ev, f, |ev, _| ev.record_tail_call(c.name, c.decl, c.call, &mut tail_calls))?;
    f.tail_calls = tail_calls;
    let caller = f.ctx().clone();
    let mut args = args_at.map_or(vec![], |(_, at)| f.stack.split_off(at));
    f.load(chunk.clone());
    let args = match args_at {
        Some((site, _)) => Args::Planned(site, &mut args),
        None => Args::Bound(bound),
    };
    bind(&chunk, args, &mut f.slots, &mut f.bound, &ctx);
    f.ctx_chain.push(ctx);
    apply_defaults(ev, f, &caller, true)
}

// --- the machine ---

/// What to do after an instruction.
enum Step {
    Next,
    /// It has set the place to go on at.
    Jumped,
    Call(Box<VmFrame>),
    /// The frame runs other code now.
    Hopped,
}

/// Runs a frame, and all that it calls, to the end.
fn drive(ev: &mut Evaluator, mut f: Box<VmFrame>) -> EvalResult<Value> {
    let base = ev.vm_call_stack.len();
    ev.vm_native_depth += 1;
    let r = run(ev, &mut f, base).map_err(|e| if e.is_too_deep() { place_error(ev, &mut f, e.message()) } else { e });
    ev.vm_native_depth -= 1;
    if r.is_err() {
        loop {
            unwind(ev, &mut f);
            if ev.vm_call_stack.len() <= base {
                break;
            }
            f = ev.vm_call_stack.pop().unwrap();
        }
    }
    release(ev, f);
    r
}
/// The error, at the running call.
fn place_error(ev: &mut Evaluator, f: &mut VmFrame, message: &str) -> EvalError {
    let chunk = f.chunk().clone();
    let code = code_of(f, &chunk);
    let own = code.get(f.pc).and_then(|i| i.node.clone());
    let running = ev.call_stack.last().map(|c| c.decl.clone());
    if let Some(node) = own.or(running).or_else(|| chunk.self_decl.clone()) {
        return shown(ev, f, |ev, _| ev.error(message, &node));
    }
    let pos = code[..code.len().min(f.pc + 1)].iter().rev().find_map(Instruction::position);
    EvalError::new(format_error(message, pos, &[], ""))
}
fn unwind(ev: &mut Evaluator, f: &mut VmFrame) {
    f.drop_contexts();
    let levels = f.wraps.len() + f.csgs.len() + f.splice.take().is_some() as usize;
    ev.tree_stack.truncate(ev.tree_stack.len().saturating_sub(levels));
    if let Some(first) = f.wraps.first() {
        ev.measuring = first.saved_measuring;
    }
    f.wraps.clear();
    f.csgs.clear();
    if let Some(h) = f.bracket.take() {
        ev.exit_user_call(h);
    }
}
fn code_of<'a>(f: &VmFrame, chunk: &'a CompiledChunk) -> &'a [Instruction] {
    f.code.map_or(&chunk.body, |p| &chunk.default_code[p])
}
/// Whether the instruction can warn, fail or run other code, which a debugger may want to see.
fn may_call_out(op: Op) -> bool {
    use Op::*;
    !matches!(
        op,
        PushConst | PushBool | LoadLocal | StoreLocal | StoreLetLocal | StoreDyn | Jump | JumpIfFalse | JumpIfTrue | OpenLocalScope
            | BuildList | AccumOpen | AccumAppendOne | AccumAppendEach | AccumClose | AccumMergeEach | IterNext
            | LoadUpvalue | MakeClosure | MakeModuleClosure | PatchClosureCapture | BindReference | OpenExprScope
            | CloseExprScope | OpenLetScope | StoreLetVar | SetLastIfTaken | CsgGroupStart | CsgGroupEnd | ForIterEnd
            | Cover | CheckIterLimit | CallFnTail | CallDynamicTail
    )
}

fn run(ev: &mut Evaluator, f: &mut Box<VmFrame>, base: usize) -> EvalResult<Value> {
    if ev.vm_native_depth > MAX_NATIVE_DEPTH {
        const MESSAGE: &str = "Recursion too deep (native call stack)";
        let running = ev.call_stack.last().map(|c| c.decl.clone());
        if let Some(node) = running.or_else(|| f.chunk().self_decl.clone()) {
            return Err(shown(ev, f, |ev, _| ev.error(MESSAGE, &node)));
        }
        return Err(place_error(ev, f, MESSAGE));
    }
    loop {
        let chunk = f.chunk().clone();
        let code = code_of(f, &chunk);
        while let Some(ins) = code.get(f.pc) {
            ev.poll_cancel()?;
            if ins.stop_site >= 0 && ev.debugging() {
                shown(ev, f, |ev, f| statement_stop(ev, f, &chunk, ins))?;
            }
            if quick_step(f, &chunk, ins) {
                continue;
            }
            let step = if ev.hooked() && may_call_out(ins.op) {
                shown(ev, f, |ev, f| step(ev, f, &chunk, ins))
            } else {
                step(ev, f, &chunk, ins)
            };
            match step? {
                Step::Next => f.pc += 1,
                Step::Jumped => {}
                Step::Hopped => break,
                Step::Call(callee) => {
                    ev.vm_call_stack.push(std::mem::replace(f, callee));
                    break;
                }
            }
        }
        // Another frame, or other code in it?
        if !Rc::ptr_eq(f.chunk(), &chunk) || f.pc < code.len() {
            continue;
        }
        let result = if chunk.is_module { Value::Undef } else { f.stack.pop().unwrap_or_default() };
        f.drop_contexts();
        if let Some(h) = f.bracket.take() {
            if chunk.is_module {
                ev.exit_user_call(h);
            } else {
                ev.exit_user_call_with(&f.name, h, &result);
            }
        }
        if let Some((rands_before, call)) = f.splice.take() {
            let children = ev.tree_stack.pop().unwrap_or_default();
            ev.splice_module_children(children, rands_before, &call)?;
        }
        if ev.vm_call_stack.len() <= base {
            return Ok(result);
        }
        let caller = ev.vm_call_stack.pop().unwrap();
        let done = std::mem::replace(f, caller);
        release(ev, done);
        if !chunk.is_module {
            f.stack.push(result);
        }
        f.pc += 1;
    }
}

/// A debugger stops once per line, and again when a loop comes round to it. A call or a ternary on the
/// line where its statement stopped is no stop of its own. The body of a function has no statement.
fn statement_stop(ev: &mut Evaluator, f: &mut VmFrame, chunk: &CompiledChunk, ins: &Instruction) -> EvalResult<()> {
    let function_body = chunk.self_decl.is_some() && !chunk.is_module && f.code.is_none();
    let mut came_round = f.stop_line >= 0 && f.pc <= f.stop_pc;
    f.stop_pc = f.pc;
    let mut site = usize::try_from(ins.stop_site).ok();
    while let Some(s) = site.map(|i| &chunk.stop_sites[i]) {
        site = usize::try_from(s.next).ok();
        let line = s.node.position.line;
        if line == f.stop_line && !came_round {
            continue;
        }
        let call_site = matches!(s.node.kind(), NodeKind::PrimaryCall | NodeKind::TernaryOp);
        let call_site = call_site && !came_round && !function_body;
        f.stop_line = line;
        came_round = false;
        ev.check_debug(&s.node, f.ctx(), false, false, call_site)?;
    }
    Ok(())
}
/// The context, looking names up from where the statement is.
fn at_statement(ctx: &EvalContext, node: &Node) -> EvalContext {
    ctx.with_scope(ctx.scope_of(node).or(ctx.scope))
}
fn materialize(ev: &mut Evaluator, v: &Value, pos: Option<&Position>) -> (IterableValues, usize) {
    let warn = |n| ev.warn(&format!("Bad range parameter in for statement: too many elements ({n})"), pos);
    (expand_iterable(v, warn), 0)
}
/// Milliseconds of a clock that only goes forward.
fn now_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Most of what runs is one of these, which cannot warn, fail or call. `false`: not done, `step` must
/// do it.
#[inline(always)]
fn quick_step(f: &mut VmFrame, chunk: &CompiledChunk, ins: &Instruction) -> bool {
    let a = ins.a as usize;
    match ins.op {
        Op::PushConst => f.stack.push(chunk.constants[a].quick_clone()),
        Op::PushBool => f.stack.push(Value::Bool(ins.a != 0)),
        Op::LoadLocal => f.stack.push(f.slots[a].quick_clone()),
        Op::StoreLocal => f.slots[a] = f.pop(),
        Op::Binary(kind) => {
            let [.., x, y] = &mut f.stack[..] else { unreachable!("both operands are there") };
            let (Value::Num(p), Value::Num(q)) = (&*x, &*y) else { return false };
            let Some(v) = quick_binary(kind, *p, *q) else { return false };
            *x = v;
            f.stack.pop();
        }
        Op::Jump => {
            f.pc = a;
            return true;
        }
        Op::JumpIfFalse | Op::JumpIfTrue => {
            if truthy(&f.pop()) == (ins.op == Op::JumpIfTrue) {
                f.pc = a;
                return true;
            }
        }
        _ => return false,
    }
    f.pc += 1;
    true
}
fn step(ev: &mut Evaluator, f: &mut VmFrame, chunk: &Rc<CompiledChunk>, ins: &Instruction) -> EvalResult<Step> {
    let a = ins.a as usize;
    let pos = ins.position();
    match ins.op {
        Op::PushConst | Op::PushBool | Op::LoadLocal | Op::StoreLocal | Op::Jump | Op::JumpIfFalse | Op::JumpIfTrue => {
            unreachable!("quick_step does these")
        }
        Op::UnknownRef => {
            let what = if ins.b != 0 { "module" } else { "function" };
            ev.warn(&format!("Ignoring unknown {what} '{}'", chunk.names[a]), pos);
            f.stack.push(Value::Undef);
        }
        Op::BindReference => {
            let v = bind_reference(f.pop(), f.ctx());
            f.stack.push(v);
        }
        Op::LoadDyn => {
            let name = &chunk.names[a];
            let ctx = f.ctx();
            let mut v = ctx.let_.find(name).or_else(|| ctx.dyn_.find(name));
            if v.is_none() {
                v = ev.library_dollar_default(name, ctx)?;
            }
            if v.is_none() && ins.b != 0 {
                ev.warn(&format!("Ignoring unknown variable \"{name}\""), pos);
            }
            f.stack.push(v.unwrap_or_default());
        }
        Op::StoreDyn => {
            let v = f.pop();
            f.ctx().dyn_.assign(&chunk.names[a], v);
        }
        Op::WarnDuplicateLet => {
            let v = f.pop();
            ev.warn_duplicate_let(&chunk.names[a], &v, pos);
        }
        Op::LoadFree | Op::LoadFreeNoWarn => {
            let v = ev.eval_identifier(&chunk.names[a], pos, f.ctx(), ins.op == Op::LoadFree)?;
            f.stack.push(v);
        }
        Op::LoadUpvalue => {
            let v = f.ctx().let_.find(&chunk.upvalues[a].name);
            f.stack.push(v.unwrap_or_default());
        }
        Op::MakeClosure => {
            let site = &chunk.closures[a];
            let ctx = f.ctx();
            let trail = if site.capture_let { ctx.let_.open_child(false) } else { TrailView::make_root() };
            for c in site.captures.iter().filter(|c| !c.is_self) {
                trail.set(&c.name, captured_value(f, chunk, c));
            }
            let closure = Rc::new(Closure {
                node: Some(site.node.clone()),
                captured_let: Some(trail.clone()),
                scope: ctx.scope_of(&site.node),
                ..Default::default()
            });
            for c in site.captures.iter().filter(|c| c.is_self) {
                trail.set(&c.name, Value::Closure(closure.clone()));
            }
            f.stack.push(Value::Closure(closure));
        }
        Op::MakeModuleClosure => {
            let site = &chunk.module_closures[a];
            let ctx = f.ctx();
            let trail = ctx.let_.open_child(false);
            for c in &site.captures {
                trail.set(&c.name, captured_value(f, chunk, c));
            }
            let closure = Closure {
                captured_let: Some(trail),
                scope: ctx.scope_of(&site.node),
                module_decl: Some(site.node.as_::<ModuleLiteral>().decl.node().clone()),
                module_literal: Some(site.node.clone()),
                ..Default::default()
            };
            f.stack.push(Value::Closure(Rc::new(closure)));
        }
        Op::PatchClosureCapture => {
            let trail = f.slots[a].as_closure().and_then(|c| c.captured_let.as_ref()).expect("a function literal");
            trail.set(&chunk.names[ins.b as usize], f.slots[ins.c as usize].clone());
        }
        Op::Range => {
            let (step, end, start) = (f.pop(), f.pop(), f.pop());
            let v = ev.apply_range((&start, &step, &end), ins.a != 0, pos);
            f.stack.push(v);
        }
        Op::Index => {
            let (index, obj) = (f.pop(), f.pop());
            f.stack.push(apply_index(&obj, &index));
        }
        Op::Member => {
            let obj = f.pop();
            let name = &chunk.names[a];
            let as_function = ins.b == 1;
            let usage = if as_function { MemberUse::Function } else { MemberUse::Value };
            let mut miss = false;
            let v = ev.apply_member(&obj, name, usage, Some(&mut miss));
            let absent = || ins.b == 2 && obj.as_object().is_some_and(|o| o.find(name).is_none());
            if !as_function && v.is_undef() && (miss || absent()) {
                ev.warn(&format!("Ignoring unknown variable \"{}\"", chunk.names[ins.c as usize]), pos);
            }
            f.stack.push(v);
        }
        Op::Unary(kind) => {
            let v = f.pop();
            f.stack.push(ev.apply_unary(kind, &v, pos)?);
        }
        Op::Binary(kind) => {
            let (y, x) = (f.pop(), f.pop());
            f.stack.push(ev.apply_binary(kind, &x, &y, pos)?);
        }
        Op::OpenLocalScope => {
            f.slots[a..a + ins.b as usize].fill(Value::Undef);
            if ins.c > 0 {
                let let_ = f.ctx().let_.open_child(false);
                for (name, slot) in &chunk.late_lets[ins.c as usize - 1].outer {
                    let_.set(name, f.slots[*slot].clone());
                }
                let inner = EvalContext { let_, ..f.ctx().clone() };
                f.ctx_chain.push(inner);
            }
        }
        Op::StoreLetLocal => {
            f.slots[a] = f.pop();
            f.ctx().let_.set(&chunk.names[ins.b as usize], f.slots[a].clone());
        }
        Op::BuildList => {
            let items = f.stack.split_off(f.stack.len() - a);
            f.stack.push(Value::list(items));
        }
        Op::AccumOpen => f.accums.push(ListBuilder::default()),
        Op::AccumAppendOne => {
            let v = f.pop();
            f.accums.last_mut().expect("an open list").push(v);
        }
        Op::AccumAppendEach => {
            let v = f.pop();
            f.accums.last_mut().expect("an open list").append_each(&v);
        }
        Op::AccumClose => {
            let items = f.accums.pop().expect("an open list").finish();
            f.stack.push(Value::List(items));
        }
        Op::AccumMergeEach => {
            let items = f.accums.pop().expect("an open list").finish();
            let outer = f.accums.last_mut().expect("the list around it");
            items.iter().for_each(|v| outer.append_each(v));
        }
        Op::IterMaterialize => {
            let v = f.pop();
            f.iters[a] = materialize(ev, &v, pos);
        }
        Op::IterNext => {
            let (values, i) = &mut f.iters[ins.b as usize];
            let Some(v) = values.get(*i) else {
                f.pc = ins.c as usize;
                return Ok(Step::Jumped);
            };
            *i += 1;
            f.slots[a] = v;
        }
        Op::CheckIterLimit => {
            let count = f.slots[a].as_num().unwrap_or(0.0) + 1.0;
            f.slots[a] = Value::Num(count);
            if count > f64::from(ins.b) {
                let node = ins.node.as_ref().expect("the loop");
                let error = |ev: &mut Evaluator, _: &mut VmFrame| {
                    ev.error("C-style for loop exceeded maximum iteration count", node)
                };
                return Err(shown(ev, f, error));
            }
        }
        Op::CallFn => return call_static(ev, f, &chunk.calls[a]),
        Op::CallFnTail => {
            let site = &chunk.calls[a];
            let decl = site.decl.as_ref().expect("a known function");
            shown(ev, f, |ev, _| warn_planned(ev, site));
            let callee = Callee { name: &site.name, decl, captured: None, call: &site.call };
            let args_at = f.stack.len() - site.arg_names.len();
            let own_ctx = if f.hop_eligible { ev.isolated_call_ctx(decl, f.ctx(), None) } else { None };
            if let Some(ctx) = own_ctx {
                hop(ev, f, &callee, Some((site, args_at)), &BoundArgs::default(), ctx)?;
                return Ok(Step::Hopped);
            }
            return shown(ev, f, |ev, f| enter_planned(ev, f, &callee, site));
        }
        Op::CallDynamic | Op::CallDynamicTail => return call_dynamic(ev, f, chunk, ins),
        Op::Echo => {
            let site = &chunk.echoes[a];
            let args = f.stack.split_off(f.stack.len() - ins.b as usize);
            let pairs: Vec<NamedValue> = site.arg_names.iter().cloned().zip(args).collect();
            ev.emit_echo(&pairs);
            if let Some(stmt) = &site.statement {
                let children = &stmt.as_::<ModularArgs>().children;
                if !children.is_empty() {
                    // A block of its own.
                    ev.eval_children(children, &f.ctx().child_ctx(CtxOverrides::default()))?;
                }
            }
        }
        Op::ProfileTimeStart => {
            let node = ins.pos.as_ref().expect("the profile_time()");
            ev.warn_unexpected_args(&["label"], &node.as_::<ArgsBody>().arguments, None);
            let args = f.stack.split_off(f.stack.len() - ins.b as usize);
            let given = [ins.a, ins.c].into_iter().filter_map(|i| args.get(usize::try_from(i).ok()?));
            let label = given.clone().find(|v| !v.is_undef()).cloned();
            f.stack.push(label.unwrap_or_default());
            f.stack.push(Value::Num(now_ms()));
        }
        Op::ProfileTimeEnd => {
            let now = now_ms();
            let (result, start, label) = (f.pop(), f.pop(), f.pop());
            let label = profile_label(&label, ins.pos.as_ref().expect("a position"));
            ev.echo_line(&format!("PROFILE: {label}: {}", format_ms(now - to_double_lenient(&start))));
            f.stack.push(result);
        }
        Op::CallModule => {
            let site = &chunk.module_calls[a];
            let node = site.call.node();
            if ev.debugging() {
                ev.check_debug(node, &at_statement(f.ctx(), node), false, false, false)?;
            }
            return call_module(ev, f, &site.decl, &site.call, &site.name, None);
        }
        Op::CallModuleValue => {
            let node = &chunk.native_statements[a];
            let call = Call::new(node.clone());
            let ctx = at_statement(f.ctx(), node);
            ev.check_debug(node, &ctx, false, false, false)?;
            let name = &call.name.name;
            let v = if ins.b != 0 {
                let obj = f.pop();
                ev.apply_member(&obj, name, MemberUse::Module, None)
            } else {
                ev.eval_identifier(name, Some(&node.position), &ctx, false)?
            };
            let Some(m) = v.as_closure().filter(|c| c.is_module()) else {
                let full = call.receiver.as_ref().map(|r| format!("{r}.{name}"));
                ev.warn_unknown_module(full.as_deref().unwrap_or(name), node);
                return Ok(Step::Next);
            };
            let Some(decl) = &m.module_decl else {
                ev.call_builtin_value(&m.builtin_module, &call, &ctx)?;
                return Ok(Step::Next);
            };
            let own = &decl.as_::<ModuleDeclaration>().name.name;
            let shown_name = if own.is_empty() { name } else { own };
            return call_module(ev, f, decl, &call, shown_name, m.captured_let.as_ref());
        }
        Op::CallChildren => {
            let node = &chunk.native_statements[a];
            let ctx = at_statement(f.ctx(), node);
            ev.check_debug(node, &ctx, false, false, false)?;
            let rands_before = ev.rands_calls;
            let (args, inner) = resolve_call_args(ev, &Call::new(node.clone()), &ctx)?;
            if let Some(forward) = ev.prepare_children(&args, &inner, Some(&node.position))? {
                check_depth(ev, || "Recursion too deep while forwarding children()".into(), node)?;
                ev.tree_stack.push(vec![]);
                let chunk = ev.list_chunk(&forward.nodes);
                let mut frame = new_frame(ev, &chunk, forward.ctx);
                frame.splice = Some((rands_before, node.clone()));
                return Ok(Step::Call(frame));
            }
        }
        Op::PushBuiltinWrap => {
            let site = &chunk.wraps[a];
            let rands_before = ev.rands_calls;
            let (params, inner) = wrap_params(ev, f, site)?;
            f.ctx_chain.extend(inner);
            ev.tree_stack.push(vec![]);
            f.wraps.push(PendingWrap { params, rands_before, saved_measuring: ev.measuring });
            ev.measuring |= site.kind == WrapKind::Measure;
        }
        Op::PopBuiltinWrap => {
            let site = &chunk.wraps[a];
            let pending = f.wraps.pop().expect("a builtin with children");
            if site.kind != WrapKind::Modifier {
                f.ctx_chain.pop();
            }
            let children = ev.tree_stack.pop().unwrap_or_default();
            if site.kind == WrapKind::Measure {
                let v = ev.measure_tree(&children, &site.node);
                ev.measuring = pending.saved_measuring;
                f.stack.push(v?);
            } else {
                ev.add_tree_node(CsgNode::new(pending.params, children), site.tag, &site.node, pending.rands_before)?;
            }
        }
        Op::PushCsgWrap => {
            let site = &chunk.csg_wraps[a];
            let rands_before = ev.rands_calls;
            if site.has_args {
                let inner = resolve_call_args(ev, &Call::new(site.node.clone()), f.ctx())?.1;
                f.ctx_chain.push(inner);
            }
            ev.tree_stack.push(vec![]);
            f.csgs.push(PendingCsg {
                rands_before,
                group_sizes: vec![],
                empty_is_a_group: vec![],
                background_stmt: vec![],
                group_start: 0,
            });
        }
        Op::CsgGroupStart => f.csgs.last_mut().expect("an operation").group_start = ev.tree_top_len(),
        Op::CsgGroupEnd => {
            let p = f.csgs.last_mut().expect("an operation");
            p.group_sizes.push(Value::Num((ev.tree_top_len() - p.group_start) as f64));
            p.empty_is_a_group.push(Value::Bool(ins.a & 1 != 0 || (ins.a & 4 != 0 && ev.last_if_taken)));
            p.background_stmt.push(Value::Bool(ins.a & 2 != 0));
        }
        Op::CsgGroupChildren => {
            let call = &chunk.native_statements[a];
            for stmt in ev.expand_child_statements(std::slice::from_ref(call), f.ctx())? {
                let before = ev.tree_top_len();
                ev.eval_children(&[stmt], f.ctx())?;
                let p = f.csgs.last_mut().expect("an operation");
                p.group_sizes.push(Value::Num((ev.tree_top_len() - before) as f64));
                p.empty_is_a_group.push(Value::Bool(false));
                p.background_stmt.push(Value::Bool(false));
            }
        }
        Op::PopCsgWrap => {
            let site = &chunk.csg_wraps[a];
            let p = f.csgs.pop().expect("an operation");
            if site.has_args {
                f.ctx_chain.pop();
            }
            let children = ev.tree_stack.pop().unwrap_or_default();
            let mut params = CsgParams::from([
                ("group_sizes", Value::list(p.group_sizes)),
                ("empty_is_a_group", Value::list(p.empty_is_a_group)),
                ("background_stmt", Value::list(p.background_stmt)),
            ]);
            if site.include_op_param {
                params.insert("op", site.op.into());
            }
            ev.add_tree_node(CsgNode::new(params, children), site.op, &site.node, p.rands_before)?;
        }
        Op::SetLastIfTaken => ev.last_if_taken = ins.a != 0,
        Op::CallBuiltinModule => {
            let (resolve, call) = &chunk.builtin_modules[a];
            let ctx = at_statement(f.ctx(), call.node());
            ev.check_debug(call.node(), &ctx, false, false, false)?;
            ev.call_builtin_module(*resolve, &call.name.name, call, &ctx)?;
        }
        Op::NativeStatement => {
            let node = &chunk.native_statements[a];
            ev.check_debug(node, &at_statement(f.ctx(), node), false, false, false)?;
        }
        Op::OpenExprScope => {
            let inner = f.ctx().let_child_ctx();
            f.ctx_chain.push(inner);
        }
        Op::OpenLetScope => {
            let inner = f.ctx().child_ctx(CtxOverrides::default());
            f.ctx_chain.push(inner);
        }
        Op::CloseExprScope => drop(f.ctx_chain.pop()),
        Op::StoreLetVar => {
            let v = f.pop();
            let name = &chunk.names[a];
            if name.starts_with('$') {
                f.ctx().dyn_.assign(name, v);
            } else {
                f.ctx().let_.set(name, v);
            }
        }
        Op::Cover => ev.cover_hit(&chunk.native_statements[a]),
        Op::NotCode => return Err(ev.not_code(ins.pos.as_ref().expect("its node"))),
        Op::CheckDebugStatement | Op::NativeCheckDebugExprLevel => {
            let expr_level = ins.op == Op::NativeCheckDebugExprLevel;
            if !expr_level {
                // A loop that came round to the statement did not come round within it.
                f.stop_line = -1;
                f.stop_pc = f.pc;
            }
            ev.check_debug(&chunk.native_statements[a], f.ctx(), false, expr_level, false)?;
        }
        Op::StoreModuleVar => {
            let v = f.pop();
            let node = ins.pos.as_ref().expect("the assignment");
            ev.assign(node, v, f.ctx());
        }
        Op::AssertPass => {
            let site = &chunk.asserts[a];
            ev.warn_assert_args(&site.node, &site.layout);
            if site.is_statement {
                let children = &site.node.as_::<ModularArgs>().children;
                if !children.is_empty() {
                    // A block of its own.
                    ev.eval_children(children, &f.ctx().child_ctx(CtxOverrides::default()))?;
                }
            }
        }
        Op::AssertFail => {
            let site = &chunk.asserts[a];
            let mut message = None;
            for i in (0..assert_arguments(&site.node).len()).rev().filter(|i| Some(*i) != site.layout.cond) {
                let v = f.pop();
                if Some(i) == site.layout.msg {
                    message = Some(v);
                }
            }
            return Err(ev.fail_assert(&site.node, &site.layout, message.as_ref()));
        }
        Op::NativeCondJumpIfFalse => {
            if !truthy(&ev.eval_expr(&chunk.native_exprs[a], f.ctx())?) {
                f.pc = ins.b as usize;
                return Ok(Step::Jumped);
            }
        }
        Op::NativeIterMaterialize => {
            let v = ev.eval_expr(&chunk.native_exprs[a], f.ctx())?;
            f.iters[ins.b as usize] = materialize(ev, &v, pos);
        }
        Op::ForIterNext => {
            let (values, i) = &mut f.iters[ins.b as usize];
            let Some(v) = values.get(*i) else {
                f.pc = ins.c as usize;
                return Ok(Step::Jumped);
            };
            *i += 1;
            let inner = f.ctx().child_ctx(CtxOverrides::default());
            inner.let_.set(&chunk.names[a], v);
            f.ctx_chain.push(inner);
            if let Some(node) = &ins.node {
                ev.check_debug(node, f.ctx(), false, false, false)?;
            }
        }
        Op::ForIterEnd => {
            f.ctx_chain.pop();
            f.pc = a;
            return Ok(Step::Jumped);
        }
    }
    Ok(Step::Next)
}

#[inline(always)]
fn quick_binary(kind: NodeKind, x: f64, y: f64) -> Option<Value> {
    Some(match kind {
        NodeKind::AdditionOp => Value::Num(x + y),
        NodeKind::SubtractionOp => Value::Num(x - y),
        NodeKind::MultiplicationOp => Value::Num(x * y),
        NodeKind::DivisionOp => Value::Num(x / y),
        NodeKind::LessThanOp => Value::Bool(x < y),
        NodeKind::GreaterThanOp => Value::Bool(x > y),
        NodeKind::LessThanOrEqualOp => Value::Bool(x <= y),
        NodeKind::GreaterThanOrEqualOp => Value::Bool(x >= y),
        _ => return None,
    })
}
/// A variable of this frame, or one that its own function has captured.
fn captured_value(f: &VmFrame, chunk: &CompiledChunk, c: &UpvalueRef) -> Value {
    let own = c.target.as_ref().map(Arc::as_ptr) == chunk.self_decl.as_ref().map(Arc::as_ptr);
    match f.slots.get(c.slot).filter(|_| own) {
        Some(v) => v.clone(),
        None => f.ctx().let_.find(&c.name).unwrap_or_default(),
    }
}
fn enter_planned(ev: &mut Evaluator, f: &mut VmFrame, callee: &Callee, site: &CallSite) -> EvalResult<Step> {
    let at = f.stack.len() - site.arg_names.len();
    let ctx = f.ctx_chain.last().expect("a context");
    let frame = function_frame(ev, callee, Args::Planned(site, &mut f.stack[at..]), ctx)?;
    f.stack.truncate(at);
    Ok(Step::Call(frame))
}
fn call_static(ev: &mut Evaluator, f: &mut VmFrame, site: &CallSite) -> EvalResult<Step> {
    if let Some(decl) = &site.decl {
        warn_planned(ev, site);
        let callee = Callee { name: &site.name, decl, captured: None, call: &site.call };
        return enter_planned(ev, f, &callee, site);
    }
    let at = f.stack.len() - site.arg_names.len();
    let ctx = f.ctx_chain.last().expect("a context");
    let args = f.stack.drain(at..);
    use crate::bytecode::Callee::*;
    let v = match site.callee {
        Import => b::import::import_as_value(ev, &call_args(site, args), &site.call, ctx)?,
        Object => fb::merge_object_args(ev, &named_values(site, args), Some(&site.call.position)),
        RenderModule => ev.eval_render_module(named_values(site, args), ctx, &site.call, site.lookup_scope)?,
        FunctionRef => ev.eval_function_ref(&named_values(site, args), ctx, &site.call, site.lookup_scope),
        ModuleRef => ev.eval_module_ref(&named_values(site, args), ctx, &site.call, site.lookup_scope),
        Fragments => fb::builtin_fragments(ev, &call_args(site, args), ctx, &site.call),
        Builtin | User => {
            let id = site.builtin.expect("a builtin function");
            let mut given = std::mem::take(&mut ev.spare_args);
            fill_args(&mut given, site, args);
            let v = fb::eval_builtin_resolved(ev, id, site.declared, &site.name, &given, &site.call);
            given.positional.clear();
            given.named.clear();
            ev.spare_args = given;
            v?
        }
    };
    f.stack.push(v);
    Ok(Step::Next)
}
/// The value under the arguments is called.
fn call_dynamic(ev: &mut Evaluator, f: &mut VmFrame, chunk: &Rc<CompiledChunk>, ins: &Instruction) -> EvalResult<Step> {
    let site = &chunk.calls[ins.a as usize];
    let mut args = f.stack.split_off(f.stack.len() - site.arg_names.len() - 1).into_iter();
    let callee = args.next().unwrap_or_default();
    let named = named_values(site, args);
    let Some(closure) = callee.as_closure() else {
        let text = if site.name.is_empty() {
            format!("Can't call function on {}", osc_type_name(&callee))
        } else {
            format!("Ignoring unknown function '{}'", site.name)
        };
        shown(ev, f, |ev, _| ev.warn(&text, ins.position()));
        f.stack.push(Value::Undef);
        return Ok(Step::Next);
    };
    let Some(literal) = &closure.node else {
        let v = shown(ev, f, |ev, f| ev.call_closure(closure, named, f.ctx(), &site.call))?;
        f.stack.push(v);
        return Ok(Step::Next);
    };
    let params = &literal.as_::<FunctionLiteral>().parameters;
    let bound = shown(ev, f, |ev, _| ev.bind_values(params, named, Some(&site.call.position)));
    let captured = closure.captured_let.as_ref();
    let callee = Callee { name: &"<function literal>".into(), decl: literal, captured, call: &site.call };
    if ins.op == Op::CallDynamicTail && f.hop_eligible {
        if let Some(ctx) = ev.isolated_call_ctx(literal, f.ctx(), captured) {
            hop(ev, f, &callee, None, &bound, ctx)?;
            return Ok(Step::Hopped);
        }
    }
    shown(ev, f, |ev, f| Ok(Step::Call(function_frame(ev, &callee, Args::Bound(&bound), f.ctx())?)))
}
fn call_module(
    ev: &mut Evaluator,
    f: &VmFrame,
    decl: &NodeRef,
    call: &Call,
    name: &SharedString,
    captured: Option<&TrailView<Value>>,
) -> EvalResult<Step> {
    let bound = ev.bind_args(&decl.as_::<ModuleDeclaration>().parameters, &call.arguments, f.ctx())?;
    let ctx = ev.module_ctx(decl, &call.children, f.ctx(), bound, captured)?;
    ev.tree_stack.push(vec![]);
    module_frame(ev, decl, ctx, name, call.node()).map(Step::Call)
}
/// The parameters of a builtin with children, and the context its children see if not this one.
fn wrap_params(
    ev: &mut Evaluator,
    f: &VmFrame,
    site: &BuiltinWrapSite,
) -> EvalResult<(CsgParams, Option<EvalContext>)> {
    let ctx = f.ctx();
    if site.kind == WrapKind::Modifier {
        return Ok(Default::default());
    }
    if site.kind == WrapKind::Measure {
        let (_, inner) = resolve_arg_list(ev, &site.node.as_::<RenderExpression>().arguments, ctx)?;
        for (name, slot) in &site.captured_locals {
            inner.let_.set(name, f.slots[*slot].clone());
        }
        return Ok((CsgParams::new(), Some(inner)));
    }
    let call = Call::new(site.node.clone());
    let compute: fn(&mut Evaluator, &Call, &EvalContext) -> EvalResult<WrapParams> = match site.kind {
        WrapKind::Transform => b::transforms::transform_params,
        WrapKind::Color => b::color::color_params,
        WrapKind::LinearExtrude => b::extrude::linear_extrude_params,
        WrapKind::RotateExtrude => b::extrude::rotate_extrude_params,
        WrapKind::Projection => b::extrude::projection_params,
        WrapKind::Offset => b::extrude::offset_params,
        WrapKind::Roof => |ev, call, ctx| {
            let (args, inner) = resolve_call_args(ev, call, ctx)?;
            Ok((b::roof::roof_params(ev, &args, &inner, Some(call.position()))?, inner))
        },
        _ => |ev, call, ctx| Ok((CsgParams::new(), resolve_call_args(ev, call, ctx)?.1)),
    };
    let (params, inner) = compute(ev, &call, ctx)?;
    Ok((params, Some(inner)))
}

// --- from native code ---

/// Runs the body of a call that is on the call stack already. `inner` is the context of the body.
pub fn run_function(
    ev: &mut Evaluator,
    chunk: Rc<CompiledChunk>,
    bound: BoundArgs,
    inner: &EvalContext,
    caller: &EvalContext,
) -> EvalResult<Value> {
    let mut f = new_frame(ev, &chunk, inner.clone());
    f.hop_eligible = true;
    let frame = &mut *f;
    bind(&chunk, Args::Bound(&bound), &mut frame.slots, &mut frame.bound, &frame.ctx_chain[0]);
    apply_defaults(ev, &mut f, caller, false)?;
    drive(ev, f)
}
pub fn run_expr_chunk(ev: &mut Evaluator, chunk: Rc<CompiledChunk>, ctx: &EvalContext) -> EvalResult<Value> {
    let f = new_frame(ev, &chunk, ctx.let_child_ctx());
    drive(ev, f)
}
pub fn run_module_body(ev: &mut Evaluator, chunk: Rc<CompiledChunk>, ctx: &EvalContext) -> EvalResult<()> {
    let f = new_frame(ev, &chunk, ctx.clone());
    drive(ev, f).map(drop)
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    fn parsed(code: &str) -> (NodeList, EvalContext) {
        let ast = get_ast_from_string(code, false, "<string>").unwrap();
        let ctx = EvalContext::make_root(&build_scopes(&ast));
        (ast, ctx)
    }

    #[test]
    fn BcovLimits__TooDeepInAStatementListWithNoCodeIsStillAnError() {
        let (ast, ctx) = parsed("function f() = 1;");
        let mut ev = Evaluator::default();
        ev.vm_native_depth = MAX_NATIVE_DEPTH;
        let e = ev.eval_children(&ast, &ctx).expect_err("too deep");
        assert_eq!(e.to_string(), "ERROR: Recursion too deep (native call stack)");
    }

    #[test]
    fn BcovLimits__AModuleOrChildrenPastTheCallLimitIsALocatedError() {
        // A million functions deep already, with room for `room` frames more. Built here because making the
        // calls takes seconds; the run only goes down to its own frame.
        let (ast, ctx) = parsed("module m() children();\nm() cube(1);");
        let mut ev = Evaluator::default();
        let mut run = |room| {
            ev.vm_call_stack.resize_with(MAX_CALL_DEPTH - room, Default::default);
            let r = ev.evaluate(&ast, &ctx, &Default::default(), true);
            r.map_or_else(|e| e.to_string(), |_| "<no error>".into())
        };
        assert_eq!(run(3), "<no error>"); // the file, m and its children
        let e = run(2);
        let start = "ERROR: Recursion too deep while forwarding children() in file <string>, line 1";
        assert!(e.starts_with(start), "{e}");
        let e = run(1);
        assert!(e.starts_with("ERROR: Recursion detected calling module 'm' in file <string>, line 1"), "{e}");
    }
}
