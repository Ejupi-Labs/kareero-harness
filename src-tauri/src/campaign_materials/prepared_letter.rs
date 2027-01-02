//! A deliberately prepared Campaign letter uses the material operation's one
//! durable row. Only the original applicant can project its private evidence.
use super::local_letter::LocalLetter;
use super::local_letter_preparation::{
    self as preparation, Expected, Inputs, Intent, Proof, PublicDirection,
};
use super::*;
#[cfg(target_os = "linux")]
use crate::applicant_enrollment_bootstrap::linux::anchor::PendingWritingOwner;
use crate::{
    contact_details::DocumentDetails,
    packet_export::{same_parts::holds_the_same_parts, with_contact_details},
};
use rusqlite::Connection;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Projection {
    pub(crate) letter: LocalLetter,
    pub(crate) direction: PublicDirection,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RecordVersion {
    V1,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frozen {
    local_letter_record: RecordVersion,
    source_draft: Draft,
    proof: Proof,
}

fn inputs(draft: &Draft) -> Inputs<'_> {
    Inputs {
        request: &draft.request,
        source: &draft.source,
        facts: &draft.facts,
    }
}

fn digest<T: Serialize>(value: &T) -> Result<String, Error> {
    evidence_digest(value).map_err(|_| Error::StoreUnavailable)
}

/// Use the same paragraph order for the reviewed original and its personal copy.
/// First-generation files must retain their exact historical byte layout.
pub(super) fn document_paragraphs(
    letter: &LocalLetter,
    opening: &str,
    motivation: &str,
    closing: &str,
) -> Result<Vec<Paragraph>, Error> {
    use super::local_letter::{Segment, Slot, WriterVersion};
    let [application, evidence] = &letter.passages;
    if application.slot != Slot::Application || evidence.slot != Slot::Evidence {
        return Err(Error::StoreUnavailable);
    }
    let mut paragraphs = vec![Paragraph {
        style: ParagraphStyle::Title,
        text: letter.role.clone(),
    }];
    let mut append = |text: &str| {
        if !text.is_empty() {
            paragraphs.extend(text.split('\n').map(|line| Paragraph {
                style: ParagraphStyle::Body,
                text: line.to_owned(),
            }));
        }
    };
    match letter.version {
        WriterVersion::V1 => {
            append(opening);
            append(motivation);
            for segment in application.segments.iter().chain(&evidence.segments) {
                append(segment.text());
            }
            append(closing);
        }
        WriterVersion::V2 => {
            let [
                Segment::Generated { text: greeting },
                Segment::Generated { text: introduction },
            ] = application.segments.as_slice()
            else {
                return Err(Error::StoreUnavailable);
            };
            let Some((Segment::Generated { text: farewell }, body)) =
                evidence.segments.split_last()
            else {
                return Err(Error::StoreUnavailable);
            };
            if body.is_empty() {
                return Err(Error::StoreUnavailable);
            }
            append(if opening.trim().is_empty() {
                greeting
            } else {
                opening
            });
            append(introduction);
            if !motivation.trim().is_empty() {
                append(motivation);
            }
            for segment in body {
                append(segment.text());
            }
            append(if closing.trim().is_empty() {
                farewell
            } else {
                closing
            });
        }
    }
    if paragraphs.len() > 64 {
        return Err(Error::ReviewUnavailable);
    }
    Ok(paragraphs)
}

/// The Word file of a letter, original or edited. A letter without contact
/// details keeps the first way of writing, byte for byte; one with them ends
/// with the name and the details.
pub(super) fn letter_bytes(
    paragraphs: &[Paragraph],
    contact_details: Option<&DocumentDetails>,
) -> Result<Vec<u8>, Error> {
    let bytes = match contact_details {
        None => packet_export::doc_bytes(paragraphs),
        Some(block) => with_contact_details::doc_bytes(&with_contact_details::letter_lines(
            block.details(),
            paragraphs,
        )),
    }
    .map_err(|_| Error::StoreUnavailable)?;
    #[cfg(test)]
    let bytes = super::kept_word_files::from_the_writer(bytes);
    Ok(bytes)
}

fn original_bytes(
    letter: &LocalLetter,
    contact_details: Option<&DocumentDetails>,
) -> Result<Vec<u8>, Error> {
    let paragraphs = document_paragraphs(letter, "", "", "")?;
    let bytes = letter_bytes(&paragraphs, contact_details)?;
    if bytes.len() > DOCX_LIMIT {
        return Err(Error::ReviewUnavailable);
    }
    Ok(bytes)
}

impl Frozen {
    fn encode(&self) -> Result<String, Error> {
        let record = serde_json::to_string(self).map_err(|_| Error::StoreUnavailable)?;
        if record.len() > RECORD_LIMIT {
            return Err(Error::ReviewUnavailable);
        }
        Ok(record)
    }

    /// Refuses a letter which is too long to be kept or written, before anything
    /// is. One which fits without its contact details is told apart, because
    /// shorter details then help.
    fn require_room(&mut self) -> Result<(), Error> {
        let fits = |frozen: &Frozen| {
            frozen.encode()?;
            let details = frozen.source_draft.contact_details.as_ref();
            original_bytes(frozen.proof.letter(), details).map(drop)
        };
        let Err(refusal) = fits(self) else {
            return Ok(());
        };
        let Some(details) = self.source_draft.contact_details.take() else {
            return Err(refusal);
        };
        let without = fits(self);
        self.source_draft.contact_details = Some(details);
        Err(match without {
            Ok(()) => Error::TooLongWithContactDetails,
            Err(_) => refusal,
        })
    }

    fn verify(&self, operation: &Operation, content_digest: &str) -> Result<(), Error> {
        let draft = &self.source_draft;
        if draft.request.operation_id != Some(operation.operation_id)
            || draft.authored_wording.is_some()
            || draft.section_membership.is_some()
            || draft.paragraphs
                != deterministic_paragraphs(&draft.request, &draft.source, &draft.facts)?
            || digest(&(self, content_digest))? != operation.review_digest
        {
            return Err(Error::StoreUnavailable);
        }
        self.proof
            .validate_content(self.proof.intent(), inputs(draft))
    }
}

/// A plain review never gains access to the private row. A historical permit
/// is borrowed only for the synchronous callback holding this one owner.
#[derive(Clone, Copy)]
pub(crate) struct OriginalAccess<'a>(Option<Authorized<'a>>);

