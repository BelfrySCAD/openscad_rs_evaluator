//! The Python extension module. It only turns plain data (`openscad_rs_evaluator::host`) into
//! Python values and back; python/openscad_rs_evaluator/__init__.py is what users import.
//!
//! The GIL is released while a script runs. Every callback takes it back for as long as it runs.

use openscad_rs_evaluator::debug_hooks::{DebugAction, DebugHooks, EchoFn};
use openscad_rs_evaluator::eval_error::{EvalError, EvalResult};
use openscad_rs_evaluator::host::{self, Data, HostError, RunOptions, StopHandle};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// --- values ---

/// The package around this module, for its classes.
fn package(py: Python<'_>) -> PyResult<&Bound<'_, PyModule>> {
    static PACKAGE: PyOnceLock<Py<PyModule>> = PyOnceLock::new();
    Ok(PACKAGE.get_or_try_init(py, || py.import("openscad_rs_evaluator").map(Bound::unbind))?.bind(py))
}
/// A NumPy array of its own memory.
fn array<'py, const N: usize, T: Copy>(
    py: Python<'py>,
    values: &[T],
    bytes: impl Fn(T) -> [u8; N],
    dtype: &str,
    width: usize,
) -> PyResult<Bound<'py, PyAny>> {
    let raw: Vec<u8> = values.iter().flat_map(|v| bytes(*v)).collect();
    // A bytearray, not bytes, which would make the array read-only.
    let flat = py.import("numpy")?.call_method1("frombuffer", (PyByteArray::new(py, &raw), dtype))?;
    if width > 1 { flat.call_method1("reshape", (-1, width)) } else { Ok(flat) }
}
fn to_py<'py>(py: Python<'py>, d: Data) -> PyResult<Bound<'py, PyAny>> {
    let dict = |items: Vec<(host::Key, Data)>| {
        let out = PyDict::new(py);
        for (k, v) in items {
            out.set_item(&*k, to_py(py, v)?)?;
        }
        Ok::<_, PyErr>(out)
    };
    let all = |items: Vec<Data>| items.into_iter().map(|v| to_py(py, v)).collect::<PyResult<Vec<_>>>();
    Ok(match d {
        Data::Null => py.None().into_bound(py),
        Data::Bool(b) => PyBool::new(py, b).to_owned().into_any(),
        Data::Int(i) => i.into_pyobject(py)?.into_any(),
        Data::Num(n) => PyFloat::new(py, n).into_any(),
        Data::Str(s) => PyString::new(py, &s).into_any(),
        Data::List(items) => PyList::new(py, all(items)?)?.into_any(),
        Data::Tuple(items) => PyTuple::new(py, all(items)?)?.into_any(),
        Data::Dict(items) => dict(items)?.into_any(),
        Data::ById(items) => {
            let out = PyDict::new(py);
            for (k, v) in items {
                out.set_item(k, to_py(py, v)?)?;
            }
            out.into_any()
        }
        Data::Set(names) => PySet::new(py, names.iter().map(|n| &**n))?.into_any(),
        Data::Object(items) => package(py)?.getattr("OscObject")?.call1((dict(items)?,))?,
        Data::Text(s) => package(py)?.getattr("_ScadValue")?.call1((s,))?,
        Data::Elided(n) => package(py)?.getattr("_ElidedList")?.call1((n,))?,
        Data::Position(p) => {
            let args = (p.line, p.column, &*p.origin, p.start_offset, p.end_offset);
            package(py)?.getattr("_Position")?.call1(args)?
        }
        Data::F32(v, width) => array(py, &v, f32::to_ne_bytes, "f4", width)?,
        Data::U32(v, width) => array(py, &v, u32::to_ne_bytes, "u4", width)?,
        Data::F64(v) => array(py, &v, f64::to_ne_bytes, "f8", 1)?,
    })
}
/// What is none of the known types becomes undef.
fn from_py(v: &Bound<PyAny>) -> PyResult<Data> {
    // A bool is an int too.
    if let Ok(b) = v.cast::<PyBool>() {
        return Ok(Data::Bool(b.is_true()));
    }
    if v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>() {
        return Ok(Data::Num(v.extract()?));
    }
    if v.is_instance_of::<PyString>() {
        return Ok(Data::Str(v.extract::<String>()?.into()));
    }
    if v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>() {
        return Ok(Data::List(v.try_iter()?.map(|v| from_py(&v?)).collect::<PyResult<_>>()?));
    }
    if let Ok(d) = v.cast::<PyDict>() {
        let item = |(k, v): (Bound<PyAny>, Bound<PyAny>)| Ok((k.extract::<String>()?.into(), from_py(&v)?));
        return Ok(Data::Dict(d.iter().map(item).collect::<PyResult<_>>()?));
    }
    Ok(Data::Null)
}
fn to_error(e: HostError) -> PyErr {
    match e {
        HostError::Invalid(m) => PyValueError::new_err(m),
        e => PyRuntimeError::new_err(e.message().to_string()),
    }
}

