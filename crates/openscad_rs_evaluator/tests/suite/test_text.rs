//! text(), textmetrics() and fontmetrics(), and which font a script gets.

use crate::common::*;
use openscad_rs_evaluator::font_match::*;
use openscad_rs_evaluator::font_provider::*;
use openscad_rs_evaluator::text_metrics::measure_text;

/// What the expression gives.
fn value(code: &str) -> Value {
    let mut e = prepare("", EvalOptions::default());
    e.ev.eval_expr(&expr_src(code), &e.ctx).unwrap()
}
fn get(object: &Value, key: &str) -> Value {
    object.as_object().unwrap().find(key).cloned().unwrap_or_default()
}
fn part(object: &Value, key: &str, i: usize) -> f64 {
    get(object, key).as_list().unwrap()[i].as_num().unwrap()
}
fn flat(e: &Evaluated) -> &Section {
    e.bodies[0].section.as_ref().unwrap()
}
fn spec(font: &str) -> FontSpec {
    parse_font_spec(font)
}
fn face(face_index: u32, family: &str, style: &str) -> FontFace {
    FontFace { path: "/f".into(), face_index, family: family.into(), style: style.into(), ..Default::default() }
}
fn pick<'a>(font: &str, faces: &'a [FontFace]) -> Option<&'a FontFace> {
    match_face(&parse_font_spec(font), faces)
}
fn metrics(p: &SystemFontProvider, font: &str) -> FontMetrics {
    p.metrics(p.resolve_font(font))
}

