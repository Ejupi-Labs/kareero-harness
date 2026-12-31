//! Files of the writer changed so that the page shows something else than the
//! file says, or so that reading them costs without end. Each rule of the reader
//! has a change here which it alone refuses, with its reason.

mod common;
#[path = "common/parts.rs"]
mod parts;

use std::time::{Duration, Instant};

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_document::{Answer, Direction, Document, Line, RegionalForm, Style, read, write};

use parts::{Parts, find, refused, repeated_code, written};

const OTHER_TEXT: &str = "replacement text differs from its glyphs";
const MOVED: &str = "text does not stand where it is read";
const IN_THE_WRONG_PLACES: &str = "right-to-left text stands in the wrong places";

const ENGLISH: [&str; 3] = [
    "Paid 1000 euro",
    "John is better than Mary",
    "I am not a thief.",
];

fn english() -> Parts {
    Parts::of(&written("en", Direction::LeftToRight, &ENGLISH))
}

/// What a `TJ` shows: the two bytes of a code as they stand in the string, or a
/// step between two codes.
#[derive(Clone)]
enum Item {
    Code(Vec<u8>),
    Step(String),
}

fn code(item: &Item) -> u16 {
    let Item::Code(written) = item else {
        panic!("a step");
    };
    let mut bytes = Vec::new();
    let mut at = 0;
    while at < written.len() {
        let (byte, length) = byte_of(&written[at..]);
        bytes.push(byte);
        at += length;
    }
    u16::from_be_bytes(bytes.try_into().expect("two bytes"))
}

/// The first byte of a string as it is written, and how long it is there.
fn byte_of(written: &[u8]) -> (u8, usize) {
    match written {
        [b'\\', digit @ b'0'..=b'7', second, third, ..] => (
            (digit - b'0') * 64 + (second - b'0') * 8 + (third - b'0'),
            4,
        ),
        [b'\\', b'n', ..] => (b'\n', 2),
        [b'\\', b'r', ..] => (b'\r', 2),
        [b'\\', b't', ..] => (b'\t', 2),
        [b'\\', b'b', ..] => (8, 2),
        [b'\\', b'f', ..] => (12, 2),
        [b'\\', escaped, ..] => (*escaped, 2),
        [byte, ..] => (*byte, 1),
        [] => panic!("a cut string"),
    }
}

fn items(mut shown: &[u8]) -> Vec<Item> {
    let mut items = Vec::new();
    while let Some(&first) = shown.first() {
        if first == b'(' {
            shown = &shown[1..];
            while shown[0] != b')' {
                let one = byte_of(shown).1;
                let two = byte_of(&shown[one..]).1;
                items.push(Item::Code(shown[..one + two].to_vec()));
                shown = &shown[one + two..];
            }
            shown = &shown[1..];
        } else {
            let end = shown.iter().position(|&b| b == b'(').unwrap_or(shown.len());
            items.push(Item::Step(
                String::from_utf8_lossy(&shown[..end]).into_owned(),
            ));
            shown = &shown[end..];
        }
    }
    items
}

fn show(items: &[Item]) -> Vec<u8> {
    let mut shown = b"[".to_vec();
    for item in items {
        match item {
            Item::Code(code) => {
                shown.push(b'(');
                shown.extend(code);
                shown.push(b')');
            }
            Item::Step(step) => shown.extend(format!(" {step} ").bytes()),
        }
    }
    shown.extend(b"]TJ");
    shown
}

/// Change what the marked sequence `number` of the first page shows.
fn rewritten(parts: &Parts, number: usize, change: impl Fn(Vec<Item>) -> Vec<u8>) -> Vec<u8> {
    let mut parts = parts.clone();
    let page = parts.holding("BDC");
    let body = parts.objects[page].1.as_mut().expect("a stream");
    let from = find(body, format!("/MCID {number}>>BDC").as_bytes()).expect("the line");
    let start = from
        + find(&body[from..], b"Tm\n").map_or_else(
            || find(&body[from..], b"Tm[").expect("its place") + 2,
            |at| at + 3,
        );
    let end = start + find(&body[start..], b"]TJ").expect("its end");
    let shown = change(items(&body[start + 1..end]));
    body.splice(start..end + 3, shown);
    parts.bytes()
}

fn utf16(text: &str) -> String {
    let units: String = text
        .encode_utf16()
        .map(|unit| format!("{unit:04X}"))
        .collect();
    format!("FEFF{units}")
}

/// The codes `from..to` of a line, with a replacement text around them.
fn replaced(parts: &Parts, line: usize, from: usize, to: usize, text: &str) -> Vec<u8> {
    rewritten(parts, line, |items| {
        let at: Vec<usize> = (0..items.len())
            .filter(|&at| matches!(items[at], Item::Code(_)))
            .collect();
        let (from, to) = (at[from], at[to - 1] + 1);
        [
            show(&items[..from]),
            format!("\n/Span<</ActualText<{}>>>BDC\n", utf16(text)).into_bytes(),
            show(&items[from..to]),
            b"\nEMC\n".to_vec(),
            show(&items[to..]),
        ]
        .concat()
    })
}

#[test]
fn another_amount_or_sentence_over_several_glyphs_is_refused() {
    let parts = english();
    // The digits of "1000", which start at the sixth glyph.
    for amount in ["1000000", "0001", "100"] {
        refused(&replaced(&parts, 0, 5, 9, amount), OTHER_TEXT);
    }
    refused(&replaced(&parts, 0, 5, 7, "110"), OTHER_TEXT);
    refused(
        &replaced(&parts, 1, 0, ENGLISH[1].len(), "Mary is better than John"),
        OTHER_TEXT,
    );
    // Also the same text again: the writer replaces no letters of this font.
    refused(&replaced(&parts, 0, 5, 9, "1000"), OTHER_TEXT);
}

/// Two glyphs, the second given a combining accent by the map, with one
/// replacement text which holds what both say.
fn joined(language: &str, line: &str, second: char, text: &str) -> Vec<u8> {
    let parts = Parts::of(&written(language, Direction::LeftToRight, &[line]));
    let entry = format!("> <{:04X}>", u32::from(second));
    let changed = parts.stream("beginbfchar", &entry, "> <0301>");
    replaced(&Parts::of(&changed), 0, 0, 2, text)
}

#[test]
fn only_a_letter_of_the_east_asian_or_emoji_font_is_several_glyphs() {
    // One letter of two glyphs, but of a font whose glyphs carry one each.
    refused(
        &joined("en", "\u{3b1}\u{3b2}", '\u{3b2}', "\u{3b1}\u{301}"),
        OTHER_TEXT,
    );
    // Of the East Asian font, but with an ASCII letter.
    refused(&joined("ja", "ab", 'b', "a\u{301}"), OTHER_TEXT);
}

#[test]
fn a_glyph_cannot_be_read_as_nothing() {
    let parts = english();
    let not = ENGLISH[2].find("not").expect("the word");
    for text in ["", "\u{200b}"] {
        refused(&replaced(&parts, 2, not, not + 1, text), OTHER_TEXT);
    }
    // A space read as a sign which draws nothing still takes its room.
    refused(
        &replaced(&parts, 2, not + 3, not + 4, "\u{200b}"),
        OTHER_TEXT,
    );
    // An invisible sign of the file, read as no text at all.
    let sign = Parts::of(&written("en", Direction::LeftToRight, &["a\u{200b}b"]));
    refused(&replaced(&sign, 0, 1, 2, ""), OTHER_TEXT);
    // One glyph read as more than it shows.
    refused(&replaced(&parts, 2, not, not + 1, "no"), OTHER_TEXT);
}

