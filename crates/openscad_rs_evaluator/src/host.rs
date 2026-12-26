//! The evaluator as other languages see it: everything goes in and comes out as plain data. The
//! Python and the WebAssembly bindings only turn `Data` into values of their own and back.

use crate::builtins::offset3d::{offset3d, Offset3DMode};
use crate::colored_body::*;
use crate::coverage::{CoverageFileSummary, CoverageResult};
use crate::csg_node::CsgRef;
use crate::debug_hooks::*;
use crate::eval_context::EvalContext;
use crate::eval_error::{CallStackFrame, EvalResult, FrameKind};
use crate::eval_use::resolve_use_scopes;
use crate::evaluator::{EvalOptions, Evaluator};
use crate::export::{export_model, ExportOptions, ExportPovCamera};
use crate::export::{orientation_from_name, paper_from_name, ExportPdfOptions};
use crate::export_csg::trim_csg_tree;
use crate::font_provider::SystemFontProvider;
use crate::geom::Solid;
use crate::manifold_cache::ManifoldCache;
use crate::mesh_check;
use crate::profile::ProfileResult;
use crate::value::{check_value_depth, fmt_value, Value};
use manifold_rust::types::{MeshGL, MeshGL64};
use openscad_rs_parser::*;
use std::borrow::Cow;
use std::cell::Cell;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::ThreadId;

pub type Key = Cow<'static, str>;

pub enum Data {
    Null,
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(SharedString),
    List(Vec<Data>),
    Tuple(Vec<Data>),
    Dict(Vec<(Key, Data)>),
    /// Keyed by mesh id.
    ById(Vec<(u32, Data)>),
    Set(Vec<SharedString>),
    /// A script's object().
    Object(Vec<(Key, Data)>),
    /// A range or a function, as OpenSCAD text.
    Text(String),
    /// A list too long to be of use, by its length.
    Elided(usize),
    Position(Position),
    /// With how many numbers make one row.
    F32(Vec<f32>, usize),
    U32(Vec<u32>, usize),
    F64(Vec<f64>),
}
macro_rules! data_from {
    ($($t:ty: $v:ident => $e:expr),* $(,)?) => { $(impl From<$t> for Data { fn from($v: $t) -> Data { $e } })* };
}
data_from! {
    bool: v => Data::Bool(v), f64: v => Data::Num(v), usize: v => Data::Int(v as i64), u32: v => Data::Int(v.into()),
    i32: v => Data::Int(v.into()), &str: v => Data::Str(v.into()), String: v => Data::Str(v.into()),
    SharedString: v => Data::Str(v), &SharedString: v => Data::Str(v.clone()), Vec<Data>: v => Data::List(v),
}
fn list<T>(items: impl IntoIterator<Item = T>) -> Data
where
    Data: From<T>,
{
    Data::List(items.into_iter().map(Data::from).collect())
}
macro_rules! dict {
    ($($k:ident: $v:expr),* $(,)?) => { Data::Dict(vec![$((Key::Borrowed(stringify!($k)), Data::from($v))),*]) };
}

/// What a call failed with.
#[derive(Debug, Clone)]
pub enum HostError {
    Syntax(String),
    /// An argument that cannot be.
    Invalid(String),
    Other(String),
}
impl HostError {
    pub fn message(&self) -> &str {
        let (HostError::Syntax(m) | HostError::Invalid(m) | HostError::Other(m)) = self;
        m
    }
}
impl From<openscad_rs_parser::Error> for HostError {
    fn from(e: openscad_rs_parser::Error) -> Self {
        match e {
            openscad_rs_parser::Error::Parse(m) => HostError::Syntax(m),
            openscad_rs_parser::Error::Runtime(m) => HostError::Other(m),
        }
    }
}
impl From<crate::eval_error::EvalError> for HostError {
    fn from(e: crate::eval_error::EvalError) -> Self {
        HostError::Other(e.message().into())
    }
}
impl From<String> for HostError {
    fn from(m: String) -> Self {
        HostError::Other(m)
    }
}
type Result<T> = std::result::Result<T, HostError>;

// --- values ---

