//! A tripwire for the speed of the evaluator's busiest paths: deep recursion of a function, a list
//! comprehension over a range, and a loop that calls builtin functions and modules each time.
//!
//! cargo run --release --example eval_perf_benchmark

use openscad_rs_evaluator::{eval_context::EvalContext, evaluator::Evaluator};
use openscad_rs_parser::{build_scopes, get_ast_from_string};
use std::time::Instant;

const SCRIPT: &str = "
function fib(n) = n < 2 ? n : fib(n - 1) + fib(n - 2);
echo(fib(16));

pts = [for (i = [0:49999]) [i, sin(i), cos(i)]];
for (p = pts)
    translate([p[0], abs(p[1]), p[2]]) cube([1, 1, 1]);
";

// ponytail: a generous fixed limit, not a target. It trips on a real regression, not on noise.
const LIMIT_MS: f64 = 5000.0;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ast = get_ast_from_string(SCRIPT, false, "<string>")?;
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let start = Instant::now();
    let bodies = Evaluator::default().evaluate(&ast, &ctx, &Default::default(), true)?;
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(bodies.len(), 50000, "one body for each pass of the loop");
    println!("eval_perf_benchmark: {ms:.1}ms (fib(16) + 50000-iteration for-loop)");
    if ms > LIMIT_MS {
        return Err(format!("took {ms}ms, expected under {LIMIT_MS}ms").into());
    }
    Ok(())
}
