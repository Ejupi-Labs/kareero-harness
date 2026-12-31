//! The second way of writing a Word file, for a document which holds the
//! person's contact details. A document without them is written by
//! [`super::doc_bytes`].
//!
//! This is version 1 of the details in a document. A saved file is checked by
//! writing it again, so these bytes stay as they are forever.
use super::{DOCUMENT_END, DOCUMENT_START, escaped, package};
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    contact_details::Details,
    saved_cv_inspection::plain_content::right_to_left,
};
use std::io;

/// A CV: the name as the title, one line for each detail, then the job title as
/// the smaller heading and the rest of the CV.
pub(crate) fn cv_lines(details: &Details, cv: &[Paragraph]) -> Vec<Paragraph> {
    let name = details
        .name
        .iter()
        .map(|name| line(ParagraphStyle::Title, name));
    let contact = contact(details).map(|value| line(ParagraphStyle::Body, value));
    let text = cv.iter().map(|paragraph| {
        let style = match paragraph.style {
            ParagraphStyle::Title => ParagraphStyle::Heading,
            _ => paragraph.style.clone(),
        };
        line(style, &paragraph.text)
    });
    name.chain(contact).chain(text).collect()
}

/// A letter: as it is, then after its closing the name and the details.
pub(crate) fn letter_lines(details: &Details, letter: &[Paragraph]) -> Vec<Paragraph> {
    let signature = details
        .name
        .iter()
        .chain(contact(details))
        .map(|value| line(ParagraphStyle::Body, value));
    letter.iter().cloned().chain(signature).collect()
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

/// Writes lines which already hold the contact details. Each run states the size
/// of complex scripts, and a paragraph which starts from right to left says so.
pub(crate) fn doc_bytes(lines: &[Paragraph]) -> io::Result<Vec<u8>> {
    let mut document = String::from(DOCUMENT_START);
    for paragraph in lines {
        // The sizes are those of the paragraph styles, in half points.
        let (style, complex) = match paragraph.style {
            ParagraphStyle::Title => ("Title", r#"<w:bCs/><w:szCs w:val="44"/>"#),
            ParagraphStyle::Heading => ("Heading1", r#"<w:bCs/><w:szCs w:val="28"/>"#),
            ParagraphStyle::Body => ("Normal", r#"<w:szCs w:val="24"/>"#),
        };
        let (bidi, rtl) = if right_to_left(&paragraph.text) {
            ("<w:bidi/>", "<w:rtl/>")
        } else {
            ("", "")
        };
        let text = escaped(&paragraph.text);
        document.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{bidi}</w:pPr><w:r><w:rPr>{complex}{rtl}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#));
    }
    document.push_str(DOCUMENT_END);
    package(&document)
}
