//! What a reader gets which has only the map from glyphs to text, as Firefox
//! does: each letter once and, from left to right, in the order of reading. It
//! fails when a letter of several glyphs carries its whole text on each of them.

mod common;
#[path = "common/parts.rs"]
mod parts;

use std::path::Path;

use hayro_cmap::{BfString, CMap};
use hayro_syntax::Pdf;
use hayro_syntax::content::ops::TypedInstruction;
use hayro_syntax::object::{Array, Dict, Name, Object, Stream, String as PdfString};
use parts::Parts;
use pdf_document::{Answer, Direction, Document, Line, RegionalForm, Style, write};
use serde_json::Value;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

struct Read {
    /// The text of every glyph, in the order in which the pages draw them.
    glyphs: Vec<String>,
    /// Replacement texts which the pages hold.
    on_the_pages: usize,
    /// The kinds of the heading tags, in the order of the tree.
    headings: Vec<String>,
    /// The longest step back inside a string of glyphs, in thousandths of the
    /// size.
    step_back: f32,
    /// The replacement texts of the tags, in the order of the tree.
    replacements: Vec<String>,
}

/// The lines of the CV and the letter of a sample, as one document.
fn sample(name: &str) -> (Document, Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/samples/{name}.json"));
    let sample: Value =
        serde_json::from_slice(&std::fs::read(path).expect("a sample")).expect("JSON");
    let direction = match sample["direction"].as_str() {
        Some("rtl") => Direction::RightToLeft,
        _ => Direction::LeftToRight,
    };
    let texts: Vec<String> = ["cv", "letter"]
        .iter()
        .flat_map(|kind| sample[kind].as_array().expect("lines"))
        .map(|line| line["text"].as_str().expect("text").into())
        .collect();
    let document = Document {
        title: name.into(),
        language: sample["language"].as_str().expect("a language").into(),
        regional_form: None,
        letter: false,
        lines: body(&texts, direction),
    };
    (document, texts)
}

fn body(texts: &[String], direction: Direction) -> Vec<Line> {
    texts
        .iter()
        .map(|text| Line {
            style: Style::Body,
            direction,
            text: text.clone(),
        })
        .collect()
}

fn read(document: &Document) -> Read {
    let bytes = match write(common::fonts(), document) {
        Ok(Answer::Written { bytes, .. }) => bytes,
        other => panic!("{other:?}"),
    };
    let pdf = Pdf::new(bytes).expect("a PDF");
    let mut glyphs = Vec::new();
    let mut step_back = 0.0_f32;
    let mut on_the_pages = 0;
    for page in pdf.pages().iter() {
        let mut map: Option<CMap> = None;
        let mut instructions = page.typed_operations();
        while let Some(instruction) = instructions.next() {
            let strings = match instruction {
                TypedInstruction::TextFont(font) => {
                    let font = page.resources().get_font(font.0).expect("the font");
                    let stream: Stream<'_> = font.get(b"ToUnicode").expect("a character map");
                    let data = stream.decoded_data().expect("its bytes");
                    map = Some(CMap::parse(&data, |_| None).expect("a readable map"));
                    continue;
                }
                TypedInstruction::ShowText(text) => vec![text.0.as_bytes().to_vec()],
                TypedInstruction::ShowTexts(texts) => texts
                    .0
                    .iter::<Object<'_>>()
                    .filter_map(|item| match item {
                        Object::String(text) => Some(text.as_bytes().to_vec()),
                        Object::Number(step) => {
                            step_back = step_back.max(step.as_f64() as f32);
                            None
                        }
                        _ => None,
                    })
                    .collect(),
                // No page holds a reversed sequence.
                TypedInstruction::BeginMarkedContentWithProperties(marked) => {
                    assert_ne!(marked.0.as_ref(), b"ReversedChars");
                    on_the_pages += usize::from(format!("{:?}", marked.1).contains("ActualText"));
                    continue;
                }
                _ => continue,
            };
            let map = map.as_ref().expect("a font before text");
            for code in strings.iter().flat_map(|bytes| bytes.chunks_exact(2)) {
                let code = u32::from(u16::from_be_bytes([code[0], code[1]]));
                glyphs.push(match map.lookup_bf_string(code).expect("a mapped glyph") {
                    BfString::Char(character) => character.to_string(),
                    BfString::String(text) => text,
                });
            }
        }
    }

    let xref = pdf.xref();
    let catalog: Dict<'_> = xref.get(xref.root_id()).expect("a catalog");
    let tree: Dict<'_> = catalog
        .get(b"StructTreeRoot".as_slice())
        .expect("a tag tree");
    let mut replacements = Vec::new();
    let mut headings = Vec::new();
    walk(&tree, &mut replacements, &mut headings);
    Read {
        glyphs,
        step_back,
        on_the_pages,
        headings,
        replacements,
    }
}