#[derive(Clone, Copy)]
struct Authorized<'a> {
    operation: &'a Operation,
    projection: &'a Projection,
    recheck: &'a dyn Fn() -> Result<(), Error>,
    #[cfg(target_os = "linux")]
    matches_applicant: &'a dyn Fn(&PendingWritingOwner) -> bool,
}

impl OriginalAccess<'_> {
    pub(crate) fn plain() -> Self {
        Self(None)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn matches_applicant(self, witness: &PendingWritingOwner) -> bool {
        self.0
            .is_some_and(|access| (access.matches_applicant)(witness))
    }

    pub(crate) fn recheck(self) -> Result<(), Error> {
        if let Some(authorized) = self.0 {
            (authorized.recheck)()?;
        }
        Ok(())
    }

    pub(super) fn lookup_in(
        self,
        db: &Connection,
        operation: &Operation,
    ) -> Result<Option<Stored>, Error> {
        let Some(authorized) = self.0 else {
            return super::lookup_in(db, operation);
        };
        if authorized.operation != operation {
            return Err(Error::ReviewUnavailable);
        }
        self.recheck()?;
        let (mut stored, proof) = read_in(db, operation)?.ok_or(Error::StoreUnavailable)?;
        if proof.letter() != &authorized.projection.letter {
            return Err(Error::StoreUnavailable);
        }
        stored.local_letter = Some(Box::new(authorized.projection.clone()));
        self.recheck()?;
        Ok(Some(stored))
    }

    pub(super) fn lookup(
        self,
        root: &Path,
        operation: &Operation,
    ) -> Result<Option<Stored>, Error> {
        let Some(mut bound) = store(root, false)? else {
            return Ok(None);
        };
        let tx = bound
            .db
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        let result = self.lookup_in(&tx, operation)?;
        tx.commit().map_err(|_| Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;
        Ok(result)
    }
}

/// Verify both sides before authorizing a read. The parser for a legacy
/// source-only Draft cannot deserialize this envelope as an ordinary row.
fn read_in(db: &Connection, operation: &Operation) -> Result<Option<(Stored, Proof)>, Error> {
    validate_operation(operation)?;
    // Applicant access does not confer ownership against another file family.
    storage_schema::require_no_graphical_review(db, operation.operation_id)?;
    let Some((goal, token, record, bytes, content_digest, attempted, draft_digest)) =
        material_row(db, operation)?
    else {
        return Ok(None);
    };
    let frozen: Frozen = serde_json::from_str(&record).map_err(|_| {
        if crate::contact_details::from_later_version(&record, "/sourceDraft") {
            Error::LaterVersion
        } else {
            Error::StoreUnavailable
        }
    })?;
    if frozen.encode()? != record
        || frozen.source_draft.request.selection.goal_id != goal
        || digest(&frozen)? != draft_digest
        || Uuid::parse_str(&token).map_or(true, |id| !valid_id(id) || id.to_string() != token)
        || !(0..=1).contains(&attempted)
    {
        return Err(Error::StoreUnavailable);
    }
    frozen.verify(operation, &content_digest)?;
    let details = frozen.source_draft.contact_details.as_ref();
    let written = original_bytes(frozen.proof.letter(), details)?;
    if !holds_the_same_parts(&bytes, &written) {
        return Err(Error::StoreUnavailable);
    }
    let inspected = career_documents::inspect(filename(&Kind::Letter), bytes.clone())
        .map_err(|_| Error::StoreUnavailable)?;
    if inspected.metadata().content_digest != content_digest {
        return Err(Error::StoreUnavailable);
    }
    let stored = Stored {
        draft: frozen.source_draft,
        token,
        bytes,
        digest: content_digest,
        save_attempted: attempted == 1,
        local_letter: None,
    };
    verify_ordinary(db, operation, &stored)?;
    Ok(Some((stored, frozen.proof)))
}

/// Reads a saved personal letter with every check of its record, bytes and
/// digests which needs no applicant. Its projection is that of a letter which
/// was prepared without a saved writing direction.
#[cfg(test)]
pub(super) fn reread_saved_record(
    db: &Connection,
    operation: &Operation,
) -> Result<(Draft, Projection), Error> {
    let (stored, proof) = read_in(db, operation)?.ok_or(Error::StoreUnavailable)?;
    let projection = Projection {
        letter: proof.letter().clone(),
        direction: PublicDirection::VerifiedEmpty,
    };
    Ok((stored.draft, projection))
}

/// Whether the ordinary read of a personal letter's record succeeds. It asks no
/// applicant and grants no access to the letter.
pub(super) fn record_reads(db: &Connection, operation: &Operation) -> bool {
    matches!(read_in(db, operation), Ok(Some(_)))
}

/// The access of each personal letter of one read, in the order asked. A
/// letter whose record or applicant does not verify has none.
pub(crate) type Originals<'a> = [Option<OriginalAccess<'a>>];