// --- handles ---

/// Geometry shared by renders.
#[pyclass(frozen)]
struct ManifoldCache(Arc<openscad_rs_evaluator::manifold_cache::ManifoldCache>);
#[pymethods]
impl ManifoldCache {
    #[new]
    #[pyo3(signature = (keep_renders = 0))]
    fn new(keep_renders: u32) -> Self {
        ManifoldCache(Arc::new(openscad_rs_evaluator::manifold_cache::ManifoldCache::new(keep_renders)))
    }
    fn clear(&self) {
        self.0.clear()
    }
    fn size(&self) -> usize {
        self.0.size()
    }
}

/// request(), from any thread, stops the evaluate() this was passed to.
#[pyclass(frozen)]
#[derive(Default)]
struct CancelSignal(Arc<AtomicBool>);
#[pymethods]
impl CancelSignal {
    #[new]
    fn new() -> Self {
        Self::default()
    }
    fn request(&self) {
        self.0.store(true, Ordering::Relaxed)
    }
}

/// request(), from any thread, makes a run that skips the debug hook call it at its next stop.
#[pyclass(frozen)]
#[derive(Default)]
struct FastContinueSignal(Arc<AtomicBool>);
#[pymethods]
impl FastContinueSignal {
    #[new]
    fn new() -> Self {
        Self::default()
    }
    fn request(&self) {
        self.0.store(true, Ordering::Release)
    }
}

/// The evaluated bodies, for export_model().
#[pyclass(frozen)]
struct Geometry(Mutex<host::Geometry>);
impl Geometry {
    fn get(&self) -> std::sync::MutexGuard<'_, host::Geometry> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[pymethods]
impl Geometry {
    fn __len__(&self, py: Python) -> usize {
        py.detach(|| self.get().len())
    }
    fn is_empty(&self, py: Python) -> bool {
        py.detach(|| self.get().is_empty())
    }
}

/// What a debug hook can ask while it runs.
#[pyclass(frozen)]
struct Stop(Arc<StopHandle>);
#[pymethods]
impl Stop {
    fn get_frames<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, self.0.get_frames().map_err(to_error)?)
    }
    fn generate_partial<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, self.0.generate_partial().map_err(to_error)?)
    }
    fn get_children_positions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, self.0.children_positions().map_err(to_error)?)
    }
    /// breakpoints: None, or a dict of file -> lines.
    #[pyo3(signature = (breakpoints, hook_skippable = false, step_depth = None))]
    fn set_fast_continue(
        &self,
        breakpoints: Option<Bound<PyDict>>,
        hook_skippable: bool,
        step_depth: Option<i64>,
    ) -> PyResult<()> {
        let file = |(k, v): (Bound<PyAny>, Bound<PyAny>)| {
            let lines = v.try_iter()?.map(|l| Ok(Data::Int(l?.extract()?))).collect::<PyResult<_>>()?;
            Ok((k.extract::<String>()?.into(), Data::List(lines)))
        };
        let points = match breakpoints {
            Some(d) => Data::Dict(d.iter().map(file).collect::<PyResult<_>>()?),
            None => Data::Null,
        };
        let depth = step_depth.map(|d| d.max(0) as usize);
        self.0.set_fast_continue(&points, hook_skippable, depth).map_err(to_error)
    }
}