fn walk(element: &Dict<'_>, found: &mut Vec<String>, headings: &mut Vec<String>) {
    if let Some(kind) = element.get::<Name>(b"S") {
        let kind = std::string::String::from_utf8_lossy(kind.as_ref()).into_owned();
        if kind.starts_with('H') {
            headings.push(kind);
        }
    }
    if let Some(text) = element.get::<PdfString<'_>>(b"ActualText") {
        let bytes = text.as_bytes();
        let units: Vec<u16> = bytes
            .strip_prefix(&[0xfe, 0xff])
            .map(|bytes| {
                bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                    .collect()
            })
            .unwrap_or_else(|| bytes.iter().map(|&byte| u16::from(byte)).collect());
        found.push(std::string::String::from_utf16_lossy(&units));
    }
    if let Some(kids) = element.get::<Array<'_>>(b"K") {
        for kid in kids.iter::<Dict<'_>>() {
            walk(&kid, found, headings);
        }
    } else if let Some(kid) = element.get::<Dict<'_>>(b"K") {
        walk(&kid, found, headings);
    }
}

/// Letters and spaces in the order of the glyphs, from left to right: Thai with
/// sara am and tone marks, and Hindi with a vowel drawn before its consonant.
#[test]
fn left_to_right_letters_come_back_once_and_in_order() {
    for name in ["thai", "hindi"] {
        let (document, texts) = sample(name);
        let read = read(&document);
        assert!(
            read.glyphs.iter().all(|text| text.chars().count() == 1),
            "{name}"
        );
        assert_eq!(read.glyphs.concat(), texts.concat(), "{name}");
        assert_eq!(read.on_the_pages, 0, "{name}");
    }
}

/// An invisible character is drawn with the glyph of a space. It must not take
/// the place of the spaces, whatever stands around it and in whatever font the
/// document is. A step back over the width of that glyph would make poppler and
/// Firefox lose a space which follows.
#[test]
fn an_invisible_character_takes_no_space_with_it() {
    for (name, first, second) in [
        (
            "latin",
            "055 1234567 e posta",
            "Impiegata amministrativa a Firenze",
        ),
        ("korean", "010-1234-5678 전화 번호", "서울 사무소에서 근무"),
        (
            "japanese",
            "電話 090-1234-5678 連絡先",
            "東京の事務所 一般事務",
        ),
        (
            "chinese-simplified",
            "电话 13800138000 联系",
            "上海办事处 行政工作",
        ),
    ] {
        for sign in ['\u{ad}', '\u{200b}', '\u{200e}', '\u{202a}', '\u{2060}'] {
            // Before the first space of the document, and before a later one.
            let texts = vec![
                format!("{sign}{first}\u{202c}"),
                second.replacen(' ', &format!("{sign} "), 1),
            ];
            let (mut document, _) = sample(name);
            document.regional_form = RegionalForm::from_language(&document.language);
            document.lines = body(&texts, Direction::LeftToRight);
            let read = read(&document);
            assert_eq!(read.glyphs.concat(), texts.concat(), "{name} {sign:?}");
            assert!(read.step_back < 100.0, "{name} {sign:?} {}", read.step_back);
            assert_eq!(read.on_the_pages, 0, "{name} {sign:?}");
        }
    }
}

