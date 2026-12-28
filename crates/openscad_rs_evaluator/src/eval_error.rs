//! Errors, and how errors and warnings are worded.

use crate::eval_context::EvalContext;
use openscad_rs_parser::utf8_path;
use openscad_rs_parser::{NodeRef, ParameterDeclaration, Position, SharedString, Typed};
use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};

/// A runtime error. The message is the whole text OpenSCAD would print: "ERROR: ...", then the
/// TRACE lines.
#[derive(Clone, Debug)]
pub struct EvalError(Box<Inner>);
#[derive(Clone, Debug)]
struct Inner {
    message: String,
    too_deep: bool,
}
pub type EvalResult<T> = Result<T, EvalError>;

impl EvalError {
    pub fn new(message: impl Into<String>) -> Self {
        EvalError(Box::new(Inner { message: message.into(), too_deep: false }))
    }
    /// A value nested too deep to walk into. It names no place yet: the call it happened in adds it.
    pub fn too_deep(message: impl Into<String>) -> Self {
        EvalError(Box::new(Inner { message: message.into(), too_deep: true }))
    }
    pub fn is_too_deep(&self) -> bool {
        self.0.too_deep
    }
    pub fn message(&self) -> &str {
        &self.0.message
    }
}
impl std::fmt::Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}
impl std::error::Error for EvalError {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameKind {
    Module,
    Function,
}

/// One active call.
#[derive(Clone)]
pub struct CallStackFrame {
    pub kind: FrameKind,
    pub name: SharedString,
    /// The node whose position is the call's.
    pub call: Option<NodeRef>,
    /// The FunctionDeclaration, FunctionLiteral or ModuleDeclaration called.
    pub decl: NodeRef,
    /// The running body's bindings, for a debugger; kept only when one is attached.
    pub body_ctx: Option<EvalContext>,
}
impl CallStackFrame {
    pub fn call_position(&self) -> Option<&Position> {
        self.call.as_ref().map(|n| &n.position)
    }
}

thread_local! {
    static DOCUMENT_ROOT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The directory messages name files relative to: the main file's. One per thread.
pub fn set_document_root(main_file: &str) {
    let root = if main_file.is_empty() {
        String::new()
    } else {
        utf8_path::parent_path(&utf8_path::absolute(main_file)).to_string()
    };
    DOCUMENT_ROOT.set(root);
}
pub fn document_root() -> String {
    DOCUMENT_ROOT.with_borrow(String::clone)
}

/// `path` as seen from the directory `base`, links resolved; unchanged when it is not absolute,
/// `base` is empty, the system refuses either, or there is no way from one to the other.
pub fn relative_to(path: &str, base: &str) -> String {
    if base.is_empty() || !Path::new(path).is_absolute() {
        return path.into();
    }
    let real = |p| utf8_path::try_weakly_canonical(p).map(PathBuf::from);
    let (Ok(p), Ok(b)) = (real(path), real(base)) else { return path.into() };
    let (p, b): (Vec<Component>, Vec<Component>) = (p.components().collect(), b.components().collect());
    let shared = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    #[cfg(windows)] // on another drive
    if shared == 0 {
        return path.into();
    }
    let up = b[shared..].iter().map(|_| "..".into());
    let down = p[shared..].iter().map(|c| c.as_os_str().to_string_lossy());
    let parts: Vec<std::borrow::Cow<str>> = up.chain(down).collect();
    if parts.is_empty() { ".".into() } else { parts.join("/") }
}

/// " in file {origin}, line {line}", or nothing without a position.
pub fn loc_suffix(pos: Option<&Position>) -> String {
    loc_suffix_from(pos, &document_root())
}
pub fn loc_suffix_from(pos: Option<&Position>, base: &str) -> String {
    pos.map(|p| format!(" in file {}, line {}", relative_to(&p.origin, base), p.line)).unwrap_or_default()
}

/// The TRACE lines, innermost call first. A deep stack shows its 10 frames at each end.
pub fn trace_lines(pos: Option<&Position>, stack: &[CallStackFrame], innermost: &str) -> Vec<String> {
    const EACH_END: usize = 10;
    let mut lines = vec![];
    if !innermost.is_empty() {
        lines.push(format!("TRACE: called by '{innermost}'{}", loc_suffix(pos)));
    }
    let total = stack.len();
    for (i, frame) in stack.iter().rev().enumerate() {
        if total > 2 * EACH_END && (EACH_END..total - EACH_END).contains(&i) {
            if i == EACH_END {
                let skipped = total - 2 * EACH_END;
                lines.push(format!("TRACE: ... {skipped} more frame{} ...", if skipped == 1 { "" } else { "s" }));
            }
            continue;
        }
        if frame.kind == FrameKind::Module {
            lines.push(format!("TRACE: call of '{}()'{}", frame.name, loc_suffix(Some(&frame.decl.position))));
        }
        lines.push(format!("TRACE: called by '{}'{}", frame.name, loc_suffix(frame.call_position())));
    }
    lines
}

pub fn format_error(msg: &str, pos: Option<&Position>, stack: &[CallStackFrame], innermost: &str) -> String {
    let mut full = format!("ERROR: {msg}{}", loc_suffix(pos));
    for line in trace_lines(pos, stack, innermost) {
        full = full + "\n" + &line;
    }
    full
}

/// "WARNING: ..." where it happened, then ", from ..." for the user's own line that led there, then
/// the TRACE lines. OpenSCAD prints only the first of these, which for a warning inside a library
/// says nothing about which call caused it.
pub fn format_warning(msg: &str, pos: Option<&Position>, stack: &[CallStackFrame]) -> String {
    let mut full = format!("WARNING: {msg}{}", loc_suffix(pos));
    if let Some(entry) = stack.first().and_then(CallStackFrame::call_position) {
        if !pos.is_some_and(|p| p.origin == entry.origin && p.line == entry.line) {
            full += &format!(", from {}, line {}", relative_to(&entry.origin, &document_root()), entry.line);
        }
    }
    for line in trace_lines(pos, stack, "") {
        full = full + "\n" + &line;
    }
    full
}

/// A $-name other than $children sets a dynamic variable, so it needs no parameter to match.
pub fn is_config_variable(name: &str) -> bool {
    name.starts_with('$') && name != "$children"
}
pub fn declares_param(params: &[Typed<ParameterDeclaration>], name: &str) -> bool {
    params.iter().any(|p| p.name.name == *name)
}

/// What is wrong with a named argument, if anything. A named argument gets one warning at most, and
/// the last value given wins in every case.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NamedArgWarning {
    None,
    Unexpected,
    SuppliedTwice,
    OverridesPositional,
}
impl NamedArgWarning {
    pub fn message(self, name: &str) -> Option<String> {
        match self {
            NamedArgWarning::None => None,
            NamedArgWarning::Unexpected => Some(unexpected_named_arg(name)),
            NamedArgWarning::SuppliedTwice => Some(format!("argument \"{name}\" supplied more than once")),
            NamedArgWarning::OverridesPositional => Some(format!("argument \"{name}\" overrides positional argument")),
        }
    }
}
pub fn unexpected_named_arg(name: &str) -> String {
    format!("variable \"{name}\" not specified as parameter")
}
pub const TOO_MANY_POSITIONAL: &str = "Too many unnamed arguments supplied";

/// Fed one call's arguments in order, says what each named one is to be warned about.
#[derive(Default)]
pub struct ArgWarningTracker {
    named: Vec<SharedString>,
    positional: Vec<SharedString>,
}
impl ArgWarningTracker {
    /// `declared`: the callee has a parameter of this name.
    pub fn named(&mut self, name: &str, declared: bool) -> NamedArgWarning {
        let w = if self.is_named(name) {
            NamedArgWarning::SuppliedTwice
        } else if self.positional.iter().any(|p| p == name) {
            NamedArgWarning::OverridesPositional
        } else if !declared && !is_config_variable(name) {
            NamedArgWarning::Unexpected
        } else {
            NamedArgWarning::None
        };
        self.named.push(name.into());
        w
    }
    /// A positional argument was bound to `param`.
    pub fn positional(&mut self, param: &str) {
        self.positional.push(param.into());
    }
    /// Whether an earlier argument named `param`, so a positional one skips it.
    pub fn is_named(&self, param: &str) -> bool {
        self.named.iter().any(|n| n == param)
    }
}
