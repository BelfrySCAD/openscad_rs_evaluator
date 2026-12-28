//! From the syntax tree to bytecode.

use crate::builtins::booleans::empty_statement_is_an_operand;
use crate::bytecode::*;
use crate::call_args::{arg_expr, arg_name, Call};
use crate::dispatch::{builtin_kind, builtin_param_names, resolve_fn};
use crate::eval_context::ScopeCell;
use crate::eval_error::ArgWarningTracker;
use crate::evaluator::{assert_layout, function_reference, module_reference, undef_probe_target};
use crate::function_builtins::BuiltinFnId;
use crate::reassign::merge_reassignments;
use crate::user_calls::{declared_in_module, is_declaration, is_separating_children_call};
use crate::value::{unescape_string_literal, Closure, Value};
use openscad_rs_parser::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const MAX_C_FOR_ITERATIONS: i32 = 1_000_000;

/// What the compiled code depends on besides the syntax tree.
pub struct Setup {
    pub scopes: Option<ScopeCell>,
    /// Emit `Op::Cover` for every statement and every branch.
    pub coverage: bool,
}
impl Setup {
    fn table(&self) -> Arc<ScopeTable> {
        self.scopes.as_ref().map(|s| s.borrow().clone()).unwrap_or_default()
    }
}

pub fn compile_function(decl: &NodeRef, setup: &Setup) -> CompiledChunk {
    let d = decl.as_::<FunctionDeclaration>();
    let table = setup.table();
    compile_function_like(&table, setup.coverage, table.get(decl), Some(decl), vec![], &d.parameters, &d.expr)
}
pub fn compile_expr(expr: &NodeRef, scope: Option<ScopeId>, setup: &Setup) -> CompiledChunk {
    compile_function_like(&setup.table(), setup.coverage, scope, None, vec![], &[], expr)
}
pub fn compile_module_body(decl: &NodeRef, setup: &Setup) -> CompiledChunk {
    let scope = setup.table().get(decl);
    compile_body(&decl.as_::<ModuleDeclaration>().children, scope, Some(decl), setup)
}
pub fn compile_statements(stmts: &[NodeRef], scope: Option<ScopeId>, setup: &Setup) -> CompiledChunk {
    compile_body(stmts, scope, None, setup)
}
fn compile_body(
    stmts: &[NodeRef],
    scope: Option<ScopeId>,
    self_decl: Option<&NodeRef>,
    setup: &Setup,
) -> CompiledChunk {
    let table = setup.table();
    let mut c = Compiler::new(&table, setup.coverage, scope, self_decl, vec![]);
    c.chunk.self_decl = self_decl.cloned();
    c.chunk.is_module = true;
    c.statement_list(stmts);
    c.finish()
}

fn compile_function_like(
    table: &ScopeTable,
    coverage: bool,
    scope: Option<ScopeId>,
    self_decl: Option<&NodeRef>,
    enclosing: Vec<Level>,
    params: &[Typed<ParameterDeclaration>],
    body: &NodeRef,
) -> CompiledChunk {
    let mut c = Compiler::new(table, coverage, scope, self_decl, enclosing);
    c.chunk.self_decl = self_decl.cloned();
    let mut locals = Locals::default();
    locals.push();
    for p in params {
        let name = &p.name.name;
        let is_dyn = name.starts_with('$');
        let slot = if is_dyn { 0 } else { c.declare_local(&mut locals, name) };
        c.chunk.params.push(Param { name: name.clone(), slot, is_dyn });
    }
    let end_of_params = c.chunk.num_slots;
    c.in_body = false;
    for p in params {
        if let Some(default) = &p.default_value {
            // A default sees no parameter.
            c.expr(default, &mut Locals::default(), false);
        }
        let code = std::mem::take(&mut c.out);
        c.chunk.default_code.push(code);
    }
    c.in_body = true;
    c.expr(body, &mut locals, true);
    if self_decl.is_some() {
        c.mark_stop(0, body);
    }
    c.close_slots(0..end_of_params, 0); // Not the slots of the defaults, which follow.
    c.finish()
}

fn is_clause(kind: NodeKind) -> bool {
    use NodeKind::*;
    matches!(kind, ListCompIf | ListCompIfElse | ListCompFor | ListCompCFor | ListCompLet | ListCompEach)
}
fn repeats_earlier_name(assignments: &[Typed<Assignment>], i: usize) -> bool {
    assignments[..i].iter().any(|a| a.name.name == assignments[i].name.name)
}
fn same_node(a: &Option<NodeRef>, b: Option<&NodeRef>) -> bool {
    a.as_ref().map(Arc::as_ptr) == b.map(Arc::as_ptr)
}

/// The literal that `expr` is. Not the literals of a ternary: its condition runs before any of
/// them is made.
fn function_literal(expr: &NodeRef) -> Option<&NodeRef> {
    match &expr.data {
        NodeData::CommentedExpr(c) => function_literal(&c.expr),
        NodeData::FunctionLiteral(_) => Some(expr),
        _ => None,
    }
}

/// Which argument of a call goes to which of the function's parameters.
fn plan_arguments(names: &[Option<SharedString>], params: &[Typed<ParameterDeclaration>]) -> Vec<ArgBind> {
    let mut is_bound = vec![false; params.len()];
    let mut tracker = ArgWarningTracker::default();
    let mut next = 0;
    let mut warned = false;
    let bind = |b: &mut ArgBind, name: &SharedString, is_bound: &mut [bool]| {
        for (i, _) in params.iter().enumerate().filter(|(_, p)| p.name.name == *name) {
            is_bound[i] = true;
            match b.param {
                None => b.param = Some(i),
                Some(_) => b.also.push(i),
            }
        }
    };
    let plan = |arg: &Option<SharedString>| {
        let mut b = ArgBind::default();
        if let Some(name) = arg {
            bind(&mut b, name, &mut is_bound);
            b.named_warning = Some(tracker.named(name, b.param.is_some()));
            b.to_dyn = b.param.is_none() && name.starts_with('$');
            return b;
        }
        while is_bound.get(next) == Some(&true) {
            next += 1;
        }
        if let Some(p) = params.get(next) {
            bind(&mut b, &p.name.name, &mut is_bound);
            tracker.positional(&p.name.name);
        } else {
            b.too_many = !std::mem::replace(&mut warned, true);
        }
        next += 1;
        b
    };
    names.iter().map(plan).collect()
}