/// The East Asian and the emoji fonts stay as the library writes them: every
/// glyph of a letter would carry the whole letter. They draw an emoji selector or
/// a joiner as a further, empty glyph of a space, which would then give the
/// letter's text for every space. The East Asian font also draws a no-break
/// space as a space and a non-breaking hyphen as a hyphen.
#[test]
fn a_letter_with_a_selector_or_joiner_takes_no_space_with_it() {
    for (name, first, second) in [
        (
            "latin",
            "055 1234567 e posta",
            "Impiegata a Firenze - ufficio",
        ),
        ("korean", "010-1234-5678 전화 번호", "서울 사무소 - 근무"),
        (
            "japanese",
            "090-1234-5678 連絡先",
            "東京の事務所 - 一般事務",
        ),
        (
            "chinese-simplified",
            "13800138000 联系",
            "上海办事处 - 行政工作",
        ),
    ] {
        for sign in [
            "\u{260e}\u{fe0f}",
            "\u{25b6}\u{fe0f}",
            "\u{1f64b}\u{200d}\u{2640}\u{fe0f}",
            "A\u{200d}",
            "A\u{a0}B",
            "A\u{2011}B",
        ] {
            // Before the first space and hyphen of the document.
            let texts = vec![format!("{sign} {first}"), second.to_string()];
            let (mut document, _) = sample(name);
            document.regional_form = RegionalForm::from_language(&document.language);
            document.lines = body(&texts, Direction::LeftToRight);
            assert_eq!(
                read(&document).glyphs.concat(),
                texts.concat(),
                "{name} {sign:?}"
            );
        }
    }
}

/// An East Asian document takes Latin words with accents from Noto Sans, whose
/// letters carry their characters one by one.
#[test]
fn latin_letters_of_an_east_asian_document_come_back_once() {
    let texts = vec!["Dvořák と Čapek の会社, Żółć".to_string()];
    let (mut document, _) = sample("japanese");
    document.regional_form = Some(RegionalForm::Japanese);
    document.lines = body(&texts, Direction::LeftToRight);
    assert_eq!(read(&document).glyphs.concat(), texts.concat());
}

/// A half-width kana and its voiced mark are two glyphs of the East Asian font.
/// With the whole letter on each, the first such kana and mark in the document
/// would give both for every later one.
#[test]
fn half_width_kana_carry_one_character_on_each_glyph() {
    let texts = vec![
        "\u{ff94}\u{ff8f}\u{ff80}\u{ff9e} \u{ff80}\u{ff9b}\u{ff73}".to_string(),
        "\u{ff7c}\u{ff7d}\u{ff83}\u{ff91}開発 \u{ff8a}\u{ff9f}\u{ff9d}".to_string(),
    ];
    let (mut document, _) = sample("japanese");
    document.regional_form = Some(RegionalForm::Japanese);
    document.lines = body(&texts, Direction::LeftToRight);
    assert_eq!(read(&document).glyphs.concat(), texts.concat());
}

/// The East Asian font builds accented Greek and the letters Ќ and Ѓ from two
/// glyphs.
#[test]
fn accented_greek_and_cyrillic_of_an_east_asian_document_come_back_once() {
    let texts = vec![
        "Θεσσαλονίκη の会社、Αθήνα, Ελλάδα".to_string(),
        "Ќирил Ѓорги ќ ѓ、Київ".to_string(),
        "Ελλα\u{301}δα, Москва".to_string(),
    ];
    for name in ["japanese", "korean", "chinese-simplified"] {
        let (mut document, _) = sample(name);
        document.regional_form = RegionalForm::from_language(&document.language);
        document.lines = body(&texts, Direction::LeftToRight);
        assert_eq!(read(&document).glyphs.concat(), texts.concat(), "{name}");
    }
}

