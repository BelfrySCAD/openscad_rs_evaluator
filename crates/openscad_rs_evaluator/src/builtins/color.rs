//! color()

use super::prelude::*;
use super::WrapParams;
use std::sync::Arc;

pub fn color_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let _ = args;
    let rgba = None; // CLEAN-ROOM: to be written from the behaviour specification.
    let inner = inner.child_ctx(CtxOverrides { color: rgba, ..Default::default() });
    Ok((CsgParams::from([("rgba", color_to_value(&rgba))]), inner))
}
pub fn resolve_color(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (params, inner) = color_params(ev, call, ctx)?;
    super::eval_block(ev, call, &inner)?;
    Ok(params)
}

fn recolor(b: &mut ColoredBody, rgba: Rgba) {
    b.color = Some(rgba);
    if let Some(parts) = &mut b.merged_from {
        let mut all = (**parts).clone();
        all.iter_mut().for_each(|p| recolor(p, rgba));
        *parts = Arc::new(all);
    }
}
pub fn generate_color(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let mut bodies = flatten_bodies(children);
    if let Some(rgba) = value_to_color(param(params, "rgba")) {
        for b in &mut bodies {
            recolor(b, rgba);
            if !ev.measuring() {
                ev.record_run_colors(b, Some(rgba));
            }
        }
    }
    Ok(bodies)
}
