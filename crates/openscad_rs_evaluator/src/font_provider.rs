//! The fonts text() draws with: twelve that are built in, and those of this computer.
//!
//! Everything here is in font units, and equals what FreeType and HarfBuzz give OpenSCAD.

use crate::font_match::{
    find_font_files, fontconfig_weight, fontconfig_width, match_face, parse_font_spec, FontFace,
};
use crate::geom::{Polygons, SimplePolygon, Vec2};
use harfrust::{Buffer, Direction, Feature, FontFuncs, Language, ShaperFont};
use skrifa::font::glyph::outline::{ControlBoundsSink, UnscaledOutlineSink};
use skrifa::raw::{tables::glyf::PointFlags, TableProvider};
use skrifa::{DrawMemory, Font, GlyphId as Gid, HintOptions, OutlineSource, ScalerFont};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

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

/// The size OpenSCAD measures glyphs at: 100000 / 64 points at 100 dpi, in 64ths of a pixel.
const INK_SIZE: i64 = 138889;
/// The path of a built-in face. Its index is its handle.
const BUILT_IN: &str = "<bundled>";
/// The first one is the default, and the fallback for a font that is not there.
const BUILT_IN_FONTS: [&[u8]; 12] = [
    include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
    include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
    include_bytes!("../fonts/LiberationSerif-Bold.ttf"),
    include_bytes!("../fonts/LiberationSerif-Italic.ttf"),
    include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf"),
    include_bytes!("../fonts/LiberationMono-Regular.ttf"),
    include_bytes!("../fonts/LiberationMono-Bold.ttf"),
    include_bytes!("../fonts/LiberationMono-Italic.ttf"),
    include_bytes!("../fonts/LiberationMono-BoldItalic.ttf"),
];

fn u16_at(t: &[u8], at: usize) -> u16 {
    t.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}
fn i16_at(t: &[u8], at: usize) -> i32 {
    u16_at(t, at) as i16 as i32
}
fn u32_at(t: &[u8], at: usize) -> u32 {
    (u16_at(t, at) as u32) << 16 | u16_at(t, at + 2) as u32
}

/// Reads tables one by one, so that a search of all fonts need not read whole files.
struct TableReader<'a, R> {
    file: &'a mut R,
    /// (tag, offset, length)
    tables: Vec<([u8; 4], u32, u32)>,
}
fn read_at(file: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0; len];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}
/// Where each face of a font file starts. None if it is no font.
fn face_offsets(file: &mut (impl Read + Seek)) -> Vec<u32> {
    let size = file.seek(SeekFrom::End(0)).unwrap_or(0);
    let Some(head) = read_at(file, 0, 12) else { return vec![] };
    match &head[..4] {
        b"ttcf" => {
            let count = u32_at(&head, 8);
            if count as u64 > size / 32 {
                return vec![];
            }
            let all = read_at(file, 12, count as usize * 4).unwrap_or_default();
            all.chunks(4).map(|c| u32_at(c, 0)).collect()
        }
        b"\0\x01\0\0" | b"\0\x02\0\0" | b"OTTO" | b"true" => vec![0],
        _ => vec![],
    }
}
impl<'a, R: Read + Seek> TableReader<'a, R> {
    fn new(file: &'a mut R, offset: u32) -> Option<Self> {
        let size = file.seek(SeekFrom::End(0)).ok()?;
        let count = u16_at(&read_at(file, offset as u64, 12)?, 4) as usize;
        let records = read_at(file, offset as u64 + 12, count * 16)?;
        let mut tables: Vec<([u8; 4], u32, u32)> = vec![];
        for r in records.chunks(16) {
            let (tag, at, len) = ([r[0], r[1], r[2], r[3]], u32_at(r, 8), u32_at(r, 12));
            // of two with one name the first counts, and one that ends after the file is no table
            if at as u64 + len as u64 <= size && !tables.iter().any(|t| t.0 == tag) {
                tables.push((tag, at, len));
            }
        }
        Some(TableReader { file, tables })
    }
    fn length(&self, tag: &[u8; 4]) -> u32 {
        self.tables.iter().find(|t| t.0 == *tag).map_or(0, |t| t.2)
    }
    fn has(&self, tag: &[u8; 4]) -> bool {
        self.length(tag) > 0
    }
    /// The table, if it has at least `least` bytes.
    fn get(&mut self, tag: &[u8; 4], least: usize) -> Option<Vec<u8>> {
        let &(_, at, len) = self.tables.iter().find(|t| t.0 == *tag)?;
        (len as usize >= least).then(|| read_at(self.file, at as u64, len as usize))?
    }
}

