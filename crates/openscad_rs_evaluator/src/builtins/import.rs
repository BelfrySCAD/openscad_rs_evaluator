//! import(): as a statement it draws the file, in an expression it is the file's data.

use super::polyhedron::flip_if_inside_out;
use super::prelude::*;
use crate::eval_error::loc_suffix;
use crate::import_dxf::{load_dxf, DxfOptions};
use crate::import_json::load_json;
use crate::import_mesh::{load_obj, load_off, load_stl, load_three_mf, place_key, LoadedMesh};
use crate::import_scene::{load_amf, load_vrml, load_x3d};
use crate::import_svg::{load_svg, SvgFilter, SvgOptions};
use crate::import_text::read_bytes;
use crate::mesh_check::{check_mesh, repair_mesh, DEFAULT_WELD_TOLERANCE};
use crate::segments::Discretizer;
use clipper2_rust::FillRule;
use rustc_hash::FxHashMap;
use std::path::Path;

/// A file a script names, as seen from the script's own directory. For every builtin that reads a
/// file; one that a script has no business reading is an error, as for include and use.
pub(crate) fn resolve_file_path(ev: &mut Evaluator, file: &Value, node: &NodeRef) -> EvalResult<String> {
    let path = utf8_path::join(&utf8_path::parent_path(&node.position.origin), &text_of(file));
    match script_read_refusal(&path) {
        refusal if refusal.is_empty() => Ok(path),
        refusal => Err(ev.error(&format!("Refusing to read '{path}': {refusal}"), node)),
    }
}
/// A string as it is, any other value as echo() writes it.
pub(crate) fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| fmt_value(v), |s| s.to_string())
}

/// With its dot.
fn lower_extension(path: &str) -> String {
    let extension = Path::new(path).extension().map(|e| format!(".{}", e.to_string_lossy()));
    extension.unwrap_or_default().to_ascii_lowercase()
}
type MeshLoader = fn(&str) -> Result<LoadedMesh, String>;
fn mesh_loader(extension: &str) -> Option<MeshLoader> {
    Some(match extension {
        ".stl" => load_stl,
        ".obj" => load_obj,
        ".off" => load_off,
        ".3mf" => load_three_mf,
        ".amf" => load_amf,
        ".x3d" => load_x3d,
        ".wrl" => load_vrml,
        _ => return None,
    })
}
fn load_mesh(ev: &mut Evaluator, load: MeshLoader, path: &str, pos: Option<&Position>) -> Result<LoadedMesh, String> {
    let mesh = load(path)?;
    for w in &mesh.warnings {
        ev.warn(&format!("import: '{path}': {w}"), pos);
    }
    Ok(mesh)
}

fn two_numbers(v: &Value) -> Option<[f64; 2]> {
    match &v.as_list()?.iter().map(Value::as_num).collect::<Vec<_>>()[..] {
        [Some(x), Some(y)] => Some([*x, *y]),
        _ => None,
    }
}
/// An empty layer is no filter. An origin that is not two numbers is ignored with a warning, a
/// scale that is no number above 0 without one.
fn dxf_options(ev: &mut Evaluator, args: &CallArgs, layer: &Value, pos: Option<&Position>) -> DxfOptions {
    let mut options = DxfOptions { layer: Some(text_of(layer)), ..Default::default() };
    if layer.is_undef() || layer.as_str().is_some_and(|s| s.is_empty()) {
        options.layer = None;
    }
    let origin = args.get(Some(3), "origin");
    if let Some(o) = two_numbers(&origin) {
        options.origin = o;
    } else if !origin.is_undef() {
        let given = fmt_value(&origin);
        ev.warn(&format!("Unable to convert import(..., origin={given}) parameter to vec2"), pos);
    }
    if let Some(s) = args.get(Some(4), "scale").as_num().filter(|s| *s > 0.0) {
        options.scale = s;
    }
    options
}
fn svg_contours(
    ev: &mut Evaluator,
    args: &CallArgs,
    layer: &Value,
    path: &str,
    disc: Discretizer,
    pos: Option<&Position>,
) -> Result<Polygons, String> {
    let text = |v: &Value| (!v.is_undef()).then(|| text_of(v));
    let filter =
        SvgFilter { id: text(&args.get(None, "id")), class: text(&args.get(None, "class")), layer: text(layer) };
    let dpi = match args.get(None, "dpi").as_num() {
        Some(d) if d >= 0.001 => d,
        Some(_) => {
            let text = "Invalid dpi value given, using default of 72 dpi. Value must be positive and >= 0.001";
            ev.warn(text, pos);
            72.0
        }
        None => 72.0,
    };
    let options = SvgOptions { filter, dpi, center: is_true(args, "center"), disc };
    let svg = load_svg(path, &options)?;
    if svg.bitmap_only {
        let text = format!(
            "import: '{path}': the SVG holds only a bitmap <image>, which has no outline to import; trace it into \
             paths first (e.g. Inkscape's Path > Trace Bitmap)"
        );
        ev.warn(&text, pos);
    }
    if !svg.matched {
        let SvgFilter { id, class, layer } = &options.filter;
        let named = [("id", id), ("layer", layer), ("class", class)];
        let given = named.iter().filter_map(|(name, v)| v.as_ref().map(|v| format!("{name} = \"{v}\"")));
        let given = given.collect::<Vec<_>>().join(", ");
        ev.warn(&format!("import() filter {given} did not match anything"), pos);
    }
    Ok(svg.contours)
}
fn is_true(args: &CallArgs, name: &str) -> bool {
    args.get(None, name).as_bool() == Some(true)
}

