//! What cannot be written is named, never changed or dropped.

mod common;

use pdf_document::{
    Answer, Direction, Document, Limit, Line, RegionalForm, Style, Unwritable, WriteError, write,
};
use sha2::{Digest, Sha256};

fn document(language: &str, texts: &[&str]) -> Document {
    Document {
        title: "Maria Rossi CV".into(),
        language: language.into(),
        regional_form: RegionalForm::from_language(language),
        letter: false,
        lines: texts
            .iter()
            .map(|text| Line {
                style: Style::Body,
                direction: Direction::LeftToRight,
                text: (*text).into(),
            })
            .collect(),
    }
}

fn answer(document: &Document) -> Answer {
    write(common::fonts(), document).expect("an answer")
}

fn unwritable(line: usize, characters: &str) -> Unwritable {
    Unwritable {
        line,
        characters: characters.into(),
    }
}

fn pages(document: &Document) -> usize {
    match answer(document) {
        Answer::Written { bytes, pages } => {
            assert!(bytes.starts_with(b"%PDF-"));
            pages
        }
        other => panic!("{other:?}"),
    }
}

/// Forty lines fill less than one page with the spaces of a CV, and more with
/// those of a letter.
#[test]
fn a_letter_is_written_with_its_wider_spaces() {
    let mut input = document("it", &["Una riga"; 40]);
    assert_eq!(pages(&input), 1);
    input.letter = true;
    assert_eq!(pages(&input), 2);
}

#[test]
fn a_character_no_font_holds_is_named_with_its_line() {
    // A private use character, a tab and a byte order mark.
    let input = document(
        "en",
        &["Maria", "a \u{e000} b \u{e000}", "one\ttwo\u{feff}"],
    );
    assert_eq!(
        answer(&input),
        Answer::MissingCharacters(vec![
            unwritable(1, "\u{e000}"),
            unwritable(2, "\t"),
            unwritable(2, "\u{feff}"),
        ])
    );
}

#[test]
fn a_form_no_font_holds_is_named_and_a_known_one_is_written() {
    assert_eq!(pages(&document("ja", &["葛\u{e0100}城"])), 1);
    assert_eq!(
        answer(&document("ja", &["葛\u{e01ef}城"])),
        Answer::MissingForms(vec![unwritable(0, "葛\u{e01ef}")])
    );
    assert_eq!(
        answer(&document("en", &["ok", "\u{e0100}"])),
        Answer::MissingForms(vec![unwritable(1, "\u{e0100}")])
    );
    // The two selectors for text or colour form belong to any emoji.
    assert_eq!(
        pages(&document("en", &["\u{2764}\u{fe0f} \u{2764}\u{fe0e}"])),
        1
    );
}

#[test]
fn chinese_characters_without_a_regional_form_ask_for_one() {
    let mut input = document("it", &["Maria", "王小明"]);
    assert_eq!(answer(&input), Answer::RegionalFormNeeded(vec![1]));
    input.regional_form = Some(RegionalForm::Taiwan);
    assert_eq!(pages(&input), 1);
}

#[test]
fn too_large_an_input_is_an_answer() {
    let too_large = |texts: &[&str]| answer(&document("en", texts));
    assert_eq!(too_large(&vec!["a"; 2_001]), Answer::TooLarge(Limit::Lines));
    assert_eq!(
        too_large(&[&"a".repeat(10_001)]),
        Answer::TooLarge(Limit::CharactersInALine)
    );
    let long = "a ".repeat(5_000);
    assert_eq!(
        too_large(&[long.as_str(); 11]),
        Answer::TooLarge(Limit::Characters)
    );
    // A letter with many marks and a long chain of joined signs are one cluster.
    for cluster in [
        format!("a{}", "\u{301}".repeat(64)),
        format!("a{}", "\u{200d}".repeat(3_000)),
    ] {
        assert_eq!(
            too_large(&[&cluster]),
            Answer::TooLarge(Limit::CharactersInACluster),
            "{} characters",
            cluster.chars().count()
        );
    }
    assert_eq!(
        too_large(&vec!["a\n"; 2_000]),
        Answer::MissingCharacters((0..2_000).map(|line| unwritable(line, "\n")).collect())
    );
}

#[test]
fn odd_text_ends_in_an_answer_or_a_clear_error() {
    let marks = format!("a{}", "\u{301}".repeat(63));
    for text in [
        marks.as_str(),
        "\u{200d}",
        "\u{301}",
        "\u{202e}abc",
        "\u{2067}\u{2067}\u{2067}x",
        "a\u{ad}b",
        "x\u{200c}",
        "\u{93f}",
        "\u{e33}",
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}",
    ] {
        let found = write(common::fonts(), &document("en", &[text]));
        assert!(
            matches!(
                found,
                Ok(Answer::Written { .. } | Answer::MissingCharacters(_))
                    | Err(WriteError::Library(_))
            ),
            "{text:?}: {found:?}"
        );
    }
    let long = "a".repeat(9_000);
    assert!(pages(&document("en", &[&long])) >= 2);
}