/// The name with this ID, in the ASCII that FreeType makes of it.
fn name(table: &[u8], id: u16) -> Option<String> {
    let text_at = u16_at(table, 4) as usize;
    let (mut unicode, mut roman, mut mac_english, mut windows) = (None, None, None, None);
    let mut english = false;
    for r in table.get(6..)?.chunks_exact(12).take(u16_at(table, 2) as usize) {
        let [platform, encoding, language, name, len, at] = [0, 2, 4, 6, 8, 10].map(|i| u16_at(r, i));
        let from = text_at + at as usize;
        let Some(text) = table.get(from..from + len as usize) else { continue };
        if name != id || len == 0 {
            continue;
        }
        match (platform, encoding) {
            (0 | 2, _) => unicode = Some(text),
            (1, _) if language == 0 => mac_english = Some(text),
            (1, 0) => roman = Some(text),
            (3, 0 | 1 | 10) if windows.is_none() || language & 0x3ff == 9 => {
                english = language & 0x3ff == 9;
                windows = Some(text);
            }
            _ => {}
        }
    }
    let mac = mac_english.or(roman);
    let ascii = |codes: &mut dyn Iterator<Item = u16>| -> String {
        codes.take_while(|&c| c != 0).map(|c| if (32..128).contains(&c) { c as u8 as char } else { '?' }).collect()
    };
    let wide = |text: &[u8]| ascii(&mut text.chunks_exact(2).map(|c| u16_at(c, 0)));
    match (windows, mac) {
        (Some(w), m) if m.is_none() || english => Some(wide(w)),
        (_, Some(m)) => Some(ascii(&mut m.iter().map(|&b| b as u16))),
        _ => unicode.map(wide),
    }
}

