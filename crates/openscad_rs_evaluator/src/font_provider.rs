//! What text() needs of fonts.

use crate::geom::Polygons;

pub type FontHandle = u64;
pub type GlyphId = u32;

/// In font units.
#[derive(Clone, Debug)]
pub struct FontMetrics {
    pub units_per_em: f64,
    pub ascent: f64,
    pub descent: f64,
    pub line_gap: f64,
    pub y_max: f64,
    pub y_min: f64,
    pub family: String,
    pub style: String,
}
impl Default for FontMetrics {
    fn default() -> Self {
        FontMetrics {
            units_per_em: 1000.0,
            ascent: 0.0,
            descent: 0.0,
            line_gap: 0.0,
            y_max: 0.0,
            y_min: 0.0,
            family: String::new(),
            style: String::new(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShapedGlyph {
    pub glyph: GlyphId,
    pub x_offset: f64,
    pub y_offset: f64,
    pub x_advance: f64,
    pub y_advance: f64,
}
#[derive(Clone, Debug, Default)]
pub struct ShapeOptions {
    /// "ltr", "rtl", "ttb" or "btt"
    pub direction: String,
    /// BCP 47, "en"
    pub language: String,
    /// ISO 15924, "Latn"
    pub script: String,
}

pub trait FontProvider {
    fn resolve_font(&self, spec: &str) -> FontHandle;
    fn metrics(&self, font: FontHandle) -> FontMetrics;
    fn shape_text(&self, font: FontHandle, text: &str, opts: &ShapeOptions) -> Vec<ShapedGlyph>;
    /// [min x, min y, max x, max y], `None` for a glyph with no ink.
    fn glyph_ink_bounds(&self, font: FontHandle, glyph: GlyphId) -> Option<[f64; 4]>;
    fn glyph_outline(&self, font: FontHandle, glyph: GlyphId, segs_per_curve: usize) -> Polygons;
}

/// The fonts of this computer.
#[derive(Default)]
pub struct SystemFontProvider {}
impl FontProvider for SystemFontProvider {
    fn resolve_font(&self, _: &str) -> FontHandle {
        todo!()
    }
    fn metrics(&self, _: FontHandle) -> FontMetrics {
        todo!()
    }
    fn shape_text(&self, _: FontHandle, _: &str, _: &ShapeOptions) -> Vec<ShapedGlyph> {
        todo!()
    }
    fn glyph_ink_bounds(&self, _: FontHandle, _: GlyphId) -> Option<[f64; 4]> {
        todo!()
    }
    fn glyph_outline(&self, _: FontHandle, _: GlyphId, _: usize) -> Polygons {
        todo!()
    }
}
