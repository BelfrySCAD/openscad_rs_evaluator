pub use openscad_rs_evaluator::colored_body::*;
pub use openscad_rs_evaluator::csg_node::*;
pub use openscad_rs_evaluator::eval_context::*;
pub use openscad_rs_evaluator::eval_error::*;
pub use openscad_rs_evaluator::evaluator::*;
pub use openscad_rs_evaluator::geom::*;
pub use openscad_rs_evaluator::manifold_cache::ManifoldCache;
pub use openscad_rs_evaluator::scope_trail::*;
pub use openscad_rs_evaluator::value::{self, *};
pub use openscad_rs_parser::{build_scopes, get_ast_from_string, NodeKind, NodeList, NodeRef, Scope};
pub use std::cell::{Cell, RefCell};
pub use std::rc::Rc;
pub use std::sync::Arc;

/// Equal to within 4 units in the last place, like gtest's EXPECT_DOUBLE_EQ.
pub fn double_eq(a: f64, b: f64) -> bool {
    let key = |x: f64| if x.is_sign_negative() { -((x.to_bits() << 1 >> 1) as i128) } else { x.to_bits() as i128 };
    !a.is_nan() && !b.is_nan() && (key(a) - key(b)).abs() <= 4
}
pub fn float_eq(a: f32, b: f32) -> bool {
    let key = |x: f32| if x.is_sign_negative() { -((x.to_bits() << 1 >> 1) as i64) } else { x.to_bits() as i64 };
    !a.is_nan() && !b.is_nan() && (key(a) - key(b)).abs() <= 4
}
macro_rules! assert_double_eq {
    ($a:expr, $b:expr $(,)?) => {{
        let (a, b) = ($a as f64, $b as f64);
        assert!($crate::common::double_eq(a, b), "{a} is not {b}");
    }};
}
#[allow(unused_macros)]
macro_rules! assert_float_eq {
    ($a:expr, $b:expr $(,)?) => {{
        let (a, b) = ($a as f32, $b as f32);
        assert!($crate::common::float_eq(a, b), "{a} is not {b}");
    }};
}
#[allow(unused_macros)]
macro_rules! assert_near {
    ($a:expr, $b:expr, $tol:expr $(,)?) => {{
        let (a, b, tol) = ($a as f64, $b as f64, $tol as f64);
        assert!((a - b).abs() <= tol, "{a} is not within {tol} of {b}");
    }};
}

pub fn num(x: f64) -> Value {
    Value::Num(x)
}
pub fn range(start: f64, step: f64, end: f64) -> Value {
    Value::Range(OscRange { start, step, end })
}
pub fn parse_src(code: &str) -> NodeList {
    get_ast_from_string(code, false, "<string>").unwrap_or_else(|e| panic!("{e}"))
}

/// The expression `code`.
pub fn expr_src(code: &str) -> NodeRef {
    parse_src(&format!("x = {code};"))[0].as_::<openscad_rs_parser::Assignment>().expr.clone()
}
/// A file name in the temporary directory that no other test uses. With `/`, as generic_string in C++:
/// in a script `\` begins an escape.
pub fn temp_path(name: &str) -> String {
    let test = std::thread::current().name().unwrap_or("").replace("::", ".");
    let file = format!("oscad_rs_eval_test_{}_{test}_{name}", std::process::id());
    std::env::temp_dir().join(file).to_str().unwrap().replace('\\', "/")
}

/// Everything a run said, line by line.
pub type Log = Rc<RefCell<Vec<String>>>;
pub fn new_log() -> (Log, openscad_rs_evaluator::debug_hooks::EchoFn) {
    let log = Log::default();
    let to = log.clone();
    (log, Rc::new(move |line: &str| to.borrow_mut().push(line.into())))
}

