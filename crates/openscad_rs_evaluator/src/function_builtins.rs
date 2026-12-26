//! The builtin functions.

use crate::builtins::{dxf_dim, primitives_3d::lookup_radius, text};
use crate::call_args::{arg_name, CallArgs, NamedValue};
use crate::dispatch::builtin_param_names;
use crate::eval_context::{CtxOverrides, EvalContext};
use crate::eval_error::{is_config_variable, ArgWarningTracker, EvalResult};
use crate::evaluator::Evaluator;
use crate::linear_solve::{linear_solve, numbers};
use crate::list::List;
use crate::rands::rands;
use crate::segments::Discretizer;
pub use crate::trig::*;
use crate::utf8::{utf8_chars, utf8_encode, utf8_length};
use crate::value::*;
use openscad_rs_parser::*;

macro_rules! builtin_functions {
    ($($id:ident $name:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum BuiltinFnId { $($id),* }
        impl BuiltinFnId {
            pub fn from_name(name: &str) -> Option<Self> {
                Some(match name { $($name => BuiltinFnId::$id,)* _ => return None })
            }
        }
    };
}
builtin_functions! {
    Abs "abs", Sign "sign", Ceil "ceil", Floor "floor", Round "round", Sqrt "sqrt", Ln "ln", Log "log", Exp "exp",
    Sin "sin", Cos "cos", Tan "tan", Asin "asin", Acos "acos", Atan "atan", Atan2 "atan2", Max "max", Min "min",
    Pow "pow", Norm "norm", Cross "cross", Rands "rands", Concat "concat", Len "len", Str "str", Chr "chr",
    Ord "ord", IsUndef "is_undef", IsNum "is_num", IsBool "is_bool", IsString "is_string", IsList "is_list",
    IsFunction "is_function", IsObject "is_object", IsModule "is_module", Search "search", Lookup "lookup",
    HasKey "has_key", Version "version", VersionNum "version_num", ParentModule "parent_module",
    TextMetrics "textmetrics", FontMetrics "fontmetrics", DxfDim "dxf_dim", DxfCross "dxf_cross",
    SupportedFeature "supported_feature", LinearSolve "linear_solve",
    // These need the call itself; whoever calls has done them already.
    Object "object", Fragments "fragments", RenderModule "render_module", FunctionRef "function_ref",
    ModuleRef "module_ref",
}

pub fn is_builtin_function(name: &str) -> bool {
    BuiltinFnId::from_name(name).is_some()
}

/// For supported_feature().
fn feature_level(name: &str) -> f64 {
    match name {
        "levelset" => 3.0,
        "render-expr" | "alpha-wrap" | "render-module" => 2.0,
        "linear-solve" | "polyhedron-vnf" | "separate-children" | "minkowski-diff" | "sphere-styles"
        | "export-name" | "simplify-op" | "mesh-repair" | "expr-import" | "object-function" | "roof-op"
        | "svg-class" | "discretization-by-error" | "profile-time" | "export-as" | "offset-3d" | "function-ref"
        | "module-ref" | "import-library" | "self" => 1.0,
        _ => 0.0,
    }
}

// --- checking arguments ---

/// One argument: the word a warning uses, and whether the value will do.
type Want = (&'static str, fn(&Value) -> bool);
struct Check {
    /// Fewest, most, and how a warning says it.
    count: Option<(usize, usize, &'static str)>,
    types: &'static [Want],
}
const NUM: Want = ("number", |v| matches!(v, Value::Num(_)));
const VEC: Want = ("vector", |v| matches!(v, Value::List(_)));
const STR: Want = ("string", |v| matches!(v, Value::Str(_)));
const OBJ: Want = ("object", |v| matches!(v, Value::Object(_)));
const HAS_LENGTH: Want = ("string", |v| matches!(v, Value::Str(_) | Value::List(_) | Value::Object(_)));

fn check_of(id: BuiltinFnId) -> Option<Check> {
    use BuiltinFnId::*;
    let (min, max, text, types): (_, _, _, &'static [Want]) = match id {
        Abs | Sign | Ceil | Floor | Round | Sqrt | Ln | Exp | Sin | Cos | Tan | Asin | Acos | Atan => {
            (1, 1, "1", &[NUM])
        }
        Atan2 | Pow => (2, 2, "2", &[NUM, NUM]),
        Log => (1, 2, "2", &[NUM, NUM]),
        Cross => (2, 2, "2", &[VEC, VEC]),
        Lookup => (2, 2, "2", &[NUM, VEC]),
        Norm => (1, 1, "1", &[VEC]),
        Len => (1, 1, "1", &[HAS_LENGTH]),
        Ord => (1, 1, "1", &[STR]),
        Rands => (3, 4, "3 or 4", &[NUM, NUM, NUM, NUM]),
        Search => (2, 4, "between 2 and 4", &[]),
        ParentModule => (0, 1, "1", &[NUM]),
        HasKey => return Some(Check { count: None, types: &[OBJ, STR] }),
        SupportedFeature => (1, 1, "1", &[]),
        LinearSolve => (1, 2, "1 or 2", &[VEC]),
        IsUndef | IsNum | IsBool | IsString | IsList | IsFunction | IsObject | IsModule => (1, 1, "1", &[]),
        _ => return None,
    };
    Some(Check { count: Some((min, max, text)), types })
}
fn warn_count(ev: &mut Evaluator, name: &str, expected: &str, found: usize, pos: Option<&Position>) {
    ev.warn(&format!("{name}() number of parameters does not match: expected {expected}, found {found}"), pos);
}
fn warn_type(ev: &mut Evaluator, name: &str, place: String, expected: &str, found: &Value, pos: Option<&Position>) {
    let (kind, text) = (osc_type_name(found), fmt_value(found));
    let start = format!("{name}() parameter could not be converted: {place}");
    ev.warn(&format!("{start}: expected {expected}, found {kind} ({text})"), pos);
}
fn check_min_max(ev: &mut Evaluator, name: &str, args: &CallArgs, pos: Option<&Position>) -> bool {
    let given = args.positional_count();
    if given + args.named.len() == 0 {
        warn_count(ev, name, "at least 1", 0, pos);
        return false;
    }
    let (values, what): (Vec<Value>, _) = match args.positional_at(0) {
        Value::List(l) if given == 1 => {
            if l.is_empty() {
                warn_count(ev, name, "at least 1 vector element", 0, pos);
                return false;
            }
            (l.to_vec(), "vector element")
        }
        _ => (args.all_positional(), "argument"),
    };
    let wrong = values.iter().position(|v| v.as_num().is_none());
    if let Some(i) = wrong {
        warn_type(ev, name, format!("{what} {i}"), "number", &values[i], pos);
    }
    wrong.is_none()
}
fn check_args(ev: &mut Evaluator, name: &str, id: BuiltinFnId, args: &CallArgs, pos: Option<&Position>) -> bool {
    if matches!(id, BuiltinFnId::Max | BuiltinFnId::Min) {
        return check_min_max(ev, name, args, pos);
    }
    let Some(check) = check_of(id) else { return true };
    let given = args.positional_count();
    let count = given + args.named.len();
    if let Some((_, _, text)) = check.count.filter(|(min, max, _)| count < *min || count > *max) {
        warn_count(ev, name, text, count, pos);
        return false;
    }
    for (i, (expected, will_do)) in check.types.iter().enumerate().take(given) {
        let v = args.positional_at(i);
        if !will_do(v) {
            warn_type(ev, name, format!("argument {i}"), expected, v, pos);
            return false;
        }
    }
    true
}

// --- calling ---

pub fn eval_builtin(ev: &mut Evaluator, name: &str, args: &CallArgs, node: &NodeRef) -> EvalResult<Value> {
    match BuiltinFnId::from_name(name) {
        Some(id) => eval_builtin_resolved(ev, id, builtin_param_names(name), name, args, node),
        None => Ok(Value::Undef),
    }
}
/// `declared`: the parameters of a function whose arguments may have names.
pub fn eval_builtin_resolved(
    ev: &mut Evaluator,
    id: BuiltinFnId,
    declared: Option<&[&str]>,
    name: &str,
    args: &CallArgs,
    node: &NodeRef,
) -> EvalResult<Value> {
    if let Some(declared) = declared {
        let mut tracker = ArgWarningTracker::default();
        for (arg, _) in &args.named {
            let w = tracker.named(arg, declared.contains(&&**arg));
            ev.warn_named_arg(w, arg, Some(&node.position));
        }
    }
    let by_name = declared.is_some() || matches!(id, BuiltinFnId::DxfDim | BuiltinFnId::DxfCross);
    if by_name || args.named.is_empty() {
        return eval_in_order(ev, id, name, args, node);
    }
    // The others take their arguments in the order written, whatever names they have.
    let mut ordered = CallArgs::default();
    if let Some(call) = node.cast::<PrimaryCall>() {
        let mut next = 0;
        for (i, a) in call.arguments.iter().enumerate() {
            let v = match arg_name(a) {
                Some(n) => args.find_named(n),
                None => {
                    next += 1;
                    args.find_positional(next - 1)
                }
            };
            ordered.set_positional(i, v.cloned().unwrap_or_default());
        }
    }
    eval_in_order(ev, id, name, &ordered, node)
}
fn eval_in_order(
    ev: &mut Evaluator,
    id: BuiltinFnId,
    name: &str,
    args: &CallArgs,
    node: &NodeRef,
) -> EvalResult<Value> {
    use BuiltinFnId::*;
    let pos = Some(&node.position);
    if !check_args(ev, name, id, args, pos) {
        return Ok(Value::Undef);
    }
    let arg = |i: usize| args.find_positional(i).cloned().unwrap_or_default();
    let num = |i: usize| to_double_lenient(&arg(i));
    let x = num(0);
    Ok(match id {
        TextMetrics => text::builtin_textmetrics(ev, args, pos),
        FontMetrics => text::builtin_fontmetrics(ev, args, pos),
        Abs => x.abs().into(),
        Sign => (if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }).into(),
        Ceil => x.ceil().into(),
        Floor => x.floor().into(),
        Round => x.round().into(),
        Sqrt => (if x < 0.0 { f64::NAN } else { x.sqrt() }).into(),
        Ln if x == 0.0 => f64::NEG_INFINITY.into(),
        Ln => (if x < 0.0 { f64::NAN } else { x.ln() }).into(),
        Log if args.positional_count() < 2 => (x.ln() / 10f64.ln()).into(),
        Log => (num(1).ln() / x.ln()).into(),
        Exp => x.exp().into(),
        Sin => sin_deg(x).into(),
        Cos => cos_deg(x).into(),
        Tan => tan_deg(x).into(),
        Asin => (if x.abs() > 1.0 { f64::NAN } else { asin_deg(x) }).into(),
        Acos => (if x.abs() > 1.0 { f64::NAN } else { acos_deg(x) }).into(),
        Atan => atan_deg(x).into(),
        Atan2 => atan2_deg(x, num(1)).into(),
        Max => extreme(args, |a, b| a < b),
        Min => extreme(args, |a, b| b < a),
        Pow => power(x, num(1)).into(),
        Norm => match numbers(&arg(0)) {
            Some(v) => v.iter().fold(0.0, |s, x| s + x * x).sqrt().into(),
            None => {
                ev.warn("Incorrect arguments to norm()", pos);
                Value::Undef
            }
        },
        Cross => cross(ev, &arg(0), &arg(1), pos),
        Rands => {
            ev.rands_calls += 1;
            rands(ev, x, num(1), num(2), &arg(3), pos)
        }
        Concat => concat(args),
        Len => match arg(0) {
            Value::List(l) => (l.len() as f64).into(),
            Value::Str(s) => (utf8_length(&s) as f64).into(),
            Value::Object(o) => (o.items().len() as f64).into(),
            _ => Value::Undef,
        },
        Str => {
            let mut out = String::new();
            for a in args.all_positional() {
                match &a {
                    Value::Str(s) => out += s,
                    a => out += &fmt_value(a),
                }
            }
            out.into()
        }
        Chr => {
            let mut out = String::new();
            for a in args.all_positional() {
                encode_chars(&a, &mut out, 0)?;
            }
            out.into()
        }
        Ord => arg(0).as_str().and_then(|s| s.chars().next()).map_or(Value::Undef, |c| f64::from(c as u32).into()),
        IsUndef => arg(0).is_undef().into(),
        IsNum => arg(0).as_num().is_some_and(|x| !x.is_nan()).into(),
        IsBool => arg(0).as_bool().is_some().into(),
        IsString => arg(0).as_str().is_some().into(),
        IsList => arg(0).as_list().is_some().into(),
        IsFunction => arg(0).as_closure().is_some_and(|c| !c.is_module()).into(),
        IsModule => arg(0).as_closure().is_some_and(|c| c.is_module()).into(),
        IsObject => arg(0).as_object().is_some().into(),
        Search => search(ev, args, pos)?,
        Lookup => lookup(ev, x, &arg(1), pos),
        HasKey => match (args.get(0, "object"), args.get(1, "key")) {
            (Value::Object(o), Value::Str(k)) => o.find(&k).is_some().into(),
            _ => Value::Undef,
        },
        LinearSolve => linear_solve(ev, &arg(0), &arg(1), pos),
        SupportedFeature => arg(0).as_str().map_or(0.0, |s| feature_level(s)).into(),
        Version => Value::nums([2026.0, 1.0, 1.0]),
        VersionNum => match args.find_positional(0) {
            None => 20260101.0.into(),
            Some(v) => match numbers(v).as_deref() {
                Some([y, m]) => (y * 10000.0 + m * 100.0 + 0.0).into(),
                Some([y, m, d]) => (y * 10000.0 + m * 100.0 + d).into(),
                _ => Value::Undef,
            },
        },
        DxfDim => dxf_dim::builtin_dxf_dim(ev, args, node)?,
        DxfCross => dxf_dim::builtin_dxf_cross(ev, args, node)?,
        ParentModule => {
            let index = args.find_positional(0).map_or(1, |v| to_double_lenient(v) as i32);
            if index < 0 {
                ev.warn(&format!("Negative parent module index ({index}) not allowed"), pos);
                return Ok(Value::Undef);
            }
            let found = ev.parent_module_name(index);
            if found.is_undef() {
                let text = format!("Parent module index ({index}) greater than the number of modules on the stack");
                ev.warn(&text, pos);
            }
            found
        }
        Object | Fragments | RenderModule | FunctionRef | ModuleRef => Value::Undef,
    })
}

// --- the longer ones ---

/// The first of the numbers that no other one beats.
fn extreme(args: &CallArgs, beaten_by: fn(f64, f64) -> bool) -> Value {
    let given = args.all_positional();
    let all: Option<Vec<f64>> = match &given[..] {
        [Value::List(l)] => l.iter().map(Value::as_num).collect(),
        given => given.iter().map(Value::as_num).collect(),
    };
    all.and_then(|v| v.into_iter().reduce(|a, b| if beaten_by(a, b) { b } else { a })).map_or(Value::Undef, Value::Num)
}
fn power(a: f64, b: f64) -> f64 {
    if a < 0.0 && b.floor() != b {
        f64::NAN
    } else if a == 0.0 && b < 0.0 {
        f64::INFINITY
    } else {
        a.powf(b)
    }
}
fn cross(ev: &mut Evaluator, a: &Value, b: &Value, pos: Option<&Position>) -> Value {
    let (Value::List(a), Value::List(b)) = (a, b) else { return Value::Undef };
    if a.len() == 2 && b.len() == 2 {
        let n = |v: &Value| v.as_num().unwrap_or(0.0);
        return (n(&a[0]) * n(&b[1]) - n(&a[1]) * n(&b[0])).into();
    }
    if a.len() != 3 || b.len() != 3 {
        ev.warn("Invalid vector size of parameter for cross()", pos);
        return Value::Undef;
    }
    let (mut x, mut y) = ([0.0; 3], [0.0; 3]);
    for i in 0..3 {
        let problem = match (&a[i], &b[i]) {
            (Value::Num(p), Value::Num(q)) if p.is_nan() || q.is_nan() => "Invalid value (NaN)",
            (Value::Num(p), Value::Num(q)) if p.is_infinite() || q.is_infinite() => "Invalid value (INF)",
            (Value::Num(p), Value::Num(q)) => {
                (x[i], y[i]) = (*p, *q);
                continue;
            }
            _ => "Invalid value",
        };
        ev.warn(&format!("{problem} in parameter vector for cross()"), pos);
        return Value::Undef;
    }
    Value::nums([x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]])
}
/// The longer of the first and the last list is not copied but added to, where that is possible.
fn concat(args: &CallArgs) -> Value {
    let all = args.all_positional();
    let first = all.first().and_then(Value::as_list);
    let last = if all.len() > 1 { all.last().and_then(Value::as_list) } else { None };
    let rest = |items: &[Value]| {
        let mut out = vec![];
        for a in items {
            match a {
                Value::List(l) => out.extend_from_slice(l),
                a => out.push(a.clone()),
            }
        }
        out
    };
    Value::List(match (first, last) {
        (first, Some(last)) if first.is_none_or(|f| last.len() > f.len()) => last.prepend(rest(&all[..all.len() - 1])),
        (Some(first), _) => first.append(rest(&all[1..])),
        _ => List::new(rest(&all)),
    })
}
fn encode_chars(v: &Value, out: &mut String, depth: usize) -> EvalResult<()> {
    match v {
        Value::Num(d) if d.is_finite() && *d > 0.0 => *out += &utf8_encode(*d as u32).replace('\0', ""),
        Value::List(l) => {
            check_value_depth(depth + 1)?;
            for item in l.iter() {
                encode_chars(item, out, depth + 1)?;
            }
        }
        Value::Range(_) => {
            for item in expand_iterable(v, |_| ()).iter() {
                encode_chars(&item, out, depth)?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn lookup(ev: &mut Evaluator, key: f64, table: &Value, pos: Option<&Position>) -> Value {
    if !key.is_finite() {
        let key = fmt_value(&Value::Num(key));
        ev.warn(&format!("lookup({key}, ...) first argument is not a number"), pos);
        return Value::Undef;
    }
    let row = |v: &Value| match v.as_list()?.as_slice() {
        [Value::Num(k), Value::Num(x)] => Some((*k, *x)),
        _ => None,
    };
    let Some(table) = table.as_list() else { return Value::Undef };
    let Some(first) = table.first().and_then(row) else { return Value::Undef };
    let (mut low, mut high) = (first, first);
    for r in table.iter().skip(1).filter_map(row) {
        if r.0 <= key && (low.0 > key || r.0 > low.0) {
            low = r;
        }
        if r.0 >= key && (high.0 < key || r.0 < high.0) {
            high = r;
        }
    }
    if key <= low.0 {
        return high.1.into();
    }
    if key >= high.0 {
        return low.1.into();
    }
    let f = (key - low.0) / (high.0 - low.0);
    (high.1 * f + low.1 * (1.0 - f)).into()
}
fn search(ev: &mut Evaluator, args: &CallArgs, pos: Option<&Position>) -> EvalResult<Value> {
    let arg = |i: usize, name: &str| args.find_named(name).or_else(|| args.find_positional(i));
    let whole = |i, name, default| match arg(i, name) {
        None => default,
        Some(v) => v.as_num().map_or(0, |d| if d >= 9e18 { usize::MAX } else { d as usize }),
    };
    let needle = arg(0, "match_value").cloned().unwrap_or_default();
    let haystack = arg(1, "string_or_vector").cloned().unwrap_or_default();
    let wanted = whole(2, "num_returns_per_match", 1); // 0: all there are
    let column = whole(3, "index_col_num", 0);
    let entries = haystack.as_list().cloned().unwrap_or_default();

    let find = |total: usize, matches: &dyn Fn(usize) -> EvalResult<bool>| -> EvalResult<Vec<Value>> {
        let mut found = vec![];
        for i in 0..total {
            if wanted != 0 && found.len() >= wanted {
                break;
            }
            if matches(i)? {
                found.push(Value::Num(i as f64));
            }
        }
        Ok(found)
    };
    let entry_matches = |i: usize, v: &Value| -> EvalResult<bool> {
        let entry = &entries[i];
        if column == 0 && osc_equal(entry, v)? {
            return Ok(true);
        }
        entry.as_list().and_then(|row| row.get(column)).map_or(Ok(false), |cell| osc_equal(cell, v))
    };
    let mut result = vec![];
    let mut collect = |mut found: Vec<Value>, skip_missing: bool| {
        if wanted != 1 {
            result.push(Value::list(found));
        } else if !found.is_empty() {
            result.push(found.swap_remove(0));
        } else if !skip_missing {
            result.push(Value::list(vec![]));
        }
    };
    match &needle {
        Value::Num(_) => return Ok(Value::list(find(entries.len(), &|i| entry_matches(i, &needle))?)),
        Value::Str(text) => {
            if let Value::Str(hay) = &haystack {
                let hay: Vec<&str> = utf8_chars(hay).collect();
                for c in utf8_chars(text) {
                    collect(find(hay.len(), &|i| Ok(hay[i] == c))?, true);
                }
                return Ok(Value::list(result));
            }
            let cell = |i: usize| entries[i].as_list().and_then(|row| row.get(column));
            if let Some(i) = (0..entries.len()).find(|i| !text.is_empty() && cell(*i).is_none()) {
                let (n, entry) = (column + 1, fmt_value(&entries[i]));
                let start = format!("Invalid entry in search vector at index {i}, required number of values");
                ev.warn(&format!("{start} in the entry: {n}. Invalid entry: {entry}"), pos);
                return Ok(Value::list(vec![]));
            }
            for c in utf8_chars(text) {
                let starts = |i| Ok(cell(i).and_then(Value::as_str).is_some_and(|s| s.starts_with(c)));
                collect(find(entries.len(), &starts)?, true);
            }
        }
        Value::List(needles) => {
            for n in needles.iter() {
                collect(find(entries.len(), &|i| entry_matches(i, n))?, false);
            }
        }
        _ => return Ok(Value::Undef),
    }
    Ok(Value::list(result))
}

/// fragments(r, d): how many segments a circle gets.
pub fn builtin_fragments(ev: &mut Evaluator, args: &CallArgs, ctx: &EvalContext, node: &NodeRef) -> Value {
    let pos = Some(&node.position);
    if let Some(call) = node.cast::<PrimaryCall>() {
        ev.warn_unexpected_args(&["r", "d"], &call.arguments, None);
    }
    let r = lookup_radius(ev, args, Some(0), Some(1), "r", "d", pos).unwrap_or(1.0);
    let inner = ctx.child_ctx(CtxOverrides::default());
    for (k, v) in args.named.iter().filter(|(k, _)| is_config_variable(k)) {
        inner.dyn_.set(k, v.clone());
    }
    let discretizer = Discretizer::from_ctx(&inner, |w| ev.warn(w, pos));
    f64::from(discretizer.circular(r, 360.0).unwrap_or(3)).into()
}

/// object(): later keys win, and a list may set or delete keys.
pub fn merge_object_args(ev: &mut Evaluator, args: &[NamedValue], pos: Option<&Position>) -> Value {
    const RULES: &str = " In an unnamed list, entries must be [key,value] to set or [key] to delete. \
                         The key must be <string>.";
    fn set(result: &mut Vec<(SharedString, Value)>, k: &SharedString, v: &Value) {
        match result.iter_mut().find(|(e, _)| e == k) {
            Some((_, e)) => *e = v.clone(),
            None => result.push((k.clone(), v.clone())),
        }
    }
    let mut result = vec![];
    for (i, (name, v)) in args.iter().enumerate() {
        if let Some(name) = name {
            set(&mut result, name, v);
            continue;
        }
        let entries = match v {
            Value::Object(o) => {
                o.items().iter().for_each(|(k, v)| set(&mut result, k, v));
                continue;
            }
            Value::List(l) => l,
            _ => {
                let t = osc_type_name(v);
                let text = format!("object(Argument {i} <{t}>) An unnamed argument must be either <object> or");
                ev.warn(&format!("{text} <list>, it is <{t}>. "), pos);
                return Value::Undef;
            }
        };
        for (j, entry) in entries.iter().enumerate() {
            let problem = match entry.as_list().map(List::as_slice) {
                Some([Value::Str(k), v]) => {
                    set(&mut result, k, v);
                    continue;
                }
                Some([Value::Str(k)]) => {
                    result.retain(|(e, _)| e != k);
                    continue;
                }
                None => {
                    let t = osc_type_name(entry);
                    format!("object( Argument {i} [Element {j} <{t}>] ) Entry type is not a list, it is <{t}>.")
                }
                Some([]) => format!("object(Argument {i} [Element {j} []]) Entry is empty."),
                Some([key, rest @ ..]) if rest.len() < 2 => {
                    let t = osc_type_name(key);
                    let value = if rest.is_empty() { "" } else { ",value" };
                    let start = format!("object(Argument {i} [Element {j} [<{t}>{value}]])");
                    format!("{start} The key of the entry is not <string> but <{t}>.")
                }
                Some(e) => {
                    let start = format!("object(Argument {i} [Element {j} [...]]) Entry length is {}", e.len());
                    format!("{start}, must be 1 [key] or 2 [key,value].")
                }
            };
            ev.warn(&(problem + RULES), pos);
            return Value::Undef;
        }
    }
    Value::object(result)
}
