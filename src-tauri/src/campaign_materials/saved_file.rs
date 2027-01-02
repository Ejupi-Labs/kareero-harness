//! Which record of Kareero holds a saved file, and what that record says about
//! it. Every kind of prepared file is found here, and an error is an error: a
//! record which cannot be read, and an operation which two kinds of record
//! hold, are never taken for an ordinary file. Reading writes nothing.
use super::{
    Draft, Error, Kind, Operation, Request, Stored,
    draft_order::{self, graphical_file},
    letter_draft, lookup, prepared_letter, saved_document, storage_schema, store,
    validate_operation,
};
use crate::{
    career_documents::{DocumentOrigin, VerifiedMember},
    contact_details::DocumentDetails,
    profile_facts::ProfileFact,
};
use rusqlite::OptionalExtension;
use std::path::Path;
use uuid::Uuid;

/// The one record which holds a prepared file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Holder {
    /// The review of a CV or a cover letter, edited CVs among them.
    Review,
    /// The claim of a file saved from an edited letter.
    EditedLetter,
    /// A personal letter, or a file saved from a personal edit of one.
    Personal {
        original: Operation,
        edited: bool,
    },
    TwoColumnCv,
}

impl Holder {
    pub(crate) fn is_personal(&self) -> bool {
        matches!(self, Self::Personal { .. })
    }
}

/// The record of a file with this origin, and none for an imported file.
pub(crate) fn holder_of(root: &Path, origin: &DocumentOrigin) -> Result<Option<Holder>, Error> {
    let Some(operation) = operation_of(origin)? else {
        return Ok(None);
    };
    holder(root, &operation).map(Some)
}

/// As [`holder_of`], for a list of saved documents: the record of a prepared
/// file is also read, so that one which cannot be read is marked. The list
/// shows a personal letter by its mark and needs no more of it.
pub(crate) fn readable_holder_of(
    root: &Path,
    origin: &DocumentOrigin,
) -> Result<Option<Holder>, Error> {
    let Some(operation) = operation_of(origin)? else {
        return Ok(None);
    };
    let holder = holder(root, &operation)?;
    match holder {
        Holder::Review => {
            reading_store(root, |db, _| {
                super::lookup_review_row(db, &operation)?.ok_or(Error::StoreUnavailable)
            })?;
        }
        Holder::EditedLetter => {
            reading_store(root, |db, witness| {
                letter_draft::file_claims::letter_of_file(db, witness, &operation)
            })?;
        }
        Holder::TwoColumnCv => {
            graphical_file::checked_draft(root, &operation)?;
        }
        Holder::Personal { .. } => {}
    }
    Ok(Some(holder))
}

fn operation_of(origin: &DocumentOrigin) -> Result<Option<Operation>, Error> {
    let DocumentOrigin::Generated {
        review_operation,
        review_digest,
    } = origin
    else {
        return Ok(None);
    };
    let operation = Operation {
        operation_id: Uuid::parse_str(review_operation).map_err(|_| Error::StoreUnavailable)?,
        review_digest: review_digest.clone(),
    };
    validate_operation(&operation)?;
    Ok(Some(operation))
}