/// Pairs which the East Asian font draws with one glyph, one of each from another
/// font. The double dash of Japanese is one glyph, the same for U+2014 and
/// U+2015.
#[test]
fn signs_which_the_east_asian_font_draws_alike_keep_their_own_text() {
    let texts = vec![
        "• 简历 玛丽亚·罗西 ‧ \u{2003}\u{3000}".to_string(),
        "东京 —— 大阪 ―― 神户 — ― 2012‒2013 – 2015 … ⋯".to_string(),
        "‘a’ ʻo ‵｀ ∕／ \u{2329}a\u{232a} \u{3008}b\u{3009} ①➀ ❶➊ \u{2b95}➡ \u{1f10b}⓪ \u{1f10c}⓿"
            .to_string(),
    ];
    // In Chinese the middle dot is also the katakana one, which stays.
    for name in [
        "japanese",
        "korean",
        "chinese-simplified",
        "chinese-taiwan",
        "chinese-hong-kong",
    ] {
        let (mut document, _) = sample(name);
        document.regional_form = RegionalForm::from_language(&document.language);
        let mut texts = texts.clone();
        if !name.starts_with("chinese") {
            texts.push("ジョン・スミス".into());
        }
        document.lines = body(&texts, Direction::LeftToRight);
        assert_eq!(read(&document).glyphs.concat(), texts.concat(), "{name}");
    }
}

/// At the start of a line read from right to left a soft hyphen would stand where
/// a divided word ends. No glyph is drawn for it; the tags hold it.
/// The points of one outline, from its first one, so that where a glyph stands
/// does not count.
#[derive(Default)]
struct Shape(Vec<(f32, f32)>);

impl Shape {
    fn add(&mut self, points: &[(f32, f32)]) {
        self.0.extend_from_slice(points);
    }

    fn of(font: &FontRef<'_>, glyph: GlyphId) -> Vec<(i32, i32)> {
        let mut shape = Self::default();
        if let Some(outline) = font.outline_glyphs().get(glyph) {
            let size = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
            outline.draw(size, &mut shape).expect("an outline");
        }
        let (left, low) = shape.0.first().copied().unwrap_or_default();
        shape
            .0
            .iter()
            .map(|(x, y)| ((x - left).round() as i32, (y - low).round() as i32))
            .collect()
    }
}

