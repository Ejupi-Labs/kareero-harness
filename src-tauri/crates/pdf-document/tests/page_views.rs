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

/// How many letters an image shows: the shapes which are filled and have a line
/// to fill, so without the spaces. Every shape, filled or for the thin outline of
/// a letter drawn around, is in the colour of the text.
fn shapes(image: &str) -> usize {
    let mut drawing = HashSet::new();
    let mut filled = Vec::new();
    for tag in image.split('<').skip(1) {
        let value = |name: &str| {
            tag.split_once(&format!(" {name}=\""))
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(value, _)| value)
        };
        match tag.split([' ', '>']).next() {
            // The paper.
            Some("rect") => assert_eq!(value("fill"), Some("#ffffff")),
            Some("use") => match (value("fill"), value("stroke")) {
                (Some("#222222"), None) => {
                    filled.push(value("xlink:href").expect("a shape to fill"));
                }
                (Some("none"), Some("#222222")) => {}
                colours => panic!("a shape in {colours:?}"),
            },
            // A path draws only where one of the shapes above takes it.
            _ => {
                assert_eq!((value("fill"), value("stroke")), (None, None));
                if let (Some(name), Some(line)) = (value("id"), value("d"))
                    && !line.is_empty()
                {
                    drawing.insert(name);
                }
            }
        }
    }
    filled
        .iter()
        .filter(|name| {
            name.strip_prefix('#')
                .is_some_and(|name| drawing.contains(name))
        })
        .count()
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
            for image in &images {
                needs_nothing_from_outside(image);
                assert!(shapes(image) > 0, "{name} {kind}");
            }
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
fn a_line_of_letters_has_one_shape_for_each() {
    // No two of these letters are drawn as one.
    let line = "Answers the phone and plans the week for a team, 2021 - 2026.";
    let texts = vec![line.to_string(); 60];
    let mut document = lines("en", Style::Body, &texts);
    document.lines[0].style = Style::Title;
    document.lines[1].style = Style::Heading;
    let (bytes, pages) = file(&document);
    assert!(pages > 1);
    let letters = |text: &str| text.chars().filter(|letter| *letter != ' ').count();
    let drawn: usize = page_images(&bytes)
        .expect("images")
        .iter()
        .map(|image| shapes(image))
        .sum();
    assert_eq!(drawn, texts.iter().map(|text| letters(text)).sum::<usize>());
}

/// The letters of every page of the committed files: as many as the glyphs with
/// an outline which the page of the file draws. A later version of the drawing
/// library which leaves one out changes a number here.
const SHAPES: [(&str, &[usize]); 7] = [
    ("arabic-cv", &[213]),
    ("chinese-pages", &[2896, 2880]),
    ("english-cv", &[1134, 1224, 71]),
    ("hebrew-mixed", &[80]),
    ("hindi-letter", &[145]),
    ("japanese-letter", &[142]),
    ("thai-cv", &[221]),
];

#[test]
fn the_committed_files_of_version_1_have_images() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/written_by_version_1");
    let files = std::fs::read_dir(&folder)
        .expect("the folder")
        .map(|entry| entry.expect("a file").path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "pdf"))
        .count();
    assert_eq!(files, SHAPES.len());
    for (name, expected) in SHAPES {
        let bytes = std::fs::read(folder.join(format!("{name}.pdf"))).expect("a file");
        let drawn: Vec<usize> = page_images(&bytes)
            .expect("images")
            .iter()
            .map(|image| {
                needs_nothing_from_outside(image);
                shapes(image)
            })
            .collect();
        assert_eq!(drawn, expected, "{name}");
    }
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

/// The TrueType program `program` with `levels` of its glyphs made of eight of
/// the next one each, so that the first one has eight to the power of `levels`
/// parts.
fn made_of_each_other(program: &[u8], levels: usize) -> Vec<u8> {
    let number = |at: usize, size: usize| {
        program[at..at + size]
            .iter()
            .fold(0, |number, &byte| number << 8 | usize::from(byte))
    };
    let entry = |tag: &[u8]| {
        (0..number(4, 2))
            .map(|entry| 12 + 16 * entry)
            .find(|&entry| &program[entry..entry + 4] == tag)
            .expect("a table")
    };
    let table = |tag: &[u8]| number(entry(tag) + 8, 4);
    let long = number(table(b"head") + 50, 2) != 0;
    let size = if long { 4 } else { 2 };
    let place =
        |glyph: usize| number(table(b"loca") + glyph * size, size) * if long { 1 } else { 2 };
    let mut glyphs: Vec<Vec<u8>> = (0..number(table(b"maxp") + 4, 2))
        .map(|glyph| program[table(b"glyf")..][place(glyph)..place(glyph + 1)].to_vec())
        .collect();
    // Glyphs with an outline of their own, the sign for a missing one aside.
    // The chain starts with the first of them, which is tried first, and ends in
    // the longest of the rest: all the others come to be made of that one.
    let mut chain: Vec<usize> = (1..glyphs.len())
        .filter(|&glyph| glyphs[glyph].first().is_some_and(|&first| first < 0x80))
        .collect();
    assert!(chain.len() > levels, "too few glyphs");
    let rest = chain.split_off(levels);
    chain.extend(rest.into_iter().max_by_key(|&glyph| glyphs[glyph].len()));
    for pair in chain.windows(2) {
        let mut composite = vec![0xff, 0xff];
        composite.extend_from_slice(&glyphs[chain[levels]][2..10]);
        for part in 0..8 {
            // The places are numbers of one byte, and more parts follow.
            let flags: u16 = if part < 7 { 0x0022 } else { 0x0002 };
            composite.extend(flags.to_be_bytes());
            composite.extend((pair[1] as u16).to_be_bytes());
            composite.extend([0, 0]);
        }
        glyphs[pair[0]] = composite;
    }

    // Both tables again, at the end, with places of four bytes.
    let mut made = program.to_vec();
    made[table(b"head") + 50..table(b"head") + 52].copy_from_slice(&[0, 1]);
    let (mut glyf, mut loca) = (Vec::new(), 0_u32.to_be_bytes().to_vec());
    for glyph in glyphs {
        glyf.extend(glyph);
        loca.extend((glyf.len() as u32).to_be_bytes());
    }
    for (tag, data) in [(b"glyf", glyf), (b"loca", loca)] {
        made.resize(made.len().next_multiple_of(4), 0);
        let at = entry(tag);
        let start = made.len() as u32;
        made[at + 8..at + 12].copy_from_slice(&start.to_be_bytes());
        made[at + 12..at + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
        made.extend(data);
    }
    made
}

#[test]
fn glyphs_made_of_each_other_many_times_over_are_an_ordinary_error() {
    let parts = Parts::of(&written(
        "en",
        Direction::LeftToRight,
        &["abcdefghjklmnop @&%"],
    ));
    let program = parts
        .objects
        .iter()
        .position(|(_, stream)| {
            stream
                .as_ref()
                .is_some_and(|body| body.starts_with(&[0, 1, 0, 0]))
        })
        .expect("a TrueType program");
    let with_levels = |levels| {
        let mut changed = parts.clone();
        let body = changed.objects[program].1.as_mut().expect("a stream");
        *body = made_of_each_other(body, levels);
        changed.bytes()
    };
    // 512 parts are drawn.
    assert!(page_images(&with_levels(3)).is_ok());
    // 134 million parts: without a limit the process would ask for tens of
    // gigabytes and be stopped.
    assert_eq!(
        page_images(&with_levels(9)),
        Err(NoPageImages::CannotBeDrawn)
    );
}
