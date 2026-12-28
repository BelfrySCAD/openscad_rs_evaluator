//! A debugger at the command line, with commands like gdb's.

use crate::debug_hooks::{DebugAction, DebugFrame, DebugStop, ErrorStop, PostRunAction, Vars};
use crate::eval_error::CallStackFrame;
use crate::import_text::{stod, stoi};
use crate::value::{fmt_value, Value};
use openscad_rs_parser::utf8_path::weakly_canonical;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Shared with the echo function of the run.
pub type Output = Rc<RefCell<dyn Write>>;

/// Asks for a line with this prompt. `None` at the end of the input.
pub type Input = Box<dyn FnMut(&str) -> Option<String>>;

/// A function or module, to be listed and found by name.
#[derive(Clone, Debug, Default)]
pub struct DeclInfo {
    pub name: String,
    /// `a, b=2`
    pub params: String,
    pub origin: String,
    pub line: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Into,
    Over,
    Out,
    ToChild,
}
/// A step under way, and where it began.
struct Stepping {
    how: Step,
    line: i32,
    depth: usize,
    origin: String,
    /// The file of the call that runs the code stepped over; `None` in a child block.
    caller: Option<String>,
}
/// Where the run is paused.
struct Pause<'a> {
    line: i32,
    depth: usize,
    origin: &'a str,
    frames: Vec<DebugFrame>,
    calls: &'a [CallStackFrame],
    children: Option<&'a [(String, i32)]>,
}

pub struct DebugRepl {
    input: Input,
    out: Output,
    source_path: String,
    lines_by_origin: HashMap<String, Rc<[String]>>,
    breakpoints: BTreeMap<String, BTreeSet<i32>>,
    /// The first statement of a run pauses it.
    break_on_first: bool,
    stepping: Option<Stepping>,
    child_targets: HashSet<(String, i32)>,
    pending_mods: Vars,
    print_count: usize,
    quit: bool,
    /// Set to true, as by Ctrl-C, it pauses the run at its next statement.
    pub pause: Arc<AtomicBool>,
    functions: Vec<DeclInfo>,
    modules: Vec<DeclInfo>,
    post_run_action: PostRunAction,
    /// What an empty line does again: a command and its argument.
    repeatable: (String, String),
}

const PRE_RUN_HELP: &str = r#"Commands (before "run"):
  run, r, restart        Start evaluating the script
  break [file:]line, b   Set a breakpoint
  delete [file:]line, d  Delete a breakpoint (no args: delete all)
  info breakpoints       List breakpoints
  info modules           List user-defined modules
  info functions         List user-defined functions
  list [line|name], l    Show source around a line, or a function/module
                          ("foo" if unambiguous, else "function:foo"/"module:foo")
  quit, q, exit          Exit without running
  help, h                Show this text
(Enter on a blank line repeats the last restart/list)
"#;
const PAUSED_HELP: &str = r#"Commands (while paused):
  continue, c             Resume until the next breakpoint
  step, s                 Step into the next statement/call
  next, n                 Step over the next statement (don't descend into calls)
  finish, fin             Run until the current call returns
  child, sc               Step to child: run until children()/children(N) forwards
                          control to one of this call's own { ... } children
                          (or it returns, if it never calls children() at all)
  stop                    Abort the current evaluation, return to the pre-run prompt
  restart, r              Abort the current evaluation and run again from the start
  print <name>, p         Print a variable's value
  backtrace, bt, where    Show the call stack (innermost first)
  up                      Select the caller frame (view its variables)
  down                    Select the callee frame
  frame [n], f            Select frame #n (no arg: show the current frame)
  info breakpoints        List breakpoints
  info variables          List the selected frame's variables
  info modules            List user-defined modules
  info functions          List user-defined functions
  list [line|name], l     Show source around a line, or a function/module
                          ("foo" if unambiguous, else "function:foo"/"module:foo")
  break [file:]line, b    Set a breakpoint
  delete [file:]line, d   Delete a breakpoint (no args: delete all)
  set <name>=<value>      Override a variable's value on resume
  quit, q, exit           Abort evaluation
  help, h                 Show this text
(Enter on a blank line repeats the last step/next/child/restart/
 continue/finish/list)
"#;

fn base_name(path: &str) -> String {
    Path::new(path).file_name().map_or(String::new(), |n| n.to_string_lossy().into())
}
fn read_lines(path: &str) -> Rc<[String]> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.into()
}
fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\r', '\n'])
}
fn split_first_word(line: &str) -> (String, String) {
    let line = trim(line);
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    (word.into(), trim(rest).into())
}
/// `s`, if all of it is a whole number.
fn whole_number(s: &str) -> Option<i32> {
    stoi(s).ok().filter(|n| n.1 == s.len()).map(|n| n.0)
}
/// The number that `s` begins with. A negative one is larger than any frame number.
fn frame_number(s: &str) -> Option<usize> {
    let (negative, digits) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let n: usize = digits[..end].parse().ok()?;
    Some(if negative { n.wrapping_neg() } else { n })
}
/// What `set` takes. Anything else is undef.
fn parse_value(s: &str) -> Value {
    match s {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if let Some((n, _)) = stod(s).ok().filter(|n| n.1 == s.len()) {
        return Value::Num(n);
    }
    match s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        Some(text) => Value::Str(text.into()),
        None => Value::Undef,
    }
}

