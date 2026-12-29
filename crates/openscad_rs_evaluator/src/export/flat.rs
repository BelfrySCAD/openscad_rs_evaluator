//! The formats for flat shapes, but for PDF: SVG and DXF.

use super::mesh_formats::xml_escape;
use super::number::{exact, g6};
use super::pdf::num;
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
    let drawn = |b| contours(b).map(|c| c.into_iter().filter(|c| !c.is_empty()).collect::<Polygons>());
    let bodies: Vec<Polygons> = shown().filter_map(drawn).filter(|b| !b.is_empty()).collect();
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

/// 1 unit is 1 mm. One path per body, with all its contours, on a page of whole millimetres.
pub fn write_svg(path: &str, bodies: &[ColoredBody], opts: &ExportSvgOptions) -> Result<(), String> {
    let flat = collect_flat(bodies)?;
    // SVG's y runs down the page.
    let pad = if opts.stroke { opts.stroke_width / 2.0 } else { 0.0 };
    let (left, top) = ((flat.min.x - pad).floor(), (-flat.max.y - pad).floor());
    let (width, height) = ((flat.max.x + pad).ceil() - left, (-flat.min.y + pad).ceil() - top);
    let (left, top, width, height) = (num(left), num(top), num(width), num(height));
    let mut out = format!(
        r#"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="{width}mm" height="{height}mm" viewBox="{left} {top} {width} {height}" xmlns="http://www.w3.org/2000/svg" version="1.1">
<title>OpenSCAD Model</title>
"#
    );
    let color = |on: bool, name: &str| if on { xml_escape(name) } else { "none".into() };
    let (stroke, fill) = (color(opts.stroke, &opts.stroke_color), color(opts.fill, &opts.fill_color));
    for body in &flat.bodies {
        out += "<path d=\"\n";
        for contour in body {
            for (i, p) in contour.iter().enumerate() {
                out += &format!("{}{},{}", if i == 0 { "M " } else { " L " }, g6(p.x), g6(-p.y));
                if i % 6 == 5 {
                    out.push('\n');
                }
            }
            out += " z\n";
        }
        let width = g6(opts.stroke_width);
        out += &format!("\" stroke=\"{stroke}\" fill=\"{fill}\" stroke-width=\"{width}\"/>\n");
    }
    write_file(path, (out + "</svg>\n").as_bytes())
}

/// Each contour a closed LWPOLYLINE on layer 0, or a LINE if it has two points. Coordinates are written in
/// full, as the file may drive a cutter.
pub fn write_dxf(path: &str, bodies: &[ColoredBody]) -> Result<(), String> {
    let flat = collect_flat(bodies)?;
    // A point is the groups 10 and 20; a line's second one 11 and 21.
    let point = |p: &Vec2, nth: u8| format!(" 1{nth}\n{}\n 2{nth}\n{}\n", exact(p.x), exact(p.y));
    let mut out = String::from(
        "999\nDXF from OpenSCAD\n  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1006\n\
         \x20 9\n$INSBASE\n 10\n0.0\n 20\n0.0\n 30\n0.0\n",
    );
    for extent in ["$EXT", "$LIN"] {
        out += &format!("  9\n{extent}MIN\n{}  9\n{extent}MAX\n{}", point(&flat.min, 0), point(&flat.max, 0));
    }
    out += "  0\nENDSEC\n  0\nSECTION\n  2\nTABLES\n\
            \x20 0\nTABLE\n  2\nLTYPE\n 70\n1\n\
            \x20 0\nLTYPE\n  2\nCONTINUOUS\n 70\n64\n  3\nSolid line\n 72\n65\n 73\n0\n 40\n0.000000\n  0\nENDTAB\n\
            \x20 0\nTABLE\n  2\nLAYER\n 70\n6\n\
            \x20 0\nLAYER\n  2\n0\n 70\n64\n 62\n7\n  6\nCONTINUOUS\n  0\nENDTAB\n\
            \x20 0\nTABLE\n  2\nSTYLE\n 70\n0\n  0\nENDTAB\n  0\nENDSEC\n\
            \x20 0\nSECTION\n  2\nBLOCKS\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n";
    for contour in flat.bodies.iter().flatten() {
        if let [a, b] = &contour[..] {
            out += &format!("  0\nLINE\n100\nAcDbEntity\n  8\n0\n100\nAcDbLine\n{}{}", point(a, 0), point(b, 1));
            continue;
        }
        let count = contour.len();
        out += &format!("  0\nLWPOLYLINE\n100\nAcDbEntity\n  8\n0\n100\nAcDbPolyline\n 90\n{count}\n 70\n1\n");
        out.extend(contour.iter().map(|p| point(p, 0)));
    }
    write_file(path, (out + "  0\nENDSEC\n  0\nEOF\n").as_bytes())
}
