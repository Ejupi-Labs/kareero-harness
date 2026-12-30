//! A deliberate source decision on an existing, exactly identified association.
use super::{
    CompanyCheckStatus, CompanyObservation, ReadyShelf, Result, SavedCompany, current_row,
    read_observation,
};
use crate::applicant_enrollment_bootstrap::linux::{
    company_consent::{ReviewedObservation, ReviewedOpening},
    company_shelf::stores_openings,
};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use uuid::Uuid;

/// Native evidence from the exact detail the applicant saw. The retained
/// original Follow receipt independently binds its reason, company and goal.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct SourceEvidence {
    saved: SavedCompany,
    current: CompanyObservation,
    status: CompanyCheckStatus,
}

impl SourceEvidence {
    pub(super) fn new(
        saved: &SavedCompany,
        current: CompanyObservation,
        status: CompanyCheckStatus,
    ) -> Self {
        Self {
            saved: saved.clone(),
            current,
            status,
        }
    }

    pub(crate) fn current(&self) -> &ReviewedObservation {
        self.current.observation()
    }

    pub(in super::super::super) fn observation_id(&self) -> Uuid {
        self.current.id()
    }

    pub(in super::super::super) fn evidence_digest(&self) -> [u8; 32] {
        self.current.evidence
    }

    pub(crate) fn saved(&self) -> &SavedCompany {
        &self.saved
    }

    pub(crate) fn status(&self) -> CompanyCheckStatus {
        self.status
    }
}

/// Public facts of the verified employer. No Follow reason, original
/// request, transport evidence, or renderer authority accompanies this value.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct VerifiedEmployerEvidence {
    pub(crate) company: Uuid,
    pub(crate) association: Uuid,
    pub(crate) observation: Uuid,
    pub(crate) goal: Uuid,
    pub(crate) observed_at: i64,
    pub(crate) name: String,
    pub(crate) cue: String,
    opening: Option<(String, ReviewedOpening)>,
}

impl VerifiedEmployerEvidence {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "The later two-owner join consumes this native readback"
        )
    )]
    pub(crate) fn opening(&self) -> Option<(&str, &str, &str)> {
        self.opening
            .as_ref()
            .map(|(page, opening)| (page.as_str(), opening.board_url(), opening.title()))
    }
}

/// A native connector may supply a qualified observation, or a separately
/// observed failure without new evidence. This type has no renderer decoder.
#[allow(clippy::large_enum_variant)]
pub(crate) enum SourceCheckResponse {
    Page(ReviewedObservation),
    Unavailable,
    WrongPublisher,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum SourceCheckCut {
    Verify,
    BeginOwnChanges,
}

fn read_source_evidence(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
) -> Result<SourceEvidence> {
    let linked = current_row(rows, ready, goal, saved)?;
    let current = read_observation(rows, ready, goal, &linked, linked.current)?;
    let status = CompanyCheckStatus::from_record(&linked.status)?;
    Ok(SourceEvidence::new(saved, current, status))
}

pub(crate) fn read_verified_employer(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
) -> Result<(SourceEvidence, VerifiedEmployerEvidence)> {
    let current = read_source_evidence(rows, ready, goal, saved)?;
    let original = saved.original_receipt().receipt();
    if !exclusion_status(
        current.status(),
        current.current.id() == original.observation,
    ) {
        return Err(PrivateStoreUnavailable);
    }
    let observation = current.current();
    let cue = super::projection::unique_exclusion_cue(
        rows,
        original.company,
        observation,
        saved.label(),
    )?;
    let evidence = VerifiedEmployerEvidence::from_current(&current.current, saved.label(), cue);
    Ok((current, evidence))
}

/// Verify only the saved publisher evidence named by an original decision.
#[cfg(feature = "protected-employer-discovery")]
pub(crate) fn read_retained_publisher(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
) -> Result<VerifiedEmployerEvidence> {
    if [goal, company, association, observation]
        .iter()
        .any(Uuid::is_nil)
    {
        return Err(PrivateStoreUnavailable);
    }
    let linked = super::projection::read_scope(rows, ready, goal)?
        .into_iter()
        .find(|row| row.company == company && row.id == association)
        .ok_or(PrivateStoreUnavailable)?;
    super::super::verify_winner(rows, ready, goal, company, association)?;
    let retained = read_observation(rows, ready, goal, &linked, observation)?;
    let cue = super::projection::unique_exclusion_cue(
        rows,
        company,
        retained.observation(),
        &linked.label,
    )?;
    let evidence = VerifiedEmployerEvidence::from_current(&retained, &linked.label, cue);
    if evidence.opening().is_none() {
        return Err(PrivateStoreUnavailable);
    }
    Ok(evidence)
}

impl VerifiedEmployerEvidence {
    fn from_current(
        current: &CompanyObservation,
        label: &crate::saved_goal_entries::CompanyLabel,
        cue: String,
    ) -> Self {
        let observation = current.observation();
        Self {
            company: current.company,
            association: current.association,
            observation: current.id(),
            goal: current.goal,
            observed_at: observation.observed_at,
            name: label.name.clone(),
            cue,
            opening: observation
                .opening()
                .cloned()
                .filter(|_| cfg!(feature = "verified-employer-openings"))
                .map(|opening| (observation.final_url.clone(), opening)),
        }
    }
}

#[cfg(feature = "protected-employer-discovery")]
mod discovery;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use discovery::{DiscoveryCompany, read_discovery_companies};

fn exclusion_status(status: CompanyCheckStatus, original: bool) -> bool {
    matches!(
        (status, original),
        (CompanyCheckStatus::Confirmed, true)
            | (CompanyCheckStatus::Changed, false)
            | (CompanyCheckStatus::Unchanged, _)
    )
}

#[cfg(test)]
#[test]
fn exclusion_refuses_crossed_or_disputed_observation_status() {
    use CompanyCheckStatus::*;
    for (status, original, allowed) in [
        (Confirmed, true, true),
        (Confirmed, false, false),
        (Changed, true, false),
        (Changed, false, true),
        (Unchanged, false, true),
        (Unchanged, true, true),
        (Unavailable, true, false),
        (Unavailable, false, false),
        (WrongPublisher, true, false),
        (WrongPublisher, false, false),
    ] {
        assert_eq!(exclusion_status(status, original), allowed);
    }
}

pub(crate) fn require_source_evidence(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
) -> Result<()> {
    (expected.saved() == saved && read_source_evidence(rows, ready, goal, saved)? == *expected)
        .then_some(())
        .ok_or(PrivateStoreUnavailable)
}

fn status_record(status: CompanyCheckStatus) -> &'static str {
    match status {
        CompanyCheckStatus::Confirmed => "confirmed",
        CompanyCheckStatus::Unchanged => "unchanged",
        CompanyCheckStatus::Changed => "changed",
        CompanyCheckStatus::Unavailable => "unavailable",
        CompanyCheckStatus::WrongPublisher => "wrong_publisher",
    }
}

