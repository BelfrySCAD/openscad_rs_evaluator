//! PDF 1.4 of a flat model, at its true size in the middle of a page, with a ruler to check the print by.

use super::flat::{collect_flat, Flat};
use super::number::g6;
use crate::colored_body::ColoredBody;
use crate::css_colors::parse_color;
use crate::zip_stored::{write_file, zlib_compress};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Paper {
    A6,
    A5,
    #[default]
    A4,
    A3,
    Letter,
    Legal,
    Tabloid,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
    /// Landscape for a model that is wider than it is tall.
    Auto,
}
pub fn paper_from_name(name: &str) -> Option<Paper> {
    Some(match &*name.to_ascii_lowercase() {
        "a6" => Paper::A6,
        "a5" => Paper::A5,
        "a4" => Paper::A4,
        "a3" => Paper::A3,
        "letter" => Paper::Letter,
        "legal" => Paper::Legal,
        "tabloid" => Paper::Tabloid,
        _ => return None,
    })
}
pub fn orientation_from_name(name: &str) -> Option<Orientation> {
    Some(match &*name.to_ascii_lowercase() {
        "portrait" => Orientation::Portrait,
        "landscape" => Orientation::Landscape,
        "auto" => Orientation::Auto,
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct ExportPdfOptions {
    pub paper: Paper,
    pub orientation: Orientation,
    /// The ruler.
    pub show_scale: bool,
    /// The text that says how to use it.
    pub show_scale_msg: bool,
    pub show_grid: bool,
    pub grid_size: f64,
    /// Needs `design_filename`.
    pub show_filename: bool,
    pub design_filename: String,
    pub fill: bool,
    pub fill_color: String,
    pub stroke: bool,
    pub stroke_color: String,
    pub stroke_width: f64,
    pub add_meta_data: bool,
    pub meta_title: String,
    pub meta_author: String,
    pub meta_subject: String,
    pub meta_keywords: String,
}
impl Default for ExportPdfOptions {
    fn default() -> Self {
        ExportPdfOptions {
            paper: Paper::A4,
            orientation: Orientation::Portrait,
            show_scale: true,
            show_scale_msg: true,
            show_grid: false,
            grid_size: 10.0,
            show_filename: false,
            design_filename: String::new(),
            fill: false,
            fill_color: "black".into(),
            stroke: true,
            stroke_color: "black".into(),
            stroke_width: 0.35,
            add_meta_data: true,
            meta_title: String::new(),
            meta_author: String::new(),
            meta_subject: String::new(),
            meta_keywords: String::new(),
        }
    }
}

/// As short as can be, without an exponent: PDF has none.
pub(super) fn num(v: f64) -> String {
    let text = format!("{:.4}", if v.is_finite() { v } else { 0.0 });
    match text.trim_end_matches('0').trim_end_matches('.') {
        "-0" => "0".into(),
        s => s.into(),
    }
}
/// What is not printable ASCII is left out: the built-in fonts have one byte per letter.
fn literal(text: &str) -> String {
    let mut out = String::from("(");
    for c in text.chars().filter(|c| matches!(c, ' '..='~')) {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out + ")"
}
/// The time now, in UTC, as "D:20260131235959+00'00'".
fn date_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (year, month, day) = civil_date(secs / 86400);
    let (h, m, s) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    format!("D:{year:04}{month:02}{day:02}{h:02}{m:02}{s:02}+00'00'")
}
/// Year, month and day, so many days after 1970-01-01.
fn civil_date(mut days: u64) -> (u64, u64, u64) {
    let leap = |y: u64| y % 4 == 0 && y % 100 != 0 || y % 400 == 0;
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for len in [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < len {
            break;
        }
        days -= len;
        month += 1;
    }
    (year, month, days + 1)
}

fn meta_data(opts: &ExportPdfOptions) -> String {
    let producer = literal("BelfrySCAD (openscad_cpp_evaluator)");
    let mut info = format!("<< /Producer {producer} /CreationDate {}", literal(&date_now()));
    for (key, value) in [
        ("Title", &opts.meta_title),
        ("Author", &opts.meta_author),
        ("Subject", &opts.meta_subject),
        ("Keywords", &opts.meta_keywords),
    ] {
        if !value.is_empty() {
            info += &format!(" /{key} {}", literal(value));
        }
    }
    info + " >>"
}

/// The objects numbered from 1, the first of them the catalog, then the table of where each is.
fn assemble(objects: &[Vec<u8>], trailer: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let table_at = out.len();
    out.extend(table.bytes());
    let size = objects.len() + 1;
    out.extend(format!("trailer\n<< /Size {size} /Root 1 0 R{trailer} >>\nstartxref\n{table_at}\n%%EOF\n").bytes());
    out
}

const MM: f64 = 72.0 / 25.4;
const MARGIN: f64 = 30.0;

/// In points, upright.
fn paper_size(paper: Paper) -> [f64; 2] {
    match paper {
        Paper::A6 => [298.0, 420.0],
        Paper::A5 => [420.0, 595.0],
        Paper::A4 => [595.0, 842.0],
        Paper::A3 => [842.0, 1190.0],
        Paper::Letter => [612.0, 792.0],
        Paper::Legal => [612.0, 1008.0],
        Paper::Tabloid => [792.0, 1224.0],
    }
}

/// Where the model's coordinates are on the page.
struct Layout {
    page: [f64; 2],
    middle: [f64; 2],
}
impl Layout {
    fn at(&self, axis: usize, mm: f64) -> f64 {
        self.page[axis] / 2.0 + (mm - self.middle[axis]) * MM
    }
    /// The position and n of each n * step mm of the model between the margins.
    fn multiples(&self, axis: usize, step: f64) -> impl Iterator<Item = (f64, f64)> + '_ {
        let reach = (self.page[axis] / 2.0 - MARGIN) / MM;
        let first = ((self.middle[axis] - reach) / step).ceil();
        let all = (0..=(2.0 * reach / step) as u32).map(move |i| first + f64::from(i));
        let placed = all.map(move |n| (self.at(axis, n * step), n));
        placed.filter(move |(pos, _)| (MARGIN..=self.page[axis] - MARGIN).contains(pos))
    }
}

fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("{} {} m {} {} l S\n", num(x0), num(y0), num(x1), num(y1))
}
fn text(points: u32, x: f64, y: f64, s: &str) -> String {
    format!("BT /F1 {points} Tf 1 0 0 1 {} {} Tm {} Tj ET\n", num(x), num(y), literal(s))
}
/// A colour that nobody knows is white.
fn color(name: &str) -> String {
    let [r, g, b, _] = parse_color(name).unwrap_or([1.0; 4]);
    format!("{} {} {}", num(r), num(g), num(b))
}

/// The drawing commands.
fn content(flat: &Flat, layout: &Layout, opts: &ExportPdfOptions) -> String {
    let [right, top] = layout.page.map(|size| size - MARGIN);
    let mut out = String::new();
    // The model comes last, so that no grid line hides a part of it.
    if opts.show_grid {
        let step = if opts.grid_size >= 1.0 { opts.grid_size.min(1e6) } else { 2.0 }; // NaN is 2 too
        let heavy = if step > 10.0 { step } else { 10.0 / step }.floor();
        let weight = |n: f64| if n % heavy == 0.0 { "0.36 w 0.4 G\n" } else { "0.24 w 0.6 G\n" };
        out.extend(layout.multiples(0, step).map(|(x, n)| weight(n).to_string() + &line(x, MARGIN, x, top)));
        out.extend(layout.multiples(1, step).map(|(y, n)| weight(n).to_string() + &line(MARGIN, y, right, y)));
    }
    out += "0.5 g\n";
    if opts.show_scale {
        out += "0.36 w 0.4 G\n";
        out += &line(MARGIN, MARGIN, MARGIN, top);
        out += &line(MARGIN, MARGIN, right, MARGIN);
        let end = MARGIN - 5.0 * MM;
        for (x, n) in layout.multiples(0, 10.0) {
            out += &line(x, MARGIN, x, end);
            if n % 2.0 == 0.0 {
                out += &text(6, x + 1.0, end + 2.0, &num(n * 10.0));
            }
        }
        for (y, n) in layout.multiples(1, 10.0) {
            out += &line(MARGIN, y, end, y);
            if n % 2.0 == 0.0 {
                out += &text(6, end, y + 3.0, &num(n * 10.0));
            }
        }
        if opts.show_scale_msg {
            let message = "To check the scale of a print, measure 100 mm along this ruler";
            out += &text(5, MARGIN + 1.0, MARGIN + 1.0, message);
        }
    }
    if opts.show_filename && !opts.design_filename.is_empty() {
        out += &text(10, MARGIN, top, &opts.design_filename);
    }

    out += "q\n";
    if opts.fill {
        out += &format!("{} rg\n", color(&opts.fill_color));
    }
    if opts.stroke {
        out += &format!("{} RG\n{} w\n", color(&opts.stroke_color), num(opts.stroke_width * MM));
    }
    for body in &flat.bodies {
        for contour in body {
            for (i, p) in contour.iter().enumerate() {
                let op = if i == 0 { "m" } else { "l" };
                out += &format!("{} {} {op}\n", num(layout.at(0, p.x)), num(layout.at(1, p.y)));
            }
            out += "h\n";
        }
        out += match (opts.fill, opts.stroke) {
            (true, true) => "B\n",
            (true, false) => "f\n",
            (false, true) => "S\n",
            (false, false) => "n\n",
        };
    }
    out + "Q\n"
}

/// The result is what to warn about.
pub fn write_pdf(path: &str, bodies: &[ColoredBody], opts: &ExportPdfOptions) -> Result<Vec<String>, String> {
    let flat = collect_flat(bodies)?;
    let (width, height) = (flat.max.x - flat.min.x, flat.max.y - flat.min.y);
    let mut page = paper_size(opts.paper);
    if opts.orientation == Orientation::Landscape || opts.orientation == Orientation::Auto && width > height {
        page.reverse();
    }
    let middle = [(flat.min.x + flat.max.x) / 2.0, (flat.min.y + flat.max.y) / 2.0];
    let content = content(&flat, &Layout { page, middle }, opts).into_bytes();
    let packed = zlib_compress(&content);
    let (filter, stream) =
        if packed.len() < content.len() { ("/Filter /FlateDecode ", packed) } else { ("", content) };
    let [w, h] = page.map(num);
    let mut objects: Vec<Vec<u8>> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] \
             /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
        )
        .into(),
        [format!("<< {filter}/Length {} >>\nstream\n", stream.len()).as_bytes(), &stream, b"\nendstream"].concat(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    if opts.add_meta_data {
        objects.push(meta_data(opts).into());
    }
    write_file(path, &assemble(&objects, if opts.add_meta_data { " /Info 6 0 R" } else { "" }))?;

    let [across, up] = page.map(|size| (size - 2.0 * MARGIN) / MM);
    if width <= across && height <= up {
        return Ok(vec![]);
    }
    Ok(vec![format!(
        "The model is {} x {} mm, larger than the printable area of {} x {} mm: it will run off the page. \
         Choose a larger paper size, turn the page or scale the model down.",
        g6(width), g6(height), g6(across), g6(up)
    )])
}
