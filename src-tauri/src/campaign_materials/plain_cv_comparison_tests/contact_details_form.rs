//! The second way of writing a Word file, and the reader which accepts it.
//! Every person and every value here is invented.
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    contact_details::{self, Details, SaveInput, Stored, TypedDetails},
    packet_export::{
        doc_bytes,
        with_contact_details::{self, cv_lines, letter_lines},
    },
    saved_cv_inspection::{
        contract::ReviewKey,
        plain_content::{
            ContentError, Paragraph as ReadParagraph, Provenance, RetainedReview, ReviewGroup,
            Style, compare_retained_text,
        },
    },
};
use std::{
    env, fs,
    io::{Cursor, Read, Write},
    path::PathBuf,
};
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// The values after a save, as a document would get them.
fn saved(name: &str, email: &str, phone: &str, place: &str, lines: &[&str]) -> Details {
    let folder = tempfile::tempdir().unwrap();
    let typed = TypedDetails {
        name: name.into(),
        email: email.into(),
        phone: phone.into(),
        place: place.into(),
        lines: lines.iter().map(|line| (*line).to_owned()).collect(),
    };
    let input = SaveInput {
        request_id: Uuid::new_v4().to_string(),
        replaces: None,
        details: typed,
    };
    let Ok(Stored::Saved { record }) = contact_details::save(folder.path(), &input) else {
        panic!("the invented details were not saved");
    };
    record.details
}

fn text(style: ParagraphStyle, value: &str) -> Paragraph {
    Paragraph {
        style,
        text: value.to_owned(),
    }
}

fn cv(title: &str, body: &[&str]) -> Vec<Paragraph> {
    std::iter::once(text(ParagraphStyle::Title, title))
        .chain(body.iter().map(|line| text(ParagraphStyle::Body, line)))
        .collect()
}

fn read_style(style: &ParagraphStyle) -> Style {
    match style {
        ParagraphStyle::Title => Style::Title,
        ParagraphStyle::Heading => Style::Heading,
        ParagraphStyle::Body => Style::Body,
    }
}

fn read_paragraphs(lines: &[Paragraph]) -> Vec<ReadParagraph> {
    lines
        .iter()
        .map(|line| ReadParagraph {
            style: read_style(&line.style),
            text: line.text.clone(),
        })
        .collect()
}

/// A review which expects `contact` lines of contact details at `start`.
fn review(lines: &[Paragraph], start: usize, contact: usize) -> RetainedReview {
    let lines = read_paragraphs(lines);
    let groups = [
        (Provenance::Opportunity, &lines[..start]),
        (Provenance::ContactDetails, &lines[start..start + contact]),
        (Provenance::Opportunity, &lines[start + contact..]),
    ]
    .into_iter()
    .filter(|(_, paragraphs)| !paragraphs.is_empty())
    .map(|(provenance, paragraphs)| ReviewGroup {
        provenance,
        paragraphs: paragraphs.to_vec(),
    })
    .collect();
    RetainedReview {
        key: ReviewKey {
            operation_id: Uuid::new_v4().to_string(),
            review_digest: "0".repeat(64),
        },
        groups,
    }
}

fn pairs(lines: &[Paragraph]) -> Vec<(ParagraphStyle, &str)> {
    lines
        .iter()
        .map(|line| (line.style.clone(), line.text.as_str()))
        .collect()
}

/// `value` repeated up to exactly `length` characters, with no space at an end.
fn of_length(value: &str, length: usize) -> String {
    let mut long: String = value.chars().cycle().take(length).collect();
    if long.ends_with(' ') {
        long.pop();
        long.push('x');
    }
    assert_eq!(long.chars().count(), length);
    long
}

struct Sample {
    case: &'static str,
    details: Details,
    title: &'static str,
    body: &'static [&'static str],
}