impl OutlinePen for Shape {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(&[(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(&[(x, y)]);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.add(&[(a, b), (x, y)]);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.add(&[(a, b), (c, d), (x, y)]);
    }
    fn close(&mut self) {}
}

#[test]
fn one_sign_of_a_bold_line_is_drawn_with_the_regular_file() {
    let shape_in = |file: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fonts")
            .join(file);
        let data = std::fs::read(path).expect("a font file");
        let font = FontRef::new(&data).expect("a font");
        Shape::of(&font, font.charmap().map('\u{fdfd}').expect("the sign"))
    };
    let regular = shape_in("NotoSansArabic-Regular.ttf");
    let bold = shape_in("NotoSansArabic-Bold.ttf");
    assert!(regular != bold);
    // Alone, and after a word whose bold font then holds the whole line.
    for style in [Style::Title, Style::Heading] {
        for text in ["\u{fdfd}", "محمد \u{fdfd}"] {
            let document = Document {
                title: "Maria Rossi CV".into(),
                language: "ar".into(),
                regional_form: None,
                letter: false,
                lines: vec![Line {
                    style,
                    direction: Direction::RightToLeft,
                    text: text.into(),
                }],
            };
            let bytes = match write(common::fonts(), &document) {
                Ok(Answer::Written { bytes, .. }) => bytes,
                other => panic!("{other:?}"),
            };
            let drawn: Vec<Vec<(i32, i32)>> = Parts::of(&bytes)
                .objects
                .iter()
                .filter_map(|(_, stream)| stream.as_deref())
                .filter(|program| program.starts_with(&[0, 1, 0, 0]))
                .flat_map(|program| {
                    let font = FontRef::new(program).expect("a font");
                    let glyphs = font.maxp().expect("a table").num_glyphs();
                    (0..glyphs)
                        .map(|glyph| Shape::of(&font, GlyphId::new(glyph.into())))
                        .collect::<Vec<_>>()
                })
                .collect();
            assert!(drawn.contains(&regular), "{style:?}");
            assert!(!drawn.contains(&bold), "{style:?}");
            let found = pdf_document::read(&bytes).expect("read");
            assert_eq!(found.lines[0].text, text, "{style:?}");
        }
    }
}

#[test]
fn a_right_to_left_line_draws_no_soft_hyphen() {
    let texts = vec![
        "\u{ad}مرحبا \u{ad}بكم \u{ad}في".to_string(),
        "الشر\u{ad}كة".to_string(),
    ];
    let (mut document, _) = sample("arabic");
    document.lines = body(&texts, Direction::RightToLeft);
    let right_to_left = read(&document);
    assert!(!right_to_left.glyphs.concat().contains('\u{ad}'));
    let letters: usize = texts.concat().chars().filter(|&c| c != '\u{ad}').count();
    assert_eq!(right_to_left.glyphs.concat().chars().count(), letters);
    assert_eq!(right_to_left.replacements.concat(), texts.concat());
}

/// The glyphs stand as on the page, so reading them backwards gives every word,
/// and the tags hold every line as it is read, also each line of a paragraph
/// which was broken.
#[test]
fn right_to_left_words_come_back_from_the_glyphs_and_lines_from_the_tags() {
    let (document, texts) = sample("arabic");
    let read = read(&document);
    let backwards: std::string::String = read.glyphs.iter().rev().flat_map(|t| t.chars()).collect();
    let arabic = |word: &&str| word.chars().all(|c| ('\u{620}'..='\u{65f}').contains(&c));
    let mut words = 0;
    for word in texts.iter().flat_map(|text| text.split(' ')).filter(arabic) {
        assert!(backwards.contains(word), "{word}");
        words += 1;
    }
    assert!(words > 20);
    let letters = |texts: &[std::string::String]| {
        let mut all: Vec<char> = texts.concat().chars().collect();
        all.sort_unstable();
        all
    };
    assert_eq!(letters(&read.glyphs), letters(&texts));
    assert_eq!(read.on_the_pages, 0);
    assert!(
        read.replacements.len() > texts.len(),
        "a paragraph is broken"
    );
    assert_eq!(read.replacements.concat(), texts.concat());
}

/// The East Asian font draws the Korean space with a glyph of its own. The
/// other glyph for a space also draws a joiner after a Korean letter, and would
/// then stand for that letter and the joiner, not for a space.
#[test]
fn a_korean_space_keeps_its_own_glyph() {
    let texts = vec!["전화\u{200c} 번호 안내".to_string()];
    let (mut document, _) = sample("korean");
    document.regional_form = Some(RegionalForm::Korean);
    document.lines = body(&texts, Direction::LeftToRight);
    let spaces = read(&document);
    assert_eq!(spaces.glyphs.iter().filter(|text| *text == " ").count(), 2);
}

/// PDF/UA asks that no heading level be passed over.
#[test]
fn a_heading_without_a_title_before_it_is_of_the_first_level() {
    let (mut document, _) = sample("latin");
    document.lines = body(
        &["Esperienza".into(), "Dal 2019".into()],
        Direction::LeftToRight,
    );
    document.lines[0].style = Style::Heading;
    assert_eq!(read(&document).headings, ["H1"]);
    let title = body(&["Maria Rossi".into()], Direction::LeftToRight);
    document.lines.splice(0..0, title);
    document.lines[0].style = Style::Title;
    assert_eq!(read(&document).headings, ["H1", "H2"]);
}

/// The double dash of a Japanese document alone stays the East Asian one: one
/// font, one glyph for both characters. So a sign moves only for a partner
/// which the document holds.
#[test]
fn a_sign_without_its_partner_keeps_the_east_asian_shape() {
    let fonts_used = |text: &str| {
        let (mut document, _) = sample("japanese");
        document.regional_form = Some(RegionalForm::Japanese);
        document.lines = body(&[text.to_string()], Direction::LeftToRight);
        let Ok(Answer::Written { bytes, .. }) = write(common::fonts(), &document) else {
            panic!("not written");
        };
        let pdf = Pdf::new(bytes).expect("a PDF");
        let page = pdf.pages().iter().next().expect("a page");
        page.resources().fonts.keys().count()
    };
    assert_eq!(fonts_used("東京\u{2015}\u{2015}大阪"), 1);
    assert_eq!(fonts_used("東京\u{2015}\u{2014}大阪"), 2);
    assert_eq!(fonts_used("東京\u{2015}\u{2015}大阪\u{2e3a}"), 2);
}
