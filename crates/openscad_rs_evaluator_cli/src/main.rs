use openscad_rs_evaluator_cli::{run_cli, terminal_input};
use std::cell::RefCell;
use std::rc::Rc;

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let out = Rc::new(RefCell::new(std::io::stdout()));
    std::process::exit(run_cli(&args, terminal_input(), out, &mut std::io::stderr()));
}