impl DebugRepl {
    pub fn new(source_path: &str, input: Input, out: Output) -> Self {
        let path = weakly_canonical(source_path);
        DebugRepl {
            input,
            out,
            lines_by_origin: HashMap::from([(path.clone(), read_lines(source_path))]),
            source_path: path,
            breakpoints: BTreeMap::new(),
            break_on_first: true,
            stepping: None,
            child_targets: HashSet::new(),
            pending_mods: Vars::default(),
            print_count: 0,
            quit: false,
            pause: Arc::default(),
            functions: vec![],
            modules: vec![],
            post_run_action: PostRunAction::None,
            repeatable: Default::default(),
        }
    }
    pub fn set_declared_names(&mut self, functions: Vec<DeclInfo>, modules: Vec<DeclInfo>) {
        (self.functions, self.modules) = (functions, modules);
        for d in self.functions.iter_mut().chain(&mut self.modules) {
            d.origin = weakly_canonical(&d.origin);
        }
    }
    pub fn prepare_for_run(&mut self) {
        self.quit = false;
        self.post_run_action = PostRunAction::None;
        self.break_on_first = true;
        self.stepping = None;
        self.child_targets.clear();
        self.pending_mods.clear();
    }
    pub fn take_post_run_action(&mut self) -> PostRunAction {
        std::mem::take(&mut self.post_run_action)
    }

    /// A terminal that is gone is no reason to stop.
    fn say(&self, text: &str) {
        let _ = self.out.borrow_mut().write_all(text.as_bytes());
    }
    /// The next command and its argument. An empty line repeats the last one that can be.
    fn read_command(&mut self) -> Option<(String, String)> {
        loop {
            let Some(line) = (self.input)("(scad-dbg) ") else {
                self.say("\n");
                return None;
            };
            let (command, argument) = split_first_word(&line);
            if !command.is_empty() {
                return Some((command, argument));
            }
            if !self.repeatable.0.is_empty() {
                return Some(self.repeatable.clone());
            }
        }
    }

    fn resolve_origin(&self, origin: &str) -> String {
        if origin.is_empty() { self.source_path.clone() } else { weakly_canonical(origin) }
    }
    /// `[file:]line`
    fn parse_location(&self, argument: &str) -> (String, Option<i32>) {
        match trim(argument).rsplit_once(':') {
            Some((file, line)) => (weakly_canonical(file), whole_number(line)),
            None => (self.source_path.clone(), whole_number(trim(argument))),
        }
    }
    fn add_breakpoint(&mut self, argument: &str) {
        let (origin, Some(line)) = self.parse_location(argument) else {
            return self.say("Usage: break [file:]line\n");
        };
        self.say(&format!("Breakpoint set at {}:{line}\n", base_name(&origin)));
        self.breakpoints.entry(origin).or_default().insert(line);
    }
    fn delete_breakpoint(&mut self, argument: &str) {
        if argument.is_empty() {
            self.breakpoints.clear();
            return self.say("All breakpoints deleted\n");
        }
        let (origin, Some(line)) = self.parse_location(argument) else {
            return self.say("Usage: delete [file:]line\n");
        };
        if let Some(lines) = self.breakpoints.get_mut(&origin) {
            lines.remove(&line);
        }
    }
    fn print_breakpoints(&self) {
        let all: String = self
            .breakpoints
            .iter()
            .flat_map(|(origin, lines)| lines.iter().map(move |l| (origin, l)))
            .map(|(origin, line)| format!("breakpoint at {}:{line}\n", base_name(origin)))
            .collect();
        self.say(if all.is_empty() { "No breakpoints set.\n" } else { &all });
    }
    fn print_declarations(&self, declarations: &[DeclInfo], kind: &str) {
        if declarations.is_empty() {
            return self.say(&format!("No user-defined {kind}.\n"));
        }
        self.say(&format!("User-defined {kind}:\n"));
        for d in declarations {
            self.say(&format!("  {}({}) at {}:{}\n", d.name, d.params, base_name(&d.origin), d.line));
        }
    }

