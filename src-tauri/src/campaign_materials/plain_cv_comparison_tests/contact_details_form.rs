//! The second way of writing a Word file, and the reader which accepts it.
//! Every person and every value here is invented.
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::kept_word_files::as_written_here,
    contact_details::{self, Details, SaveInput, Stored, TypedDetails},
    packet_export::{
        doc_bytes,
        with_contact_details::{self, Document, cv_lines, letter_lines},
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

const ARABIC_TECHNICAL: &[&str] = &[
    "تطوير واجهات باستخدام React وTypeScript.",
    "تصميم صفحات عبر Figma وTailwind CSS.",
    "كتابة اختبارات باستخدام Playwright وVitest.",
    "نشر التطبيقات على AWS عبر GitHub Actions.",
];

const HEBREW_TECHNICAL: &[&str] = &[
    "פיתוח שירותים ב-Python וב-FastAPI.",
    "ניהול מסדי נתונים: PostgreSQL, Redis, MongoDB.",
    "הקמת תהליכי CI/CD עם GitHub Actions ו-Docker.",
    "ניטור מערכות באמצעות Prometheus ו-Grafana.",
];

/// Right-to-left lines which begin with the Latin name of a tool, and one Latin
/// list with a single Hebrew word.
const LATIN_FIRST: &[&str] = &[
    "Excel ברמת מומחה.",
    "Python לניתוח נתונים.",
    "Power BI לבניית דוחות.",
    "Tableau للوحات المعلومات.",
    "Tools: Excel, Python, Power BI, חשבשבת",
];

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
                "+00 (0)12 345-678",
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
                "+٠٠ ١٢٣ ٤٥٦ ٧٨٩",
                "عمّان، الأردن",
                &["واتساب: +00 123 456 789"],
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
                "012-345-6789",
                "חיפה",
                &["זמינה בבקרים (לא בשבת)."],
            ),
            title: "תפקיד במאפייה",
            body: &["שמרתי על המלאי במחסן, ואז רשמתי 12 ארגזים."],
        },
        // Latin names inside right-to-left lines outnumber the other letters.
        Sample {
            case: "arabic-technical",
            details: saved("ليلى المثال", "layla@example.invalid", "+00 123", "", &[]),
            title: "Frontend Developer",
            body: ARABIC_TECHNICAL,
        },
        Sample {
            case: "hebrew-technical",
            details: saved("נועה לדוגמה", "noa@example.invalid", "+00 123", "", &[]),
            title: "Backend Developer",
            body: HEBREW_TECHNICAL,
        },
        Sample {
            case: "latin-first",
            details: saved("נועה לדוגמה", "noa@example.invalid", "+00 123", "", &[]),
            title: "Data Analyst",
            body: LATIN_FIRST,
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
                "+00 123 4567 8901",
                "示例市示例路1号",
                &["微信：shili-ming"],
            ),
            title: "面包房职位",
            body: &["我每天早上核对库存，并记录到表格里。"],
        },
        Sample {
            case: "hebrew-name-english-text",
            details: saved("נועה לדוגמה", "noa@example.invalid", "+00 123 456", "", &[]),
            title: "Bakery role",
            body: &["I checked the first crate for the afternoon shift."],
        },
        Sample {
            case: "english-job-title-hebrew-text",
            details: saved(
                "Noa Example",
                "noa@example.invalid",
                "+00 123 456 789",
                "חיפה, Haifa",
                &["Portfolio: עבודות נבחרות", "+٠٠ ١٢٣-٤٥٦-٧٨٩"],
            ),
            title: "Bakery role",
            body: &[
                "שמרתי על המלאי במחסן, ואז רשמתי ארגזים.",
                "רשמתי כל ארגז בטבלה לפני סוף המשמרת.",
            ],
        },
        Sample {
            case: "long",
            details: saved(&long_name, "long@example.invalid", "", "", &[&long_line]),
            title: "Bakery role",
            body: &["I checked the first crate for the afternoon shift."],
        },
        Sample {
            case: "unbroken",
            details: saved(&unbroken_name, "", "+00 123", "", &[&long_words]),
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
        let contents = cv_lines(&details, &cv(title, body));
        let lines = &contents.lines;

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
        assert_eq!(pairs(lines), expected, "{case}");

        let bytes = with_contact_details::doc_bytes(&contents).unwrap();
        keep(&format!("cv-{case}.docx"), &bytes);
        let read =
            compare_retained_text(&bytes, &review(lines, 0, contact_count(&details))).unwrap();
        assert_eq!(read, read_paragraphs(lines), "{case}");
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
        let mut letter = cv(title, body);
        letter.push(text(ParagraphStyle::Body, "Sincerely,"));
        let contents = letter_lines(&details, &letter);
        let lines = &contents.lines;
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

        let bytes = with_contact_details::doc_bytes(&contents).unwrap();
        keep(&format!("letter-{case}.docx"), &bytes);
        let read = compare_retained_text(
            &bytes,
            &review(lines, letter.len(), contact_count(&details)),
        )
        .unwrap();
        assert_eq!(read, read_paragraphs(lines), "{case}");
    }
}

