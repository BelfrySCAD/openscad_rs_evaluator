//! children(), render(), breakpoint() and intersection_for().

use super::prelude::*;

pub fn resolve_children(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    if let Some(f) = ev.prepare_children(&args, &inner, Some(call.position()))? {
        ev.eval_children(&f.nodes, &f.ctx)?;
    }
    Ok(CsgParams::new())
}
pub fn generate_children(_: &mut Evaluator, _: &CsgParams, c: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> {
    Ok(flatten_bodies(c))
}

pub fn resolve_render(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (_, inner) = resolve_call_args(ev, call, ctx)?;
    super::eval_block(ev, call, &inner)?;
    Ok(CsgParams::new())
}

pub fn resolve_breakpoint(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let condition = args.get(0, "condition");
    if condition.is_undef() || truthy(&condition) {
        ev.check_debug(call.node(), &inner, true, false, false)?;
    }
    Ok(CsgParams::new())
}

/// All bodies as one: the solids, or the flat shapes when there is no solid.
pub fn combine_bodies(bodies: &[ColoredBody]) -> ColoredBody {
    let solids: Vec<&ColoredBody> = bodies.iter().filter(|b| b.body.is_some()).collect();
    if let [one] = solids[..] {
        return one.clone();
    }
    if let Some(first) = solids.first() {
        let merged = Solid::batch(OpType::Add, solids.iter().filter_map(|b| b.body.clone()).collect());
        let known_empty = union_empty_of(solids.iter().copied());
        return ColoredBody { color: first.color, known_empty, ..ColoredBody::solid(merged) };
    }
    let sections: Vec<Section> = bodies.iter().filter_map(|b| b.section.clone()).collect();
    match sections.split_first() {
        None => ColoredBody::solid(Solid::default()),
        Some((first, rest)) => {
            let merged = rest.iter().fold(first.clone(), |a, b| a.plus(b));
            ColoredBody { color: bodies[0].color, ..ColoredBody::flat(merged) }
        }
    }
}

pub fn generate_intersection_for(
    ev: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let mut params = params.clone();
    params.insert("op", "intersection".into());
    super::booleans::generate_csg(ev, &params, children, node)
}
