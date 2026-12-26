//! Measures and aligns a line of text.

use crate::font_provider::{FontHandle, FontProvider, GlyphId, ShapeOptions};

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub glyph: GlyphId,
    pub x: f64,
    pub y: f64,
}
/// In OpenSCAD units. The box and `ascent` and `descent` are 0 without ink.
#[derive(Clone, Debug, Default)]
pub struct TextMeasurement {
    pub glyphs: Vec<Placed>,
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
    pub top: f64,
    /// Of the glyphs themselves, wherever they are placed.
    pub ascent: f64,
    pub descent: f64,
    pub advance_x: f64,
    pub advance_y: f64,
    pub has_ink: bool,
    pub vertical: bool,
}

/// OpenSCAD units per font unit. OpenSCAD draws at 100 dpi where 72 is right, so text is 1.39 times
/// its nominal size, and models depend on that.
pub fn text_scale(size: f64, units_per_em: f64) -> f64 {
    size * (100.0 / 72.0) / units_per_em
}

pub fn measure_text(
    fonts: &dyn FontProvider,
    font: FontHandle,
    text: &str,
    size: f64,
    spacing: f64,
    opts: &ShapeOptions,
) -> TextMeasurement {
    let scale = text_scale(size, fonts.metrics(font).units_per_em);
    let mut m = TextMeasurement {
        // the first letter is all that HarfBuzz reads
        vertical: opts.direction.starts_with(['t', 'T', 'b', 'B']),
        ..Default::default()
    };
    let (mut pen_x, mut pen_y) = (0.0, 0.0);
    for g in fonts.shape_text(font, text, opts) {
        let x = (pen_x + g.x_offset) * scale;
        let y = (pen_y + g.y_offset) * scale;
        if let Some([x0, y0, x1, y1]) = fonts.glyph_ink_bounds(font, g.glyph) {
            let (left, right) = (x + x0 * scale, x + x1 * scale);
            let (bottom, top) = (y + y0 * scale, y + y1 * scale);
            let (ascent, descent) = (y1 * scale, y0 * scale);
            if !m.has_ink {
                (m.left, m.right, m.bottom, m.top) = (left, right, bottom, top);
                (m.ascent, m.descent) = (ascent, descent);
                m.has_ink = true;
            } else {
                // a NaN, from an endless size, does not replace what is there
                let low = |edge: &mut f64, v: f64| if v < *edge { *edge = v };
                let high = |edge: &mut f64, v: f64| if v > *edge { *edge = v };
                low(&mut m.left, left);
                high(&mut m.right, right);
                low(&mut m.bottom, bottom);
                high(&mut m.top, top);
                high(&mut m.ascent, ascent);
                low(&mut m.descent, descent);
            }
        }
        m.glyphs.push(Placed { glyph: g.glyph, x, y });
        pen_x += g.x_advance * spacing;
        pen_y += g.y_advance * spacing;
    }
    m.advance_x = pen_x * scale;
    m.advance_y = pen_y * scale;
    m
}

/// How far to move the text for `halign` and `valign`. A value it does not know moves nothing and
/// warns. Text without ink is not moved, and never warns.
pub fn text_align_offset(halign: &str, valign: &str, m: &TextMeasurement, mut warn: impl FnMut(&str)) -> (f64, f64) {
    if !m.has_ink {
        return (0.0, 0.0);
    }
    let mut unknown = |param: &str, choices: &str, value: &str| {
        warn(&format!("Unknown value for the {param} parameter (use {choices}): '{value}'"));
        0.0
    };
    let h_choices = "\"left\", \"right\" or \"center\"";
    let v_choices = "\"baseline\", \"bottom\", \"top\" or \"center\"";
    if m.vertical {
        let x = match halign {
            "right" => -m.right,
            "left" => -m.left,
            "center" | "default" => 0.0,
            _ => unknown("halign", h_choices, halign),
        };
        let y = match valign {
            "center" => -m.advance_y / 2.0,
            "bottom" => -m.advance_y,
            "baseline" => {
                warn("Don't use valign=\"baseline\" with vertical layouts");
                0.0
            }
            "top" | "default" => 0.0,
            _ => unknown("valign", v_choices, valign),
        };
        (x, y)
    } else {
        let x = match halign {
            "center" => -0.5 * m.advance_x,
            "right" => -m.advance_x,
            "left" | "default" => 0.0,
            _ => unknown("halign", h_choices, halign),
        };
        let y = match valign {
            "top" => -m.ascent,
            "center" => -(m.ascent + m.descent) / 2.0,
            "bottom" => -m.descent,
            "baseline" | "default" => 0.0,
            _ => unknown("valign", v_choices, valign),
        };
        (x, y)
    }
}