#[test]
fn widths_which_differ_from_the_font_are_refused() {
    let parts = english();
    let font = parts.holding("/CIDFontType2");
    let head = parts.objects[font].0.clone();
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(']').expect("their end");
    let numbers: Vec<&str> = head[from..to].split(' ').collect();
    let with = |widths: String| {
        let mut changed = parts.clone();
        changed.objects[font].0 = format!("{}{widths}{}", &head[..from], &head[to..]);
        changed.bytes()
    };
    let differs = "a width differs from its font";
    refused(&with(String::new()), differs);
    let mut one = numbers.clone();
    one[5] = "20";
    refused(&with(one.join(" ")), differs);
    let twice = format!("{} 0 0 500", numbers.join(" "));
    refused(&with(twice), "the widths are wrong");
    // Ranges over every code, as often as the file has room.
    let started = Instant::now();
    refused(&with("0 65534 0 ".repeat(80_000)), "the widths are wrong");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn text_drawn_back_over_itself_is_refused() {
    let parts = english();
    // A step of nearly half the size back, as between "i" and "l".
    let back = rewritten(&parts, 1, |mut items| {
        let at = items
            .iter()
            .position(|item| matches!(item, Item::Code(_)))
            .expect("a code");
        items.insert(at + 5, Item::Step("490".into()));
        show(&items)
    });
    refused(&back, MOVED);
    // A step which does not pass the glyph before still covers it.
    let over = rewritten(&parts, 1, |mut items| {
        let at = items
            .iter()
            .position(|item| matches!(item, Item::Code(_)))
            .expect("a code");
        // After the "o", which is wider than the step.
        items.insert(at + 2, Item::Step("350".into()));
        show(&items)
    });
    refused(&over, MOVED);
    // The four digits of the amount, each before the one read earlier.
    let reversed = rewritten(&parts, 0, |items| {
        let mut changed = Vec::new();
        let mut codes = 0;
        for item in items {
            if matches!(item, Item::Code(_)) {
                // A digit of Noto Sans is 572 units wide.
                if (6..9).contains(&codes) {
                    changed.push(Item::Step("1144".into()));
                }
                codes += 1;
            }
            changed.push(item);
        }
        show(&changed)
    });
    refused(&reversed, MOVED);
}

/// The code which the only map of a file gives a character.
fn code_of(parts: &Parts, character: char) -> u16 {
    let map = parts.holding("beginbfchar");
    let map = String::from_utf8_lossy(parts.objects[map].1.as_ref().expect("a stream"));
    let entry = format!("> <{:04X}>", u32::from(character));
    let at = map.find(&entry).expect("an entry");
    u16::from_str_radix(&map[at - 4..at], 16).expect("a code")
}

#[test]
fn digits_words_and_addresses_of_a_right_to_left_line_stand_in_their_places() {
    for (language, line, others) in [
        (
            "ar",
            "الهاتف: 055 1234567",
            &[
                "الهاتف: 055 7654321",
                "الهاتف: 1234567 055",
                "الهاتف: 055 1234576",
                "الهاتف: 0551 234567",
            ][..],
        ),
        (
            "he",
            "ניסיון 2019-2021",
            &["ניסיון 2012-2019", "ניסיון 2021-2019", "2019-2021 ניסיון"],
        ),
        (
            "he",
            "דואר maria@example.com",
            &[
                "דואר maira@example.com",
                "דואר example@maria.com",
                "דואר maria.example@com",
            ],
        ),
        (
            "ar",
            "أعمل في Microsoft Excel منذ سنوات",
            &["أعمل في Excel Microsoft منذ سنوات"],
        ),
    ] {
        let bytes = written(language, Direction::RightToLeft, &[line]);
        let parts = Parts::of(&bytes);
        for other in others {
            let changed = parts
                .clone()
                .head("/ActualText", &utf16(line), &utf16(other));
            refused(&changed, IN_THE_WRONG_PLACES);
        }
    }
    // The same on the page: two digits change places there, not in the tags.
    let parts = Parts::of(&written(
        "ar",
        Direction::RightToLeft,
        &["الهاتف: 055 1234567"],
    ));
    let [one, two] = ['1', '2'].map(|digit| code_of(&parts, digit));
    let swapped = rewritten(&parts, 0, |mut items| {
        let [first, second] = [one, two].map(|wanted| {
            items
                .iter()
                .position(|item| matches!(item, Item::Code(_)) && code(item) == wanted)
                .expect("a digit")
        });
        items.swap(first, second);
        show(&items)
    });
    refused(&swapped, IN_THE_WRONG_PLACES);
}

/// Lines which wrap, with a mark of direction which nothing closes.
#[test]
fn an_unclosed_mark_of_direction_over_wrapped_lines_comes_back() {
    let words = "אבג \u{202d}דהו abc 123 ".repeat(30);
    written("he", Direction::RightToLeft, &[words.trim_end()]);
}

#[test]
fn a_glyph_of_the_east_asian_font_has_its_width_and_an_outline() {
    let parts = Parts::of(&written("ja", Direction::LeftToRight, &["漢字 〜 ～"]));
    let font = parts.holding("/CIDFontType0");
    let head = parts.objects[font].0.clone();
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(']').expect("their end");
    // One width a little smaller than the program gives it.
    let one = head[from..to].replacen(" 1000", " 900", 1);
    assert_ne!(one, head[from..to]);
    for widths in ["", "0 60 200", &one] {
        let mut changed = parts.clone();
        changed.objects[font].0 = format!("{}{widths}{}", &head[..from], &head[to..]);
        refused(&changed.bytes(), "a width differs from its font");
    }
    // The glyph of the space, said to be a letter.
    refused(
        &parts.clone().stream("> <0020>", "> <0020>", "> <0041>"),
        "a glyph has no outline",
    );
    // Two letters, though each is a glyph of this font, are not one.
    refused(&replaced(&parts, 0, 0, 2, "字漢"), OTHER_TEXT);
}

/// The skin tone is a second glyph of the same letter.
#[test]
fn the_text_of_one_letter_of_two_glyphs_counts_once() {
    let parts = Parts::of(&written("zh", Direction::RightToLeft, &["👍🏽 ខ"]));
    let changed = parts
        .clone()
        // Joined, so still one letter.
        .stream("/Span<<", &utf16("👍🏽"), &utf16("👍\u{200d}👍🏽"));
    refused(&changed, OTHER_TEXT);
}

fn page(parts: &Parts) -> (usize, Vec<u8>) {
    let at = parts.holding("BDC");
    (at, parts.objects[at].1.clone().expect("a stream"))
}

#[test]
fn a_stream_ends_with_its_compressed_data_and_within_its_limits() {
    let parts = english();
    let (at, content) = page(&parts);
    let packed = compress_to_vec_zlib(&content, 6);
    let kept = parts.clone().compressed(at, packed.clone()).bytes();
    assert!(read(&kept).is_ok());
    let more = [packed, b"Maria Rossi, born 1990".to_vec()].concat();
    refused(
        &parts.clone().compressed(at, more).bytes(),
        "a stream cannot be decompressed",
    );
    let large = compress_to_vec_zlib(&vec![b' '; (4 << 20) + 1], 9);
    refused(
        &parts.clone().compressed(at, large).bytes(),
        "a stream is too large",
    );
    // Five pages, each within the limit of one stream.
    let lines = vec!["Paid 1000 euro"; 230];
    let mut parts = Parts::of(&written("en", Direction::LeftToRight, &lines));
    let pages: Vec<usize> = (0..parts.objects.len())
        .filter(|&at| {
            let body = parts.objects[at].1.as_deref();
            body.is_some_and(|body| find(body, b"BDC").is_some())
        })
        .collect();
    assert!(pages.len() >= 5, "{}", pages.len());
    for at in pages {
        let mut content = parts.objects[at].1.clone().expect("a stream");
        content.resize((4 << 20) - 1, b' ');
        parts = parts.compressed(at, compress_to_vec_zlib(&content, 9));
    }
    refused(&parts.bytes(), "the streams are too large");
}

#[test]
fn more_glyphs_fonts_or_characters_than_a_file_holds_are_refused() {
    let parts = english();
    let space = code_of(&parts, ' ');
    let many = rewritten(&parts, 0, |_| repeated_code(space, 200_001));
    // Uncompressed it would be larger than any file of the writer.
    let many = Parts::of(&many);
    let (at, content) = page(&many);
    let many = many.compressed(at, compress_to_vec_zlib(&content, 9));
    refused(&many.bytes(), "too many glyphs");

    let mut fonts = parts.clone();
    let resources = fonts.holding("/ProcSet");
    let font = fonts.holding("/Type0");
    let mut names = String::new();
    for copy in 0..257 {
        fonts.objects.push(fonts.objects[font].clone());
        names += &format!("/f{} {} 0 R", 100 + copy, fonts.objects.len());
    }
    fonts.objects[resources].0 = fonts.objects[resources]
        .0
        .replace("/Font<<", &format!("/Font<<{names}"));
    fonts.trailer = fonts.trailer.replacen(
        &format!("/Size {}", parts.objects.len() + 1),
        &format!("/Size {}", fonts.objects.len() + 1),
        1,
    );
    refused(&fonts.bytes(), "too many fonts");

    // Four fonts which share a width for almost every code. Only the East
    // Asian kind takes codes which its program has no glyph for.
    let japanese = Parts::of(&written("ja", Direction::LeftToRight, &["漢字"]));
    let mut wide = japanese.clone();
    let resources = wide.holding("/ProcSet");
    let font = wide.holding("/Type0");
    let descendant = wide.holding("/CIDFontType0");
    let head = wide.objects[descendant].0.clone();
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(']').expect("their end");
    wide.objects[descendant].0 = format!(
        "{}{} 100 65534 0{}",
        &head[..from],
        &head[from..to],
        &head[to..]
    );
    let mut names = String::new();
    for copy in 0..4 {
        wide.objects.push(wide.objects[font].clone());
        names += &format!("/f{} {} 0 R", 100 + copy, wide.objects.len());
    }
    wide.objects[resources].0 = wide.objects[resources]
        .0
        .replace("/Font<<", &format!("/Font<<{names}"));
    wide.trailer = wide.trailer.replacen(
        &format!("/Size {}", japanese.objects.len() + 1),
        &format!("/Size {}", wide.objects.len() + 1),
        1,
    );
    refused(&wide.bytes(), "the fonts state too many widths");

    let long = Parts::of(&written("he", Direction::RightToLeft, &["שלום"]));
    let long = long.head("/ActualText", &utf16("שלום"), &utf16(&"ש".repeat(10_001)));
    refused(&long, "a line is too long");
}

#[test]
fn what_nobody_sees_is_that_of_the_writer_too() {
    let parts = english();
    let metadata = "the metadata says something else";
    for (from, to) in [
        ("<dc:title>", "<dc:creator>Maria</dc:creator><dc:title>"),
        (
            "<pdfuaid:part>",
            "<xmp:CreateDate>2026-01-01</xmp:CreateDate><pdfuaid:part>",
        ),
        ("NPages>1<", "NPages>2<"),
        (">Maria Rossi CV<", ">Another title<"),
        ("<rdf:li>en<", "<rdf:li>it<"),
        ("InstanceID>", "InstanceID>a"),
    ] {
        refused(&parts.clone().stream("xmpmeta", from, to), metadata);
    }
    let settings = "a setting of the file is not that of the writer";
    refused(
        &parts
            .clone()
            .head("/MarkInfo", "/Marked true", "/Marked false"),
        settings,
    );
    refused(
        &parts.clone().head(
            "/MarkInfo",
            "/DisplayDocTitle true",
            "/DisplayDocTitle false",
        ),
        settings,
    );
    // Another text in every place which holds the identifier.
    let from = parts.trailer.find("/ID[(").expect("identifiers") + 5;
    let id = parts.trailer[from..from + 24].to_string();
    let other = Parts::of(&parts.clone().stream(
        "xmpmeta",
        &format!("InstanceID>{id}"),
        "InstanceID>Maria",
    ));
    let mut other =
        Parts::of(&other.stream("xmpmeta", &format!("DocumentID>{id}"), "DocumentID>Maria"));
    other.trailer = other.trailer.replace(&id, "Maria");
    refused(
        &other.bytes(),
        "the identifiers are not those of the writer",
    );
}

#[test]
fn outline_parent_tree_and_margins_are_checked() {
    let parts = english();
    refused(
        &parts
            .clone()
            .head("/Dest", "/Title(Maria Rossi CV)", "/Title(Another)"),
        "the outline differs from the headings",
    );
    let tree = parts.holding("/StructTreeRoot/");
    let head = &parts.objects[tree].0;
    let from = head.find("/Nums[0 ").expect("the tree") + 8;
    let list: usize = head[from..]
        .split(' ')
        .next()
        .and_then(|number| number.parse().ok())
        .expect("a number");
    let mut swapped = parts.clone();
    let names = swapped.objects[list - 1].0.clone();
    let mut names: Vec<&str> = names
        .trim_matches(|c| c == '[' || c == ']')
        .split(" 0 R")
        .map(str::trim)
        .collect();
    names.swap(0, 1);
    swapped.objects[list - 1].0 = format!("[{}]", names.join(" 0 R ").trim_end());
    refused(&swapped.bytes(), "the parent tree differs from the tags");
    for top in ["20", "830"] {
        let mut changed = parts.clone();
        let (at, content) = page(&changed);
        let from = find(&content, b"1 0 0 -1 72 ").expect("a place") + 12;
        let to = from + find(&content[from..], b" Tm").expect("its end");
        let mut content = content;
        content.splice(from..to, top.bytes());
        changed.objects[at].1 = Some(content);
        refused(&changed.bytes(), "text stands outside the margins");
    }
}

/// The codes and steps of the marked sequence `number` of the first page, and
/// where it starts.
fn line_of(parts: &Parts, number: usize) -> (Vec<Item>, f32, f32) {
    let body = page(parts).1;
    let from = find(&body, format!("/MCID {number}>>BDC").as_bytes()).expect("the line");
    let place = from + find(&body[from..], b" Tf 1 0 0 -1 ").expect("its place") + 13;
    let end = place + find(&body[place..], b" Tm").expect("its end");
    let place = String::from_utf8_lossy(&body[place..end]).into_owned();
    let (x, y) = place.split_once(' ').expect("two numbers");
    let start = end + find(&body[end..], b"[").expect("the text") + 1;
    let end = start + find(&body[start..], b"]TJ").expect("its end");
    (
        items(&body[start..end]),
        x.parse().expect("a number"),
        y.parse().expect("a number"),
    )
}

/// The position among the items of the code which is the `count`th of them.
fn at_code(items: &[Item], count: usize) -> usize {
    (0..items.len())
        .filter(|&at| matches!(items[at], Item::Code(_)))
        .nth(count)
        .expect("a code")
}

fn with_step(parts: &Parts, line: usize, after: usize, step: &str) -> Vec<u8> {
    rewritten(parts, line, |mut items| {
        let at = at_code(&items, after) + 1;
        items.insert(at, Item::Step(step.into()));
        show(&items)
    })
}

#[test]
fn words_cannot_change_places_by_steps_in_either_direction() {
    let parts = english();
    let (_, x, y) = line_of(&parts, 1);
    // The space after "John" lower than its line, by less than a line and by
    // more, and what follows back up.
    let space = ENGLISH[1].find(' ').expect("a space");
    for down in [0.66 * 10.5, 1.5 * 10.5] {
        let changed = rewritten(&parts, 1, |items| {
            let at = at_code(&items, space);
            [
                show(&items[..at]),
                format!("\n1 0 0 -1 {} {} Tm\n", x + 30.0, y + down).into_bytes(),
                show(&items[at..=at]),
                format!("\n1 0 0 -1 {} {y} Tm\n", x + 33.0).into_bytes(),
                show(&items[at + 1..]),
            ]
            .concat()
        });
        refused(&changed, MOVED);
    }
    // A space which takes no room, and room where there is no space: a step in
    // thousandths of the size, to the left when positive.
    refused(&with_step(&parts, 1, space, "260"), MOVED);
    refused(&with_step(&parts, 1, 1, "-260"), MOVED);
    // The point of a number under the digit after it.
    let fee = Parts::of(&written("en", Direction::LeftToRight, &["Fee 1.5 percent"]));
    refused(&with_step(&fee, 0, 5, "249.9"), MOVED);
    // A line which starts away from the margin and ends before the other one.
    let (_, _, y) = line_of(&parts, 0);
    let place = |x: f32, y: f32| format!("1 0 0 -1 {x} {y} Tm");
    let first = place(72.0, y);
    let away = parts.clone().stream("BDC", &first, &place(122.0, y));
    refused(&away, MOVED);
}

#[test]
fn lines_keep_their_rows_and_their_order() {
    let parts = english();
    let (_, x, first) = line_of(&parts, 0);
    let (_, _, second) = line_of(&parts, 1);
    let place = |x: f32, y: f32| format!("1 0 0 -1 {x} {y} Tm");
    // The second line beside the first one.
    let beside = parts
        .clone()
        .stream("BDC", &place(x, second), &place(200.0, first));
    refused(&beside, MOVED);
    // Two lines end to end on one row, as if they were one: the "a" is 561
    // thousandths of the size wide.
    let two = Parts::of(&written("en", Direction::LeftToRight, &["a", "a"]));
    let content = page(&two).1;
    let content = String::from_utf8_lossy(&content);
    let heights: Vec<f32> = content
        .split(" Tf 1 0 0 -1 72 ")
        .skip(1)
        .map(|rest| rest.split(' ').next().and_then(|y| y.parse().ok()))
        .map(|y| y.expect("a height"))
        .collect();
    let after = place(72.0 + 0.561 * 10.5, heights[0]);
    let joined = two.stream("BDC", &place(72.0, heights[1]), &after);
    refused(&joined, MOVED);
    // The first line below the second one.
    let below = parts
        .clone()
        .stream("BDC", &place(x, first), &place(x, second + 14.0));
    refused(&below, MOVED);
    // The pages in the other order.
    let lines = vec!["Paid 1000 euro"; 60];
    let pages = Parts::of(&written("en", Direction::LeftToRight, &lines));
    let tree = pages.holding("/Type/Pages");
    let head = pages.objects[tree].0.clone();
    let from = head.find("/Kids[").expect("the pages") + 6;
    let to = from + head[from..].find(']').expect("their end");
    let kids: Vec<&str> = head[from..to].split(" 0 R").map(str::trim).collect();
    let turned = format!("{} 0 R {} 0 R", kids[1], kids[0]);
    let changed = pages.clone().head("/Type/Pages", &head[from..to], &turned);
    refused(&changed, MOVED);
}

#[test]
fn a_map_to_text_holds_nothing_but_the_tables_of_the_writer() {
    let parts = english();
    let reason = "a map to text cannot be read";
    let one = code_of(&parts, '1');
    let table = |kind: &str, entry: String| format!("1 begin{kind}\n{entry}\nend{kind}\n");
    let other = table("bfchar", format!("<{one:04X}> <0039>"));
    let range = table("bfrange", format!("<{one:04X}> <{one:04X}> <0039>"));
    for (from, to) in [
        ("endcmap\n", format!("endcmap\n{other}endcmap\n")),
        ("endcmap\n", format!("endcmap\n{range}")),
        ("endcmap\n", format!("{range}endcmap\n")),
        ("(Adobe) def", "(Adobei def".to_string()),
        ("%%EOF", "%%EOF\n".to_string()),
    ] {
        refused(&parts.clone().stream("beginbfchar", from, &to), reason);
    }
}

#[test]
fn a_name_written_with_codes_is_refused() {
    let parts = english();
    let changed = parts.head("/ProcSet", "/f0 ", "/f#30 ");
    refused(&changed, "a name is written with codes");
}

/// Where the character numbers of a CFF program start.
fn charset_of(program: &[u8]) -> usize {
    // An index is a count, the size of its offsets, the offsets and the data.
    let index = |at: usize| {
        let count = usize::from(u16::from_be_bytes([program[at], program[at + 1]]));
        let size = usize::from(program[at + 2]);
        let offset = |number: usize| {
            let from = at + 3 + number * size;
            program[from..from + size]
                .iter()
                .fold(0, |sum, &byte| sum * 256 + usize::from(byte))
        };
        let data = at + 3 + (count + 1) * size - 1;
        (data + offset(0), data + offset(1), data + offset(count))
    };
    let (_, _, after_names) = index(usize::from(program[2]));
    let (mut at, end, _) = index(after_names);
    let mut operand = 0;
    while at < end {
        let byte = program[at];
        at += 1;
        match byte {
            15 => return operand,
            12 => at += 1,
            0..=21 => {}
            28 => {
                operand = usize::from(u16::from_be_bytes([program[at], program[at + 1]]));
                at += 2;
            }
            29 => {
                let bytes = program[at..at + 4].try_into().expect("four bytes");
                operand = u32::from_be_bytes(bytes) as usize;
                at += 4;
            }
            32..=246 => operand = usize::from(byte) - 139,
            247..=250 => {
                operand = (usize::from(byte) - 247) * 256 + usize::from(program[at]) + 108;
                at += 1;
            }
            _ => at += 1,
        }
    }
    panic!("no character numbers");
}

#[test]
fn other_character_numbers_in_the_east_asian_program_are_refused() {
    let parts = Parts::of(&written("ja", Direction::LeftToRight, &["給与は三百万円"]));
    let descriptor = parts.holding("/FontFile3");
    let head = &parts.objects[descriptor].0;
    let from = head.find("/FontFile3 ").expect("the program") + 11;
    let number: usize = head[from..]
        .split(' ')
        .next()
        .and_then(|number| number.parse().ok())
        .expect("a number");
    let mut changed = parts.clone();
    let program = changed.objects[number - 1].1.as_mut().expect("a stream");
    let at = charset_of(program);
    // The first number of the first range, or of the first glyph, one higher.
    program[at + 2] += 1;
    refused(
        &changed.bytes(),
        "a font program numbers its glyphs otherwise",
    );
}

#[test]
fn a_sign_is_not_read_as_its_mirrored_form() {
    let salary = "Salary > 3000 euro";
    let parts = Parts::of(&written("en", Direction::LeftToRight, &[salary]));
    let at = salary.find('>').expect("the sign");
    refused(&replaced(&parts, 0, at, at + 1, "<"), OTHER_TEXT);
    // The same in the East Asian font, whose glyphs can be read as their
    // mirrored form, in a line which is not read from right to left.
    let parts = Parts::of(&written("ja", Direction::LeftToRight, &[salary]));
    refused(&replaced(&parts, 0, at, at + 1, "<"), OTHER_TEXT);
    let differs = "a line differs from its glyphs";
    for (language, line, other, reason) in [
        ("ar", "الراتب > 3000", "الراتب < 3000", differs),
        ("he", "salary > 3000 שכר", "salary < 3000 שכר", differs),
        // Both brackets turned round: the same signs, in other places.
        ("ar", "الراتب (3000)", "الراتب )3000(", IN_THE_WRONG_PLACES),
    ] {
        let parts = Parts::of(&written(language, Direction::RightToLeft, &[line]));
        let changed = parts.head("/ActualText", &utf16(line), &utf16(other));
        refused(&changed, reason);
    }
}

/// The first code of the marked sequence `line` which the map gives a
/// character, and where it stands among its items.
fn first_of(parts: &Parts, line: usize, character: char) -> (Item, usize) {
    let map = parts.holding("beginbfchar");
    let entry = format!("> <{:04X}>", u32::from(character));
    let (items, _, _) = line_of(parts, line);
    let map = String::from_utf8_lossy(parts.objects[map].1.as_ref().expect("a stream"));
    items
        .iter()
        .enumerate()
        .find_map(|(at, item)| {
            let wanted = matches!(item, Item::Code(_))
                && map.contains(&format!("<{:04X}{entry}", code(item)));
            wanted.then(|| (item.clone(), at))
        })
        .expect("the letter")
}

#[test]
fn a_first_glyph_of_another_letter_is_refused() {
    let differs = "a letter is not drawn as elsewhere";
    for (language, one, other, letter) in [("hi", "करता", "करती", 'त'), ("th", "ข้าว", "ข่าว", 'ข')]
    {
        let parts = Parts::of(&written(language, Direction::LeftToRight, &[one, other]));
        let (_, at) = first_of(&parts, 0, letter);
        let (from_the_other, _) = first_of(&parts, 1, letter);
        let changed = rewritten(&parts, 0, |mut items| {
            assert_ne!(code(&items[at]), code(&from_the_other));
            items[at] = from_the_other.clone();
            show(&items)
        });
        refused(&changed, differs);
    }
}

#[test]
fn many_replacement_texts_are_answered_quickly() {
    // One ideograph, given 64 radicals as its text, and replaced by the 64
    // ideographs drawn alike.
    let parts = Parts::of(&written("ja", Direction::LeftToRight, &["一"]));
    let changed = Parts::of(&parts.clone().stream(
        "beginbfchar",
        "> <4E00>",
        &format!("> <{}>", "2F00".repeat(64)),
    ));
    let (_, content) = page(&changed);
    let from = find(&content, b" Tm").expect("the text") + 3;
    let to = from + find(&content[from..], b"ET").expect("its end");
    let shown = &content[from..to];
    let first = find(shown, b"(").expect("a code");
    let last = shown
        .iter()
        .rposition(|&byte| byte == b')')
        .expect("its end");
    let code = shown[first..=last].to_vec();
    let turned = find(&content, b" Tf ").expect("a font") + 4;
    let place = content[turned..from].to_vec();
    let started = Instant::now();
    for (times, reason) in [(1_500, MOVED), (2_000, "too many characters")] {
        // Each at the same place, so that the margins do not end the reading.
        let one = [
            [b" ".as_slice(), &place].concat(),
            format!("/Span<</ActualText<{}>>>BDC\n", utf16(&"一".repeat(64))).into_bytes(),
            code.clone(),
            b"Tj\nEMC\n".to_vec(),
        ]
        .concat();
        let mut content = content.clone();
        content.splice(from..to, one.repeat(times));
        let at = page(&changed).0;
        let bytes = changed
            .clone()
            .compressed(at, compress_to_vec_zlib(&content, 9));
        refused(&bytes.bytes(), reason);
    }
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn what_the_tags_fonts_and_outline_say_is_that_of_the_writer() {
    let parts = english();
    let outline = "the outline differs from the headings";
    let described = "a font is described otherwise";
    let other_name = parts
        .clone()
        .stream("BDC", "/P<</MCID 0>>", "/Maria<</MCID 0>>");
    refused(&other_name, "marked content has another name");
    for (holding, from, to, reason) in [
        (
            "/RoleMap",
            "/Title/P",
            "/Title/Maria",
            "the tags have other roles",
        ),
        (
            "/S/P/P ",
            "/S/P/P ",
            "/S/P/P 1",
            "a tag names another parent",
        ),
        ("/XYZ", "/XYZ 72 ", "/XYZ 80 ", outline),
        ("/XYZ", " 0]", " 1990]", outline),
        ("/XYZ", " 0]", " 0 (Maria)]", outline),
        ("/Type/Outlines", "/Count 1", "/Count 2", outline),
        ("/Type/Outlines", "/Last ", "/Last 1", outline),
        (
            "/FontDescriptor/",
            "/StemV 95.4",
            "/StemV 19901231",
            described,
        ),
        (
            "/FontDescriptor/",
            "/StemV 95.4",
            "/StemV(Maria)",
            "a number is expected",
        ),
        ("/FontDescriptor/", "+NotoSans", "+MariaRossi", described),
    ] {
        refused(&parts.clone().head(holding, from, to), reason);
    }
    let tree = parts.holding("/StructTreeRoot/");
    let head = &parts.objects[tree].0;
    let from = head.find("/Nums[0 ").expect("the tree") + 8;
    let list = head[from..].split(' ').next().expect("a number");
    let more = format!("/Nums[7 {list} 0 R 8 {list} 0 R 0 ");
    refused(
        &parts.clone().head("/Nums[", "/Nums[0 ", &more),
        "the parent tree differs from the tags",
    );
    // A second size within a line.
    let two = rewritten(&parts, 0, |items| {
        [
            show(&items[..2]),
            b"\n/f0 13 Tf\n".to_vec(),
            show(&items[2..]),
        ]
        .concat()
    });
    refused(&two, "a line has two sizes");
}

#[test]
fn an_outline_of_a_letter_has_a_width() {
    let document = Document {
        title: "Maria Rossi CV".into(),
        language: "ja".into(),
        regional_form: RegionalForm::from_language("ja"),
        letter: false,
        lines: vec![Line {
            style: Style::Title,
            direction: Direction::LeftToRight,
            text: "経歴".into(),
        }],
    };
    let Ok(Answer::Written { bytes, .. }) = write(common::fonts(), &document) else {
        panic!("not written");
    };
    let parts = Parts::of(&bytes);
    let changed = parts.stream("BDC", "0.59999996 w\n", "");
    refused(&changed, "an outline has no width");
}

#[test]
fn a_line_draws_no_more_text_than_it_can_hold() {
    // The space of a right-to-left line, given a long text and shown often.
    let parts = Parts::of(&written("he", Direction::RightToLeft, &["שלום עולם"]));
    let space = code_of(&parts, ' ');
    let long = Parts::of(&parts.clone().stream(
        "beginbfchar",
        "> <0020>",
        &format!("> <{}>", "0020".repeat(64)),
    ));
    let many = rewritten(&long, 0, |_| repeated_code(space, 700));
    refused(&many, "a line is too long");
    // 23 lines of 4,480 characters each.
    let line = "a".repeat(70);
    let lines = vec![line.as_str(); 23];
    let parts = Parts::of(&written("en", Direction::LeftToRight, &lines));
    let longer = parts.stream(
        "beginbfchar",
        "> <0061>",
        &format!("> <{}>", "0061".repeat(64)),
    );
    refused(&longer, "too many characters");
}

#[test]
fn the_table_of_places_and_the_bytes_between_objects_are_exact() {
    let bytes = written("en", Direction::LeftToRight, &ENGLISH);
    let table = find(&bytes, b"\nxref\n").expect("the table") + 1;
    let entry = table + find(&bytes[table..], b" 00000 n\r\n").expect("an entry") - 10;
    // An entry written short, after which other programs, which cut the table
    // into records of 20 bytes, find another place.
    let mut short = bytes.clone();
    let zeros = bytes[entry..].iter().take_while(|&&b| b == b'0').count();
    short.drain(entry..entry + zeros);
    refused(&short, "the table of places is wrong");
    // The same places in other white space.
    let mut spaced = bytes.clone();
    spaced.splice(entry + 18..entry + 20, *b" \n");
    refused(&spaced, "the table of places is wrong");
    // Room between two objects, where a further one could hide.
    let second = find(&bytes, b"2 0 obj").expect("an object");
    let mut apart = bytes.clone();
    apart.splice(second..second, *b"  ");
    refused(&apart, "the objects do not follow one another");
}

/// The number of the object which the entry `key` of a head names.
fn named_in(parts: &Parts, key: &str) -> usize {
    let head = &parts.objects[parts.holding(key)].0;
    let from = head.find(key).expect("the entry") + key.len();
    let number = head[from..].split_whitespace().next();
    number
        .and_then(|number| number.parse::<usize>().ok())
        .expect("a number")
        - 1
}

#[test]
fn a_set_of_glyphs_names_the_glyphs_of_its_font_and_nothing_else() {
    let parts = english();
    let set = named_in(&parts, "/CIDSet ");
    let mut other = parts.clone();
    let length = other.objects[set].1.as_ref().expect("a stream").len();
    other.objects[set].1 = Some(vec![b'M'; length]);
    refused(&other.bytes(), "a font names other glyphs than it has");
    let mut longer = parts.clone();
    let body = longer.objects[set].1.as_mut().expect("a stream");
    body.extend(b"Maria Rossi");
    refused(&longer.bytes(), "a font names other glyphs than it has");
    let mut plain = parts.clone();
    let head = &mut plain.objects[set].0;
    *head = head.replace("/Filter/FlateDecode", "");
    refused(&plain.bytes(), "a stream has another filter");
}

#[test]
fn large_steps_which_cancel_are_refused() {
    let parts = english();
    for (far, back, reason) in [
        (
            "1000000",
            "-1000000",
            "a step is larger than any of the writer",
        ),
        (
            "10000000000000000",
            "-10000000000000000",
            "a number is not written as the writer writes it",
        ),
    ] {
        let changed = rewritten(&parts, 1, |mut items| {
            items.insert(at_code(&items, 5), Item::Step(far.into()));
            items.insert(at_code(&items, 6), Item::Step(back.into()));
            show(&items)
        });
        refused(&changed, reason);
    }
}

#[test]
fn a_page_has_no_parent_of_its_own() {
    let parts = english();
    let page = &parts.objects[parts.holding("/MediaBox")].0;
    let from = page.find("/Parent ").expect("a parent");
    let parent = page[from..from + page[from..].find(" R").expect("its end") + 2].to_string();
    for own in ["/CropBox[0 0 595.276 755]", "/Rotate 180"] {
        let other = format!("/Parent<</Type/Pages{own}>>");
        let changed = parts.clone().head("/MediaBox", &parent, &other);
        refused(&changed, "a page has another parent");
    }
}

/// The width the file states for a code of its only font.
fn width_of(parts: &Parts, code: u16) -> f32 {
    let head = &parts.objects[parts.holding("/CIDFontType2")].0;
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(']').expect("their end");
    let numbers: Vec<f32> = head[from..to]
        .split(' ')
        .map(|number| number.parse().expect("a number"))
        .collect();
    numbers
        .chunks(3)
        .find(|range| (range[0]..=range[1]).contains(&f32::from(code)))
        .map_or(0.0, |range| range[2])
}

#[test]
fn a_word_lower_than_its_line_is_refused() {
    let parts = english();
    let (items, x, y) = line_of(&parts, 1);
    let at = ENGLISH[1].find("Mary").expect("the word");
    let at = at_code(&items, at);
    // Where the word stands, so that only its height differs.
    let before: f32 = items[..at]
        .iter()
        .map(|item| match item {
            Item::Code(_) => width_of(&parts, code(item)),
            Item::Step(step) => -step.trim().parse::<f32>().expect("a step"),
        })
        .sum();
    let lowered = |down: f32| {
        rewritten(&parts, 1, |items| {
            let place = format!(
                "\n1 0 0 -1 {} {} Tm\n",
                x + before / 1000.0 * 10.5,
                y + down
            );
            [show(&items[..at]), place.into_bytes(), show(&items[at..])].concat()
        })
    };
    assert!(read(&lowered(0.0)).is_ok());
    refused(&lowered(0.5 * 10.5), MOVED);
}

/// The code of the `count`th glyph of a line.
fn nth_code(parts: &Parts, line: usize, count: usize) -> Item {
    let items = line_of(parts, line).0;
    items[at_code(&items, count)].clone()
}

#[test]
fn a_glyph_without_an_outline_cannot_stand_for_a_letter() {
    let alone = "a letter without an outline stands on its own";
    // The writer draws "ffi" and "fl" with their first glyph, so the file holds
    // an "i" and an "l" without an outline.
    let line = "Contratto illimitato";
    let parts = Parts::of(&written(
        "it",
        Direction::LeftToRight,
        &[line, "Ufficio flussi e finanza"],
    ));
    let empty_i = nth_code(&parts, 1, 3);
    let empty_l = nth_code(&parts, 1, 9);
    let start = line.find('i').expect("the word");
    for (at, other) in [
        // After a space.
        (start, &empty_i),
        // After another empty glyph, after a space.
        (start + 1, &empty_l),
        // After a letter of another width.
        (start + 2, &empty_l),
    ] {
        let changed = rewritten(&parts, 0, |mut items| {
            if at == start + 1 {
                let before = at_code(&items, start);
                items[before] = empty_i.clone();
            }
            let at = at_code(&items, at);
            assert_ne!(code(&items[at]), code(other));
            items[at] = other.clone();
            show(&items)
        });
        refused(&changed, alone);
    }
    // In Hindi the conjunct of "अन्न" leaves a "न" without an outline.
    let line = "मैं दोषी नहीं हूँ";
    let parts = Parts::of(&written("hi", Direction::LeftToRight, &[line, "अन्न"]));
    let (empty_n, _) = first_of_the_last(&parts, 1, 'न');
    let (_, at) = first_of(&parts, 0, 'न');
    let changed = rewritten(&parts, 0, |mut items| {
        assert_ne!(code(&items[at]), code(&empty_n));
        items[at] = empty_n.clone();
        show(&items)
    });
    refused(&changed, alone);
}

/// The last glyph of a line which the map gives a character.
fn first_of_the_last(parts: &Parts, line: usize, character: char) -> (Item, usize) {
    let map = parts.holding("beginbfchar");
    let entry = format!("> <{:04X}>", u32::from(character));
    let map = String::from_utf8_lossy(parts.objects[map].1.as_ref().expect("a stream"));
    let items = line_of(parts, line).0;
    let at = items
        .iter()
        .rposition(|item| {
            matches!(item, Item::Code(_)) && map.contains(&format!("<{:04X}{entry}", code(item)))
        })
        .expect("the letter");
    (items[at].clone(), at)
}

#[test]
fn a_replacement_text_drops_no_mark_and_keeps_the_order() {
    for (language, line, at, other) in [
        ("en", "Salary ≠ 3000 euro", 7, "="),
        ("de", "schön", 3, "o"),
        ("ja", "かぎ", 1, "か"),
        ("ja", "バイト", 0, "ハ"),
        ("ja", "㉑年", 0, "12"),
    ] {
        let parts = Parts::of(&written(language, Direction::LeftToRight, &[line]));
        refused(&replaced(&parts, 0, at, at + 1, other), OTHER_TEXT);
    }
}

#[test]
fn a_font_keeps_its_name() {
    let parts = Parts::of(&written("th", Direction::LeftToRight, &["ผมขายข้าว"]));
    let renamed = |holding: &[&str], name: &str| {
        let mut changed = parts.clone();
        for holding in holding {
            let at = changed.holding(holding);
            let head = &mut changed.objects[at].0;
            assert!(head.contains("NotoSansThai-Regular"), "{head}");
            *head = head.replace("NotoSansThai-Regular", name);
        }
        changed.bytes()
    };
    let described = "a font is described otherwise";
    let everywhere = ["/Type0", "/CIDFontType2", "/FontName"];
    for name in ["NotoSansCJKjp-Regular", "MariaRossi"] {
        for holding in everywhere {
            refused(&renamed(&[holding], name), described);
        }
        // The kind of its program is not the one of the face.
        refused(&renamed(&everywhere, name), described);
    }
    // Also with the description of the emoji face, whose letters are not asked
    // to be drawn as elsewhere.
    let emoji = Parts::of(&written("en", Direction::LeftToRight, &["🦀"]));
    let described_as_emoji = emoji.objects[emoji.holding("/FontName")].0.clone();
    let name = described_as_emoji
        .split(['+', '/'])
        .find(|part| part.starts_with("NotoEmoji"));
    let name = name.expect("the face");
    let mut changed = Parts::of(&renamed(&everywhere, name));
    describe_as(&mut changed, &described_as_emoji);
    refused(
        &changed.bytes(),
        "a font holds another character than its file",
    );
    // Also with the description of an East Asian face, whose program is of the
    // other kind, under its name.
    let japanese = Parts::of(&written("ja", Direction::LeftToRight, &["漢字"]));
    let described_as_japanese = japanese.objects[japanese.holding("/FontName")].0.clone();
    let mut changed = Parts::of(&renamed(&everywhere, "NotoSansCJKjp-Regular"));
    describe_as(&mut changed, &described_as_japanese);
    refused(&changed.bytes(), described);
}

/// Give the font the values of another description.
fn describe_as(parts: &mut Parts, described: &str) {
    let at = parts.holding("/FontName");
    let keys = [
        "/Flags ",
        "/ItalicAngle ",
        "/Ascent ",
        "/Descent ",
        "/CapHeight ",
        "/StemV ",
    ];
    for key in keys {
        let value = |head: &str| {
            let from = head.find(key).expect("an entry") + key.len();
            let to = from + head[from..].find(['/', '>']).expect("its end");
            from..to
        };
        let head = &mut parts.objects[at].0;
        let new = described[value(described)].to_string();
        head.replace_range(value(head), &new);
    }
}

/// Set every width in a program with TrueType outlines to nothing.
fn without_widths(program: &mut [u8]) {
    let number = |program: &[u8], at: usize| {
        u32::from_be_bytes(program[at..at + 4].try_into().expect("four bytes")) as usize
    };
    let tables = usize::from(u16::from_be_bytes([program[4], program[5]]));
    let record = (0..tables)
        .map(|table| 12 + table * 16)
        .find(|&at| &program[at..at + 4] == b"hmtx")
        .expect("the widths");
    let (from, length) = (number(program, record + 8), number(program, record + 12));
    program[from..from + length].fill(0);
}

#[test]
fn a_letter_without_a_width_is_refused() {
    let mut parts = english();
    let program = named_in(&parts, "/FontFile2 ");
    without_widths(parts.objects[program].1.as_mut().expect("a stream"));
    let font = parts.holding("/CIDFontType2");
    let head = &mut parts.objects[font].0;
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(']').expect("their end");
    head.replace_range(from..to, "");
    refused(&parts.bytes(), "a letter has no width");
}

#[test]
fn entries_without_text_hold_the_value_of_the_writer() {
    let parts = english();
    let other = "an entry is not what the writer writes";
    let tags = "the parent tree differs from the tags";
    let described = "a font is described otherwise";
    let stream = "a stream is described otherwise";
    for (holding, from, to, reason) in [
        ("/MediaBox", "/Tabs/S", "/Tabs(Maria)", other),
        ("/ProcSet", "/ImageB", "/Maria", other),
        ("/Type/Pages", "/Type/Pages", "/Type/Maria", other),
        ("/RoleMap", "/Type/StructTreeRoot", "/Type/Maria", other),
        (
            "/RoleMap",
            "/ParentTreeNextKey 1",
            "/ParentTreeNextKey 1980",
            tags,
        ),
        ("/RoleMap", "/Nums[0 ", "/Nums[5 ", tags),
        (
            "/FontName",
            "/ItalicAngle 0",
            "/ItalicAngle 1980",
            described,
        ),
        ("/FontName", "/Ascent ", "/Ascent 1", described),
        ("/FontName", "/Flags ", "/Flags 1", described),
        ("/CMap", "/Type/CMap", "/Type/Maria", stream),
        ("/CMap", "/WMode 0", "/WMode 1", stream),
        ("/Metadata/", "/Type/Metadata", "/Type/Maria", stream),
    ] {
        refused(&parts.clone().head(holding, from, to), reason);
    }
}

#[test]
fn the_glyphs_under_replacement_texts_count_like_the_texts() {
    // One ideograph with 63 marks as the text of its glyph, shown twice under
    // the same text: the texts stay within their limit, the glyphs do not.
    let parts = Parts::of(&written("ja", Direction::LeftToRight, &["一"]));
    let letter = format!("一{}", "\u{3099}".repeat(63));
    let changed = Parts::of(&parts.clone().stream(
        "beginbfchar",
        "> <4E00>",
        &format!("> <4E00{}>", "3099".repeat(63)),
    ));
    let code = code_of(&parts, '一');
    for (times, reason) in [(700, MOVED), (900, "too many characters")] {
        let (at, mut content) = page(&changed);
        let from = find(&content, b" Tm").expect("the text") + 3;
        let to = from + find(&content[from..], b"ET").expect("its end");
        let size = find(&content, b" Tf ").expect("a font") + 4;
        let place = content[size..from].to_vec();
        // Each at the same place, so that the margins do not end the reading.
        let one = [
            [b" ".as_slice(), &place].concat(),
            format!("/Span<</ActualText<{}>>>BDC\n", utf16(&letter)).into_bytes(),
            repeated_code(code, 2),
            b"\nEMC\n".to_vec(),
        ]
        .concat();
        content.splice(from..to, one.repeat(times));
        let many = changed
            .clone()
            .compressed(at, compress_to_vec_zlib(&content, 9));
        refused(&many.bytes(), reason);
    }
}

#[test]
fn a_font_on_a_page_has_a_name_of_the_writer() {
    // Another program cuts such a name elsewhere, and can find another font.
    for name in [format!("/{}", "f".repeat(255)), "/g0".into(), "/f".into()] {
        let mut parts = english();
        let resources = parts.holding("/ProcSet");
        let head = &mut parts.objects[resources].0;
        *head = head.replace("/f0 ", &format!("{name} "));
        let (at, content) = page(&parts);
        let content = String::from_utf8(content).expect("text");
        parts.objects[at].1 = Some(content.replace("/f0 ", &format!("{name} ")).into_bytes());
        refused(&parts.bytes(), "a font has another name on its page");
    }
}

#[test]
fn two_steps_do_not_stand_in_a_row() {
    let parts = english();
    for (between, reason) in [
        (vec![], "two steps stand in a row"),
        // An empty string between them is none of the writer either.
        (vec![Item::Code(Vec::new())], "text cannot be read"),
    ] {
        let changed = rewritten(&parts, 1, |mut items| {
            let at = at_code(&items, 5);
            let steps = [
                vec![Item::Step("1".into())],
                between.clone(),
                vec![Item::Step("-1".into())],
            ];
            items.splice(at..at, steps.concat());
            show(&items)
        });
        refused(&changed, reason);
    }
}

/// A compressed stream of `content`, followed by one more block which the
/// caller gives, and the checksum of `decompressed`.
fn with_a_block(content: &[u8], block: &[u8], decompressed: &[u8]) -> Vec<u8> {
    let length = u16::try_from(content.len()).expect("a short page");
    // The header, and a block which holds the content as it is.
    let mut data = vec![0x78, 0x9c, 0];
    data.extend(length.to_le_bytes());
    data.extend((!length).to_le_bytes());
    data.extend(content);
    data.extend(block);
    let (mut low, mut high) = (1_u32, 0_u32);
    for &byte in decompressed {
        low = (low + u32::from(byte)) % 65_521;
        high = (high + low) % 65_521;
    }
    data.extend((high << 16 | low).to_be_bytes());
    data
}

/// Bits in the order of a compressed stream, each value from its lowest bit.
fn packed(values: &[(u32, u32)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut at = 0;
    for &(value, length) in values {
        for bit in 0..length {
            if at % 8 == 0 {
                bytes.push(0);
            }
            *bytes.last_mut().expect("a byte") |= u8::from(value >> bit & 1 == 1) << (at % 8);
            at += 1;
        }
    }
    bytes
}

#[test]
fn a_stream_which_zlib_refuses_is_refused() {
    let parts = english();
    let (at, content) = page(&parts);
    // Three bytes copied from 32768 back, before the start of the data. The
    // codes of this block are written from their highest bit.
    let too_far = packed(&[
        (1, 1),
        (1, 2),
        (0b100_0000, 7),
        (0b1_0111, 5),
        (8191, 13),
        (0, 7),
    ]);
    // A block whose one distance has a code of two bits.
    let mut block = vec![(1, 1), (2, 2), (0, 5), (0, 5), (14, 4)];
    // The lengths of the codes of the lengths: of "138 times none", of 1 and of 2.
    block.extend((0..18).map(|index| {
        let length = match index {
            2 => 1,
            15 | 17 => 2,
            _ => 0,
        };
        (length, 3)
    }));
    // 256 symbols without a code, the end with one bit, the distance with two.
    block.extend([(0, 1), (127, 7), (0, 1), (107, 7)]);
    block.extend([(0b01, 2), (0b11, 2), (0, 1)]);
    let zeros = [content.as_slice(), &[0; 3]].concat();
    for stream in [
        with_a_block(&content, &too_far, &zeros),
        with_a_block(&content, &packed(&block), &content),
    ] {
        refused(
            &parts.clone().compressed(at, stream).bytes(),
            "a stream cannot be decompressed",
        );
    }
    // The same with a last block which holds nothing is read.
    let sound = with_a_block(&content, &[1, 0, 0, 0xff, 0xff], &content);
    assert!(read(&parts.clone().compressed(at, sound).bytes()).is_ok());
}

#[test]
fn many_empty_glyphs_of_one_letter_are_answered_quickly() {
    let parts = Parts::of(&written("hi", Direction::LeftToRight, &["अन्न"; 10]));
    let virama = code_of(&parts, '\u{94d}');
    let mut changed = parts.clone();
    for line in 0..10 {
        changed = Parts::of(&rewritten(&changed, line, |mut items| {
            let at = items
                .iter()
                .position(|item| matches!(item, Item::Code(_)) && code(item) == virama)
                .expect("the sign");
            let step = Item::Step(width_of(&parts, virama).to_string());
            let pair = [items[at].clone(), step];
            let many = pair.iter().cycle().take(2 * 9_900).cloned();
            items.splice(at..at, many);
            show(&items)
        }));
    }
    let (at, content) = page(&changed);
    let bytes = changed
        .compressed(at, compress_to_vec_zlib(&content, 9))
        .bytes();
    let started = Instant::now();
    assert!(read(&bytes).is_ok());
    // Walked again for each of them it takes minutes.
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_whole_number_is_written_without_a_point() {
    let mut parts = english();
    let font = parts.holding("/CIDFontType2");
    let head = &mut parts.objects[font].0;
    let from = head.find("/W[").expect("widths") + 3;
    let to = from + head[from..].find(' ').expect("the first code");
    head.insert_str(to, ".0");
    refused(&parts.bytes(), "a whole number is expected");
    let mut bytes = written("en", Direction::LeftToRight, &ENGLISH);
    let from = find(&bytes, b"/Length ").expect("a length") + 8;
    let digits = bytes[from..].iter().position(|byte| !byte.is_ascii_digit());
    bytes.insert(from + digits.expect("its end"), b'.');
    refused(&bytes, "a stream does not state its length");
}

#[test]
fn an_unknown_character_reference_in_the_metadata_is_refused() {
    for hidden in ["&born 1980;", "&", "&#xD800;"] {
        let changed = english().stream(
            "<dc:title>",
            "Maria Rossi CV</rdf:li>",
            &format!("Maria Rossi CV{hidden}</rdf:li>"),
        );
        refused(&changed, "the metadata says something else");
    }
}

#[test]
fn a_position_of_text_far_from_the_page_is_refused() {
    let mut parts = english();
    let (at, mut content) = page(&parts);
    let end = find(&content, b" Tm").expect("a place");
    let turned = content[..end]
        .windows(3)
        .rposition(|bytes| bytes == b"-1 ")
        .expect("a text position");
    content.splice(turned + 3..turned + 3, *b"20000");
    parts.objects[at].1 = Some(content);
    refused(&parts.bytes(), "a place is far from the page");
}