fn samples() -> Vec<Sample> {
    let long_name = of_length("Maximiliane Example-Testperson ", 150);
    let unbroken_name = of_length("Examplename", 150);
    let long_line = of_length("https://example.invalid/portfolio/", 200);
    let long_words = of_length("Messaging by appointment only ", 200);
    vec![
        Sample {
            case: "accents",
            details: saved(
                "Zoë O’Exämple d'Invented",
                "zoe.o'example@example.invalid",
                "+00 (0)00 000-000",
                "Genève & <Rhône>",
                // The same letters, typed as letter and combining accent.
                &["Zoe\u{308} Exa\u{308}mple", "Signal: \"zoe\" & <co>"],
            ),
            title: "Bakery role",
            body: &["I organized l’atelier — café & stock."],
        },
        Sample {
            case: "arabic",
            details: saved(
                "ليلى المثال",
                "layla@example.invalid",
                "+00 000 000 000",
                "عمّان، الأردن",
                &["واتساب: متاحة صباحًا"],
            ),
            title: "وظيفة في المخبز",
            body: &[
                "رتبت المخزون قبل الوردية، ثم سجلت العدد.",
                "I checked the first crate.",
            ],
        },
        Sample {
            case: "hebrew",
            details: saved(
                "נועה לדוגמה",
                "noa@example.invalid",
                "000-000-0000",
                "חיפה",
                &["זמינה בבקרים (לא בשבת)."],
            ),
            title: "תפקיד במאפייה",
            body: &["שמרתי על המלאי במחסן, ואז רשמתי 12 ארגזים."],
        },
        Sample {
            case: "persian",
            details: saved(
                "مینا نمونه‌پور",
                "mina@example.invalid",
                "",
                "شیراز",
                &["می\u{200c}توانم صبح\u{200c}ها کار کنم."],
            ),
            title: "کار در نانوایی",
            body: &["هر روز موجودی انبار را بررسی می\u{200c}کردم."],
        },
        Sample {
            case: "chinese",
            details: saved(
                "示例明",
                "ming@example.invalid",
                "+00 000 0000 0000",
                "示例市示例路1号",
                &["微信：shili-ming"],
            ),
            title: "面包房职位",
            body: &["我每天早上核对库存，并记录到表格里。"],
        },
        Sample {
            case: "long",
            details: saved(&long_name, "long@example.invalid", "", "", &[&long_line]),
            title: "Bakery role",
            body: &["I checked the first crate for the afternoon shift."],
        },
        Sample {
            case: "unbroken",
            details: saved(&unbroken_name, "", "+00 000", "", &[&long_words]),
            title: "Bakery role",
            body: &["I logged crate 01."],
        },
        Sample {
            case: "no-name",
            details: saved("", "only@example.invalid", "", "", &[]),
            title: "Bakery role",
            body: &["I logged crate 01."],
        },
    ]
}

/// Set `KAREERO_CONTACT_DETAILS_OUTPUT` to keep the files and look at them.
fn keep(name: &str, bytes: &[u8]) {
    if let Some(folder) = env::var_os("KAREERO_CONTACT_DETAILS_OUTPUT") {
        let folder = PathBuf::from(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(name), bytes).unwrap();
    }
}

fn contact_count(details: &Details) -> usize {
    usize::from(details.name.is_some())
        + [&details.email, &details.phone, &details.place]
            .into_iter()
            .flatten()
            .count()
        + details.lines.len()
}

#[test]
fn a_cv_holds_name_details_job_title_and_text_once_each_as_typed() {
    for sample in samples() {
        let Sample {
            case,
            details,
            title,
            body,
        } = sample;
        let lines = cv_lines(&details, &cv(title, body));

        let mut expected = Vec::new();
        if let Some(name) = &details.name {
            expected.push((ParagraphStyle::Title, name.as_str()));
        }
        for value in [&details.email, &details.phone, &details.place]
            .into_iter()
            .flatten()
            .chain(&details.lines)
        {
            expected.push((ParagraphStyle::Body, value.as_str()));
        }
        expected.push((ParagraphStyle::Heading, title));
        expected.extend(body.iter().map(|line| (ParagraphStyle::Body, *line)));
        assert_eq!(pairs(&lines), expected, "{case}");

        let bytes = with_contact_details::doc_bytes(&lines).unwrap();
        keep(&format!("cv-{case}.docx"), &bytes);
        let read =
            compare_retained_text(&bytes, &review(&lines, 0, contact_count(&details))).unwrap();
        assert_eq!(read, read_paragraphs(&lines), "{case}");
    }
}

