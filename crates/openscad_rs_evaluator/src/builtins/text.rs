//! text(), textmetrics() and fontmetrics().

use super::prelude::*;
use crate::font_match::parse_font_spec;
use crate::font_provider::{FontHandle, FontProvider, GlyphId, ShapeOptions};
use crate::segments::Discretizer;
use crate::text_metrics::{measure_text, text_align_offset, text_scale};
use clipper2_rust::FillRule;

/// `default` for anything that is not a string.
fn string_arg(args: &CallArgs, pos: Option<usize>, name: &str, default: &str) -> String {
    args.get(pos, name).as_str().map_or(default, |s| s).to_string()
}

/// The size, from `em` if it is given: it sets the em square, of which the size is 72/100.
fn size_arg(
    ev: &mut Evaluator,
    args: &CallArgs,
    size_pos: usize,
    em_pos: Option<usize>,
    caller: &str,
    pos: Option<&Position>,
) -> f64 {
    let (em, size) = (args.get(em_pos, "em"), args.get(size_pos, "size"));
    if em.is_undef() {
        return if size.is_undef() { 10.0 } else { to_double_lenient(&size) };
    }
    if !size.is_undef() {
        ev.warn(&format!("{caller}: \"size\" ignored when \"em\" is set"), pos);
    }
    to_double_lenient(&em) * 72.0 / 100.0
}

/// `font` may be given by position, as in OpenSCAD; what follows it only by name.
pub fn resolve_text(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let pos = Some(call.position());
    let text_arg = args.get_or(0, "text", "");
    if text_arg.as_str().is_none() && !text_arg.is_undef() {
        let (shown, kind) = (fmt_value(&text_arg), osc_type_name(&text_arg));
        ev.warn(&format!("text(..., text={shown}) Invalid type: expected string, found {kind}"), pos);
    }
    let size = size_arg(ev, &args, 1, None, "text", pos);
    let spec = string_arg(&args, Some(2), "font", "");
    let halign = string_arg(&args, None, "halign", "default");
    let valign = string_arg(&args, None, "valign", "default");
    let spacing = to_double_lenient(&args.get_or(None, "spacing", 1.0));
    let shape = ShapeOptions {
        direction: string_arg(&args, None, "direction", ""),
        language: string_arg(&args, None, "language", ""),
        script: string_arg(&args, None, "script", ""),
    };

    let font_ok = parse_font_spec(&spec).valid;
    if !font_ok {
        ev.warn(&format!("Can't get font {spec}"), pos);
    }
    let text = text_arg.as_str().filter(|_| font_ok).map_or("", |s| s);
    let fonts = ev.fonts();
    let font = fonts.resolve_font(&spec);
    let scale = text_scale(size, fonts.metrics(font).units_per_em);
    let circle = Discretizer::from_ctx(&inner, |_| {}).circular(size, 360.0).unwrap_or(3);
    let segs = (circle / 8 + 1).max(2);
    let m = measure_text(&*fonts, font, text, size, spacing, &shape);
    let (offset_x, offset_y) = text_align_offset(&halign, &valign, &m, |w| ev.warn(w, pos));
    let glyphs = m.glyphs.iter().map(|g| Value::nums([g.glyph as f64, g.x, g.y])).collect();
    Ok(CsgParams::from([
        // A handle means nothing to another evaluator, which may share the cache of shapes: the
        // name of the font keeps their keys apart.
        ("font_spec", spec.as_str().into()),
        ("font_handle", (font as f64).into()),
        ("scale", scale.into()),
        ("segs", (segs as f64).into()),
        ("offset_x", offset_x.into()),
        ("offset_y", offset_y.into()),
        ("glyphs", Value::list(glyphs)),
        ("color", color_to_value(&inner.color)),
    ]))
}

