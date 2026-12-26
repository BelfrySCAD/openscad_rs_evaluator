//! color()

use super::prelude::*;
use super::WrapParams;
use crate::css_colors::parse_color;
use std::sync::Arc;

pub fn color_params(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<WrapParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let mut rgba = None;
    match args.get(0, "c") {
        Value::Str(s) => {
            rgba = parse_color(&s);
            if rgba.is_none() {
                ev.warn(&format!("Unable to parse color \"{s}\""), pos);
            }
        }
        Value::List(l) => {
            let mut c = [1.0; 4];
            for (i, c) in c.iter_mut().enumerate() {
                if let Some(v) = l.get(i) {
                    *c = to_double_lenient(v);
                }
                if *c > 1.0 || *c < 0.0 {
                    let text = format!("color() expects numbers between 0.0 and 1.0. Value of {c:.1} is out of range");
                    ev.warn(&text, pos);
                }
            }
            rgba = Some(c);
        }
        _ => {}
    }
    if let Value::Num(a) = args.get(1, "alpha") {
        if let Some(c) = &mut rgba {
            c[3] = a;
        }
        if !(0.0..=1.0).contains(&a) && !a.is_nan() {
            ev.warn(&format!("color() expects alpha between 0.0 and 1.0. Value of {a:.1} is out of range"), pos);
        }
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