/// Check the applicant once for several personal letters and lend each letter
/// its own access. A change of the applicant during the callback refuses all.
pub(crate) fn with_originals<T>(
    config: Option<&Path>,
    root: &Path,
    operations: &[&Operation],
    use_accesses: impl FnOnce(&Originals<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    #[cfg(all(test, target_os = "linux"))]
    applicant_checks::count();
    let config = config.ok_or(Error::ReviewUnavailable)?;
    // The store is closed again before the applicant is checked: the callback
    // opens it for each letter.
    let frozen: Vec<_> = {
        let mut bound = store(root, false)?.ok_or(Error::StoreUnavailable)?;
        let tx = bound
            .db
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        let frozen = operations
            .iter()
            .map(|operation| {
                validate_operation(operation).ok()?;
                read_in(&tx, operation).ok()?
            })
            .collect();
        tx.commit().map_err(|_| Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;
        frozen
    };
    let letters: Vec<_> = frozen
        .iter()
        .flatten()
        .map(|(stored, proof)| (proof, inputs(&stored.draft)))
        .collect();
    preparation::with_historicals(config, root, &letters, |checked| {
        let mut checked = checked.iter();
        // The guards and projections live until every letter has been read.
        let authorized: Vec<_> = operations
            .iter()
            .zip(&frozen)
            .map(|(operation, frozen)| {
                let (_, proof) = frozen.as_ref()?;
                let (guard, direction) = checked.next()?.as_ref()?;
                let projection = Projection {
                    letter: proof.letter().clone(),
                    direction: direction.clone(),
                };
                let recheck = move || guard.recheck();
                #[cfg(target_os = "linux")]
                let applicant =
                    move |witness: &PendingWritingOwner| guard.matches_applicant(witness);
                Some((
                    *operation,
                    projection,
                    recheck,
                    #[cfg(target_os = "linux")]
                    applicant,
                ))
            })
            .collect();
        let accesses: Vec<_> = authorized
            .iter()
            .map(|letter| {
                letter.as_ref().map(|letter| {
                    OriginalAccess(Some(Authorized {
                        operation: letter.0,
                        projection: &letter.1,
                        recheck: &letter.2,
                        #[cfg(target_os = "linux")]
                        matches_applicant: &letter.3,
                    }))
                })
            })
            .collect();
        use_accesses(&accesses)
    })
}

/// Check the recorded operation before asking which direction is current.
/// A scoped caller may use the same material APIs for a source-only original.
pub(crate) fn with_original<T>(
    config: Option<&Path>,
    root: &Path,
    operation: &Operation,
    use_access: impl FnOnce(OriginalAccess<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    validate_operation(operation)?;
    let frozen = if let Some(mut bound) = store(root, false)? {
        let tx = bound
            .db
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        let local = is_local(&tx, operation)?;
        let row = if local {
            Some(read_in(&tx, operation)?.ok_or(Error::StoreUnavailable)?)
        } else {
            None
        };
        tx.commit().map_err(|_| Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;
        row
    } else {
        None
    };
    let Some((stored, proof)) = frozen else {
        return use_access(OriginalAccess::plain());
    };
    let config = config.ok_or(Error::ReviewUnavailable)?;
    preparation::with_historical(
        config,
        root,
        &proof,
        inputs(&stored.draft),
        |guard, direction| {
            let projection = Projection {
                letter: proof.letter().clone(),
                direction: direction.clone(),
            };
            let access = OriginalAccess(Some(Authorized {
                operation,
                projection: &projection,
                recheck: &|| guard.recheck(),
                #[cfg(target_os = "linux")]
                matches_applicant: &|witness| guard.matches_applicant(witness),
            }));
            let result = use_access(access)?;
            access.recheck()?;
            Ok(result)
        },
    )
}

/// Choose the appropriate explicit presentation or save path. Both readers
/// validate the exact operation again before using the underlying material.
pub(crate) fn is_local_original(root: &Path, operation: &Operation) -> Result<bool, Error> {
    validate_operation(operation)?;
    let Some(bound) = store(root, false)? else {
        return Ok(false);
    };
    let local = is_local(&bound.db, operation)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(local)
}

/// Whether a saved file's operation is a personal letter's: the reviewed
/// original, or a Word file saved from a personal edit of it. Only for saying
/// that Kareero cannot send the file; it grants no access to the letter.
pub(crate) fn is_personal_letter(root: &Path, operation: &Operation) -> Result<bool, Error> {
    validate_operation(operation)?;
    let Some(bound) = store(root, false)? else {
        return Ok(false);
    };
    let original = letter_draft::file_claims::original_of_file(&bound.db, operation)?;
    let personal = has_letter_marker(&bound.db, original.as_ref().unwrap_or(operation))?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(personal)
}

/// Route an operation to the personal letter reader. An identity that another
/// file family also holds is refused and reaches neither reader.
pub(super) fn is_local(db: &Connection, operation: &Operation) -> Result<bool, Error> {
    storage_schema::require_no_graphical_review(db, operation.operation_id)?;
    has_letter_marker(db, operation)
}

/// The marker is only a routing hint. A selected record still needs its exact
/// shape, typed digest, original operation and protected proof verified. A
/// personal letter keeps its mark, and stays unsendable, when its identity is
/// held elsewhere.
fn has_letter_marker(db: &Connection, operation: &Operation) -> Result<bool, Error> {
    let record:Option<String>=db.query_row(
        "SELECT record FROM material_reviews WHERE operation=? AND review_digest=? AND length(CAST(record AS BLOB))<=?",
        params![operation.operation_id.to_string(),operation.review_digest,RECORD_LIMIT as u32],
        |row|row.get(0),
    ).optional().map_err(|_|Error::StoreUnavailable)?;
    let Some(record) = record else {
        return Ok(false);
    };
    let envelope: Value = serde_json::from_str(&record).map_err(|_| Error::StoreUnavailable)?;
    Ok(envelope.get("localLetterRecord").is_some())
}

fn existing(root: &Path, request: &Request) -> Result<Option<Operation>, Error> {
    let id = request
        .operation_id
        .filter(|id| valid_id(*id))
        .ok_or(Error::ReviewUnavailable)?;
    if !matches!(request.scope()?, Scope::Campaign(_)) || request.kind != Kind::Letter {
        return Err(Error::ReviewUnavailable);
    }
    let Some(mut bound) = store(root, false)? else {
        return Ok(None);
    };
    let tx = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let result = operation_in_goal(&tx, &request.selection.goal_id, id)?;
    if result.is_none() {
        // A missing receipt is useful only if this operation is still free.
        // Never invite a retry against another goal or another kind of file.
        let occupied: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE operation=?)",
                [id.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if occupied {
            return Err(Error::RequestConflict);
        }
        draft_order::wording::reject_admitted_key(&tx, id)?;
        letter_draft::file_claims::require_unused_request(&tx, id)?;
    }
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}

fn with_sources<T>(
    root: &Path,
    request: &Request,
    contact_details: Option<&DocumentDetails>,
    action: impl FnOnce(Draft, i64) -> Result<T, Error>,
) -> Result<T, Error> {
    with_verified_draft_source(
        root,
        request.scope()?,
        request.assessment_id,
        &request.selection,
        None,
        |eligibility, source, facts, expires_at| {
            let draft = materialize_from_source(
                root,
                request,
                eligibility,
                facts,
                Error::StaleRevision,
                || Ok(source),
                contact_details,
            )?;
            require_current_authorization(Some(expires_at))?;
            action(draft, expires_at)
        },
    )
}

pub(crate) fn expected(config: &Path, root: &Path, request: &Request) -> Result<Expected, Error> {
    // No preparation puts contact details on a document yet.
    expected_with_details(config, root, request, None)
}

/// With contact details the letter is also composed, without being kept, to
/// refuse one which would be too long.
pub(super) fn expected_with_details(
    config: &Path,
    root: &Path,
    request: &Request,
    contact_details: Option<&DocumentDetails>,
) -> Result<Expected, Error> {
    if existing(root, request)?.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    preparation::with_current(config, root, |guard| {
        with_sources(root, request, contact_details, |draft, expires_at| {
            let expected = guard.expect(inputs(&draft))?;
            if draft.contact_details.is_some() {
                let proof = guard.admit(&expected.intent, inputs(&draft))?;
                Frozen {
                    local_letter_record: RecordVersion::V1,
                    source_draft: draft,
                    proof,
                }
                .require_room()?;
            }
            require_current_authorization(Some(expires_at))?;
            Ok(expected)
        })
    })
}

/// Material locks always precede the document read. Keep the immutable
/// Provided version open until the caller has committed its material row.
fn with_excerpt<T>(
    root: &Path,
    request: &Request,
    action: impl FnOnce(&dyn Fn() -> Result<(), Error>) -> Result<T, Error>,
) -> Result<T, Error> {
    let Some(literal) = &request.narrative else {
        return action(&|| Ok(()));
    };
    DocumentStore::new(root)
        .with_narrative_version(
            &literal.file_version_id,
            &literal.content_digest,
            |_, text, recheck| {
                let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                if !normalized.contains(&literal.excerpt) {
                    return Err(Error::StaleRevision);
                }
                action(&|| recheck().map_err(|_| Error::StoreUnavailable))
            },
        )
        .map_err(|err| {
            if err.code == "document_conflict" {
                Error::StaleRevision
            } else {
                Error::StoreUnavailable
            }
        })?
}

fn replay(
    config: &Path,
    root: &Path,
    operation: &Operation,
    request: &Request,
    intent: &Intent,
) -> Result<Review, Error> {
    with_original(Some(config), root, operation, |access| {
        let Some(authorized) = access.0 else {
            return Err(Error::ReviewUnavailable);
        };
        let bound = store(root, false)?.ok_or(Error::StoreUnavailable)?;
        let (mut stored, proof) = read_in(&bound.db, operation)?.ok_or(Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;
        if &stored.draft.request != request
            || proof.intent() != intent
            || proof.letter() != &authorized.projection.letter
        {
            return Err(Error::ReviewUnavailable);
        }
        stored.local_letter = Some(Box::new(authorized.projection.clone()));
        drop(bound);
        Ok(history_view(root, operation.clone(), stored))
    })
}

fn claim(
    root: &Path,
    guard: &preparation::Guard<'_>,
    frozen: &Frozen,
    expires_at: i64,
) -> Result<(Operation, bool), Error> {
    let request = &frozen.source_draft.request;
    let id = request.operation_id.ok_or(Error::ReviewUnavailable)?;
    let details = frozen.source_draft.contact_details.as_ref();
    let bytes = original_bytes(frozen.proof.letter(), details)?;
    let inspected = career_documents::inspect(filename(&Kind::Letter), bytes.clone())
        .map_err(|_| Error::StoreUnavailable)?;
    let metadata = inspected.metadata();
    let content_digest = metadata.content_digest.clone();
    let operation = Operation {
        operation_id: id,
        review_digest: digest(&(frozen, &content_digest))?,
    };
    let encoded = frozen.encode()?;
    let draft_digest = digest(frozen)?;
    let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::StoreUnavailable)?;
    if let Some(recorded) = operation_in_goal(&tx, &request.selection.goal_id, id)? {
        // Release all locks before resolving the winner against its own evidence.
        return Ok((recorded, false));
    }
    draft_order::wording::reject_admitted_key(&tx, id)?;
    letter_draft::file_claims::require_unused_request(&tx, id)?;
    require_current_authorization(Some(expires_at))?;
    let inserted=tx.execute(
        "INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,0) ON CONFLICT(operation) DO NOTHING",
        params![id.to_string(),request.selection.goal_id,operation.review_digest,draft_digest,
            metadata.token,encoded,bytes,content_digest],
    ).map_err(|_|Error::StoreUnavailable)?;
    if inserted != 1 {
        return Err(Error::ReviewUnavailable);
    }
    with_excerpt(root, request, |recheck| {
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
            .map_err(|_| Error::StoreUnavailable)?;
        guard.recheck()?;
        recheck()?;
        guard_material_commit(&tx, Some(expires_at), crate::campaign::now)?;
        tx.commit().map_err(|_| Error::StoreUnavailable)
    })?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok((operation, true))
}

/// Look up this exact preparation without creating a review, authorizing Save,
/// or requiring today's evidence for a letter already made by its owner.
pub(crate) fn recover(
    config: &Path,
    root: &Path,
    request: &Request,
    intent: &Intent,
) -> Result<Option<Review>, Error> {
    if let Some(operation) = existing(root, request)? {
        return replay(config, root, &operation, request, intent).map(Some);
    }
    let eligible = preparation::with_current(config, root, |guard| {
        with_sources(root, request, None, |draft, expires_at| {
            guard.verify_intent(intent, inputs(&draft))?;
            require_current_authorization(Some(expires_at))?;
            guard.recheck()
        })
    });
    // The original call may have committed while we were checking. A matching
    // immutable receipt remains recoverable even after a preference change.
    if let Some(operation) = existing(root, request)? {
        return replay(config, root, &operation, request, intent).map(Some);
    }
    eligible?;
    Ok(None)
}

pub(crate) fn prepare(
    reviews: &Reviews,
    config: &Path,
    root: &Path,
    request: &Request,
    intent: &Intent,
) -> Result<Review, Error> {
    // No preparation puts contact details on a document yet.
    prepare_with_details(reviews, config, root, request, intent, None)
}

/// The details stand on the frozen source draft. They are not among the inputs
/// which the intent expects and from which the letter is written.
pub(super) fn prepare_with_details(
    reviews: &Reviews,
    config: &Path,
    root: &Path,
    request: &Request,
    intent: &Intent,
    contact_details: Option<&DocumentDetails>,
) -> Result<Review, Error> {
    if let Some(operation) = existing(root, request)? {
        return replay(config, root, &operation, request, intent);
    }
    prepare_after_miss(reviews, config, root, request, intent, contact_details)
}

fn prepare_after_miss(
    reviews: &Reviews,
    config: &Path,
    root: &Path,
    request: &Request,
    intent: &Intent,
    contact_details: Option<&DocumentDetails>,
) -> Result<Review, Error> {
    let claim_result = preparation::with_current(config, root, |guard| {
        with_sources(root, request, contact_details, |draft, expires_at| {
            let proof = guard.admit(intent, inputs(&draft))?;
            let mut frozen = Frozen {
                local_letter_record: RecordVersion::V1,
                source_draft: draft,
                proof,
            };
            frozen.require_room()?;
            claim(root, guard, &frozen, expires_at)
        })
    });
    let (operation, created) = match claim_result {
        Ok(result) => result,
        Err(error) => {
            // Another Prepare may have finished while this caller waited
            // for the original applicant. Recheck only after releasing the
            // current guard. A replay never grants permission to save.
            let Some(winner) = existing(root, request)? else {
                return Err(error);
            };
            return replay(config, root, &winner, request, intent);
        }
    };
    let review = replay(config, root, &operation, request, intent)?;
    if created && matches!(review.state, State::Reviewed) {
        reviews.remember(root, &operation)?;
    }
    Ok(review)
}

pub(crate) fn present(
    reviews: &Reviews,
    config: &Path,
    root: &Path,
    operation: &Operation,
) -> Result<Review, Error> {
    with_original(Some(config), root, operation, |access| {
        if access.0.is_none() {
            return Err(Error::ReviewUnavailable);
        }
        let retained = access
            .lookup(root, operation)?
            .ok_or(Error::ReviewUnavailable)?;
        let current = project(root, operation.clone(), retained)?;
        if matches!(current.state, State::Saved | State::SavePending) {
            return Ok(current);
        }
        standalone_letter::with_current(root, &current.draft, |expires_at| {
            let latest = access
                .lookup(root, operation)?
                .ok_or(Error::ReviewUnavailable)?;
            if latest.draft != current.draft || latest.local_letter != current.local_letter {
                return Err(Error::ReviewUnavailable);
            }
            let review = project(root, operation.clone(), latest)?;
            if matches!(review.state, State::Reviewed) {
                require_current_authorization(Some(expires_at))?;
                access.recheck()?;
                reviews.remember(root, operation)?;
            }
            Ok(review)
        })
    })
}

pub(crate) fn check(
    config: &Path,
    root: &Path,
    operation: &Operation,
) -> Result<Option<StoredDocument>, Error> {
    with_original(Some(config), root, operation, |access| {
        if access.0.is_none() {
            return Err(Error::ReviewUnavailable);
        }
        let retained = access
            .lookup(root, operation)?
            .ok_or(Error::ReviewUnavailable)?;
        saved_document(root, operation, &retained)
    })
}

pub(crate) fn save(
    reviews: &Reviews,
    config: &Path,
    root: &Path,
    operation: &Operation,
) -> Result<StoredDocument, Error> {
    with_original(Some(config), root, operation, |access| {
        if access.0.is_none() {
            return Err(Error::ReviewUnavailable);
        }
        let retained = access
            .lookup(root, operation)?
            .ok_or(Error::ReviewUnavailable)?;
        draft_order::guard_generic_file_save(root, operation)?;
        if let Some(saved) = saved_document(root, operation, &retained)? {
            return Ok(saved);
        }
        if retained.save_attempted
            || !reviews
                .presented
                .lock()
                .map_err(|_| Error::StoreUnavailable)?
                .contains(&(root.to_owned(), operation.clone()))
        {
            return Err(Error::ReviewUnavailable);
        }
        standalone_letter::with_current(root, &retained.draft, |expires_at| {
            let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
            let tx = bound
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| Error::StoreUnavailable)?;
            draft_order::require_legacy_file_claim(&tx, operation)?;
            if access.lookup_in(&tx, operation)?.as_ref() != Some(&retained) {
                return Err(Error::ReviewUnavailable);
            }
            let changed=tx.execute(
                "UPDATE material_reviews SET save_attempted=1 WHERE operation=? AND review_digest=? AND save_attempted=0",
                params![operation.operation_id.to_string(),operation.review_digest],
            ).map_err(|_|Error::StoreUnavailable)?;
            if changed != 1 {
                return Err(Error::ReviewUnavailable);
            }
            with_excerpt(root, &retained.draft.request, |recheck| {
                career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                access.recheck()?;
                recheck()?;
                guard_material_commit(&tx, Some(expires_at), crate::campaign::now)?;
                tx.commit().map_err(|_| Error::StoreUnavailable)
            })?;
            bound.recheck().map_err(|_| Error::StoreUnavailable)
        })?;
        access.recheck()?;
        import_frozen(root, operation, retained)
    })
}

/// How often this thread checked an applicant for a read of several letters.
#[cfg(all(test, target_os = "linux"))]
pub(crate) mod applicant_checks {
    use std::cell::Cell;
    thread_local!(static COUNT: Cell<usize> = const { Cell::new(0) });
    pub(super) fn count() {
        COUNT.with(|count| count.set(count.get() + 1));
    }
    pub(crate) fn taken() -> usize {
        COUNT.with(Cell::take)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
