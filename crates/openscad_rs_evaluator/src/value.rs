//! The OpenSCAD dynamic value and the pure operations on it.

pub use crate::list::{List, ListBuilder};
use crate::eval_error::{EvalError, EvalResult};
use crate::format_closure::format_function_literal;
use crate::scope_trail::TrailView;
use crate::utf8::{utf8_chars, utf8_encode};
use openscad_rs_parser::{FunctionDeclaration, ModuleDeclaration, NodeRef, ScopeId, SharedString};
use std::cell::{Cell, OnceCell};
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

pub type ObjectRef = Rc<ValueObject>;

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Undef,
    /// A type of its own, never taken for a number.
    Bool(bool),
    Num(f64),
    Str(SharedString),
    List(List),
    Range(OscRange),
    Object(ObjectRef),
    Closure(Rc<Closure>),
}

impl Value {
    pub fn list(items: Vec<Value>) -> Value {
        Value::List(List::new(items))
    }
    pub fn nums(items: impl IntoIterator<Item = f64>) -> Value {
        Value::List(items.into_iter().map(Value::Num).collect())
    }
    pub fn object(pairs: Vec<(SharedString, Value)>) -> Value {
        Value::Object(Rc::new(ValueObject::new(pairs)))
    }
    /// `clone`, quicker for a number.
    #[inline(always)]
    pub(crate) fn quick_clone(&self) -> Value {
        if let Value::Num(n) = self { Value::Num(*n) } else { self.clone() }
    }
    pub fn is_undef(&self) -> bool {
        matches!(self, Value::Undef)
    }
    pub fn as_num(&self) -> Option<f64> {
        if let Value::Num(n) = self { Some(*n) } else { None }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self { Some(*b) } else { None }
    }
    pub fn as_str(&self) -> Option<&SharedString> {
        if let Value::Str(s) = self { Some(s) } else { None }
    }
    pub fn as_list(&self) -> Option<&List> {
        if let Value::List(l) = self { Some(l) } else { None }
    }
    pub fn as_object(&self) -> Option<&ObjectRef> {
        if let Value::Object(o) = self { Some(o) } else { None }
    }
    pub fn as_range(&self) -> Option<&OscRange> {
        if let Value::Range(r) = self { Some(r) } else { None }
    }
    pub fn as_closure(&self) -> Option<&Rc<Closure>> {
        if let Value::Closure(c) = self { Some(c) } else { None }
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Num(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.into())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v.into())
    }
}
impl From<Vec<Value>> for Value {
    fn from(v: Vec<Value>) -> Self {
        Value::list(v)
    }
}
impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&fmt_value(self))
    }
}

/// `[start:step:end]`, never expanded until something iterates it.
#[derive(Clone, Copy, Debug)]
pub struct OscRange {
    pub start: f64,
    pub step: f64,
    pub end: f64,
}

impl OscRange {
    /// Has no elements: a direction that disagrees with the bounds, or a NaN. A zero step counts
    /// as ascending, as in OpenSCAD: `[5:0:0]` has none, `[0:0:0]` one and `[0:0:5]` too many,
    /// though a loop over any of them yields nothing.
    pub fn is_empty(&self) -> bool {
        if self.start.is_nan() || self.step.is_nan() || self.end.is_nan() {
            return true;
        }
        if self.step == 0.0 { self.start > self.end } else { (self.end - self.start) / self.step < -1e-10 }
    }
    /// How many steps a range that is not empty takes: without end if a step is 0.
    fn steps(&self) -> f64 {
        let n = ((self.end - self.start) / self.step).abs();
        if n.is_nan() { f64::INFINITY } else { (n + 1e-10).floor() }
    }
}
/// Two empty ranges are equal whatever their bounds, as in OpenSCAD. BOSL2 relies on it: its
/// `is_nan(x)` is `x != x`.
impl PartialEq for OscRange {
    fn eq(&self, o: &Self) -> bool {
        self.partial_cmp(o) == Some(Ordering::Equal)
    }
}
/// An empty range is less than any other. Then the start decides, the step, the number of elements.
impl PartialOrd for OscRange {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        match (self.is_empty(), o.is_empty()) {
            (false, false) => (self.start, self.step, self.steps()).partial_cmp(&(o.start, o.step, o.steps())),
            (a, b) => b.partial_cmp(&a),
        }
    }
}

