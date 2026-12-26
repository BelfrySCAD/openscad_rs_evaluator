//! Reuses geometry between renders.
//!
//! An editor parses the whole script and makes a new Evaluator for each render, so nothing is kept
//! by default. With one ManifoldCache given to all of them, each part of the model that has not
//! changed since the last render comes from the cache.
//!
//! cargo run --release --example manifold_cache_reuse

use openscad_rs_evaluator::evaluator::{EvalOptions, Evaluator};
use openscad_rs_evaluator::{eval_context::EvalContext, manifold_cache::ManifoldCache};
use openscad_rs_parser::{build_scopes, get_ast_from_string};
use std::{error::Error, sync::Arc, time::Instant};

/// The minkowski() is slow on purpose, and only the translate() around it changes.
fn render_ms(cache: &Arc<ManifoldCache>, x: i32) -> Result<f64, Box<dyn Error>> {
    let script =
        format!("translate([{x}, 0, 0]) minkowski() {{ sphere(r=6, $fn=48); sphere(r=2, $fn=48); }}");
    let ast = get_ast_from_string(script, false, "<string>")?;
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    let mut ev = Evaluator::new(EvalOptions { cache: Some(cache.clone()), ..Default::default() });
    let start = Instant::now();
    let bodies = ev.evaluate(&ast, &ctx, &Default::default(), true)?;
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(bodies.len(), 1);
    Ok(ms)
}

fn main() -> Result<(), Box<dyn Error>> {
    let cache = Arc::new(ManifoldCache::new(0));
    let cold = render_ms(&cache, 0)?;
    println!("cold render (nothing cached yet):       {cold:6.1}ms");
    let warm = render_ms(&cache, 10)?;
    println!("warm render (minkowski subtree cached): {warm:6.1}ms");
    if warm >= cold {
        return Err("expected the cached minkowski to make the second render faster".into());
    }
    println!("speedup: {:.1}x", cold / warm);
    Ok(())
}