/// What the tables of a face say of it as a whole.
struct FaceInfo {
    metrics: FontMetrics,
    has_family: bool,
    face: FontFace,
    /// The height of a line of a font without vertical metrics.
    line_height: i32,
    /// As HarfBuzz has it: of `hhea`, though it be 0.
    shaper_ascent: i32,
    /// Without instructions of its own FreeType hints it by the shapes.
    has_instructions: bool,
    /// The vertical metrics, and how many glyphs have their own advance in them.
    vmtx: Option<(Vec<u8>, usize)>,
}
/// `None` for a face that FreeType does not open, or that has only bitmaps.
fn read_face(file: &mut (impl Read + Seek), offset: u32) -> Option<FaceInfo> {
    let mut t = TableReader::new(file, offset)?;
    let bitmaps = [b"sbix", b"CBLC", b"CBDT"].iter().any(|tag| t.has(tag));
    let outlines = [b"glyf", b"CFF ", b"CFF2"].iter().any(|tag| t.has(tag));
    // Glyphs without shapes are empty, but where they would be must be said.
    let empty = t.has(b"loca") && !t.has(b"EBLC") && !t.has(b"bloc");
    if bitmaps || !outlines && !empty {
        return None;
    }
    let head = t.get(b"head", 54)?;
    let units_per_em = u16_at(&head, 18);
    if !(16..=16384).contains(&units_per_em) {
        return None;
    }
    let hhea = t.get(b"hhea", 36)?;
    t.get(b"hmtx", 0)?;
    let vhea = t.get(b"vhea", 36);
    let vmtx = vhea.and_then(|v| Some((t.get(b"vmtx", 0)?, u16_at(&v, 34) as usize)));
    let os2 = t.get(b"OS/2", 78);
    // a short control program only turns hinting on or off
    let has_instructions = t.length(b"fpgm") > 0 || t.length(b"prep") > 7;
    let names = t.get(b"name", 6).unwrap_or_default();

    let selection = os2.as_ref().map_or(0, |o| u16_at(o, 62));
    let from_hhea = [4, 6, 8].map(|i| i16_at(&hhea, i));
    let typo = os2.as_ref().map(|o| [68, 70, 72].map(|i| i16_at(o, i)));
    let use_typo = selection & 128 != 0;
    let [ascent, descent, line_gap] = match (&os2, typo) {
        (Some(o), Some(typo)) => {
            if use_typo {
                typo
            } else if from_hhea[0] != 0 || from_hhea[1] != 0 {
                from_hhea
            } else if typo[0] != 0 || typo[1] != 0 {
                typo
            } else {
                [i16_at(o, 74), -i16_at(o, 76), 0]
            }
        }
        _ => from_hhea,
    };
    // 21 and 22 leave out all but weight, width and slope, 16 and 17 are the full family, 1 and 2
    // are for programs that know four styles only
    let first = |ids: &[u16]| ids.iter().find_map(|&id| name(&names, id));
    let wws = selection & 256 != 0;
    let family = first(if wws { &[16, 1] } else { &[21, 16, 1] });
    let style = first(if wws { &[17, 2] } else { &[22, 17, 2] }).unwrap_or_default();
    let (bold, italic) = match os2 {
        Some(_) if outlines => (selection & 32 != 0, selection & (512 | 1) != 0),
        _ => (u16_at(&head, 44) & 1 != 0, u16_at(&head, 44) & 2 != 0),
    };
    let weight = match os2.as_ref().map_or(0, |o| u16_at(o, 4)) {
        0 => if bold { 200.0 } else { 80.0 },
        w => fontconfig_weight(w as i32),
    };
    let has_family = family.is_some();
    let family = family.unwrap_or_default();
    let line = typo.unwrap_or(from_hhea);
    Some(FaceInfo {
        face: FontFace {
            family: family.clone(),
            weight,
            width: os2.as_ref().map_or(100.0, |o| fontconfig_width(u16_at(o, 6) as i32)),
            slant: match italic {
                true if style.to_ascii_lowercase().contains("oblique") => 110.0,
                true => 100.0,
                false => 0.0,
            },
            style: style.clone(),
            ..Default::default()
        },
        metrics: FontMetrics {
            units_per_em: units_per_em as f64,
            ascent: ascent as f64,
            descent: descent as f64,
            line_gap: line_gap as f64,
            y_max: i16_at(&head, 42) as f64,
            y_min: i16_at(&head, 38) as f64,
            family,
            style,
        },
        has_family,
        line_height: line[0] - line[1],
        shaper_ascent: if use_typo { line[0] } else { from_hhea[0] }.abs(),
        has_instructions,
        vmtx,
    })
}