/// For $-variables and for what a debugger sets.
pub fn to_value(d: &Data) -> Value {
    match d {
        Data::Bool(b) => Value::Bool(*b),
        Data::Int(i) => Value::Num(*i as f64),
        Data::Num(n) => Value::Num(*n),
        Data::Str(s) => Value::Str(s.clone()),
        Data::List(l) | Data::Tuple(l) => Value::list(l.iter().map(to_value).collect()),
        Data::F64(l) => Value::nums(l.iter().copied()),
        _ => Value::Undef,
    }
}
pub fn to_vars(d: &Data) -> Vars {
    match d {
        Data::Dict(items) => items.iter().map(|(k, v)| (SharedString::from(&**k), to_value(v))).collect(),
        _ => Vars::new(),
    }
}
pub fn from_value(v: &Value) -> EvalResult<Data> {
    value_data(v, usize::MAX, 0)
}
fn value_data(v: &Value, longest: usize, depth: usize) -> EvalResult<Data> {
    check_value_depth(depth)?;
    Ok(match v {
        Value::Undef => Data::Null,
        Value::Bool(b) => Data::Bool(*b),
        Value::Num(n) => Data::Num(*n),
        Value::Str(s) => Data::Str(s.clone()),
        Value::List(l) if l.len() > longest => Data::Elided(l.len()),
        Value::List(l) => Data::List(l.iter().map(|v| value_data(v, longest, depth + 1)).collect::<EvalResult<_>>()?),
        Value::Object(o) => {
            let item = |(k, v): &(SharedString, Value)| {
                Ok((k.to_string().into(), value_data(v, usize::MAX, depth + 1)?))
            };
            Data::Object(o.items().iter().map(item).collect::<EvalResult<_>>()?)
        }
        Value::Range(_) | Value::Closure(_) => Data::Text(fmt_value(v)),
    })
}
fn vars_data(vars: impl IntoIterator<Item = (SharedString, Value)>) -> EvalResult<Data> {
    let item = |(k, v): (SharedString, Value)| Ok((k.to_string().into(), from_value(&v)?));
    Ok(Data::Dict(vars.into_iter().map(item).collect::<EvalResult<_>>()?))
}

// --- results ---

fn role_name(r: BodyRole) -> &'static str {
    match r {
        BodyRole::Highlight => "highlight",
        BodyRole::Background => "background",
        BodyRole::ShowOnly => "show_only",
        BodyRole::HighlightGhost => "highlight_ghost",
        BodyRole::Normal => "normal",
    }
}
fn body_data(cb: &ColoredBody) -> Option<Data> {
    let mesh = match (&cb.raw_mesh, &cb.body) {
        (Some(raw), _) if cb.is_display_only() => MeshGL::clone(raw),
        (_, Some(b)) if !b.is_empty() => b.get_mesh_gl(0),
        _ => return None,
    };
    let triangles = mesh.tri_verts.len() / 3;
    // Colours that do not fit the mesh would make a viewer draw nothing at all.
    let tri_colors = cb.tri_colors.as_ref().filter(|c| c.len() == triangles);
    Some(dict! {
        num_prop: mesh.num_prop,
        vert_properties: Data::F32(mesh.vert_properties, mesh.num_prop as usize),
        tri_verts: Data::U32(mesh.tri_verts, 3),
        run_original_id: Data::U32(mesh.run_original_id, 1),
        run_index: Data::U32(mesh.run_index, 1),
        flat_preview: cb.flat_preview,
        role: role_name(cb.role),
        color: cb.color.map_or(Data::Null, |c| Data::Tuple(c.iter().map(|v| Data::Num((*v).into())).collect())),
        tri_colors: tri_colors.map_or(Data::Null, |c| Data::F32(c.concat(), 4)),
    })
}
fn bodies_data(bodies: &[ColoredBody]) -> Data {
    Data::List(bodies.iter().filter_map(body_data).collect())
}

/// Mesh id -> {position, call_sites}: what made the triangles, and the calls that led there, the
/// innermost first.
fn ids_data(ev: &Evaluator) -> Data {
    let entry = |(id, node): (&u32, &NodeRef)| {
        let mut calls = vec![];
        let mut at = ev.id_to_call_chain.get(id).copied().flatten();
        while let Some(e) = at.and_then(|i| ev.call_chains.get(i as usize)) {
            calls.push(Data::Tuple(vec![Data::Position(e.site.position.clone()), e.is_module.into()]));
            at = e.parent;
        }
        (*id, dict! { position: Data::Position(node.position.clone()), call_sites: calls })
    };
    Data::ById(ev.id_to_node.iter().map(entry).collect())
}

