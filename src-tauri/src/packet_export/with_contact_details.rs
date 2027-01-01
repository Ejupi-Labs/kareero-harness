//! The second way of writing a Word file, for a document which holds the
//! person's contact details. A document without them is written by
//! [`super::doc_bytes`].
//!
//! This is version 1 of the details in a document. A saved file is checked by
//! writing it again, so these bytes stay as they are forever.
//!
//! The whole document stands on the side of its text. Each paragraph keeps its
//! own reading direction.
use super::{DOCUMENT_END, DOCUMENT_START, escaped, package};
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    contact_details::Details,
    saved_cv_inspection::plain_content::{reads_right_to_left, text_reads_right_to_left},
};
use std::io;

/// The lines of a document with contact details, and the side on which it stands.
pub(crate) struct Document {
    pub(crate) lines: Vec<Paragraph>,
    /// Decided by the job title and the text. The contact details do not count.
    pub(crate) right_to_left: bool,
}

impl Document {
    fn new(lines: Vec<Paragraph>, text: &[Paragraph]) -> Self {
        Self {
            lines,
            right_to_left: text_reads_right_to_left(text.iter().map(|line| line.text.as_str())),
        }
    }
}

/// A CV: the name as the title, one line for each detail, then the job title as
/// the smaller heading and the rest of the CV.
pub(crate) fn cv_lines(details: &Details, cv: &[Paragraph]) -> Document {
    let name = details
        .name
        .iter()
        .map(|name| line(ParagraphStyle::Title, name));
    let contact = contact(details).map(|value| line(ParagraphStyle::Body, value));
    let rest = cv.iter().map(|paragraph| {
        let style = match paragraph.style {
            ParagraphStyle::Title => ParagraphStyle::Heading,
            _ => paragraph.style.clone(),
        };
        line(style, &paragraph.text)
    });
    Document::new(name.chain(contact).chain(rest).collect(), cv)
}

/// A letter: as it is, then after its closing the name and the details.
pub(crate) fn letter_lines(details: &Details, letter: &[Paragraph]) -> Document {
    let signature = details
        .name
        .iter()
        .chain(contact(details))
        .map(|value| line(ParagraphStyle::Body, value));
    Document::new(letter.iter().cloned().chain(signature).collect(), letter)
}

fn contact(details: &Details) -> impl Iterator<Item = &String> {
    [&details.email, &details.phone, &details.place]
        .into_iter()
        .flatten()
        .chain(&details.lines)
}

fn line(style: ParagraphStyle, text: &str) -> Paragraph {
    Paragraph {
        style,
        text: text.to_owned(),
    }
}

/// The job title of a layout which writes it in the size of the body text: bold,
/// with the space before it which the heading of the other documents has.
pub(super) fn job_title_marks(text: &str, right_to_left: bool) -> (String, String) {
    let (direction, run) = marks(&ParagraphStyle::Body, text, right_to_left);
    // The space stands between the reading direction and the alignment.
    let after_direction = if direction.starts_with("<w:bidi/>") {
        "<w:bidi/>".len()
    } else {
        0
    };
    let mut direction = direction;
    direction.insert_str(after_direction, r#"<w:spacing w:before="180"/>"#);
    (
        direction,
        run.replacen("<w:rPr>", "<w:rPr><w:b/><w:bCs/>", 1),
    )
}

/// What one paragraph states about its direction and complex scripts: the
/// properties which follow its style, then those of its run. A paragraph which
/// reads against the side of the document is aligned to its far end, which is
/// that side.
pub(super) fn marks(style: &ParagraphStyle, text: &str, right_to_left: bool) -> (String, String) {
    // The sizes are those of the paragraph styles, in half points. A layout
    // with another size for a style needs its own.
    let complex = match style {
        ParagraphStyle::Title => r#"<w:bCs/><w:szCs w:val="44"/>"#,
        ParagraphStyle::Heading => r#"<w:bCs/><w:szCs w:val="28"/>"#,
        ParagraphStyle::Body => r#"<w:szCs w:val="24"/>"#,
    };
    let marked = reads_right_to_left(text);
    let (bidi, rtl) = if marked {
        ("<w:bidi/>", "<w:rtl/>")
    } else {
        ("", "")
    };
    // "right" is the end of a paragraph in its own reading direction.
    let align = if marked == right_to_left {
        ""
    } else {
        r#"<w:jc w:val="right"/>"#
    };
    (
        format!("{bidi}{align}"),
        format!("<w:rPr>{complex}{rtl}</w:rPr>"),
    )
}

/// Writes lines which already hold the contact details. Each run states the size
/// of complex scripts, and a paragraph which reads from right to left says so.
pub(crate) fn doc_bytes(contents: &Document) -> io::Result<Vec<u8>> {
    let mut document = String::from(DOCUMENT_START);
    for paragraph in &contents.lines {
        let style = match paragraph.style {
            ParagraphStyle::Title => "Title",
            ParagraphStyle::Heading => "Heading1",
            ParagraphStyle::Body => "Normal",
        };
        let (direction, run) = marks(&paragraph.style, &paragraph.text, contents.right_to_left);
        let text = escaped(&paragraph.text);
        document.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{direction}</w:pPr><w:r>{run}<w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#));
    }
    document.push_str(DOCUMENT_END);
    package(&document)
}