/// A script after a run. The messages, those of the parser too, are in `log`.
pub struct Evaluated {
    pub ast: NodeList,
    pub ctx: EvalContext,
    pub ev: Evaluator,
    pub tree: Vec<CsgRef>,
    pub bodies: Vec<ColoredBody>,
    pub log: Log,
}
impl Evaluated {
    pub fn messages(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
    pub fn last_message(&self) -> String {
        self.log.borrow().last().cloned().unwrap_or_default()
    }
    pub fn said(&self, needle: &str) -> bool {
        any_contains(&self.log.borrow(), needle)
    }
}
/// Parsed, not yet run. `options.echo` is replaced.
pub fn prepare(code: &str, options: EvalOptions) -> Evaluated {
    let ast = parse_src(code);
    let (log, echo) = new_log();
    for line in openscad_rs_evaluator::eval_use::parse_time_warnings(&ast, "<string>") {
        echo(&line);
    }
    let scope = build_scopes(&ast);
    let ctx = EvalContext::make_root(&scope);
    let ev = Evaluator::new(EvalOptions { echo: Some(echo), ..options });
    Evaluated { ast, ctx, ev, tree: vec![], bodies: vec![], log }
}
/// The C++ tests' evalSrc: resolves the tree, then generates it.
pub fn try_eval_src(code: &str, options: EvalOptions) -> (Evaluated, EvalResult<()>) {
    let mut e = prepare(code, options);
    let r = e.ev.resolve_tree(&e.ast, &e.ctx).and_then(|tree| {
        e.tree = tree;
        e.bodies = e.ev.generate_tree(&e.tree)?;
        Ok(())
    });
    (e, r)
}
pub fn eval_src(code: &str) -> Evaluated {
    eval_src_with(code, EvalOptions::default())
}
pub fn eval_src_with(code: &str, options: EvalOptions) -> Evaluated {
    let (e, r) = try_eval_src(code, options);
    r.unwrap_or_else(|e| panic!("{e}"));
    e
}
/// The error that ends the run.
pub fn eval_error(code: &str) -> String {
    match try_eval_src(code, EvalOptions::default()).1 {
        Err(e) => e.to_string(),
        Ok(()) => panic!("no error"),
    }
}
/// The C++ tests' evaluateSrc: a whole run, with what `!` leaves out left out.
pub fn evaluate_src(code: &str) -> Evaluated {
    let mut e = prepare(code, EvalOptions::default());
    e.bodies = e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap_or_else(|e| panic!("{e}"));
    e.tree = e.ev.csg_tree.clone();
    e
}
pub fn eval_src_with_cache(code: &str, cache: &Arc<ManifoldCache>) -> Evaluated {
    eval_src_with(code, EvalOptions { cache: Some(cache.clone()), ..Default::default() })
}
/// What the script says.
pub fn echoes(code: &str) -> Vec<String> {
    eval_src(code).messages()
}
pub fn any_contains(messages: &[String], needle: &str) -> bool {
    messages.iter().any(|m| m.contains(needle))
}
/// The ERROR line of an import that must fail without ending the script.
pub fn import_failure(call: &str) -> String {
    let e = eval_src(&format!("{call} echo(\"after\");"));
    let log = e.messages();
    if !e.bodies.is_empty() {
        "<drew something>".into()
    } else if !log.iter().any(|m| m == "ECHO: \"after\"") {
        "<script did not run on>".into()
    } else {
        log.into_iter().rfind(|m| m.starts_with("ERROR: ")).unwrap_or("<no ERROR line>".into())
    }
}

// --- for tests of the language itself ---

/// Everything an evaluator without a script around it says.
pub struct Said(Log);
impl Said {
    pub fn last(&self) -> String {
        self.0.borrow().last().cloned().unwrap_or_default()
    }
    pub fn all(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}
pub fn logged_ev() -> (Said, Evaluator) {
    let (log, echo) = new_log();
    (Said(log), Evaluator::new(EvalOptions { echo: Some(echo), ..Default::default() }))
}
/// The value of the expression `code`.
pub fn try_ev_expr(code: &str, ev: &mut Evaluator) -> EvalResult<Value> {
    let ast = parse_src(&format!("x = {code};"));
    let ctx = EvalContext::make_root(&build_scopes(&ast));
    ev.eval_expr(&ast[0].as_::<openscad_rs_parser::Assignment>().expr, &ctx)
}
pub fn ev_expr(code: &str, ev: &mut Evaluator) -> Value {
    try_ev_expr(code, ev).unwrap_or_else(|e| panic!("{e}"))
}
/// What evaluating `code` says, without the places.
pub fn expr_warnings(code: &str) -> Vec<String> {
    let (log, mut ev) = logged_ev();
    ev_expr(code, &mut ev);
    log.all().iter().map(|m| m.split(" in file ").next().unwrap().into()).collect()
}
pub fn as_num(v: impl std::borrow::Borrow<Value>) -> f64 {
    v.borrow().as_num().unwrap()
}
pub fn as_bool(v: impl std::borrow::Borrow<Value>) -> bool {
    v.borrow().as_bool().unwrap()
}
pub fn as_str(v: impl std::borrow::Borrow<Value>) -> String {
    v.borrow().as_str().unwrap().to_string()
}
pub fn as_list(v: impl std::borrow::Borrow<Value>) -> Vec<Value> {
    v.borrow().as_list().unwrap().to_vec()
}
/// Resolves the tree without generating it.
pub fn try_run_script(code: &str, options: EvalOptions) -> (Evaluated, EvalResult<()>) {
    let mut e = prepare(code, options);
    let r = e.ev.resolve_tree(&e.ast, &e.ctx).map(|tree| e.tree = tree);
    (e, r)
}
pub fn run_script(code: &str) -> Evaluated {
    let (e, r) = try_run_script(code, EvalOptions::default());
    r.unwrap_or_else(|e| panic!("{e}"));
    e
}
pub fn eval_failure(code: &str) -> EvalError {
    try_run_script(code, EvalOptions::default()).1.expect_err("no error")
}
pub fn run_capturing_echo(code: &str) -> String {
    run_script(code).messages().join("\n")
}
pub fn var_value(r: &Evaluated, name: &str) -> Value {
    r.ctx.let_.find(name).unwrap_or_else(|| panic!("{name} is not set"))
}
pub fn is_undef(v: impl std::borrow::Borrow<Value>) -> bool {
    v.borrow().is_undef()
}
pub fn is_nan(x: f64) -> bool {
    x.is_nan()
}
pub fn is_inf(x: f64) -> bool {
    x.is_infinite()
}
/// The node `$x` as a `$k`; it must be one.
#[allow(unused_macros)]
macro_rules! cast {
    ($k:ident, $x:expr) => {
        $x.cast::<openscad_rs_parser::$k>().expect(stringify!($k))
    };
}
/// The warnings of a whole run.
pub fn warnings_for(code: &str) -> Vec<String> {
    let mut all = eval_src(code).messages();
    all.retain(|m| m.starts_with("WARNING: "));
    all
}
/// The solid or the outline that a body must have.
pub trait Parts {
    fn solid(&self) -> &Solid;
    fn flat(&self) -> &Section;
}
impl Parts for ColoredBody {
    fn solid(&self) -> &Solid {
        self.body.as_ref().expect("a solid")
    }
    fn flat(&self) -> &Section {
        self.section.as_ref().expect("an outline")
    }
}
pub fn fails(code: &str) -> bool {
    try_eval_src(code, EvalOptions::default()).1.is_err()
}
/// Every place a debugger may stop at in `code`, by the count of what `pick` takes.
pub fn count_stops(code: &str, pick: fn(&openscad_rs_evaluator::debug_hooks::DebugStop) -> bool) -> i32 {
    let n = Rc::new(Cell::new(0));
    let count = n.clone();
    let mut options = EvalOptions::default();
    options.hooks.debug = Some(Rc::new(move |stop| {
        count.set(count.get() + pick(stop) as i32);
        Default::default()
    }));
    let mut e = prepare(code, options);
    e.ev.evaluate(&e.ast, &e.ctx, &Default::default(), true).unwrap();
    n.get()
}
pub fn new_flag() -> Arc<std::sync::atomic::AtomicBool> {
    Arc::default()
}
