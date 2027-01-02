//! Explicit person-authored draft revisions for one exact retained cover letter.
use super::{
    Draft, Error, Kind, Operation, Stored, evidence_digest,
    prepared_letter::OriginalAccess,
    standalone_letter::{ActiveAnchor, with_current},
    storage_schema, valid_id, validate_operation,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(crate) mod file;
pub(crate) mod file_claims;
pub(crate) mod recovery;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Wording {
    opening: String,
    motivation: String,
    closing: String,
}

impl Wording {
    /// What the person wrote, in the order of the letter.
    fn written(&self) -> Vec<String> {
        [&self.opening, &self.motivation, &self.closing]
            .into_iter()
            .filter(|words| !words.trim().is_empty())
            .cloned()
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Slot {
    Opening,
    Motivation,
    Closing,
}

impl Wording {
    fn slots(&self) -> [(Slot, &str); 3] {
        [
            (Slot::Opening, &self.opening),
            (Slot::Motivation, &self.motivation),
            (Slot::Closing, &self.closing),
        ]
    }

    fn valid(&self) -> bool {
        self.slots().into_iter().all(|(_, wording)| {
            wording.chars().count() <= 2000
                && !wording.chars().any(|c| c.is_ascii_control() && c != '\n')
        })
    }

    fn changes_from(&self, before: &Self) -> Vec<Slot> {
        self.slots()
            .into_iter()
            .zip(before.slots())
            .filter_map(|((slot, after), (_, before))| (after != before).then_some(slot))
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Revision {
    id: Uuid,
    original: Operation,
    parent: Option<Uuid>,
    ordinal: u32,
    author: String,
    saved_at: String,
    before: Wording,
    wording: Wording,
    changed_slots: Vec<Slot>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveInput {
    anchor: ActiveAnchor,
    request_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_parent: Option<Uuid>,
    wording: Wording,
}

impl SaveInput {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.anchor.original
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Status {
    Pending,
    Retired,
    Saved { revision: Uuid },
    Conflict { current: Uuid },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    Pending,
    Retired,
    Saved { revision: Revision },
    Conflict { current: Revision },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveResult {
    request_id: Uuid,
    original: Operation,
    expected_parent: Option<Uuid>,
    intended: Wording,
    outcome: Outcome,
}

fn encode(value: &impl Serialize) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::StoreUnavailable)
}

fn read_revision(
    db: &Connection,
    original: &Operation,
    id: Option<Uuid>,
) -> Result<Option<Revision>, Error> {
    let row: Option<(String, u32, Option<String>, String)> = db.query_row(
        "SELECT revision,ordinal,CASE WHEN length(CAST(record AS BLOB))<=110000 THEN record END,digest FROM letter_draft_revisions WHERE original=?1 AND (?2 IS NULL OR revision=?2) ORDER BY ordinal DESC LIMIT 1",
        params![original.operation_id.to_string(), id.map(|id| id.to_string())],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional().map_err(|_| Error::StoreUnavailable)?;
    let Some((id, ordinal, record, digest)) = row else {
        return Ok(None);
    };
    let revision: Revision =
        serde_json::from_str(record.as_deref().ok_or(Error::StoreUnavailable)?)
            .map_err(|_| Error::StoreUnavailable)?;
    storage_schema::require_no_graphical_review(db, revision.id)?;
    if evidence_digest(&revision).map_err(|_| Error::StoreUnavailable)? != digest
        || revision.id.to_string() != id
        || !valid_id(revision.id)
        || revision.ordinal != ordinal
        || revision.original != *original
        || revision.author != "local_person"
        || OffsetDateTime::parse(&revision.saved_at, &Rfc3339).is_err()
        || revision.parent.is_none() != (ordinal == 1)
        || revision
            .parent
            .is_some_and(|id| !valid_id(id) || id == revision.id)
        || (ordinal == 1 && revision.before != Wording::default())
        || !revision.before.valid()
        || !revision.wording.valid()
        || revision.changed_slots.is_empty()
        || revision.changed_slots != revision.wording.changes_from(&revision.before)
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(revision))
}

#[cfg(test)]
pub(super) fn head(root: &Path, original: &Operation) -> Result<Option<Revision>, Error> {
    head_with_access(root, original, OriginalAccess::plain())
}

pub(super) fn head_with_access(
    root: &Path,
    original: &Operation,
    access: OriginalAccess<'_>,
) -> Result<Option<Revision>, Error> {
    let retained = access
        .lookup(root, original)?
        .ok_or(Error::ReviewUnavailable)?;
    if retained.draft.request.kind != Kind::Letter {
        return Err(Error::ReviewUnavailable);
    }
    let revision = super::draft_order::read(root, |db| {
        recheck_retained_in(db, original, &retained, access)?;
        if !storage_schema::recognize(db)?.has_letter_drafts() {
            return Ok(None);
        }
        read_revision(db, original, None)
    })?
    .flatten();
    access.recheck()?;
    Ok(revision)
}

fn recheck_retained_in(
    db: &Connection,
    original: &Operation,
    retained: &Stored,
    access: OriginalAccess<'_>,
) -> Result<(), Error> {
    let current = access
        .lookup_in(db, original)?
        .ok_or(Error::ReviewUnavailable)?;
    if current.draft != retained.draft || current.local_letter != retained.local_letter {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

fn recorded_status(
    db: &Connection,
    input: &SaveInput,
    access: OriginalAccess<'_>,
) -> Result<Option<Status>, Error> {
    if !storage_schema::recognize(db)?.has_letter_drafts() {
        return Ok(None);
    }
    type RawIntent = (Option<String>, Option<String>, Option<String>);
    let row: Option<RawIntent> = db
        .query_row(
            "SELECT CASE WHEN length(CAST(original AS BLOB))=36 THEN original END,
                CASE WHEN length(CAST(intent AS BLOB))<=60000 THEN intent END,
                CASE WHEN length(CAST(outcome AS BLOB))<=128 THEN outcome END
         FROM letter_draft_saves WHERE request=?",
            [input.request_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let (Some(original), Some(intent), Some(outcome)) = row else {
        return Err(Error::StoreUnavailable);
    };
    let retained: SaveInput = serde_json::from_str(&intent).map_err(|_| Error::StoreUnavailable)?;
    let status: Status = serde_json::from_str(&outcome).map_err(|_| Error::StoreUnavailable)?;
    validate_operation(&retained.anchor.original).map_err(|_| Error::StoreUnavailable)?;
    if retained.anchor.original.operation_id.to_string() != original
        || retained.request_id != input.request_id
        || retained.expected_parent.is_some_and(|id| !valid_id(id))
        || !retained.wording.valid()
        || matches!(&status, Status::Saved { revision } | Status::Conflict { current: revision } if !valid_id(*revision))
    {
        return Err(Error::StoreUnavailable);
    }
    // The request UUID alone grants no access to the actual retained original.
    let original = access
        .lookup_in(db, &retained.anchor.original)?
        .ok_or(Error::StoreUnavailable)?;
    if original.draft.request.kind != Kind::Letter || !retained.anchor.matches(&original.draft) {
        return Err(Error::StoreUnavailable);
    }
    if &retained != input {
        // A contradictory terminal reference is unavailable even to a caller
        // whose wording differs. Validate the existing result without adopting it.
        result(db, &retained, &status)?;
        return Err(Error::RequestConflict);
    }
    Ok(Some(status))
}

fn result(db: &Connection, input: &SaveInput, status: &Status) -> Result<SaveResult, Error> {
    let exact =
        |id| read_revision(db, &input.anchor.original, Some(id))?.ok_or(Error::StoreUnavailable);
    let outcome = match status {
        Status::Pending => Outcome::Pending,
        Status::Retired => Outcome::Retired,
        Status::Saved { revision } => {
            let revision = exact(*revision)?;
            if revision.parent != input.expected_parent || revision.wording != input.wording {
                return Err(Error::StoreUnavailable);
            }
            Outcome::Saved { revision }
        }
        Status::Conflict { current } => Outcome::Conflict {
            current: exact(*current)?,
        },
    };
    Ok(SaveResult {
        request_id: input.request_id,
        original: input.anchor.original.clone(),
        expected_parent: input.expected_parent,
        intended: input.wording.clone(),
        outcome,
    })
}

fn recorded_result(
    root: &Path,
    input: &SaveInput,
    access: OriginalAccess<'_>,
) -> Result<Option<SaveResult>, Error> {
    let recorded = super::draft_order::read(root, |db| {
        recorded_status(db, input, access)?
            .map(|status| result(db, input, &status))
            .transpose()
    })?
    .flatten();
    access.recheck()?;
    Ok(recorded)
}

fn with_admitted_original<T>(
    root: &Path,
    input: &SaveInput,
    retained: &Stored,
    action: impl FnOnce(&Connection) -> Result<T, Error>,
    clock: impl FnOnce() -> i64,
    access: OriginalAccess<'_>,
) -> Result<T, Error> {
    let order = super::draft_order::MaterialsWrite::for_first_draft(root)?;
    with_current(root, &retained.draft, |expires_at| {
        let authority_error = Cell::new(None);
        let result = super::draft_order::write_with_commit(
            root,
            &order,
            |db| {
                recheck_retained_in(db, &input.anchor.original, retained, access)?;
                let result = action(db)?;
                access.recheck()?;
                Ok((result, Some(expires_at)))
            },
            || {
                let sampled = clock();
                // The commit clock runs after the transaction's final pause and
                // binding checks. Losing owner authority forces a rollback.
                if let Err(error) = access.recheck() {
                    authority_error.set(Some(error));
                    return i64::MAX;
                }
                sampled
            },
        );
        if let Some(error) = authority_error.into_inner() {
            return Err(error);
        }
        let result = result?;
        access.recheck().map_err(|_| Error::WriteOutcomeUnknown)?;
        Ok(result)
    })
}

fn admit(
    db: &Connection,
    input: &SaveInput,
    access: OriginalAccess<'_>,
) -> Result<Option<SaveResult>, Error> {
    if let Some(status) = recorded_status(db, input, access)? {
        return result(db, input, &status).map(Some);
    }
    if let Some(parent) = input.expected_parent
        && read_revision(db, &input.anchor.original, Some(parent))?.is_none()
    {
        return Err(Error::ReviewUnavailable);
    }
    storage_schema::enable_authored_drafts(db)?;
    file_claims::require_unused_request(db, input.request_id)?;
    db.execute(
        "INSERT INTO letter_draft_saves(request,original,intent,outcome) VALUES(?,?,?,?)",
        params![
            input.request_id.to_string(),
            input.anchor.original.operation_id.to_string(),
            encode(input)?,
            encode(&Status::Pending)?
        ],
    )
    .map_err(|_| Error::StoreUnavailable)?;
    Ok(None)
}

fn append(
    db: &Connection,
    input: &SaveInput,
    access: OriginalAccess<'_>,
) -> Result<SaveResult, Error> {
    let existing = recorded_status(db, input, access)?.ok_or(Error::StoreUnavailable)?;
    if !matches!(existing, Status::Pending) {
        return result(db, input, &existing);
    }
    let head = read_revision(db, &input.anchor.original, None)?;
    let parent = head.as_ref().map(|revision| revision.id);
    let status = if parent != input.expected_parent {
        Status::Conflict {
            current: parent.ok_or(Error::StoreUnavailable)?,
        }
    } else {
        let ordinal = head
            .as_ref()
            .map_or(0, |revision| revision.ordinal)
            .checked_add(1)
            .ok_or(Error::StoreUnavailable)?;
        let before = head.map(|revision| revision.wording).unwrap_or_default();
        let changed_slots = input.wording.changes_from(&before);
        if changed_slots.is_empty() {
            Status::Retired
        } else {
            let revision = Revision {
                id: Uuid::new_v4(),
                original: input.anchor.original.clone(),
                parent,
                ordinal,
                author: "local_person".into(),
                saved_at: OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .map_err(|_| Error::StoreUnavailable)?,
                before,
                wording: input.wording.clone(),
                changed_slots,
            };
            storage_schema::require_no_graphical_review(db, revision.id)?;
            db.execute("INSERT INTO letter_draft_revisions(revision,original,ordinal,record,digest) VALUES(?,?,?,?,?)",
                params![revision.id.to_string(), input.anchor.original.operation_id.to_string(), ordinal, encode(&revision)?, evidence_digest(&revision).map_err(|_| Error::StoreUnavailable)?],
            ).map_err(|_| Error::StoreUnavailable)?;
            Status::Saved {
                revision: revision.id,
            }
        }
    };
    let updated = db
        .execute(
            "UPDATE letter_draft_saves SET outcome=? WHERE request=? AND outcome=?",
            params![
                encode(&status)?,
                input.request_id.to_string(),
                encode(&Status::Pending)?
            ],
        )
        .map_err(|_| Error::StoreUnavailable)?;
    if updated != 1 {
        return Err(Error::StoreUnavailable);
    }
    result(db, input, &status)
}

#[cfg(test)]
pub(crate) fn save(root: &Path, input: SaveInput) -> Result<SaveResult, Error> {
    save_with_access(root, input, OriginalAccess::plain())
}

pub(crate) fn save_with_access(
    root: &Path,
    input: SaveInput,
    access: OriginalAccess<'_>,
) -> Result<SaveResult, Error> {
    save_at_admission_with_access(root, input, || {}, crate::campaign::now, access)
}

#[cfg(test)]
fn save_with_admission(
    root: &Path,
    input: SaveInput,
    after_admission: impl FnOnce(),
) -> Result<SaveResult, Error> {
    save_at_admission(root, input, after_admission, crate::campaign::now)
}

#[cfg(test)]
pub(super) fn save_at_admission(
    root: &Path,
    input: SaveInput,
    after_admission: impl FnOnce(),
    clock: impl FnOnce() -> i64,
) -> Result<SaveResult, Error> {
    save_at_admission_with_access(root, input, after_admission, clock, OriginalAccess::plain())
}

fn save_at_admission_with_access(
    root: &Path,
    input: SaveInput,
    after_admission: impl FnOnce(),
    clock: impl FnOnce() -> i64,
    access: OriginalAccess<'_>,
) -> Result<SaveResult, Error> {
    validate_operation(&input.anchor.original)?;
    if !valid_id(input.request_id)
        || input.expected_parent.is_some_and(|id| !valid_id(id))
        || !input.wording.valid()
    {
        return Err(Error::InvalidRequest);
    }
    if let Some(result) = recorded_result(root, &input, access)? {
        return Ok(result);
    }
    #[cfg(test)]
    super::draft_order::tests::pause_at(root, "letter-after-absent");
    let retained = access
        .lookup(root, &input.anchor.original)?
        .ok_or(Error::ReviewUnavailable)?;
    if retained.draft.request.kind != Kind::Letter || !input.anchor.matches(&retained.draft) {
        return Err(Error::ReviewUnavailable);
    }
    if let Some(result) = with_admitted_original(
        root,
        &input,
        &retained,
        |db| admit(db, &input, access),
        clock,
        access,
    )? {
        return Ok(result);
    }
    // Only the explicit caller that inserted the pending intent can append here.
    // A repeat may recover its recorded status without taking over that admission.
    after_admission();
    with_admitted_original(
        root,
        &input,
        &retained,
        |db| append(db, &input, access),
        crate::campaign::now,
        access,
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        campaign_document_packet::Scope,
        campaign_materials::{
            Reviews, draft_order,
            standalone_letter::{
                self, ActiveAnchor, OriginalLetter, Vacancy,
                tests::{letter_fixture, store_bytes},
            },
        },
    };
    use serde_json::json;
    use std::{fs, sync::mpsc, thread, time::Duration};

    #[cfg(target_os = "linux")]
    #[path = "recovery_ipc.rs"]
    mod recovery_ipc;

    #[cfg(target_os = "linux")]
    #[path = "presentation_ipc.rs"]
    pub(super) mod presentation_ipc;

    #[path = "reviewed_file.rs"]
    pub(in crate::campaign_materials) mod reviewed_file;

    #[cfg(target_os = "linux")]
    #[path = "local_access.rs"]
    mod local_access;

    pub(in crate::campaign_materials) fn wording(
        opening: &str,
        motivation: &str,
        closing: &str,
    ) -> Wording {
        Wording {
            opening: opening.into(),
            motivation: motivation.into(),
            closing: closing.into(),
        }
    }

    fn saved(result: SaveResult) -> Revision {
        let Outcome::Saved { revision } = result.outcome else {
            panic!("expected a saved revision, got {result:?}");
        };
        revision
    }

    pub(in crate::campaign_materials) fn anchor(
        fixture: &standalone_letter::tests::LetterFixture,
        original: Operation,
    ) -> ActiveAnchor {
        ActiveAnchor {
            vacancy: match fixture.scope {
                Scope::Campaign(campaign_id) => Vacancy::Campaign { campaign_id },
                Scope::Panta { context, .. } => Vacancy::Panta {
                    panta_context_id: context,
                },
            },
            assessment: fixture.request.assessment_id,
            selection: fixture.request.selection.clone(),
            original,
        }
    }

    pub(in crate::campaign_materials) fn request(
        anchor: ActiveAnchor,
        expected_parent: Option<Uuid>,
        wording: Wording,
    ) -> SaveInput {
        SaveInput {
            anchor,
            request_id: Uuid::new_v4(),
            expected_parent,
            wording,
        }
    }

    fn counts(root: &Path) -> (i64, i64) {
        super::super::draft_order::read(root, |db| db.query_row(
            "SELECT (SELECT count(*) FROM letter_draft_saves),(SELECT count(*) FROM letter_draft_revisions)",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(|_| Error::StoreUnavailable)).unwrap().unwrap()
    }

    async fn assert_winner_orders(panta: bool) {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = letter_fixture(root, panta).await;
        let reviews = Reviews::default();
        reviews.present(root, &fixture.cv).unwrap();
        let context = json!({
            "campaignId": fixture.request.campaign_id,
            "pantaContextId": fixture.request.panta_context_id,
            "assessmentId": fixture.request.assessment_id,
            "selection": fixture.request.selection,
        });
        let cv = draft_order::take_over(
            root,
            serde_json::from_value(json!({
                "context": context, "review": fixture.cv,
            }))
            .unwrap(),
        )
        .unwrap();
        let cv = serde_json::to_value(cv).unwrap();
        let stores_before = store_bytes(root);
        for (index, winner_index) in [(0, 0), (1, 1)] {
            let original = &fixture.originals[index];
            let anchor = anchor(&fixture, original.0.clone());
            let requests = [
                request(
                    anchor.clone(),
                    None,
                    wording(
                        "First opening",
                        "  Kept exact spacing.\nSecond line.",
                        "Warm regards 🪴",
                    ),
                ),
                request(
                    anchor.clone(),
                    None,
                    wording("Another opening", "Second writer", ""),
                ),
            ];
            let loser_index = 1 - winner_index;
            let (winner, loser) = thread::scope(|scope| {
                let park = |input: SaveInput| {
                    let (at_admission, admitted) = mpsc::sync_channel(0);
                    let (release, released) = mpsc::sync_channel(0);
                    let worker = scope.spawn(move || {
                        save_with_admission(root, input, || {
                            at_admission.send(()).unwrap();
                            released.recv_timeout(Duration::from_secs(8)).unwrap();
                        })
                        .unwrap()
                    });
                    admitted.recv_timeout(Duration::from_secs(8)).unwrap();
                    (worker, release)
                };
                let (loser, release_loser) = park(requests[loser_index].clone());
                let (winner, release_winner) = park(requests[winner_index].clone());
                let before_replay = store_bytes(root);
                let pending = save(root, requests[loser_index].clone()).unwrap();
                assert!(matches!(pending.outcome, Outcome::Pending));
                assert_eq!(pending.intended, requests[loser_index].wording);
                assert_eq!(store_bytes(root), before_replay);
                release_winner.send(()).unwrap();
                let winning_result = winner.join().unwrap();
                release_loser.send(()).unwrap();
                (saved(winning_result), loser.join().unwrap())
            });
            assert!(matches!(loser.outcome, Outcome::Conflict { current } if current == winner));
            assert_eq!(loser.intended, requests[loser_index].wording);
            assert_eq!(winner.wording, requests[winner_index].wording);
            assert_eq!(winner.before, Wording::default());
            assert_eq!(winner.parent, None);
            assert_eq!(winner.ordinal, 1);
            assert_eq!(winner.author, "local_person");
            assert_eq!(
                winner.changed_slots,
                winner.wording.changes_from(&winner.before)
            );
            assert_eq!(
                counts(root),
                ((index * 4 + 2) as i64, (index * 2 + 1) as i64)
            );

            let frozen = store_bytes(root);
            let mut changed = requests[loser_index].clone();
            changed.expected_parent = Some(winner.id);
            assert_eq!(save(root, changed).unwrap_err(), Error::RequestConflict);
            let mut changed = requests[loser_index].clone();
            changed.wording.closing.push('!');
            assert_eq!(save(root, changed).unwrap_err(), Error::RequestConflict);
            let mut changed = requests[loser_index].clone();
            changed.anchor.original = fixture.originals[1 - index].0.clone();
            assert_eq!(save(root, changed).unwrap_err(), Error::RequestConflict);
            assert_eq!(store_bytes(root), frozen);

            let explicit = request(anchor.clone(), Some(winner.id), loser.intended);
            assert_ne!(explicit.request_id, requests[loser_index].request_id);
            let reapplication = saved(save(root, explicit.clone()).unwrap());
            assert_eq!(reapplication.ordinal, 2);
            assert_eq!(reapplication.parent, Some(winner.id));
            assert_eq!(reapplication.before, winner.wording);
            assert_eq!(reapplication.wording, explicit.wording);
            let retired = request(anchor.clone(), Some(reapplication.id), explicit.wording);
            assert!(matches!(
                save(root, retired.clone()).unwrap().outcome,
                Outcome::Retired
            ));
            let frozen = store_bytes(root);
            let mut changed_retired = retired.clone();
            changed_retired.wording.closing.push('!');
            assert_eq!(
                save(root, changed_retired).unwrap_err(),
                Error::RequestConflict
            );
            assert!(matches!(
                save(root, retired).unwrap().outcome,
                Outcome::Retired
            ));
            assert_eq!(
                saved(save(root, requests[winner_index].clone()).unwrap()),
                winner
            );
            assert!(
                matches!(save(root, requests[loser_index].clone()).unwrap().outcome,
                Outcome::Conflict { current } if current == winner)
            );
            let OriginalLetter::Editable {
                original: review,
                draft_revision,
            } = standalone_letter::read_active(root, anchor).unwrap()
            else {
                panic!("expected the saved draft to reopen");
            };
            assert_eq!(draft_revision.as_deref(), Some(&reapplication));
            assert_eq!(review.document, Some(original.1.clone()));
            assert_eq!(
                Reviews::default()
                    .present(root, &original.0)
                    .unwrap()
                    .document,
                Some(original.1.clone())
            );
            assert_eq!(store_bytes(root), frozen);
        }
        assert_eq!(counts(root), (8, 4));
        let cv_after = draft_order::read_draft(
            root,
            serde_json::from_value(json!({
                "context": context, "draftId": cv["binding"]["draftId"],
            }))
            .unwrap(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(serde_json::to_value(cv_after).unwrap(), cv);
        assert_eq!(
            reviews.save(root, &fixture.cv).unwrap_err(),
            Error::DraftOwnsReview
        );
        let stores_after = store_bytes(root);
        for (name, bytes) in stores_before {
            if name != "campaign-reviewed-materials.sqlite3" {
                assert_eq!(stores_after.get(&name), Some(&bytes), "{name}");
            }
        }
    }

    #[test]
    fn competing_authored_saves_retain_the_exact_loser_and_require_a_new_reapply_in_both_orders() {
        tauri::async_runtime::block_on(async {
            assert_winner_orders(false).await;
            assert_winner_orders(true).await;
        });
    }

    #[test]
    fn admitted_save_rechecks_current_source_and_exact_replay_leaves_the_original_pending() {
        tauri::async_runtime::block_on(async {
            let data = tempfile::tempdir().unwrap();
            let root = data.path();
            let fixture = letter_fixture(root, true).await;
            let original = fixture.originals[0].0.clone();
            let input = request(
                anchor(&fixture, original.clone()),
                None,
                wording("My opening", "My reason", ""),
            );
            let pristine = store_bytes(root);
            let mut crossed = input.clone();
            crossed.anchor.selection.revision = "f".repeat(64);
            assert_eq!(save(root, crossed).unwrap_err(), Error::ReviewUnavailable);
            assert_eq!(store_bytes(root), pristine);
            let source = root.join("goal-vacancies.sqlite3");
            let held = root.join("held-vacancies.sqlite3");
            let result =
                save_with_admission(root, input.clone(), || fs::rename(&source, &held).unwrap());
            assert!(result.is_err());
            assert!(!source.exists());
            let frozen = store_bytes(root);
            assert!(matches!(
                save(root, input.clone()).unwrap().outcome,
                Outcome::Pending
            ));
            assert!(head(root, &original).unwrap().is_none());
            assert_eq!(counts(root), (1, 0));
            assert_eq!(store_bytes(root), frozen);
            fs::rename(&held, &source).unwrap();
            let restored = store_bytes(root);
            assert!(matches!(
                save(root, input).unwrap().outcome,
                Outcome::Pending
            ));
            assert!(head(root, &original).unwrap().is_none());
            assert_eq!(store_bytes(root), restored);
        });
    }
}