#[test]
fn a_letter_ends_with_the_name_and_details_after_its_closing() {
    for sample in samples() {
        let Sample {
            case,
            details,
            title,
            body,
        } = sample;
        let letter: Vec<_> = std::iter::once(title)
            .chain(body.iter().copied())
            .chain(["Sincerely,"])
            .map(|line| text(ParagraphStyle::Body, line))
            .collect();
        let lines = letter_lines(&details, &letter);
        assert_eq!(&lines[..letter.len()], letter.as_slice(), "{case}");
        let signature: Vec<_> = details
            .name
            .iter()
            .chain(details.email.iter())
            .chain(details.phone.iter())
            .chain(details.place.iter())
            .chain(&details.lines)
            .map(|value| (ParagraphStyle::Body, value.as_str()))
            .collect();
        assert_eq!(pairs(&lines[letter.len()..]), signature, "{case}");

        let bytes = with_contact_details::doc_bytes(&lines).unwrap();
        keep(&format!("letter-{case}.docx"), &bytes);
        let read = compare_retained_text(
            &bytes,
            &review(&lines, letter.len(), contact_count(&details)),
        )
        .unwrap();
        assert_eq!(read, read_paragraphs(&lines), "{case}");
    }
}

#[test]
fn contact_lines_have_room_beside_the_longest_cv() {
    let details = saved("A", "b", "c", "d", &["e", "f", "g"]);
    let body = vec!["I logged a crate."; 63];
    let lines = cv_lines(&details, &cv("Bakery role", &body));
    assert_eq!(lines.len(), 71);
    let bytes = with_contact_details::doc_bytes(&lines).unwrap();
    assert!(compare_retained_text(&bytes, &review(&lines, 0, 7)).is_ok());

    // One more line of text, or an eighth contact line, is too many.
    let mut longer = lines.clone();
    longer.push(text(ParagraphStyle::Body, "One more."));
    for (lines, contact) in [(&longer, 7), (&longer, 8), (&lines, 8), (&lines, 6)] {
        let bytes = with_contact_details::doc_bytes(lines).unwrap();
        assert!(compare_retained_text(&bytes, &review(lines, 0, contact)).is_err());
    }
}

fn parts(bytes: &[u8]) -> Vec<(String, String)> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut part = archive.by_index(index).unwrap();
            let name = part.name().unwrap().into_owned();
            let mut content = String::new();
            part.read_to_string(&mut content).unwrap();
            (name, content)
        })
        .collect()
}

fn part(bytes: &[u8], name: &str) -> String {
    parts(bytes)
        .into_iter()
        .find(|(part, _)| part == name)
        .unwrap()
        .1
}

