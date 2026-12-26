//! Attaches a debugger to a run.
//!
//! The hook is called before about every statement. It can look at the variables, change them, and
//! stop the run. A real debugger with breakpoints and steps needs no more than this: see
//! debug_repl.rs in the command line tool.
//!
//! cargo run --example minimal_debugger

use openscad_rs_evaluator::colored_body::ColoredBody;
use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugHooks, DebugStop};
use openscad_rs_evaluator::eval_error::EvalResult;
use openscad_rs_evaluator::evaluator::{EvalOptions, Evaluator};
use openscad_rs_evaluator::value::{fmt_value, Value};
use openscad_rs_evaluator::eval_context::EvalContext;
use openscad_rs_parser::{build_scopes, get_ast_from_string};
use std::rc::Rc;

const SCRIPT: &str = "width = 10;
cube([width, width, width]);
translate([20, 0, 0]) sphere(r=5, $fn=16);
";

fn run(hook: impl Fn(&DebugStop) -> DebugAction + 'static) -> EvalResult<Vec<ColoredBody>> {
    let ast = get_ast_from_string(SCRIPT, false, "<string>").expect("the script is correct");
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let hooks = DebugHooks { debug: Some(Rc::new(hook)), ..Default::default() };
    Evaluator::new(EvalOptions { hooks, ..Default::default() }).evaluate(&ast, &ctx, &Default::default(), true)
}

fn main() -> EvalResult<()> {
    println!("1. trace every statement:");
    let bodies = run(|stop| {
        let locals = (stop.frames)().into_iter().next().unwrap_or_default().locals;
        let locals: Vec<String> = locals.iter().map(|(k, v)| format!("{k}: {}", fmt_value(v))).collect();
        println!("  line {}  depth={}  locals={{{}}}", stop.line, stop.depth, locals.join(", "));
        DebugAction::default()
    })?;
    println!("  -> {} bodies\n", bodies.len());
    assert_eq!(bodies.len(), 2);

    println!("2. stop at a breakpoint:");
    let stopped = run(|stop| {
        let here = stop.line == 3; // translate(...) sphere(...)
        if here {
            println!("  breakpoint hit at line {}", stop.line);
        }
        DebugAction { stop: here, ..Default::default() }
    });
    assert!(stopped.is_err(), "expected the run to stop at the breakpoint");
    println!("  evaluation aborted as expected\n");

    println!("3. change a variable before the cube:");
    let bodies = run(|stop| {
        let mut action = DebugAction::default();
        if stop.line == 2 {
            action.mods.insert("width".into(), Value::Num(2.0));
        }
        action
    })?;
    let bounds = bodies[0].body.as_ref().expect("a cube").bounding_box();
    let size = bounds.max.x - bounds.min.x;
    println!("  cube size after override: {size} (script said width=10)");
    assert_eq!(size, 2.0);
    Ok(())
}