fn holder(root: &Path, operation: &Operation) -> Result<Holder, Error> {
    let mut bound = store(root, false)?.ok_or(Error::StoreUnavailable)?;
    let db = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let catalogue = storage_schema::recognize(&db)?;
    let id = operation.operation_id.to_string();
    let held = |sql: &str| {
        db.query_row(sql, [&id], |_| Ok(()))
            .optional()
            .map(|row| row.is_some())
            .map_err(|_| Error::StoreUnavailable)
    };
    let review = held("SELECT 1 FROM material_reviews WHERE operation=?1")?;
    let letter =
        catalogue.has_letter_files() && held("SELECT 1 FROM letter_file_claims WHERE request=?1")?;
    let two_column = catalogue.has_graphical_cvs()
        && held("SELECT 1 FROM graphical_cv_reviews WHERE operation=?1")?;
    let holder = match (review, letter, two_column) {
        (true, false, false) if prepared_letter::has_letter_marker(&db, operation)? => {
            Holder::Personal {
                original: operation.clone(),
                edited: false,
            }
        }
        (true, false, false) => Holder::Review,
        (false, true, false) => {
            let original = letter_draft::file_claims::original_of_file(&db, operation)?
                .ok_or(Error::StoreUnavailable)?;
            if prepared_letter::has_letter_marker(&db, &original)? {
                Holder::Personal {
                    original,
                    edited: true,
                }
            } else {
                Holder::EditedLetter
            }
        }
        (false, false, true) => Holder::TwoColumnCv,
        (false, false, false) => return Err(Error::ReviewUnavailable),
        _ => return Err(Error::StoreUnavailable),
    };
    db.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(holder)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PreparedKind {
    Cv,
    CoverLetter,
    EditedCv,
    EditedLetter,
    PersonalLetter,
    TwoColumnCv,
}

/// What the record of a prepared file says about it.
pub(crate) struct Prepared {
    pub(crate) kind: PreparedKind,
    pub(crate) request: Request,
    pub(crate) contact_details: Option<DocumentDetails>,
    /// Every confirmed fact it rests on, those of left-out sections among them.
    pub(crate) facts: Vec<ProfileFact>,
    /// The words of the person which it holds. A personal letter gives none.
    pub(crate) words: Vec<String>,
    /// The saved file does not hold the bytes of its record.
    pub(crate) changed_bytes: bool,
    pub(crate) unfinished_save: bool,
    /// It comes from a saved CV draft.
    pub(crate) saved_draft: bool,
}

/// None for an imported file.
pub(crate) fn read(root: &Path, file: &VerifiedMember) -> Result<Option<Prepared>, Error> {
    let Some(operation) = operation_of(&file.origin)? else {
        return Ok(None);
    };
    let version = &file.member.file_version_id;
    let prepared = match holder(root, &operation)? {
        Holder::Review => {
            let stored = lookup(root, &operation)?.ok_or(Error::StoreUnavailable)?;
            let mut prepared = from_draft(&stored.draft)?;
            with_original_facts(root, &stored.draft, &mut prepared)?;
            prepared.saved_draft = stored.draft.request.kind == Kind::Cv
                && draft_order::holds_revision(root, operation.operation_id)?;
            compare_file(root, &operation, &stored, file, &mut prepared)?;
            prepared
        }
        Holder::EditedLetter => {
            let (stored, bytes, words) = reading_store(root, |db, witness| {
                letter_draft::file_claims::letter_of_file(db, witness, &operation)
            })?;
            let mut prepared = from_draft(&stored.draft)?;
            prepared.kind = PreparedKind::EditedLetter;
            prepared.words = words;
            prepared.changed_bytes = bytes != file.bytes;
            prepared
        }
        Holder::Personal { original, edited } => {
            let (stored, bytes) = reading_store(root, |db, _| {
                let stored = prepared_letter::recorded(db, &original)?;
                let bytes = if edited {
                    letter_draft::file_claims::bytes_of_file(db, &operation)?.1
                } else {
                    stored.bytes.clone()
                };
                Ok((stored, bytes))
            })?;
            let mut prepared = from_draft(&stored.draft)?;
            prepared.kind = PreparedKind::PersonalLetter;
            prepared.changed_bytes = bytes != file.bytes;
            prepared
        }
        Holder::TwoColumnCv => {
            let (draft, bytes, saved) = graphical_file::checked_draft(root, &operation)?;
            let mut prepared = from_draft(&draft)?;
            prepared.kind = PreparedKind::TwoColumnCv;
            prepared.saved_draft = true;
            with_original_facts(root, &draft, &mut prepared)?;
            prepared.changed_bytes = bytes != file.bytes;
            prepared.unfinished_save =
                saved.is_none_or(|document| document.file_version_id != *version);
            prepared
        }
    };
    Ok(Some(prepared))
}

fn from_draft(draft: &Draft) -> Result<Prepared, Error> {
    let kind = match draft.request.kind {
        Kind::Letter => PreparedKind::CoverLetter,
        Kind::Cv if draft.requires_local_packet() => PreparedKind::EditedCv,
        Kind::Cv => PreparedKind::Cv,
    };
    Ok(Prepared {
        kind,
        request: draft.request.clone(),
        contact_details: draft.contact_details.clone(),
        facts: draft.facts.clone(),
        words: draft
            .authored_wording
            .as_ref()
            .map_or_else(Vec::new, |wording| wording.words_in(&draft.paragraphs)),
        changed_bytes: false,
        unfinished_save: false,
        saved_draft: false,
    })
}

/// A CV with left-out sections also rests on the facts of those sections.
fn with_original_facts(root: &Path, draft: &Draft, prepared: &mut Prepared) -> Result<(), Error> {
    if let Some(membership) = &draft.section_membership {
        let original =
            lookup(root, membership.original_review())?.ok_or(Error::StoreUnavailable)?;
        for fact in original.draft.facts {
            if !prepared.facts.contains(&fact) {
                prepared.facts.push(fact);
            }
        }
    }
    Ok(())
}

fn compare_file(
    root: &Path,
    operation: &Operation,
    stored: &Stored,
    file: &VerifiedMember,
    prepared: &mut Prepared,
) -> Result<(), Error> {
    prepared.changed_bytes = stored.bytes != file.bytes;
    if !prepared.changed_bytes {
        prepared.unfinished_save = saved_document(root, operation, stored)?
            .is_none_or(|document| document.file_version_id != file.member.file_version_id);
    }
    Ok(())
}

fn reading_store<T>(
    root: &Path,
    action: impl FnOnce(&rusqlite::Connection, crate::store_file::Witness) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut bound = store(root, false)?.ok_or(Error::StoreUnavailable)?;
    let witness = bound
        .witness
        .witness()
        .map_err(|_| Error::StoreUnavailable)?;
    let db = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let result = action(&db, witness)?;
    db.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}
