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

/// In millimetres, on a page that is the model's bounds rounded outward to whole ones.
pub fn write_svg(path: &str, bodies: &[ColoredBody], opts: &ExportSvgOptions) -> Result<(), String> {
    let flat = collect_flat(bodies)?;
    let pad = if opts.stroke { opts.stroke_width / 2.0 } else { 0.0 };
    // The y of SVG grows downward.
    let (left, top) = ((flat.min.x - pad).floor() as i64, (-flat.max.y - pad).floor() as i64);
    let (right, bottom) = ((flat.max.x + pad).ceil() as i64, (-flat.min.y + pad).ceil() as i64);
    let (width, height) = (right - left, bottom - top);
    let stroke = if opts.stroke { &opts.stroke_color } else { "none" };
    let fill = if opts.fill { &opts.fill_color } else { "none" };
    let stroke_width = g6(opts.stroke_width);
    let mut out = format!(
        r#"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="{width}mm" height="{height}mm" viewBox="{left} {top} {width} {height}" xmlns="http://www.w3.org/2000/svg" version="1.1">
<title>OpenSCAD Model</title>
"#
    );
    for polygons in &flat.bodies {
        out += "<path d=\"\n";
        for contour in polygons.iter().filter(|c| !c.is_empty()) {
            for (i, p) in contour.iter().enumerate() {
                let step = if i == 0 { "M" } else { " L" };
                out += &format!("{step} {},{}", g6(p.x), g6(-p.y));
                if i % 6 == 5 {
                    out += "\n";
                }
            }
            out += " z\n";
        }
        out += &format!("\" stroke=\"{stroke}\" fill=\"{fill}\" stroke-width=\"{stroke_width}\"/>\n");
    }
    out += "</svg>\n";
    write_file(path, out.as_bytes())
}

/// Between the extents and the shapes: the tables that Inkscape, LibreCAD and cutters ask for.
const DXF_TABLES: &str = "  0
ENDSEC
  0
SECTION
  2
TABLES
  0
TABLE
  2
LTYPE
 70
1
  0
LTYPE
  2
CONTINUOUS
 70
64
  3
Solid line
 72
65
 73
0
 40
0.000000
  0
ENDTAB
  0
TABLE
  2
LAYER
 70
6
  0
LAYER
  2
0
 70
64
 62
7
  6
CONTINUOUS
  0
ENDTAB
  0
TABLE
  2
STYLE
 70
0
  0
ENDTAB
  0
ENDSEC
  0
SECTION
  2
BLOCKS
  0
ENDSEC
  0
SECTION
  2
ENTITIES
";

/// In OpenSCAD's layout, but with all digits of a coordinate: the file goes to a cutter.
pub fn write_dxf(path: &str, bodies: &[ColoredBody]) -> Result<(), String> {
    let flat = collect_flat(bodies)?;
    let point = |x_code: i32, y_code: i32, p: &Vec2| {
        format!(" {x_code}\n{}\n {y_code}\n{}\n", exact(p.x), exact(p.y))
    };
    let entity = |kind: &str, class: &str| format!("  0\n{kind}\n100\nAcDbEntity\n  8\n0\n100\n{class}\n");
    let mut out = String::from(
        "999\nDXF from OpenSCAD\n  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1006\n  \
         9\n$INSBASE\n 10\n0.0\n 20\n0.0\n 30\n0.0\n",
    );
    for (name, corner) in [("EXTMIN", flat.min), ("EXTMAX", flat.max), ("LINMIN", flat.min), ("LINMAX", flat.max)] {
        out += &format!("  9\n${name}\n{}", point(10, 20, &corner));
    }
    out += DXF_TABLES;
    for contour in flat.bodies.iter().flatten() {
        match &contour[..] {
            [] => {}
            [p] => out += &(entity("POINT", "AcDbPoint") + &point(10, 20, p)),
            [a, b] => out += &(entity("LINE", "AcDbLine") + &point(10, 20, a) + &point(11, 21, b)),
            closed => {
                out += &entity("LWPOLYLINE", "AcDbPolyline");
                out += &format!(" 90\n{}\n 70\n1\n", closed.len()); // 70, 1: closed
                closed.iter().for_each(|p| out += &point(10, 20, p));
            }
        }
    }
    out += "  0\nENDSEC\n  0\nEOF\n";
    write_file(path, out.as_bytes())
}