#[test]
fn a_blank_line_and_a_document_without_headings_are_written() {
    assert_eq!(pages(&document("en", &["Maria", "", "   ", "Rossi"])), 1);
    assert_eq!(
        write(common::fonts(), &document("en", &["", " "])),
        Err(WriteError::NoText)
    );
    assert_eq!(
        write(common::fonts(), &document("", &["a"])),
        Err(WriteError::Language)
    );
    let mut untitled = document("en", &["a"]);
    untitled.title = " ".into();
    assert_eq!(write(common::fonts(), &untitled), Err(WriteError::Title));
}

/// The files are compiled in as they are, so this is what holds them to the
/// list: each is the file it names, and no other file of a font stands there.
#[test]
fn every_font_file_is_the_one_the_list_names() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
    let list = std::fs::read(folder.join("sources.json")).expect("the list");
    let list: serde_json::Value = serde_json::from_slice(&list).expect("JSON");
    let mut named = Vec::new();
    for source in list.as_array().expect("a list") {
        let file = source["file"].as_str().expect("a name");
        let data = std::fs::read(folder.join(file)).expect("a font file");
        let digest: String = Sha256::digest(&data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(source["sha256"].as_str(), Some(digest.as_str()), "{file}");
        assert_eq!(source["bytes"].as_u64(), Some(data.len() as u64), "{file}");
        named.push(file.to_string());
    }
    let mut held: Vec<String> = std::fs::read_dir(&folder)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("a file")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .filter(|name| name.ends_with(".ttf") || name.ends_with(".ttc") || name.ends_with(".otf"))
        .collect();
    held.sort();
    named.sort();
    assert_eq!(held, named);
    assert_eq!(named.len(), 111);
}

/// Lines of a tall script stand further apart on the written page: as many
/// which take one page in Latin letters take more.
#[test]
fn tall_scripts_take_more_pages() {
    let pages_of = |language: &str, text: &str| pages(&document(language, &[text; 40]));
    assert_eq!(pages_of("en", "Una riga"), 1);
    for (language, text) in [
        ("bo", "བོད་ཡིག"),
        ("my", "မြန်မာ"),
        ("km", "ខ្មែរ"),
        ("lo", "ລາວ"),
    ] {
        assert_eq!(pages_of(language, text), 2, "{language}");
    }
}

/// More than 100 pages and more than 1 MiB are answers.
#[test]
fn too_many_pages_or_bytes_are_answers() {
    // Titles which each take two lines.
    let title = "W".repeat(50);
    let mut titles = document("en", &[title.as_str(); 2_000]);
    for line in &mut titles.lines {
        line.style = Style::Title;
    }
    assert_eq!(answer(&titles), Answer::TooLarge(Limit::Pages));
    let many = |from: u32| -> String { (from..from + 9_000).filter_map(char::from_u32).collect() };
    assert_eq!(
        answer(&document("ja", &[&many(0x4e00), &many(0x4e00 + 9_000)])),
        Answer::TooLarge(Limit::Bytes)
    );
}

#[test]
fn letters_which_no_one_font_holds_together_are_named() {
    // The font with the Khmer letter has no accent, and the font with the
    // accent has no Khmer letter.
    assert_eq!(
        answer(&document("en", &["\u{1780}\u{301}"])),
        Answer::MissingCharacters(vec![unwritable(0, "\u{1780}\u{301}")])
    );
}

#[test]
fn a_right_to_left_line_takes_every_kind_of_glyph() {
    // Latin, digits, a Chinese character, an emoji and marks on no letter, with
    // fonts whose glyphs can be taken into another and fonts whose cannot.
    let mut input = document(
        "he",
        &[
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}, Excel 2019 (ffi) \u{e9} 漢 \u{2764} \u{301}\u{5d0}\u{5b8}",
        ],
    );
    input.regional_form = Some(RegionalForm::Simplified);
    input.lines[0].direction = Direction::RightToLeft;
    assert_eq!(pages(&input), 1);
    input.lines[0].style = Style::Title;
    assert_eq!(pages(&input), 1);
}

/// Such a tone mark is named also when other marks stand between it and the
/// letter: the file could not be read back.
#[test]
fn a_korean_tone_mark_on_a_latin_letter_is_named() {
    for (language, text, tone) in [
        ("ja", "a\u{301}\u{302e}", "\u{302e}"),
        ("ko", "a\u{301}\u{302e}", "\u{302e}"),
        ("ja", "x\u{301}\u{302f}", "\u{302f}"),
    ] {
        assert_eq!(
            answer(&document(language, &[text])),
            Answer::MissingCharacters(vec![unwritable(0, tone)]),
            "{language} {text:?}"
        );
    }
}
