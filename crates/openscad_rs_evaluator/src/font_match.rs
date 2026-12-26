//! Which installed font a `font=` means, chosen as fontconfig chooses it.

use std::path::{Path, PathBuf};

/// A `font=`: families, then properties, as in `"Helvetica,Arial:style=Bold:weight=200"`.
///
/// A property given more than once is a list of candidates: the face nearest any of them wins, and
/// the earlier one wins a tie.
#[derive(Clone, Debug)]
pub struct FontSpec {
    pub families: Vec<String>,
    pub styles: Vec<String>,
    pub weights: Vec<f64>,
    pub slants: Vec<f64>,
    pub widths: Vec<f64>,
    /// As HarfBuzz writes them: `-liga`, `+smcp`.
    pub features: Vec<String>,
    /// Not so for an unknown property, or a weight or width that is neither a number nor a name.
    /// OpenSCAD then draws nothing.
    pub valid: bool,
}

/// One face of a font file. Weight, slant and width are on fontconfig's scales.
#[derive(Clone, Debug)]
pub struct FontFace {
    pub path: PathBuf,
    pub face_index: u32,
    pub family: String,
    pub style: String,
    /// 80 is regular, 200 bold.
    pub weight: f64,
    /// 0 is roman, 100 italic, 110 oblique.
    pub slant: f64,
    /// 75 is condensed, 100 normal.
    pub width: f64,
}
impl Default for FontFace {
    fn default() -> Self {
        FontFace {
            path: PathBuf::new(),
            face_index: 0,
            family: String::new(),
            style: String::new(),
            weight: 80.0,
            slant: 0.0,
            width: 100.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Prop {
    Weight,
    Slant,
    Width,
    Spacing,
}
use Prop::*;

/// In fontconfig's own order: a word alone is the first of its name, so "normal" is a weight.
const CONSTANTS: &[(&str, Prop, f64)] = &[
    ("thin", Weight, 0.0),
    ("extralight", Weight, 40.0),
    ("ultralight", Weight, 40.0),
    ("light", Weight, 50.0),
    ("demilight", Weight, 55.0),
    ("semilight", Weight, 55.0),
    ("book", Weight, 75.0),
    ("regular", Weight, 80.0),
    ("normal", Weight, 80.0),
    ("medium", Weight, 100.0),
    ("demibold", Weight, 180.0),
    ("semibold", Weight, 180.0),
    ("bold", Weight, 200.0),
    ("extrabold", Weight, 205.0),
    ("ultrabold", Weight, 205.0),
    ("black", Weight, 210.0),
    ("heavy", Weight, 210.0),
    ("roman", Slant, 0.0),
    ("italic", Slant, 100.0),
    ("oblique", Slant, 110.0),
    ("ultracondensed", Width, 50.0),
    ("extracondensed", Width, 63.0),
    ("condensed", Width, 75.0),
    ("semicondensed", Width, 87.0),
    ("normal", Width, 100.0),
    ("semiexpanded", Width, 113.0),
    ("expanded", Width, 125.0),
    ("extraexpanded", Width, 150.0),
    ("ultraexpanded", Width, 200.0),
    ("proportional", Spacing, 0.0),
    ("dual", Spacing, 90.0),
    ("mono", Spacing, 100.0),
    ("charcell", Spacing, 110.0),
];

/// The properties fontconfig knows. Upper or lower case matters.
const PROPERTIES: &[&str] = &[
    "family", "familylang", "style", "stylelang", "fullname", "fullnamelang", "slant", "weight", "width", "size",
    "aspect", "pixelsize", "spacing", "foundry", "antialias", "hintstyle", "hinting", "verticallayout", "autohint",
    "globaladvance", "file", "index", "ftface", "rasterizer", "outline", "scalable", "dpi", "rgba", "scale",
    "minspace", "charwidth", "charheight", "matrix", "charset", "lang", "fontversion", "capability", "fontformat",
    "embolden", "embeddedbitmap", "decorative", "lcdfilter", "namelang", "fontfeatures", "prgname", "hash",
    "postscriptname", "color", "symbol", "fontvariations", "variable", "fonthashint", "order", "desktop",
    "namedinstance", "fontwrapper",
];

fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t'])
}

/// The constant of this name, of any property when `prop` is `None`.
fn constant(name: &str, prop: Option<Prop>) -> Option<(Prop, f64)> {
    let mut all = CONSTANTS.iter();
    all.find(|c| c.0.eq_ignore_ascii_case(name) && prop.is_none_or(|p| p == c.1)).map(|c| (c.1, c.2))
}

/// The whole number `s` starts with, 0 without one.
fn leading_int(s: &str) -> f64 {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(d) => (-1.0, d),
        None => (1.0, s.strip_prefix('+').unwrap_or(s)),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().map_or(0.0, |n: f64| sign * n)
}
fn number(s: &str) -> Option<f64> {
    let hex = s.strip_prefix("0x").or(s.strip_prefix("0X"));
    s.parse().ok().or_else(|| u64::from_str_radix(hex?, 16).ok().map(|n| n as f64))
}

pub fn parse_font_spec(spec: &str) -> FontSpec {
    let mut parts = spec.split(':');
    let families = parts.next().unwrap_or_default().split(',').map(trim);
    let mut out = FontSpec {
        families: families.filter(|f| !f.is_empty()).map(str::to_string).collect(),
        styles: vec![],
        weights: vec![],
        slants: vec![],
        widths: vec![],
        features: vec![],
        valid: true,
    };
    let mut mono = false;
    let mut have_features = false;
    for part in parts.map(trim).filter(|p| !p.is_empty()) {
        let found = match part.split_once('=').map(|(n, v)| (trim(n), trim(v))) {
            // any other word is ignored
            None => constant(part, None),
            Some((name, value)) if name.is_empty() || value.is_empty() => None,
            Some(("style", value)) => {
                out.styles.push(value.to_string());
                None
            }
            Some((name @ ("weight" | "width"), value)) => {
                let (prop, normal) = if name == "weight" { (Weight, 80.0) } else { (Width, 100.0) };
                // a range is accepted but not matched
                let range = value.starts_with('[').then_some((prop, normal));
                let v = constant(value, Some(prop)).or(number(value).map(|v| (prop, v))).or(range);
                out.valid &= v.is_some();
                v
            }
            Some((name @ ("slant" | "spacing"), value)) => {
                let prop = if name == "slant" { Slant } else { Spacing };
                constant(value, Some(prop)).or(Some((prop, leading_int(value))))
            }
            Some(("fontfeatures", value)) => {
                // OpenSCAD reads only the first value, and a ',' starts another one
                if !std::mem::replace(&mut have_features, true) {
                    let first = value.split(',').next().unwrap_or_default().split(';').map(trim);
                    out.features = first.filter(|f| !f.is_empty()).map(str::to_string).collect();
                }
                None
            }
            Some((name, _)) => {
                out.valid &= PROPERTIES.contains(&name);
                None
            }
        };
        match found {
            Some((Weight, v)) => out.weights.push(v),
            Some((Slant, v)) => out.slants.push(v),
            Some((Width, v)) => out.widths.push(v),
            Some((Spacing, v)) => mono |= v == 100.0,
            None => {}
        }
    }
    if mono {
        // it beats a named family, as in OpenSCAD
        out.families.insert(0, "monospace".into());
    }
    out
}

/// fontconfig's weight for an OpenType usWeightClass.
pub fn fontconfig_weight(open_type: i32) -> f64 {
    const MAP: [(f64, f64); 12] = [
        (100.0, 0.0),
        (200.0, 40.0),
        (300.0, 50.0),
        (350.0, 55.0),
        (380.0, 75.0),
        (400.0, 80.0),
        (500.0, 100.0),
        (600.0, 180.0),
        (700.0, 200.0),
        (800.0, 205.0),
        (900.0, 210.0),
        (1000.0, 215.0),
    ];
    let x = open_type as f64;
    if x <= 100.0 {
        return 0.0;
    }
    let Some(i) = MAP.iter().position(|p| x <= p.0) else { return 215.0 };
    let ((x0, y0), (x1, y1)) = (MAP[i - 1], MAP[i]);
    y0 + (x - x0) / (x1 - x0) * (y1 - y0)
}

/// fontconfig's width for an OpenType usWidthClass, 1 to 9.
pub fn fontconfig_width(open_type: i32) -> f64 {
    match open_type {
        1 => 50.0,
        2 => 63.0,
        3 => 75.0,
        4 => 87.0,
        6 => 113.0,
        7 => 125.0,
        8 => 150.0,
        9 => 200.0,
        _ => 100.0,
    }
}

/// The fonts a general name such as "sans-serif" can mean, none for any other name.
pub fn expand_generic_family(family: &str) -> &'static [&'static str] {
    match family.to_ascii_lowercase().as_str() {
        "sans-serif" | "sans" | "helvetica" | "arial" => {
            &["Liberation Sans", "DejaVu Sans", "Arial", "Helvetica", "Helvetica Neue", "Segoe UI"]
        }
        "serif" | "times" | "times new roman" => {
            &["Liberation Serif", "DejaVu Serif", "Times New Roman", "Times", "Georgia"]
        }
        "monospace" | "mono" | "courier" | "courier new" => {
            &["Liberation Mono", "DejaVu Sans Mono", "Courier New", "Menlo", "Consolas"]
        }
        _ => &[],
    }
}

/// The font directories that exist, those of OPENSCAD_FONT_PATH last.
pub fn system_font_dirs() -> Vec<PathBuf> {
    let env = |name| std::env::var_os(name).map(PathBuf::from);
    #[cfg(not(windows))]
    let home = env("HOME").or_else(|| env("USERPROFILE")).filter(|h| !h.as_os_str().is_empty());
    let mut dirs: Vec<PathBuf> = vec![];
    #[cfg(target_os = "macos")]
    {
        dirs.push("/System/Library/Fonts".into());
        dirs.push("/System/Library/Fonts/Supplemental".into());
        dirs.push("/Library/Fonts".into());
        dirs.push("/Network/Library/Fonts".into());
        dirs.extend(home.map(|h| h.join("Library/Fonts")));
    }
    #[cfg(windows)]
    {
        dirs.push(env("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()).join("Fonts"));
        let local = env("LOCALAPPDATA").filter(|p| !p.as_os_str().is_empty());
        dirs.extend(local.map(|p| p.join("Microsoft\\Windows\\Fonts")));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        dirs.push("/usr/share/fonts".into());
        dirs.push("/usr/local/share/fonts".into());
        // where Flatpak shows the fonts of the host
        dirs.push("/run/host/fonts".into());
        dirs.extend(home.iter().flat_map(|h| [h.join(".fonts"), h.join(".local/share/fonts")]));
    }
    if let Some(more) = env("OPENSCAD_FONT_PATH") {
        const SEPARATOR: char = if cfg!(windows) { ';' } else { ':' };
        dirs.extend(more.to_string_lossy().split(SEPARATOR).map(|p| PathBuf::from(trim(p))));
    }
    dirs.retain(|d| d.is_dir());
    dirs
}

fn add_font_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
        // a link to a directory is not followed, so this ends
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            add_font_files(&path, out);
        } else if ["ttf", "otf", "ttc", "otc"].iter().any(|x| ext == *x) && path.is_file() {
            out.push(path);
        }
    }
}
/// Every font file under those directories. What cannot be read is passed over.
pub fn find_font_files() -> Vec<PathBuf> {
    let mut out = vec![];
    system_font_dirs().iter().for_each(|d| add_font_files(d, &mut out));
    out
}

