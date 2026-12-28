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
    use crate::{
        campaign_materials::local_letter_disclosure::{
            ByteSpan, NarrativePassage, resolve_provided_passage,
        },
        career_documents::inspect,
    };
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

    fn import_source(
        store: &DocumentStore,
        filename: &str,
        source: &str,
        interpretation: &str,
    ) -> crate::career_documents::StoredDocument {
        let item = inspect(filename, source.as_bytes().to_vec()).unwrap();
        store
            .import(
                &item,
                &item.metadata().token,
                &item.metadata().content_digest,
                interpretation,
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap()
    }

    fn read_part(
        root: &Path,
        document: &crate::career_documents::StoredDocument,
        offset: usize,
    ) -> crate::campaign_materials::NarrativePage {
        crate::campaign_materials::narrative_page(
            root,
            &document.file_version_id,
            &document.content_digest,
            offset,
        )
        .unwrap()
    }

    fn passage<'a>(
        active: &'a crate::campaign_materials::NarrativePage,
        start: usize,
        end: usize,
        selected_text: &'a str,
    ) -> NarrativePassage<'a> {
        NarrativePassage {
            file_version_id: &active.file_version_id,
            content_digest: &active.content_digest,
            page_offset: active.offset,
            start,
            end,
            selected_text,
        }
    }

    #[test]
    fn passage_retains_second_occurrence_across_pages_and_original_line_endings() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        let first = "  Équipe 🚚 e\u{301} \r\nligne  \n";
        let selected = "  Équipe 🚚 e\u{301} \nligne  \n";
        let count = selected.chars().count();
        let prefix = format!("{first}{}\r\n", "x".repeat(2400 - count - 1));
        let second = "  Équipe 🚚 e\u{301} \rligne  \r\n";
        let source = format!("{prefix}{second}fin\n");
        let document = import_source(&store, "experience.md", &source, "narrative");
        let first_part = read_part(root.path(), &document, 0);
        assert_eq!(first_part.text.chars().count(), 2400);
        assert!(first_part.text.starts_with(selected));
        assert!(first_part.text.ends_with("x\n"));
        assert_eq!(first_part.next_offset, Some(2400));
        let final_two = resolve_provided_passage(
            root.path(),
            &first_part,
            &passage(&first_part, 2398, 2400, "x\n"),
        )
        .unwrap();
        assert_eq!(
            (final_two.span.start, final_two.span.end),
            (prefix.len() - 3, prefix.len())
        );
        assert_eq!(
            ProvidedExcerpt::read(root.path(), &final_two).unwrap().text,
            "x\r\n"
        );

        let active = read_part(root.path(), &document, 2400);
        assert_eq!(active.text, format!("{selected}fin\n"));
        assert_eq!(active.next_offset, None);
        let db_path = root.path().join("career-documents.sqlite3");
        let before = std::fs::read(&db_path).unwrap();
        let literal =
            resolve_provided_passage(root.path(), &active, &passage(&active, 0, count, selected))
                .unwrap();
        assert_eq!(literal.version, document.file_version_id);
        assert_eq!(literal.digest, document.content_digest);
        assert_eq!(
            (literal.span.start, literal.span.end),
            (prefix.len(), prefix.len() + second.len())
        );
        assert_eq!(
            &source.as_bytes()[literal.span.start..literal.span.end],
            second.as_bytes()
        );
        let excerpt = ProvidedExcerpt::read(root.path(), &literal).unwrap();
        assert_eq!(excerpt.filename, "experience.md");
        assert_eq!((excerpt.first_line, excerpt.last_line), (4, 5));
        assert_eq!(excerpt.first_character, prefix.chars().count() + 1);
        assert_eq!(excerpt.text, second);
        let narrower = "Équipe 🚚 e\u{301}";
        let narrowed = resolve_provided_passage(
            root.path(),
            &active,
            &passage(&active, 2, 2 + narrower.chars().count(), narrower),
        )
        .unwrap();
        assert_eq!(
            (narrowed.span.start, narrowed.span.end),
            (prefix.len() + 2, prefix.len() + 2 + narrower.len())
        );
        assert_eq!(
            ProvidedExcerpt::read(root.path(), &narrowed).unwrap().text,
            narrower
        );
        assert_eq!(std::fs::read(db_path).unwrap(), before);
        assert_eq!(active.text, format!("{selected}fin\n"));
    }

    #[test]
    fn passage_resolves_non_page_aligned_scalar_offsets_and_rejects_utf16_offsets() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        let prefix = "Préface\r\n";
        let chosen = "\rété\n";
        let source = format!("{prefix}🚚{chosen}fin");
        let document = import_source(&store, "experience.txt", &source, "narrative");
        let offset = "Préface\n".chars().count();
        let active = read_part(root.path(), &document, offset);
        assert_eq!(active.text, "🚚\nété\nfin");
        let selection = passage(&active, 1, 6, "\nété\n");
        let literal = resolve_provided_passage(root.path(), &active, &selection).unwrap();
        let start = prefix.len() + '🚚'.len_utf8();
        assert_eq!(
            (literal.span.start, literal.span.end),
            (start, start + chosen.len())
        );
        assert_eq!(
            ProvidedExcerpt::read(root.path(), &literal).unwrap().text,
            chosen
        );
        let emoji =
            resolve_provided_passage(root.path(), &active, &passage(&active, 0, 1, "🚚")).unwrap();
        assert_eq!((emoji.span.start, emoji.span.end), (prefix.len(), start));
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &passage(&active, 0, 2, "🚚"),).err(),
            Some(Hold::SourceChanged)
        );
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &passage(&active, 2, 7, "\nété\n"),)
                .err(),
            Some(Hold::SourceChanged)
        );
    }

    #[test]
    fn passage_rejects_foreign_identical_versions_stale_digest_and_substituted_page() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        let source = "unselected\nété\r\nrepeat";
        let first = import_source(&store, "first.txt", source, "narrative");
        let second = import_source(&store, "second.md", source, "narrative");
        let candidate = import_source(&store, "candidate.txt", source, "fact_candidate");
        assert_ne!(first.file_version_id, second.file_version_id);
        assert_eq!(first.content_digest, second.content_digest);
        let active = read_part(root.path(), &first, 0);
        let start = "unselected\n".chars().count();
        let end = start + 3;
        let chosen = passage(&active, start, end, "été");
        let literal = resolve_provided_passage(root.path(), &active, &chosen).unwrap();
        assert_eq!(literal.version, first.file_version_id);
        let crossed = NarrativePassage {
            file_version_id: &second.file_version_id,
            ..chosen
        };
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &crossed).err(),
            Some(Hold::SourceChanged)
        );
        let second_active = read_part(root.path(), &second, 0);
        let second_selected = resolve_provided_passage(
            root.path(),
            &second_active,
            &passage(&second_active, start, end, "été"),
        )
        .unwrap();
        assert_eq!(second_selected.version, second.file_version_id);
        assert_eq!(
            (second_selected.span.start, second_selected.span.end),
            (literal.span.start, literal.span.end)
        );
        let wrong_digest = "f".repeat(64);
        let crossed_digest = NarrativePassage {
            content_digest: &wrong_digest,
            ..chosen
        };
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &crossed_digest).err(),
            Some(Hold::SourceChanged)
        );
        let crossed_offset = NarrativePassage {
            page_offset: 1,
            ..chosen
        };
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &crossed_offset).err(),
            Some(Hold::SourceChanged)
        );
        let mut altered = read_part(root.path(), &first, 0);
        altered.text.replace_range(..1, "U");
        assert_eq!(
            resolve_provided_passage(root.path(), &altered, &passage(&altered, start, end, "été"))
                .err(),
            Some(Hold::SourceChanged)
        );
        let mut altered = read_part(root.path(), &first, 0);
        altered.next_offset = Some(2400);
        assert_eq!(
            resolve_provided_passage(root.path(), &altered, &passage(&altered, start, end, "été"))
                .err(),
            Some(Hold::SourceChanged)
        );
        let unsupported = crate::campaign_materials::NarrativePage {
            file_version_id: candidate.file_version_id,
            content_digest: candidate.content_digest,
            offset: 0,
            text: active.text.clone(),
            next_offset: None,
        };
        assert_eq!(
            resolve_provided_passage(
                root.path(),
                &unsupported,
                &passage(&unsupported, start, end, "été")
            )
            .err(),
            Some(Hold::SourceChanged)
        );
        let foreign = tempfile::tempdir().unwrap();
        let foreign_store = DocumentStore::new(foreign.path());
        let _foreign_version = import_source(&foreign_store, "foreign.txt", source, "narrative");
        assert_eq!(
            resolve_provided_passage(foreign.path(), &active, &chosen).err(),
            Some(Hold::SourceChanged)
        );
        let mut stale = read_part(root.path(), &first, 0);
        stale.content_digest = wrong_digest;
        assert_eq!(
            resolve_provided_passage(root.path(), &stale, &passage(&stale, start, end, "été"))
                .err(),
            Some(Hold::SourceChanged)
        );
        let db = rusqlite::Connection::open(root.path().join("career-documents.sqlite3")).unwrap();
        db.execute(
            "UPDATE document_versions SET bytes=?1 WHERE version_id=?2",
            rusqlite::params![
                source.replace("unselected", "Unselected").as_bytes(),
                first.file_version_id
            ],
        )
        .unwrap();
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &chosen).err(),
            Some(Hold::SourceChanged)
        );
    }

    #[test]
    fn passage_rejects_empty_whitespace_substitution_and_invalid_scalar_bounds() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        let document = import_source(&store, "experience.txt", "été  \r\nfin", "narrative");
        let active = read_part(root.path(), &document, 0);
        for (start, end, selected_text) in [
            (0, 0, ""),
            (2, 1, "é"),
            (0, 100, "été"),
            (usize::MAX, usize::MAX, "été"),
            (0, usize::MAX, "été"),
            (3, 5, "  "),
            (0, 3, ""),
            (0, 3, "é\u{0001}é"),
        ] {
            assert_eq!(
                resolve_provided_passage(
                    root.path(),
                    &active,
                    &passage(&active, start, end, selected_text)
                )
                .err(),
                Some(Hold::InvalidInput)
            );
        }
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &passage(&active, 0, 3, "été"))
                .unwrap()
                .span
                .end,
            "été".len()
        );
        assert_eq!(
            resolve_provided_passage(root.path(), &active, &passage(&active, 0, 3, "étè")).err(),
            Some(Hold::SourceChanged)
        );
        let eof = read_part(root.path(), &document, active.text.chars().count());
        assert!(eof.text.is_empty());
        assert_eq!(
            resolve_provided_passage(root.path(), &eof, &passage(&eof, 0, 1, "x")).err(),
            Some(Hold::InvalidInput)
        );
        let outside = crate::campaign_materials::NarrativePage {
            file_version_id: active.file_version_id.clone(),
            content_digest: active.content_digest.clone(),
            offset: usize::MAX,
            text: "été".into(),
            next_offset: None,
        };
        assert_eq!(
            resolve_provided_passage(root.path(), &outside, &passage(&outside, 0, 1, "é")).err(),
            Some(Hold::InvalidInput)
        );
    }

    #[test]
    fn passage_model_limit_counts_original_utf8_and_crlf_bytes() {
        let root = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(root.path());
        for (filename, original, displayed) in [
            ("accented.txt", "é".repeat(1200), "é".repeat(1200)),
            (
                "line-endings.md",
                format!("{}\r\n", "a".repeat(2398)),
                format!("{}\n", "a".repeat(2398)),
            ),
        ] {
            let document = import_source(&store, filename, &format!("{original}x"), "narrative");
            let active = read_part(root.path(), &document, 0);
            let end = displayed.chars().count();
            let literal = resolve_provided_passage(
                root.path(),
                &active,
                &passage(&active, 0, end, &displayed),
            )
            .unwrap();
            assert_eq!((literal.span.start, literal.span.end), (0, 2400));
            assert_eq!(
                ProvidedExcerpt::read(root.path(), &literal).unwrap().text,
                original
            );
            let larger = format!("{displayed}x");
            assert_eq!(
                resolve_provided_passage(
                    root.path(),
                    &active,
                    &passage(&active, 0, end + 1, &larger)
                )
                .err(),
                Some(Hold::InputTooLarge)
            );
        }
    }
}