/// The nodes in one list, each after its `parent`, which is an index into it: a tree can be too
/// deep to nest. A list of more than `longest` values is only its length.
fn tree_data(tree: &[CsgRef], longest: usize) -> EvalResult<Data> {
    let mut out = vec![];
    let mut stack: Vec<(&CsgRef, Data)> = tree.iter().rev().map(|n| (n, Data::Null)).collect();
    while let Some((n, parent)) = stack.pop() {
        let at = out.len();
        let param = |(k, v): (&&'static str, &Value)| Ok((Key::Borrowed(*k), value_data(v, longest, 0)?));
        let params = Data::Dict(n.params.iter().map(param).collect::<EvalResult<_>>()?);
        out.push(dict! { kind: n.kind, params: params, is_builtin: !n.is_group, parent: parent });
        stack.extend(n.children.iter().rev().map(|c| (c, Data::from(at))));
    }
    Ok(Data::List(out))
}

fn profile_data(p: &ProfileResult) -> Data {
    let site = |s: &crate::profile::CallSiteProfile| {
        dict! {
            kind: &*s.kind, name: &*s.name, caller_name: &*s.caller_name, call_origin: &*s.call_origin,
            call_line: s.call_line, call_column: s.call_column, decl_origin: &*s.decl_origin,
            decl_line: s.decl_line, call_count: s.call_count, self_time: s.self_time,
            cumulative_time: s.cumulative_time,
        }
    };
    let path = |n: &crate::profile::ProfilePathNode| {
        dict! {
            parent: n.parent.map_or(-1, |p| p as i32), children: list(n.children.iter().copied()), kind: &*n.kind,
            name: &*n.name, call_origin: &*n.call_origin, call_line: n.call_line, call_column: n.call_column,
            decl_origin: &*n.decl_origin, decl_line: n.decl_line, call_count: n.call_count,
            self_time: n.self_time, cumulative_time: n.cumulative_time,
        }
    };
    dict! {
        call_sites: list(p.call_sites.iter().map(site)), resolve_time: p.resolve_time,
        generate_time: p.generate_time, total_time: p.total_time, unattributed_time: p.unattributed_time,
        paths: list(p.paths.iter().map(path)),
    }
}

fn coverage_data(c: &CoverageResult) -> Data {
    let summary = |f: &CoverageFileSummary| {
        dict! {
            origin: &f.origin, statements: f.statements, statements_hit: f.statements_hit, branches: f.branches,
            branches_hit: f.branches_hit, bodies: f.bodies, bodies_hit: f.bodies_hit, spans: f.spans,
            spans_hit: f.spans_hit, percent: f.percent(), statement_percent: f.statement_percent(),
            branch_percent: f.branch_percent(), body_percent: f.body_percent(),
        }
    };
    let span = |s: &crate::coverage::CoverageSpan| {
        let p = &s.position;
        dict! {
            origin: &p.origin, line: p.line, column: p.column, start: p.start_offset, end: p.end_offset,
            kind: s.kind.name(), arm: s.arm, hits: s.hits,
        }
    };
    dict! {
        spans: list(c.spans.iter().map(span)), files: list(c.files.iter().map(summary)), total: summary(&c.total),
    }
}

// --- running ---

#[derive(Default)]
pub struct RunOptions {
    pub viewport: Vars,
    pub cache: Option<Arc<ManifoldCache>>,
    pub hooks: DebugHooks,
    pub profile: bool,
    pub resolve_only: bool,
    pub strict_commas: bool,
    pub coverage: bool,
    pub keep_minuend_color: bool,
    /// How thick a flat shape is in `bodies`. An export always gets OpenSCAD's own thickness.
    pub flat_preview_height: Option<f64>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub fast_continue_interrupt: Option<Arc<AtomicBool>>,
    /// Called often; its error ends the run.
    pub checkpoint: Option<std::rc::Rc<dyn Fn() -> EvalResult<()>>>,
    /// In csg_tree, a list of more values than this is only its length.
    pub longest_param: Option<usize>,
}

/// What a run made, kept for export.
pub struct Geometry {
    bodies: Vec<ColoredBody>,
    csg_tree: Vec<CsgRef>,
}
// SAFETY: the bodies are Send. The nodes and values of the tree are held by nothing but the tree:
// `evaluate`, the only maker, drops the evaluator, the contexts and the scopes on the run's own
// thread first, no thread-local keeps a value or a node, and no method hands one out.
unsafe impl Send for Geometry {}

impl Geometry {
    pub fn len(&self) -> usize {
        self.bodies.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
    /// Writes the file; the result is the warnings.
    pub fn export(&self, path: &str, options: &Data) -> Result<Vec<String>> {
        let mut o = export_options(options)?;
        o.csg_tree = Some(&self.csg_tree);
        Ok(export_model(path, &self.bodies, &o)?)
    }
}

/// Runs a script. The result is {bodies, id_to_node, csg_tree, profile_result, coverage_result,
/// dyn, dyn_explicit}.
pub fn evaluate(path: &str, o: RunOptions, echo: EchoFn) -> Result<(Data, Geometry)> {
    let strict = o.strict_commas.then(StrictCommaScope::new);
    let program = get_program_from_file(path, false)?;
    drop(strict);
    let used = resolve_use_scopes(&program.nodes, path, &*echo)?;
    let mut ev = Evaluator::new(EvalOptions {
        echo: Some(echo),
        cache: o.cache,
        hooks: o.hooks,
        profiling: o.profile,
        coverage: o.coverage,
        ..Default::default()
    });
    ev.keep_minuend_color = o.keep_minuend_color;
    ev.set_cancel_flag(o.cancel);
    ev.set_checkpoint_hook(o.checkpoint);
    ev.set_fast_continue_interrupt(o.fast_continue_interrupt);
    ev.set_used_file_globals(used.used_file_globals);
    let ctx = EvalContext::make_root(&used.root_scope);
    let raw = ev.evaluate(&used.processed_nodes, &ctx, &o.viewport, !o.resolve_only)?;
    let shown = to_renderable_bodies(&raw, o.flat_preview_height.unwrap_or(TOP_LEVEL_2D_HEIGHT));
    let mut csg_tree = if o.resolve_only { vec![] } else { std::mem::take(&mut ev.csg_tree) };
    let mut explicit = ctx.dyn_.explicit_names();
    explicit.sort();
    let result = dict! {
        bodies: bodies_data(&shown),
        id_to_node: ids_data(&ev),
        csg_tree: tree_data(&csg_tree, o.longest_param.unwrap_or(usize::MAX))?,
        profile_result: ev.profile_result.as_ref().map_or(Data::Null, profile_data),
        coverage_result: ev.coverage_result.as_ref().map_or(Data::Null, coverage_data),
        dyn: vars_data(ctx.dyn_.items())?,
        dyn_explicit: Data::Set(explicit),
    };
    trim_csg_tree(&mut csg_tree);
    let bodies = if o.flat_preview_height.is_none_or(|h| h == TOP_LEVEL_2D_HEIGHT) {
        shown
    } else {
        to_renderable_bodies(&raw, TOP_LEVEL_2D_HEIGHT)
    };
    drop((ev, ctx, raw)); // before the tree may leave this thread
    Ok((result, Geometry { bodies, csg_tree }))
}

// --- the debugger ---

fn frame_data(f: &DebugFrame) -> EvalResult<Data> {
    Ok(dict! {
        local_scope: vars_data(f.local_scope.clone())?,
        outer_scope: vars_data(f.outer_scope.clone())?,
        dyn_names: Data::Set(f.dyn_names.clone()),
    })
}
/// (kind, name, position of the call, position of the declaration) of each.
fn calls_data(calls: &[CallStackFrame]) -> Data {
    let call = |f: &CallStackFrame| {
        let kind = if f.kind == FrameKind::Module { "module" } else { "function" };
        let at = f.call_position().map_or(Data::Null, |p| Data::Position(p.clone()));
        Data::Tuple(vec![kind.into(), (&f.name).into(), at, Data::Position(f.decl.position.clone())])
    };
    Data::List(calls.iter().map(call).collect())
}

#[derive(Clone, Copy)]
struct Paused {
    frames: &'static dyn Fn() -> Vec<DebugFrame>,
    calls: &'static [CallStackFrame],
    generate_partial: GeneratePartialFn<'static>,
    stop: Option<&'static DebugStop<'static>>,
}
/// A `DebugStop` or `ErrorStop` for a language that has no borrows. It works on the thread of the
/// run and until the hook returns; after that every method is an error.
pub struct StopHandle {
    thread: ThreadId,
    paused: Cell<Option<Paused>>,
}
// SAFETY: `get` lets only the thread that made the handle at `paused`; `closing` runs on it too.
unsafe impl Send for StopHandle {}
unsafe impl Sync for StopHandle {}

impl StopHandle {
    pub fn at_stop<R>(stop: &DebugStop, f: impl FnOnce(&Arc<StopHandle>) -> R) -> R {
        Self::with(stop.frames, stop.call_stack, stop.generate_partial, Some(stop), f)
    }
    pub fn at_error<R>(stop: &ErrorStop, f: impl FnOnce(&Arc<StopHandle>) -> R) -> R {
        Self::with(stop.frames, stop.call_stack, stop.generate_partial, None, f)
    }
    fn with<'a, R>(
        frames: &'a dyn Fn() -> Vec<DebugFrame>,
        calls: &'a [CallStackFrame],
        generate_partial: GeneratePartialFn<'a>,
        stop: Option<&'a DebugStop<'a>>,
        f: impl FnOnce(&Arc<StopHandle>) -> R,
    ) -> R {
        /// Ends the handle's use, also when the hook panics.
        struct Closing(Arc<StopHandle>);
        impl Drop for Closing {
            fn drop(&mut self) {
                self.0.paused.set(None);
            }
        }
        // SAFETY: `Closing` takes the references away before the borrows end, and `get` lends them
        // out only within one call on this thread.
        let paused = unsafe {
            Paused {
                frames: std::mem::transmute::<&'a dyn Fn() -> Vec<DebugFrame>, &'static dyn Fn() -> Vec<DebugFrame>>(
                    frames,
                ),
                calls: std::mem::transmute::<&'a [CallStackFrame], &'static [CallStackFrame]>(calls),
                generate_partial: std::mem::transmute::<GeneratePartialFn<'a>, GeneratePartialFn<'static>>(
                    generate_partial,
                ),
                stop: std::mem::transmute::<Option<&'a DebugStop<'a>>, Option<&'static DebugStop<'static>>>(stop),
            }
        };
        let handle = StopHandle { thread: std::thread::current().id(), paused: Cell::new(Some(paused)) };
        #[allow(clippy::arc_with_non_send_sync)]
        let closing = Closing(Arc::new(handle));
        f(&closing.0)
    }
    fn get(&self) -> Result<Paused> {
        let mine = self.thread == std::thread::current().id();
        let paused = if mine { self.paused.get() } else { None };
        paused.ok_or_else(|| HostError::Other("only the debugger's hook can ask this, while it runs".into()))
    }
    pub fn all_frames(&self) -> Result<Data> {
        let frames = (self.get()?.frames)();
        Ok(Data::List(frames.iter().map(frame_data).collect::<EvalResult<_>>()?))
    }
    pub fn call_stack(&self) -> Result<Data> {
        Ok(calls_data(self.get()?.calls))
    }
    /// ((what the running call can change, every frame), the calls)
    pub fn get_frames(&self) -> Result<Data> {
        let p = self.get()?;
        let frames = (p.frames)();
        let own = frames.first().map_or_else(Vars::new, |f| {
            let own = f.local_scope.iter().filter(|(k, _)| f.dyn_names.contains(k));
            own.map(|(k, v)| (k.clone(), v.clone())).collect()
        });
        let all = Data::List(frames.iter().map(frame_data).collect::<EvalResult<_>>()?);
        Ok(Data::Tuple(vec![Data::Tuple(vec![vars_data(own)?, all]), calls_data(p.calls)]))
    }
    /// The bodies of what the run has built so far.
    pub fn generate_partial(&self) -> Result<Data> {
        Ok(bodies_data(&(self.get()?.generate_partial)()?))
    }
    /// (file, line) of each child a step can go to, or null.
    pub fn children_positions(&self) -> Result<Data> {
        let positions = self.get()?.stop.and_then(|s| s.children_positions);
        let at = |(file, line): &(String, i32)| Data::Tuple(vec![(&**file).into(), (*line).into()]);
        Ok(positions.map_or(Data::Null, |p| Data::List(p.iter().map(at).collect())))
    }
    /// `breakpoints`: null, or lines by file.
    pub fn set_fast_continue(&self, breakpoints: &Data, skippable: bool, step_depth: Option<usize>) -> Result<()> {
        let line = |d: &Data| match d {
            Data::Int(i) => Ok(*i as i32),
            Data::Num(n) => Ok(*n as i32),
            _ => Err(HostError::Other("a breakpoint must be a line number".into())),
        };
        let points = match breakpoints {
            Data::Null => None,
            Data::Dict(files) => {
                let mut points = Breakpoints::new();
                for (file, lines) in files {
                    let lines = match lines {
                        Data::List(l) | Data::Tuple(l) => l.iter().map(line).collect::<Result<_>>()?,
                        _ => return Err(HostError::Other("breakpoints must be lists of lines".into())),
                    };
                    points.insert(file.to_string(), lines);
                }
                Some(points)
            }
            _ => return Err(HostError::Other("breakpoints must be lists of lines by file".into())),
        };
        if let Some(stop) = self.get()?.stop {
            (stop.set_fast_continue)(points, skippable, step_depth);
        }
        Ok(())
    }
}
/// What a hook answered: "stop" or anything else, and the variables to set.
pub fn debug_action(command: &str, set: &Data) -> DebugAction {
    DebugAction { stop: command == "stop", mods: to_vars(set) }
}

// --- export options ---

fn wrong_type(key: &str) -> HostError {
    HostError::Other(format!("option '{key}' has the wrong type"))
}
fn flag(key: &str, d: &Data) -> Result<bool> {
    if let Data::Bool(b) = d { Ok(*b) } else { Err(wrong_type(key)) }
}
fn text(key: &str, d: &Data) -> Result<String> {
    if let Data::Str(s) = d { Ok(s.to_string()) } else { Err(wrong_type(key)) }
}
fn number(key: &str, d: &Data) -> Result<f64> {
    match d {
        Data::Num(n) => Ok(*n),
        Data::Int(i) => Ok(*i as f64),
        _ => Err(wrong_type(key)),
    }
}
fn entries<'a>(key: &str, d: &'a Data) -> Result<&'a [(Key, Data)]> {
    match d {
        Data::Dict(items) => Ok(items),
        Data::Null => Ok(&[]),
        _ => Err(wrong_type(key)),
    }
}