/// The face `spec` means, `None` if none of its families is there.
///
/// In a family, a `style=` that a face has wins, then one that a face's style contains. Else the
/// face nearest in slant, then weight, then width. Without any of them, "Regular" or the first.
pub fn match_face<'a>(spec: &FontSpec, faces: &'a [FontFace]) -> Option<&'a FontFace> {
    let nearest = |values: &[f64], default: f64, have: f64| {
        let near = values.iter().enumerate().map(|(j, v)| ((have - v).abs(), j));
        near.reduce(|a, b| if b < a { b } else { a }).unwrap_or(((have - default).abs(), 0))
    };
    let named = |f: &'a FontFace, name: &str| f.family.eq_ignore_ascii_case(name);
    for given in &spec.families {
        for want in std::iter::once(given.as_str()).chain(expand_generic_family(given).iter().copied()) {
            let family: Vec<&FontFace> = faces.iter().filter(|f| named(f, want)).collect();
            let Some(first) = family.first() else { continue };
            let with_style = |st: &str| family.iter().find(|f| f.style.eq_ignore_ascii_case(st));
            let containing = |st: &str| {
                let st = st.to_ascii_lowercase();
                family.iter().find(|f| f.style.to_ascii_lowercase().contains(&st))
            };
            let mut styles = spec.styles.iter();
            let exact = styles.clone().find_map(|s| with_style(s));
            if let Some(f) = exact.or_else(|| styles.find_map(|s| containing(s))) {
                return Some(f);
            }
            if spec.weights.is_empty() && spec.slants.is_empty() && spec.widths.is_empty() {
                return with_style("regular").or(Some(first)).copied();
            }
            // a tie goes to the more slanted, heavier or wider face
            let key = |f: &FontFace| {
                (
                    (nearest(&spec.slants, 0.0, f.slant), -f.slant),
                    (nearest(&spec.weights, 80.0, f.weight), -f.weight),
                    (nearest(&spec.widths, 100.0, f.width), -f.width),
                )
            };
            return family.iter().copied().reduce(|a, b| if key(b) < key(a) { b } else { a });
        }
    }
    None
}