/// A function or module as a value. Exactly one of `node`, `decl`, `builtin`, `module_decl` and
/// `builtin_module` says what it is.
#[derive(Clone, Default)]
pub struct Closure {
    /// A function literal.
    pub node: Option<NodeRef>,
    /// The `let` trail of the scope the literal was made in. Holding it keeps those bindings
    /// alive after the call that made them has returned, so a closure may outlive its maker.
    pub captured_let: Option<TrailView<Value>>,
    pub scope: Option<ScopeId>,
    /// A declared function: `function NAME`, `function_ref("name")`.
    pub decl: Option<NodeRef>,
    pub builtin: SharedString,
    /// A declared module, or the nameless declaration inside a module literal.
    pub module_decl: Option<NodeRef>,
    /// The module literal itself, for printing.
    pub module_literal: Option<NodeRef>,
    pub builtin_module: SharedString,
    /// The object a method was read from, bound as `self` in `captured_let`.
    pub self_object: Option<ObjectRef>,
}

impl Closure {
    pub fn is_module(&self) -> bool {
        self.module_decl.is_some() || !self.builtin_module.is_empty()
    }
}
/// The same function: what a literal captured does not count, the object it is bound to does.
impl PartialEq for Closure {
    fn eq(&self, o: &Self) -> bool {
        fn same(a: &Option<NodeRef>, b: &Option<NodeRef>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
        }
        same(&self.node, &o.node)
            && same(&self.decl, &o.decl)
            && self.builtin == o.builtin
            && same(&self.module_decl, &o.module_decl)
            && self.builtin_module == o.builtin_module
            && match (&self.self_object, &o.self_object) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}

/// Key/value pairs in the order they were given: a script can see that order, though `==` ignores it.
#[derive(Default)]
pub struct ValueObject {
    items: Vec<(SharedString, Value)>,
    /// Built at the first lookup in an object of `INDEX_MIN` keys or more: open addressing, each
    /// slot a position in `items` plus one, or 0.
    index: OnceCell<Box<[u32]>>,
}

impl ValueObject {
    pub const INDEX_MIN: usize = 8;

    pub fn new(items: Vec<(SharedString, Value)>) -> Self {
        ValueObject { items, index: OnceCell::new() }
    }
    pub fn items(&self) -> &[(SharedString, Value)] {
        &self.items
    }
    fn hash(key: &str) -> usize {
        use std::hash::Hasher;
        let mut h = rustc_hash::FxHasher::default();
        h.write(key.as_bytes());
        h.finish() as usize
    }
    pub fn find(&self, key: &str) -> Option<&Value> {
        if self.items.len() < Self::INDEX_MIN {
            return self.items.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| v);
        }
        let table = self.index.get_or_init(|| {
            let size = (2 * self.items.len()).next_power_of_two();
            let mut table = vec![0u32; size];
            for (i, (k, _)) in self.items.iter().enumerate() {
                let mut h = Self::hash(k) & (size - 1);
                while table[h] != 0 {
                    h = (h + 1) & (size - 1);
                }
                table[h] = i as u32 + 1;
            }
            table.into()
        });
        let mask = table.len() - 1;
        let mut h = Self::hash(key) & mask;
        while table[h] != 0 {
            let (k, v) = &self.items[table[h] as usize - 1];
            if k.as_str() == key {
                return Some(v);
            }
            h = (h + 1) & mask;
        }
        None
    }
}
impl Drop for ValueObject {
    fn drop(&mut self) {
        crate::list::free_nested(self.items.iter_mut().map(|(_, v)| v));
    }
}

/// How deeply nested a value the operations that recurse into one will follow. A script can build
/// one far deeper, so past this they stop with an error rather than overflow the stack. Printing
/// and freeing take any depth.
pub const MAX_VALUE_DEPTH: usize = 1000;

pub fn value_too_deep() -> EvalError {
    EvalError::too_deep(format!("a list or object nested more than {MAX_VALUE_DEPTH} levels deep"))
}
pub fn check_value_depth(depth: usize) -> EvalResult<()> {
    if depth > MAX_VALUE_DEPTH { Err(value_too_deep()) } else { Ok(()) }
}