/// The points of a glyph as the font has them, by contour.
#[derive(Default)]
struct Points(Vec<Vec<(i32, i32, PointFlags)>>);
impl UnscaledOutlineSink for Points {
    fn start_contour(&mut self) {
        self.0.push(vec![]);
    }
    fn point(&mut self, x: i32, y: i32, flags: PointFlags) {
        self.0.last_mut().expect("a contour was started").push((x, y, flags));
    }
    fn end_contour(&mut self) {}
}
/// [min x, min y, max x, max y]
fn point_box(points: impl Iterator<Item = (i32, i32)>) -> Option<[i32; 4]> {
    points.map(|(x, y)| [x, y, x, y]).reduce(|a, b| {
        [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
    })
}

struct OpenFace {
    font: Font,
    info: FaceInfo,
    /// Hinted, at INK_SIZE.
    scaler: OnceCell<ScalerFont>,
}
impl OpenFace {
    fn new(font: Font, info: FaceInfo) -> Rc<OpenFace> {
        Rc::new(OpenFace { font, info, scaler: OnceCell::new() })
    }
    fn points(&self, glyph: Gid) -> Option<Points> {
        let mut points = Points::default();
        let outlines = self.font.outline_glyphs();
        // In a font without shapes every glyph is an empty one.
        if outlines.source().is_some() {
            outlines.get(glyph)?.draw_unscaled(DrawMemory::Scratch, &mut points).ok()?;
        }
        Some(points)
    }
    fn is_cff(&self) -> bool {
        matches!(self.font.outline_glyphs().source(), Some(OutlineSource::Cff | OutlineSource::Cff2))
    }
    /// The box of the hinted glyph at INK_SIZE, in 64ths of a pixel.
    fn ink_box(&self, glyph: Gid) -> Option<[f64; 4]> {
        if self.is_cff() {
            // FreeType does not hint these at so large a size, but scales their whole font units
            let scale = ((INK_SIZE << 16) + self.info.metrics.units_per_em as i64 / 2)
                / self.info.metrics.units_per_em as i64;
            let scaled = |v: i32| {
                let v = v as i64 * scale;
                ((v.abs() + 0x8000) >> 16) as i32 * v.signum() as i32
            };
            let points = self.points(glyph)?;
            let all = points.0.iter().flatten().map(|p| (scaled(p.0), scaled(p.1)));
            return point_box(all).map(|b| b.map(f64::from));
        }
        let scaler = self.scaler.get_or_init(|| {
            let hints = if self.info.has_instructions { HintOptions::interpreter() } else { HintOptions::auto() };
            ScalerFont::hinted(self.font.clone(), INK_SIZE as f32 / 64.0, hints)
        });
        let mut sink = ControlBoundsSink::new();
        scaler.outline(glyph)?.draw(DrawMemory::Scratch, &mut sink).ok()?;
        let b = sink.bounding_box()?;
        Some([b.x_min, b.y_min, b.x_max, b.y_max].map(|v| v as f64 * 64.0))
    }
    /// (advance, top side bearing) of a font that has vertical metrics.
    fn own_vertical(&self, glyph: Gid) -> Option<(i32, i32)> {
        let (table, count) = self.info.vmtx.as_ref()?;
        let last = count.checked_sub(1)?;
        let glyph = glyph.to_u32() as usize;
        let bearing = if glyph <= last { glyph * 4 + 2 } else { count * 4 + (glyph - count) * 2 };
        Some((u16_at(table, glyph.min(last) * 4) as i32, i16_at(table, bearing)))
    }
}
/// The vertical metrics FreeType gives, which OpenSCAD shapes with. HarfBuzz has others for a font
/// without any.
///
/// HarfBuzz asks for origins in groups of 32 glyphs. If one of them is no glyph, as is left where a
/// ligature was made, or cannot be read, all of the group get the line's ascent for a top. So the text
/// is shaped once to see its glyphs, and once more if there are such groups.
struct Vertical<'a> {
    face: &'a OpenFace,
    /// The glyphs whose origin was asked for, in order.
    asked: RefCell<Vec<Gid>>,
    /// By group.
    plain: Vec<bool>,
}
const GROUP: usize = 32;
impl FontFuncs for Vertical<'_> {
    fn glyph_v_advance(&self, _: &ShaperFont, glyph: Gid) -> i32 {
        if glyph.to_u32() >= self.face.font.num_glyphs() {
            return 0;
        }
        // Without a table the height is the glyph's own, and one that cannot be read has none.
        let made_up = || self.face.points(glyph).map_or(0, |_| self.face.info.line_height);
        -self.face.own_vertical(glyph).map_or_else(made_up, |v| v.0)
    }
    fn glyph_v_origin(&self, font: &ShaperFont, glyph: Gid) -> (i32, i32) {
        let mut asked = self.asked.borrow_mut();
        let y = if self.plain.get(asked.len() / GROUP).is_some_and(|&p| p) {
            self.face.info.shaper_ascent
        } else {
            self.face.vertical_top(glyph)
        };
        asked.push(glyph);
        (font.default_glyph_h_advance(glyph) / 2, y)
    }
}
impl OpenFace {
    /// How far the origin for vertical text is above the baseline.
    fn vertical_top(&self, glyph: Gid) -> i32 {
        let points = self.points(glyph).unwrap_or_default();
        let all = points.0.iter().flatten().map(|p| (p.0, p.1));
        let [_, y_min, _, y_max] = point_box(all).unwrap_or_default();
        match self.own_vertical(glyph) {
            Some((_, bearing)) if self.is_cff() => y_max + bearing,
            // the top is what the glyph itself says it is, not that of its points
            Some((_, bearing)) => self.stated_top(glyph).unwrap_or(0) + bearing,
            None => {
                let mut height = y_max - y_min;
                if self.is_cff() && y_max != 0 {
                    height = if y_max > 0 { height - y_max } else { height.max(y_max) };
                }
                y_max + (self.info.line_height - height) / 2
            }
        }
    }
    fn stated_top(&self, glyph: Gid) -> Option<i32> {
        let tables = self.font.tables();
        let glyph = tables.loca(None).ok()?.get(glyph, &tables.glyf().ok()?)?.into_glyph()?;
        Some(glyph.y_max() as i32)
    }
}

