//! Native lineage for explicitly selected campaign CV reviews.
use super::{
    Draft, Error, Kind, Operation, Review, Selection, Stored, career_document_db, evidence_digest,
    history_view, lookup_in, storage_schema, store, valid_id, validate_operation,
};
use crate::contact_details::{self, DocumentDetails};
use crate::vacancy_assessment::matching::ObservationVersion;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(crate) mod graphical_file;
mod historical_file;
pub(crate) mod layout_preview;
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) mod original_export;
pub(crate) mod retained_photo;
#[cfg(all(test, unix))]
pub(super) use historical_file::row_reads as historical_row_reads;
pub(crate) mod saved_binding;
pub(super) mod section_membership;
#[cfg(test)]
pub(crate) use historical_file::HistoricalFileError;
pub(crate) use historical_file::{HistoricalSavedCv, SavedCvEntry, read_historical_saved_cv};
pub(super) use historical_file::{PacketClaim, verify_packet_claim};
use section_membership::{MembershipChange, MembershipSource};

#[path = "cv_wording_requests.rs"]
pub(crate) mod wording;

const PAGE_SIZE: usize = 12;
const ORDER_LIMIT: usize = 32;
const METADATA_LIMIT: u32 = 64 * 1024;

pub(super) fn read<T>(
    root: &Path,
    action: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    read_with_store(root, |db, _| action(db))
}

pub(super) fn read_with_store<T>(
    root: &Path,
    action: impl FnOnce(&Connection, &crate::store_file::StoreFile) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    let Some(mut bound) = store(root, false)? else {
        return Ok(None);
    };
    let tx = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let result = if storage_schema::recognize(&tx)?.has_cv_drafts() {
        Some(action(&tx, &bound.witness)?)
    } else {
        None
    };
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}

/// A draft action that can leave the original catalogue takes lifecycle ownership
/// before entering any of its source guards. Existing-draft writes cannot upgrade it.
pub(super) enum MaterialsWrite {
    ExistingDraft,
    FirstDraft(crate::store_file::ProfileLifecycle),
}

impl MaterialsWrite {
    pub(super) fn for_first_draft(root: &Path) -> Result<Self, Error> {
        if read(root, |_| Ok(()))?.is_some() {
            return Ok(Self::ExistingDraft);
        }
        crate::store_file::ProfileLifecycle::for_materials(root)
            .map(Self::FirstDraft)
            .map_err(|_| Error::StoreUnavailable)
    }

    fn verify_upgrade(&self, witness: &crate::store_file::StoreFile) -> Result<(), Error> {
        let Self::FirstDraft(order) = self else {
            return Err(Error::ReviewUnavailable);
        };
        let (root, _) = witness.witness().map_err(|_| Error::StoreUnavailable)?;
        order.recheck(root).map_err(|_| Error::StoreUnavailable)
    }
}

fn write<T>(root: &Path, action: impl FnOnce(&Connection) -> Result<T, Error>) -> Result<T, Error> {
    let order = MaterialsWrite::for_first_draft(root)?;
    write_with_commit(
        root,
        &order,
        |db| Ok((action(db)?, None)),
        crate::campaign::now,
    )
}

pub(super) fn write_with_commit<T>(
    root: &Path,
    order: &MaterialsWrite,
    action: impl FnOnce(&Connection) -> Result<(T, Option<i64>), Error>,
    clock: impl FnOnce() -> i64,
) -> Result<T, Error> {
    let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::StoreUnavailable)?;
    let upgrading = storage_schema::ensure_cv_drafts(&tx, || order.verify_upgrade(&bound.witness))?;
    let (result, expires_at) = action(&tx)?;
    career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    if upgrading {
        order.verify_upgrade(&bound.witness)?;
    }
    if let Some(expires_at) = expires_at {
        #[cfg(test)]
        {
            tests::inspect_next_commit(root, &tx, expires_at);
            tests::pause_at(root, "bound-order-commit");
        }
        commit_with_live_authority(&tx, expires_at, clock)?;
    }
    tx.commit().map_err(|_| Error::WriteOutcomeUnknown)?;
    bound.recheck().map_err(|_| Error::WriteOutcomeUnknown)?;
    Ok(result)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    campaign_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    panta_context_id: Option<Uuid>,
    assessment_id: Uuid,
    selection: Selection,
}