fn export_options(options: &Data) -> Result<ExportOptions<'static>> {
    let mut o = ExportOptions::default();
    for (k, v) in entries("options", options)? {
        let k = &**k;
        match (k, v) {
            (_, Data::Null) => {}
            ("format", _) => o.format = text(k, v)?,
            ("ascii_stl", _) => o.ascii_stl = flag(k, v)?,
            ("strip_slivers", _) => o.strip_slivers = flag(k, v)?,
            ("split_components", _) => o.split_components = flag(k, v)?,
            ("split_colors", _) => o.split_colors = flag(k, v)?,
            ("svg_fill", _) => o.svg.fill = flag(k, v)?,
            ("svg_fill_color", _) => o.svg.fill_color = text(k, v)?,
            ("svg_stroke", _) => o.svg.stroke = flag(k, v)?,
            ("svg_stroke_color", _) => o.svg.stroke_color = text(k, v)?,
            ("svg_stroke_width", _) => o.svg.stroke_width = number(k, v)?,
            ("pdf_options", _) => {
                for (k, v) in entries(k, v)? {
                    set_pdf_option(&mut o.pdf, k, v)?;
                }
            }
            ("pov_camera", _) => {
                let c = match v {
                    Data::List(l) | Data::Tuple(l) => l.iter().map(|v| number(k, v)).collect::<Result<Vec<_>>>()?,
                    Data::F64(l) => l.clone(),
                    _ => return Err(wrong_type(k)),
                };
                let [x, y, z, rx, ry, rz, distance, fov] = c[..] else {
                    let m = "pov_camera takes 8 numbers: $vpt x, y, z, $vpr x, y, z, distance, fov";
                    return Err(HostError::Other(m.into()));
                };
                o.pov_camera = Some(ExportPovCamera { vpt: [x, y, z], vpr: [rx, ry, rz], distance, fov });
            }
            _ => return Err(HostError::Other(format!("unknown export option '{k}'"))),
        }
    }
    Ok(o)
}
/// The keys are those of OpenSCAD's `-O export-pdf/...`. An unknown one is an error: a wrong page
/// size would come out with nothing to explain it.
fn set_pdf_option(pdf: &mut ExportPdfOptions, k: &str, v: &Data) -> Result<()> {
    match k {
        "paper-size" => {
            let name = text(k, v)?;
            pdf.paper = paper_from_name(&name)
                .ok_or_else(|| format!("unknown paper-size '{name}' (a6, a5, a4, a3, letter, legal, tabloid)"))?;
        }
        "orientation" => {
            let name = text(k, v)?;
            pdf.orientation = orientation_from_name(&name)
                .ok_or_else(|| format!("unknown orientation '{name}' (portrait, landscape, auto)"))?;
        }
        "show-scale" => pdf.show_scale = flag(k, v)?,
        "show-scale-message" => pdf.show_scale_msg = flag(k, v)?,
        "show-grid" => pdf.show_grid = flag(k, v)?,
        "grid-size" => pdf.grid_size = number(k, v)?,
        "show-filename" => pdf.show_filename = flag(k, v)?,
        "design-filename" => pdf.design_filename = text(k, v)?,
        "fill" => pdf.fill = flag(k, v)?,
        "fill-color" => pdf.fill_color = text(k, v)?,
        "stroke" => pdf.stroke = flag(k, v)?,
        "stroke-color" => pdf.stroke_color = text(k, v)?,
        "stroke-width" => pdf.stroke_width = number(k, v)?,
        "add-meta-data" => pdf.add_meta_data = flag(k, v)?,
        "title" => pdf.meta_title = text(k, v)?,
        "author" => pdf.meta_author = text(k, v)?,
        "subject" => pdf.meta_subject = text(k, v)?,
        "keywords" => pdf.meta_keywords = text(k, v)?,
        _ => return Err(HostError::Other(format!("unknown pdf option '{k}'"))),
    }
    Ok(())
}

