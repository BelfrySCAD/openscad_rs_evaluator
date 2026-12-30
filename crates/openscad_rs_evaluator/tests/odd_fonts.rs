//! Fonts with what few fonts have, made here byte by byte. A program of its own, since the search for
//! fonts reads the environment once.
#![allow(non_snake_case)]

use openscad_rs_evaluator::eval_context::EvalContext;
use openscad_rs_evaluator::evaluator::{EvalOptions, Evaluator};
use openscad_rs_evaluator::host::{list_fonts, Data};
use openscad_rs_parser::{build_scopes, get_ast_from_string};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

fn u16s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|v| (*v as u16).to_be_bytes()).collect()
}
fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_be_bytes()).collect()
}
type Table = (&'static [u8; 4], Vec<u8>);
fn sfnt(kind: &[u8; 4], tables: &[Table]) -> Vec<u8> {
    let mut out = [&kind[..], &u16s(&[tables.len() as i32, 0, 0, 0])].concat();
    let mut at = 12 + 16 * tables.len();
    for (tag, data) in tables {
        out.extend([&tag[..], &u32s(&[0, at as u32, data.len() as u32])].concat());
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

const GLYPHS: i32 = 5; // none, and A to D
const UNITS: i32 = 1000;

struct Font {
    family: &'static str,
    /// Ascent and descent in `hhea`, and in `OS/2` as the typographic ones and as those for Windows.
    heights: [[i32; 2]; 3],
    /// Advances and top bearings for vertical text; the last glyphs have only a bearing.
    vertical: bool,
    /// (platform, encoding, language) of the names.
    names: [i32; 3],
    /// Names before that one: (platform, encoding, language, ID) and the text.
    others: &'static [([i32; 4], &'static str)],
    /// `fsSelection` in `OS/2`.
    selection: i32,
    units: i32,
    /// How far the cubic glyphs are moved down.
    down: i32,
}
impl Font {
    fn tables(&self) -> Vec<Table> {
        let mut head = u16s(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, self.units]);
        head.extend([0; 16]);
        head.extend(u16s(&[0, -200, 800, 800, 0, 8, 2, 0, 0]));
        let mut hhea = u16s(&[1, 0, self.heights[0][0], self.heights[0][1], 0, 700]);
        hhea.resize(34, 0);
        hhea.extend(u16s(&[1]));
        let mut hmtx = u16s(&[700, 0]);
        hmtx.extend(u16s(&[0; GLYPHS as usize - 1]));
        let mut os2 = u16s(&[4, 500, 400, 5]);
        os2.resize(62, 0);
        os2.extend(u16s(&[self.selection, 65, 68]));
        os2.extend(u16s(&[self.heights[1][0], self.heights[1][1], 0, self.heights[2][0], self.heights[2][1]]));
        os2.resize(96, 0);
        let [platform, encoding, language] = self.names;
        let names = [self.others, &[([platform, encoding, language, 1], self.family)]].concat();
        let mut name = u16s(&[0, names.len() as i32, 6 + 12 * names.len() as i32]);
        let mut texts: Vec<u8> = vec![];
        for ([platform, encoding, language, id], text) in names {
            let text: Vec<u8> = match platform {
                1 => text.bytes().collect(),
                _ => text.bytes().flat_map(|b| [0, b]).collect(),
            };
            name.extend(u16s(&[platform, encoding, language, id, text.len() as i32, texts.len() as i32]));
            texts.extend(text);
        }
        name.extend(texts);
        // Format 4: A to D are the glyphs 1 to 4, and E one that is not there.
        let cmap = u16s(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0, 69, 0xFFFF, 0, 65, 0xFFFF, -64, 1, 0, 0]);
        let mut out = vec![
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"OS/2", os2),
            (b"name", name),
            (b"cmap", cmap),
            (b"name", vec![0; 6]), // a second one does not count
        ];
        if self.vertical {
            let mut vhea = u16s(&[1, 0, 500, -500, 0, 900]);
            vhea.resize(34, 0);
            vhea.extend(u16s(&[2]));
            out.extend([(b"vhea", vhea), (b"vmtx", u16s(&[900, 50, 800, 60, 70, 80, 90]))]);
        }
        out
    }
    /// No shapes, but these tables.
    fn without_shapes(&self, more: &[Table]) -> Vec<u8> {
        let mut tables = self.tables();
        tables.push((b"maxp", u16s(&[0, 0x5000, GLYPHS])));
        tables.extend_from_slice(more);
        sfnt(b"\0\x01\0\0", &tables)
    }
    /// Quadratic curves.
    fn truetype(&self) -> Vec<u8> {
        // A contour as (x, y, whether on the curve).
        let glyph = |points: &[(i32, i32, bool)]| {
            let mut out = u16s(&[1, 0, 0, 700, 800, points.len() as i32 - 1, 0]);
            out.extend(points.iter().map(|p| u8::from(p.2)));
            for of in [|p: &(i32, i32, bool)| p.0, |p: &(i32, i32, bool)| p.1] {
                let mut last = 0;
                out.extend(points.iter().flat_map(|p| u16s(&[of(p) - std::mem::replace(&mut last, of(p))])));
            }
            out.resize(out.len().next_multiple_of(4), 0);
            out
        };
        let glyphs = [
            vec![],
            glyph(&[(700, 0, false), (700, 700, true), (0, 700, true), (0, 0, true)]),
            glyph(&[(0, 0, false), (700, 0, false), (700, 700, false), (0, 700, false)]),
            glyph(&[(0, 0, true), (700, 0, true), (700, 800, false), (0, 800, true)]),
            vec![],
        ];
        let mut ends = vec![0];
        ends.extend(glyphs.iter().scan(0, |at, g| {
            *at += g.len() as u32;
            Some(*at)
        }));
        let mut maxp = u16s(&[1, 0, GLYPHS, 8, 2, 0, 0, 2]);
        maxp.resize(32, 0);
        let mut tables = self.tables();
        // Long offsets: byte 50 of the table says so.
        tables[0].1[51] = 1;
        tables.extend([(b"maxp", maxp), (b"loca", u32s(&ends)), (b"glyf", glyphs.concat())]);
        sfnt(b"\0\x01\0\0", &tables)
    }
    /// Cubic curves.
    fn cff(&self) -> Vec<u8> {
        let index = |items: &[Vec<u8>]| {
            let mut out = u16s(&[items.len() as i32]);
            if !items.is_empty() {
                out.push(2);
                let mut at = 1;
                out.extend(u16s(&[at]));
                for i in items {
                    at += i.len() as i32;
                    out.extend(u16s(&[at]));
                }
                out.extend(items.concat());
            }
            out
        };
        let glyph = |steps: &[(&[i32], u8)]| {
            let number = |n: &i32| [vec![28], u16s(&[*n])].concat();
            let mut out: Vec<u8> = steps.iter().flat_map(|(n, op)| [n.iter().flat_map(number).collect(), vec![*op]].concat()).collect();
            out.push(14); // the end
            out
        };
        const MOVE: u8 = 21;
        const LINE: u8 = 5;
        const CURVE: u8 = 8;
        let glyphs = [
            glyph(&[]),
            glyph(&[(&[0, -self.down], MOVE), (&[700, 0], LINE), (&[0, 400, -300, 700, -400, 700], CURVE)]),
            // All of it under the line, and its last curve ends where it began.
            glyph(&[(&[0, -100 - self.down], MOVE), (&[0, -300], LINE), (&[600, 0], LINE), (&[0, 200, -300, 300, -300, 0], CURVE)]),
            glyph(&[(&[0, 700 - self.down], MOVE), (&[700, 0], LINE), (&[0, -700], LINE)]),
            // Has points, but no width.
            glyph(&[(&[0, -self.down], MOVE), (&[0, 300], LINE), (&[0, 200], LINE)]),
        ];
        let (names, strings, routines) = (index(&[b"Odd".to_vec()]), index(&[]), index(&[]));
        let long = |n: usize| [vec![29], u32s(&[n as u32])].concat();
        let top = |at: usize| index(&[[long(at), vec![17], long(0), long(at), vec![18]].concat()]);
        let at = 4 + names.len() + top(0).len() + strings.len() + routines.len();
        let cff = [vec![1, 0, 4, 2], names, top(at), strings, routines, index(&glyphs)].concat();
        let mut tables = self.tables();
        tables.extend([(b"maxp", u16s(&[0, 0x5000, GLYPHS])), (b"CFF ", cff)]);
        sfnt(b"OTTO", &tables)
    }
}