    /// Shows the lines around one: `argument`, a line or a name, or else the `paused` one.
    fn list_source(&mut self, argument: &str, paused: Option<(&str, i32)>) {
        let (mut origin, mut target) = match paused {
            Some((origin, line)) => (origin.to_string(), line),
            None => (self.source_path.clone(), 1),
        };
        let mut marked = paused.map(|p| p.1);
        if let Some(line) = whole_number(argument) {
            target = line;
        } else if !argument.is_empty() {
            let (kind, name) = argument.split_once(':').unwrap_or(("", argument));
            let find = |of: &str, all: &[DeclInfo]| {
                let asked = kind.is_empty() || kind == of;
                all.iter().find(|d| asked && d.name == name).map(|d| (d.origin.clone(), d.line))
            };
            let found = match (find("function", &self.functions), find("module", &self.modules)) {
                (Some(_), Some(_)) => {
                    return self.say(&format!(
                        "Both a function and a module are named \"{name}\" -- use \"list function:{name}\" \
                         or \"list module:{name}\".\n"
                    ));
                }
                (function, module) => function.or(module),
            };
            let Some(found) = found else {
                return self.say(&format!("No symbol \"{name}\" in current context.\n"));
            };
            (origin, target) = found;
            marked = None;
        }
        let lines = match self.lines_by_origin.get(&origin) {
            Some(lines) => lines.clone(),
            None => {
                let lines = read_lines(&origin);
                self.lines_by_origin.insert(origin, lines.clone());
                lines
            }
        };
        if lines.is_empty() {
            return self.say("No source available.\n");
        }
        let last = (lines.len() as i32).min(target.saturating_add(4));
        for n in target.saturating_sub(5).max(1)..=last {
            let marker = if marked == Some(n) { "->" } else { "  " };
            self.say(&format!("{marker}{n:4}\t{}\n", lines[n as usize - 1]));
        }
    }

    fn set_variable(&mut self, argument: &str) {
        let Some((name, value)) = argument.split_once('=') else {
            return self.say("Usage: set <name>=<value>\n");
        };
        let (name, value) = (trim(name), parse_value(trim(value)));
        self.say(&format!("{name} will be set to {} on resume\n", fmt_value(&value)));
        self.pending_mods.insert(name.into(), value);
    }
    fn print_variable(&mut self, name: &str, visible: &Vars) {
        if name.is_empty() {
            return self.say("Usage: print <name>\n");
        }
        let Some(value) = visible.get(name) else {
            return self.say(&format!("No symbol \"{name}\" in current context.\n"));
        };
        self.print_count += 1;
        self.say(&format!("${} = {}\n", self.print_count, fmt_value(value)));
    }
    fn print_variables(&self, visible: &Vars) {
        if visible.is_empty() {
            return self.say("No variables in current context.\n");
        }
        for (name, value) in visible.iter().collect::<BTreeMap<_, _>>() {
            self.say(&format!("{name} = {}\n", fmt_value(value)));
        }
    }
    /// Shows frame `k`, counted from the innermost, and where it is.
    fn print_frame(&self, k: usize, at: &Pause) {
        let from_inside = |i: usize| at.calls.iter().rev().nth(i);
        let name = from_inside(k).map_or("<toplevel>".into(), |f| format!("{}()", f.name));
        // An outer frame is where it calls the next one in.
        let (origin, line) = match k.min(at.calls.len()).checked_sub(1).and_then(from_inside) {
            None => (at.origin.to_string(), at.line),
            Some(call) => match call.call_position() {
                Some(p) => (p.origin.to_string(), p.line),
                None => (self.source_path.clone(), 0),
            },
        };
        let file = if origin.is_empty() { "?".into() } else { base_name(&origin) };
        self.say(&format!("#{k}  {name} at {file}:{line}\n"));
    }