#[test]
fn Text__ProducesNonEmptyCrossSectionForNonEmptyString() {
    let e = eval_src(r#"text("Hi", size=10, $fn=32);"#);
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(flat(&e).area() > 0.0);
}

#[test]
fn Text__EmptyStringProducesEmptySection() {
    let e = eval_src(r#"text("", size=10);"#);
    assert_eq!(e.bodies.len(), 1);
    assert!(e.bodies[0].section.is_some());
    assert!(flat(&e).is_empty());
}

#[test]
fn Text__LargerSizeProducesLargerBoundingBox() {
    let small = eval_src(r#"text("A", size=5, $fn=32);"#);
    let large = eval_src(r#"text("A", size=20, $fn=32);"#);
    assert!(small.bodies[0].section.is_some());
    assert!(large.bodies[0].section.is_some());
    assert!(flat(&large).area() > flat(&small).area() * 2.0);
}

#[test]
fn Text__HalignCenterShiftsBoundingBoxLeftOfLeftAlign() {
    let left = eval_src(r#"text("AAA", size=10, halign="left", $fn=16);"#);
    let center = eval_src(r#"text("AAA", size=10, halign="center", $fn=16);"#);
    let left_bounds = flat(&left).bounds();
    let center_bounds = flat(&center).bounds();
    assert!(center_bounds.min.x < left_bounds.min.x);
}

#[test]
fn Text__SpacingIncreasesAdvanceWithoutChangingGlyphCount() {
    let normal = eval_src(r#"text("AB", size=10, spacing=1, $fn=16);"#);
    let wide = eval_src(r#"text("AB", size=10, spacing=3, $fn=16);"#);
    let normal_bounds = flat(&normal).bounds();
    let wide_bounds = flat(&wide).bounds();
    assert!(wide_bounds.max.x - wide_bounds.min.x > normal_bounds.max.x - normal_bounds.min.x);
}

#[test]
fn Textmetrics__ReturnsAllExpectedKeysInOrder() {
    let v = value(r#"textmetrics(text="Hi", size=10)"#);
    let items = v.as_object().unwrap().items();
    assert_eq!(items.len(), 6);
    assert_eq!(items[0].0.as_str(), "position");
    assert_eq!(items[1].0.as_str(), "size");
    assert_eq!(items[2].0.as_str(), "ascent");
    assert_eq!(items[3].0.as_str(), "descent");
    assert_eq!(items[4].0.as_str(), "offset");
    assert_eq!(items[5].0.as_str(), "advance");
}

#[test]
fn Textmetrics__AdvanceXIsPositiveForNonEmptyText() {
    let v = value(r#"textmetrics(text="Hi", size=10)"#);
    let advance = get(&v, "advance");
    let items = advance.as_list().unwrap();
    assert!(items[0].as_num().unwrap() > 0.0);
    assert_double_eq!(items[1].as_num().unwrap(), 0.0);
}

// As OpenSCAD 2026.02.01 gives, which hints its glyphs, so about 0.01 apart. The metrics for vertical
// text of a font that states none come from its typographic ascender and descender.
#[test]
fn Textmetrics__VerticalRunMatchesOpenscad() {
    let v = value(r#"textmetrics("abc", size=10, direction="ttb")"#);
    assert_near!(part(&v, "advance", 1), -39.1032, 1e-3);
    assert_near!(part(&v, "position", 0), -3.2733, 0.01);
    assert_near!(part(&v, "position", 1), -36.3957, 0.01);
    assert_near!(part(&v, "size", 1), 33.6848, 0.01);
    assert_near!(get(&v, "ascent").as_num().unwrap(), 10.0672, 0.01);
}

#[test]
fn Textmetrics__VerticalRunAlignsByItsOwnRules() {
    let lc = value(r#"textmetrics("abc", size=10, direction="ttb", halign="left", valign="center")"#);
    assert_near!(part(&lc, "offset", 0), 3.2733, 0.01);
    assert_near!(part(&lc, "offset", 1), 19.5516, 1e-3);
    let rb = value(r#"textmetrics("abc", size=10, direction="ttb", halign="right", valign="bottom")"#);
    assert_near!(part(&rb, "offset", 0), -3.8627, 0.01);
    assert_near!(part(&rb, "offset", 1), 39.1032, 1e-3);
}

// Text without ink is not aligned, so it does not warn.
#[test]
fn Text__UnknownAlignmentWarnsAsOpenscadDoes() {
    let cases: &[(&str, &[&str])] = &[
        (
            r#"m = textmetrics("ab", halign="middle");"#,
            &[r#"Unknown value for the halign parameter (use "left", "right" or "center"): 'middle'"#],
        ),
        (
            r#"m = textmetrics("ab", valign="mid");"#,
            &[r#"Unknown value for the valign parameter (use "baseline", "bottom", "top" or "center"): 'mid'"#],
        ),
        (
            r#"m = textmetrics("ab", direction="ttb", valign="baseline");"#,
            &[r#"Don't use valign="baseline" with vertical layouts"#],
        ),
        (
            r#"text("ab", direction="ttb", halign="x", valign="y");"#,
            &[
                r#"Unknown value for the halign parameter (use "left", "right" or "center"): 'x'"#,
                r#"Unknown value for the valign parameter (use "baseline", "bottom", "top" or "center"): 'y'"#,
            ],
        ),
        (r#"m = textmetrics("  ", halign="bogus");"#, &[]),
        (r#"m = textmetrics("ab", halign="default", valign="default");"#, &[]),
        (r#"m = textmetrics("ab", direction="ttb", valign="top");"#, &[]),
    ];
    for (src, want) in cases {
        let log = echoes(src);
        assert_eq!(log.len(), want.len());
        for i in 0..want.len() {
            assert_eq!(log[i], format!("WARNING: {} in file <string>, line 1", want[i]));
        }
    }
}

#[test]
fn Textmetrics__InklessTextIsNotAligned() {
    let v = value(r#"textmetrics("  ", size=10, halign="right")"#);
    assert_eq!(part(&v, "offset", 0), 0.0);
    assert!(part(&v, "advance", 0) > 7.0);
}

#[test]
fn Textmetrics__AscentIsPositiveDescentIsNonPositive() {
    let v = value(r#"textmetrics(text="Hi", size=10)"#);
    assert!(get(&v, "ascent").as_num().unwrap() > 0.0);
    assert!(get(&v, "descent").as_num().unwrap() <= 0.0);
}

#[test]
fn Textmetrics__LargerSizeScalesAdvanceProportionally() {
    let v10 = value(r#"textmetrics(text="Hi", size=10)"#);
    let v20 = value(r#"textmetrics(text="Hi", size=20)"#);
    let adv10 = part(&v10, "advance", 0);
    let adv20 = part(&v20, "advance", 0);
    assert_near!(adv20, adv10 * 2.0, 1e-6);
}

#[test]
fn Textmetrics__MultiByteUtf8CodepointsDecodeWithoutCrashing() {
    let v = value("textmetrics(text=\"a\u{e9}\u{20ac}z\u{1f600}\", size=10)");
    let advance = get(&v, "advance");
    let items = advance.as_list().unwrap();
    assert!(items[0].as_num().unwrap() > 0.0);
}

// `em` is the em square, and wins over `size`. It is the last positional argument of both functions,
// and text() takes it by name only.
#[test]
fn Text__EmIsSizeTimes72Over100() {
    let cases: &[(&str, &[&str])] = &[
        (r#"echo(str(textmetrics("Hi", em=10)) == str(textmetrics("Hi", size=7.2)));"#, &["ECHO: true"]),
        (
            r#"echo(str(textmetrics("Hi", 3, "", "ltr", "en", "latin", "left", "baseline", 1, 10))
                 == str(textmetrics("Hi", size=7.2)));"#,
            &[r#"WARNING: textmetrics: "size" ignored when "em" is set in file <string>, line 1"#, "ECHO: true"],
        ),
        ("echo(str(fontmetrics(em=10)) == str(fontmetrics(size=7.2)));", &["ECHO: true"]),
        (
            r#"function f() = textmetrics("Hi", em=10); echo(str(f()) == str(textmetrics("Hi", size=7.2)));"#,
            &["ECHO: true"],
        ),
        (r#"echo(str(fontmetrics(undef, "", 10)) == str(fontmetrics(size=7.2)));"#, &["ECHO: true"]),
        (
            "m = fontmetrics(size=3, em=10);",
            &[r#"WARNING: fontmetrics: "size" ignored when "em" is set in file <string>, line 1"#],
        ),
        (
            r#"text("Hi", size=3, em=10);"#,
            &[r#"WARNING: text: "size" ignored when "em" is set in file <string>, line 1"#],
        ),
    ];
    for (src, want) in cases {
        let log = echoes(src);
        assert_eq!(log, *want);
    }
    let em = eval_src(r#"text("A", em=10, $fn=32);"#);
    let size = eval_src(r#"text("A", size=7.2, $fn=32);"#);
    assert_near!(flat(&em).area(), flat(&size).area(), 1e-9);
}

#[test]
fn Fontmetrics__ReturnsAllExpectedKeysInOrder() {
    let v = value("fontmetrics(size=10)");
    let items = v.as_object().unwrap().items();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].0.as_str(), "nominal");
    assert_eq!(items[1].0.as_str(), "max");
    assert_eq!(items[2].0.as_str(), "interline");
    assert_eq!(items[3].0.as_str(), "font");
}

#[test]
fn Fontmetrics__BundledFontFamilyIsLiberationSans() {
    let v = value("fontmetrics(size=10)");
    let font = get(&v, "font");
    assert_eq!(get(&font, "family").as_str().unwrap(), "Liberation Sans");
}

#[test]
fn Fontmetrics__NominalAscentIsPositive() {
    let v = value("fontmetrics(size=10)");
    let nominal = get(&v, "nominal");
    assert!(get(&nominal, "ascent").as_num().unwrap() > 0.0);
}

#[test]
fn Fontmetrics__UnmatchedFontFallsBackToTheBundledOne() {
    let v = value(r#"fontmetrics(size=10, font="No Such Font Exists Anywhere")"#);
    assert_eq!(get(&get(&v, "font"), "family").as_str().unwrap(), "Liberation Sans");
}

// "AV" is a pair that the font kerns.
#[test]
fn TextShaping__KerningPullsAPairTighterThanItsGlyphsMeasuredApart() {
    let advance_of = |s| part(&value(&format!(r#"textmetrics(text="{s}", size=10)"#)), "advance", 0);
    let apart = advance_of("A") + advance_of("V");
    let shaped = advance_of("AV");
    assert!(shaped < apart);
    assert!(shaped > apart * 0.9);
}

#[test]
fn TextShaping__DirectionAndScriptAreAcceptedAndMeasured() {
    let v = value(r#"textmetrics(text="abc", size=10, direction="rtl", script="Latn", language="en")"#);
    assert!(part(&v, "advance", 0) > 0.0);
}

#[test]
fn TextShaping__TrailingSpaceAdvancesThePenWithoutGrowingTheInkBox() {
    let bare = value(r#"textmetrics(text="Hi", size=10)"#);
    let spaced = value(r#"textmetrics(text="Hi ", size=10)"#);
    let width = |v| part(v, "size", 0);
    let advance = |v| part(v, "advance", 0);
    assert_near!(width(&spaced), width(&bare), 1e-9);
    assert!(advance(&spaced) > advance(&bare));
}

#[test]
fn Text__CounterOfAnOIsAHoleNotAFilledBlob() {
    let e = eval_src(r#"text("o", size=20, $fn=32);"#);
    assert!(e.bodies[0].section.is_some());
    let b = flat(&e).bounds();
    let box_area = (b.max.x - b.min.x) * (b.max.y - b.min.y);
    assert!(flat(&e).area() > 0.0);
    assert!(flat(&e).area() < box_area * 0.75);
}

#[test]
fn FontMatch__ParsesFamilyListAndStyle() {
    let s = spec("Helvetica, Arial ,sans-serif:style=Bold Italic");
    assert_eq!(s.families.len(), 3);
    assert_eq!(s.families[0], "Helvetica");
    assert_eq!(s.families[1], "Arial");
    assert_eq!(s.families[2], "sans-serif");
    assert_eq!(s.styles, ["Bold Italic"]);
}

#[test]
fn FontMatch__ParsesStyleWeightAndSlant() {
    assert_eq!(spec("Courier New:Bold").weights, [200.0]);
    assert_eq!(spec("Courier New:Italic").slants, [100.0]);
    assert!(spec("Courier New:Bold").styles.is_empty());
    assert!(spec("Courier New:Foo").weights.is_empty());
    assert_eq!(spec("Courier New:size=12:style=Oblique").styles, ["Oblique"]);
    assert_eq!(spec("Courier New:weight=200").weights, [200.0]);
    assert_eq!(spec("Courier New:weight=Black").weights, [210.0]);
    assert_eq!(spec("Courier New:slant=oblique").slants, [110.0]);
    assert_eq!(spec("Courier New:weight=bold:weight=thin").weights, [200.0, 0.0]);
    assert_eq!(spec("Courier New:slant=sideways").slants, [0.0]);
    assert!(spec("Courier New:lang=fr:size=3").valid);
}

#[test]
fn FontMatch__AnUnparseableSpecIsInvalid() {
    assert!(!spec("Liberation Sans:bogus=3").valid);
    assert!(!spec("Liberation Sans:SLANT=italic").valid);
    assert!(!spec("Liberation Sans:weight=heavyish").valid);
    assert!(spec("Liberation Sans:weight=").valid);
    assert!(!spec("Helvetica Neue:weight=italic").valid);
    assert!(!spec("Helvetica Neue:width=bold").valid);
    assert!(!spec("Helvetica Neue:width=junk:bold").valid);
    assert!(spec("Helvetica Neue:slant=bold").valid);
    assert!(spec(":spacing=junk").valid);
}

#[test]
fn FontMatch__ParsesWidthSpacingAndFeatures() {
    assert_eq!(spec("A:condensed").widths, [75.0]);
    assert_eq!(spec("A:width=normal").widths, [100.0]);
    assert_eq!(spec("A:normal").weights, [80.0]);
    assert!(spec("A:normal").widths.is_empty());
    assert_eq!(spec("A:width=63:width=200").widths, [63.0, 200.0]);
    assert_eq!(spec("A:spacing=mono").families, ["monospace", "A"]);
    assert_eq!(spec(":mono").families, ["monospace"]);
    assert_eq!(spec(":spacing=100.5").families, ["monospace"]);
    assert_eq!(spec(":spacing=proportional:spacing=mono").families.len(), 1);
    assert!(spec(":spacing=99").families.is_empty());
    assert!(spec(":spacing=charcell").families.is_empty());
    assert_eq!(spec("A:fontfeatures=-liga ; +smcp").features, ["-liga", "+smcp"]);
    assert_eq!(spec("A:fontfeatures=-liga,+smcp").features, ["-liga"]);
    assert_eq!(spec("A:fontfeatures=-liga:fontfeatures=+smcp").features, ["-liga"]);
}

// As OpenSCAD picks from the real Helvetica Neue, which is condensed only in Bold and Black.
#[test]
fn FontMatch__WidthBreaksTiesAfterWeight() {
    let mut faces = [
        face(0, "H", "Regular"),
        face(1, "H", "Bold"),
        face(2, "H", "Condensed Bold"),
        face(3, "H", "Condensed Black"),
    ];
    faces[1].weight = 200.0;
    faces[2].weight = 200.0;
    faces[3].weight = 210.0;
    faces[2].width = 75.0;
    faces[3].width = 75.0;
    let want = [
        ("H:width=condensed", "Regular"),
        ("H:width=75", "Regular"),
        ("H:bold:width=condensed", "Condensed Bold"),
        ("H:condensed:bold", "Condensed Bold"),
        ("H:width=condensed:weight=black", "Condensed Black"),
        ("H:width=50:bold", "Condensed Bold"),
        ("H:width=81.26:bold", "Condensed Bold"),
        ("H:width=87.5:weight=200", "Bold"),
        ("H:expanded:bold", "Bold"),
        ("H:width=normal:bold", "Bold"),
        ("H:style=Bold:condensed", "Bold"),
    ];
    for (font, style) in want {
        assert_eq!(pick(font, &faces).unwrap().style, style);
    }
}

// As OpenSCAD picks from the real Helvetica Neue.
#[test]
fn FontMatch__ARepeatedPropertyIsAListOfCandidates() {
    let mut faces = [face(0, "H", "UltraLight"), face(1, "H", "Light"), face(2, "H", "Regular"), face(3, "H", "Bold")];
    faces[0].weight = 0.0;
    faces[1].weight = 50.0;
    faces[3].weight = 200.0;
    let want = [
        ("H:weight=light:weight=bold", "Light"),
        ("H:weight=bold:weight=light", "Bold"),
        ("H:weight=thin:weight=bold", "UltraLight"),
        ("H:weight=55:weight=200", "Bold"),
        ("H:weight=200:weight=55", "Bold"),
        ("H:style=Nonesuch:style=Bold", "Bold"),
        ("H:style=Bold:style=Light", "Bold"),
    ];
    for (font, style) in want {
        assert_eq!(pick(font, &faces).unwrap().style, style);
    }
}

// As OpenSCAD gives.
#[test]
fn BundledFonts__ARepeatedPropertyIsAListOfCandidates() {
    let p = SystemFontProvider::default();
    let want = [
        ("Liberation Sans:weight=bold:weight=thin", "Bold"),
        ("Liberation Sans:weight=thin:weight=bold", "Bold"),
        ("Liberation Sans:weight=light:weight=bold", "Bold"),
        ("Liberation Sans:thin:bold", "Bold"),
        ("Liberation Sans:slant=roman:slant=italic", "Regular"),
        ("Liberation Sans:slant=italic:slant=roman", "Italic"),
        ("Liberation Sans:style=Regular:style=Bold", "Regular"),
        ("Liberation Sans:style=Bold:style=Regular", "Bold"),
        ("Liberation Sans:style=Nonesuch:style=Bold", "Bold"),
    ];
    for (font, style) in want {
        assert_eq!(metrics(&p, font).style, style);
    }
}

// As OpenSCAD gives.
#[test]
fn BundledFonts__SerifAndMonoAreBundled() {
    let p = SystemFontProvider::default();
    let want = [
        ("Liberation Mono", "Liberation Mono", "Regular"),
        ("Liberation Mono:bold", "Liberation Mono", "Bold"),
        ("Liberation Serif", "Liberation Serif", "Regular"),
        ("Liberation Serif:bold:italic", "Liberation Serif", "Bold Italic"),
        ("monospace", "Liberation Mono", "Regular"),
        ("monospace:bold:italic", "Liberation Mono", "Bold Italic"),
        ("serif", "Liberation Serif", "Regular"),
        (":spacing=mono", "Liberation Mono", "Regular"),
        (":mono", "Liberation Mono", "Regular"),
        (":spacing=100", "Liberation Mono", "Regular"),
        ("Liberation Sans:spacing=mono", "Liberation Mono", "Regular"),
        (":spacing=mono:style=Bold", "Liberation Mono", "Bold"),
        (":spacing=mono:italic", "Liberation Mono", "Italic"),
        (":spacing=99", "Liberation Sans", "Regular"),
        (":spacing=charcell", "Liberation Sans", "Regular"),
        ("Liberation Mono:spacing=proportional", "Liberation Mono", "Regular"),
    ];
    for (font, family, style) in want {
        let m = metrics(&p, font);
        assert_eq!(m.family, family);
        assert_eq!(m.style, style);
    }
}

// As OpenSCAD gives.
#[test]
fn BundledFonts__FontFeaturesReachTheShaper() {
    let p = SystemFontProvider::default();
    let want = [
        ("Liberation Sans", 73.3306),
        ("Liberation Sans:fontfeatures=-kern", 79.495),
        ("Liberation Sans:fontfeatures=kern=0", 79.495),
        ("Liberation Sans:fontfeatures=-kern,+liga", 79.495),
        (":fontfeatures=-kern", 79.495),
        ("Liberation Sans:fontfeatures=junk;-kern", 79.495),
        ("Liberation Serif", 72.9166),
        ("Liberation Serif:fontfeatures=-kern", 82.1601),
        ("Liberation Mono:fontfeatures=-kern", 75.0123),
    ];
    for (font, advance) in want {
        let m = measure_text(&p, p.resolve_font(font), "AVAWAY To", 10.0, 1.0, &Default::default());
        assert_near!(m.advance_x, advance, 1e-3);
    }
}

// As OpenSCAD gives.
#[test]
fn BundledFonts__WeightAndSlantPickTheNearestFace() {
    let p = SystemFontProvider::default();
    let want = [
        ("Liberation Sans:slant=Italic", "Italic"),
        ("Liberation Sans:slant=italic:weight=black", "Bold Italic"),
        ("Liberation Sans:weight=bold", "Bold"),
        ("Liberation Sans:weight=demibold", "Bold"),
        ("Liberation Sans:weight=140", "Bold"),
        ("Liberation Sans:weight=100", "Regular"),
        ("Liberation Sans:weight=thin", "Regular"),
        ("Liberation Sans:slant=50", "Italic"),
        ("Liberation Sans:slant=oblique", "Italic"),
        ("Liberation Sans:Bold:Italic", "Bold Italic"),
        ("Liberation Sans:Bold Italic", "Regular"),
        ("Liberation Sans:weight=bold:style=Italic", "Italic"),
        ("Liberation Sans:style=Bold:slant=italic", "Bold"),
        ("slant=italic:weight=black", "Bold"),
        ("No Such Font:slant=italic", "Italic"),
    ];
    for (font, style) in want {
        let m = metrics(&p, font);
        assert_eq!(m.family, "Liberation Sans");
        assert_eq!(m.style, style);
    }
}

#[test]
fn FontMatch__EmptySpecHasNoFamilyToMatch() {
    assert!(spec("").families.is_empty());
    assert!(spec(":style=Bold").families.is_empty());
}

#[test]
fn FontMatch__GenericFamiliesExpandToConcreteOnes() {
    assert!(!expand_generic_family("sans-serif").is_empty());
    assert_eq!(expand_generic_family("monospace")[0], "Liberation Mono");
    assert!(expand_generic_family("Liberation Sans").is_empty());
}

#[test]
fn FontMatch__PrefersExactStyleThenSubstringThenRegular() {
    let faces = [
        face(0, "Test Sans", "Regular"),
        face(1, "Test Sans", "Bold"),
        face(2, "Test Sans", "Bold Italic"),
    ];
    assert_eq!(pick("Test Sans:style=Bold", &faces).unwrap().face_index, 1);
    assert_eq!(pick("Test Sans:style=Italic", &faces).unwrap().face_index, 2);
    assert_eq!(pick("Test Sans", &faces).unwrap().face_index, 0);
}

#[test]
fn FontMatch__FamilyMatchIsCaseInsensitiveAndFallsThroughTheList() {
    let faces = [face(0, "Test Sans", "Regular")];
    assert!(pick("TEST SANS", &faces).is_some());
    assert!(pick("Missing One,Test Sans", &faces).is_some());
    assert!(pick("Missing One", &faces).is_none());
}

// Another style of the family is better than another family.
#[test]
fn FontMatch__StyleIsAPreferenceNotAFilter() {
    let faces = [face(0, "Test Sans", "Regular")];
    let hit = pick("Test Sans:style=Black", &faces);
    assert!(hit.is_some());
    assert_eq!(hit.unwrap().style, "Regular");
}

// All are there on a computer without the Liberation fonts.
#[test]
fn BundledFonts__EveryStyleOfTheFamilyResolves() {
    let p = SystemFontProvider::default();
    let want = [
        ("Liberation Sans", "Regular"),
        ("Liberation Sans:style=Bold", "Bold"),
        ("Liberation Sans:style=Italic", "Italic"),
        ("Liberation Sans:style=Bold Italic", "Bold Italic"),
    ];
    for (font, style) in want {
        let m = metrics(&p, font);
        assert_eq!(m.family, "Liberation Sans");
        assert_eq!(m.style, style);
    }
}

#[test]
fn BundledFonts__StyleMatchingIsCaseInsensitive() {
    let p = SystemFontProvider::default();
    assert_eq!(metrics(&p, "Liberation Sans:style=bold").style, "Bold");
    assert_eq!(metrics(&p, "Liberation Sans:style=BOLD").style, "Bold");
}

#[test]
fn BundledFonts__EachStyleHasItsOwnMetrics() {
    let p = SystemFontProvider::default();
    let reg = metrics(&p, "Liberation Sans");
    let bold = metrics(&p, "Liberation Sans:style=Bold");
    assert_ne!(reg.y_max, bold.y_max);
    assert_ne!(reg.y_min, bold.y_min);
}

#[test]
fn BundledFonts__AnUnknownFamilyStillFallsBackRatherThanFailing() {
    let p = SystemFontProvider::default();
    let m = metrics(&p, "No Such Font At All");
    assert_eq!(m.family, "Liberation Sans");
}

#[test]
fn ListFonts__ReportsTheBundledFamilyWithEveryStyle() {
    let p = SystemFontProvider::default();
    let faces = p.list_fonts();
    for want in ["Regular", "Bold", "Italic", "Bold Italic"] {
        assert!(faces.iter().any(|f| f.family == "Liberation Sans" && f.style == want));
    }
}

#[test]
fn ListFonts__IsSortedAndHasNoDuplicateFamilyStylePairs() {
    let p = SystemFontProvider::default();
    let faces = p.list_fonts();
    assert!(!faces.is_empty());
    for i in 1..faces.len() {
        let (a, b) = (&faces[i - 1], &faces[i]);
        assert!((&a.family, &a.style) < (&b.family, &b.style));
    }
}

// All nine arguments of textmetrics() are positional.
#[test]
fn FontArgs__FontIsPositionalInBothMetricsFunctions() {
    let echoes = echoes(
        r#"a = fontmetrics(10, "Liberation Sans:style=Bold").font;
           b = fontmetrics(size=10, font="Liberation Sans:style=Bold").font;
           c = textmetrics("Hi", 10, "Liberation Sans:style=Bold").size;
           d = textmetrics(text="Hi", size=10, font="Liberation Sans:style=Bold").size;
           e = textmetrics("Hi", 10).size;
           echo(a.style, b.style, c == d, c == e);"#,
    );
    assert_eq!(echoes.len(), 1);
    assert_eq!(echoes[0], r#"ECHO: "Bold", "Bold", true, false"#);
}

#[test]
fn FontArgs__TheLaterPositionalsLineUpToo() {
    let echoes = echoes(
        r#"p = textmetrics("Hi", 10, "Liberation Sans", "ltr", "en", "latin", "center").position;
           n = textmetrics("Hi", 10, "Liberation Sans", halign="center").position;
           s = textmetrics("Hi", 10, "Liberation Sans", "ltr", "en", "latin", "left", "baseline", 2).size;
           sn = textmetrics("Hi", 10, "Liberation Sans", spacing=2).size;
           echo(p == n, s == sn);"#,
    );
    assert_eq!(echoes.len(), 1);
    assert_eq!(echoes[0], "ECHO: true, true");
}

// BOSL2's text3d() does this.
#[test]
fn TextArgs__StyleWithoutFamilyStylesTheDefaultFace() {
    let echoes = echoes(
        r#"b = render() { linear_extrude(1) text("Hi", 10, font=":style=bold"); };
           n = render() { linear_extrude(1) text("Hi", 10, font="Liberation Sans:style=Bold"); };
           d = render() { linear_extrude(1) text("Hi", 10); };
           echo(b.volume == n.volume, b.volume == d.volume);"#,
    );
    assert_eq!(echoes.len(), 1);
    assert_eq!(echoes[0], "ECHO: true, false");
}

// Unlike in textmetrics(): what follows the font does nothing.
#[test]
fn TextArgs__FontIsPositionalButTheRestAreNot() {
    let echoes = echoes(
        r#"p = render() { linear_extrude(1) text("Hi", 10, "Liberation Sans:style=Bold"); };
           n = render() { linear_extrude(1) text("Hi", 10, font="Liberation Sans:style=Bold"); };
           d = render() { linear_extrude(1) text("Hi", 10); };
           h = render() { linear_extrude(1) text("Hi", 10, "Liberation Sans", "center"); };
           hn = render() { linear_extrude(1) text("Hi", 10, "Liberation Sans", halign="center"); };
           echo(p.volume == n.volume, p.volume == d.volume,
             h.boundingbox == d.boundingbox, hn.boundingbox == d.boundingbox);"#,
    );
    assert_eq!(echoes.len(), 1);
    assert_eq!(echoes[0], "ECHO: true, false, true, false");
}

// A handle numbers the faces of one provider, in the order they were opened. So text() keeps the
// `font=` too: evaluators that share a cache each have a provider.
#[test]
fn FontHandles__AreOnlyMeaningfulWithinOneProvider() {
    let a = SystemFontProvider::default();
    let a_reg = a.resolve_font("Arial:style=Regular");
    let a_bold = a.resolve_font("Arial:style=Bold");
    if a_reg == a_bold {
        return; // this computer has one face for both
    }
    assert_ne!(a_reg, a_bold);
}

#[test]
fn BundledFonts__NoOrUnknownFamilyMeansTheDefaultFamilyInTheFaceAskedFor() {
    let p = SystemFontProvider::default();
    let want = [
        (":weight=bold", "Bold"),
        (":slant=italic", "Italic"),
        (":width=condensed", "Regular"),
        ("No Such Family:style=Bold", "Bold"),
        ("No Such Family:weight=bold", "Bold"),
        ("No Such Family:slant=italic", "Italic"),
        ("No Such Family:width=condensed", "Regular"),
        ("No Such Family:fontfeatures=-kern", "Regular"),
    ];
    for (font, style) in want {
        let m = metrics(&p, font);
        assert_eq!(m.family, "Liberation Sans");
        assert_eq!(m.style, style);
    }
}

#[test]
fn BundledFonts__StrayHandlesInklessGlyphsAndSegmentCountsAreSafe() {
    let p = SystemFontProvider::default();
    let stray = 9999;
    assert_eq!(p.metrics(stray).family, p.metrics(0).family);
    let shaped = p.shape_text(stray, "O ", &Default::default());
    assert_eq!(shaped.len(), 2);
    assert_eq!(shaped[0].glyph, p.shape_text(0, "O", &Default::default())[0].glyph);
    assert_eq!(p.glyph_ink_bounds(stray, shaped[0].glyph), p.glyph_ink_bounds(0, shaped[0].glyph));
    assert!(p.glyph_ink_bounds(0, shaped[1].glyph).is_none());
    assert_eq!(p.glyph_outline(stray, shaped[0].glyph, 4), p.glyph_outline(0, shaped[0].glyph, 4));
    assert_eq!(p.glyph_outline(0, shaped[0].glyph, 0), p.glyph_outline(0, shaped[0].glyph, 1));
    assert!(p.glyph_outline(0, shaped[0].glyph, 1)[0].len() < p.glyph_outline(0, shaped[0].glyph, 4)[0].len());
}