/// The names in scope that have slots, innermost last.
#[derive(Default)]
struct Locals(Vec<Frame>);
#[derive(Default)]
struct Frame {
    slots: Vec<(SharedString, usize)>,
    /// The names a let() list is going to declare here, and whether a literal has used one before.
    /// The list's own expressions do not see one before it is declared; a literal in them means
    /// that variable by it (`LateLetSite`).
    late: Vec<(SharedString, Cell<bool>)>,
}
impl Locals {
    fn push(&mut self) {
        self.0.push(Frame::default());
    }
    fn pop(&mut self) {
        self.0.pop();
    }
    fn declare(&mut self, name: &SharedString, slot: usize) {
        let frame = self.0.last_mut().expect("a frame to declare in");
        frame.slots.retain(|(n, _)| n != name);
        frame.slots.push((name.clone(), slot));
    }
    fn resolve(&self, name: &SharedString) -> Option<usize> {
        self.resolve_outside(0, name)
    }
    /// `resolve` without the innermost `skip` frames.
    fn resolve_outside(&self, skip: usize, name: &SharedString) -> Option<usize> {
        self.0.iter().rev().skip(skip).find_map(|f| f.slot(name))
    }
    fn expect(&mut self, list: &[Typed<Assignment>]) {
        let frame = self.0.last_mut().expect("a frame to declare in");
        frame.late = list.iter().map(|a| (a.name.name.clone(), Cell::new(false))).collect();
    }
    /// What a literal made here means by `name`: a slot; `Some(None)` for a late one, which is noted.
    fn resolve_for_literal(&self, name: &SharedString) -> Option<Option<usize>> {
        self.0.iter().rev().find_map(|f| {
            let late = || f.late.iter().find(|(n, _)| n == name).map(|(_, used)| used.set(true));
            f.slot(name).map(Some).or_else(|| late().map(|_| None))
        })
    }
    /// The names of the innermost list that a literal has used late, with their slots.
    fn late_names(&self) -> Vec<(SharedString, usize)> {
        let frame = self.0.last().expect("the frame of the list");
        let used = frame.late.iter().filter(|(_, used)| used.get());
        used.filter_map(|(n, _)| Some((n.clone(), frame.slot(n)?))).collect()
    }
    /// Every name a literal made here can see, some more than once.
    fn names(&self) -> impl Iterator<Item = &SharedString> {
        self.0.iter().flat_map(|f| f.slots.iter().map(|(n, _)| n).chain(f.late.iter().map(|(n, _)| n)))
    }
    fn flatten(&self) -> impl Iterator<Item = (SharedString, usize)> + '_ {
        self.0.iter().flat_map(|f| &f.slots).cloned()
    }
}
impl Frame {
    fn slot(&self, name: &SharedString) -> Option<usize> {
        self.slots.iter().find(|(n, _)| n == name).map(|(_, slot)| *slot)
    }
}
/// A function around the one being compiled.
#[derive(Clone)]
struct Level<'a> {
    decl: Option<NodeRef>,
    locals: &'a Locals,
}

struct Compiler<'a> {
    chunk: CompiledChunk,
    /// The code being written: the body, or a parameter's default.
    out: Vec<Instruction>,
    in_body: bool,
    table: &'a ScopeTable,
    scope: Option<ScopeId>,
    self_decl: Option<&'a NodeRef>,
    enclosing: Vec<Level<'a>>,
    coverage: bool,
}

impl<'a> Compiler<'a> {
    fn new(
        table: &'a ScopeTable,
        coverage: bool,
        scope: Option<ScopeId>,
        self_decl: Option<&'a NodeRef>,
        enclosing: Vec<Level<'a>>,
    ) -> Self {
        Compiler {
            chunk: CompiledChunk::default(),
            out: vec![],
            in_body: true,
            table,
            scope,
            self_decl,
            enclosing,
            coverage,
        }
    }
    fn finish(mut self) -> CompiledChunk {
        self.chunk.body = self.out;
        self.chunk
    }

    // --- writing code ---

    fn emit(&mut self, op: Op, a: usize, b: usize) -> usize {
        self.out.push(Instruction::new(op, a as i32, b as i32));
        self.out.len() - 1
    }
    fn emit_at(&mut self, op: Op, a: usize, b: usize, pos: &NodeRef) -> usize {
        let at = self.emit(op, a, b);
        self.out[at].pos = Some(pos.clone());
        at
    }
    fn push_const(&mut self, v: Value) {
        self.chunk.constants.push(v);
        self.emit(Op::PushConst, self.chunk.constants.len() - 1, 0);
    }
    /// Lets the jump at `at` lead to the next instruction.
    fn land(&mut self, at: usize) {
        self.out[at].a = self.out.len() as i32;
    }
    fn name(&mut self, name: &SharedString) -> usize {
        self.chunk.names.push(name.clone());
        self.chunk.names.len() - 1
    }
    fn native_expr(&mut self, n: &NodeRef) -> usize {
        self.chunk.native_exprs.push(n.clone());
        self.chunk.native_exprs.len() - 1
    }
    fn native_statement(&mut self, n: &NodeRef) -> usize {
        self.chunk.native_statements.push(n.clone());
        self.chunk.native_statements.len() - 1
    }
    fn iter_list(&mut self) -> usize {
        self.chunk.num_iter_lists += 1;
        self.chunk.num_iter_lists - 1
    }
    fn cover(&mut self, n: &NodeRef) {
        if self.coverage {
            let n = self.native_statement(n);
            self.emit(Op::Cover, n, 0);
        }
    }
    fn check_debug(&mut self, op: Op, n: &NodeRef) {
        let n = self.native_statement(n);
        self.emit(op, n, 0);
    }
    fn declare_local(&mut self, locals: &mut Locals, name: &SharedString) -> usize {
        let slot = self.chunk.num_slots;
        self.chunk.num_slots += 1;
        locals.declare(name, slot);
        self.chunk.slot_names.resize(slot + 1, SharedString::default());
        self.chunk.slot_names[slot] = name.clone();
        slot
    }
    /// A debugger may stop at `node` before instruction `at`.
    fn mark_stop(&mut self, at: usize, node: &NodeRef) {
        let ins = &mut self.out[at];
        self.chunk.stop_sites.push(StopSite { node: node.clone(), next: ins.stop_site });
        ins.stop_site = self.chunk.stop_sites.len() as i32 - 1;
    }
    /// The names declared since `first` go out of scope. They came into it when first stored.
    fn close_slot_ranges(&mut self, first: usize, start_pc: usize) {
        self.close_slots(first..self.chunk.num_slots, start_pc);
    }
    fn close_slots(&mut self, slots: std::ops::Range<usize>, start_pc: usize) {
        if !self.in_body {
            return;
        }
        let names = &self.chunk.slot_names;
        self.chunk.slot_ranges.resize(names.len(), (-1, -1));
        for i in slots.start..slots.end.min(names.len()) {
            if names[i].is_empty() || self.chunk.slot_ranges[i].0 >= 0 {
                continue;
            }
            let stores = |ins: &Instruction| {
                matches!(ins.op, Op::StoreLocal | Op::StoreLetLocal | Op::IterNext) && ins.a == i as i32
            };
            let start = self.out[start_pc..].iter().position(stores).map_or(start_pc, |p| start_pc + p + 1);
            self.chunk.slot_ranges[i] = (start as i32, self.out.len() as i32);
        }
    }

