use crate::call_args::{CallArgs, NamedValue};
use crate::eval_context::EvalContext;
use crate::eval_error::EvalResult;
use crate::evaluator::Evaluator;
use crate::value::Value;
use openscad_rs_parser::*;
pub type BuiltinFnId = u8;
pub fn is_builtin_function(_: &str) -> bool { todo!() }
pub fn merge_object_args(_: &mut Evaluator, _: &[NamedValue], _: Option<&Position>) -> Value { todo!() }
pub fn builtin_fragments(_: &mut Evaluator, _: &CallArgs, _: &EvalContext, _: &NodeRef) -> Value { todo!() }
pub fn eval_builtin(_: &mut Evaluator, _: &str, _: &CallArgs, _: &NodeRef) -> EvalResult<Value> { todo!() }
pub fn sin_deg(_: f64) -> f64 { todo!() }
pub fn cos_deg(_: f64) -> f64 { todo!() }
