use super::prelude::*;
pub fn resolve_text(_: &mut Evaluator, _: &Call, _: &EvalContext) -> EvalResult<CsgParams> { todo!() }
pub fn generate_text(_: &mut Evaluator, _: &CsgParams, _: &[CsgRef], _: &NodeRef) -> EvalResult<Vec<ColoredBody>> { todo!() }
pub fn builtin_textmetrics(_: &mut Evaluator, _: &CallArgs, _: Option<&Position>) -> Value { todo!() }
pub fn builtin_fontmetrics(_: &mut Evaluator, _: &CallArgs, _: Option<&Position>) -> Value { todo!() }
