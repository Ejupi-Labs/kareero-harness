use super::{Hold, LITERAL_BYTES, ProvidedLiteral, select_span};
use crate::career_documents::DocumentStore;
use serde::Serialize;
use std::path::Path;

/// This information identifies the original in the local consent view. Only
/// the selected text is part of the separately constructed generation request.
#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProvidedExcerpt {
    filename: String,
    file_version_id: String,
    first_line: usize,
    last_line: usize,
    first_character: usize,
    last_character: usize,
    pub(super) text: String,
}

impl ProvidedExcerpt {
    pub(super) fn read(root: &Path, choice: &ProvidedLiteral) -> Result<Self, Hold> {
        let (filename, source) = DocumentStore::new(root)
            .read_named_narrative_source(&choice.version, &choice.digest)
            .map_err(|_| Hold::SourceChanged)?;
        let text = select_span(&source, &choice.span, LITERAL_BYTES)?;
        let first = choice.span.start;
        let (last_offset, _) = text.char_indices().next_back().ok_or(Hold::InvalidInput)?;
        let first_character = source[..first].chars().count() + 1;
        Ok(Self {
            filename,
            file_version_id: choice.version.clone(),
            first_line: line_containing(&source, first),
            last_line: line_containing(&source, first + last_offset),
            first_character,
            last_character: first_character + text.chars().count() - 1,
            text,
        })
    }
}

// A line ending belongs to the line it ends. Count CRLF as a single line ending.
fn line_containing(source: &str, position: usize) -> usize {
    let bytes = source.as_bytes();
    1 + bytes[..position]
        .iter()
        .enumerate()
        .filter(|(index, byte)| {
            **byte == b'\n' || (**byte == b'\r' && bytes.get(index + 1) != Some(&b'\n'))
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{campaign_materials::local_letter_disclosure::ByteSpan, career_documents::inspect};
    use uuid::Uuid;

    #[test]
    fn identical_words_in_two_provided_versions_keep_the_selected_file_and_occurrence() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        let source = "🔎\r\nété\r\nété\nfin";
        let excerpt = "été\nfin";
        for filename in ["first.txt", "second.md"] {
            let item = inspect(filename, source.as_bytes().to_vec()).unwrap();
            let version = store
                .import(
                    &item,
                    &item.metadata().token,
                    &item.metadata().content_digest,
                    "narrative",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let start = source.rfind("été").unwrap();
            let actual = ProvidedExcerpt::read(
                root.path(),
                &ProvidedLiteral {
                    version: version.file_version_id.clone(),
                    digest: version.content_digest,
                    span: ByteSpan {
                        start,
                        end: start + excerpt.len(),
                    },
                },
            )
            .unwrap();
            assert_eq!(actual.filename, filename);
            assert_eq!(actual.file_version_id, version.file_version_id);
            assert_eq!((actual.first_line, actual.last_line), (3, 4));
            assert_eq!((actual.first_character, actual.last_character), (9, 15));
            assert_eq!(actual.text, excerpt);
        }
    }
}