// --- fonts and meshes ---

/// Every font text() can use; `spec` is what to write in `font=`.
pub fn list_fonts() -> Data {
    let font = |f: crate::font_match::FontFace| {
        let plain = f.style.is_empty() || f.style == "Regular";
        let spec = if plain { f.family.clone() } else { format!("{}:style={}", f.family, f.style) };
        dict! { family: f.family, style: f.style, spec: spec, path: f.path.to_string_lossy().into_owned() }
    };
    Data::List(SystemFontProvider::default().list_fonts().into_iter().map(font).collect())
}

/// A mesh from outside may be anything, and what reads it trusts its indices.
fn check_arrays<I: Copy + Into<u64>>(verts: usize, tris: &[I]) -> Result<()> {
    if verts % 3 != 0 || tris.len() % 3 != 0 {
        return Err(HostError::Invalid("verts and tris must each hold triples".into()));
    }
    let n = verts / 3;
    match tris.iter().map(|t| (*t).into()).find(|t| *t >= n as u64) {
        Some(t) => Err(HostError::Invalid(format!("a triangle refers to vertex {t}, but there are only {n}"))),
        None => Ok(()),
    }
}
fn mesh_of(verts: Vec<f32>, tris: Vec<u32>) -> Result<MeshGL> {
    check_arrays(verts.len(), &tris)?;
    Ok(MeshGL { num_prop: 3, vert_properties: verts, tri_verts: tris, ..Default::default() })
}
pub fn check_mesh(verts: Vec<f32>, tris: Vec<u32>) -> Result<Data> {
    let d = mesh_check::check_mesh(&mesh_of(verts, tris)?);
    Ok(dict! {
        boundary_edges: d.boundary_edges, non_manifold_edges: d.non_manifold_edges,
        pinched_vertices: d.pinched_vertices, inconsistent_edges: d.inconsistent_edges,
        degenerate_faces: d.degenerate_faces, duplicate_faces: d.duplicate_faces,
        unwelded_vertices: d.unwelded_vertices, watertight: d.watertight(), manifold: d.manifold(),
        orientable: d.orientable(), ok: d.ok(), summary: d.summary(),
    })
}
/// The new vertices and triangles, and a report.
pub fn strip_slivers(verts: Vec<f32>, tris: Vec<u32>) -> Result<(Vec<f32>, Vec<u32>, Data)> {
    let (m, r) = mesh_check::strip_slivers(&mesh_of(verts, tris)?);
    let report = dict! {
        removed: r.removed, restitched: r.restitched, needles: r.needles, left_behind: r.left_behind,
        passes: r.passes,
    };
    Ok((m.vert_properties, m.tri_verts, report))
}
/// offset() of one closed mesh; `mode` is "r", "delta" or "chamfer".
pub fn offset_mesh(verts: Vec<f64>, tris: Vec<u64>, d: f64, mode: &str, segs: i32) -> Result<(Vec<f64>, Vec<u64>)> {
    check_arrays(verts.len(), &tris)?;
    let m = MeshGL64 { num_prop: 3, vert_properties: verts, tri_verts: tris, ..Default::default() };
    let mode = match mode {
        "r" => Offset3DMode::Round,
        "chamfer" => Offset3DMode::Chamfer,
        _ => Offset3DMode::Delta,
    };
    let out = offset3d(&Solid::from_mesh64(&m), d, mode, segs).get_mesh_gl64(0);
    let points = out.vert_properties.chunks(out.num_prop.max(1) as usize).flat_map(|v| v[..3].to_vec()).collect();
    Ok((points, out.tri_verts))
}