// --- running ---

/// The callbacks of one run. The first exception one of them raises ends the run, and no other
/// callback is called after it.
struct Callbacks {
    echo: Option<Py<PyAny>>,
    /// Messages wait up to 50 ms and go over together: each handover takes the GIL, which is slow
    /// while the host's other threads are busy. A debugger gets each at once.
    batch: bool,
    said: RefCell<Vec<String>>,
    last_flush: Cell<Option<Instant>>,
    raised: RefCell<Option<PyErr>>,
}
impl Callbacks {
    fn call<R>(&self, f: impl FnOnce(Python) -> PyResult<R>) -> Option<R> {
        if self.raised.borrow().is_some() {
            return None;
        }
        Python::attach(|py| f(py).map_err(|e| *self.raised.borrow_mut() = Some(e)).ok())
    }
    fn say(&self, line: &str) {
        self.said.borrow_mut().push(line.into());
        self.flush(!self.batch);
    }
    fn flush(&self, now: bool) {
        let Some(echo) = &self.echo else { return };
        let waited = self.last_flush.get().is_none_or(|t| t.elapsed() >= Duration::from_millis(50));
        if self.said.borrow().is_empty() || !(now || waited) {
            return;
        }
        self.last_flush.set(Some(Instant::now()));
        let lines = self.said.take();
        self.call(|py| lines.iter().try_for_each(|l| echo.call1(py, (l,)).map(drop)));
    }
    fn checkpoint(&self) -> EvalResult<()> {
        self.flush(false);
        if self.raised.borrow().is_some() { Err(EvalError::new("a callback raised an exception")) } else { Ok(()) }
    }
}

/// Runs the script without the GIL. An error carries what the script said before it as args[1],
/// unless echo_fn had it already.
fn run<'py>(
    py: Python<'py>,
    path: String,
    viewport: &Bound<PyDict>,
    echo: Option<Py<PyAny>>,
    batch: bool,
    options: impl FnOnce(&Rc<Callbacks>) -> RunOptions + Send,
) -> PyResult<Bound<'py, PyDict>> {
    let viewport = from_py(viewport)?;
    let (result, said) = py.detach(move || {
        let calls = Rc::new(Callbacks {
            echo,
            batch,
            said: Default::default(),
            last_flush: Default::default(),
            raised: Default::default(),
        });
        let (to, checked) = (calls.clone(), calls.clone());
        let options = RunOptions {
            viewport: host::to_vars(&viewport),
            checkpoint: Some(Rc::new(move || checked.checkpoint())),
            ..options(&calls)
        };
        let echo: EchoFn = Rc::new(move |line| to.say(line));
        let result = host::evaluate(&path, options, echo);
        calls.flush(true);
        match calls.raised.take() {
            Some(e) => (Err(e), vec![]),
            None => (Ok(result), calls.said.take()),
        }
    });
    match result? {
        Ok((data, geometry)) => {
            let out = to_py(py, data)?.cast_into::<PyDict>()?;
            out.set_item("echoes", said)?;
            out.set_item("geometry", Geometry(Mutex::new(geometry)))?;
            Ok(out)
        }
        Err(e) => Err(PyRuntimeError::new_err((e.message().to_string(), said))),
    }
}

/// Runs a .scad file. Returns a dict: bodies, echoes (without echo_fn), id_to_node, csg_tree,
/// profile_result, coverage_result, dyn, dyn_explicit, geometry.
#[pyfunction]
#[pyo3(signature = (path, viewport_params, manifold_cache = None, profile = false, generate = true,
    strict_commas = false, coverage = false, keep_minuend_color = false, flat_preview_height = 1.0,
    cancel_signal = None, echo_fn = None))]
