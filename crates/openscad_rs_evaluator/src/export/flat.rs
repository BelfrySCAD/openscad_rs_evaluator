//! The formats for flat shapes, but for PDF: SVG and DXF.

use super::number::{exact, g6};
use super::{top_level_dimension, NOT_2D, NO_GEOMETRY};
use crate::colored_body::ColoredBody;
use crate::geom::{Polygons, Vec2};
use crate::zip_stored::write_file;

/// The contours of a flat model, body by body, and their bounds.
pub(super) struct Flat {
    pub bodies: Vec<Polygons>,
    pub min: Vec2,
    pub max: Vec2,
}

/// A shape that was moved out of the ground plane is written as seen from above.
fn contours(b: &ColoredBody) -> Option<Polygons> {
    let m = &b.section_xform;
    let from_above =
        |p: &Vec2| Vec2::new(m.x.x * p.x + m.y.x * p.y + m.w.x, m.x.y * p.x + m.y.y * p.y + m.w.y);
    let polygons = b.section.as_ref()?.polygons();
    Some(polygons.iter().map(|c| c.iter().map(from_above).collect()).collect())
}
/// The first object decides, as in a render: 3D ones after a 2D one are left out.
pub(super) fn collect_flat(bodies: &[ColoredBody]) -> Result<Flat, String> {
    let dimension = top_level_dimension(bodies);
    let shown = || bodies.iter().filter(|b| !b.is_modifier_ghost());
    let solid = |b: &ColoredBody| {
        b.section.is_none() && (b.is_display_only() || b.body.as_ref().is_some_and(|s| !s.is_empty()))
    };
    if dimension == Some(3) || dimension.is_none() && shown().any(solid) {
        return Err(NOT_2D.into());
    }
    let bodies: Vec<Polygons> = shown().filter_map(contours).collect();
    let mut points = bodies.iter().flatten().flatten();
    let first = *points.next().ok_or(NO_GEOMETRY)?;
    let (min, max) = points.fold((first, first), |(min, max), p| {
        (Vec2::new(min.x.min(p.x), min.y.min(p.y)), Vec2::new(max.x.max(p.x), max.y.max(p.y)))
    });
    Ok(Flat { bodies, min, max })
}

#[derive(Clone, Debug)]
pub struct ExportSvgOptions {
    pub fill: bool,
    pub fill_color: String,
    /// Half its width is added round the page.
    pub stroke: bool,
    pub stroke_color: String,
    pub stroke_width: f64,
}
impl Default for ExportSvgOptions {
    fn default() -> Self {
        ExportSvgOptions {
            fill: false,
            fill_color: "white".into(),
            stroke: true,
            stroke_color: "black".into(),
            stroke_width: 0.35,
        }
    }
}

/// CLEAN-ROOM: to be written from the behaviour specification.
pub fn write_svg(_: &str, bodies: &[ColoredBody], _: &ExportSvgOptions) -> Result<(), String> {
    collect_flat(bodies).map(|_| ())
}

/// CLEAN-ROOM: to be written from the behaviour specification.
pub fn write_dxf(_: &str, bodies: &[ColoredBody]) -> Result<(), String> {
    collect_flat(bodies).map(|_| ())
}