// --- source text ---

/// (namespace, name, start, end, line, column, file) of each declaration at the top level, also of
/// those from `use`.
pub fn parse_decls(path: &str) -> Result<Data> {
    let program = get_program_from_file(path, false)?;
    let used = resolve_use_scopes(&program.nodes, path, &|_| {})?;
    let decl = |n: &NodeRef| {
        let (space, name) = match &n.data {
            NodeData::Assignment(a) => ("variable", &a.name.name),
            NodeData::FunctionDeclaration(f) => ("function", &f.name.name),
            NodeData::ModuleDeclaration(m) => ("module", &m.name.name),
            _ => return None,
        };
        let p = &n.position;
        Some(Data::Tuple(vec![
            space.into(), name.into(), p.start_offset.into(), p.end_offset.into(), p.line.into(), p.column.into(),
            (&p.origin).into(),
        ]))
    };
    Ok(Data::List(used.processed_nodes.iter().filter_map(decl).collect()))
}
pub fn parse_ast_file(path: &str, include_comments: bool) -> Result<Data> {
    Ok(nodes_data(&get_ast_from_file(path, include_comments, true)?))
}
pub fn parse_ast_string(code: &str, include_comments: bool) -> Result<Data> {
    Ok(nodes_data(&get_ast_from_string(code, include_comments, "<string>")?))
}
pub fn format_source(code: &str, indent: usize, include_comments: bool) -> Result<String> {
    Ok(to_openscad(&get_ast_from_string(code, include_comments, "<string>")?, indent))
}

