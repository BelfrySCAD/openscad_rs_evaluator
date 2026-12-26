//! The evaluator for JavaScript. wasm/api.js is what users load.
//!
//! JavaScript and Rust pass each other one value at a time, written as bytes (`codec`). JavaScript
//! calls `call` with [function name, arguments...] and gets {value} or {error, kind, echoes}. Rust
//! calls `host_call` with [callback, arguments...] and gets the answer, or nothing when the
//! callback threw; JavaScript then keeps what was thrown, and throws it again after the run.
//!
//! There is one thread. A signal's request() works only from within a callback; a host stops a
//! render from outside by ending the Worker it runs in.

mod codec;

use codec::{decode, encode};
use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugHooks, EchoFn};
use openscad_rs_evaluator::eval_error::{EvalError, EvalResult};
use openscad_rs_evaluator::host::{self, Data, Geometry, HostError, RunOptions, StopHandle};
use openscad_rs_evaluator::manifold_cache::ManifoldCache;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type Result<T> = std::result::Result<T, HostError>;

// --- memory ---

/// `len` bytes for JavaScript to fill and give to `call` or return from `host_call`.
#[no_mangle]
extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}
/// Frees what `call` returned.
///
/// # Safety
/// `at` and `len` must be those of a message that `call` returned, or of an `alloc`.
#[no_mangle]
unsafe extern "C" fn release(at: *mut u8, len: usize) {
    drop(take(at, len));
}
unsafe fn take(at: *mut u8, len: usize) -> Box<[u8]> {
    Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len))
}
/// An address and a length in one number.
fn hand_over(bytes: Vec<u8>) -> u64 {
    let len = bytes.len() as u64;
    let at = Box::into_raw(bytes.into_boxed_slice()).cast::<u8>() as usize as u64;
    at << 32 | len
}

#[link(wasm_import_module = "host")]
extern "C" {
    fn host_call(at: *const u8, len: usize) -> u64;
}
/// None: the callback threw.
fn call_host(message: Vec<Data>) -> Option<Data> {
    let bytes = encode(&Data::List(message));
    // SAFETY: JavaScript answers 0, or an `alloc` of its own that it leaves to us.
    let answer = unsafe {
        let r = host_call(bytes.as_ptr(), bytes.len());
        (r != 0).then(|| take((r >> 32) as usize as *mut u8, r as u32 as usize))
    }?;
    Some(decode(&answer))
}

// --- handles ---

enum Handle {
    Cache(Arc<ManifoldCache>),
    Signal(Arc<AtomicBool>),
    Geometry(Rc<Geometry>),
    Stop(Arc<StopHandle>),
}
thread_local! {
    static HANDLES: RefCell<HashMap<u32, Handle>> = RefCell::default();
    static NEXT: Cell<u32> = const { Cell::new(1) };
}
fn keep(h: Handle) -> u32 {
    let id = NEXT.replace(NEXT.get() + 1);
    HANDLES.with_borrow_mut(|all| all.insert(id, h));
    id
}
macro_rules! getter {
    ($name:ident, $kind:ident, $t:ty) => {
        fn $name(args: &Data, key: &str) -> Result<Option<$t>> {
            let Some(id) = number(args, key) else { return Ok(None) };
            HANDLES.with_borrow(|all| match all.get(&(id as u32)) {
                Some(Handle::$kind(h)) => Ok(Some(h.clone())),
                _ => Err(HostError::Other(format!("{key} is not usable: it was deleted or is something else"))),
            })
        }
    };
}
getter!(cache, Cache, Arc<ManifoldCache>);
getter!(signal, Signal, Arc<AtomicBool>);
getter!(geometry, Geometry, Rc<Geometry>);
getter!(stop, Stop, Arc<StopHandle>);

// --- arguments ---