impl DraftContext {
    fn validate(&self) -> Result<(), Error> {
        let selection = &self.selection;
        if !valid_id(self.assessment_id)
            || !Uuid::parse_str(&selection.goal_id).is_ok_and(valid_id)
            || !digest_text(&selection.vacancy_id)
            || !matches!((self.campaign_id, self.panta_context_id), (Some(id), None) | (None, Some(id)) if valid_id(id))
            || !digest_text(&selection.revision)
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftScope {
    context: DraftContext,
    publication: ObservationVersion,
}

impl DraftScope {
    fn from_material(draft: &Draft) -> Result<Self, Error> {
        let request = &draft.request;
        if request.kind != Kind::Cv {
            return Err(Error::ReviewUnavailable);
        }
        let context = DraftContext {
            campaign_id: request.campaign_id,
            panta_context_id: request.panta_context_id,
            assessment_id: request.assessment_id,
            selection: request.selection.clone(),
        };
        let publication = decode(
            draft
                .eligibility
                .get("observationRevision")
                .ok_or(Error::StoreUnavailable)?
                .clone(),
        )?;
        let scope = Self {
            context,
            publication,
        };
        scope.validate().map_err(|_| Error::StoreUnavailable)?;
        Ok(scope)
    }

    fn validate(&self) -> Result<(), Error> {
        self.context.validate()?;
        let publication = &self.publication;
        if !valid_id(publication.verification_id)
            || ![
                &publication.response_sha256,
                &publication.content_sha256,
                &publication.text_sha256,
            ]
            .into_iter()
            .all(|value| digest_text(value))
        {
            return Err(Error::InvalidRequest);
        }
        encode(self)?;
        Ok(())
    }
}

fn digest_text(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn encode(value: &impl Serialize) -> Result<String, Error> {
    let record = serde_json::to_string(value).map_err(|_| Error::StoreUnavailable)?;
    if record.len() > METADATA_LIMIT as usize {
        return Err(Error::InvalidRequest);
    }
    Ok(record)
}

fn decode<T: DeserializeOwned>(record: serde_json::Value) -> Result<T, Error> {
    serde_json::from_value(record).map_err(|_| Error::StoreUnavailable)
}

fn decode_record<T: DeserializeOwned>(record: &str) -> Result<T, Error> {
    serde_json::from_str(record).map_err(|_| Error::StoreUnavailable)
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FactReference {
    id: String,
    revision: String,
}

impl FactReference {
    fn is_valid(&self) -> bool {
        Uuid::parse_str(&self.id).is_ok_and(valid_id)
            && Uuid::parse_str(&self.revision).is_ok_and(valid_id)
    }
}

fn order_for(draft: &Draft) -> Vec<FactReference> {
    draft
        .request
        .facts
        .iter()
        .map(|fact| FactReference {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Revision {
    operation: Operation,
    parent: Option<Operation>,
    ordinal: u32,
    author: String,
    saved_at: String,
    order: Vec<FactReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_wording_digest: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::present_field"
    )]
    section_membership_digest: Option<String>,
    /// The request which last gave this draft its contact details. Without it
    /// the revision holds those of the original review.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::present_field"
    )]
    contact_details_from: Option<Uuid>,
}

impl Revision {
    fn new(
        operation: Operation,
        parent: Option<&Revision>,
        order: Vec<FactReference>,
    ) -> Result<Self, Error> {
        Ok(Self {
            operation,
            parent: parent.map(|revision| revision.operation.clone()),
            ordinal: match parent {
                Some(revision) => revision
                    .ordinal
                    .checked_add(1)
                    .ok_or(Error::StoreUnavailable)?,
                None => 1,
            },
            author: "Local editor".into(),
            saved_at: OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .map_err(|_| Error::StoreUnavailable)?,
            order,
            authored_wording_digest: None,
            section_membership_digest: None,
            contact_details_from: parent.and_then(|revision| revision.contact_details_from),
        })
    }
}

fn insert_revision(db: &Connection, draft_id: Uuid, revision: &Revision) -> Result<(), Error> {
    db.execute(
        "INSERT INTO cv_draft_revisions VALUES(?,?,?,?)",
        params![
            revision.operation.operation_id.to_string(),
            draft_id.to_string(),
            revision.ordinal,
            encode(revision)?
        ],
    )
    .map_err(|_| Error::StoreUnavailable)?;
    Ok(())
}

fn revision_in(db: &Connection, id: Uuid) -> Result<Option<(Uuid, Revision)>, Error> {
    #[cfg(all(test, unix))]
    historical_row_reads::revision();
    let row: Option<(Option<String>, u32, Option<String>)> = db
        .query_row(
            "SELECT CASE WHEN length(draft)=36 THEN draft END, ordinal,
                CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END
         FROM cv_draft_revisions WHERE operation=?1",
            params![id.to_string(), METADATA_LIMIT],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    row.map(|(draft_id, ordinal, record)| {
        let draft_id = draft_id.ok_or(Error::StoreUnavailable)?;
        let record = record.ok_or(Error::StoreUnavailable)?;
        let draft_id = Uuid::parse_str(&draft_id).map_err(|_| Error::StoreUnavailable)?;
        let revision: Revision = decode_record(&record)?;
        if !valid_id(draft_id)
            || revision.operation.operation_id != id
            || revision.ordinal != ordinal
            || revision.order.len() > ORDER_LIMIT
            || revision.author != "Local editor"
            || OffsetDateTime::parse(&revision.saved_at, &Rfc3339).is_err()
            || (revision.parent.is_none() != (ordinal == 1))
            || revision
                .contact_details_from
                .is_some_and(|request| ordinal <= 1 || !valid_id(request))
            || revision
                .section_membership_digest
                .as_ref()
                .is_some_and(|digest| ordinal <= 1 || !digest_text(digest))
            || revision
                .authored_wording_digest
                .as_ref()
                .is_some_and(|digest| ordinal <= 1 || !digest_text(digest))
        {
            return Err(Error::StoreUnavailable);
        }
        validate_operation(&revision.operation).map_err(|_| Error::StoreUnavailable)?;
        if let Some(parent) = &revision.parent {
            validate_operation(parent).map_err(|_| Error::StoreUnavailable)?;
        }
        Ok((draft_id, revision))
    })
    .transpose()
}

fn verified_material(
    db: &Connection,
    scope: &DraftScope,
    revision: &Revision,
) -> Result<Stored, Error> {
    let material = lookup_in(db, &revision.operation)?.ok_or(Error::StoreUnavailable)?;
    if DraftScope::from_material(&material.draft)? != *scope
        || order_for(&material.draft) != revision.order
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(material)
}

/// `original` is the material of the draft's first revision, where the caller
/// already holds it.
pub(super) fn check_unauthored_material(
    db: &Connection,
    operation: &Operation,
    material: &Draft,
    original: Option<&Draft>,
) -> Result<(), Error> {
    if !storage_schema::recognize(db)?.has_cv_drafts() {
        return Ok(());
    }
    let Some((draft_id, revision)) = revision_in(db, operation.operation_id)? else {
        return Ok(());
    };
    if revision.operation != *operation
        || revision.authored_wording_digest.is_some()
        || revision.section_membership_digest.is_some()
        || section_membership::parent_has_membership(db, &revision)?
    {
        return Err(Error::StoreUnavailable);
    }
    if revision.ordinal <= 1 {
        return Ok(());
    }
    let draft = RetainedDraft::by_id(db, draft_id)?.ok_or(Error::StoreUnavailable)?;
    let revision = draft.exact_revision(db, operation)?;
    let read = match (original, revision.contact_details_from) {
        (None, None) => {
            let root = draft
                .revision(db, draft.root)?
                .ok_or(Error::StoreUnavailable)?;
            // An original which cannot be read proves nothing either way, like
            // a missing one, and must not close a revision which is sound.
            super::lookup_review_row(db, &root.operation).ok().flatten()
        }
        _ => None,
    };
    check_contact_details(
        db,
        &draft,
        &revision,
        material,
        original.or(read.as_ref().map(|stored| &stored.draft)),
    )
}

/// A revision holds the contact details of its original review, or exactly those
/// of the recorded request which last set them. A missing or unreadable original
/// leaves the first of these unproved, as it does the rest of that revision.
fn check_contact_details(
    db: &Connection,
    draft: &RetainedDraft,
    revision: &Revision,
    material: &Draft,
    original: Option<&Draft>,
) -> Result<(), Error> {
    let held = &material.contact_details;
    let agrees = match revision.contact_details_from {
        None => original.is_none_or(|original| original.contact_details == *held),
        // The request's row is read by itself: `order_save_in` verifies the
        // material again and would come back here without end.
        Some(request) => {
            let (_, save) = order_row(db, draft, request)?.ok_or(Error::StoreUnavailable)?;
            let SaveOutcome::Committed { revision: set } = &save.outcome else {
                return Err(Error::StoreUnavailable);
            };
            save.request.intent.contact_details() == Some(held)
                && set.operation.operation_id == request
                && (revision.operation.operation_id != request
                    || (set == revision && revision.parent.as_ref() == Some(&save.request.parent)))
        }
    };
    agrees.then_some(()).ok_or(Error::StoreUnavailable)
}

pub(super) fn verify_authored_material(
    db: &Connection,
    operation: &Operation,
    stored: &Stored,
    wording: &super::cv_wording::AuthoredWording,
) -> Result<(), Error> {
    let (draft_id, root_operation) = wording.binding();
    let draft = RetainedDraft::by_id(db, draft_id)?.ok_or(Error::StoreUnavailable)?;
    let revision = draft.exact_revision(db, operation)?;
    check_authored_revision(db, &draft, &revision, stored, wording)?;
    let root_revision = draft.exact_revision(db, root_operation)?;
    let root = super::lookup_review_row(db, root_operation)?.ok_or(Error::StoreUnavailable)?;
    verify_authored_contents(
        db,
        &draft,
        &revision,
        stored,
        wording,
        (&root_revision, &root),
    )
}

fn check_authored_revision(
    db: &Connection,
    draft: &RetainedDraft,
    revision: &Revision,
    stored: &Stored,
    wording: &super::cv_wording::AuthoredWording,
) -> Result<(), Error> {
    let (draft_id, root_operation) = wording.binding();
    if revision.ordinal <= 1
        || revision.section_membership_digest.is_some()
        || section_membership::parent_has_membership(db, revision)?
        || revision.authored_wording_digest.as_ref() != Some(&key(wording)?)
        || order_for(&stored.draft) != revision.order
        || DraftScope::from_material(&stored.draft)? != draft.scope
        || draft.id != draft_id
        || draft.root != root_operation.operation_id
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn verify_authored_contents(
    db: &Connection,
    draft: &RetainedDraft,
    revision: &Revision,
    stored: &Stored,
    wording: &super::cv_wording::AuthoredWording,
    (root_revision, root): (&Revision, &Stored),
) -> Result<(), Error> {
    check_contact_details(db, draft, revision, &stored.draft, Some(&root.draft))?;
    if &root_revision.operation != wording.binding().1
        || root_revision.authored_wording_digest.is_some()
        || DraftScope::from_material(&root.draft)? != draft.scope
        || order_for(&root.draft) != root_revision.order
        || wording.rebuild(
            &root.draft,
            &stored.draft,
            stored.draft.contact_details.as_ref(),
        )? != stored.draft
        || !super::docx_holds(&stored.draft, &stored.bytes)?
        || has_exact_file_claim(db, draft.id, &revision.operation)? != stored.save_attempted
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn key(value: &impl Serialize) -> Result<String, Error> {
    evidence_digest(value).map_err(|_| Error::StoreUnavailable)
}

fn uuid_from_store(value: &str) -> Result<Uuid, Error> {
    let id = Uuid::parse_str(value).map_err(|_| Error::StoreUnavailable)?;
    valid_id(id).then_some(id).ok_or(Error::StoreUnavailable)
}

struct RetainedDraft {
    id: Uuid,
    scope: DraftScope,
    root: Uuid,
    head: Uuid,
}

impl RetainedDraft {
    fn by_id(db: &Connection, id: Uuid) -> Result<Option<Self>, Error> {
        type Row = (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let row: Option<Row> = db
            .query_row(
                "SELECT CASE WHEN length(context_key)=64 THEN context_key END,
                    CASE WHEN length(scope_key)=64 THEN scope_key END,
                    CASE WHEN length(CAST(scope AS BLOB))<=?2 THEN scope END,
                    CASE WHEN length(root)=36 THEN root END,
                    CASE WHEN length(head)=36 THEN head END
             FROM cv_drafts WHERE id=?1",
                params![id.to_string(), METADATA_LIMIT],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?;
        row.map(|fields| {
            let (Some(context_key), Some(scope_key), Some(raw_scope), Some(root), Some(head)) =
                fields
            else {
                return Err(Error::StoreUnavailable);
            };
            let scope: DraftScope = decode_record(&raw_scope)?;
            scope.validate().map_err(|_| Error::StoreUnavailable)?;
            if context_key != key(&scope.context)? || scope_key != key(&scope)? {
                return Err(Error::StoreUnavailable);
            }
            Ok(Self {
                id,
                scope,
                root: uuid_from_store(&root)?,
                head: uuid_from_store(&head)?,
            })
        })
        .transpose()
    }

    fn for_scope(db: &Connection, scope: &DraftScope) -> Result<Option<Self>, Error> {
        let id: Option<String> = db
            .query_row(
                "SELECT id FROM cv_drafts WHERE scope_key=?",
                [key(scope)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?;
        id.map(|id| {
            let draft = Self::by_id(db, uuid_from_store(&id)?)?.ok_or(Error::StoreUnavailable)?;
            (draft.scope == *scope)
                .then_some(draft)
                .ok_or(Error::StoreUnavailable)
        })
        .transpose()
    }

    fn for_context(db: &Connection, context: &DraftContext) -> Result<Option<Self>, Error> {
        let mut query = db
            .prepare("SELECT id FROM cv_drafts WHERE context_key=? AND length(id)=36 LIMIT 2")
            .map_err(|_| Error::StoreUnavailable)?;
        let ids = query
            .query_map([key(context)?], |row| row.get::<_, String>(0))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|_| Error::StoreUnavailable)?;
        match ids.as_slice() {
            [] => Ok(None),
            [id] => {
                let draft =
                    Self::by_id(db, uuid_from_store(id)?)?.ok_or(Error::StoreUnavailable)?;
                (draft.scope.context == *context)
                    .then_some(Some(draft))
                    .ok_or(Error::StoreUnavailable)
            }
            _ => Err(Error::StoreUnavailable),
        }
    }

    fn exact(db: &Connection, scope: &DraftScope, id: Uuid) -> Result<Self, Error> {
        let draft = Self::by_id(db, id)?.ok_or(Error::ReviewUnavailable)?;
        (draft.scope == *scope)
            .then_some(draft)
            .ok_or(Error::ReviewUnavailable)
    }

    fn revision(&self, db: &Connection, id: Uuid) -> Result<Option<Revision>, Error> {
        let Some((draft_id, revision)) = revision_in(db, id)? else {
            return Ok(None);
        };
        if draft_id != self.id {
            return Ok(None);
        }
        if (revision.ordinal == 1) != (id == self.root) {
            return Err(Error::StoreUnavailable);
        }
        if let Some(parent) = &revision.parent {
            let (parent_draft, previous) =
                revision_in(db, parent.operation_id)?.ok_or(Error::StoreUnavailable)?;
            if parent_draft != self.id
                || previous.operation != *parent
                || previous.ordinal.checked_add(1) != Some(revision.ordinal)
                // Contact details are inherited unless this revision's own
                // request set them.
                || (revision.contact_details_from != previous.contact_details_from
                    && revision.contact_details_from != Some(id))
            {
                return Err(Error::StoreUnavailable);
            }
        }
        Ok(Some(revision))
    }

    fn exact_revision(&self, db: &Connection, operation: &Operation) -> Result<Revision, Error> {
        self.revision(db, operation.operation_id)?
            .filter(|revision| revision.operation == *operation)
            .ok_or(Error::ReviewUnavailable)
    }

    fn head(&self, db: &Connection) -> Result<Revision, Error> {
        self.revision(db, self.head)?.ok_or(Error::StoreUnavailable)
    }

    fn insert(db: &Connection, scope: DraftScope, revision: &Revision) -> Result<Self, Error> {
        let id = Uuid::new_v4();
        let root = revision.operation.operation_id;
        db.execute(
            "INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)",
            params![
                id.to_string(),
                key(&scope.context)?,
                key(&scope)?,
                encode(&scope)?,
                root.to_string(),
                root.to_string()
            ],
        )
        .map_err(|_| Error::StoreUnavailable)?;
        insert_revision(db, id, revision)?;
        Ok(Self {
            id,
            scope,
            root,
            head: root,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftBinding {
    scope: DraftScope,
    draft_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum OrderIntent {
    Reorder,
    Restore {
        revision: Operation,
    },
    OmitSection {
        target: FactReference,
    },
    RestoreSection {
        target: FactReference,
    },
    /// Give the CV the saved contact details, or none, and keep the rest.
    UseDetails {
        // Required: an absent member is a mistake, `null` asks for no details.
        #[serde(deserialize_with = "Option::deserialize")]
        contact_details: Option<DocumentDetails>,
    },
}

impl OrderIntent {
    fn membership_change(&self) -> Option<MembershipChange<'_>> {
        match self {
            Self::OmitSection { target } => Some(MembershipChange::Omit(target)),
            Self::RestoreSection { target } => Some(MembershipChange::Restore(target)),
            Self::Reorder | Self::Restore { .. } | Self::UseDetails { .. } => None,
        }
    }

    /// The details which this request sets, `None` inside for no details.
    fn contact_details(&self) -> Option<&Option<DocumentDetails>> {
        match self {
            Self::UseDetails { contact_details } => Some(contact_details),
            _ => None,
        }
    }

    /// Whether the parent already is what a request without a membership change
    /// asks for, so that saving it adds no revision.
    fn changes_nothing(&self, order: &[FactReference], parent: &Revision, held: &Draft) -> bool {
        match self {
            Self::Reorder => parent.order == order,
            Self::UseDetails { contact_details } => held.contact_details == *contact_details,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StageInput {
    binding: DraftBinding,
    request_id: Uuid,
    parent: Operation,
    order: Vec<FactReference>,
    intent: OrderIntent,
}

impl StageInput {
    fn uses_membership(&self, parent: &Revision) -> bool {
        self.intent.membership_change().is_some() || parent.section_membership_digest.is_some()
    }

    fn validate(&self) -> Result<(), Error> {
        self.binding.scope.validate()?;
        validate_operation(&self.parent)?;
        if let OrderIntent::Restore { revision } = &self.intent {
            validate_operation(revision)?;
        }
        if !valid_id(self.binding.draft_id)
            || !valid_id(self.request_id)
            || self.order.len() > ORDER_LIMIT
            || self
                .order
                .iter()
                .map(|fact| &fact.id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                != self.order.len()
            || self.order.iter().any(|fact| !fact.is_valid())
            || self
                .intent
                .membership_change()
                .is_some_and(|change| !change.target().is_valid())
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

fn permutation(order: &[FactReference], parent: &[FactReference]) -> bool {
    use std::collections::HashSet;
    let ordered: HashSet<_> = order.iter().collect();
    let retained: HashSet<_> = parent.iter().collect();
    ordered.len() == order.len() && retained.len() == parent.len() && ordered == retained
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SaveOutcome {
    Pending,
    Committed { revision: Revision },
    Unchanged { revision: Revision },
    Refused { reason: Refusal },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Refusal {
    InvalidOrder,
    InvalidRestore,
    InvalidOmission,
    InvalidSectionRestore,
    InsufficientContent,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OrderSave {
    request: StageInput,
    payload_digest: String,
    outcome: SaveOutcome,
}

/// One recorded request of this draft, before anything it names is verified.
fn order_row(
    db: &Connection,
    draft: &RetainedDraft,
    id: Uuid,
) -> Result<Option<(Revision, OrderSave)>, Error> {
    let row = db
        .query_row(
            "SELECT CASE WHEN length(payload_digest)=64 THEN payload_digest END,
                CASE WHEN length(CAST(record AS BLOB))<=?3 THEN record END,
                CASE WHEN length(CAST(outcome AS BLOB))<=?3 THEN outcome END
         FROM cv_order_saves WHERE request=?1 AND draft=?2",
            params![id.to_string(), draft.id.to_string(), METADATA_LIMIT],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some((payload_digest, record, outcome)) = row else {
        return Ok(None);
    };
    let (Some(payload_digest), Some(record), Some(outcome)): (
        Option<String>,
        Option<String>,
        Option<String>,
    ) = (payload_digest, record, outcome) else {
        return Err(Error::StoreUnavailable);
    };
    let request: StageInput = serde_json::from_str(&record).map_err(|_| {
        if contact_details::from_later_version(&record, "/intent") {
            Error::LaterVersion
        } else {
            Error::StoreUnavailable
        }
    })?;
    request.validate().map_err(|_| Error::StoreUnavailable)?;
    if key(&request)? != payload_digest
        || request.request_id != id
        || request.binding.scope != draft.scope
        || request.binding.draft_id != draft.id
    {
        return Err(Error::StoreUnavailable);
    }
    let parent = draft
        .exact_revision(db, &request.parent)
        .map_err(|_| Error::StoreUnavailable)?;
    let outcome: SaveOutcome = decode_record(&outcome)?;
    Ok(Some((
        parent,
        OrderSave {
            payload_digest,
            request,
            outcome,
        },
    )))
}

fn order_save_in(
    db: &Connection,
    draft: &RetainedDraft,
    id: Uuid,
) -> Result<Option<OrderSave>, Error> {
    let Some((parent, save)) = order_row(db, draft, id)? else {
        return Ok(None);
    };
    let (request, outcome) = (&save.request, &save.outcome);
    match (order_refusal(db, draft, request, &parent)?, outcome) {
        (None, SaveOutcome::Pending) => {}
        (Some(expected), SaveOutcome::Refused { reason }) if expected == *reason => {}
        (None, SaveOutcome::Unchanged { revision })
            if *revision == parent && revision.order == request.order =>
        {
            let material = verified_material(db, &draft.scope, revision)?;
            if !request
                .intent
                .changes_nothing(&request.order, &parent, &material.draft)
            {
                return Err(Error::StoreUnavailable);
            }
        }
        (None, SaveOutcome::Committed { revision })
            if revision.parent.as_ref() == Some(&request.parent)
                && revision.order == request.order
                && (request.intent.contact_details().is_none()
                    || revision.contact_details_from == Some(id))
                && draft.exact_revision(db, &revision.operation)? == *revision =>
        {
            let material = verified_material(db, &draft.scope, revision)?;
            if request.uses_membership(&parent) {
                let source = MembershipSource::read(db, draft, &parent)?;
                let expected = source.project_request(request, revision.operation.operation_id)?;
                if material.draft != expected {
                    return Err(Error::StoreUnavailable);
                }
            }
        }
        _ => return Err(Error::StoreUnavailable),
    }
    Ok(Some(save))
}

fn order_refusal(
    db: &Connection,
    draft: &RetainedDraft,
    input: &StageInput,
    parent: &Revision,
) -> Result<Option<Refusal>, Error> {
    if let Some(change) = input.intent.membership_change() {
        let material = verified_material(db, &draft.scope, parent)?;
        return Ok(change.refusal(&material.draft, &input.order));
    }
    if !permutation(&input.order, &parent.order)
        || (input.intent.contact_details().is_some() && input.order != parent.order)
    {
        return Ok(Some(Refusal::InvalidOrder));
    }
    if let OrderIntent::Restore { revision } = &input.intent {
        if parent.parent.as_ref() != Some(revision) {
            return Ok(Some(Refusal::InvalidRestore));
        }
        match draft.exact_revision(db, revision) {
            Ok(prior) if prior.order == input.order => (),
            Ok(_) | Err(Error::ReviewUnavailable) => return Ok(Some(Refusal::InvalidRestore)),
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn prepare_order_in(
    db: &Connection,
    draft: &RetainedDraft,
    input: StageInput,
) -> Result<OrderSave, Error> {
    if let Some(existing) = order_save_in(db, draft, input.request_id)? {
        return if existing.request == input {
            Ok(existing)
        } else {
            Err(Error::RequestConflict)
        };
    }
    wording::reject_admitted_key(db, input.request_id)?;
    super::letter_draft::file_claims::require_unused_request(db, input.request_id)?;
    let parent = draft.exact_revision(db, &input.parent)?;
    let held = verified_material(db, &draft.scope, &parent)?.draft;
    if let Some(contact_details) = input.intent.contact_details() {
        // The revision takes the request's ID as its own.
        wording::unused_request(db, input.request_id)?;
        let mut updated = held;
        updated.request.operation_id = Some(input.request_id);
        updated.contact_details.clone_from(contact_details);
        super::stored_review_record(&updated).map_err(|_| Error::TooLongWithContactDetails)?;
    }
    if input.uses_membership(&parent) && draft.head(db)? != parent {
        return Err(Error::StaleParent);
    }
    let outcome = order_refusal(db, draft, &input, &parent)?
        .map_or(SaveOutcome::Pending, |reason| SaveOutcome::Refused {
            reason,
        });
    let payload_digest = key(&input)?;
    let inserted = db.execute("INSERT INTO cv_order_saves(request,draft,payload_digest,record,outcome) VALUES(?,?,?,?,?) ON CONFLICT(request) DO NOTHING", params![
        input.request_id.to_string(), draft.id.to_string(), payload_digest, encode(&input)?, encode(&outcome)?
    ]).map_err(|_| Error::StoreUnavailable)?;
    if inserted != 1 {
        return Err(Error::RequestConflict);
    }
    Ok(OrderSave {
        payload_digest,
        request: input,
        outcome,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadInput {
    context: DraftContext,
    draft_id: Option<Uuid>,
    review: Option<Operation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TakeOverInput {
    context: DraftContext,
    review: Operation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryAnchor {
    goal_id: Uuid,
    review: Operation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryInput {
    goal_id: Uuid,
    review: Operation,
    before: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderSavePage {
    saves: Vec<OrderSave>,
    next_before: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DraftView {
    binding: DraftBinding,
    root: Operation,
    head: Revision,
    previous: Option<Revision>,
    review: Review,
    requests: OrderSavePage,
    /// The two-column layout offers this CV equal columns only.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    equal_columns_only: bool,
}

impl RetainedDraft {
    fn binding(&self) -> DraftBinding {
        DraftBinding {
            scope: self.scope.clone(),
            draft_id: self.id,
        }
    }

    fn requests(&self, db: &Connection, before: Option<Uuid>) -> Result<OrderSavePage, Error> {
        let before = before
            .map(|id| {
                db.query_row(
                    "SELECT admission FROM cv_order_saves WHERE draft=? AND request=?",
                    params![self.id.to_string(), id.to_string()],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(|_| Error::StoreUnavailable)?
                .ok_or(Error::ReviewUnavailable)
            })
            .transpose()?;
        let mut query = db.prepare(
            "SELECT request FROM cv_order_saves WHERE draft=?1 AND (?2 IS NULL OR admission<?2) ORDER BY admission DESC LIMIT ?3",
        ).map_err(|_| Error::StoreUnavailable)?;
        let ids = query
            .query_map(
                params![self.id.to_string(), before, PAGE_SIZE as i64 + 1],
                |r| r.get::<_, String>(0),
            )
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|_| Error::StoreUnavailable)?;
        let saves = ids
            .iter()
            .take(PAGE_SIZE)
            .map(|id| order_save_in(db, self, uuid_from_store(id)?)?.ok_or(Error::StoreUnavailable))
            .collect::<Result<Vec<_>, _>>()?;
        let next_before = (ids.len() > PAGE_SIZE)
            .then(|| saves.last().map(|save| save.request.request_id))
            .flatten();
        Ok(OrderSavePage { saves, next_before })
    }
}

struct DraftSnapshot {
    binding: DraftBinding,
    root: Operation,
    head: Revision,
    previous: Option<Revision>,
    material: Stored,
    requests: OrderSavePage,
}

fn snapshot_in(db: &Connection, draft: RetainedDraft) -> Result<DraftSnapshot, Error> {
    let head = draft.head(db)?;
    let material = verified_material(db, &draft.scope, &head)?;
    let root = draft
        .revision(db, draft.root)?
        .ok_or(Error::StoreUnavailable)?
        .operation;
    let previous = head
        .parent
        .as_ref()
        .map(|operation| draft.exact_revision(db, operation))
        .transpose()?;
    Ok(DraftSnapshot {
        binding: draft.binding(),
        root,
        head,
        previous,
        material,
        requests: draft.requests(db, None)?,
    })
}

impl DraftSnapshot {
    fn view(self, root: &Path) -> DraftView {
        let equal_columns_only = layout_preview::equal_columns_only(&self.material.draft);
        let review = history_view(root, self.head.operation.clone(), self.material);
        DraftView {
            binding: self.binding,
            root: self.root,
            head: self.head,
            previous: self.previous,
            review,
            requests: self.requests,
            equal_columns_only,
        }
    }
}

pub(crate) fn read_draft(root: &Path, input: ReadInput) -> Result<Option<DraftView>, Error> {
    input.context.validate()?;
    let snapshot = read(root, |db| {
        if let Some(review) = input.review {
            validate_operation(&review)?;
            if input.draft_id.is_some_and(|id| !valid_id(id)) {
                return Err(Error::InvalidRequest);
            }
            let anchor = HistoryAnchor {
                goal_id: Uuid::parse_str(&input.context.selection.goal_id)
                    .map_err(|_| Error::InvalidRequest)?,
                review,
            };
            return history_draft(db, &anchor)?
                .filter(|draft| {
                    draft.scope.context == input.context
                        && input.draft_id.is_none_or(|id| draft.id == id)
                })
                .map(|draft| {
                    let original = draft.exact_revision(db, &anchor.review)?;
                    let current = snapshot_in(db, draft)?;
                    if current.head.ordinal < original.ordinal {
                        return Err(Error::StoreUnavailable);
                    }
                    Ok(current)
                })
                .transpose();
        }
        let draft = match input.draft_id {
            Some(id) if valid_id(id) => {
                RetainedDraft::by_id(db, id)?.filter(|draft| draft.scope.context == input.context)
            }
            Some(_) => return Err(Error::InvalidRequest),
            None => RetainedDraft::for_context(db, &input.context)?,
        };
        draft.map(|draft| snapshot_in(db, draft)).transpose()
    })?
    .flatten();
    Ok(snapshot.map(|snapshot| snapshot.view(root)))
}

fn verified_draft<T>(
    root: &Path,
    scope: &DraftScope,
    retained: &Draft,
    action: impl FnOnce(
        Draft,
        &crate::vacancy_assessment::matching::Eligibility,
        &[crate::profile_facts::ProfileFact],
        i64,
    ) -> Result<T, Error>,
) -> Result<T, Error> {
    let context = &scope.context;
    if retained.section_membership.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let kind = retained.request.scope()?;
    crate::campaign_document_packet::with_draft_source(
        root,
        kind,
        context.assessment_id,
        &context.selection,
        &scope.publication,
        |eligibility, source, facts, expires_at| {
            let current = super::materialize_from_source(
                root,
                &retained.request,
                eligibility,
                facts,
                Error::StaleRevision,
                || Ok(source),
                retained.contact_details.as_ref(),
            )?;
            let current = if let Some(wording) = &retained.authored_wording {
                wording.apply(current).map_err(|_| Error::StaleRevision)?
            } else {
                current
            };
            if current != *retained {
                return Err(Error::StaleRevision);
            }
            action(current, eligibility, facts, expires_at)
        },
    )
    .map_err(|error| {
        if error == Error::StaleRevision {
            Error::StaleEvidence
        } else {
            error
        }
    })
}

fn require_current_authority(expires_at: i64, at: i64) -> Result<(), Error> {
    if expires_at <= at {
        return Err(Error::StaleEvidence);
    }
    Ok(())
}

pub(super) fn commit_with_live_authority(
    db: &Connection,
    expires_at: i64,
    clock: impl FnOnce() -> i64,
) -> Result<(), Error> {
    // A held reader may still prevent the final lock upgrade. Give the caller
    // an uncertain write outcome instead of waiting past this proof's expiry.
    db.busy_timeout(std::time::Duration::ZERO)
        .map_err(|_| Error::StoreUnavailable)?;
    require_current_authority(expires_at, clock())
}

pub(crate) fn take_over(root: &Path, input: TakeOverInput) -> Result<DraftView, Error> {
    take_over_at_commit(root, input, crate::campaign::now)
}

fn take_over_at_commit(
    root: &Path,
    input: TakeOverInput,
    clock: impl FnOnce() -> i64,
) -> Result<DraftView, Error> {
    input.context.validate()?;
    let retained = super::lookup(root, &input.review)?.ok_or(Error::ReviewUnavailable)?;
    let scope = DraftScope::from_material(&retained.draft)?;
    if scope.context != input.context {
        return Err(Error::ReviewUnavailable);
    }
    let recover = |draft: RetainedDraft, db: &Connection| {
        let revision = draft.exact_revision(db, &input.review)?;
        if revision.ordinal != 1 {
            return Err(Error::RequestConflict);
        }
        snapshot_in(db, draft)
    };
    if let Some(snapshot) = read(root, |db| {
        RetainedDraft::for_scope(db, &scope)?
            .map(|draft| recover(draft, db))
            .transpose()
    })?
    .flatten()
    {
        return Ok(snapshot.view(root));
    }
    let order = MaterialsWrite::for_first_draft(root)?;
    let snapshot = verified_draft(root, &scope, &retained.draft, |_, _, _, expires_at| {
        write_with_commit(
            root,
            &order,
            |db| {
                if let Some(draft) = RetainedDraft::for_scope(db, &scope)? {
                    return Ok((recover(draft, db)?, None));
                }
                let revision =
                    Revision::new(input.review.clone(), None, order_for(&retained.draft))?;
                verified_material(db, &scope, &revision)?;
                let snapshot =
                    snapshot_in(db, RetainedDraft::insert(db, scope.clone(), &revision)?)?;
                Ok((snapshot, Some(expires_at)))
            },
            clock,
        )
    })?;
    Ok(snapshot.view(root))
}

fn draft_for_history(
    db: &Connection,
    anchor: &HistoryAnchor,
) -> Result<Option<RetainedDraft>, Error> {
    let Some((id, _)) = revision_in(db, anchor.review.operation_id)? else {
        return Ok(None);
    };
    let draft = RetainedDraft::by_id(db, id)?.ok_or(Error::StoreUnavailable)?;
    if draft.scope.context.selection.goal_id != anchor.goal_id.to_string() {
        return Ok(None);
    }
    Ok(Some(draft))
}

fn history_draft(db: &Connection, anchor: &HistoryAnchor) -> Result<Option<RetainedDraft>, Error> {
    let Some(draft) = draft_for_history(db, anchor)? else {
        return Ok(None);
    };
    let revision = draft.exact_revision(db, &anchor.review)?;
    verified_material(db, &draft.scope, &revision)?;
    Ok(Some(draft))
}

pub(crate) fn history(root: &Path, input: HistoryInput) -> Result<OrderSavePage, Error> {
    validate_operation(&input.review)?;
    if !valid_id(input.goal_id) || input.before.is_some_and(|id| !valid_id(id)) {
        return Err(Error::InvalidRequest);
    }
    let anchor = HistoryAnchor {
        goal_id: input.goal_id,
        review: input.review,
    };
    Ok(read(root, |db| {
        history_draft(db, &anchor)?
            .map(|draft| draft.requests(db, input.before))
            .transpose()
    })?
    .flatten()
    .unwrap_or(OrderSavePage {
        saves: Vec::new(),
        next_before: None,
    }))
}

pub(crate) fn stage(root: &Path, input: StageInput) -> Result<OrderSave, Error> {
    input.validate()?;
    let admission = || {
        read(root, |db| {
            let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
            if let Some(existing) = order_save_in(db, &draft, input.request_id)? {
                if existing.request != input {
                    return Err(Error::RequestConflict);
                }
                return Ok((Some(existing), false));
            }
            let parent = draft.exact_revision(db, &input.parent)?;
            Ok((None, input.uses_membership(&parent)))
        })?
        .ok_or(Error::ReviewUnavailable)
    };
    let (existing, uses_membership) = admission()?;
    if let Some(existing) = existing {
        return Ok(existing);
    }
    // The only moment the saved details are read: saving an admitted request
    // needs no other file, so a later change cannot leave it pending.
    if let Some(contact_details) = input.intent.contact_details()
        && saved_contact_details(root)? != *contact_details
    {
        return Err(Error::ContactDetailsChanged);
    }
    if uses_membership {
        let result =
            section_membership::with_current_membership(root, &input, |source, expires_at| {
                source.check_saveable(&input)?;
                write_with_commit(
                    root,
                    &MaterialsWrite::ExistingDraft,
                    |db| {
                        let draft =
                            RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
                        Ok((
                            prepare_order_in(db, &draft, input.clone())?,
                            Some(expires_at),
                        ))
                    },
                    crate::campaign::now,
                )
            });
        if result.is_err()
            && let (Some(existing), _) = admission()?
        {
            return Ok(existing);
        }
        return result;
    }
    write(root, |db| {
        let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
        prepare_order_in(db, &draft, input)
    })
}

/// The block which a document prepared now would hold.
fn saved_contact_details(root: &Path) -> Result<Option<DocumentDetails>, Error> {
    match contact_details::read(root) {
        contact_details::Stored::None => Ok(None),
        contact_details::Stored::Saved { record } => Ok(DocumentDetails::of(&record.details)),
        contact_details::Stored::Unreadable { .. } => Err(Error::ContactDetailsUnreadable),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CheckInput {
    binding: DraftBinding,
    request_id: Uuid,
    history: Option<HistoryAnchor>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Observation {
    Observed,
    Unobserved,
    Unavailable,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum SourceEligibility {
    Current,
    StaleEvidence,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Advisory {
    head: Option<Revision>,
    evidence: SourceEligibility,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderCheck {
    binding: DraftBinding,
    request_id: Uuid,
    observation: Observation,
    save: Option<OrderSave>,
    advisory: Option<Advisory>,
}

impl DraftBinding {
    fn validate_request(&self, id: Uuid) -> Result<(), Error> {
        self.scope.validate()?;
        if !valid_id(id) || !valid_id(self.draft_id) {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

fn fetch_check<T>(
    root: &Path,
    input: &CheckInput,
    action: impl FnOnce(&Connection, &RetainedDraft, OrderSave) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    read(root, |db| {
        let draft = if let Some(history) = &input.history {
            let Some(draft) = history_draft(db, history)? else {
                return Ok(None);
            };
            if draft.binding() != input.binding {
                return Ok(None);
            }
            draft
        } else {
            RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?
        };
        order_save_in(db, &draft, input.request_id)?
            .map(|save| action(db, &draft, save))
            .transpose()
    })
    .map(Option::flatten)
}

/// Whether two drafts hold the same work. Their contact details are not compared:
/// new details between staging and saving are not damage.
fn same_contents(left: &Draft, right: &Draft) -> bool {
    let mut left_request = left.request.clone();
    let mut right_request = right.request.clone();
    let left_facts = std::mem::take(&mut left_request.facts);
    let right_facts = std::mem::take(&mut right_request.facts);
    left_request.operation_id = None;
    right_request.operation_id = None;
    left_request == right_request
        && left.source == right.source
        && left.eligibility == right.eligibility
        && left_facts.len() == right_facts.len()
        && left_facts.iter().all(|fact| right_facts.contains(fact))
}

pub(crate) fn check(root: &Path, input: CheckInput) -> Result<OrderCheck, Error> {
    input.binding.validate_request(input.request_id)?;
    if let Some(anchor) = &input.history {
        validate_operation(&anchor.review)?;
        if !valid_id(anchor.goal_id) {
            return Err(Error::InvalidRequest);
        }
    }
    let reply = |observation, save, advisory| OrderCheck {
        binding: input.binding.clone(),
        request_id: input.request_id,
        observation,
        save,
        advisory,
    };
    let initial = fetch_check(root, &input, |db, draft, save| {
        let parent = if input.history.is_none() && save.outcome == SaveOutcome::Pending {
            let revision = draft.exact_revision(db, &save.request.parent)?;
            Some(if save.request.uses_membership(&revision) {
                MembershipSource::read(db, draft, &revision)?.original
            } else {
                verified_material(db, &draft.scope, &revision)?.draft
            })
        } else {
            None
        };
        Ok((save, parent))
    });
    let (observed, retained) = match initial {
        Ok(Some(pair)) => pair,
        Ok(None) => return Ok(reply(Observation::Unobserved, None, None)),
        Err(Error::StoreUnavailable) => return Ok(reply(Observation::Unavailable, None, None)),
        Err(error) => return Err(error),
    };
    let Some(retained) = retained else {
        return Ok(reply(Observation::Observed, Some(observed), None));
    };

    // Drop the initial Materials connection before opening source stores. The
    // second read correlates the same admission and the head under one snapshot.
    let finish = |evidence: SourceEligibility| {
        fetch_check(root, &input, |db, draft, save| {
            if save.request != observed.request || save.payload_digest != observed.payload_digest {
                return Err(Error::StoreUnavailable);
            }
            let advisory = if save.outcome == SaveOutcome::Pending {
                let head = draft.head(db)?;
                let material = verified_material(db, &draft.scope, &head)?;
                if !same_contents(&retained, &material.draft) {
                    if material.draft.section_membership.is_none() {
                        return Err(Error::StoreUnavailable);
                    }
                    // A membership save legitimately changed the visible set. Bind the
                    // pending request's parent to the same immutable root as this verified head.
                    let parent = draft.exact_revision(db, &save.request.parent)?;
                    MembershipSource::read(db, draft, &parent)?;
                }
                Some(Advisory {
                    head: Some(head),
                    evidence,
                })
            } else {
                None
            };
            Ok((save, advisory))
        })
    };
    let current_advisory = verified_draft(
        root,
        &input.binding.scope,
        &retained,
        |_, _, _, expires_at| {
            require_current_authority(expires_at, crate::campaign::now())?;
            finish(SourceEligibility::Current)
        },
    );
    let result = match current_advisory {
        Ok(result) => Ok(result),
        Err(Error::StaleEvidence) => finish(SourceEligibility::StaleEvidence),
        Err(_) => finish(SourceEligibility::Unavailable),
    };
    match result {
        Ok(Some((save, advisory))) => Ok(reply(Observation::Observed, Some(save), advisory)),
        Ok(None) | Err(Error::StoreUnavailable) => Ok(reply(
            Observation::Observed,
            Some(observed),
            Some(Advisory {
                head: None,
                evidence: SourceEligibility::Unavailable,
            }),
        )),
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveInput {
    binding: DraftBinding,
    request_id: Uuid,
    payload_digest: String,
}

fn bound_save(
    db: &Connection,
    draft: &RetainedDraft,
    input: &SaveInput,
) -> Result<OrderSave, Error> {
    let save = order_save_in(db, draft, input.request_id)?.ok_or(Error::ReviewUnavailable)?;
    if save.payload_digest != input.payload_digest {
        return Err(Error::RequestConflict);
    }
    Ok(save)
}

struct PreparedRevision {
    revision: Revision,
    record: String,
    draft_digest: String,
    token: String,
    bytes: Vec<u8>,
    content_digest: String,
}

impl PreparedRevision {
    /// The review digest of this draft over a saved file with this digest.
    fn review_digest_over(&self, content_digest: &str) -> Result<String, Error> {
        let draft: Draft =
            serde_json::from_str(&self.record).map_err(|_| Error::StoreUnavailable)?;
        key(&(&draft, content_digest))
    }

    fn new(draft: Draft, parent: &Revision) -> Result<Self, Error> {
        let bytes = super::docx(&draft)?;
        let inspected = super::career_documents::inspect(super::filename(&Kind::Cv), bytes.clone())
            .map_err(|_| Error::StoreUnavailable)?;
        let metadata = inspected.metadata();
        let operation = Operation {
            operation_id: draft.request.operation_id.ok_or(Error::StoreUnavailable)?,
            review_digest: key(&(&draft, &metadata.content_digest))?,
        };
        let record = super::stored_review_record(&draft)?;
        let mut revision = Revision::new(operation, Some(parent), order_for(&draft))?;
        revision.authored_wording_digest = draft.authored_wording.as_ref().map(key).transpose()?;
        revision.section_membership_digest =
            draft.section_membership.as_ref().map(key).transpose()?;
        Ok(Self {
            revision,
            record,
            draft_digest: key(&draft)?,
            token: metadata.token.clone(),
            bytes,
            content_digest: metadata.content_digest.clone(),
        })
    }

    fn append(self, db: &Connection, draft: &RetainedDraft) -> Result<Revision, Error> {
        let id = self.revision.operation.operation_id.to_string();
        super::letter_draft::file_claims::require_unused_request(
            db,
            self.revision.operation.operation_id,
        )?;
        db.execute(
            "INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,0)",
            params![
                id,
                draft.scope.context.selection.goal_id,
                self.revision.operation.review_digest,
                self.draft_digest,
                self.token,
                self.record,
                self.bytes,
                self.content_digest,
            ],
        )
        .map_err(|_| Error::StoreUnavailable)?;
        insert_revision(db, draft.id, &self.revision)?;
        let updated = db
            .execute(
                "UPDATE cv_drafts SET head=? WHERE id=? AND head=?",
                params![id, draft.id.to_string(), draft.head.to_string(),],
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if updated != 1 {
            return Err(Error::StoreUnavailable);
        }
        Ok(self.revision)
    }
}

pub(crate) fn save(root: &Path, input: SaveInput) -> Result<OrderSave, Error> {
    save_at_commit(root, input, crate::campaign::now)
}

fn save_at_commit(
    root: &Path,
    input: SaveInput,
    clock: impl FnOnce() -> i64,
) -> Result<OrderSave, Error> {
    input.binding.validate_request(input.request_id)?;
    if !digest_text(&input.payload_digest) {
        return Err(Error::InvalidRequest);
    }
    let load = |include_parent| {
        read(root, |db| {
            let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
            let save = bound_save(db, &draft, &input)?;
            let parent = if include_parent && save.outcome == SaveOutcome::Pending {
                let revision = draft.exact_revision(db, &save.request.parent)?;
                let material = verified_material(db, &draft.scope, &revision)?;
                Some((revision, material.draft))
            } else {
                None
            };
            Ok((save, parent))
        })?
        .ok_or(Error::ReviewUnavailable)
    };
    let (admitted, parent) = load(true)?;
    let Some((parent, retained)) = parent else {
        return Ok(admitted);
    };
    let settle_revision = |prepared: Option<PreparedRevision>, expires_at| {
        write_with_commit(
            root,
            &MaterialsWrite::ExistingDraft,
            |db| {
                let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
                let mut save = bound_save(db, &draft, &input)?;
                if save.outcome != SaveOutcome::Pending {
                    return Ok((save, None));
                }
                let head = draft.head(db)?;
                if save.request != admitted.request || head.operation != save.request.parent {
                    return Err(Error::StaleParent);
                }
                if head != parent {
                    return Err(Error::StoreUnavailable);
                }
                verified_material(db, &draft.scope, &head)?;
                save.outcome = match prepared {
                    None => SaveOutcome::Unchanged { revision: head },
                    Some(revision) => SaveOutcome::Committed {
                        revision: revision.append(db, &draft)?,
                    },
                };
                let updated = db.execute("UPDATE cv_order_saves SET outcome=? WHERE request=? AND draft=? AND payload_digest=?", params![
            encode(&save.outcome)?, input.request_id.to_string(), draft.id.to_string(), input.payload_digest,
        ]).map_err(|_| Error::StoreUnavailable)?;
                if updated != 1 {
                    return Err(Error::StoreUnavailable);
                }
                Ok((save, Some(expires_at)))
            },
            clock,
        )
    };
    let result = if admitted.request.uses_membership(&parent) {
        section_membership::with_current_membership(
            root,
            &admitted.request,
            |source, expires_at| {
                let request = &admitted.request;
                if request.intent.membership_change().is_none()
                    && request
                        .intent
                        .changes_nothing(&request.order, &parent, &source.parent)
                {
                    return settle_revision(None, expires_at);
                }
                // A revision which sets contact details is found by its request.
                let id = match request.intent.contact_details() {
                    Some(_) => request.request_id,
                    None => Uuid::new_v4(),
                };
                let projected = source.project_request(request, id)?;
                let mut prepared = PreparedRevision::new(projected, &parent)?;
                if request.intent.contact_details().is_some() {
                    prepared.revision.contact_details_from = Some(request.request_id);
                }
                settle_revision(Some(prepared), expires_at)
            },
        )
    } else {
        verified_draft(
            root,
            &input.binding.scope,
            &retained,
            |current, eligibility, facts, expires_at| {
                let intent = &admitted.request.intent;
                let prepared =
                    if intent.changes_nothing(&admitted.request.order, &parent, &retained) {
                        None
                    } else if let Some(contact_details) = intent.contact_details() {
                        let mut updated = current;
                        updated.request.operation_id = Some(admitted.request.request_id);
                        updated.contact_details.clone_from(contact_details);
                        let mut prepared = PreparedRevision::new(updated, &parent)?;
                        prepared.revision.contact_details_from = Some(admitted.request.request_id);
                        Some(prepared)
                    } else {
                        let mut request = current.request;
                        let original = std::mem::take(&mut request.facts);
                        request.facts = admitted
                            .request
                            .order
                            .iter()
                            .map(|reference| {
                                original
                                    .iter()
                                    .find(|fact| {
                                        fact.id == reference.id
                                            && fact.revision == reference.revision
                                    })
                                    .cloned()
                                    .ok_or(Error::StoreUnavailable)
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        request.operation_id = Some(Uuid::new_v4());
                        let updated = super::materialize_from_source(
                            root,
                            &request,
                            eligibility,
                            facts,
                            Error::StaleRevision,
                            || Ok(current.source),
                            current.contact_details.as_ref(),
                        )?;
                        let updated = if let Some(wording) = current.authored_wording {
                            wording.apply(updated).map_err(|_| Error::StaleEvidence)?
                        } else {
                            updated
                        };
                        Some(PreparedRevision::new(updated, &parent)?)
                    };
                settle_revision(prepared, expires_at)
            },
        )
    };
    if result.is_err()
        && let Ok((save, _)) = load(false)
        && save.outcome != SaveOutcome::Pending
    {
        return Ok(save);
    }
    result
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExportInput {
    scope: DraftScope,
    draft_id: Uuid,
    revision: Operation,
}

impl ExportInput {
    fn binding(&self) -> DraftBinding {
        DraftBinding {
            scope: self.scope.clone(),
            draft_id: self.draft_id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportReview {
    binding: DraftBinding,
    revision: Operation,
    review: Review,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExportReceipt {
    binding: DraftBinding,
    revision: Operation,
    document: super::StoredDocument,
    origin: FileOrigin,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportCheck {
    binding: DraftBinding,
    revision: Operation,
    document: Option<super::StoredDocument>,
    origin: Option<FileOrigin>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum FileOrigin {
    Generated { review: Operation },
}

pub(super) fn require_legacy_file_claim(
    db: &Connection,
    operation: &Operation,
) -> Result<(), Error> {
    if storage_schema::recognize(db)?.has_cv_drafts()
        && let Some((_, revision)) = revision_in(db, operation.operation_id)?
    {
        return Err(if revision.operation == *operation {
            Error::DraftOwnsReview
        } else {
            Error::StoreUnavailable
        });
    }
    Ok(())
}

pub(super) fn guard_generic_file_save(root: &Path, operation: &Operation) -> Result<(), Error> {
    read(root, |db| require_legacy_file_claim(db, operation))?;
    Ok(())
}

fn export_material(db: &Connection, input: &ExportInput) -> Result<(RetainedDraft, Stored), Error> {
    let draft = RetainedDraft::exact(db, &input.scope, input.draft_id)?;
    let revision = draft.exact_revision(db, &input.revision)?;
    let stored = verified_material(db, &draft.scope, &revision)?;
    Ok((draft, stored))
}

fn current_export(db: &Connection, input: &ExportInput) -> Result<Stored, Error> {
    let (draft, stored) = export_material(db, input)?;
    if draft.head(db)?.operation != input.revision {
        return Err(Error::StaleParent);
    }
    Ok(stored)
}

fn has_exact_file_claim(db: &Connection, draft: Uuid, revision: &Operation) -> Result<bool, Error> {
    let claim: Option<(Option<String>, Option<String>)> = db
        .query_row(
            "SELECT CASE WHEN length(draft)=36 THEN draft END,
                CASE WHEN length(review_digest)=64 THEN review_digest END
         FROM cv_draft_file_claims WHERE operation=?",
            [revision.operation_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    match claim {
        None => Ok(false),
        Some((Some(draft_id), Some(digest)))
            if draft_id == draft.to_string() && digest == revision.review_digest =>
        {
            Ok(true)
        }
        Some(_) => Err(Error::StoreUnavailable),
    }
}

enum FileClaim {
    Unclaimed,
    Pending,
    Saved(super::StoredDocument),
}

fn claimed_export(db: &Connection, input: &ExportInput) -> Result<Option<Stored>, Error> {
    let (_, stored) = export_material(db, input)?;
    Ok(confirmed_file_claim(db, input, &stored)?.then_some(stored))
}

fn confirmed_file_claim(
    db: &Connection,
    input: &ExportInput,
    stored: &Stored,
) -> Result<bool, Error> {
    let claimed = has_exact_file_claim(db, input.draft_id, &input.revision)?;
    if claimed && !stored.save_attempted {
        return Err(Error::StoreUnavailable);
    }
    Ok(claimed)
}

fn file_claim(root: &Path, input: &ExportInput) -> Result<FileClaim, Error> {
    let stored = read(root, |db| claimed_export(db, input))?.flatten();
    let Some(stored) = stored else {
        return Ok(FileClaim::Unclaimed);
    };
    Ok(
        match super::saved_document(root, &input.revision, &stored)? {
            Some(document) => FileClaim::Saved(document),
            None => FileClaim::Pending,
        },
    )
}

fn file_receipt(root: &Path, input: &ExportInput) -> Result<Option<super::StoredDocument>, Error> {
    Ok(match file_claim(root, input)? {
        FileClaim::Saved(document) => Some(document),
        FileClaim::Unclaimed | FileClaim::Pending => None,
    })
}

fn validate_export(input: &ExportInput) -> Result<(), Error> {
    input
        .binding()
        .validate_request(input.revision.operation_id)?;
    validate_operation(&input.revision)
}

// A membership review freezes the visible output, but all original sources must
// still be current. Release Materials before taking the live source guards.
fn with_export_source<T>(
    root: &Path,
    input: &ExportInput,
    action: impl FnOnce(&Draft, i64) -> Result<T, Error>,
) -> Result<T, Error> {
    let (selected, original) = read(root, |db| {
        let draft = RetainedDraft::exact(db, &input.scope, input.draft_id)?;
        let revision = draft.exact_revision(db, &input.revision)?;
        if draft.head(db)? != revision {
            return Err(Error::StaleParent);
        }
        if revision.section_membership_digest.is_some() {
            let source = MembershipSource::read(db, &draft, &revision)?;
            Ok((source.parent, Some(source.original)))
        } else {
            Ok((verified_material(db, &draft.scope, &revision)?.draft, None))
        }
    })?
    .ok_or(Error::ReviewUnavailable)?;
    let authority = original.as_ref().unwrap_or(&selected);
    verified_draft(root, &input.scope, authority, |_, _, _, expires_at| {
        require_current_authority(expires_at, crate::campaign::now())?;
        action(&selected, expires_at)
    })
}

pub(crate) fn present_file(
    reviews: &super::Reviews,
    root: &Path,
    input: ExportInput,
) -> Result<ExportReview, Error> {
    validate_export(&input)?;
    let current = with_export_source(root, &input, |selected, _| {
        let current =
            read(root, |db| current_export(db, &input))?.ok_or(Error::ReviewUnavailable)?;
        if &current.draft != selected {
            return Err(Error::StoreUnavailable);
        }
        Ok(current)
    })?;
    let review = super::project(root, input.revision.clone(), current)?;
    if matches!(review.state, super::State::Reviewed) {
        let mut presented = reviews
            .draft_presented
            .lock()
            .map_err(|_| Error::StoreUnavailable)?;
        let key = (root.to_owned(), input.clone());
        if !presented.contains(&key) {
            if presented.len() == 16 {
                presented.pop_front();
            }
            presented.push_back(key);
        }
    }
    Ok(ExportReview {
        binding: input.binding(),
        revision: input.revision,
        review,
    })
}

pub(crate) fn check_file(root: &Path, input: ExportInput) -> Result<ExportCheck, Error> {
    validate_export(&input)?;
    let document = file_receipt(root, &input)?;
    Ok(ExportCheck {
        origin: document.as_ref().map(|_| FileOrigin::Generated {
            review: input.revision.clone(),
        }),
        binding: input.binding(),
        revision: input.revision,
        document,
    })
}

pub(crate) fn save_file(
    reviews: &super::Reviews,
    root: &Path,
    input: ExportInput,
) -> Result<ExportReceipt, Error> {
    #[cfg(all(test, target_os = "linux"))]
    tests::reservation_file_route(root, "direct-draft");
    save_file_at_commit(reviews, root, input, crate::campaign::now)
}

/// Actual modern File Save. If no qualifying native publication can supply an
/// owner, the ordinary Save remains available. Once the callback is entered,
/// preserve its exact ordinary result even if evidence or release is held.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn save_file_with_published_owner(
    reviews: &super::Reviews,
    root: &Path,
    input: ExportInput,
) -> Result<ExportReceipt, Error> {
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::with_published_materials;
    let mut attempted = None;
    let _ = with_published_materials(root, true, |owner| {
        #[cfg(test)]
        tests::reservation_file_route(root, "published-owner");
        attempted = Some(original_export::save_published(
            owner,
            reviews,
            input.clone(),
        ));
    });
    match attempted {
        Some(result) => result,
        None => {
            #[cfg(test)]
            tests::reservation_file_route(root, "published-fallback");
            save_file(reviews, root, input)
        }
    }
}

fn save_file_at_commit(
    reviews: &super::Reviews,
    root: &Path,
    input: ExportInput,
    clock: impl FnOnce() -> i64,
) -> Result<ExportReceipt, Error> {
    save_with_claim(
        reviews,
        root,
        input,
        clock,
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        None,
    )
}

fn save_with_claim(
    reviews: &super::Reviews,
    root: &Path,
    input: ExportInput,
    clock: impl FnOnce() -> i64,
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    mut trace: Option<&mut original_export::WinningSave<'_, '_>>,
) -> Result<ExportReceipt, Error> {
    validate_export(&input)?;
    match file_claim(root, &input)? {
        FileClaim::Unclaimed => {}
        FileClaim::Pending => return Err(Error::WriteOutcomeUnknown),
        FileClaim::Saved(document) => {
            return Ok(ExportReceipt {
                origin: FileOrigin::Generated {
                    review: input.revision.clone(),
                },
                binding: input.binding(),
                revision: input.revision,
                document,
            });
        }
    }
    if !reviews
        .draft_presented
        .lock()
        .map_err(|_| Error::StoreUnavailable)?
        .iter()
        .any(|(path, key)| path == root && *key == input)
    {
        return Err(Error::ReviewUnavailable);
    }
    // A concurrent claim can win even if the head has already advanced.
    let result = with_export_source(root, &input, |selected, expires_at| {
        // The adopted source and facts stay held through import. The Materials
        // guard is released after committing the exact scoped file marker.
        #[cfg(test)]
        tests::pause_at(root, "before-draft-file-marker");
        let ordinary = || store(root, true)?.ok_or(Error::StoreUnavailable);
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        let mut marker = match trace.as_deref() {
            Some(controlled) => controlled.marker()?,
            None => ordinary()?,
        };
        #[cfg(not(all(target_os = "linux", any(test, feature = "cv-inspection-workspace"))))]
        let mut marker = ordinary()?;
        #[cfg(all(test, target_os = "linux"))]
        tests::reservation_writer_point(root, "draft-file-begin", None);
        let tx = marker
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Error::StoreUnavailable)?;
        #[cfg(all(test, target_os = "linux"))]
        tests::reservation_writer_point(root, "draft-file-begin", Some(&tx));
        let frozen = current_export(&tx, &input)?;
        if frozen.save_attempted || &frozen.draft != selected {
            return Err(Error::ReviewUnavailable);
        }
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        if let Some(controlled) = trace.as_deref_mut() {
            controlled
                .reserve(&tx, &marker.witness, &input, &frozen)
                .map_err(|_| Error::StoreUnavailable)?;
        }
        let changed = tx.execute(
            "UPDATE material_reviews SET save_attempted=1 WHERE operation=? AND review_digest=? AND save_attempted=0",
            params![input.revision.operation_id.to_string(), input.revision.review_digest],
        ).map_err(|_| Error::StoreUnavailable)?;
        if changed != 1 {
            return Err(Error::ReviewUnavailable);
        }
        tx.execute(
            "INSERT INTO cv_draft_file_claims VALUES(?,?,?)",
            params![
                input.revision.operation_id.to_string(),
                input.draft_id.to_string(),
                input.revision.review_digest,
            ],
        )
        .map_err(|_| Error::StoreUnavailable)?;
        career_document_db::check_binding(&marker.witness, &marker.root, marker.leaf)
            .map_err(|_| Error::StoreUnavailable)?;
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        if let Some(controlled) = trace.as_deref() {
            controlled
                .pending(&tx, &marker.witness, &input)
                .map_err(|_| Error::StoreUnavailable)?;
        }
        commit_with_live_authority(&tx, expires_at, clock)?;
        tx.commit().map_err(|_| Error::WriteOutcomeUnknown)?;
        // A later writer may have its own journal. That does not undo this marker.
        career_document_db::check_binding(&marker.witness, &marker.root, marker.leaf)
            .map_err(|_| Error::WriteOutcomeUnknown)?;
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        if let Some(controlled) = trace.as_deref_mut() {
            // The one-shot claim already committed. A missing evidence record
            // cannot change the ordinary import or turn a retry into an issuer.
            let _ = controlled.committed(marker, &input);
        } else {
            drop(marker);
        }
        #[cfg(not(all(target_os = "linux", any(test, feature = "cv-inspection-workspace"))))]
        drop(marker);
        #[cfg(test)]
        tests::pause_at(root, "after-draft-file-marker");
        let document = super::import_frozen(root, &input.revision, frozen)?;
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        if let Some(controlled) = trace {
            controlled.imported();
        }
        Ok(document)
    });
    let document = match result {
        Ok(document) => document,
        Err(error) => match file_claim(root, &input) {
            Ok(FileClaim::Saved(document)) => document,
            Ok(FileClaim::Pending) => return Err(Error::WriteOutcomeUnknown),
            _ => return Err(error),
        },
    };
    Ok(ExportReceipt {
        origin: FileOrigin::Generated {
            review: input.revision.clone(),
        },
        binding: input.binding(),
        revision: input.revision,
        document,
    })
}

#[cfg(test)]
#[path = "draft_order_tests.rs"]
pub(crate) mod tests;