/// The type's name as OpenSCAD's "undefined operation" warnings spell it.
pub fn osc_type_name(v: &Value) -> &'static str {
    match v {
        Value::Undef => "undefined",
        Value::Bool(_) => "bool",
        Value::Num(_) => "number",
        Value::Str(_) => "string",
        Value::List(_) => "vector",
        Value::Object(_) => "object",
        Value::Range(_) => "range",
        Value::Closure(c) if c.is_module() => "module",
        Value::Closure(_) => "function",
    }
}

fn equal_at(a: &Value, b: &Value, depth: usize) -> EvalResult<bool> {
    Ok(match (a, b) {
        (Value::List(a), Value::List(b)) => {
            if a.len() != b.len() {
                return Ok(false);
            }
            check_value_depth(depth + 1)?;
            for (x, y) in a.iter().zip(b.iter()) {
                if !equal_at(x, y, depth + 1)? {
                    return Ok(false);
                }
            }
            true
        }
        (Value::Object(a), Value::Object(b)) => {
            if a.items.len() != b.items.len() {
                return Ok(false);
            }
            // Key order does not matter (OpenSCAD 2026.11, upstream #7176).
            check_value_depth(depth + 1)?;
            for (key, x) in &a.items {
                match b.find(key) {
                    Some(y) if equal_at(x, y, depth + 1)? => {}
                    _ => return Ok(false),
                }
            }
            true
        }
        (Value::Undef, Value::Undef) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Num(a), Value::Num(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Range(a), Value::Range(b)) => a == b,
        (Value::Closure(a), Value::Closure(b)) => a == b,
        _ => false,
    })
}

/// `==`: `1 == true` is false, lists and objects compare element by element.
pub fn osc_equal(a: &Value, b: &Value) -> EvalResult<bool> {
    equal_at(a, b, 0)
}

/// A number for where OpenSCAD takes anything: true is 1, all else that is no number is 0.
#[inline]
pub fn to_double_lenient(v: &Value) -> f64 {
    match v {
        Value::Num(n) => *n,
        Value::Bool(true) => 1.0,
        _ => 0.0,
    }
}

/// undef, false, 0, "", [] and {} are false; everything else, NaN too, is true.
#[inline]
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Undef => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        Value::Object(o) => !o.items.is_empty(),
        Value::Range(_) | Value::Closure(_) => true,
    }
}

/// Whether `<` and its like mean anything for these two; if not, the caller warns.
pub fn osc_comparable(a: &Value, b: &Value) -> bool {
    matches!(
        (a, b),
        (Value::Bool(_), Value::Bool(_))
            | (Value::Num(_), Value::Num(_))
            | (Value::Str(_), Value::Str(_))
            | (Value::List(_), Value::List(_))
            | (Value::Range(_), Value::Range(_))
    )
}

fn map_nums(v: &Value, depth: usize, f: &impl Fn(f64) -> f64) -> EvalResult<Value> {
    Ok(match v {
        Value::List(l) => {
            check_value_depth(depth + 1)?;
            Value::list(l.iter().map(|x| map_nums(x, depth + 1, f)).collect::<EvalResult<_>>()?)
        }
        Value::Num(n) => Value::Num(f(*n)),
        _ => Value::Undef,
    })
}
/// `0/0` is NaN and any other `x/0` is infinite with x's sign, whatever the sign of the zero.
fn div(a: f64, b: f64) -> f64 {
    if b != 0.0 {
        a / b
    } else if a == 0.0 {
        f64::NAN
    } else {
        f64::INFINITY.copysign(a)
    }
}
/// `number * value`, into nested lists.
pub fn scale(scalar: f64, value: &Value) -> EvalResult<Value> {
    map_nums(value, 0, &|n| scalar * n)
}
/// `value / number`.
pub fn div_scale(value: &Value, divisor: f64) -> EvalResult<Value> {
    map_nums(value, 0, &|n| div(n, divisor))
}
/// `number / value`: the number divided by each element.
pub fn div_into(numerator: f64, value: &Value) -> EvalResult<Value> {
    map_nums(value, 0, &|n| div(numerator, n))
}

