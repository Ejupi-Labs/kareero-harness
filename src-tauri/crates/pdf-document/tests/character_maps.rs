//! What a reader gets which has only the map from glyphs to text, as Firefox
//! does: each letter once and, from left to right, in the order of reading. It
//! fails when a letter of several glyphs carries its whole text on each of them.

mod common;

use std::path::Path;

use hayro_cmap::{BfString, CMap};
use hayro_syntax::Pdf;
use hayro_syntax::content::ops::TypedInstruction;
use hayro_syntax::object::{Array, Dict, Object, Stream, String as PdfString};
use pdf_document::{Answer, Direction, Document, Line, RegionalForm, Style, write};
use serde_json::Value;

struct Read {
    /// The text of every glyph, in the order in which the pages draw them.
    glyphs: Vec<String>,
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
        nastaliq: false,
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
                        _ => None,
                    })
                    .collect(),
                // No page holds replacement text or a reversed sequence.
                TypedInstruction::BeginMarkedContentWithProperties(marked) => {
                    assert_ne!(marked.0.as_ref(), b"ReversedChars");
                    let properties = format!("{:?}", marked.1);
                    assert!(!properties.contains("ActualText"), "{properties}");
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
    replaced(&tree, &mut replacements);
    Read {
        glyphs,
        replacements,
    }
}

fn replaced(element: &Dict<'_>, found: &mut Vec<String>) {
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
            replaced(&kid, found);
        }
    } else if let Some(kid) = element.get::<Dict<'_>>(b"K") {
        replaced(&kid, found);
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
    }
}

/// An invisible character is drawn with the space glyph. It must not take the
/// place of the spaces, whatever stands around it.
#[test]
fn an_invisible_character_takes_no_space_with_it() {
    for sign in ['\u{ad}', '\u{200b}', '\u{200e}', '\u{202a}', '\u{2060}'] {
        let texts = vec![
            // Before the first space of the document.
            format!("{sign}+39 055 1234567\u{202c} e posta"),
            "Impiegata amministrativa a Firenze".to_string(),
        ];
        let (mut document, _) = sample("latin");
        document.lines = body(&texts, Direction::LeftToRight);
        let read = read(&document);
        assert_eq!(read.glyphs.concat(), texts.concat(), "{sign:?}");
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
    assert!(
        read.replacements.len() > texts.len(),
        "a paragraph is broken"
    );
    assert_eq!(read.replacements.concat(), texts.concat());
}