#[allow(clippy::too_many_arguments)]
fn evaluate<'py>(
    py: Python<'py>,
    path: String,
    viewport_params: Bound<'py, PyDict>,
    manifold_cache: Option<PyRef<'py, ManifoldCache>>,
    profile: bool,
    generate: bool,
    strict_commas: bool,
    coverage: bool,
    keep_minuend_color: bool,
    flat_preview_height: f64,
    cancel_signal: Option<PyRef<'py, CancelSignal>>,
    echo_fn: Option<Py<PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let cache = manifold_cache.map(|c| c.0.clone());
    let cancel = cancel_signal.map(|c| c.0.clone());
    run(py, path, &viewport_params, echo_fn, true, move |_| RunOptions {
        cache,
        profile,
        resolve_only: !generate,
        strict_commas,
        coverage,
        keep_minuend_color,
        flat_preview_height: Some(flat_preview_height),
        cancel,
        longest_param: Some(6), // format_csg_tree prints no more
        ..Default::default()
    })
}

/// evaluate() with a debugger. The hooks run with the GIL.
#[pyfunction]
#[pyo3(signature = (path, viewport_params, debug_hook, error_break, echo_fn, manifold_cache = None,
    return_hook = None, fast_continue_signal = None, flat_preview_height = 1.0))]
#[allow(clippy::too_many_arguments)]
fn debug_evaluate<'py>(
    py: Python<'py>,
    path: String,
    viewport_params: Bound<'py, PyDict>,
    debug_hook: Py<PyAny>,
    error_break: Py<PyAny>,
    echo_fn: Py<PyAny>,
    manifold_cache: Option<PyRef<'py, ManifoldCache>>,
    return_hook: Option<Py<PyAny>>,
    fast_continue_signal: Option<PyRef<'py, FastContinueSignal>>,
    flat_preview_height: f64,
) -> PyResult<Bound<'py, PyDict>> {
    let cache = manifold_cache.map(|c| c.0.clone());
    let interrupt = fast_continue_signal.map(|s| s.0.clone());
    run(py, path, &viewport_params, Some(echo_fn), false, move |calls| {
        let (at_stop, at_error, at_return) = (calls.clone(), calls.clone(), calls.clone());
        let hooks = DebugHooks {
            debug: Some(Rc::new(move |s| {
                let ask = |py: Python| {
                    StopHandle::at_stop(s, |handle| {
                        let stop = Bound::new(py, Stop(handle.clone()))?;
                        let kw = PyDict::new(py);
                        kw.set_item("forced", s.forced)?;
                        kw.set_item("expr_level", s.expr_level)?;
                        kw.set_item("expr_depth", 0)?;
                        kw.set_item("origin", s.origin)?;
                        for method in
                            ["get_frames", "generate_partial", "get_children_positions", "set_fast_continue"]
                        {
                            kw.set_item(method, stop.getattr(method)?)?;
                        }
                        let answer = debug_hook.bind(py).call((s.line, s.depth), Some(&kw))?;
                        let set = answer.get_item(1)?;
                        let set = from_py(set.cast::<PyDict>()?)?;
                        Ok(host::debug_action(&answer.get_item(0)?.extract::<String>()?, &set))
                    })
                };
                at_stop.call(ask).unwrap_or(DebugAction { stop: true, ..Default::default() })
            })),
            error_break: Some(Rc::new(move |s| {
                at_error.call(|py| {
                    StopHandle::at_error(s, |handle| {
                        let kw = PyDict::new(py);
                        kw.set_item("origin", s.origin)?;
                        let stop = Bound::new(py, Stop(handle.clone()))?;
                        kw.set_item("generate_partial", stop.getattr("generate_partial")?)?;
                        let frames = to_py(py, handle.all_frames().map_err(to_error)?)?;
                        let calls = to_py(py, handle.call_stack().map_err(to_error)?)?;
                        error_break.bind(py).call((s.line, s.header, frames, calls), Some(&kw)).map(drop)
                    })
                });
            })),
            on_return: return_hook.map(|hook| -> Rc<dyn Fn(&str, &_, usize)> {
                Rc::new(move |name, value, depth| {
                    at_return.call(|py| {
                        let value = host::from_value(value).map_err(|e| to_error(e.into()))?;
                        hook.call1(py, (name, to_py(py, value)?, depth)).map(drop)
                    });
                })
            }),
        };
        RunOptions {
            hooks,
            cache,
            fast_continue_interrupt: interrupt,
            flat_preview_height: Some(flat_preview_height),
            longest_param: Some(6),
            ..Default::default()
        }
    })
}

