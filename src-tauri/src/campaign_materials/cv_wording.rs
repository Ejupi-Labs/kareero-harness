//! Versioned, fact-rooted wording for a retained CV review.
use super::{Draft, Error, Kind, Operation, Provenance, deterministic_paragraphs, evidence_digest};
use crate::contact_details::DocumentDetails;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ParagraphAnchor {
    pub(crate) fact_id: String,
    pub(crate) fact_revision: String,
    pub(crate) emitted_ordinal: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParagraphWording {
    anchor: ParagraphAnchor,
    confirmed_source_digest: String,
    original_text_sha256: String,
    text: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct AuthoredWording(VersionedWording);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "version", rename_all_fields = "camelCase", deny_unknown_fields)]
enum VersionedWording {
    #[serde(rename = "1")]
    RevisionOne {
        draft_id: Uuid,
        root: Operation,
        edits: Vec<ParagraphWording>,
    },
}

pub(super) fn decode_authored<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<AuthoredWording>, D::Error> {
    AuthoredWording::deserialize(deserializer).map(Some)
}

fn authored_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 2_000
        && text.chars().all(|scalar| {
            let code = u32::from(scalar);
            !scalar.is_control()
                && !matches!(code, 0x2028 | 0x2029 | 0xFDD0..=0xFDEF)
                && code & 0xFFFF < 0xFFFE
        })
}

fn text_digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ConfirmedParagraph {
    fact: super::ProfileFact,
    original_source_line: usize,
    original_text: String,
    effective_text: String,
}

pub(super) fn revise_occurrence(
    parent: &Draft,
    draft_id: Uuid,
    root: &Operation,
    anchor: &ParagraphAnchor,
    proposed: &str,
) -> Result<(ConfirmedParagraph, Draft), Error> {
    if parent.request.kind != Kind::Cv || !authored_text(proposed) {
        return Err(Error::InvalidRequest);
    }
    let occurrence = usize::from(
        anchor
            .emitted_ordinal
            .checked_sub(1)
            .ok_or(Error::InvalidRequest)?,
    );
    let fact = parent
        .facts
        .iter()
        .find(|fact| fact.id == anchor.fact_id && fact.revision == anchor.fact_revision)
        .ok_or(Error::StaleEvidence)?;
    let (line_index, original) = fact
        .contribution
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .nth(occurrence)
        .ok_or(Error::StaleEvidence)?;
    let effective = parent
        .paragraphs
        .iter()
        .filter(|paragraph| {
            matches!(&paragraph.provenance, Provenance::Fact { id, revision }
            if id == &anchor.fact_id && revision == &anchor.fact_revision)
        })
        .nth(occurrence)
        .ok_or(Error::StaleEvidence)?;
    if proposed == effective.text {
        return Err(Error::InvalidRequest);
    }

    let mut wording = parent.authored_wording.clone().unwrap_or_else(|| {
        AuthoredWording(VersionedWording::RevisionOne {
            draft_id,
            root: root.clone(),
            edits: Vec::new(),
        })
    });
    if wording.binding() != (draft_id, root) {
        return Err(Error::StaleEvidence);
    }
    let VersionedWording::RevisionOne { edits, .. } = &mut wording.0;
    let edit = ParagraphWording {
        anchor: anchor.clone(),
        confirmed_source_digest: evidence_digest(fact).map_err(|_| Error::StoreUnavailable)?,
        original_text_sha256: text_digest(original),
        text: proposed.to_owned(),
    };
    match edits.binary_search_by(|current| current.anchor.cmp(anchor)) {
        Ok(index) => edits[index] = edit,
        Err(index) => edits.insert(index, edit),
    }

    let source = ConfirmedParagraph {
        fact: fact.clone(),
        original_source_line: line_index + 1,
        original_text: original.to_owned(),
        effective_text: effective.text.clone(),
    };
    let mut deterministic = parent.clone();
    deterministic.authored_wording = None;
    deterministic.paragraphs = deterministic_paragraphs(
        &deterministic.request,
        &deterministic.source,
        &deterministic.facts,
    )?;
    Ok((source, wording.apply(deterministic)?))
}