    /// The commands that mean the same before a run and while it is paused. `false`: `command` is
    /// none of them.
    fn common_command(&mut self, command: &str, argument: &str, paused: Option<&Pause>) -> bool {
        match (command, argument) {
            ("break" | "b", _) => self.add_breakpoint(argument),
            ("delete" | "d", _) => self.delete_breakpoint(argument),
            ("info", _) if argument.starts_with("break") => self.print_breakpoints(),
            ("info", "modules") => self.print_declarations(&self.modules, "modules"),
            ("info", "functions") => self.print_declarations(&self.functions, "functions"),
            ("info", _) => self.say(&format!("Undefined info command: \"{argument}\". Try \"help\".\n")),
            ("list" | "l", _) => {
                self.repeatable = ("list".into(), argument.into());
                self.list_source(argument, paused.map(|p| (p.origin, p.line)));
            }
            ("help" | "h", _) => self.say(if paused.is_some() { PAUSED_HELP } else { PRE_RUN_HELP }),
            _ => return false,
        }
        true
    }

    /// Takes commands until the script is to run. `false`: it is not.
    pub fn run_prompt(&mut self) -> bool {
        self.say(&format!("Reading symbols from {}...\n", self.source_path));
        while let Some((command, argument)) = self.read_command() {
            match (&*command, &*argument) {
                ("run" | "r" | "restart", _) => {
                    self.repeatable = ("restart".into(), String::new());
                    return true;
                }
                ("quit" | "q" | "exit", _) => return false,
                ("info", "variables") => self.say("No variables to show before \"run\".\n"),
                _ if self.common_command(&command, &argument, None) => {}
                _ => self.say(&format!("Undefined command: \"{command}\". Try \"help\".\n")),
            }
        }
        false
    }

    /// For `DebugHooks::debug`.
    pub fn debug_hook(&mut self, stop: &DebugStop) -> DebugAction {
        if self.quit {
            return DebugAction { stop: true, ..Default::default() };
        }
        let (line, depth) = (stop.line, stop.depth);
        let origin = self.resolve_origin(stop.origin);
        let step_hit = self.stepping.as_ref().is_some_and(|s| match s.how {
            // Into another file only where the code stepped over returns to it: its caller's, or the
            // main file. Any other was only passed through: an include ahead, or a library that ran
            // the child just left.
            Step::Over if origin != s.origin => {
                let returned = depth < s.depth;
                returned && s.caller.as_ref() == Some(&origin)
                    || (returned || depth == 0) && origin == self.source_path
            }
            Step::Over => depth <= s.depth && line != s.line,
            Step::Into => line != s.line || origin != s.origin,
            Step::Out => depth < s.depth,
            Step::ToChild => self.child_targets.contains(&(origin.clone(), line)) || depth < s.depth,
        });
        let interrupted = self.pause.swap(false, Ordering::Relaxed);
        let breakpoint = self.breakpoints.get(&origin).is_some_and(|l| l.contains(&line));
        let first = self.break_on_first && origin == self.source_path;
        if !(stop.forced || interrupted || !stop.expr_level && (first || breakpoint || step_hit)) {
            return DebugAction::default();
        }
        self.break_on_first = false;
        self.stepping = None;
        let frames = (stop.frames)();
        let what = if interrupted { "Interrupted" } else { "Breakpoint hit" };
        self.say(&format!("\n{what} at {}:{line}\n", base_name(&origin)));
        self.list_source("", Some((&origin, line)));
        let children = stop.children_positions;
        self.interact(Pause { line, depth, origin: &origin, frames, calls: stop.call_stack, children })
    }
    /// For `DebugHooks::error_break`.
    pub fn error_break(&mut self, stop: &ErrorStop) {
        if self.quit {
            return;
        }
        let (line, calls) = (stop.line, stop.call_stack);
        let origin = self.resolve_origin(stop.origin);
        self.say(&format!("\n{}\n", stop.header));
        self.list_source("", Some((&origin, line)));
        let frames = (stop.frames)();
        self.say("(evaluation will abort once you resume; inspect state, then continue/quit)\n");
        self.interact(Pause { line, depth: calls.len(), origin: &origin, frames, calls, children: None });
    }
    /// For `DebugHooks::on_return`.
    pub fn return_hook(&mut self, result: &Value, depth: usize) {
        if self.stepping.as_ref().is_some_and(|s| s.how == Step::Out && s.depth == depth) {
            self.print_count += 1;
            self.say(&format!("Value returned is ${} = {}\n", self.print_count, fmt_value(result)));
        }
    }