fn vec_combine(a: &Value, b: &Value, depth: usize, f: &impl Fn(f64, f64) -> f64) -> EvalResult<Value> {
    Ok(match (a, b) {
        (Value::List(a), Value::List(b)) => {
            check_value_depth(depth + 1)?;
            Value::list(
                a.iter().zip(b.iter()).map(|(x, y)| vec_combine(x, y, depth + 1, f)).collect::<EvalResult<_>>()?,
            )
        }
        (Value::Num(a), Value::Num(b)) => Value::Num(f(*a, *b)),
        _ => Value::Undef,
    })
}
/// `a + b`: element by element for lists, up to the shorter one's length.
pub fn vec_add(a: &Value, b: &Value) -> EvalResult<Value> {
    vec_combine(a, b, 0, &|x, y| x + y)
}
pub fn vec_sub(a: &Value, b: &Value) -> EvalResult<Value> {
    vec_combine(a, b, 0, &|x, y| x - y)
}

/// Vector `v` times matrix `m`, once |v| is known to be m's row count.
fn vector_times_matrix(v: &[Value], m: &[Value]) -> Result<Value, String> {
    let cols = m[0].as_list().map_or(0, |r| r.len());
    let mut out = Vec::with_capacity(cols);
    for i in 0..cols {
        let mut sum = 0.0;
        for (j, row) in m.iter().enumerate() {
            let row = row
                .as_list()
                .filter(|r| r.len() == cols)
                .ok_or_else(|| format!("Matrix must be rectangular. Problem at row {j}"))?;
            let x = v[j]
                .as_num()
                .ok_or_else(|| format!("Vector must contain only numbers. Problem at index {j}"))?;
            let y = row[i]
                .as_num()
                .ok_or_else(|| format!("Matrix must contain only numbers. Problem at row {j}, col {i}"))?;
            sum += x * y;
        }
        out.push(Value::Num(sum));
    }
    Ok(Value::list(out))
}

/// `a * b` for two lists: dot product, matrix*vector, vector*matrix or matrix*matrix, as the first
/// element of each says. The error is OpenSCAD's diagnostic for operands that do not multiply.
pub fn matmul(a: &Value, b: &Value) -> Result<Value, String> {
    let (Value::List(a), Value::List(b)) = (a, b) else { return Err(String::new()) };
    if a.is_empty() || b.is_empty() {
        return Err("Multiplication is undefined on empty vectors".into());
    }
    let same = |x: usize, y: usize, what: &str| {
        if x == y { Ok(()) } else { Err(format!("{what} ({x} != {y})")) }
    };
    match (&a[0], &b[0]) {
        (Value::Num(_), Value::Num(_)) => {
            same(a.len(), b.len(), "vector*vector requires matching lengths")?;
            let mut sum = 0.0;
            for (x, y) in a.iter().zip(b.iter()) {
                let (Value::Num(p), Value::Num(q)) = (x, y) else {
                    return Err(format!("undefined operation ({} * {})", osc_type_name(x), osc_type_name(y)));
                };
                sum += p * q;
            }
            Ok(Value::Num(sum))
        }
        (Value::Num(_), Value::List(_)) => {
            same(a.len(), b.len(), "vector*matrix requires vector length to match matrix row count")?;
            vector_times_matrix(a, b)
        }
        (Value::List(row0), Value::Num(_)) => {
            same(row0.len(), b.len(), "matrix*vector requires matrix column count to match vector length")?;
            let mut out = Vec::with_capacity(a.len());
            for (i, row) in a.iter().enumerate() {
                let row = row
                    .as_list()
                    .filter(|r| r.len() == b.len())
                    .ok_or_else(|| format!("Matrix must be rectangular. Problem at row {i}"))?;
                let mut sum = 0.0;
                for (j, (x, y)) in row.iter().zip(b.iter()).enumerate() {
                    let x = x
                        .as_num()
                        .ok_or_else(|| format!("Matrix must contain only numbers. Problem at row {i}, col {j}"))?;
                    let y = y
                        .as_num()
                        .ok_or_else(|| format!("Vector must contain only numbers. Problem at index {j}"))?;
                    sum += x * y;
                }
                out.push(Value::Num(sum));
            }
            Ok(Value::list(out))
        }
        (Value::List(row0), Value::List(_)) => {
            same(
                row0.len(),
                b.len(),
                "matrix*matrix requires left operand column count to match right operand row count",
            )?;
            let mut out = Vec::with_capacity(a.len());
            for (i, row) in a.iter().enumerate() {
                let row = row.as_list().map_or(&[][..], |r| r.as_slice());
                if row.len() != b.len() {
                    return Err(format!(
                        "matrix*matrix left operand row length does not match right operand row count ({} != {}) at row {i}",
                        row.len(),
                        b.len()
                    ));
                }
                out.push(
                    vector_times_matrix(row, b)
                        .map_err(|e| format!("{e}\n\twhile processing left operand at row {i}"))?,
                );
            }
            Ok(Value::list(out))
        }
        (x, y) => Err(format!(
            "undefined vector*vector multiplication where first elements are types {} and {}",
            osc_type_name(x),
            osc_type_name(y)
        )),
    }
}

