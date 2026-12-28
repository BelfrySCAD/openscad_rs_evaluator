//! PDF 1.4 of a flat model, at its true size in the middle of a page, with a ruler to check the print by.

use super::flat::{collect_flat, Flat};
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
impl Paper {
    /// Width and height in points.
    fn size(self) -> (f64, f64) {
        match self {
            Paper::A6 => (298.0, 420.0),
            Paper::A5 => (420.0, 595.0),
            Paper::A4 => (595.0, 842.0),
            Paper::A3 => (842.0, 1190.0),
            Paper::Letter => (612.0, 792.0),
            Paper::Legal => (612.0, 1008.0),
            Paper::Tabloid => (792.0, 1224.0),
        }
    }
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

const PT_PER_MM: f64 = 72.0 / 25.4;
/// Round the page, in points. The ruler is drawn on it.
const MARGIN: f64 = 30.0;
const TICK: f64 = 5.0 * PT_PER_MM;
const TICK_STEP_MM: i64 = 10;
// OpenSCAD draws in black you can see through; on white paper these greys look the same.
const AXIS_GREY: f64 = 0.4;
const GRID_GREY: f64 = 0.6;
const TEXT_GREY: f64 = 0.52;

/// PDF has no exponents.
fn num(v: f64) -> String {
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
fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("{} {} m {} {} l S\n", num(x0), num(y0), num(x1), num(y1))
}
fn text_at(x: f64, y: f64, size: f64, text: &str) -> String {
    format!("BT /F1 {} Tf 1 0 0 1 {} {} Tm {} Tj ET\n", num(size), num(x), num(y), literal(text))
}
/// A colour that nobody knows is white.
fn color(name: &str) -> String {
    let [r, g, b, _] = parse_color(name).unwrap_or([1.0; 4]);
    format!("{} {} {}", num(r), num(g), num(b))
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

/// One direction of the page. Both PDF and the model have y going up.
struct Axis {
    offset: f64,
    /// The margins, in points.
    from: f64,
    to: f64,
}
impl Axis {
    fn new(page: f64, min: f64, max: f64) -> Axis {
        Axis { offset: page / 2.0 - (min + max) / 2.0 * PT_PER_MM, from: MARGIN, to: page - MARGIN }
    }
    fn pt(&self, mm: f64) -> f64 {
        mm * PT_PER_MM + self.offset
    }
    /// The multiples of `step` millimetres that lie between the margins.
    fn steps(&self, step: f64) -> std::ops::RangeInclusive<i64> {
        let mm = |pt: f64| (pt - self.offset) / PT_PER_MM;
        (mm(self.from) / step).ceil() as i64..=(mm(self.to) / step).floor() as i64
    }
}

fn drawing(flat: &Flat, x: &Axis, y: &Axis, opts: &ExportPdfOptions) -> String {
    let mut out = String::new();
    for polygons in &flat.bodies {
        let mut outline = String::new();
        for contour in polygons.iter().filter(|c| !c.is_empty()) {
            for (i, p) in contour.iter().enumerate() {
                let step = if i == 0 { "m" } else { "l" };
                outline += &format!("{} {} {step}\n", num(x.pt(p.x)), num(y.pt(p.y)));
            }
            outline += "h\n";
        }
        if outline.is_empty() {
            continue;
        }
        out += "q\n";
        if opts.fill {
            out += &format!("{} rg\n", color(&opts.fill_color));
        }
        if opts.stroke {
            out += &format!("{} RG\n{} w\n", color(&opts.stroke_color), num(opts.stroke_width * PT_PER_MM));
        }
        out += &outline;
        out += match (opts.fill, opts.stroke) {
            (true, true) => "B\n",
            (true, false) => "f\n",
            (false, true) => "S\n",
            (false, false) => "n\n",
        };
        out += "Q\n";
    }
    out
}
/// Two axes with a tick each 10 mm of the model, so its origin is at the 0. Labels go to `texts`.
fn ruler(x: &Axis, y: &Axis, texts: &mut String) -> String {
    let mut out = format!("{} G\n0.36 w\n", num(AXIS_GREY));
    out += &line(x.from, y.from, x.from, y.to);
    out += &line(x.from, y.from, x.to, y.from);
    for i in x.steps(TICK_STEP_MM as f64) {
        let at = x.pt((i * TICK_STEP_MM) as f64);
        out += &line(at, y.from, at, y.from - TICK);
        if i % 2 == 0 {
            *texts += &text_at(at + 1.0, y.from - TICK + 2.0, 6.0, &(i * TICK_STEP_MM).to_string());
        }
    }
    for i in y.steps(TICK_STEP_MM as f64) {
        let at = y.pt((i * TICK_STEP_MM) as f64);
        out += &line(x.from, at, x.from - TICK, at);
        if i % 2 == 0 {
            *texts += &text_at(x.from - TICK, at + 3.0, 6.0, &(i * TICK_STEP_MM).to_string());
        }
    }
    out
}
fn grid(x: &Axis, y: &Axis, size: f64) -> String {
    let size = if size >= 1.0 { size } else { 2.0 }; // also for a NaN
    // Which lines are heavy: up to 10 mm, one each 10 mm or so; above, each `size`-th.
    let major = (if size > 10.0 { size } else { 10.0 / size }) as i64;
    let pen = |i: i64| {
        let heavy = major > 0 && i % major == 0;
        let (grey, width) = if heavy { (AXIS_GREY, "0.36") } else { (GRID_GREY, "0.24") };
        format!("{} G\n{width} w\n", num(grey))
    };
    let mut out = String::new();
    for i in x.steps(size) {
        let at = x.pt(i as f64 * size);
        out += &(pen(i) + &line(at, y.from, at, y.to));
    }
    for i in y.steps(size) {
        let at = y.pt(i as f64 * size);
        out += &(pen(i) + &line(x.from, at, x.to, at));
    }
    out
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

/// The result is what to warn about.
pub fn write_pdf(path: &str, bodies: &[ColoredBody], opts: &ExportPdfOptions) -> Result<Vec<String>, String> {
    let flat = collect_flat(bodies)?;
    let (width, height) = ((flat.max.x - flat.min.x) * PT_PER_MM, (flat.max.y - flat.min.y) * PT_PER_MM);
    let landscape = match opts.orientation {
        Orientation::Portrait => false,
        Orientation::Landscape => true,
        Orientation::Auto => width > height,
    };
    let (short, long) = opts.paper.size();
    let (page_width, page_height) = if landscape { (long, short) } else { (short, long) };
    let mut warnings = vec![];
    if width > page_width - 2.0 * MARGIN || height > page_height - 2.0 * MARGIN {
        warnings.push(
            "geometry is larger than the printable area of the selected paper size; it is drawn anyway and will run \
             off the page."
                .into(),
        );
    }
    let x = Axis::new(page_width, flat.min.x, flat.max.x);
    let y = Axis::new(page_height, flat.min.y, flat.max.y);

    let mut content = drawing(&flat, &x, &y, opts);
    let mut texts = String::new();
    if opts.show_scale {
        content += "q\n";
        content += &ruler(&x, &y, &mut texts);
        if opts.show_grid {
            content += &grid(&x, &y, opts.grid_size);
        }
        content += "Q\n";
        if opts.show_scale_msg {
            let message = "Scale is to calibrate actual printed dimension. Check both X and Y. Measure between tick 0 \
                           and last tick";
            texts += &text_at(x.from + 1.0, y.from + 2.0, 5.0, message);
        }
    }
    if opts.show_filename && !opts.design_filename.is_empty() {
        texts += &text_at(x.from, y.from - TICK - 10.0, 10.0, &opts.design_filename);
    }
    if !texts.is_empty() {
        content += &format!("q\n{} g\n{texts}Q\n", num(TEXT_GREY));
    }

    let packed = Some(zlib_compress(content.as_bytes())).filter(|z| z.len() < content.len());
    let filter = if packed.is_some() { " /Filter /FlateDecode" } else { "" };
    let stream = packed.unwrap_or(content.into_bytes());
    let head = format!("<< /Length {}{filter} >>\nstream\n", stream.len());
    let page = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        num(page_width),
        num(page_height)
    );
    let mut objects: Vec<Vec<u8>> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        page.into(),
        [head.as_bytes(), &stream, b"\nendstream"].concat(),
        // One of the fonts that every reader has.
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    let mut trailer = String::new();
    if opts.add_meta_data {
        objects.push(meta_data(opts).into());
        trailer = format!(" /Info {} 0 R", objects.len());
    }
    write_file(path, &assemble(&objects, &trailer))?;
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_numbers() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(11016), (2000, 2, 29));
        assert_eq!(civil_date(20818), (2026, 12, 31));
        assert_eq!(civil_date(20819), (2027, 1, 1));
        assert_eq!(num(-0.00001), "0");
        assert_eq!(num(100.0), "100");
        assert_eq!(num(1.0 / 3.0), "0.3333");
    }
    #[test]
    #[allow(non_snake_case)]
    fn BcovColors__ExportColorsFallBackToWhite() {
        assert_eq!(color("nosuch"), "1 1 1");
        assert_eq!(color("#f00"), "1 0 0");
    }
}
