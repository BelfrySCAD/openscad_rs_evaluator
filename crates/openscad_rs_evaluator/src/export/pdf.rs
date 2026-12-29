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

/// CLEAN-ROOM: to be written from the behaviour specification. The result is what to warn about.
pub fn write_pdf(_: &str, bodies: &[ColoredBody], _: &ExportPdfOptions) -> Result<Vec<String>, String> {
    collect_flat(bodies).map(|_| vec![])
}