impl AuthoredWording {
    // Other facts can change between capture and this review. Compare only the
    // omitted source, including missing edits and both kinds of source evidence.
    pub(super) fn same_source_edits(left: &Draft, right: &Draft, id: &str, revision: &str) -> bool {
        fn edits(draft: &Draft) -> &[ParagraphWording] {
            let Some(wording) = &draft.authored_wording else {
                return &[];
            };
            let VersionedWording::RevisionOne { edits, .. } = &wording.0;
            edits
        }
        let same_source = |item: &&ParagraphWording| {
            item.anchor.fact_id == id && item.anchor.fact_revision == revision
        };
        edits(left)
            .iter()
            .filter(same_source)
            .eq(edits(right).iter().filter(same_source))
    }

    // A missing source review can leave the recorded effective occurrence intact. Check
    // that occurrence for attribution only. Never produce an editable overlay from it.
    pub(super) fn check_section_occurrences(
        &self,
        draft: &Draft,
        omitted: impl Fn(&ParagraphAnchor, &str) -> bool,
    ) -> Result<(), Error> {
        let VersionedWording::RevisionOne { edits, .. } = &self.0;
        // The sorted occurrences of one source revision all refer to the same confirmed fact.
        if edits.is_empty()
            || edits.len() > 64
            || edits.windows(2).any(|pair| {
                let (left, right) = (&pair[0], &pair[1]);
                left.anchor >= right.anchor
                    || (left.anchor.fact_id == right.anchor.fact_id
                        && left.anchor.fact_revision == right.anchor.fact_revision
                        && left.confirmed_source_digest != right.confirmed_source_digest)
            })
        {
            return Err(Error::StoreUnavailable);
        }
        let mut visible = self.clone();
        let VersionedWording::RevisionOne {
            edits: included, ..
        } = &mut visible.0;
        included.clear();
        for edit in edits {
            let anchor = &edit.anchor;
            if draft
                .facts
                .iter()
                .any(|fact| fact.id == anchor.fact_id && fact.revision == anchor.fact_revision)
            {
                included.push(edit.clone());
            } else if !authored_text(&edit.text)
                || !omitted(anchor, &edit.text)
                || [&edit.original_text_sha256, &edit.confirmed_source_digest]
                    .iter()
                    .any(|digest| {
                        digest.len() != 64
                            || !digest
                                .bytes()
                                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                    })
            {
                return Err(Error::StoreUnavailable);
            }
        }
        let mut expected = draft.clone();
        expected.authored_wording = None;
        expected.paragraphs =
            deterministic_paragraphs(&draft.request, &draft.source, &draft.facts)?;
        if !included.is_empty() {
            expected = visible.apply(expected)?;
        }
        if expected.paragraphs != draft.paragraphs {
            return Err(Error::StoreUnavailable);
        }
        Ok(())
    }

    pub(super) fn for_included_facts(&self, facts: &[super::ProfileFact]) -> Option<Self> {
        let mut visible = self.clone();
        let VersionedWording::RevisionOne { edits, .. } = &mut visible.0;
        edits.retain(|edit| {
            facts.iter().any(|fact| {
                fact.id == edit.anchor.fact_id && fact.revision == edit.anchor.fact_revision
            })
        });
        (!edits.is_empty()).then_some(visible)
    }

    pub(super) fn binding(&self) -> (Uuid, &Operation) {
        let VersionedWording::RevisionOne { draft_id, root, .. } = &self.0;
        (*draft_id, root)
    }

    /// The changed lines which these paragraphs still hold. A line of a
    /// left-out section is not among them.
    pub(super) fn words_in(&self, paragraphs: &[super::DraftParagraph]) -> Vec<String> {
        let VersionedWording::RevisionOne { edits, .. } = &self.0;
        edits
            .iter()
            .filter(|edit| {
                paragraphs.iter().any(|paragraph| {
                    paragraph.text == edit.text
                        && matches!(&paragraph.provenance, Provenance::Fact { id, revision }
                            if id == &edit.anchor.fact_id && revision == &edit.anchor.fact_revision)
                })
            })
            .map(|edit| edit.text.clone())
            .collect()
    }

