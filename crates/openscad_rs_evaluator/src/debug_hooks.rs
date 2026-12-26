//! What a debugger attaches to a run.

use crate::colored_body::ColoredBody;
use crate::eval_error::{CallStackFrame, EvalResult};
use crate::value::Value;
use openscad_rs_parser::SharedString;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

pub type EchoFn = Rc<dyn Fn(&str)>;
pub type Vars = HashMap<SharedString, Value>;

/// Renders what the run has built so far. That can take long.
pub type GeneratePartialFn<'a> = &'a dyn Fn() -> EvalResult<Vec<ColoredBody>>;
/// Lines by file.
pub type Breakpoints = HashMap<String, BTreeSet<i32>>;

/// The variables one call sees.
#[derive(Clone, Default, Debug)]
pub struct DebugFrame {
    /// Everything visible.
    pub locals: Vars,
    /// Of `locals`, what the call itself bound.
    pub local_scope: Vars,
    pub outer_scope: Vars,
    pub dyn_names: Vec<SharedString>,
}

/// What the hook wants next.
#[derive(Default)]
pub struct DebugAction {
    pub stop: bool,
    /// Variables to set in the paused call.
    pub mods: Vars,
}
pub const DEBUGGING_STOPPED: &str = "Debugging stopped.";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PostRunAction {
    #[default]
    None,
    Stopped,
    Restart,
    Quit,
}

/// Where a run is paused.
pub struct DebugStop<'a> {
    pub line: i32,
    pub depth: usize,
    /// By breakpoint().
    pub forced: bool,
    /// Within an expression, not at a statement.
    pub expr_level: bool,
    pub origin: &'a str,
    pub call_stack: &'a [CallStackFrame],
    /// Builds the frames, innermost first; costly, so only on demand.
    pub frames: &'a dyn Fn() -> Vec<DebugFrame>,
    /// (file, line) of each child statement that a step into this one can stop at.
    pub children_positions: Option<&'a [(String, i32)]>,
    pub generate_partial: GeneratePartialFn<'a>,
    /// `Evaluator::set_fast_continue`, for use within the hook.
    pub set_fast_continue: &'a dyn Fn(Option<Breakpoints>, bool, Option<usize>),
}
pub struct ErrorStop<'a> {
    pub line: i32,
    pub header: &'a str,
    pub origin: &'a str,
    pub call_stack: &'a [CallStackFrame],
    pub frames: &'a dyn Fn() -> Vec<DebugFrame>,
    pub generate_partial: GeneratePartialFn<'a>,
}

#[derive(Clone, Default)]
pub struct DebugHooks {
    pub debug: Option<Rc<dyn Fn(&DebugStop) -> DebugAction>>,
    pub error_break: Option<Rc<dyn Fn(&ErrorStop)>>,
    /// (function, result, depth)
    pub on_return: Option<Rc<dyn Fn(&str, &Value, usize)>>,
}
