//! What functions, module bodies and expressions are compiled to.

use crate::dispatch::ResolveFn;
use crate::eval_error::NamedArgWarning;
use crate::function_builtins::BuiltinFnId;
use crate::call_args::{arg_name, Call};
use crate::value::Value;
use openscad_rs_parser::*;
use std::rc::Rc;

/// "slot", "name", "site" and so on: `a` is an index into that table of the chunk, unless it says
/// otherwise. Values are popped from and pushed on the frame's stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    PushConst,
    /// a = 0 or 1
    PushBool,
    /// a = name, b = 1 for a module. Warns, pushes undef.
    UnknownRef,
    /// The reference on the stack, to a function or module declared in a module, keeps the
    /// variables that are visible here.
    BindReference,
    LoadLocal,
    StoreLocal,
    /// StoreLocal that binds name b in the context too: see `LateLetSite`.
    StoreLetLocal,
    LoadDyn,
    StoreDyn,
    /// a = name. Pops, warns, binds nothing.
    WarnDuplicateLet,
    LoadFree,
    LoadFreeNoWarn,
    /// Pops step, end, start.
    Range,
    /// Pops index, object.
    Index,
    /// a = name; b = 1: read to be called as a function, 2: as a module.
    Member,
    Unary(NodeKind),
    Binary(NodeKind),
    /// a = target, as for all jumps
    Jump,
    JumpIfFalse,
    JumpIfTrue,
    /// Slots a..a+b become undef. c = 1 + a late let site, or 0: opens a level of names in the
    /// context too, which a CloseExprScope after the body closes.
    OpenLocalScope,
    /// a = how many values
    BuildList,
    /// a = call site, b = how many arguments
    CallFn,
    AccumOpen,
    AccumAppendOne,
    AccumAppendEach,
    AccumClose,
    /// Pops the topmost accumulator and adds each item of its items to the one below.
    AccumMergeEach,
    /// Pops what a loop runs over, into iteration list a.
    IterMaterialize,
    /// a = slot, b = iteration list, c = where to go at its end
    IterNext,
    /// a = slot of the count of a C-style for
    CheckIterLimit,
    LoadUpvalue,
    MakeClosure,
    MakeModuleClosure,
    /// a = slot of the closure, b = its closure site: a function sees itself.
    PatchClosureCapture,
    CallDynamic,
    CallFnTail,
    CallDynamicTail,
    Echo,
    ProfileTimeStart,
    ProfileTimeEnd,
    CallModule,
    CallModuleValue,
    PushBuiltinWrap,
    PopBuiltinWrap,
    PushCsgWrap,
    CsgGroupStart,
    CsgGroupEnd,
    SetLastIfTaken,
    CsgGroupChildren,
    PopCsgWrap,
    CallChildren,
    NativeStatement,
    CallBuiltinModule,
    NativeCondJumpIfFalse,
    NativeCheckDebugExprLevel,
    NativeIterMaterialize,
    ForIterNext,
    ForIterEnd,
    CheckDebugStatement,
    StoreModuleVar,
    OpenExprScope,
    CloseExprScope,
    OpenLetScope,
    StoreLetVar,
    AssertPass,
    AssertFail,
    Cover,
    /// No expression at all: an error.
    NotCode,
}

/// Which argument of an assert() is which.
#[derive(Clone, Copy, Default, Debug)]
pub struct AssertLayout {
    pub cond: Option<usize>,
    pub msg: Option<usize>,
    /// Some argument is to be warned about.
    pub warns: bool,
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub op: Op,
    pub a: i32,
    pub b: i32,
    pub c: i32,
    /// Index of the stop site a debugger may pause at here, or -1.
    pub stop_site: i32,
    /// The node whose position messages name.
    pub pos: Option<NodeRef>,
    /// The node that an error of a value nested too deep is put on.
    pub node: Option<NodeRef>,
}
impl Instruction {
    pub fn new(op: Op, a: i32, b: i32) -> Self {
        Instruction { op, a, b, c: 0, stop_site: -1, pos: None, node: None }
    }
    pub fn position(&self) -> Option<&Position> {
        self.pos.as_ref().map(|n| &n.position)
    }
}