/// Resolves the escapes in a string literal's source text; also how many OpenSCAD calls undefined.
///
/// `\n \t \r \\ \"`, `\xNN` (ASCII only), `\uXXXX` and `\UXXXXXX`. A code point that cannot be
/// encoded (zero, a lone surrogate) becomes a space, as there. A line ending contributes nothing,
/// with or without a backslash before it, and a CR counts as one: a string wrapped in a file
/// written on Windows holds no stray CR. Any other escape is the bare character.
pub fn unescape_string_literal(raw: &str) -> (String, usize) {
    let b = raw.as_bytes();
    let Some(first) = b.iter().position(|c| matches!(c, b'\\' | b'\n' | b'\r')) else { return (raw.into(), 0) };
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(&b[..first]);
    let mut undefined = 0;
    let mut i = first;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'\n' || c == b'\r' {
            continue;
        }
        if c != b'\\' || i == b.len() {
            out.push(c); // a trailing lone backslash stands for itself
            continue;
        }
        let next = b[i];
        i += 1;
        let digits = match next {
            b'x' => 2,
            b'u' => 4,
            b'U' => 6,
            _ => 0,
        };
        match next {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'\n' | b'\r' => {}
            b'\\' | b'"' => out.push(next),
            _ => {
                let cp = b
                    .get(i..i + digits)
                    .filter(|h| digits > 0 && h.iter().all(u8::is_ascii_hexdigit))
                    .map(|h| h.iter().fold(0, |n, c| n * 16 + (*c as char).to_digit(16).unwrap()))
                    .filter(|cp| next != b'x' || *cp <= 0x7f);
                if let Some(cp) = cp {
                    let text = if cp == 0 { String::new() } else { utf8_encode(cp) };
                    out.extend_from_slice(if text.is_empty() { b" " } else { text.as_bytes() });
                    i += digits;
                } else {
                    undefined += 1;
                    out.push(next);
                }
            }
        }
    }
    (String::from_utf8(out).expect("only ASCII was taken out"), undefined)
}

/// The first 7 significant digits of |v| and the power of ten of the first one, plus whether the
/// first 6 round up: correctly rounded, an exact tie upwards, as double-conversion's ToPrecision.
///
/// The shortest round-trip rendering decides every case but one: when it is itself the 7-digit
/// tie, the true value may lie just either side of it, and the exact expansion settles that. A
/// subnormal's shortest rendering is too coarse to use at all.
fn seven_digits(av: f64) -> ([u8; 7], i32, bool) {
    let split = |s: String| {
        let (mantissa, exp) = s.split_once('e').unwrap();
        let mut all = [b'0'; 7];
        let mut n = 0;
        for c in mantissa.bytes().filter(|c| *c != b'.') {
            if n < 7 {
                all[n] = c;
            }
            n += 1;
        }
        (all, exp.parse().unwrap(), n)
    };
    if av >= f64::MIN_POSITIVE {
        let (all, exp, n) = split(format!("{av:e}"));
        if !(n == 7 && all[6] == b'5') {
            return (all, exp, all[6] >= b'5');
        }
    }
    let (all, exp, _) = split(format!("{av:.1000e}"));
    (all, exp, all[6] >= b'5')
}