fn get<'a>(args: &'a Data, key: &str) -> &'a Data {
    match args {
        Data::Dict(items) => items.iter().find(|(k, _)| k == key).map_or(&Data::Null, |(_, v)| v),
        _ => &Data::Null,
    }
}
fn number(args: &Data, key: &str) -> Option<f64> {
    if let Data::Num(n) = get(args, key) { Some(*n) } else { None }
}
fn flag(args: &Data, key: &str) -> bool {
    matches!(get(args, key), Data::Bool(true))
}
fn text(args: &Data, key: &str) -> Result<String> {
    match get(args, key) {
        Data::Str(s) => Ok(s.to_string()),
        _ => Err(HostError::Other(format!("{key} must be a string"))),
    }
}
fn numbers(args: &Data, key: &str) -> Vec<f64> {
    match get(args, key) {
        Data::F64(v) => v.clone(),
        Data::List(l) => l.iter().map(|v| if let Data::Num(n) = v { *n } else { f64::NAN }).collect(),
        _ => vec![],
    }
}
fn mesh(args: &Data) -> (Vec<f32>, Vec<u32>) {
    let verts = numbers(args, "verts").into_iter().map(|v| v as f32).collect();
    (verts, numbers(args, "tris").into_iter().map(|v| v as u32).collect())
}
fn dict<const N: usize>(items: [(&'static str, Data); N]) -> Data {
    Data::Dict(items.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

// --- running ---

/// The callbacks of one run. Once one has thrown, the run ends and no other is called.
#[derive(Default)]
struct Callbacks {
    threw: Cell<bool>,
}
impl Callbacks {
    fn call(&self, message: Vec<Data>) -> Option<Data> {
        if self.threw.get() {
            return None;
        }
        let answer = call_host(message);
        self.threw.set(answer.is_none());
        answer
    }
    fn checkpoint(&self) -> EvalResult<()> {
        if self.threw.get() { Err(EvalError::new("a callback threw")) } else { Ok(()) }
    }
    /// Calls a hook with a handle to where the run is paused.
    fn paused(&self, handle: &Arc<StopHandle>, message: impl FnOnce(Data) -> Vec<Data>) -> Option<Data> {
        let id = keep(Handle::Stop(handle.clone()));
        let answer = self.call(message(id.into()));
        HANDLES.with_borrow_mut(|all| all.remove(&id));
        answer
    }
}

/// `args`: path, viewport_params, the options, and which callbacks there are.
fn evaluate(args: &Data) -> Result<Data> {
    let calls = Rc::new(Callbacks::default());
    let said = Rc::new(RefCell::new(vec![]));
    let echo: EchoFn = if flag(args, "echo_fn") {
        let to = calls.clone();
        Rc::new(move |line| drop(to.call(vec!["echo".into(), line.into()])))
    } else {
        let to = said.clone();
        Rc::new(move |line| to.borrow_mut().push(Data::from(line)))
    };
    let mut hooks = DebugHooks::default();
    if flag(args, "debug_hook") {
        let to = calls.clone();
        hooks.debug = Some(Rc::new(move |s| {
            let answer = StopHandle::at_stop(s, |handle| {
                to.paused(handle, |id| {
                    let (line, depth) = (s.line.into(), s.depth.into());
                    vec!["debug".into(), id, line, depth, s.forced.into(), s.expr_level.into(), s.origin.into()]
                })
            });
            match answer {
                Some(a @ Data::Dict(_)) => {
                    host::debug_action(&text(&a, "command").unwrap_or_default(), get(&a, "set"))
                }
                _ => DebugAction { stop: true, ..Default::default() },
            }
        }));
    }
    if flag(args, "error_break") {
        let to = calls.clone();
        hooks.error_break = Some(Rc::new(move |s| {
            StopHandle::at_error(s, |handle| {
                to.paused(handle, |id| vec!["error".into(), id, s.line.into(), s.header.into(), s.origin.into()])
            });
        }));
    }
    if flag(args, "return_hook") {
        let to = calls.clone();
        hooks.on_return = Some(Rc::new(move |name, value, depth| {
            let value = host::from_value(value).unwrap_or(Data::Null);
            to.call(vec!["return".into(), name.into(), value, depth.into()]);
        }));
    }
    let checked = calls.clone();
    let options = RunOptions {
        viewport: host::to_vars(get(args, "viewport_params")),
        cache: cache(args, "manifold_cache")?,
        hooks,
        profile: flag(args, "profile"),
        resolve_only: flag(args, "resolve_only"),
        strict_commas: flag(args, "strict_commas"),
        coverage: flag(args, "coverage"),
        keep_minuend_color: flag(args, "keep_minuend_color"),
        flat_preview_height: number(args, "flat_preview_height"),
        cancel: signal(args, "cancel_signal")?,
        fast_continue_interrupt: signal(args, "fast_continue_signal")?,
        checkpoint: Some(Rc::new(move || checked.checkpoint())),
        longest_param: None,
    };
    let result = host::evaluate(&text(args, "path")?, options, echo);
    if calls.threw.get() {
        return Ok(dict([("threw", true.into())]));
    }
    let echoes = ("echoes", Data::List(said.take()));
    Ok(match result {
        Ok((data, geometry)) => {
            dict([("result", data), ("geometry", keep(Handle::Geometry(Rc::new(geometry))).into()), echoes])
        }
        Err(e) => dict([("error", e.message().into()), echoes]),
    })
}

fn dispatch(name: &str, a: &Data) -> Result<Data> {
    let deleted = || HostError::Other("this object was deleted".into());
    let this_stop = || stop(a, "id")?.ok_or_else(deleted);
    Ok(match name {
        "evaluate" => evaluate(a)?,
        "new_cache" => keep(Handle::Cache(Arc::new(ManifoldCache::new(number(a, "keep").unwrap_or(0.0) as u32)))).into(),
        "cache_clear" => {
            cache(a, "id")?.ok_or_else(deleted)?.clear();
            Data::Null
        }
        "cache_size" => cache(a, "id")?.ok_or_else(deleted)?.size().into(),
        "new_signal" => keep(Handle::Signal(Default::default())).into(),
        "signal_request" => {
            signal(a, "id")?.ok_or_else(deleted)?.store(true, Ordering::Release);
            Data::Null
        }
        "geometry_size" => geometry(a, "id")?.ok_or_else(deleted)?.len().into(),
        "delete" => {
            let gone = number(a, "id").and_then(|id| HANDLES.with_borrow_mut(|all| all.remove(&(id as u32))));
            gone.is_some().into()
        }
        "stop_frames" => this_stop()?.get_frames()?,
        "stop_all_frames" => this_stop()?.all_frames()?,
        "stop_call_stack" => this_stop()?.call_stack()?,
        "stop_generate_partial" => this_stop()?.generate_partial()?,
        "stop_children_positions" => this_stop()?.children_positions()?,
        "stop_set_fast_continue" => {
            let depth = number(a, "step_depth").map(|d| d.max(0.0) as usize);
            this_stop()?.set_fast_continue(get(a, "breakpoints"), flag(a, "hook_skippable"), depth)?;
            Data::Null
        }
        "export_model" => {
            let warnings = geometry(a, "geometry")?.ok_or_else(deleted)?.export(&text(a, "path")?, get(a, "options"))?;
            Data::List(warnings.into_iter().map(Data::from).collect())
        }
        "export_extensions" => {
            Data::List(openscad_rs_evaluator::export::EXPORT_EXTENSIONS.into_iter().map(Data::from).collect())
        }
        "list_fonts" => host::list_fonts(),
        "check_mesh" => {
            let (verts, tris) = mesh(a);
            host::check_mesh(verts, tris)?
        }
        "strip_slivers" => {
            let (verts, tris) = mesh(a);
            let (verts, tris, report) = host::strip_slivers(verts, tris)?;
            Data::List(vec![Data::F32(verts, 3), Data::U32(tris, 3), report])
        }
        "offset3d" => {
            let tris = numbers(a, "tris").into_iter().map(|t| t as u64).collect();
            let (d, segs) = (number(a, "d").unwrap_or(0.0), number(a, "segs").unwrap_or(24.0) as i32);
            let (verts, tris) = host::offset_mesh(numbers(a, "verts"), tris, d, &text(a, "mode")?, segs)?;
            Data::List(vec![Data::F64(verts), Data::F64(tris.into_iter().map(|t| t as f64).collect())])
        }
        "parse_decls" => host::parse_decls(&text(a, "path")?)?,
        "parse_ast" => host::parse_ast_file(&text(a, "path")?, flag(a, "comments"))?,
        "parse_ast_string" => host::parse_ast_string(&text(a, "code")?, flag(a, "comments"))?,
        "format_source" => {
            let indent = number(a, "indent").unwrap_or(4.0) as usize;
            host::format_source(&text(a, "code")?, indent, flag(a, "comments"))?.into()
        }
        _ => return Err(HostError::Other(format!("no function '{name}'"))),
    })
}

/// # Safety
/// `at` and `len` must be those of an `alloc`, which this frees. It holds [name, {arguments}].
#[no_mangle]
unsafe extern "C" fn call(at: *mut u8, len: usize) -> u64 {
    let message = decode(&take(at, len));
    let answer = match &message {
        Data::List(m) => match &m[..] {
            [Data::Str(name), args] => dispatch(name, args),
            _ => Err(HostError::Other("a bad call".into())),
        },
        _ => Err(HostError::Other("a bad call".into())),
    };
    hand_over(encode(&match answer {
        Ok(v) => dict([("value", v)]),
        Err(e) => {
            dict([("error", e.message().into()), ("syntax", matches!(e, HostError::Syntax(_)).into())])
        }
    }))
}