#[derive(Clone)]
pub struct Param {
    pub name: SharedString,
    pub slot: usize,
    /// A $-parameter: it has no slot.
    pub is_dyn: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Callee {
    User,
    Builtin,
    Import,
    /// object()
    Object,
    /// fragments(), which needs $fn, $fa and $fs
    Fragments,
    /// render_module()
    RenderModule,
    /// function_ref() and module_ref()
    FunctionRef,
    ModuleRef,
}

/// What becomes of one argument of a call to a user function known when compiling.
#[derive(Clone, Default)]
pub struct ArgBind {
    pub param: Option<usize>,
    /// Further parameters of the same name.
    pub also: Vec<usize>,
    /// It sets a $-variable instead.
    pub to_dyn: bool,
    pub named_warning: Option<NamedArgWarning>,
    pub too_many: bool,
}

pub struct CallSite {
    pub callee: Callee,
    pub name: SharedString,
    pub decl: Option<NodeRef>,
    pub arg_names: Vec<Option<SharedString>>,
    pub call: NodeRef,
    pub builtin: Option<BuiltinFnId>,
    pub declared: Option<&'static [&'static str]>,
    /// Where render_module() looks its module up.
    pub lookup_scope: Option<ScopeId>,
    pub binds: Option<Vec<ArgBind>>,
    /// Some of `binds` is to be warned about.
    pub warns: bool,
}

/// A variable of an enclosing function.
#[derive(Clone)]
pub struct UpvalueRef {
    /// The function or module it is a local of; `None` for a statement list.
    pub target: Option<NodeRef>,
    pub slot: usize,
    pub name: SharedString,
    pub is_self: bool,
}
pub struct ClosureSite {
    pub node: NodeRef,
    pub captures: Vec<UpvalueRef>,
    /// It also keeps the whole scope it was made in. A module literal always does.
    pub capture_let: bool,
}
pub struct EchoSite {
    pub arg_names: Vec<Option<SharedString>>,
    pub statement: Option<NodeRef>,
}
pub struct ModuleCallSite {
    pub decl: NodeRef,
    pub call: Call,
    pub name: SharedString,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WrapKind {
    Transform,
    Color,
    Modifier,
    /// It has no parameters.
    Passthrough,
    Measure,
    LinearExtrude,
    RotateExtrude,
    Projection,
    Offset,
    Roof,
}
/// A builtin whose children are compiled into the chunk around it.
pub struct BuiltinWrapSite {
    pub kind: WrapKind,
    pub tag: &'static str,
    pub node: NodeRef,
    pub captured_locals: Vec<(SharedString, usize)>,
}
pub struct CsgWrapSite {
    pub op: &'static str,
    pub has_args: bool,
    pub include_op_param: bool,
    pub node: NodeRef,
}
pub struct AssertSite {
    pub layout: AssertLayout,
    pub node: NodeRef,
    pub is_statement: bool,
}
pub struct StopSite {
    pub node: NodeRef,
    /// The next stop site at the same instruction, or -1.
    pub next: i32,
}

/// A let() list with a literal that names a variable the list assigns only later, or the one being
/// assigned: `let(a = [function(n) n == 0 ? 0 : a[0](n - 1)]) ...`. There is nothing to capture when
/// the literal is made, so the list binds those names in the context as well, and the literal
/// captures that. Until then such a name means what it does outside the list.
#[derive(Default)]
pub struct LateLetSite {
    /// The slots of this frame that such names mean there.
    pub outer: Vec<(SharedString, usize)>,
}
#[derive(Default)]
pub struct CompiledChunk {
    pub late_lets: Vec<LateLetSite>,
    pub is_module: bool,
    pub self_decl: Option<NodeRef>,
    pub params: Vec<Param>,
    /// Per parameter, empty where it has no default.
    pub default_code: Vec<Vec<Instruction>>,
    pub body: Vec<Instruction>,
    pub constants: Vec<Value>,
    pub names: Vec<SharedString>,
    pub calls: Vec<CallSite>,
    pub upvalues: Vec<UpvalueRef>,
    pub closures: Vec<ClosureSite>,
    pub module_closures: Vec<ClosureSite>,
    pub echoes: Vec<EchoSite>,
    pub module_calls: Vec<ModuleCallSite>,
    pub wraps: Vec<BuiltinWrapSite>,
    pub builtin_modules: Vec<(ResolveFn, Call)>,
    pub csg_wraps: Vec<CsgWrapSite>,
    pub asserts: Vec<AssertSite>,
    pub native_exprs: Vec<NodeRef>,
    pub native_statements: Vec<NodeRef>,
    pub num_slots: usize,
    pub slot_names: Vec<SharedString>,
    /// The instructions during which each slot's name is in scope, for a debugger.
    pub slot_ranges: Vec<(i32, i32)>,
    pub stop_sites: Vec<StopSite>,
    pub num_iter_lists: usize,
    /// Function literals within, until the evaluator puts them in its cache.
    pub nested_literals: Vec<(NodeRef, Rc<CompiledChunk>)>,
}

/// The arguments of an assert, as a statement or in an expression.
pub fn assert_arguments(node: &Node) -> &[NodeRef] {
    match &node.data {
        NodeData::ArgsBody(a) => &a.arguments,
        _ => &node.as_::<ModularArgs>().arguments,
    }
}
pub fn arg_names(arguments: &[NodeRef]) -> Vec<Option<SharedString>> {
    arguments.iter().map(|a| arg_name(a).cloned()).collect()
}