fn with_document(bytes: &[u8], document: &str) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in parts(bytes) {
        writer
            .start_file(
                name.as_str(),
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        let content = if name == "word/document.xml" {
            document
        } else {
            &content
        };
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn each_paragraph_states_its_own_direction_and_complex_script_size() {
    let details = saved("נועה לדוגמה", "noa@example.invalid", "+00 000", "", &[]);
    let lines = cv_lines(&details, &cv("2024: מאפייה", &["I logged crate 01."]));
    let bytes = with_contact_details::doc_bytes(&lines).unwrap();
    let document = part(&bytes, "word/document.xml");
    for paragraph in [
        r#"<w:p><w:pPr><w:pStyle w:val="Title"/><w:bidi/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/></w:rPr><w:t xml:space="preserve">נועה לדוגמה</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/></w:rPr><w:t xml:space="preserve">noa@example.invalid</w:t></w:r></w:p>"#,
        // A line without a strong letter is not marked.
        r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/></w:rPr><w:t xml:space="preserve">+00 000</w:t></w:r></w:p>"#,
        // Digits before the first letter do not decide.
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/><w:bidi/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="28"/><w:rtl/></w:rPr><w:t xml:space="preserve">2024: מאפייה</w:t></w:r></w:p>"#,
    ] {
        assert!(document.contains(paragraph), "{paragraph}");
    }
    // The other parts, the style sheet among them, are those of every Word file.
    let present = doc_bytes(&lines).unwrap();
    for (name, content) in parts(&present) {
        if name != "word/document.xml" {
            assert_eq!(part(&bytes, &name), content, "{name}");
        }
    }
}

#[test]
fn any_other_markup_is_refused() {
    let details = saved("נועה לדוגמה", "noa@example.invalid", "", "", &[]);
    let lines = cv_lines(&details, &cv("Bakery role", &["I logged crate 01."]));
    let bytes = with_contact_details::doc_bytes(&lines).unwrap();
    let expected = review(&lines, 0, 2);
    let document = part(&bytes, "word/document.xml");
    assert!(compare_retained_text(&with_document(&bytes, &document), &expected).is_ok());

    let plain_email = r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:t xml:space="preserve">noa@example.invalid</w:t></w:r></w:p>"#;
    let email = r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/></w:rPr><w:t xml:space="preserve">noa@example.invalid</w:t></w:r></w:p>"#;
    for (from, to) in [
        // One direction mark without the other, and none or both against the text.
        ("<w:bidi/>", ""),
        ("<w:rtl/>", ""),
        (
            r#"<w:bidi/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/>"#,
            r#"</w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/>"#,
        ),
        (
            r#"<w:pStyle w:val="Normal"/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/>"#,
            r#"<w:pStyle w:val="Normal"/><w:bidi/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/><w:rtl/>"#,
        ),
        // Sizes, weights, order and other properties.
        (r#"<w:szCs w:val="44"/>"#, r#"<w:szCs w:val="24"/>"#),
        ("<w:bCs/>", ""),
        ("<w:bCs/>", "<w:b/><w:bCs/>"),
        (
            r#"<w:szCs w:val="24"/>"#,
            r#"<w:szCs w:val="24"/><w:vanish/>"#,
        ),
        ("<w:rtl/></w:rPr>", "</w:rPr><w:rtl/>"),
        (
            r#"<w:pStyle w:val="Normal"/>"#,
            r#"<w:pStyle w:val="Normal"/><w:jc w:val="right"/>"#,
        ),
        (r#" xml:space="preserve""#, ""),
        // More runs, links and a paragraph in the other form.
        (
            "</w:t></w:r></w:p>",
            "</w:t></w:r><w:r><w:t>more</w:t></w:r></w:p>",
        ),
        ("<w:p><w:pPr>", "<w:hyperlink/><w:p><w:pPr>"),
        (email, plain_email),
    ] {
        let changed = document.replacen(from, to, 1);
        assert_ne!(changed, document, "{from}");
        assert!(
            matches!(
                compare_retained_text(&with_document(&bytes, &changed), &expected),
                Err(ContentError::UnsupportedDocument)
            ),
            "{from} -> {to}"
        );
    }

    // Each way of writing is accepted only for its own kind of review.
    let present = doc_bytes(&lines).unwrap();
    assert!(compare_retained_text(&present, &review(&lines, 0, 0)).is_ok());
    for (bytes, expected) in [(&present, &expected), (&bytes, &review(&lines, 0, 0))] {
        assert!(matches!(
            compare_retained_text(bytes, expected),
            Err(ContentError::UnsupportedDocument)
        ));
    }
}
