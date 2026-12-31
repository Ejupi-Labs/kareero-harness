//! The pages of a file as images. With `KAREERO_PDF_OUT` set, the files of the
//! samples and their images are written there, to be compared with other
//! programs.

mod common;
#[path = "common/parts.rs"]
mod parts;
#[path = "common/samples.rs"]
mod samples;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use pdf_document::{
    Answer, Direction, Document, Line, MOST_BYTES_IN_A_PAGE_IMAGE, MOST_BYTES_IN_ALL_PAGE_IMAGES,
    NoPageImages, Refusal, RegionalForm, Style, page_images, write,
};
use serde_json::Value;

use parts::{Parts, find, written};
use samples::document;

/// The image holds only the elements and attributes which draw shapes of its
/// own, so it has no script, link, handler, foreign object or address.
fn needs_nothing_from_outside(image: &str) {
    const ELEMENTS: [&str; 5] = ["svg", "rect", "use", "defs", "path"];
    const ATTRIBUTES: [&str; 14] = [
        "viewBox",
        "width",
        "height",
        "xmlns",
        "xmlns:xlink",
        "xlink:href",
        "transform",
        "id",
        "d",
        "fill",
        "stroke",
        "stroke-width",
        "stroke-miterlimit",
        "stroke-linejoin",
    ];
    let mut names = HashSet::new();
    let mut wanted = Vec::new();
    let mut tags = image.split('<');
    assert_eq!(tags.next(), Some(""), "text before the image");
    for tag in tags {
        let (tag, after) = tag.split_once('>').expect("a tag ends");
        assert!(after.trim().is_empty(), "text between the elements");
        let tag = tag.trim_start_matches('/').trim_end_matches('/');
        let (element, mut rest) = tag.split_once(' ').unwrap_or((tag, ""));
        assert!(ELEMENTS.contains(&element), "element {element}");
        while let Some((name, value)) = rest.split_once("=\"") {
            let (value, more) = value.split_once('"').expect("a value ends");
            let name = name.trim();
            assert!(ATTRIBUTES.contains(&name), "attribute {name}");
            match name {
                "xlink:href" => wanted.push(value.strip_prefix('#').expect("a place inside")),
                "id" => {
                    names.insert(value);
                }
                "xmlns" => assert_eq!(value, "http://www.w3.org/2000/svg"),
                "xmlns:xlink" => assert_eq!(value, "http://www.w3.org/1999/xlink"),
                _ => assert!(!value.contains(':') && !value.contains("url"), "{name}"),
            }
            rest = more;
        }
        assert!(rest.trim().is_empty(), "an attribute without a value");
    }
    assert!(wanted.iter().all(|name| names.contains(name)));
    assert!(
        image.contains("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>"),
        "the paper is white"
    );
}

fn file(document: &Document) -> (Vec<u8>, usize) {
    match write(common::fonts(), document) {
        Ok(Answer::Written { bytes, pages }) => (bytes, pages),
        other => panic!("not written: {other:?}"),
    }
}

/// Body lines, or title lines, of one text each.
fn lines(language: &str, style: Style, texts: &[String]) -> Document {
    Document {
        title: "Maria Rossi CV".into(),
        language: language.into(),
        regional_form: RegionalForm::from_language(language),
        letter: false,
        lines: texts
            .iter()
            .map(|text| Line {
                style,
                direction: Direction::LeftToRight,
                text: text.clone(),
            })
            .collect(),
    }
}

#[test]
fn every_sample_page_is_an_image_which_needs_nothing_else() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    let out = std::env::var_os("KAREERO_PDF_OUT")
        .filter(|out| !out.is_empty())
        .map(PathBuf::from);
    for entry in std::fs::read_dir(samples).expect("the samples") {
        let path = entry.expect("a sample").path();
        let sample: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("a sample")).expect("JSON");
        let name = sample["sample"].as_str().expect("a name");
        for kind in ["cv", "letter"] {
            let (bytes, pages) = file(&document(&sample, kind));
            let images = page_images(&bytes).expect("images");
            assert_eq!(images.len(), pages, "{name} {kind}");
            images
                .iter()
                .for_each(|image| needs_nothing_from_outside(image));
            assert_eq!(page_images(&bytes), Ok(images.clone()), "{name} {kind}");
            if let Some(out) = &out {
                std::fs::create_dir_all(out).expect("the output folder");
                std::fs::write(out.join(format!("{name}-{kind}.pdf")), &bytes).expect("a file");
                for (number, image) in images.iter().enumerate() {
                    let file = out.join(format!("{name}-{kind}-{}.svg", number + 1));
                    std::fs::write(file, image).expect("a file");
                }
            }
        }
    }
}

#[test]
fn the_committed_files_of_version_1_have_images() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/written_by_version_1");
    let mut files = 0;
    for entry in std::fs::read_dir(folder).expect("the folder") {
        let path = entry.expect("a file").path();
        if path.extension().is_some_and(|ending| ending == "pdf") {
            let images = page_images(&std::fs::read(&path).expect("a file")).expect("images");
            images
                .iter()
                .for_each(|image| needs_nothing_from_outside(image));
            files += 1;
        }
    }
    assert!(files > 0);
}

