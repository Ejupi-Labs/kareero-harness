//! Word files which Kareero wrote before it could put contact details in them.
//! The same content must still give the same bytes, because saved files are
//! checked by writing them again.
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::kept_word_files::as_written_here,
    packet_export::doc_bytes,
};

fn paragraphs(lines: &[(ParagraphStyle, &str)]) -> Vec<Paragraph> {
    lines
        .iter()
        .map(|(style, text)| Paragraph {
            style: style.clone(),
            text: (*text).to_owned(),
        })
        .collect()
}

/// A CV, a letter and an older application packet CV, with invented people.
fn word_files() -> [(&'static str, Vec<Paragraph>, &'static [u8]); 3] {
    use ParagraphStyle::{Body, Heading, Title};
    [
        (
            "cv.docx",
            paragraphs(&[
                (Title, "Bakery role"),
                (Body, "Léa D’Avila"),
                (Body, "Genève · lea.davila@example.invalid"),
                (
                    Body,
                    "I organized l’atelier — café & stock, <two> \"shelves\".",
                ),
                (Body, "שמרתי על המלאי במחסן."),
                (Body, "رتبت المخزون قبل الوردية."),
                (Body, "我每天早上核对库存。"),
            ]),
            include_bytes!("saved_word_files/cv.docx"),
        ),
        (
            "letter.docx",
            paragraphs(&[
                (Body, "Application for Bakery role"),
                (Body, "Dear hiring team,"),
                (Body, "I checked the first crate for the afternoon shift."),
                (Body, "Sincerely,"),
            ]),
            include_bytes!("saved_word_files/letter.docx"),
        ),
        (
            "packet-cv.docx",
            paragraphs(&[
                (Title, "Noor Example"),
                (Body, "noor@example.invalid\n+00 000 000"),
                (Heading, "Bakery role"),
                (Body, "I logged crate 01."),
            ]),
            include_bytes!("saved_word_files/packet-cv.docx"),
        ),
    ]
}

#[test]
fn files_without_contact_details_keep_their_bytes() {
    for (name, paragraphs, saved) in word_files() {
        let saved = as_written_here(saved);
        assert_eq!(doc_bytes(&paragraphs).unwrap(), saved, "{name}");
    }
}