pub fn generate_text(
    ev: &mut Evaluator,
    params: &CsgParams,
    _: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let num = |name| param(params, name).as_num().unwrap_or(0.0);
    let (scale, segs) = (num("scale"), num("segs") as usize);
    let fonts = ev.fonts();
    let mut all: Option<Section> = None;
    for placed in param(params, "glyphs").as_list().iter().flat_map(|l| l.iter()) {
        let [glyph, x, y] = [0, 1, 2].map(|i| placed.as_list().and_then(|p| p[i].as_num()).unwrap_or(0.0));
        let contours = fonts.glyph_outline(num("font_handle") as FontHandle, glyph as GlyphId, segs);
        if contours.is_empty() {
            continue;
        }
        // Holes turn the other way round, so this rule leaves them empty.
        let drawn = Section::new(&contours, FillRule::NonZero)
            .transform(&Mat2x3::from_cols(Vec2::new(scale, 0.0), Vec2::new(0.0, scale), Vec2::new(0.0, 0.0)))
            .translate(Vec2::new(x, y));
        all = Some(all.map_or(drawn.clone(), |a| a.plus(&drawn)));
    }
    let moved = all.unwrap_or_default().translate(Vec2::new(num("offset_x"), num("offset_y")));
    Ok(vec![ColoredBody { color: value_to_color(param(params, "color")), ..ColoredBody::flat(moved) }])
}

/// The font of a spec, or `None` with a warning for one that cannot be read.
fn font_arg(ev: &mut Evaluator, spec: &str, pos: Option<&Position>) -> Option<(std::rc::Rc<dyn FontProvider>, FontHandle)> {
    if !parse_font_spec(spec).valid {
        ev.warn(&format!("Can't get font {spec}"), pos);
        return None;
    }
    let fonts = ev.fonts();
    let font = fonts.resolve_font(spec);
    Some((fonts, font))
}
fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::object(fields.map(|(k, v)| (k.into(), v)).into())
}

/// All of its parameters may be given by position.
pub fn builtin_textmetrics(ev: &mut Evaluator, args: &CallArgs, pos: Option<&Position>) -> Value {
    let text = string_arg(args, Some(0), "text", "");
    let size = size_arg(ev, args, 1, Some(9), "textmetrics", pos);
    let halign = string_arg(args, Some(6), "halign", "default");
    let valign = string_arg(args, Some(7), "valign", "default");
    let spacing = to_double_lenient(&args.get_or(8, "spacing", 1.0));
    let shape = ShapeOptions {
        direction: string_arg(args, Some(3), "direction", ""),
        language: string_arg(args, Some(4), "language", ""),
        script: string_arg(args, Some(5), "script", ""),
    };
    let spec = string_arg(args, Some(2), "font", "");
    let Some((fonts, font)) = font_arg(ev, &spec, pos) else { return Value::Undef };
    let m = measure_text(&*fonts, font, &text, size, spacing, &shape);
    let (x, y) = text_align_offset(&halign, &valign, &m, |w| ev.warn(w, pos));
    object([
        ("position", Value::nums([x + m.left, y + m.bottom])),
        ("size", Value::nums([m.right - m.left, m.top - m.bottom])),
        ("ascent", m.ascent.into()),
        ("descent", m.descent.into()),
        ("offset", Value::nums([x, y])),
        ("advance", Value::nums([m.advance_x, m.advance_y])),
    ])
}

pub fn builtin_fontmetrics(ev: &mut Evaluator, args: &CallArgs, pos: Option<&Position>) -> Value {
    let size = size_arg(ev, args, 0, Some(2), "fontmetrics", pos);
    let spec = string_arg(args, Some(1), "font", "");
    let Some((fonts, font)) = font_arg(ev, &spec, pos) else { return Value::Undef };
    let fm = fonts.metrics(font);
    let scale = text_scale(size, fm.units_per_em);
    let span = |up: f64, down: f64| object([("ascent", (up * scale).into()), ("descent", (down * scale).into())]);
    object([
        ("nominal", span(fm.ascent, fm.descent)),
        ("max", span(fm.y_max, fm.y_min)),
        ("interline", ((fm.ascent - fm.descent + fm.line_gap) * scale).into()),
        ("font", object([("family", fm.family.as_str().into()), ("style", fm.style.as_str().into())])),
    ])
}