#[test]
fn contact_lines_have_room_beside_the_longest_cv() {
    let details = saved("A", "b", "c", "d", &["e", "f", "g"]);
    let body = vec!["I logged a crate."; 63];
    let contents = cv_lines(&details, &cv("Bakery role", &body));
    let lines = contents.lines.clone();
    assert_eq!(lines.len(), 71);
    let bytes = with_contact_details::doc_bytes(&contents).unwrap();
    assert!(compare_retained_text(&bytes, &review(&lines, 0, 7)).is_ok());

    // One more line of text, or an eighth contact line, is too many.
    let mut longer = lines.clone();
    longer.push(text(ParagraphStyle::Body, "One more."));
    for (lines, contact) in [(&longer, 7), (&longer, 8), (&lines, 8), (&lines, 6)] {
        let contents = Document {
            lines: lines.clone(),
            right_to_left: false,
        };
        let bytes = with_contact_details::doc_bytes(&contents).unwrap();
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

/// One paragraph as the writer must produce it.
fn paragraph(style: &str, size: u8, direction: bool, far_end: bool, value: &str) -> String {
    let weight = if style == "Normal" { "" } else { "<w:bCs/>" };
    let bidi = if direction { "<w:bidi/>" } else { "" };
    let align = if far_end {
        r#"<w:jc w:val="right"/>"#
    } else {
        ""
    };
    let rtl = if direction { "<w:rtl/>" } else { "" };
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{bidi}{align}</w:pPr><w:r><w:rPr>{weight}<w:szCs w:val="{size}"/>{rtl}</w:rPr><w:t xml:space="preserve">{value}</w:t></w:r></w:p>"#
    )
}

#[test]
fn each_paragraph_reads_its_own_way_and_stands_on_the_side_of_the_document() {
    let details = saved("נועה לדוגמה", "noa@example.invalid", "+00 123", "", &[]);
    // A right-to-left document: what reads from left to right is aligned to its
    // far end, which is the right side.
    let contents = cv_lines(
        &details,
        &cv(
            "2024: מאפייה",
            &[
                "I logged 01.",
                "שמרתי על המלאי.",
                // Most of its letters are Hebrew, though the first is not.
                "Excel ברמת מומחה.",
                // Half of its letters are not most of them.
                "ab אב",
                "Tools: Excel, חשבשבת",
            ],
        ),
    );
    assert!(contents.right_to_left);
    let bytes = with_contact_details::doc_bytes(&contents).unwrap();
    let document = part(&bytes, "word/document.xml");
    for expected in [
        paragraph("Title", 44, true, false, "נועה לדוגמה"),
        paragraph("Normal", 24, false, true, "noa@example.invalid"),
        // A line without a strong letter is not marked as right to left.
        paragraph("Normal", 24, false, true, "+00 123"),
        // Digits before the first letter do not decide.
        paragraph("Heading1", 28, true, false, "2024: מאפייה"),
        paragraph("Normal", 24, false, true, "I logged 01."),
        paragraph("Normal", 24, true, false, "שמרתי על המלאי."),
        paragraph("Normal", 24, true, false, "Excel ברמת מומחה."),
        paragraph("Normal", 24, false, true, "ab אב"),
        paragraph("Normal", 24, false, true, "Tools: Excel, חשבשבת"),
    ] {
        assert!(document.contains(&expected), "{expected}");
    }
    // The other parts, the style sheet among them, are those of every Word file.
    let present = doc_bytes(&contents.lines).unwrap();
    for (name, content) in parts(&present) {
        if name != "word/document.xml" {
            assert_eq!(part(&bytes, &name), content, "{name}");
        }
    }

    // A left-to-right document: the Hebrew name is aligned to its far end, which
    // is the left side.
    let contents = cv_lines(&details, &cv("Bakery role", &["I logged crate 01."]));
    assert!(!contents.right_to_left);
    let bytes = with_contact_details::doc_bytes(&contents).unwrap();
    let document = part(&bytes, "word/document.xml");
    for expected in [
        paragraph("Title", 44, true, true, "נועה לדוגמה"),
        paragraph("Normal", 24, false, false, "noa@example.invalid"),
        paragraph("Heading1", 28, false, false, "Bakery role"),
    ] {
        assert!(document.contains(&expected), "{expected}");
    }
}

#[test]
fn the_job_title_and_text_decide_the_side_and_the_contact_details_do_not() {
    let long_link = of_length("https://example.invalid/portfolio/", 200);
    let latin = saved("Noa Example", "noa@example.invalid", "", "", &[&long_link]);
    let hebrew = saved(
        "נועה לדוגמה",
        "noa@example.invalid",
        "",
        "נועה נועה נועה",
        &[],
    );
    for (details, title, body, right_to_left) in [
        (&latin, "מאפייה", "שמרתי על המלאי.", true),
        (&hebrew, "Bakery role", "I logged crate 01.", false),
        // The longer text decides, not the first letter of the job title.
        (&latin, "Bakery", "שמרתי על המלאי במחסן.", true),
        (&hebrew, "מאפייה", "I checked the first crate.", false),
        // A tie and a text without a letter stay on the left.
        (&latin, "ab", "אב", false),
        (&hebrew, "2024", "+00 123", false),
        // Latin names count for the right-to-left sentence which holds them.
        (
            &latin,
            "Developer",
            "ניהול PostgreSQL, Redis, MongoDB.",
            true,
        ),
        (
            &latin,
            "Developer",
            "تطوير باستخدام React وTypeScript.",
            true,
        ),
        // And right-to-left words for the left-to-right sentence which holds them.
        (&hebrew, "Baker", "Sold: soft rolls, buns and חלה.", false),
        (&hebrew, "Baker שלום", "לחם טרי חם", false),
        // A sentence which begins with a Latin name counts as right to left
        // when most of its letters are.
        (&latin, "Developer", "Excel ברמת מומחה.", true),
        (&latin, "Developer", "Tools: Excel, Python, חשבשבת", false),
        // Digits and punctuation count for neither side.
        (&latin, "אבגדה: 100 000 000 – 2024/2025!", "Bakers.", false),
    ] {
        let text = cv(title, &[body]);
        let cv = cv_lines(details, &text);
        let letter = letter_lines(details, &text);
        assert_eq!(
            (cv.right_to_left, letter.right_to_left),
            (right_to_left, right_to_left),
            "{title} {body}"
        );
        let count = contact_count(details);
        for (contents, start) in [(&cv, 0), (&letter, text.len())] {
            let bytes = with_contact_details::doc_bytes(contents).unwrap();
            let review = review(&contents.lines, start, count);
            assert!(
                compare_retained_text(&bytes, &review).is_ok(),
                "{title} {body}"
            );
            // The same lines on the other side are not this document.
            let other = Document {
                lines: contents.lines.clone(),
                right_to_left: !right_to_left,
            };
            let bytes = with_contact_details::doc_bytes(&other).unwrap();
            assert!(
                matches!(
                    compare_retained_text(&bytes, &review),
                    Err(ContentError::UnsupportedDocument)
                ),
                "{title} {body}"
            );
        }
    }
}

/// Version 1 of the details in a document is written this way forever. These files
/// were made by its first writer, one for each side, in Hebrew and in Arabic.
#[test]
fn files_with_contact_details_keep_their_bytes() {
    let cv_file = cv_lines(
        &saved(
            "Noa Example",
            "noa@example.invalid",
            "+00 123 456 789",
            "חיפה, Haifa",
            &["Portfolio: עבודות נבחרות", "+٠٠ ١٢٣-٤٥٦-٧٨٩"],
        ),
        &cv(
            "Bakery role",
            &[
                "שמרתי על המלאי במחסן, ואז רשמתי ארגזים.",
                "רשמתי כל ארגז בטבלה לפני סוף המשמרת.",
            ],
        ),
    );
    let letter_file = letter_lines(
        &saved(
            "נועה לדוגמה",
            "noa@example.invalid",
            "012-345-6789",
            "",
            &[],
        ),
        &cv(
            "Bakery role",
            &[
                "Dear hiring team,",
                "שלום רב, אני מצרפת בקשה.",
                "I checked the first crate for the afternoon shift.",
                "Sincerely,",
            ],
        ),
    );
    let arabic_cv_file = cv_lines(
        &saved(
            "ليلى المثال",
            "layla@example.invalid",
            "+٠٠ ١٢٣ ٤٥٦ ٧٨٩",
            "عمّان، الأردن",
            &["واتساب: +00 123 456 789"],
        ),
        &cv("Frontend Developer", ARABIC_TECHNICAL),
    );
    assert!(arabic_cv_file.right_to_left);
    let latin_first_file = cv_lines(
        &saved("נועה לדוגמה", "noa@example.invalid", "+00 123", "", &[]),
        &cv("Data Analyst", LATIN_FIRST),
    );
    assert!(latin_first_file.right_to_left);
    let written: Vec<_> = [
        (
            "contact-cv-arabic.docx",
            arabic_cv_file,
            &include_bytes!("saved_word_files/contact-cv-arabic.docx")[..],
        ),
        (
            "contact-cv.docx",
            cv_file,
            &include_bytes!("saved_word_files/contact-cv.docx")[..],
        ),
        (
            "contact-letter.docx",
            letter_file,
            &include_bytes!("saved_word_files/contact-letter.docx")[..],
        ),
        (
            "contact-cv-latin-first.docx",
            latin_first_file,
            &include_bytes!("saved_word_files/contact-cv-latin-first.docx")[..],
        ),
    ]
    .into_iter()
    .map(|(name, contents, saved)| {
        let bytes = with_contact_details::doc_bytes(&contents).unwrap();
        keep(name, &bytes);
        (name, bytes, saved)
    })
    .collect();
    for (name, bytes, saved) in written {
        assert_eq!(bytes, as_written_here(saved), "{name}");
    }
}

#[test]
fn any_other_markup_is_refused() {
    let details = saved("נועה לדוגמה", "noa@example.invalid", "", "", &[]);
    let contents = cv_lines(&details, &cv("Bakery role", &["I logged crate 01."]));
    let lines = contents.lines.clone();
    let bytes = with_contact_details::doc_bytes(&contents).unwrap();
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
            r#"<w:bidi/><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/>"#,
            r#"<w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/>"#,
        ),
        // Alignment which is missing, written another way or out of order.
        (r#"<w:jc w:val="right"/>"#, ""),
        (r#"<w:jc w:val="right"/>"#, r#"<w:jc w:val="left"/>"#),
        (r#"<w:jc w:val="right"/>"#, r#"<w:jc w:val="end"/>"#),
        (
            r#"<w:bidi/><w:jc w:val="right"/>"#,
            r#"<w:jc w:val="right"/><w:bidi/>"#,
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
