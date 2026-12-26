use super::prelude::*;

/// A radius given as itself or as a diameter; the diameter wins. What is no number is not given.
pub fn lookup_radius(
    ev: &mut Evaluator,
    args: &CallArgs,
    r_pos: Option<usize>,
    d_pos: Option<usize>,
    r: &str,
    d: &str,
    pos: Option<&Position>,
) -> Option<f64> {
    let radius = args.get(r_pos, r).as_num();
    let Some(diameter) = args.get(d_pos, d).as_num() else { return radius };
    if radius.is_some() {
        ev.warn(&format!("Ignoring radius argument \"{r}\" as diameter \"{d}\" is defined too."), pos);
    }
    Some(diameter / 2.0)
}
pub fn resolve_cube(_: &mut Evaluator, _: &Call, _: &EvalContext) -> EvalResult<CsgParams> { todo!() }
pub fn resolve_sphere(_: &mut Evaluator, _: &Call, _: &EvalContext) -> EvalResult<CsgParams> { todo!() }
pub fn resolve_cylinder(_: &mut Evaluator, _: &Call, _: &EvalContext) -> EvalResult<CsgParams> { todo!() }
pub fn resolve_polyhedron(_: &mut Evaluator, _: &Call, _: &EvalContext) -> EvalResult<CsgParams> { todo!() }
pub fn generate_cube(_: &mut Evaluator, _: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> { todo!() }
pub fn generate_sphere(_: &mut Evaluator, _: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> { todo!() }
pub fn generate_cylinder(_: &mut Evaluator, _: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> { todo!() }
pub fn generate_polyhedron(_: &mut Evaluator, _: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> { todo!() }
pub fn lookup_radius(_: &mut Evaluator, _: &CallArgs, _: Option<usize>, _: Option<usize>, _: &str, _: &str, _: Option<&Position>) -> Option<f64> { todo!() }
