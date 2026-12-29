//! color()

use super::prelude::*;
use super::WrapParams;
use crate::css_colors::parse_color;
use std::sync::Arc;

fn check_range(ev: &mut Evaluator, call: &Call, what: &str, v: f64) {
    if v < 0.0 || v > 1.0 {
        let text = format!("color() expects {what} between 0.0 and 1.0. Value of {:.1} is out of range", v as f32);
        ev.warn(&text, Some(call.position()));
    }
}
pub fn color_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let mut rgba = match args.get(0, "c") {
        Value::List(list) => {
            let mut rgba = [1.0; 4];
            for (channel, v) in rgba.iter_mut().zip(list.iter()) {
                *channel = v.as_num().unwrap_or(0.0);
                check_range(ev, call, "numbers", *channel);
            }
            Some(rgba)
        }
        Value::Str(name) => {
            let rgba = parse_color(&name);
            if rgba.is_none() {
                ev.warn(&format!("Unable to parse color \"{name}\""), Some(call.position()));
            }
            rgba
        }
        _ => None,
    };
    if let Some(alpha) = args.get(1, "alpha").as_num() {
        if let Some(rgba) = &mut rgba {
            rgba[3] = alpha;
        }
        check_range(ev, call, "alpha", alpha);
    }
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
