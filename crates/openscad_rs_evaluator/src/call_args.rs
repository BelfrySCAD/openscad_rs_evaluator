//! The arguments of one call, evaluated.

use crate::csg_node::CsgParams;
use crate::dispatch::builtin_positional_params;
use crate::eval_context::{CtxOverrides, EvalContext};
use crate::eval_error::EvalResult;
use crate::evaluator::Evaluator;
use crate::value::Value;
use openscad_rs_parser::*;

/// A module call statement.
pub type Call = Typed<ModularCall>;
/// (name if it was given one, value), in the order written.
pub type NamedValue = (Option<SharedString>, Value);

/// What each parameter of a user function or module got.
#[derive(Clone, Default)]
pub struct BoundArgs(pub Vec<(SharedString, Value)>);
impl BoundArgs {
    pub fn set(&mut self, name: &SharedString, value: Value) {
        match self.0.iter_mut().find(|(k, _)| k == name) {
            Some((_, v)) => *v = value,
            None => self.0.push((name.clone(), value)),
        }
    }
    pub fn find(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }
}

/// What a builtin got. A positional argument knows its place.
#[derive(Clone, Default, Debug)]
pub struct CallArgs {
    pub positional: Vec<(usize, Value)>,
    pub named: Vec<(SharedString, Value)>,
}
impl CallArgs {
    pub fn clear(&mut self) {
        self.positional.clear();
        self.named.clear();
    }
    /// A second value for one place replaces the first.
    pub fn set_positional(&mut self, pos: usize, v: Value) {
        match self.positional.iter_mut().find(|(k, _)| *k == pos) {
            Some((_, old)) => *old = v,
            None => self.positional.push((pos, v)),
        }
    }
    pub fn set_named(&mut self, name: &SharedString, v: Value) {
        match self.named.iter_mut().find(|(k, _)| k == name) {
            Some((_, old)) => *old = v,
            None => self.named.push((name.clone(), v)),
        }
    }
    pub fn find_positional(&self, pos: usize) -> Option<&Value> {
        self.positional.iter().find(|(k, _)| *k == pos).map(|(_, v)| v)
    }
    /// The last one of that name.
    pub fn find_named(&self, name: &str) -> Option<&Value> {
        self.named.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    /// One past the last place that was given.
    pub fn positional_count(&self) -> usize {
        self.positional.iter().map(|(k, _)| k + 1).max().unwrap_or(0)
    }
    /// undef for a place that was not given.
    pub fn positional_at(&self, pos: usize) -> &Value {
        self.find_positional(pos).unwrap_or(&Value::Undef)
    }
    pub fn all_positional(&self) -> Vec<Value> {
        let mut out = vec![Value::Undef; self.positional_count()];
        for (k, v) in &self.positional {
            out[*k] = v.clone();
        }
        out
    }
    /// The parameter `name`, or the argument in place `pos`; undef counts as not given.
    pub fn get(&self, pos: impl Into<Option<usize>>, name: &str) -> Value {
        self.get_or(pos, name, Value::Undef)
    }
    pub fn get_or(&self, pos: impl Into<Option<usize>>, name: &str, default: impl Into<Value>) -> Value {
        let given = |v: &&Value| !v.is_undef();
        let positional = || self.find_positional(pos.into()?).filter(given);
        self.find_named(name).filter(given).or_else(positional).cloned().unwrap_or_else(|| default.into())
    }
    /// A parameter with two names. The first name wins, with a warning when both are given.
    pub fn get_or_alias(
        &self,
        ev: &mut Evaluator,
        at: Option<&Position>,
        pos: impl Into<Option<usize>>,
        (name, alias): (&str, &str),
        default: impl Into<Value>,
    ) -> Value {
        let (primary, other) = (self.get(pos, name), self.get(None, alias));
        if primary.is_undef() {
            return if other.is_undef() { default.into() } else { other };
        }
        if !other.is_undef() {
            ev.warn(&format!("Specified both \"{name}\" and \"{alias}\""), at);
        }
        primary
    }
    /// As one value, to be kept as a parameter of a tree node: [positional, named].
    pub fn to_value(&self) -> Value {
        Value::list(vec![Value::list(self.all_positional()), Value::object(self.named.clone())])
    }
    pub fn from_value(v: &Value) -> CallArgs {
        let mut args = CallArgs::default();
        let Some(outer) = v.as_list().filter(|l| l.len() == 2) else { return args };
        if let Some(items) = outer[0].as_list() {
            args.positional = items.iter().cloned().enumerate().collect();
        }
        if let Some(o) = outer[1].as_object() {
            args.named = o.items().to_vec();
        }
        args
    }
}

/// The parameter `name` of a tree node, undef when it has none.
pub fn param<'a>(params: &'a CsgParams, name: &str) -> &'a Value {
    params.get(name).unwrap_or(&Value::Undef)
}

pub fn arg_expr(arg: &Node) -> &NodeRef {
    match &arg.data {
        NodeData::NamedArgument(a) => &a.expr,
        NodeData::PositionalArgument(a) => &a.expr,
        _ => unreachable!("not an argument"),
    }
}
pub fn arg_name(arg: &Node) -> Option<&SharedString> {
    arg.cast::<NamedArgument>().map(|a| &a.name.name)
}

pub fn resolve_args(ev: &mut Evaluator, arguments: &[NodeRef], ctx: &EvalContext) -> EvalResult<CallArgs> {
    let mut args = CallArgs::default();
    for a in arguments {
        let v = ev.eval_expr(arg_expr(a), ctx)?;
        match arg_name(a) {
            Some(name) => args.named.push((name.clone(), v)),
            None => args.positional.push((args.positional.len(), v)),
        }
    }
    Ok(args)
}

/// The arguments, and the context the call's children see: the caller's with the $-variables that
/// the call sets.
pub fn resolve_arg_list(
    ev: &mut Evaluator,
    arguments: &[NodeRef],
    ctx: &EvalContext,
) -> EvalResult<(CallArgs, EvalContext)> {
    let args = resolve_args(ev, arguments, ctx)?;
    if !args.named.iter().any(|(k, _)| k.starts_with('$')) {
        return Ok((args, ctx.clone()));
    }
    let inner = ctx.child_ctx(CtxOverrides::default());
    for (k, v) in args.named.iter().filter(|(k, _)| k.starts_with('$')) {
        inner.dyn_.set(k, v.clone());
    }
    Ok((args, inner))
}

/// The same for a builtin module: a positional argument skips a parameter named before it.
pub fn resolve_call_args(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<(CallArgs, EvalContext)> {
    let (mut args, inner) = resolve_arg_list(ev, &call.arguments, ctx)?;
    if args.named.is_empty() || args.positional.is_empty() {
        return Ok((args, inner));
    }
    let Some(order) = builtin_positional_params(&call.name.name) else { return Ok((args, inner)) };
    let mut named: Vec<&str> = vec![];
    let (mut next, mut p) = (0, 0);
    for a in &call.arguments {
        if let Some(name) = arg_name(a) {
            named.push(name);
            continue;
        }
        while next < order.len() && named.contains(&order[next]) {
            next += 1;
        }
        args.positional[p].0 = next;
        next += 1;
        p += 1;
    }
    Ok((args, inner))
}