    // --- expressions ---

    fn load_name(&mut self, name: &SharedString, pos: &NodeRef, locals: &Locals, warn: bool) {
        if name.starts_with('$') {
            let n = self.name(name);
            self.emit_at(Op::LoadDyn, n, warn as usize, pos);
        } else if let Some(slot) = locals.resolve(name) {
            self.emit_at(Op::LoadLocal, slot, 0, pos);
        } else if let Some(up) = self.resolve_enclosing(name) {
            self.chunk.upvalues.push(up);
            self.emit_at(Op::LoadUpvalue, self.chunk.upvalues.len() - 1, 0, pos);
        } else {
            let n = self.name(name);
            self.emit_at(if warn { Op::LoadFree } else { Op::LoadFreeNoWarn }, n, 0, pos);
        }
    }
    fn resolve_enclosing(&self, name: &SharedString) -> Option<UpvalueRef> {
        let (level, slot) = self.enclosing.iter().rev().find_map(|l| Some((l, l.locals.resolve_for_literal(name)?)))?;
        Some(UpvalueRef { target: level.decl.clone(), slot: slot?, name: name.clone(), is_self: false })
    }
    /// What a literal, or a render() whose statements are compiled apart, could read of these calls,
    /// innermost first. Each name once: one it shadows must not reach the literals around this one,
    /// which capture what it captures.
    fn capture_visible<'l>(levels: impl Iterator<Item = &'l Level<'l>>) -> Vec<UpvalueRef> {
        let mut seen: Vec<SharedString> = vec![];
        let mut captures = vec![];
        for level in levels {
            for name in level.locals.names() {
                if seen.contains(name) {
                    continue;
                }
                seen.push(name.clone());
                if let Some(Some(slot)) = level.locals.resolve_for_literal(name) {
                    captures.push(UpvalueRef { target: level.decl.clone(), slot, name: name.clone(), is_self: false });
                }
            }
        }
        captures
    }
    /// After the expressions of a let() list, which the `OpenLocalScope` at `open` began: the names
    /// a literal among them used late are bound in the context too. Whether there are any; a
    /// `CloseExprScope` must then follow the body.
    fn bind_late_names(&mut self, locals: &Locals, open: usize) -> bool {
        let late = locals.late_names();
        if late.is_empty() {
            return false;
        }
        let mut site = LateLetSite::default();
        for (name, slot) in late {
            let n = self.name(&name);
            let is_store = |ins: &&mut Instruction| ins.op == Op::StoreLocal && ins.a == slot as i32;
            let store = self.out[open..].iter_mut().find(is_store).expect("the list stores it");
            (store.op, store.b) = (Op::StoreLetLocal, n as i32);
            if let Some(slot) = locals.resolve_outside(1, &name) {
                site.outer.push((name, slot));
            } else {
                self.chunk.upvalues.extend(self.resolve_enclosing(&name));
            }
        }
        self.chunk.late_lets.push(site);
        self.out[open].c = self.chunk.late_lets.len() as i32;
        true
    }
    fn close_late_names(&mut self, late: bool) {
        if late {
            self.emit(Op::CloseExprScope, 0, 0);
        }
    }
    fn expr(&mut self, node: &NodeRef, locals: &mut Locals, tail: bool) {
        let at = self.out.len();
        self.expr_code(node, locals, tail);
        if self.is_stop(node) {
            self.mark_stop(at, node);
        }
    }
    /// Whether a debugger stops at this expression as at a statement.
    fn is_stop(&self, node: &Node) -> bool {
        match node.kind() {
            NodeKind::TernaryOp | NodeKind::EchoOp | NodeKind::AssertOp => true,
            NodeKind::PrimaryCall => self.out.last().is_some_and(|call| match call.op {
                Op::CallFn => self.chunk.calls[call.a as usize].callee == Callee::User,
                _ => true,
            }),
            _ => false,
        }
    }
    fn expr_code(&mut self, node: &NodeRef, locals: &mut Locals, tail: bool) {
        match &node.data {
            NodeData::NumberLiteral(n) => self.push_const(Value::Num(n.val)),
            NodeData::BooleanLiteral(b) => {
                self.emit(Op::PushBool, b.val as usize, 0);
            }
            NodeData::StringLiteral(s) => self.push_const(unescape_string_literal(&s.val).0.as_str().into()),
            NodeData::UndefinedLiteral => self.push_const(Value::Undef),
            NodeData::CommentedExpr(c) => self.expr(&c.expr, locals, tail),
            NodeData::Identifier(i) => self.load_name(&i.name, node, locals, true),
            NodeData::ListComprehension(l) => {
                if l.elements.iter().any(|e| is_clause(e.kind())) {
                    self.emit(Op::AccumOpen, 0, 0);
                    l.elements.iter().for_each(|e| self.list_element(e, locals));
                    self.emit(Op::AccumClose, 0, 0);
                } else {
                    l.elements.iter().for_each(|e| self.expr(e, locals, false));
                    self.emit_at(Op::BuildList, l.elements.len(), 0, node);
                }
            }
            NodeData::Reference(r) => {
                let scope = self.table.get(node).or(self.scope);
                let is_module = node.kind() == NodeKind::ModuleReference;
                let find = if is_module { module_reference } else { function_reference };
                match find(&r.name, scope, self.table) {
                    Some(f) => {
                        let nested = f.decl.as_ref().or(f.module_decl.as_ref()).is_some_and(|d| declared_in_module(d, self.table));
                        self.push_const(Value::Closure(f));
                        if nested {
                            self.emit(Op::BindReference, 0, 0);
                        }
                    }
                    None => {
                        let n = self.name(&r.name);
                        self.emit_at(Op::UnknownRef, n, is_module as usize, node);
                    }
                }
            }
            NodeData::ModuleLiteral(_) => {
                let own = Level { decl: self.self_decl.cloned(), locals };
                let captures = Self::capture_visible(std::iter::once(&own).chain(self.enclosing.iter().rev()));
                self.chunk.module_closures.push(ClosureSite { node: node.clone(), captures, capture_let: false });
                self.emit_at(Op::MakeModuleClosure, self.chunk.module_closures.len() - 1, 0, node);
            }
            NodeData::FunctionLiteral(f) => self.function_literal(node, f, locals),
            NodeData::RangeLiteral(r) => {
                for e in [&r.start, &r.end, &r.step] {
                    self.expr(e, locals, false);
                }
                self.emit_at(Op::Range, r.implicit_step as usize, 0, node);
            }
            NodeData::PrimaryIndex(p) => {
                self.expr(&p.left, locals, false);
                self.expr(&p.index, locals, false);
                self.emit_at(Op::Index, 0, 0, node);
            }
            NodeData::PrimaryMember(p) => {
                self.expr(&p.left, locals, false);
                let inner = p.left.cast::<PrimaryMember>();
                let in_section = inner.is_some_and(|i| matches!(&*i.member.name, "val" | "fn" | "mod"));
                let member = self.name(&p.member.name);
                let at = self.emit_at(Op::Member, member, if in_section { 2 } else { 0 }, node);
                self.out[at].c = self.name(&node.to_string().as_str().into()) as i32;
            }
            NodeData::TernaryOp(t) => {
                self.expr(&t.condition, locals, false);
                let to_false = self.emit(Op::JumpIfFalse, 0, 0);
                self.cover(&t.true_expr);
                self.expr(&t.true_expr, locals, tail);
                let to_end = self.emit(Op::Jump, 0, 0);
                self.land(to_false);
                self.cover(&t.false_expr);
                self.expr(&t.false_expr, locals, tail);
                self.land(to_end);
            }
            NodeData::BinaryOp(b) if matches!(node.kind(), NodeKind::LogicalAndOp | NodeKind::LogicalOrOp) => {
                // Both sides jump out with the result that ends it early.
                let is_or = node.kind() == NodeKind::LogicalOrOp;
                let jump = if is_or { Op::JumpIfTrue } else { Op::JumpIfFalse };
                self.expr(&b.left, locals, false);
                let first = self.emit(jump, 0, 0);
                self.cover(&b.right);
                self.expr(&b.right, locals, false);
                let second = self.emit(jump, 0, 0);
                self.emit(Op::PushBool, !is_or as usize, 0);
                let end = self.emit(Op::Jump, 0, 0);
                self.land(first);
                self.land(second);
                self.emit(Op::PushBool, is_or as usize, 0);
                self.land(end);
            }
            NodeData::BinaryOp(b) => {
                self.expr(&b.left, locals, false);
                self.expr(&b.right, locals, false);
                self.emit_at(Op::Binary(node.kind()), 0, 0, node);
            }
            NodeData::UnaryOp(u) => {
                self.expr(&u.expr, locals, false);
                self.emit_at(Op::Unary(node.kind()), 0, 0, node);
            }
            NodeData::PrimaryCall(c) => self.call(node, c, locals, tail),
            NodeData::LetOp(l) => self.let_expr(node, l, locals, tail),
            NodeData::ArgsBody(a) => match node.kind() {
                NodeKind::EchoOp => {
                    a.arguments.iter().for_each(|x| self.expr(arg_expr(x), locals, false));
                    self.chunk.echoes.push(EchoSite { arg_names: arg_names(&a.arguments), statement: None });
                    self.emit_at(Op::Echo, self.chunk.echoes.len() - 1, a.arguments.len(), node);
                    self.expr(&a.body, locals, tail);
                }
                NodeKind::ProfileTimeOp => {
                    a.arguments.iter().for_each(|x| self.expr(arg_expr(x), locals, false));
                    let index = |i: Option<usize>| i.map_or(-1, |i| i as i32);
                    let at = self.emit_at(Op::ProfileTimeStart, 0, a.arguments.len(), node);
                    // The last label, unless it is undef; then the first argument without a name.
                    self.out[at].a = index(a.arguments.iter().rposition(|x| arg_name(x).is_some_and(|n| *n == *"label")));
                    self.out[at].c = index(a.arguments.iter().position(|x| arg_name(x).is_none()));
                    // Not a tail call: the clock stops after it.
                    self.expr(&a.body, locals, false);
                    self.emit_at(Op::ProfileTimeEnd, 0, 0, node);
                }
                _ => {
                    self.assertion(&a.arguments, node, None, |c, e| c.expr(e, locals, false));
                    self.expr(&a.body, locals, tail);
                }
            },
            NodeData::RenderExpression(r) => {
                // In a literal they may also read what is around that.
                self.chunk.upvalues.extend(Self::capture_visible(self.enclosing.iter().rev()));
                self.wrap(WrapKind::Measure, "render", node, &r.children, false, locals.flatten().collect());
            }
            _ => {
                self.emit_at(Op::NotCode, 0, 0, node);
            }
        }
    }

    fn function_literal(&mut self, node: &NodeRef, f: &FunctionLiteral, locals: &Locals) {
        let mut enclosing = self.enclosing.clone();
        enclosing.push(Level { decl: self.self_decl.cloned(), locals });
        let scope = self.table.get(node);
        let inner =
            compile_function_like(self.table, self.coverage, scope, Some(node), enclosing, &f.parameters, &f.body);
        // What the literal captures, and what literals within it capture from outside of it.
        let mut captures = inner.upvalues.clone();
        for c in inner.closures.iter().chain(&inner.module_closures).flat_map(|site| &site.captures) {
            let known = |x: &UpvalueRef| same_node(&x.target, c.target.as_ref()) && x.slot == c.slot;
            if !same_node(&c.target, Some(node)) && !captures.iter().any(known) {
                captures.push(c.clone());
            }
        }
        let code = inner.default_code.iter().chain([&inner.body]).flatten();
        if code.clone().any(|i| i.op == Op::NotCode) {
            self.emit_at(Op::NotCode, 0, 0, node);
            return;
        }
        let free: Vec<_> = code.filter(|i| matches!(i.op, Op::LoadFree | Op::LoadFreeNoWarn)).collect();
        let has_free = free.iter().any(|i| i.op == Op::LoadFree);
        // A module literal in it opens its own capture from this one's.
        let capture_let = !inner.module_closures.is_empty()
            || inner.closures.iter().any(|s| s.capture_let)
            || free.iter().any(|i| !self.is_top_level_variable(&inner.names[i.a as usize], scope))
            || inner.default_code.iter().chain([&inner.body]).flatten().any(|i| self.reaches_a_module(i, &inner));
        self.chunk.nested_literals.push((node.clone(), Rc::new(inner)));
        if captures.is_empty() && !has_free && !capture_let {
            self.push_const(Value::Closure(Rc::new(Closure { node: Some(node.clone()), ..Default::default() })));
            return;
        }
        self.chunk.closures.push(ClosureSite { node: node.clone(), captures, capture_let });
        self.emit(Op::MakeClosure, self.chunk.closures.len() - 1, 0);
    }
    /// Whether it calls or references a function or module declared in a module, whose variables that
    /// one reads. What function_ref() and its kin name is known only when they run.
    fn reaches_a_module(&self, ins: &Instruction, chunk: &CompiledChunk) -> bool {
        match ins.op {
            // A render()'s statements read their names from the context.
            Op::BindReference | Op::PushBuiltinWrap => true,
            Op::CallFn | Op::CallFnTail => {
                let site = &chunk.calls[ins.a as usize];
                matches!(site.callee, Callee::RenderModule | Callee::FunctionRef | Callee::ModuleRef)
                    || site.decl.as_ref().is_some_and(|d| declared_in_module(d, self.table))
            }
            _ => false,
        }
    }
    fn is_top_level_variable(&self, name: &SharedString, scope: Option<ScopeId>) -> bool {
        let decl = scope.and_then(|s| self.table.lookup_variable(s, name));
        let decl = decl.filter(|d| d.kind() == NodeKind::Assignment);
        decl.and_then(|d| self.table.get(d)).is_some_and(|s| self.table.parent(s).is_none())
    }

    fn call(&mut self, node: &NodeRef, call: &PrimaryCall, locals: &mut Locals, tail: bool) {
        let left = call.left.cast::<Identifier>();
        let mut site = CallSite {
            callee: Callee::User,
            name: left.map(|l| l.name.clone()).unwrap_or_default(),
            decl: None,
            arg_names: arg_names(&call.arguments),
            call: node.clone(),
            builtin: None,
            declared: None,
            lookup_scope: None,
            binds: None,
            warns: false,
        };
        let mut is_static = left.is_some();
        if left.is_some() {
            let user = self.scope.and_then(|s| self.table.lookup_function(s, &site.name));
            if site.name == *"import" {
                site.callee = Callee::Import;
            } else if let Some(d) = user.filter(|d| d.kind() == NodeKind::FunctionDeclaration) {
                site.decl = Some(d.clone());
            } else if let Some(id) = BuiltinFnId::from_name(&site.name) {
                site.builtin = Some(id);
                site.declared = builtin_param_names(&site.name);
                site.callee = match &*site.name {
                    "object" => Callee::Object,
                    "fragments" => Callee::Fragments,
                    "render_module" => Callee::RenderModule,
                    "function_ref" => Callee::FunctionRef,
                    "module_ref" => Callee::ModuleRef,
                    _ => Callee::Builtin,
                };
                site.lookup_scope = self.table.get(node).or(self.scope);
            } else {
                is_static = false;
            }
        }
        if !is_static {
            if left.is_some() {
                self.load_name(&site.name, &call.left, locals, false);
            } else if let Some(m) = call.left.cast::<PrimaryMember>() {
                self.expr(&m.left, locals, false);
                let member = self.name(&m.member.name);
                self.emit_at(Op::Member, member, 1, &call.left);
                site.name = call.left.to_string().as_str().into();
            } else {
                self.expr(&call.left, locals, false);
            }
        }
        if let Some(probe) = undef_probe_target(call).filter(|_| site.builtin.is_some()) {
            self.load_name(&probe.as_::<Identifier>().name, probe, locals, false);
        } else if site.builtin == Some(BuiltinFnId::IsUndef) && call.arguments.len() != 1 {
            call.arguments.iter().for_each(|_| self.push_const(Value::Undef));
        } else {
            call.arguments.iter().for_each(|a| self.expr(arg_expr(a), locals, false));
        }
        if let Some(d) = &site.decl {
            let binds = plan_arguments(&site.arg_names, &d.as_::<FunctionDeclaration>().parameters);
            site.warns = binds.iter().any(|b| b.named_warning.is_some() || b.too_many);
            site.binds = Some(binds);
        }
        let op = match (is_static, tail && site.callee == Callee::User) {
            (true, true) => Op::CallFnTail,
            (true, false) => Op::CallFn,
            (false, true) => Op::CallDynamicTail,
            (false, false) => Op::CallDynamic,
        };
        self.chunk.calls.push(site);
        self.emit_at(op, self.chunk.calls.len() - 1, call.arguments.len(), node);
    }

    fn let_expr(&mut self, node: &NodeRef, l: &LetOp, locals: &mut Locals, tail: bool) {
        locals.push();
        locals.expect(&l.assignments);
        let open = self.emit(Op::OpenLocalScope, 0, 0);
        let first_slot = self.chunk.num_slots;
        // Functions one after another in a let can call each other, so their names are there before
        // the first of them.
        let mut early: Vec<Option<(usize, NodeRef)>> = vec![];
        let mut pending: Vec<usize> = vec![];
        // (slot awaited, slot of the closure that needs it, name)
        let mut waiting: Vec<(usize, usize, SharedString)> = vec![];
        for (i, a) in l.assignments.iter().enumerate() {
            let name = &a.name.name;
            while early.len() <= i || (early.len() < l.assignments.len() && early[early.len() - 1].is_some()) {
                let (i, a) = (early.len(), &l.assignments[early.len()]);
                let name = &a.name.name;
                let plain = !name.is_empty() && !name.starts_with('$') && !repeats_earlier_name(&l.assignments, i);
                early.push(function_literal(&a.expr).filter(|_| plain).map(|literal| {
                    let slot = self.declare_local(locals, name);
                    pending.push(slot);
                    (slot, literal.clone())
                }));
            }
            let at = self.out.len();
            self.expr(&a.expr, locals, false);
            self.mark_stop(at, a.node());
            let closures = &mut self.chunk.closures;
            let made = early[i].as_ref().and_then(|(own, literal)| {
                Some((own, closures.iter_mut().find(|s| Arc::ptr_eq(&s.node, literal))?))
            });
            if let Some((own, site)) = made {
                site.captures.retain_mut(|c| {
                    if !same_node(&c.target, self.self_decl) || !pending.contains(&c.slot) {
                        return true;
                    }
                    c.is_self = c.slot == *own;
                    if !c.is_self {
                        waiting.push((c.slot, *own, c.name.clone()));
                    }
                    c.is_self
                });
            }
            if repeats_earlier_name(&l.assignments, i) {
                let n = self.name(name);
                self.emit_at(Op::WarnDuplicateLet, n, 0, node);
            } else if name.starts_with('$') {
                let n = self.name(name);
                self.emit_at(Op::StoreDyn, n, 0, a.node());
            } else if let Some((slot, _)) = early[i] {
                self.emit_at(Op::StoreLocal, slot, 0, a.node());
                pending.retain(|s| *s != slot);
                for (_, closure, capture) in waiting.extract_if(.., |w| w.0 == slot).collect::<Vec<_>>() {
                    let n = self.name(&capture);
                    let at = self.emit_at(Op::PatchClosureCapture, closure, n, a.node());
                    self.out[at].c = slot as i32;
                }
            } else {
                let slot = self.declare_local(locals, name);
                self.emit_at(Op::StoreLocal, slot, 0, a.node());
            }
        }
        self.close_let(open, first_slot);
        let late = self.bind_late_names(locals, open);
        self.expr(&l.body, locals, tail);
        self.close_late_names(late);
        self.close_slot_ranges(first_slot, open);
        locals.pop();
    }
    fn close_let(&mut self, open: usize, first_slot: usize) {
        self.out[open].a = first_slot as i32;
        self.out[open].b = (self.chunk.num_slots - first_slot) as i32;
    }

    // --- list comprehensions ---

    fn list_element(&mut self, node: &NodeRef, locals: &mut Locals) {
        match &node.data {
            NodeData::ListCompLet(f) if node.kind() == NodeKind::ListCompFor => {
                locals.push();
                let (first_slot, start) = (self.chunk.num_slots, self.out.len());
                self.list_for(&f.assignments, &f.body, locals);
                self.close_slot_ranges(first_slot, start);
                locals.pop();
            }
            NodeData::ListCompLet(l) => {
                locals.push();
                locals.expect(&l.assignments);
                let open = self.emit(Op::OpenLocalScope, 0, 0);
                let first_slot = self.chunk.num_slots;
                for (i, a) in l.assignments.iter().enumerate() {
                    let at = self.out.len();
                    self.expr(&a.expr, locals, false);
                    self.mark_stop(at, a.node());
                    let name = &a.name.name;
                    if repeats_earlier_name(&l.assignments, i) {
                        let n = self.name(name);
                        self.emit_at(Op::WarnDuplicateLet, n, 0, node);
                    } else if name.starts_with('$') {
                        let n = self.name(name);
                        self.emit_at(Op::StoreDyn, n, 0, a.node());
                    } else {
                        let slot = self.declare_local(locals, name);
                        self.emit_at(Op::StoreLocal, slot, 0, a.node());
                    }
                }
                self.close_let(open, first_slot);
                let late = self.bind_late_names(locals, open);
                self.list_element(&l.body, locals);
                self.close_late_names(late);
                self.close_slot_ranges(first_slot, open);
                locals.pop();
            }
            NodeData::ListCompCFor(f) => self.list_c_for(node, f, locals),
            NodeData::ListCompIf(i) => {
                let to_end = self.list_condition(node, &i.condition, locals);
                self.cover(&i.true_expr);
                self.list_element(&i.true_expr, locals);
                self.land(to_end);
            }
            NodeData::ListCompIfElse(i) => {
                let to_false = self.list_condition(node, &i.condition, locals);
                self.cover(&i.true_expr);
                self.list_element(&i.true_expr, locals);
                let to_end = self.emit(Op::Jump, 0, 0);
                self.land(to_false);
                self.cover(&i.false_expr);
                self.list_element(&i.false_expr, locals);
                self.land(to_end);
            }
            NodeData::ListCompEach(e) if is_clause(e.body.kind()) => {
                self.emit(Op::AccumOpen, 0, 0);
                self.list_element(&e.body, locals);
                self.emit(Op::AccumMergeEach, 0, 0);
            }
            NodeData::ListCompEach(e) => {
                self.expr(&e.body, locals, false);
                self.emit(Op::AccumAppendEach, 0, 0);
            }
            _ => {
                self.expr(node, locals, false);
                self.emit(Op::AccumAppendOne, 0, 0);
            }
        }
    }
    fn list_condition(&mut self, node: &NodeRef, condition: &NodeRef, locals: &mut Locals) -> usize {
        let at = self.out.len();
        self.expr(condition, locals, false);
        self.mark_stop(at, node);
        self.emit(Op::JumpIfFalse, 0, 0)
    }
    fn list_for(&mut self, loops: &[Typed<Assignment>], body: &NodeRef, locals: &mut Locals) {
        let Some((a, rest)) = loops.split_first() else { return self.list_element(body, locals) };
        self.expr(&a.expr, locals, false);
        let list = self.iter_list();
        self.emit_at(Op::IterMaterialize, list, 0, a.node());
        let slot = self.declare_local(locals, &a.name.name);
        let next = self.emit(Op::IterNext, slot, list);
        self.list_for(rest, body, locals);
        self.mark_stop(next + 1, a.node());
        self.emit(Op::Jump, next, 0);
        self.out[next].c = self.out.len() as i32;
    }
    fn list_c_for(&mut self, node: &NodeRef, f: &ListCompCFor, locals: &mut Locals) {
        locals.push();
        locals.expect(&f.inits);
        let first_slot = self.chunk.num_slots;
        let start = self.emit(Op::OpenLocalScope, 0, 0); // For bind_late_names.
        for a in &f.inits {
            let at = self.out.len();
            self.expr(&a.expr, locals, false);
            self.mark_stop(at, a.node());
            let slot = self.declare_local(locals, &a.name.name);
            self.emit_at(Op::StoreLocal, slot, 0, a.node());
        }
        let late = self.bind_late_names(locals, start);
        for a in &f.incrs {
            if locals.resolve(&a.name.name).is_none() {
                self.declare_local(locals, &a.name.name);
            }
        }
        let counter = self.chunk.num_slots;
        self.chunk.num_slots += 1;
        self.push_const(Value::Num(0.0));
        self.emit(Op::StoreLocal, counter, 0);
        let top = self.out.len();
        self.expr(&f.condition, locals, false);
        let to_end = self.emit(Op::JumpIfFalse, 0, 0);
        let limit = self.emit(Op::CheckIterLimit, counter, MAX_C_FOR_ITERATIONS as usize);
        self.out[limit].node = Some(node.clone());
        self.list_element(&f.body, locals);
        self.mark_stop(limit + 1, node);
        for a in &f.incrs {
            let at = self.out.len();
            self.expr(&a.expr, locals, false);
            self.mark_stop(at, a.node());
            let slot = locals.resolve(&a.name.name).expect("declared above");
            self.emit_at(Op::StoreLocal, slot, 0, a.node());
        }
        self.emit(Op::Jump, top, 0);
        self.land(to_end);
        self.close_late_names(late);
        self.close_slot_ranges(first_slot, start);
        locals.pop();
    }

    // --- statements ---

    /// Assignments first, then the rest.
    fn statement_list(&mut self, stmts: &[NodeRef]) {
        let merged = merge_reassignments(stmts, None);
        let stmts = merged.as_deref().unwrap_or(stmts);
        let is_assignment = |s: &&NodeRef| s.kind() == NodeKind::Assignment;
        stmts.iter().filter(is_assignment).for_each(|s| self.statement(s));
        stmts.iter().filter(|s| !is_assignment(s)).for_each(|s| self.statement(s));
    }
    /// An expression of a statement. Its variables have names, not slots.
    fn isolated_expr(&mut self, e: &NodeRef) {
        self.emit(Op::OpenExprScope, 0, 0);
        self.expr(e, &mut Locals::default(), false);
        self.emit(Op::CloseExprScope, 0, 0);
    }
    /// The message is evaluated only when the condition fails.
    fn assertion(
        &mut self,
        arguments: &[NodeRef],
        node: &NodeRef,
        children: Option<&NodeList>,
        mut compile: impl FnMut(&mut Self, &NodeRef),
    ) {
        let layout = assert_layout(arguments);
        self.chunk.asserts.push(AssertSite { layout, node: node.clone(), is_statement: children.is_some() });
        let site = self.chunk.asserts.len() - 1;
        let to_end = layout.cond.map(|cond| {
            compile(self, arg_expr(&arguments[cond]));
            let failed = self.emit(Op::JumpIfFalse, 0, 0);
            if layout.warns || children.is_some_and(|c| !c.is_empty()) {
                self.emit_at(Op::AssertPass, site, 0, node);
            }
            let to_end = self.emit(Op::Jump, 0, 0);
            self.land(failed);
            to_end
        });
        for (_, a) in arguments.iter().enumerate().filter(|(i, _)| Some(*i) != layout.cond) {
            compile(self, arg_expr(a));
        }
        self.emit_at(Op::AssertFail, site, 0, node);
        if let Some(to_end) = to_end {
            self.land(to_end);
        }
    }
    fn block(&mut self, stmts: &[NodeRef]) {
        self.emit(Op::OpenLetScope, 0, 0);
        self.statement_list(stmts);
        self.emit(Op::CloseExprScope, 0, 0);
    }
    fn wrap(
        &mut self,
        kind: WrapKind,
        tag: &'static str,
        node: &NodeRef,
        children: &[NodeRef],
        stops: bool,
        captured_locals: Vec<(SharedString, usize)>,
    ) {
        if stops {
            self.check_debug(Op::CheckDebugStatement, node);
        }
        self.chunk.wraps.push(BuiltinWrapSite { kind, tag, node: node.clone(), captured_locals });
        let site = self.chunk.wraps.len() - 1;
        self.emit_at(Op::PushBuiltinWrap, site, 0, node);
        self.block(children);
        self.emit_at(Op::PopBuiltinWrap, site, 0, node);
    }
    fn csg_site(&mut self, op: &'static str, node: &NodeRef, is_call: bool) -> usize {
        self.check_debug(Op::CheckDebugStatement, node);
        let site = CsgWrapSite { op, has_args: is_call, include_op_param: is_call, node: node.clone() };
        self.chunk.csg_wraps.push(site);
        self.chunk.csg_wraps.len() - 1
    }
    /// Each statement of a boolean operation is an operand.
    fn operands(&mut self, stmts: &[NodeRef]) {
        let assignments: NodeList = stmts.iter().filter(|s| s.kind() == NodeKind::Assignment).cloned().collect();
        self.statement_list(&assignments);
        for s in stmts.iter().filter(|s| s.kind() != NodeKind::Assignment && !is_declaration(s)) {
            if is_separating_children_call(s) {
                let n = self.native_statement(s);
                self.emit_at(Op::CsgGroupChildren, n, 0, s);
                continue;
            }
            self.emit(Op::CsgGroupStart, 0, 0);
            self.statement_list(std::slice::from_ref(s));
            let flags = empty_statement_is_an_operand(s, false) as usize
                | ((s.kind() == NodeKind::ModularModifierBackground) as usize) << 1
                | ((s.kind() == NodeKind::ModularIf) as usize) << 2;
            self.emit(Op::CsgGroupEnd, flags, 0);
        }
    }
    /// One loop per variable. A loop with none runs zero times.
    fn for_loops(&mut self, loops: &[Typed<Assignment>], stops: bool, body: &mut dyn FnMut(&mut Self)) {
        let Some((a, rest)) = loops.split_first() else { return };
        let list = self.iter_list();
        let e = self.native_expr(&a.expr);
        self.emit_at(Op::NativeIterMaterialize, e, list, a.node());
        let n = self.name(&a.name.name);
        let next = self.emit(Op::ForIterNext, n, list);
        self.out[next].node = stops.then(|| a.node().clone());
        if rest.is_empty() {
            body(self);
        } else {
            self.for_loops(rest, stops, body);
        }
        self.emit(Op::ForIterEnd, next, 0);
        self.out[next].c = self.out.len() as i32;
    }

    fn statement(&mut self, stmt: &NodeRef) {
        if is_declaration(stmt) {
            return;
        }
        self.cover(stmt);
        let outer = self.scope;
        self.scope = self.table.get(stmt).or(outer);
        self.statement_code(stmt);
        self.scope = outer;
    }
    fn branch(&mut self, stmt: &NodeRef, stmts: &[NodeRef]) {
        self.check_debug(Op::NativeCheckDebugExprLevel, stmts.first().unwrap_or(stmt));
        self.block(stmts);
    }
    fn condition(&mut self, stmt: &NodeRef, condition: &NodeRef) -> usize {
        self.check_debug(Op::CheckDebugStatement, stmt);
        let e = self.native_expr(condition);
        self.emit_at(Op::NativeCondJumpIfFalse, e, 0, condition)
    }
    fn statement_code(&mut self, stmt: &NodeRef) {
        match &stmt.data {
            NodeData::Assignment(a) => {
                self.check_debug(Op::CheckDebugStatement, stmt);
                self.isolated_expr(&a.expr);
                let n = self.name(&a.name.name);
                self.emit_at(Op::StoreModuleVar, n, 0, stmt);
            }
            NodeData::ModularArgs(e) if stmt.kind() == NodeKind::ModularEcho => {
                self.check_debug(Op::CheckDebugStatement, stmt);
                e.arguments.iter().for_each(|a| self.isolated_expr(arg_expr(a)));
                let site = EchoSite { arg_names: arg_names(&e.arguments), statement: Some(stmt.clone()) };
                self.chunk.echoes.push(site);
                self.emit_at(Op::Echo, self.chunk.echoes.len() - 1, e.arguments.len(), stmt);
            }
            NodeData::ModularArgs(a) => {
                self.check_debug(Op::CheckDebugStatement, stmt);
                self.assertion(&a.arguments, stmt, Some(&a.children), |c, e| c.isolated_expr(e));
            }
            NodeData::ModularFor(l) => match stmt.kind() {
                NodeKind::ModularLet => self.let_statement(stmt, l),
                NodeKind::ModularFor => {
                    self.check_debug(Op::CheckDebugStatement, stmt);
                    self.for_loops(&l.assignments, true, &mut |c| {
                        c.check_debug(Op::NativeCheckDebugExprLevel, l.body.first().unwrap_or(stmt));
                        c.statement_list(&l.body);
                    });
                }
                _ => {
                    let site = self.csg_site("intersection_for", stmt, false);
                    self.emit_at(Op::PushCsgWrap, site, 0, stmt);
                    self.for_loops(&l.assignments, false, &mut |c| {
                        if let Some(first) = l.body.first() {
                            c.check_debug(Op::NativeCheckDebugExprLevel, first);
                        }
                        c.operands(&l.body);
                    });
                    self.emit_at(Op::PopCsgWrap, site, 0, stmt);
                }
            },
            NodeData::ModularCall(c) => self.module_call(stmt, c),
            NodeData::Modifier(m) => {
                let tag = match stmt.kind() {
                    NodeKind::ModularModifierHighlight => "highlight",
                    NodeKind::ModularModifierBackground => "background",
                    NodeKind::ModularModifierShowOnly => "show_only",
                    _ => return self.native(stmt),
                };
                self.wrap(WrapKind::Modifier, tag, stmt, std::slice::from_ref(&m.child), true, vec![]);
            }
            NodeData::ModularIf(i) => {
                let to_false = self.condition(stmt, &i.condition);
                self.branch(stmt, &i.true_branch);
                self.emit(Op::SetLastIfTaken, 1, 0);
                let to_end = self.emit(Op::Jump, 0, 0);
                self.out[to_false].b = self.out.len() as i32;
                self.emit(Op::SetLastIfTaken, 0, 0);
                self.land(to_end);
            }
            NodeData::ModularIfElse(i) => {
                let to_false = self.condition(stmt, &i.condition);
                self.branch(stmt, &i.true_branch);
                let to_end = self.emit(Op::Jump, 0, 0);
                self.out[to_false].b = self.out.len() as i32;
                self.branch(stmt, &i.false_branch);
                self.land(to_end);
            }
            _ => self.native(stmt),
        }
    }
    fn native(&mut self, stmt: &NodeRef) {
        let n = self.native_statement(stmt);
        self.emit_at(Op::NativeStatement, n, 0, stmt);
    }
    fn let_statement(&mut self, stmt: &NodeRef, l: &ModularFor) {
        self.emit(Op::OpenLetScope, 0, 0);
        for (i, a) in l.assignments.iter().enumerate() {
            self.check_debug(Op::CheckDebugStatement, a.node());
            self.isolated_expr(&a.expr);
            let n = self.name(&a.name.name);
            if repeats_earlier_name(&l.assignments, i) {
                self.emit_at(Op::WarnDuplicateLet, n, 0, stmt);
            } else {
                self.emit_at(Op::StoreLetVar, n, 0, a.node());
            }
        }
        self.statement_list(&l.body);
        self.emit(Op::CloseExprScope, 0, 0);
    }
    fn module_call(&mut self, stmt: &NodeRef, c: &ModularCall) {
        if let Some(receiver) = &c.receiver {
            self.isolated_expr(receiver);
            let n = self.native_statement(stmt);
            self.emit_at(Op::CallModuleValue, n, 1, stmt);
            return;
        }
        let name = &c.name.name;
        let decl = self.scope.and_then(|s| self.table.lookup_module(s, name));
        if let Some(decl) = decl.filter(|d| d.kind() == NodeKind::ModuleDeclaration) {
            let site = ModuleCallSite { decl: decl.clone(), call: Call::new(stmt.clone()), name: name.clone() };
            self.chunk.module_calls.push(site);
            self.emit_at(Op::CallModule, self.chunk.module_calls.len() - 1, 0, stmt);
            return;
        }
        if name == "children" {
            let n = self.native_statement(stmt);
            self.emit_at(Op::CallChildren, n, 0, stmt);
            return;
        }
        let (Some(resolve), Some(kind)) = (resolve_fn(name), builtin_kind(name)) else {
            let n = self.native_statement(stmt);
            self.emit_at(Op::CallModuleValue, n, 0, stmt);
            return;
        };
        let wrap = match kind {
            "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" => WrapKind::Transform,
            "color" => WrapKind::Color,
            "hull" | "minkowski" | "render" => WrapKind::Passthrough,
            "linear_extrude" => WrapKind::LinearExtrude,
            "rotate_extrude" => WrapKind::RotateExtrude,
            "projection" => WrapKind::Projection,
            "offset" => WrapKind::Offset,
            "roof" => WrapKind::Roof,
            "union" | "difference" | "intersection" => {
                let site = self.csg_site(kind, stmt, true);
                self.emit_at(Op::PushCsgWrap, site, 0, stmt);
                self.emit(Op::OpenLetScope, 0, 0);
                self.operands(&c.children);
                self.emit(Op::CloseExprScope, 0, 0);
                self.emit_at(Op::PopCsgWrap, site, 0, stmt);
                return;
            }
            _ => {
                self.chunk.builtin_modules.push((resolve, Call::new(stmt.clone())));
                self.emit_at(Op::CallBuiltinModule, self.chunk.builtin_modules.len() - 1, 0, stmt);
                return;
            }
        };
        self.wrap(wrap, kind, stmt, &c.children, true, vec![]);
    }
}
