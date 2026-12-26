//! `#`, `%` and `!`.

use super::prelude::*;

fn with_role(children: &[CsgRef], role: BodyRole) -> Vec<ColoredBody> {
    let mut bodies = flatten_bodies(children);
    bodies.iter_mut().for_each(|b| b.role = role);
    bodies
}
pub fn generate_highlight(_: &mut Evaluator, _: &CsgParams, c: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> {
    Ok(with_role(c, BodyRole::Highlight))
}
pub fn generate_background(_: &mut Evaluator, _: &CsgParams, c: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> {
    Ok(with_role(c, BodyRole::Background))
}
pub fn generate_show_only(_: &mut Evaluator, _: &CsgParams, c: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> {
    let mut bodies = flatten_bodies(c);
    for b in bodies.iter_mut().filter(|b| b.role == BodyRole::Normal) {
        b.role = BodyRole::ShowOnly;
    }
    Ok(bodies)
}