fn write_fonts(dir: &Path) {
    let font = |family| Font {
        family,
        heights: [[800, -200], [700, -300], [900, 100]],
        vertical: false,
        names: [3, 1, 0x409],
        others: &[],
        selection: 64,
        units: UNITS,
        down: 0,
    };
    let save = |name: &str, data: Vec<u8>| std::fs::write(dir.join(name), data).unwrap();
    save("quad.ttf", font("Odd Quad").truetype());
    save("quadv.ttf", Font { vertical: true, ..font("Odd Quad V") }.truetype());
    save("typo.ttf", Font { heights: [[0, 0], [700, -300], [900, 100]], ..font("Odd Typo") }.truetype());
    save("win.ttf", Font { heights: [[0, 0], [0, 0], [900, 100]], ..font("Odd Win") }.truetype());
    save("mac.ttf", Font { names: [1, 0, 1], ..font("Odd Mac") }.truetype());
    save("cubic.otf", font("Odd Cubic").cff());
    save("cubicv.otf", Font { vertical: true, ..font("Odd Cubic V") }.cff());
    save("line.ttf", Font { heights: [[0, -200], [700, -300], [900, 100]], ..font("Odd Line") }.truetype());
    save("typoline.ttf", Font { heights: [[0, 0], [0, -300], [900, 100]], ..font("Odd Typo Line") }.truetype());
    // An English name comes before those in other languages, and one for the Mac does too.
    let others = &[([3, 1, 0x407, 1], "Odd German"), ([3, 1, 0x40C, 1], "Odd French")];
    save("english.ttf", Font { others, ..font("Odd English") }.truetype());
    save("roman.ttf", Font { others, names: [1, 0, 0], ..font("Odd Roman") }.truetype());
    // Name 21 is not for a family that says its others are as good.
    let others = &[([3, 1, 0x409, 21], "Odd 21")];
    save("name21.ttf", Font { others, ..font("Odd Not 21") }.truetype());
    save("wws.ttf", Font { others, selection: 64 | 256, ..font("Odd WWS") }.truetype());
    // A reaches up to the line, and the others stay under it.
    save("low.otf", Font { down: 1800, ..font("Odd Low") }.cff());
    // Glyphs with nothing in them.
    let places: Table = (b"loca", vec![0; 2 * (GLYPHS as usize + 1)]);
    save("empty.ttf", font("Odd Empty").without_shapes(&[places.clone()]));
    // No glyphs, or only pictures of them: of 10 pixels, by the list of the sizes.
    save("bare.ttf", font("Odd Bare").without_shapes(&[]));
    let mut sizes = u16s(&[2, 0, 0, 1]);
    sizes.resize(8 + 44, 0);
    sizes.extend([10, 10, 1, 1]);
    save("eblc.ttf", font("Odd Bitmaps").without_shapes(&[places.clone(), (b"EBLC", sizes.clone()), (b"EBDT", u16s(&[2, 0]))]));
    save("bloc.ttf", font("Odd Old Bitmaps").without_shapes(&[places, (b"bloc", sizes), (b"bdat", u16s(&[2, 0]))]));
    // None of these is a font.
    save("tiny.ttf", b"\0\x01\0\0".to_vec());
    save("units.ttf", Font { units: 5, ..font("Odd Units") }.truetype());
    save("junk.ttf", b"there is no font in here".to_vec());
    save("many.ttc", [&b"ttcf"[..], &u32s(&[0x10000, 9999, 0, 0, 0])].concat());
}