/// The middle of the points' box.
fn middle<const N: usize>(points: impl Iterator<Item = [f64; N]>) -> [f64; N] {
    let (mut lo, mut hi) = ([f64::INFINITY; N], [f64::NEG_INFINITY; N]);
    for p in points {
        for k in 0..N {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0)
}

fn contours_to_value(contours: &Polygons) -> Value {
    let contour = |c: &SimplePolygon| Value::list(c.iter().map(|p| Value::nums([p.x, p.y])).collect());
    Value::list(contours.iter().map(contour).collect())
}
fn value_to_contours(v: &Value) -> Polygons {
    let point = |p: &Value| match p.as_list() {
        Some(p) if p.len() >= 2 => Some(Vec2::new(to_double_lenient(&p[0]), to_double_lenient(&p[1]))),
        _ => None,
    };
    let contours = v.as_list().into_iter().flat_map(|l| l.iter()).filter_map(Value::as_list);
    contours.map(|c| c.iter().filter_map(point).collect()).collect()
}
/// [points, faces]: each place once, in the order the faces use them.
fn mesh_to_vnf(mesh: &LoadedMesh) -> Value {
    let mut seen = FxHashMap::default();
    let mut points = vec![];
    let mut index_of = |i: i32| {
        let v = mesh.verts[i as usize];
        *seen.entry(place_key(&v)).or_insert_with(|| {
            points.push(Value::nums(v));
            points.len() as f64 - 1.0
        })
    };
    let faces = mesh.tris.iter().map(|t| Value::nums(t.map(&mut index_of))).collect();
    Value::list(vec![Value::list(points), Value::list(faces)])
}

/// `name`, or else its old name `old`, which gets a warning.
fn get_renamed(ev: &mut Evaluator, args: &CallArgs, pos: Option<usize>, name: &str, old: &str) -> Value {
    let v = args.get(pos, name);
    if !v.is_undef() {
        return v;
    }
    let v = args.get(None, old);
    if !v.is_undef() {
        ev.emit_warning(format!("DEPRECATED: {old}= is deprecated. Please use {name}="));
    }
    v
}

/// The file is read here; what went wrong is said when it is drawn.
pub fn resolve_import(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let file = get_renamed(ev, &args, Some(0), "file", "filename");
    let layer = get_renamed(ev, &args, Some(1), "layer", "layername");
    let mut dxf = dxf_options(ev, &args, &layer, pos);
    dxf.disc = Discretizer::from_ctx(&inner, |m| ev.warn(m, pos));
    let path = if file.is_undef() { None } else { Some(resolve_file_path(ev, &file, call.node())?) };
    let read = read_file(ev, &args, &file, path.as_deref(), &layer, &dxf, pos);
    let mut params = read.unwrap_or_else(|message| {
        CsgParams::from([("kind", Value::from("failed")), ("message", Value::from(message))])
    });
    params.insert("color", color_to_value(&inner.color));
    Ok(params)
}
/// An error is what to say in place of drawing the file.
fn read_file(
    ev: &mut Evaluator,
    args: &CallArgs,
    file: &Value,
    path: Option<&str>,
    layer: &Value,
    dxf: &DxfOptions,
    pos: Option<&Position>,
) -> Result<CsgParams, String> {
    let at_line = format!("import() at line {}", pos.map_or(0, |p| p.line));
    let extension = lower_extension(path.unwrap_or(""));
    let center = is_true(args, "center");
    let (path, kind) = match (path, extension.as_str(), mesh_loader(&extension)) {
        (Some(path), _, Some(load)) => (path, FileKind::Mesh(load)),
        (Some(path), ".dxf", _) => (path, FileKind::Dxf),
        (Some(path), ".svg", _) => (path, FileKind::Svg),
        _ => {
            let given = if file.is_undef() { String::new() } else { text_of(file) };
            return Err(format!("Unsupported file format while trying to import file '\"{given}\"', {at_line}"));
        }
    };
    if !Path::new(path).exists() {
        if let FileKind::Svg = kind {
            return Err(format!("Can't open file '{path}', {at_line}"));
        }
        let is_dxf = matches!(kind, FileKind::Dxf);
        return Ok(CsgParams::from([("kind", "missing".into()), ("path", path.into()), ("dxf", is_dxf.into())]));
    }
    let located = |e: String| e + &loc_suffix(pos);
    match kind {
        FileKind::Svg => {
            let bad = || format!("Error parsing file '{path}', {at_line}");
            let contours = svg_contours(ev, args, layer, path, dxf.disc, pos).map_err(|_| bad())?;
            // Something else by the name of .svg can be well-formed too.
            if contours.is_empty() && !read_bytes(path)?.windows(4).any(|w| w == b"<svg") {
                return Err(bad());
            }
            Ok(CsgParams::from([("kind", "region".into()), ("contours", contours_to_value(&contours))]))
        }
        FileKind::Dxf => {
            let mut read = load_dxf(path, dxf).map_err(located)?;
            if center {
                let m = middle(read.contours.iter().flatten().map(|p| [p.x, p.y]));
                read.contours.iter_mut().flatten().for_each(|p| *p = *p - Vec2::new(m[0], m[1]));
            }
            Ok(CsgParams::from([
                ("kind", "region".into()),
                ("contours", contours_to_value(&read.contours)),
                ("dxfWarnings", Value::list(read.warnings.into_iter().map(Value::from).collect())),
            ]))
        }
        FileKind::Mesh(load) => {
            if extension == ".amf" {
                ev.emit_warning("DEPRECATED: AMF import is deprecated. Please use 3MF instead.".into());
            }
            let mut mesh = load_mesh(ev, load, path, pos).map_err(located)?;
            if center {
                let m = middle(mesh.verts.iter().copied());
                mesh.verts.iter_mut().for_each(|v| *v = std::array::from_fn(|k| v[k] - m[k]));
            }
            Ok(CsgParams::from([
                ("kind", "mesh".into()),
                ("repair", truthy(&args.get(None, "repair")).into()),
                ("tolerance", args.get(None, "tolerance")),
                ("verts", Value::nums(mesh.verts.into_iter().flatten())),
                ("tris", Value::nums(mesh.tris.into_iter().flatten().map(f64::from))),
            ]))
        }
    }
}
enum FileKind {
    Mesh(MeshLoader),
    Dxf,
    Svg,
}

pub fn generate_import(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    node: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let text = |name| param(params, name).as_str().map_or("", |s| s.as_str());
    match text("kind") {
        "failed" => ev.emit_warning(format!("ERROR: {}", text("message"))),
        "missing" if truthy(param(params, "dxf")) => {
            ev.warn(&format!("Can't open DXF file '{}'.", text("path")), None);
        }
        "missing" => {
            let line = node.position.line;
            ev.warn(&format!("Can't open import file '{}', import() at line {line}", text("path")), None);
        }
        "region" => {
            let mut section = Section::new(&value_to_contours(param(params, "contours")), FillRule::EvenOdd);
            if let Some(warnings) = param(params, "dxfWarnings").as_list() {
                warnings.iter().for_each(|w| ev.warn(&text_of(w), None));
                section = section.simplify(1e-6);
            }
            let color = value_to_color(param(params, "color"));
            return Ok(vec![ColoredBody { color, ..ColoredBody::flat(section) }]);
        }
        "mesh" => return Ok(generate_mesh(ev, params, node)),
        _ => {}
    }
    Ok(vec![])
}
fn generate_mesh(ev: &mut Evaluator, params: &CsgParams, node: &NodeRef) -> Vec<ColoredBody> {
    let numbers = |name| param(params, name).as_list().into_iter().flat_map(|l| l.iter()).filter_map(Value::as_num);
    let (pos, color) = (Some(&node.position), param(params, "color"));
    let mut mesh = MeshGL64 {
        num_prop: 3,
        vert_properties: numbers("verts").collect(),
        tri_verts: numbers("tris").map(|t| t as u64).collect(),
        ..Default::default()
    };
    if mesh.tri_verts.is_empty() {
        return vec![];
    }
    let repair = truthy(param(params, "repair"));
    if repair {
        mesh = repaired(ev, &mesh, param(params, "tolerance"), pos);
    }
    let mut body = Solid::from_mesh64(&mesh);
    if body.status() == MeshError::NoError {
        flip_if_inside_out(ev, &mut body, &mut mesh, "import", pos);
        return vec![ev.tag_generated(body, node, color)];
    }
    if !ev.inside_hull {
        let mut why = check_mesh(&mesh).summary();
        if why.is_empty() {
            why = error_name(body.status());
        }
        let hint = if repair { "" } else { ". Try import(..., repair=true)" };
        let text = format!(
            "import: mesh is not a closed solid ({why}); drawing the object as an open surface rather than a solid -- \
             nothing is patched. hull() can still use its points, but it cannot take part in \
             union/difference/intersection{hint}"
        );
        ev.warn(&text, pos);
    }
    let soup = MeshGL {
        num_prop: 3,
        vert_properties: mesh.vert_properties.iter().map(|v| *v as f32).collect(),
        tri_verts: mesh.tri_verts.iter().map(|t| *t as u32).collect(),
        ..Default::default()
    };
    vec![ev.tag_display_only(soup, node, color)]
}
fn repaired(ev: &mut Evaluator, mesh: &MeshGL64, tolerance: &Value, pos: Option<&Position>) -> MeshGL64 {
    let tolerance = match tolerance {
        Value::Num(t) if *t < 0.0 => {
            ev.warn("import: tolerance must not be negative; using the default", pos);
            DEFAULT_WELD_TOLERANCE
        }
        Value::Num(t) => *t,
        Value::Undef => DEFAULT_WELD_TOLERANCE,
        _ => {
            ev.warn("import: tolerance must be a number", pos);
            DEFAULT_WELD_TOLERANCE
        }
    };
    let (fixed, report) = repair_mesh(mesh, tolerance);
    if report.did_anything() {
        ev.warn(&format!("import: repaired the mesh -- {}", report.summary()), pos);
    }
    let after = check_mesh(&fixed);
    if !after.ok() && !check_mesh(mesh).ok() {
        ev.warn(&format!("import: still not manifold after repair -- {}", after.summary()), pos);
    }
    fixed
}

/// import() in an expression: a mesh as [points, faces], a drawing as its outlines, a JSON file as
/// its value and a script as an object with what it defines.
pub fn import_as_value(ev: &mut Evaluator, args: &CallArgs, node: &NodeRef, ctx: &EvalContext) -> EvalResult<Value> {
    let file = args.get(0, "file");
    if file.is_undef() {
        return Err(ev.error("import: 'file' parameter is required", node));
    }
    let pos = Some(&node.position);
    let mut path = resolve_file_path(ev, &file, node)?;
    let extension = lower_extension(&path);
    if extension == ".scad" && !Path::new(&path).exists() {
        let found = find_library_file(&node.position.origin, &text_of(&file));
        path = found.map_err(|e| ev.error(&format!("import: {e}"), node))?.unwrap_or(path);
    }
    if !Path::new(&path).exists() {
        ev.warn(&format!("Could not read file '{path}'"), pos);
        return Ok(Value::Undef);
    }
    if extension == ".scad" {
        return ev.import_library(&path, is_true(args, "privates"), node);
    }
    let layer = args.get(Some(1), "layer");
    let read = match extension.as_str() {
        ".json" => load_json(&path),
        ".dxf" => {
            let options = dxf_options(ev, args, &layer, pos);
            load_dxf(&path, &options).map(|dxf| {
                dxf.warnings.iter().for_each(|w| ev.warn(w, None));
                contours_to_value(&dxf.contours)
            })
        }
        ".svg" => {
            let mut disc = Discretizer::from_ctx(ctx, |_| {});
            let settings =
                [("$fn", &mut disc.fn_), ("$fa", &mut disc.fa), ("$fs", &mut disc.fs), ("$fe", &mut disc.fe)];
            for (name, setting) in settings {
                *setting = args.get(None, name).as_num().unwrap_or(*setting);
            }
            svg_contours(ev, args, &layer, &path, disc, pos).map(|c| contours_to_value(&c))
        }
        _ => match mesh_loader(&extension) {
            Some(load) => load_mesh(ev, load, &path, pos).map(|m| mesh_to_vnf(&m)),
            None => Err(format!("unsupported file type '{extension}'")),
        },
    };
    read.map_err(|e| ev.error(&format!("import: {e}"), node))
}