/// Draws a contour as FreeType does, each curve in `segs` steps.
fn flatten(points: &[(i32, i32, PointFlags)], segs: usize) -> SimplePolygon {
    let at = |p: &(i32, i32, PointFlags)| (p.0, p.1);
    let middle = |a: (i32, i32), b: (i32, i32)| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    let v = |p: (i32, i32)| Vec2::new(p.0 as f64, p.1 as f64);
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return vec![] };
    let mut rest = points;
    let start = if !first.2.is_off_curve_quad() {
        rest = &points[1..];
        at(first)
    } else if last.2.is_on_curve() {
        rest = &points[..points.len() - 1];
        at(last)
    } else {
        middle(at(first), at(last))
    };
    let mut out = vec![v(start)];
    let mut pen = v(start);
    let steps = || (1..=segs).map(|i| i as f64 / segs as f64).map(|t| (t, 1.0 - t));
    let mut i = 0;
    // whether a curve has closed the contour
    let mut closed = false;
    while let Some(p) = rest.get(i) {
        if p.2.is_on_curve() {
            pen = v(at(p));
            out.push(pen);
            i += 1;
        } else if p.2.is_off_curve_quad() {
            let (p0, p1) = (pen, v(at(p)));
            // two controls in a row have a point of the curve between them
            let (to, used) = match rest.get(i + 1) {
                Some(n) if n.2.is_on_curve() => (at(n), 2),
                Some(n) => (middle(at(p), at(n)), 1),
                None => (start, 1),
            };
            let p2 = v(to);
            let on = |t: f64, u: f64, a: f64, b: f64, c: f64| u * u * a + 2.0 * u * t * b + t * t * c;
            out.extend(steps().map(|(t, u)| Vec2::new(on(t, u, p0.x, p1.x, p2.x), on(t, u, p0.y, p1.y, p2.y))));
            pen = p2;
            closed = i + 1 == rest.len();
            i += used;
        } else {
            let Some(next) = rest.get(i + 1) else { return vec![] };
            let (p0, p1, p2) = (pen, v(at(p)), v(at(next)));
            closed = i + 2 >= rest.len();
            let p3 = v(rest.get(i + 2).map_or(start, at));
            let on = |t: f64, u: f64, a: f64, b: f64, c: f64, d: f64| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            out.extend(steps().map(|(t, u)| {
                Vec2::new(on(t, u, p0.x, p1.x, p2.x, p3.x), on(t, u, p0.y, p1.y, p2.y, p3.y))
            }));
            pen = p3;
            i += 3;
        }
    }
    if !closed {
        out.push(v(start));
    }
    out
}

/// A handle's face, with the features its `font=` asked for.
#[derive(Clone)]
struct Handle {
    face: Rc<OpenFace>,
    features: Vec<Feature>,
}
#[derive(Default)]
struct Opened {
    /// By font handle.
    handles: Vec<Handle>,
    by_spec: HashMap<String, FontHandle>,
    /// Every face there is, once a font was named. The built-in ones are first, so that what they
    /// are chosen for does not depend on the computer.
    installed: Option<Rc<Vec<FontFace>>>,
}

/// The built-in fonts and those of this computer.
pub struct SystemFontProvider(RefCell<Opened>);
impl Default for SystemFontProvider {
    fn default() -> Self {
        let open = |data: &&'static [u8]| {
            let info = read_face(&mut Cursor::new(data), 0).expect("a built-in font");
            let font = Font::new(*data, 0).expect("a built-in font");
            Handle { face: OpenFace::new(font, info), features: vec![] }
        };
        let handles = BUILT_IN_FONTS.iter().map(open).collect();
        SystemFontProvider(RefCell::new(Opened { handles, ..Default::default() }))
    }
}