fn update_current(
    rows: &PreparedRows<'_>,
    expected: &SourceEvidence,
    from_status: CompanyCheckStatus,
    status: CompanyCheckStatus,
    observation: Uuid,
) -> Result<()> {
    let original = expected.saved().original_receipt().receipt();
    super::super::changed_once(rows.execute(
        "UPDATE followed_company_follows SET current_observation=?1,check_status=?2
         WHERE id=?3 AND goal=?4 AND company=?5 AND reviewed_observation=?6
           AND current_observation=?7 AND check_status=?8",
        params![
            observation.as_bytes().as_slice(),
            status_record(status),
            original.association.as_bytes().as_slice(),
            original.goal.as_bytes().as_slice(),
            original.company.as_bytes().as_slice(),
            original.observation.as_bytes().as_slice(),
            expected.current.id().as_bytes().as_slice(),
            status_record(from_status),
        ],
    )?)
}

fn same_material(saved: &ReviewedObservation, new: &ReviewedObservation) -> bool {
    saved.source_url == new.source_url
        && saved.final_url == new.final_url
        && saved.publisher == new.publisher
        && saved.publisher_date == new.publisher_date
        && saved.excerpt == new.excerpt
        && saved.channel == new.channel
}

fn opening_advances(saved: &ReviewedObservation, new: &ReviewedObservation) -> bool {
    saved.opening() != new.opening()
        || (new.opening().is_some()
            && (saved.observed_at != new.observed_at
                || saved.source_body_digest != new.source_body_digest))
}

/// Waited-for network outcomes are interpreted only in the rejoined original
/// Ready transaction. Changed evidence receives one new native observation.
pub(crate) fn apply_source_check(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
    response: SourceCheckResponse,
) -> Result<SourceEvidence> {
    require_source_evidence(rows, ready, goal, saved, expected)?;
    let old = expected.current();
    let mut desired = expected.clone();
    desired.status = match response {
        // A network failure or missing attribution cannot clear a known
        // publisher conflict. Only a verified page can restore the website.
        SourceCheckResponse::Unavailable
            if expected.status == CompanyCheckStatus::WrongPublisher =>
        {
            CompanyCheckStatus::WrongPublisher
        }
        SourceCheckResponse::Unavailable => CompanyCheckStatus::Unavailable,
        SourceCheckResponse::WrongPublisher => CompanyCheckStatus::WrongPublisher,
        SourceCheckResponse::Page(mut page) => {
            if page.opening().is_some() && !stores_openings(rows)? {
                page.opening = None;
            }
            if page.source_url != old.source_url {
                return Err(PrivateStoreUnavailable);
            }
            super::projection::check_reviewed_observation(&page)?;
            if page.source_proof != old.source_proof || page.publisher != old.publisher {
                CompanyCheckStatus::WrongPublisher
            } else {
                let status = if same_material(old, &page) {
                    CompanyCheckStatus::Unchanged
                } else {
                    CompanyCheckStatus::Changed
                };
                if status == CompanyCheckStatus::Changed || opening_advances(old, &page) {
                    let id = Uuid::new_v4();
                    let original = saved.original_receipt().receipt();
                    let association = original.association;
                    let company = original.company;
                    let evidence = super::projection::evidence_digest(
                        &page,
                        *id.as_bytes(),
                        *association.as_bytes(),
                        *company.as_bytes(),
                    )?;
                    super::super::insert_observation(rows, association, company, id, &page)?;
                    desired.current = CompanyObservation {
                        id,
                        scope: ready.scope,
                        goal,
                        association,
                        company,
                        evidence,
                        observation: page,
                    };
                }
                status
            }
        }
    };
    let mut from_status = expected.status;
    if desired == *expected {
        // SQLite can elide an UPDATE with identical values. Dirty the row
        // inside this same exclusive transaction so an equal disposition
        // still crosses the verified journal commit boundary. Readers never
        // see the intermediate value and rollback leaves the original intact.
        from_status = match expected.status {
            CompanyCheckStatus::Unavailable => CompanyCheckStatus::Unchanged,
            _ => CompanyCheckStatus::Unavailable,
        };
        update_current(
            rows,
            expected,
            expected.status,
            from_status,
            expected.current.id(),
        )?;
    }
    update_current(
        rows,
        expected,
        from_status,
        desired.status,
        desired.current.id(),
    )?;
    require_source_evidence(rows, ready, goal, saved, &desired)?;
    Ok(desired)
}
