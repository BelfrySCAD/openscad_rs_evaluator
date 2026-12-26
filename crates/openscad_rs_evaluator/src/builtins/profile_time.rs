//! profile_time() as a statement. The times are reported when its geometry is there.

use super::prelude::*;

pub fn resolve_profile_time(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    super::eval_block(ev, call, &inner)?;
    Ok(CsgParams::from([("label", args.get(0, "label"))]))
}
