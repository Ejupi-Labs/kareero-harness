//! What cannot be written is named, never changed or dropped.

mod common;

use pdf_document::{
    Answer, Direction, Document, FontError, FontSet, Limit, Line, RegionalForm, Style, Unwritable,
    WriteError, write,
};

fn document(language: &str, texts: &[&str]) -> Document {
    Document {
        title: "Maria Rossi CV".into(),
        language: language.into(),
        regional_form: RegionalForm::from_language(language),
        nastaliq: false,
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

#[test]
fn a_missing_or_changed_font_file_is_refused() {
    let folder = std::env::temp_dir().join(format!("pdf-document-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let first = folder.join("NotoSans-Regular.ttf");
    assert!(matches!(
        FontSet::load(&folder),
        Err(FontError::Unreadable(path)) if path == first
    ));
    std::fs::write(&first, b"not the font").expect("a file");
    assert!(matches!(
        FontSet::load(&folder),
        Err(FontError::Changed(path)) if path == first
    ));
    std::fs::remove_dir_all(folder).expect("removed");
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