fn nodes_data(nodes: &[NodeRef]) -> Data {
    Data::List(nodes.iter().map(node_data).collect())
}
fn typed_data<T: NodeType>(nodes: &[Typed<T>]) -> Data {
    Data::List(nodes.iter().map(|n| node_data(n.node())).collect())
}
/// {kind, position, and the node's own fields}.
fn node_data(n: &NodeRef) -> Data {
    let p = &n.position;
    let position = dict! {
        origin: &p.origin, line: p.line, column: p.column, start_offset: p.start_offset, end_offset: p.end_offset,
    };
    let mut out = vec![(Key::Borrowed("kind"), n.kind().name().into()), (Key::Borrowed("position"), position)];
    macro_rules! fields {
        ($($k:ident: $v:expr),*) => {{ $(out.push((Key::Borrowed(stringify!($k)), Data::from($v)));)* }};
    }
    use NodeData::*;
    match &n.data {
        // The kinds after BlankLine have no fields here in the original either.
        UndefinedLiteral | BlankLine | Reference(_) | ModuleLiteral(_) | RenderExpression(_) => {}
        CommentLine(x) => fields!(text: &x.text),
        CommentSpan(x) => fields!(text: &x.text),
        CommentedExpr(x) => fields!(
            leading_comments: nodes_data(&x.leading_comments),
            trailing_comments: nodes_data(&x.trailing_comments),
            expr: node_data(&x.expr)
        ),
        Identifier(x) => fields!(name: &x.name),
        StringLiteral(x) => fields!(val: &x.val),
        NumberLiteral(x) => fields!(val: x.val),
        BooleanLiteral(x) => fields!(val: x.val),
        RangeLiteral(x) => fields!(start: node_data(&x.start), end: node_data(&x.end), step: node_data(&x.step)),
        ParameterDeclaration(x) => fields!(
            name: node_data(x.name.node()),
            default_value: x.default_value.as_ref().map_or(Data::Null, node_data),
            leading_comments: typed_data(&x.leading_comments),
            trailing_comments: typed_data(&x.trailing_comments)
        ),
        PositionalArgument(x) => fields!(expr: node_data(&x.expr)),
        NamedArgument(x) => fields!(name: node_data(x.name.node()), expr: node_data(&x.expr)),
        Assignment(x) => fields!(name: node_data(x.name.node()), expr: node_data(&x.expr)),
        LetOp(x) => fields!(assignments: typed_data(&x.assignments), body: node_data(&x.body)),
        ArgsBody(_) if n.kind() == NodeKind::ProfileTimeOp => {}
        ArgsBody(x) => fields!(arguments: nodes_data(&x.arguments), body: node_data(&x.body)),
        FunctionLiteral(x) => fields!(parameters: typed_data(&x.parameters), body: node_data(&x.body)),
        UnaryOp(x) => fields!(expr: node_data(&x.expr)),
        BinaryOp(x) => fields!(left: node_data(&x.left), right: node_data(&x.right)),
        TernaryOp(x) => fields!(
            condition: node_data(&x.condition),
            true_expr: node_data(&x.true_expr),
            false_expr: node_data(&x.false_expr)
        ),
        PrimaryCall(x) => fields!(left: node_data(&x.left), arguments: nodes_data(&x.arguments)),
        PrimaryIndex(x) => fields!(left: node_data(&x.left), index: node_data(&x.index)),
        PrimaryMember(x) => fields!(left: node_data(&x.left), member: node_data(x.member.node())),
        ListCompLet(x) => fields!(assignments: typed_data(&x.assignments), body: node_data(&x.body)),
        ListCompEach(x) => fields!(body: node_data(&x.body)),
        ListCompCFor(x) => fields!(
            inits: typed_data(&x.inits),
            condition: node_data(&x.condition),
            incrs: typed_data(&x.incrs),
            body: node_data(&x.body)
        ),
        ListCompIf(x) => fields!(condition: node_data(&x.condition), true_expr: node_data(&x.true_expr)),
        ListCompIfElse(x) => fields!(
            condition: node_data(&x.condition),
            true_expr: node_data(&x.true_expr),
            false_expr: node_data(&x.false_expr)
        ),
        ListComprehension(x) => fields!(elements: nodes_data(&x.elements)),
        ModularCall(x) => fields!(
            name: node_data(x.name.node()),
            arguments: nodes_data(&x.arguments),
            children: nodes_data(&x.children)
        ),
        ModularFor(x) if n.kind() == NodeKind::ModularLet => {
            fields!(assignments: typed_data(&x.assignments), children: nodes_data(&x.body))
        }
        ModularFor(x) => fields!(assignments: typed_data(&x.assignments), body: nodes_data(&x.body)),
        ModularArgs(x) => fields!(arguments: nodes_data(&x.arguments), children: nodes_data(&x.children)),
        ModularIf(x) => fields!(condition: node_data(&x.condition), true_branch: nodes_data(&x.true_branch)),
        ModularIfElse(x) => fields!(
            condition: node_data(&x.condition),
            true_branch: nodes_data(&x.true_branch),
            false_branch: nodes_data(&x.false_branch)
        ),
        Modifier(x) => fields!(child: node_data(&x.child)),
        ModuleDeclaration(x) => fields!(
            name: node_data(x.name.node()),
            parameters: typed_data(&x.parameters),
            children: nodes_data(&x.children),
            pre_name_comments: typed_data(&x.pre_name_comments),
            post_name_comments: typed_data(&x.post_name_comments),
            post_params_comments: typed_data(&x.post_params_comments)
        ),
        FunctionDeclaration(x) => fields!(
            name: node_data(x.name.node()),
            parameters: typed_data(&x.parameters),
            expr: node_data(&x.expr),
            pre_name_comments: typed_data(&x.pre_name_comments),
            post_name_comments: typed_data(&x.post_name_comments),
            post_params_comments: typed_data(&x.post_params_comments)
        ),
        FileStatement(x) => fields!(filepath: node_data(x.filepath.node())),
    }
    Data::Dict(out)
}