fn open_file(path: &Path, index: u32) -> Option<Rc<OpenFace>> {
    let mut data = std::fs::read(path).ok()?;
    let mut file = Cursor::new(&data);
    let offset = *face_offsets(&mut file).get(index as usize)?;
    let info = read_face(&mut file, offset)?;
    // Some fonts define more functions than they say. FreeType has room for 64 at least.
    let maxp = TableReader::new(&mut file, offset)?.tables.into_iter().find(|t| t.0 == *b"maxp");
    let functions = maxp.filter(|t| t.2 >= 32).map(|t| t.1 as usize + 20);
    if let Some(at) = functions.filter(|&at| u16_at(&data, at) < 64) {
        data[at..at + 2].copy_from_slice(&64u16.to_be_bytes());
    }
    Some(OpenFace::new(Font::new(data, index)?, info))
}

fn shape(funcs: &Vertical, text: &str, opts: &ShapeOptions, features: &[Feature]) -> Buffer {
    let mut buf = Buffer::new();
    buf.push_str(text);
    if !opts.direction.is_empty() {
        buf.set_direction(opts.direction.parse().unwrap_or(Direction::Invalid));
    }
    if !opts.script.is_empty() {
        buf.set_script(opts.script.parse().ok());
    }
    if !opts.language.is_empty() {
        buf.set_language(Language::new(&opts.language));
    }
    // only what is not set yet, from the text
    buf.guess_segment_properties();
    let font = ShaperFont::new(&funcs.face.font).with_font_funcs(Some(funcs));
    // It fails for a text without a direction, and that was just guessed.
    let _ = harfrust::shape(&font, &mut buf, harfrust::ShapeOptions::new().features(features));
    buf
}

impl SystemFontProvider {
    fn installed(&self) -> Rc<Vec<FontFace>> {
        let mut opened = self.0.borrow_mut();
        if let Some(all) = &opened.installed {
            return all.clone();
        }
        let built_in = opened.handles.iter().take(BUILT_IN_FONTS.len()).enumerate();
        let mut all: Vec<FontFace> = built_in
            .map(|(i, h)| FontFace { path: BUILT_IN.into(), face_index: i as u32, ..h.face.info.face.clone() })
            .collect();
        for path in find_font_files() {
            let Ok(mut file) = std::fs::File::open(&path) else { continue };
            for (i, offset) in face_offsets(&mut file).into_iter().enumerate() {
                if let Some(info) = read_face(&mut file, offset).filter(|f| f.has_family) {
                    all.push(FontFace { path: path.clone(), face_index: i as u32, ..info.face });
                }
            }
        }
        opened.installed.insert(Rc::new(all)).clone()
    }

    /// Every family and style once, sorted.
    pub fn list_fonts(&self) -> Vec<FontFace> {
        let mut all = (*self.installed()).clone();
        all.sort_by(|a, b| (&a.family, &a.style).cmp(&(&b.family, &b.style)));
        all.dedup_by(|a, b| a.family == b.family && a.style == b.style);
        all
    }

    fn handle(&self, font: FontHandle) -> Handle {
        let handles = &self.0.borrow().handles;
        handles.get(font as usize).unwrap_or(&handles[0]).clone()
    }
}