/// How echo() and str() print a number: at most 6 significant digits, an exponent below 1e-5 and
/// from 1e6 up, no trailing zeros.
pub fn format_number(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf" } else { "-inf" }.into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let (mut d, mut e, up) = seven_digits(v.abs());
    if up {
        let mut k = 6;
        while k > 0 && d[k - 1] == b'9' {
            d[k - 1] = b'0';
            k -= 1;
        }
        if k > 0 {
            d[k - 1] += 1;
        } else {
            d[0] = b'1'; // 999999.5 is 1e+6
            e += 1;
        }
    }
    let d = std::str::from_utf8(&d[..6]).unwrap().trim_end_matches('0');
    let point = e + 1; // digits before the decimal point
    let sign = if v < 0.0 { "-" } else { "" };
    if !(-4..=6).contains(&point) {
        let dot = if d.len() > 1 { "." } else { "" };
        format!("{sign}{}{dot}{}e{}{}", &d[..1], &d[1..], if e < 0 { '-' } else { '+' }, e.abs())
    } else if point <= 0 {
        format!("{sign}0.{}{d}", "0".repeat(-point as usize))
    } else {
        let point = point as usize;
        match d.len() {
            n if n <= point => format!("{sign}{d}{}", "0".repeat(point - n)),
            _ => format!("{sign}{}.{}", &d[..point], &d[point..]),
        }
    }
}

/// A value that is no list or object holding elements.
fn fmt_leaf(v: &Value) -> String {
    match v {
        Value::Undef => "undef".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => format_number(*n),
        Value::Str(s) => format!("\"{s}\""),
        Value::Range(r) => {
            format!("[{} : {} : {}]", format_number(r.start), format_number(r.step), format_number(r.end))
        }
        Value::Closure(c) => {
            if let Some(n) = &c.node {
                format_function_literal(n)
            } else if let Some(d) = &c.decl {
                format!("function {}", d.as_::<FunctionDeclaration>().name.name)
            } else if !c.builtin.is_empty() {
                format!("function {}", c.builtin)
            } else if let Some(l) = &c.module_literal {
                l.to_string()
            } else if let Some(d) = &c.module_decl {
                format!("module {}", d.as_::<ModuleDeclaration>().name.name)
            } else if !c.builtin_module.is_empty() {
                format!("module {}", c.builtin_module)
            } else {
                "<function-literal>".into()
            }
        }
        Value::List(_) => "[]".into(),
        Value::Object(_) => "{ }".into(),
    }
}

/// A key printed bare: an ASCII identifier.
fn is_ident_key(k: &str) -> bool {
    k.bytes().enumerate().all(|(i, c)| match i {
        0 => c.is_ascii_alphabetic() || c == b'$' || c == b'_',
        _ => c.is_ascii_alphanumeric() || c == b'_',
    })
}

