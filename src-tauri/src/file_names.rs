//! The file name proposed for a document: the person's name and the kind of
//! document. The person can change it before the file is reviewed and sent.

// No page proposes a name yet.
#![cfg_attr(not(test), allow(dead_code))]

use crate::career_documents::DocumentFormat;
use provider_connections::file_names::{fits, forbidden, names_a_device, sets_direction};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub(crate) enum DocumentKind {
    Cv,
    CoverLetter,
}

impl DocumentKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Cv => "CV",
            Self::CoverLetter => "Cover-letter",
        }
    }
}

/// An allowed name which ends with the kind of document and the file type.
pub(crate) fn proposed(
    saved_name: Option<&str>,
    kind: DocumentKind,
    format: DocumentFormat,
) -> String {
    let alone = format!("{}.{}", kind.label(), format.stored_name());
    let written: String = saved_name
        .unwrap_or_default()
        .chars()
        .filter(|character| !sets_direction(*character))
        .collect();
    let mut person = written
        .split(|c: char| c.is_whitespace() || c == '-' || forbidden(c))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if names_a_device(&person) {
        // "CON" alone is no device once the kind follows it; "CON.x" still is.
        person = person.replacen('.', "-", 1).replace("--", "-");
    }
    let ends = ['-', '.'];
    let after = format!("-{alone}");
    let mut kept = String::new();
    for visible in person.trim_matches(ends).graphemes(true) {
        if !fits(&format!("{kept}{visible}{after}")) {
            break;
        }
        kept.push_str(visible);
    }
    let kept = kept.trim_end_matches(ends);
    if !kept.chars().any(char::is_alphanumeric) {
        return alone;
    }
    format!("{kept}{after}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::career_documents::valid_filename;
    use provider_connections::{file_names::allowed, gmail::supports_attachments};

    fn proposal(saved_name: &str, kind: DocumentKind, format: DocumentFormat) -> String {
        let name = proposed(Some(saved_name), kind, format);
        assert!(allowed(&name), "the proposal is an allowed name");
        assert!(valid_filename(&name), "the store takes the proposal");
        assert!(
            supports_attachments(
                0,
                std::iter::once((name.as_str(), format.content_type(), 1))
            ),
            "Gmail takes the proposal"
        );
        assert_eq!(DocumentFormat::of_name(&name), Some(format));
        name
    }

    fn cv(saved_name: &str) -> String {
        proposal(saved_name, DocumentKind::Cv, DocumentFormat::Pdf)
    }

    #[test]
    fn a_proposal_keeps_the_name_as_written_and_names_the_document() {
        assert!(cv("Maria Rossi") == "Maria-Rossi-CV.pdf");
        assert!(
            proposal(
                "Maria Rossi",
                DocumentKind::CoverLetter,
                DocumentFormat::Word
            ) == "Maria-Rossi-Cover-letter.docx"
        );
        assert!(cv("Anu d/o Ravi") == "Anu-d-o-Ravi-CV.pdf");
        assert!(cv("Sam  s/o \"Lee\"; Jr.") == "Sam-s-o-Lee-Jr-CV.pdf");
        assert!(
            cv("\u{202b}\u{645}\u{631}\u{6cc}\u{645}\u{202c}")
                == "\u{645}\u{631}\u{6cc}\u{645}-CV.pdf"
        );
        assert!(cv("Zo\u{eb} O'Neil-Brown") == "Zo\u{eb}-O'Neil-Brown-CV.pdf");
        assert!(cv("CON") == "CON-CV.pdf");
        assert!(cv("Con. Example") == "Con-Example-CV.pdf");
        assert!(cv("Con.Example") == "Con-Example-CV.pdf");
        for nothing in ["", "   ", "...", "/?*", "\u{200f}\u{200c}"] {
            assert!(cv(nothing) == "CV.pdf");
        }
        assert!(
            proposed(None, DocumentKind::CoverLetter, DocumentFormat::Pdf) == "Cover-letter.pdf"
        );
    }

    #[test]
    fn a_long_name_is_cut_between_visible_characters_and_keeps_the_kind() {
        // 150 characters, the most a saved name holds.
        let latin = "Abcd ".repeat(30);
        assert!(latin.chars().count() == 150);
        let name = proposal(&latin, DocumentKind::CoverLetter, DocumentFormat::Word);
        assert!(name == format!("{}Ab-Cover-letter.docx", "Abcd-".repeat(20)));
        // The byte limit comes first in Japanese, the unit limit in Arabic.
        assert!(cv(&"\u{5c71}".repeat(150)) == format!("{}-CV.pdf", "\u{5c71}".repeat(82)));
        assert!(cv(&"\u{628}".repeat(150)) == format!("{}-CV.pdf", "\u{628}".repeat(113)));
        // Neither a letter with its marks nor a joined syllable is split.
        for visible in [
            "e\u{301}",
            "\u{915}\u{94d}\u{937}\u{93f}",
            "\u{1100}\u{1161}\u{11a8}",
        ] {
            let name = cv(&visible.repeat(60));
            let stem = name.strip_suffix("-CV.pdf").unwrap();
            assert!(stem.len() >= visible.len() && stem.len().is_multiple_of(visible.len()));
        }
        // One visible character which is longer than a name leaves the kind alone.
        assert!(cv(&format!("a{}", "\u{301}".repeat(140))) == "CV.pdf");
    }
}
