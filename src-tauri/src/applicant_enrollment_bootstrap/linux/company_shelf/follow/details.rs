//! Existing-only company details for the exact originally saved goal row.
use super::{
    ColdReceipt, FollowOutcome, ReadyShelf, Result, cold_scoped, projection, uuid, verify_winner,
};
use crate::{
    applicant_enrollment_bootstrap::linux::company_consent::ReviewedObservation,
    saved_goal_entries::CompanyLabel,
};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

mod source_check;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use source_check::read_retained_publisher;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use source_check::{DiscoveryCompany, read_discovery_companies};
pub(crate) use source_check::{
    SourceCheckCut, SourceCheckResponse, SourceEvidence, VerifiedEmployerEvidence,
    apply_source_check, read_verified_employer, require_source_evidence,
};

const HISTORY_PAGE_SIZE: usize = 20;

/// The internal identity of a displayed row. Neither the label nor a later
/// observation can replace the verified original saved receipt.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct SavedCompany {
    scope: [u8; 32],
    label: CompanyLabel,
    original: ColdReceipt,
}

impl SavedCompany {
    pub(crate) fn label(&self) -> &CompanyLabel {
        &self.label
    }

    pub(crate) fn original_receipt(&self) -> &ColdReceipt {
        &self.original
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompanyCheckStatus {
    Confirmed,
    Unchanged,
    Changed,
    Unavailable,
    WrongPublisher,
}

impl CompanyCheckStatus {
    fn from_record(status: &str) -> Result<Self> {
        match status {
            "confirmed" => Ok(Self::Confirmed),
            "unchanged" => Ok(Self::Unchanged),
            "changed" => Ok(Self::Changed),
            "unavailable" => Ok(Self::Unavailable),
            "wrong_publisher" => Ok(Self::WrongPublisher),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

#[derive(Eq, PartialEq)]
pub(crate) struct CompanyDetail {
    pub(crate) expected: SourceEvidence,
    pub(crate) reason: String,
    pub(crate) original: ReviewedObservation,
    pub(crate) current: ReviewedObservation,
    pub(crate) check_status: CompanyCheckStatus,
    pub(crate) history: Vec<CompanyObservation>,
}

/// A native history cursor that remembers the exact verified original
/// observation and row scope. It cannot authorize opening another company.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct CompanyObservation {
    id: Uuid,
    scope: [u8; 32],
    goal: Uuid,
    association: Uuid,
    company: Uuid,
    evidence: [u8; 32],
    observation: ReviewedObservation,
}

impl CompanyObservation {
    pub(crate) fn id(&self) -> Uuid {
        self.id
    }

    pub(crate) fn observation(&self) -> &ReviewedObservation {
        &self.observation
    }

    pub(in super::super) fn evidence_digest(&self) -> [u8; 32] {
        self.evidence
    }
}

pub(crate) fn saved_companies(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<Vec<SavedCompany>> {
    if goal.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    let associations = projection::read_scope(rows, ready, goal)?;
    let mut companies = Vec::with_capacity(associations.len());
    for row in associations {
        let (original, first_save) = verify_winner(rows, ready, goal, row.company, row.id)?;
        companies.push(SavedCompany {
            scope: ready.scope,
            label: row.label,
            original: ColdReceipt {
                receipt: original.receipt,
                intent: original.intent,
                first_save,
            },
        });
    }
    Ok(companies)
}

/// One admitted projection for the complete current goal. No private reason,
/// document, exclusion or application content is included in this result.
pub(in super::super) fn sources_for_review(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<Vec<(projection::ScopedAssociation, SourceEvidence)>> {
    if goal.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    projection::read_scope(rows, ready, goal)?
        .into_iter()
        .map(|linked| {
            let (original, first_save) =
                verify_winner(rows, ready, goal, linked.company, linked.id)?;
            let saved = SavedCompany {
                scope: ready.scope,
                label: linked.label.clone(),
                original: ColdReceipt {
                    receipt: original.receipt,
                    intent: original.intent,
                    first_save,
                },
            };
            let observed = read_observation(rows, ready, goal, &linked, linked.current)?;
            let status = CompanyCheckStatus::from_record(&linked.status)?;
            Ok((linked, SourceEvidence::new(&saved, observed, status)))
        })
        .collect()
}

pub(crate) fn read_company(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
) -> Result<CompanyDetail> {
    let linked = current_row(rows, ready, goal, saved)?;
    let original_receipt = saved.original_receipt().receipt();
    let reason: String = rows.query_row(
        "SELECT reason FROM followed_company_follows
         WHERE id=?1 AND company=?2 AND goal=?3 AND reviewed_observation=?4
           AND length(CAST(reason AS BLOB)) BETWEEN 1 AND 4096",
        params![
            linked.id.as_bytes().as_slice(),
            linked.company.as_bytes().as_slice(),
            goal.as_bytes().as_slice(),
            original_receipt.observation.as_bytes().as_slice()
        ],
        |row| row.get(0),
    )?;
    let original = read_observation(rows, ready, goal, &linked, original_receipt.observation)?;
    let current = read_observation(rows, ready, goal, &linked, linked.current)?;
    let history = history_page(rows, ready, goal, &linked, None)?;
    let check_status = CompanyCheckStatus::from_record(&linked.status)?;
    let expected = SourceEvidence::new(saved, current.clone(), check_status);
    Ok(CompanyDetail {
        expected,
        reason,
        original: original.observation,
        current: current.observation,
        check_status,
        history,
    })
}

pub(crate) fn read_company_history(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    after: Option<&CompanyObservation>,
) -> Result<Vec<CompanyObservation>> {
    let linked = current_row(rows, ready, goal, saved)?;
    history_page(rows, ready, goal, &linked, after)
}

pub(in super::super) fn current_row(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
) -> Result<projection::ScopedAssociation> {
    let key = saved.original_receipt().receipt();
    if goal.is_nil()
        || saved.scope != ready.scope
        || key.goal != goal
        || key.outcome != FollowOutcome::Saved
    {
        return Err(PrivateStoreUnavailable);
    }
    let linked = projection::read_scope(rows, ready, goal)?
        .into_iter()
        .find(|row| {
            row.id == key.association && row.company == key.company && &row.label == saved.label()
        })
        .ok_or(PrivateStoreUnavailable)?;
    if cold_scoped(rows, ready, goal, key.request)? != *saved.original_receipt() {
        return Err(PrivateStoreUnavailable);
    }
    Ok(linked)
}

pub(in super::super) fn read_observation(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    linked: &projection::ScopedAssociation,
    id: Uuid,
) -> Result<CompanyObservation> {
    let observation = projection::read_reviewed_observation(rows, id, linked.id, linked.company)?;
    projection::check_reviewed_observation(&observation)?;
    // A valid passage from an unrelated company must never be shown as
    // instructions for this one, even if its own body digest is intact.
    if super::identity_for_proof(rows, &observation.source_proof, &linked.label)?
        != Some(linked.company)
    {
        return Err(PrivateStoreUnavailable);
    }
    let evidence = projection::evidence_digest(
        &observation,
        *id.as_bytes(),
        *linked.id.as_bytes(),
        *linked.company.as_bytes(),
    )?;
    Ok(CompanyObservation {
        id,
        goal,
        scope: ready.scope,
        association: linked.id,
        company: linked.company,
        evidence,
        observation,
    })
}

/// The current evidence is displayed separately. History is ordered by
/// observed time with the native ID as a stable tiebreaker.
fn history_page(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    linked: &projection::ScopedAssociation,
    after: Option<&CompanyObservation>,
) -> Result<Vec<CompanyObservation>> {
    let mut previous = if let Some(after) = after {
        if after.scope != ready.scope
            || after.goal != goal
            || after.association != linked.id
            || after.company != linked.company
            || after.id == linked.current
        {
            return Err(PrivateStoreUnavailable);
        }
        let current = read_observation(rows, ready, goal, linked, after.id)?;
        if current.evidence != after.evidence {
            return Err(PrivateStoreUnavailable);
        }
        Some((current.observation.observed_at, current.id))
    } else {
        None
    };
    let mut history = Vec::with_capacity(HISTORY_PAGE_SIZE);
    for _ in 0..HISTORY_PAGE_SIZE {
        let next: Option<Vec<u8>> = rows
            .query_row(
                "SELECT id FROM followed_company_observations
             WHERE association=?1 AND company=?2 AND id!=?3
               AND (?4 IS NULL OR observed_at<?4 OR (observed_at=?4 AND id<?5))
             ORDER BY observed_at DESC, id DESC LIMIT 1",
                params![
                    linked.id.as_bytes().as_slice(),
                    linked.company.as_bytes().as_slice(),
                    linked.current.as_bytes().as_slice(),
                    previous.as_ref().map(|(time, _)| *time),
                    previous.as_ref().map(|(_, id)| id.as_bytes().as_slice())
                ],
                |row| row.get(0),
            )
            .optional()?;
        let Some(next) = next else {
            break;
        };
        let observed = read_observation(rows, ready, goal, linked, uuid(next)?)?;
        previous = Some((observed.observation.observed_at, observed.id()));
        history.push(observed);
    }
    Ok(history)
}