/// What echo() and str() print. Keeps its own stack: a script can nest a list a million deep.
pub fn fmt_value(v: &Value) -> String {
    enum Level<'a> {
        List(std::slice::Iter<'a, Value>),
        Object(std::slice::Iter<'a, (SharedString, Value)>),
    }
    let mut out = String::new();
    let mut open = Vec::new();
    let mut cur = Some(v);
    let mut first = false; // nothing of the innermost level has been printed yet
    loop {
        if let Some(v) = cur.take() {
            match v {
                Value::List(l) if !l.is_empty() => {
                    out.push('[');
                    open.push(Level::List(l.iter()));
                    first = true;
                }
                Value::Object(o) if !o.items.is_empty() => {
                    out.push('{');
                    open.push(Level::Object(o.items.iter()));
                    first = true;
                }
                _ => {
                    out += &fmt_leaf(v);
                    first = false;
                }
            }
        }
        match open.last_mut() {
            None => return out,
            Some(Level::List(it)) => match it.next() {
                Some(v) => {
                    if !first {
                        out += ", ";
                    }
                    cur = Some(v);
                }
                None => {
                    out.push(']');
                    open.pop();
                }
            },
            Some(Level::Object(it)) => match it.next() {
                Some((key, v)) => {
                    out += if first { " " } else { ", " };
                    if is_ident_key(key) {
                        out += key;
                    } else {
                        out += &format!("\"{key}\"");
                    }
                    out += " : ";
                    cur = Some(v);
                }
                None => {
                    out += " }";
                    open.pop();
                }
            },
        }
    }
}

/// The values a for() loop runs over. A range stays a range, its elements made one after another
/// by repeated addition (`start + i * step` rounds differently).
#[derive(Clone, Default)]
pub struct IterableValues {
    source: IterSource,
    cursor: Cell<(usize, f64)>,
}
#[derive(Clone)]
enum IterSource {
    List(List),
    Range { range: OscRange, max_count: usize },
}
impl Default for IterSource {
    fn default() -> Self {
        IterSource::List(List::default())
    }
}

impl IterableValues {
    fn of(source: IterSource) -> Self {
        let x = if let IterSource::Range { range, .. } = &source { range.start } else { 0.0 };
        IterableValues { source, cursor: Cell::new((0, x)) }
    }
    /// The i-th value, or `None` past the end. Cheap when asked for in order.
    pub fn get(&self, i: usize) -> Option<Value> {
        match &self.source {
            IterSource::List(l) => l.get(i).cloned(),
            IterSource::Range { range: r, max_count } => {
                if i >= *max_count {
                    return None;
                }
                let (mut at, mut x) = self.cursor.get();
                if i < at {
                    (at, x) = (0, r.start);
                }
                while at < i {
                    x += r.step;
                    at += 1;
                }
                self.cursor.set((at, x));
                let inside = if r.step > 0.0 { x <= r.end + 1e-10 } else { r.step < 0.0 && x >= r.end - 1e-10 };
                inside.then_some(Value::Num(x))
            }
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = Value> + '_ {
        (0..).map_while(|i| self.get(i))
    }
    /// For a range this walks all of it.
    pub fn size(&self) -> usize {
        match &self.source {
            IterSource::List(l) => l.len(),
            _ => self.iter().count(),
        }
    }
}

/// How many elements a range has; `None` for one that is naturally empty. A zero step with
/// start < end never arrives and counts as OpenSCAD's ceiling, as does anything past it.
pub fn range_element_count(r: &OscRange) -> Option<usize> {
    const CAP: f64 = u32::MAX as f64;
    if r.step == 0.0 {
        return (r.start < r.end).then_some(CAP as usize);
    }
    if r.is_empty() {
        return None;
    }
    let count = ((r.end - r.start) / r.step + 1e-10).floor() + 1.0;
    Some(if count < CAP { count as usize } else { CAP as usize })
}

/// What a loop over `v` runs through: a list's elements, a range's numbers, a string's characters,
/// an object's keys, nothing for undef, and any other value once. A range of 1,000,000 elements or
/// more is refused, as in OpenSCAD: nothing, and `on_too_many` is told the count.
pub fn expand_iterable(v: &Value, on_too_many: impl FnOnce(usize)) -> IterableValues {
    IterableValues::of(match v {
        Value::Undef => return IterableValues::default(),
        Value::Range(r) => {
            let max_count = range_element_count(r).unwrap_or(0);
            if max_count >= 1_000_000 {
                on_too_many(max_count);
                return IterableValues::default();
            }
            IterSource::Range { range: *r, max_count }
        }
        Value::Object(o) => IterSource::List(o.items.iter().map(|(k, _)| Value::Str(k.clone())).collect()),
        Value::Str(s) => IterSource::List(utf8_chars(s).map(Value::from).collect()),
        Value::List(l) => IterSource::List(l.clone()),
        _ => IterSource::List(List::new(vec![v.clone()])),
    })
}

/// What `each v` adds to a list: a list's, string's or range's elements, nothing for undef, and
/// any other value whole.
pub fn append_each_into(out: &mut Vec<Value>, v: &Value) {
    match v {
        Value::List(l) => out.extend_from_slice(l),
        Value::Str(_) | Value::Range(_) => out.extend(expand_iterable(v, |_| ()).iter()),
        Value::Undef => {}
        _ => out.push(v.clone()),
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    #[test]
    fn BcovValues__ARangeStopsAtItsEndEvenBelowItsMaximumCount() {
        let values = |start, step, end, max_count| {
            let it = IterableValues::of(IterSource::Range { range: OscRange { start, step, end }, max_count });
            (it.size(), it.iter().map(|v| fmt_value(&v) + " ").collect::<String>())
        };
        assert_eq!(values(0.0, 1.0, 2.5, 100), (3, "0 1 2 ".into()));
        assert_eq!(values(1.0, 0.0, 5.0, 3), (0, String::new())); // a zero step reaches nothing
    }
}