#[test]
fn a_three_page_chinese_cv_has_small_images() {
    let sentences = [
        "我负责一个小团队的日常工作，安排每周的值班和交接。",
        "我核对订单并回复客户，整理发票，跟进尚未付款的账目。",
        "2021 - 2026，办公室主管，塔姆萨里公司，维尔莫拉市。",
        "熟练使用电子表格、库存系统和电子邮件，能够独立撰写报告。",
        "我培训新同事，编写操作说明，并在每月会议上介绍改进建议。",
    ];
    let texts: Vec<String> = (0..110).map(|line| sentences[line % 5].into()).collect();
    let (bytes, pages) = file(&lines("zh-Hans", Style::Body, &texts));
    assert_eq!(pages, 3);
    let images = page_images(&bytes).expect("images");
    let all: usize = images.iter().map(String::len).sum();
    assert!(all < 1 << 20, "{all} bytes");
}

#[test]
fn a_file_which_the_reader_does_not_accept_has_no_images() {
    assert_eq!(
        page_images(b"%PDF-1.7 of another program"),
        Err(NoPageImages::Refused(Refusal::NotByThisWriter))
    );
    // A page of another size.
    let parts = Parts::of(&written("en", Direction::LeftToRight, &["a b"]));
    for size in ["100000 100000", "0 0"] {
        let other = parts.clone().head("/MediaBox", "595.276 841.89", size);
        assert!(matches!(
            page_images(&other),
            Err(NoPageImages::Refused(Refusal::Refused(_)))
        ));
    }
}

/// Where the outlines of the program in `object` stand, and where the first
/// glyph which has one starts among them.
fn outlines_of(program: &[u8]) -> (usize, usize) {
    let number = |at: usize, size: usize| {
        program[at..at + size]
            .iter()
            .fold(0, |number, &byte| number << 8 | usize::from(byte))
    };
    let table = |tag: &[u8]| {
        (0..number(4, 2))
            .map(|entry| 12 + 16 * entry)
            .find(|&entry| &program[entry..entry + 4] == tag)
            .map(|entry| number(entry + 8, 4))
            .expect("a table")
    };
    let long = number(table(b"head") + 50, 2) != 0;
    let size = if long { 4 } else { 2 };
    let place =
        |glyph: usize| number(table(b"loca") + glyph * size, size) * if long { 1 } else { 2 };
    let glyph = (0..number(table(b"maxp") + 4, 2))
        .find(|&glyph| place(glyph + 1) > place(glyph))
        .expect("a glyph with an outline");
    (table(b"glyf"), place(glyph))
}

#[test]
fn a_damaged_font_is_an_ordinary_error() {
    let bytes = written("en", Direction::LeftToRight, &["a b"]);
    let parts = Parts::of(&bytes);
    let program = parts
        .objects
        .iter()
        .position(|(_, stream)| {
            stream
                .as_ref()
                .is_some_and(|body| body.starts_with(&[0, 1, 0, 0]))
        })
        .expect("a TrueType program");
    let body = parts.objects[program].1.clone().expect("a stream");
    let (glyphs, first) = outlines_of(&body);

    // One outline with more contours than its bytes can hold. The reader does
    // not look inside, and the letter would be missing from the page.
    let mut one = parts.clone();
    let damaged = one.objects[program].1.as_mut().expect("a stream");
    damaged[glyphs + first..glyphs + first + 2].copy_from_slice(&[0x7f, 0xff]);
    assert_eq!(page_images(&one.bytes()), Err(NoPageImages::CannotBeDrawn));

    // A program cut short is already refused by the reader.
    let mut cut = parts.clone();
    cut.objects[program]
        .1
        .as_mut()
        .expect("a stream")
        .truncate(40);
    assert!(matches!(
        page_images(&cut.bytes()),
        Err(NoPageImages::Refused(_))
    ));

    // A program which the drawing library does not load: nothing of its text
    // would be drawn.
    let mut unloadable = parts;
    let damaged = unloadable.objects[program].1.as_mut().expect("a stream");
    let at = find(&damaged[..400], b"post").expect("the post table");
    let post = u32::from_be_bytes(damaged[at + 8..at + 12].try_into().expect("four bytes"));
    damaged[post as usize..post as usize + 4].copy_from_slice(&[0, 9, 0, 0]);
    assert_eq!(
        page_images(&unloadable.bytes()),
        Err(NoPageImages::CannotBeDrawn)
    );
}

#[test]
fn very_many_shapes_are_an_ordinary_error() {
    // Every page holds its own copy of each shape, and these are intricate.
    let emoji: Vec<char> = (0x1F300..0x1F64F).filter_map(char::from_u32).collect();
    let texts: Vec<String> = (0..600)
        .map(|line| {
            (0..30)
                .map(|at| emoji[(line * 30 + at) % emoji.len()])
                .collect()
        })
        .collect();
    let (bytes, pages) = file(&lines("en", Style::Body, &texts));
    assert!(pages > MOST_BYTES_IN_ALL_PAGE_IMAGES / MOST_BYTES_IN_A_PAGE_IMAGE);
    assert_eq!(page_images(&bytes), Err(NoPageImages::TooLarge));
}