    pub(super) fn apply(&self, mut deterministic: Draft) -> Result<Draft, Error> {
        let VersionedWording::RevisionOne { edits, .. } = &self.0;
        if deterministic.request.kind != Kind::Cv
            || deterministic.authored_wording.is_some()
            || edits.is_empty()
            || edits.len() > deterministic.paragraphs.len()
            || edits
                .windows(2)
                .any(|pair| pair[0].anchor >= pair[1].anchor)
        {
            return Err(Error::ReviewUnavailable);
        }

        for edit in edits {
            if !authored_text(&edit.text) {
                return Err(Error::ReviewUnavailable);
            }
            let anchor = &edit.anchor;
            let source = deterministic
                .facts
                .iter()
                .find(|fact| fact.id == anchor.fact_id && fact.revision == anchor.fact_revision)
                .ok_or(Error::ReviewUnavailable)?;
            let digest = evidence_digest(source).map_err(|_| Error::StoreUnavailable)?;
            let source_occurrence = anchor
                .emitted_ordinal
                .checked_sub(1)
                .ok_or(Error::ReviewUnavailable)?;
            let paragraph = deterministic
                .paragraphs
                .iter_mut()
                .filter(|paragraph| {
                    matches!(&paragraph.provenance, Provenance::Fact { id, revision }
                    if id == &anchor.fact_id && revision == &anchor.fact_revision)
                })
                .nth(usize::from(source_occurrence))
                .ok_or(Error::ReviewUnavailable)?;
            if digest != edit.confirmed_source_digest
                || text_digest(&paragraph.text) != edit.original_text_sha256
            {
                return Err(Error::ReviewUnavailable);
            }
            paragraph.text.clone_from(&edit.text);
        }
        deterministic.authored_wording = Some(self.clone());
        Ok(deterministic)
    }

    /// `contact_details` are those of the revision which is being checked: the
    /// root holds the details of the original review.
    pub(super) fn rebuild(
        &self,
        root: &Draft,
        candidate: &Draft,
        contact_details: Option<&DocumentDetails>,
    ) -> Result<Draft, Error> {
        if root.request.kind != Kind::Cv
            || root.authored_wording.is_some()
            || root.request.facts.len() != candidate.request.facts.len()
            || root.paragraphs
                != deterministic_paragraphs(&root.request, &root.source, &root.facts)?
        {
            return Err(Error::ReviewUnavailable);
        }
        let mut expected = root.clone();
        expected.contact_details = contact_details.cloned();
        let mut unplaced = expected.facts;
        expected.facts = candidate
            .request
            .facts
            .iter()
            .map(|choice| {
                let index = unplaced
                    .iter()
                    .position(|fact| {
                        fact.id == choice.id
                            && fact.revision == choice.revision
                            && fact.contribution == choice.wording
                    })
                    .ok_or(Error::ReviewUnavailable)?;
                Ok(unplaced.swap_remove(index))
            })
            .collect::<Result<_, Error>>()?;
        if !unplaced.is_empty() {
            return Err(Error::ReviewUnavailable);
        }
        expected.request.operation_id = candidate.request.operation_id;
        expected.request.facts.clone_from(&candidate.request.facts);
        expected.paragraphs =
            deterministic_paragraphs(&expected.request, &expected.source, &expected.facts)?;
        self.apply(expected)
    }
}

#[cfg(test)]
pub(super) fn one_paragraph_fixture(
    draft_id: Uuid,
    root: Operation,
    fact: &super::ProfileFact,
    ordinal: u8,
    text: String,
) -> AuthoredWording {
    let line = super::emitted_lines(&fact.contribution)
        .nth(usize::from(ordinal) - 1)
        .unwrap();
    AuthoredWording(VersionedWording::RevisionOne {
        draft_id,
        root,
        edits: vec![ParagraphWording {
            anchor: ParagraphAnchor {
                fact_id: fact.id.clone(),
                fact_revision: fact.revision.clone(),
                emitted_ordinal: ordinal,
            },
            confirmed_source_digest: evidence_digest(fact).unwrap(),
            original_text_sha256: text_digest(line),
            text,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_bound_is_unicode_scalar_and_verbatim() {
        let exact_bound = format!(" {}𐀀e\u{301} ", "a".repeat(1995));
        assert_eq!(exact_bound.chars().count(), 2000);
        assert!(authored_text(&exact_bound));
        assert!(!authored_text(&(exact_bound + "a")));
        for bad in [
            "  \u{2003}",
            "line\nnewline",
            "\r",
            "x\u{85}",
            "x\u{2028}",
            "x\u{2029}",
            "x\u{fdd0}",
            "x\u{1ffff}",
            "x\u{10fffe}",
            "x\u{7f}",
        ] {
            assert!(!authored_text(bad), "{bad:?}");
        }
    }
}