fn says(code: &str) -> Vec<String> {
    let log = Rc::new(RefCell::new(vec![]));
    let to = log.clone();
    let echo = Rc::new(move |line: &str| to.borrow_mut().push(line.to_string()));
    let ast = get_ast_from_string(code, false, "<string>").unwrap();
    let mut ev = Evaluator::new(EvalOptions { echo: Some(echo), ..Default::default() });
    ev.evaluate(&ast, &EvalContext::make_root(&build_scopes(&ast)), &Default::default(), true).unwrap();
    log.take()
}

// What is expected is what the C++ program says with the same files.
#[test]
fn OddFonts__AreReadAsInCpp() {
    let dir = std::env::temp_dir().join(format!("oscad_rs_fonts_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    write_fonts(&dir);
    // Before any other thread of this program is there to read it.
    std::env::set_var("OPENSCAD_FONT_PATH", &dir);
    let code = include_str!("odd_fonts.scad");
    #[cfg(unix)]
    let locked = {
        // What cannot be read is passed over.
        use std::os::unix::fs::{symlink, PermissionsExt};
        let locked = [dir.join("locked"), dir.join("locked.ttf")];
        std::fs::create_dir(&locked[0]).unwrap();
        std::fs::copy(dir.join("quad.ttf"), &locked[1]).unwrap();
        symlink(dir.join("nothing"), dir.join("nowhere.ttf")).unwrap();
        locked.iter().for_each(|p| std::fs::set_permissions(p, PermissionsExt::from_mode(0)).unwrap());
        locked
    };
    let said = says(code);
    let Data::List(fonts) = list_fonts() else { unreachable!() };
    let specs = fonts.iter().map(|f| match f {
        Data::Dict(font) => font.iter().find_map(|(k, v)| if let (true, Data::Str(s)) = (k == "spec", v) { Some(s.to_string()) } else { None }),
        _ => None,
    });
    let odd: Vec<String> = specs.flatten().filter(|s| s.starts_with("Odd Q")).collect();
    #[cfg(unix)]
    std::fs::set_permissions(&locked[0], std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    if let Some(keep) = std::env::var_os("ODD_FONTS_KEEP") {
        write_fonts(Path::new(&keep)); // to run C++ on them
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(said.join("\n") + "\n", include_str!("odd_fonts.txt"));
    assert_eq!(odd, ["Odd Quad", "Odd Quad V"]); // without a style to name
}