// --- the rest ---

/// Writes the geometry of an evaluate() to a file and returns the warnings.
#[pyfunction]
fn export_model(py: Python, path: String, geometry: PyRef<Geometry>, options: Bound<PyDict>) -> PyResult<Vec<String>> {
    let options = from_py(&options)?;
    let geometry = &*geometry;
    py.detach(|| geometry.get().export(&path, &options)).map_err(to_error)
}
#[pyfunction]
fn export_extensions() -> Vec<&'static str> {
    openscad_rs_evaluator::export::EXPORT_EXTENSIONS.to_vec()
}
#[pyfunction]
fn list_fonts(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let fonts = py.detach(host::list_fonts);
    to_py(py, fonts)
}
#[pyfunction]
fn check_mesh(py: Python<'_>, verts: Vec<f32>, tris: Vec<u32>) -> PyResult<Bound<'_, PyAny>> {
    to_py(py, host::check_mesh(verts, tris).map_err(to_error)?)
}
#[pyfunction]
fn strip_slivers(
    py: Python<'_>,
    verts: Vec<f32>,
    tris: Vec<u32>,
) -> PyResult<(Vec<f32>, Vec<u32>, Bound<'_, PyAny>)> {
    let (v, t, report) = host::strip_slivers(verts, tris).map_err(to_error)?;
    Ok((v, t, to_py(py, report)?))
}
#[pyfunction]
fn offset3d(
    py: Python,
    verts: Vec<f64>,
    tris: Vec<u64>,
    d: f64,
    mode: String,
    segs: i32,
) -> PyResult<(Vec<f64>, Vec<u64>)> {
    py.detach(|| host::offset_mesh(verts, tris, d, &mode, segs)).map_err(to_error)
}
#[pyfunction]
fn parse_decls(py: Python<'_>, path: String) -> PyResult<Bound<'_, PyAny>> {
    let decls = py.detach(|| host::parse_decls(&path)).map_err(to_error)?;
    to_py(py, decls)
}
#[pyfunction]
fn parse_ast(py: Python<'_>, path: String, include_comments: bool) -> PyResult<Bound<'_, PyAny>> {
    to_py(py, host::parse_ast_file(&path, include_comments).map_err(to_error)?)
}
#[pyfunction]
fn parse_ast_string(py: Python<'_>, code: String, include_comments: bool) -> PyResult<Bound<'_, PyAny>> {
    to_py(py, host::parse_ast_string(&code, include_comments).map_err(to_error)?)
}
#[pyfunction]
fn format_source(code: String, indent: usize, include_comments: bool) -> PyResult<String> {
    host::format_source(&code, indent, include_comments).map_err(to_error)
}

#[pymodule]
mod _openscad_rs_evaluator {
    #[pymodule_export]
    use super::{
        check_mesh, debug_evaluate, evaluate, export_extensions, export_model, format_source, list_fonts,
        offset3d, parse_ast, parse_ast_string, parse_decls, strip_slivers, CancelSignal, FastContinueSignal,
        Geometry, ManifoldCache,
    };
}
