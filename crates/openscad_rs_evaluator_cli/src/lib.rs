//! The command line: `openscad-rs-evaluator in.scad -o out.stl`.

mod profile_report;

use openscad_rs_evaluator::colored_body::to_renderable_bodies;
use openscad_rs_evaluator::debug_hooks::{DebugHooks, PostRunAction, DEBUGGING_STOPPED};
use openscad_rs_evaluator::debug_repl::{DebugRepl, DeclInfo, Input, Output};
use openscad_rs_evaluator::eval_context::EvalContext;
use openscad_rs_evaluator::eval_use::resolve_use_scopes;
use openscad_rs_evaluator::evaluator::{EvalOptions, Evaluator};
use openscad_rs_evaluator::export::{export_model, ExportOptions, EXPORT_EXTENSIONS};
use openscad_rs_evaluator::import_text::{stod, stoi};
use openscad_rs_parser::{get_ast_from_file, FunctionDeclaration, ModuleDeclaration, NodeRef, StrictCommaScope};
use openscad_rs_parser::{ParameterDeclaration, Typed};
use profile_report::{format_profile_report, ProfileReport};
use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[cfg(target_family = "wasm")]
pub fn terminal_input() -> Input {
    lines_input(std::io::stdin().lock(), Rc::new(RefCell::new(std::io::stdout())))
}
/// Reads standard input, with line editing and a history where it is a terminal.
#[cfg(not(target_family = "wasm"))]
pub fn terminal_input() -> Input {
    let mut editor = None;
    Box::new(move |prompt| {
        let stdin = std::io::stdin();
        if !std::io::IsTerminal::is_terminal(&stdin) {
            return read_line(&mut stdin.lock());
        }
        if editor.is_none() {
            editor = rustyline::DefaultEditor::new().ok();
        }
        let editor = editor.as_mut()?;
        let line = editor.readline(prompt).ok()?;
        if !line.is_empty() {
            let _ = editor.add_history_entry(&line);
        }
        Some(line)
    })
}
/// Reads `input`, and writes each prompt to `out`.
pub fn lines_input(mut input: impl BufRead + 'static, out: Output) -> Input {
    Box::new(move |prompt| {
        let _ = write!(out.borrow_mut(), "{prompt}");
        read_line(&mut input)
    })
}
/// A line without its end. `None` at the end of the input.
fn read_line(input: &mut dyn BufRead) -> Option<String> {
    let mut line = vec![];
    let n = input.read_until(b'\n', &mut line).ok()?;
    line.pop_if(|c| *c == b'\n');
    (n > 0).then(|| String::from_utf8_lossy(&line).into())
}
/// Makes Ctrl-C set `pause` instead of ending the program.
fn pause_on_interrupt(pause: &Arc<AtomicBool>) {
    static PAUSE: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    *PAUSE.lock().unwrap() = Some(pause.clone());
    // It fails where the handler is there already, which is as good.
    #[cfg(not(target_family = "wasm"))]
    let _ = ctrlc::set_handler(|| {
        if let Some(pause) = &*PAUSE.lock().unwrap() {
            pause.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
}

/// The format that `path` ends in, without the dot.
fn format_for_path(path: &str) -> Option<String> {
    let ext = format!(".{}", Path::new(path).extension()?.to_str()?.to_ascii_lowercase());
    EXPORT_EXTENSIONS.contains(&&*ext).then(|| ext[1..].into())
}

fn param_signature(params: &[Typed<ParameterDeclaration>]) -> String {
    let one = |p: &Typed<ParameterDeclaration>| match &p.default_value {
        Some(value) => format!("{}={value}", p.name.name),
        None => p.name.name.to_string(),
    };
    params.iter().map(one).collect::<Vec<_>>().join(", ")
}
/// The functions and the modules, each by name.
fn declarations(nodes: &[NodeRef], main_path: &str) -> [Vec<DeclInfo>; 2] {
    let mut all = [vec![], vec![]];
    for n in nodes {
        let (kind, name, params) = if let Some(d) = n.cast::<FunctionDeclaration>() {
            (0, &d.name.name, &d.parameters)
        } else if let Some(d) = n.cast::<ModuleDeclaration>() {
            (1, &d.name.name, &d.parameters)
        } else {
            continue;
        };
        let origin = if n.position.origin.is_empty() { main_path } else { &n.position.origin };
        all[kind].push(DeclInfo {
            name: name.to_string(),
            params: param_signature(params),
            origin: origin.into(),
            line: n.position.line,
        });
    }
    for decls in &mut all {
        decls.sort_by(|a, b| a.name.cmp(&b.name));
    }
    all
}

#[derive(Default)]
struct Args {
    input: String,
    output: String,
    ascii_stl: bool,
    format: String,
    profile: String,
    profile_format: String,
    profile_sort: String,
    profile_min_self: String,
    profile_min_calls: String,
    debug: bool,
    strict_commas: bool,
}
impl Args {
    fn parse(args: &[String]) -> Args {
        let mut a =
            Args { profile_format: "text".into(), profile_sort: "self".into(), ..Default::default() };
        let mut args = args.iter().peekable();
        while let Some(arg) = args.next() {
            let option = match &**arg {
                "-o" => Some(&mut a.output),
                "--format" => Some(&mut a.format),
                "--profile" => Some(&mut a.profile),
                "--profile-format" => Some(&mut a.profile_format),
                "--profile-sort" => Some(&mut a.profile_sort),
                "--profile-min-self" => Some(&mut a.profile_min_self),
                "--profile-min-calls" => Some(&mut a.profile_min_calls),
                _ => None,
            };
            // An option without its value is taken for a file.
            if let (Some(option), Some(_)) = (option, args.peek()) {
                *option = args.next().unwrap().clone();
                continue;
            }
            match &**arg {
                "--ascii-stl" => a.ascii_stl = true,
                "--debug" => a.debug = true,
                "--strict-commas" => a.strict_commas = true,
                _ if a.input.is_empty() => a.input = arg.clone(),
                _ => {}
            }
        }
        a
    }
    fn profile_report(&self) -> Result<ProfileReport, String> {
        let mut report = ProfileReport { csv: self.profile_format == "csv", ..Default::default() };
        if self.profile.is_empty() {
            return Ok(report);
        }
        if !matches!(&*self.profile_format, "text" | "csv") {
            return Err(format!("--profile-format must be 'text' or 'csv' (got '{}')", self.profile_format));
        }
        if !matches!(&*self.profile_sort, "self" | "cumulative" | "calls" | "name") {
            let got = &self.profile_sort;
            return Err(format!("--profile-sort must be one of self|cumulative|calls|name (got '{got}')"));
        }
        report.sort.clone_from(&self.profile_sort);
        let s = &self.profile_min_self;
        if !s.is_empty() {
            let n = stod(s).ok().filter(|n| n.1 == s.len());
            report.min_self = n.ok_or(format!("--profile-min-self must be a number (got '{s}')"))?.0;
        }
        let s = &self.profile_min_calls;
        if !s.is_empty() {
            let n = stoi(s).ok().filter(|n| n.1 == s.len());
            report.min_calls = n.ok_or(format!("--profile-min-calls must be an integer (got '{s}')"))?.0;
        }
        Ok(report)
    }
}

/// Runs the program with these arguments, without its name, and gives its exit status. `input` is
/// only for `--debug`.
pub fn run_cli(args: &[String], input: Input, out: Output, err: &mut dyn Write) -> i32 {
    match run(&Args::parse(args), input, out, err) {
        Ok(()) => 0,
        Err(text) => {
            let _ = writeln!(err, "{text}");
            1
        }
    }
}

fn run(args: &Args, input: Input, out: Output, err: &mut dyn Write) -> Result<(), String> {
    if args.input.is_empty() || args.output.is_empty() {
        let formats = EXPORT_EXTENSIONS.map(|e| &e[1..]).join("|");
        return Err(format!(
            "usage: openscad-cpp-evaluator <input.scad> -o <output> [--format {formats}] [--ascii-stl] \
             [--profile FILENAME [--profile-format text|csv] [--profile-sort self|cumulative|calls|name] \
             [--profile-min-self SECONDS] [--profile-min-calls N]] [--debug] [--strict-commas]"
        ));
    }
    let format = Some(args.format.clone()).filter(|f| !f.is_empty()).or_else(|| format_for_path(&args.output));
    let Some(format) = format else {
        return Err(format!("error: cannot infer output format from '{}' -- pass --format", args.output));
    };
    let report = args.profile_report().map_err(|e| format!("error: {e}"))?;
    // Nobody left to read it is no reason to stop.
    let say = {
        let out = out.clone();
        move |line: &str| drop(writeln!(out.borrow_mut(), "{line}"))
    };

    let _strict = args.strict_commas.then(StrictCommaScope::new);
    let ast = get_ast_from_file(&args.input, false, true).map_err(|e| match e {
        openscad_rs_parser::Error::Runtime(_) => format!("ERROR: {e}"),
        _ => e.to_string(),
    })?;
    let used = resolve_use_scopes(&ast, &args.input, &say).map_err(|e| e.to_string())?;

    let repl = args.debug.then(|| {
        let mut repl = DebugRepl::new(&args.input, input, out.clone());
        pause_on_interrupt(&repl.pause);
        let [functions, modules] = declarations(&used.processed_nodes, &args.input);
        repl.set_declared_names(functions, modules);
        Rc::new(RefCell::new(repl))
    });
    let mut ask = true;
    loop {
        let mut hooks = DebugHooks::default();
        if let Some(repl) = &repl {
            if ask && !repl.borrow_mut().run_prompt() {
                return Ok(());
            }
            repl.borrow_mut().prepare_for_run();
            let [a, b, c] = [(); 3].map(|()| repl.clone());
            hooks.debug = Some(Rc::new(move |stop| a.borrow_mut().debug_hook(stop)));
            hooks.error_break = Some(Rc::new(move |stop| b.borrow_mut().error_break(stop)));
            hooks.on_return = Some(Rc::new(move |_, result, depth| c.borrow_mut().return_hook(result, depth)));
        }
        let profiling = !args.profile.is_empty();
        let echo = Some(Rc::new(say.clone()) as _);
        let mut ev = Evaluator::new(EvalOptions { echo, hooks, profiling, ..Default::default() });
        ev.set_used_file_globals(used.used_file_globals.clone());
        let ctx = EvalContext::make_root(&used.root_scope);
        let bodies = match ev.evaluate(&used.processed_nodes, &ctx, &Default::default(), true) {
            Ok(bodies) => to_renderable_bodies(&bodies, 1.0),
            Err(e) => {
                let e = e.to_string();
                if let Some(repl) = repl.as_ref().filter(|_| e == DEBUGGING_STOPPED) {
                    let action = repl.borrow_mut().take_post_run_action();
                    if matches!(action, PostRunAction::Stopped | PostRunAction::Restart) {
                        ask = action == PostRunAction::Stopped;
                        if ask {
                            say("Evaluation stopped.");
                        }
                        continue;
                    }
                }
                return Err(e);
            }
        };
        if let Some(profile) = ev.profile_result.as_ref().filter(|_| profiling) {
            std::fs::write(&args.profile, format_profile_report(&args.input, profile, &report))
                .map_err(|_| format!("error: cannot open '{}' for writing", args.profile))?;
        }
        let options = ExportOptions {
            format,
            ascii_stl: args.ascii_stl,
            csg_tree: Some(&ev.csg_tree),
            ..Default::default()
        };
        for problem in export_model(&args.output, &bodies, &options).map_err(|e| format!("ERROR: {e}"))? {
            let _ = writeln!(err, "WARNING: export: {problem}");
        }
        say(&format!("Exported to {}", args.output));
        return Ok(());
    }
}