    fn abort(&mut self, action: PostRunAction) -> DebugAction {
        self.quit = true;
        self.post_run_action = action;
        DebugAction { stop: true, ..Default::default() }
    }
    fn resume(&mut self, command: &str, how: Option<Step>, at: &Pause) -> DebugAction {
        self.repeatable = (command.into(), String::new());
        if let Some(how) = how {
            // In a child block the innermost frame is the module that ran it.
            let caller = at.calls.last().filter(|f| self.resolve_origin(&f.decl.position.origin) == at.origin);
            let caller = caller.and_then(|f| f.call_position()).map(|p| self.resolve_origin(&p.origin));
            self.stepping = Some(Stepping { how, line: at.line, depth: at.depth, origin: at.origin.into(), caller });
        }
        if how == Some(Step::ToChild) {
            let targets = at.children.unwrap_or_default().iter();
            self.child_targets = targets.map(|(origin, line)| (self.resolve_origin(origin), *line)).collect();
        }
        DebugAction { stop: false, mods: std::mem::take(&mut self.pending_mods) }
    }
    /// Takes commands until the run is to go on or to end.
    fn interact(&mut self, at: Pause) -> DebugAction {
        let mut current = 0;
        let nothing = Vars::default();
        while let Some((command, argument)) = self.read_command() {
            let visible = at.frames.get(current).map_or(&nothing, |f| &f.locals);
            match (&*command, &*argument) {
                ("continue" | "c", _) => return self.resume("continue", None, &at),
                ("step" | "s", _) => return self.resume("step", Some(Step::Into), &at),
                ("next" | "n", _) => return self.resume("next", Some(Step::Over), &at),
                ("finish" | "fin", _) => return self.resume("finish", Some(Step::Out), &at),
                ("child" | "sc", _) => return self.resume("child", Some(Step::ToChild), &at),
                ("stop", _) => return self.abort(PostRunAction::Stopped),
                ("restart" | "r", _) => {
                    self.repeatable = ("restart".into(), String::new());
                    return self.abort(PostRunAction::Restart);
                }
                ("quit" | "q" | "exit", _) => return self.abort(PostRunAction::Quit),
                ("print" | "p", name) => self.print_variable(name, visible),
                ("up", _) if current + 1 < at.frames.len() => {
                    current += 1;
                    self.print_frame(current, &at);
                }
                ("up", _) => self.say("Already at the outermost frame.\n"),
                ("down", _) if current > 0 => {
                    current -= 1;
                    self.print_frame(current, &at);
                }
                ("down", _) => self.say("Already at the innermost frame.\n"),
                ("frame" | "f", "") => self.print_frame(current, &at),
                ("frame" | "f", n) => match frame_number(n) {
                    Some(k) if k < at.frames.len() => {
                        current = k;
                        self.print_frame(k, &at);
                    }
                    Some(_) => {
                        self.say(&format!("No frame #{n} (have 0..{}).\n", at.frames.len().saturating_sub(1)));
                    }
                    None => self.say("Usage: frame <n>\n"),
                },
                ("backtrace" | "bt" | "where", _) => {
                    for k in 0..=at.calls.len() {
                        self.print_frame(k, &at);
                    }
                }
                ("info", "variables") => self.print_variables(visible),
                ("set", _) => self.set_variable(&argument),
                _ if self.common_command(&command, &argument, Some(&at)) => {}
                _ => self.say(&format!("Undefined command: \"{command}\". Try \"help\".\n")),
            }
        }
        self.abort(PostRunAction::Quit)
    }
}