impl FontProvider for SystemFontProvider {
    fn resolve_font(&self, spec: &str) -> FontHandle {
        let mut parsed = parse_font_spec(spec);
        let default_family = || vec![self.handle(0).face.info.metrics.family.clone()];
        let plain = parsed.styles.is_empty()
            && parsed.weights.is_empty()
            && parsed.slants.is_empty()
            && parsed.widths.is_empty()
            && parsed.features.is_empty();
        if parsed.families.is_empty() {
            if plain {
                return 0;
            }
            parsed.families = default_family();
        }
        if let Some(&known) = self.0.borrow().by_spec.get(spec) {
            return known;
        }
        let installed = self.installed();
        let mut hit = match_face(&parsed, &installed);
        if hit.is_none() && !plain {
            // no such family: the default one, in the style that was asked for
            parsed.families = default_family();
            hit = match_face(&parsed, &installed);
        }
        let mut font = 0;
        let mut opened = self.0.borrow_mut();
        if let Some(f) = hit {
            if f.path == Path::new(BUILT_IN) {
                font = f.face_index as FontHandle;
            } else if let Some(face) = open_file(&f.path, f.face_index) {
                font = opened.handles.len() as FontHandle;
                opened.handles.push(Handle { face, features: vec![] });
            }
        }
        let features: Vec<Feature> = parsed.features.iter().filter_map(|f| f.parse().ok()).collect();
        if !features.is_empty() {
            let face = opened.handles[font as usize].face.clone();
            font = opened.handles.len() as FontHandle;
            opened.handles.push(Handle { face, features });
        }
        opened.by_spec.insert(spec.to_string(), font);
        font
    }

    fn metrics(&self, font: FontHandle) -> FontMetrics {
        self.handle(font).face.info.metrics.clone()
    }

    fn shape_text(&self, font: FontHandle, text: &str, opts: &ShapeOptions) -> Vec<ShapedGlyph> {
        let Handle { face, features } = self.handle(font);
        let mut vertical = Vertical { face: &face, asked: RefCell::default(), plain: vec![] };
        let mut buf = shape(&vertical, text, opts, &features);
        let groups = vertical.asked.take();
        vertical.plain = groups.chunks(GROUP).map(|g| g.iter().any(|g| face.points(*g).is_none())).collect();
        if vertical.plain.contains(&true) {
            buf = shape(&vertical, text, opts, &features);
        }
        let glyphs = buf.glyph_infos().iter().zip(buf.glyph_positions());
        glyphs
            .map(|(info, pos)| ShapedGlyph {
                glyph: info.glyph_id,
                x_offset: pos.x_offset as f64,
                y_offset: pos.y_offset as f64,
                x_advance: pos.x_advance as f64,
                y_advance: pos.y_advance as f64,
            })
            .collect()
    }

    fn glyph_ink_bounds(&self, font: FontHandle, glyph: GlyphId) -> Option<[f64; 4]> {
        let face = self.handle(font).face;
        let [x0, y0, x1, y1] = face.ink_box(Gid::new(glyph))?;
        // grown to whole pixels
        let b = [(x0 / 64.0).floor(), (y0 / 64.0).floor(), (x1 / 64.0).ceil(), (y1 / 64.0).ceil()];
        if b[2] <= b[0] || b[3] <= b[1] {
            return None;
        }
        let to_font_units = face.info.metrics.units_per_em * 0.72 / 100000.0;
        Some(b.map(|v| v * 64.0 * to_font_units))
    }

    fn glyph_outline(&self, font: FontHandle, glyph: GlyphId, segs_per_curve: usize) -> Polygons {
        let points = self.handle(font).face.points(Gid::new(glyph)).unwrap_or_default();
        let contours = points.0.iter().map(|c| flatten(c, segs_per_curve.max(1)));
        contours.filter(|c| c.len() >= 3).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_cannot_be_read_is_passed_over() {
        // The first ends after the table, the second is empty.
        let records = [[3, 1, 0x409, 1, 4, 99], [3, 1, 0x409, 1, 0, 0], [3, 1, 0x409, 1, 4, 0]];
        let mut table: Vec<u16> = vec![0, 3, 6 + 12 * 3];
        table.extend(records.concat());
        table.extend(['A' as u16, 'é' as u16]);
        let table: Vec<u8> = table.into_iter().flat_map(u16::to_be_bytes).collect();
        assert_eq!(name(&table, 1).as_deref(), Some("A?"));
        assert_eq!(name(&table, 2), None);
    }
    #[test]
    fn a_contour_that_is_not_whole_is_not_drawn() {
        assert!(flatten(&[], 4).is_empty());
        let on = (0, 0, PointFlags::on_curve());
        assert!(flatten(&[on, (5, 5, PointFlags::off_curve_cubic())], 4).is_empty());
    }
}
