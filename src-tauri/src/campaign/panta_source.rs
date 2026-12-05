//! Read-only join of an explicitly retained Panta source to a campaign intake.
use super::{Error, digest};
use crate::{
    goal_store::GoalStore, pending_source_store, vacancies::ObservationState,
    vacancy_store::VacancyStore,
};
use rusqlite::TransactionBehavior;
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    pub goal_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacancy_id: Option<String>,
    pub source_key: String,
}

/// A Panta report, not a verified employer, vacancy or application target.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Anchor {
    pub version: u8,
    pub source_kind: String,
    pub reference: Reference,
    pub source_read_id: Option<String>,
    pub listing_id: String,
    pub retained_operation_id: Option<String>,
    pub source_id: Option<String>,
    pub posting_id: Option<String>,
    pub source_url: String,
    pub title: String,
    pub observed_at: String,
    pub last_checked_at: Option<String>,
    pub saved_state: Option<ObservationState>,
    pub reasons: Vec<String>,
    pub snapshot_digest: String,
}

fn key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_reference(root: &Path, reference: &Reference) -> std::result::Result<String, Error> {
    if reference.goal_id.is_nil()
        || !key(&reference.source_key)
        || !matches!((&reference.pending_id, &reference.vacancy_id), (Some(id), None) | (None, Some(id)) if key(id))
    {
        return Err(Error::InvalidRequest);
    }
    let goal = reference.goal_id.to_string();
    GoalStore::new(root)
        .get_existing_goal(&goal)
        .map_err(|_| Error::GoalUnavailable)?;
    Ok(goal)
}

enum Snapshot {
    Pending(Box<pending_source_store::PendingSource>),
    Saved(Box<crate::vacancies::SavedVacancy>),
}

fn project(reference: Reference, snapshot: Snapshot) -> std::result::Result<Anchor, Error> {
    let (
        lead,
        observed_at,
        read_id,
        retention_id,
        reasons,
        last_checked_at,
        saved_state,
        snapshot_digest,
    ) = match snapshot {
        Snapshot::Pending(retained) => {
            let hash = digest(&retained)?;
            (
                retained.lead,
                retained.observed_at,
                Some(retained.read_id),
                Some(retained.operation_id),
                retained.reasons,
                None,
                None,
                hash,
            )
        }
        Snapshot::Saved(saved) => {
            if saved.provider != panta_source::INDEX_NAME || saved.official_source.is_some() {
                return Err(Error::ReviewUnavailable);
            }
            let hash = digest(&saved)?;
            (
                saved.lead,
                saved.observed_at,
                None,
                None,
                Vec::new(),
                Some(saved.last_checked_at),
                Some(saved.state),
                hash,
            )
        }
    };
    // The Panta index URL has a different provenance; it cannot substitute for
    // the selected reported source or become an employer authority here.
    let source = lead
        .sources
        .iter()
        .find(|source| source.open_key.as_deref() == Some(reference.source_key.as_str()))
        .ok_or(Error::ReviewUnavailable)?;
    let source_url = lead
        .original_url(&reference.source_key)
        .ok_or(Error::ReviewUnavailable)?;
    if source.source_url.as_deref() != Some(source_url.as_str()) || source_url.len() > 2048 {
        return Err(Error::ReviewUnavailable);
    }
    Ok(Anchor {
        version: 1,
        source_kind: "panta".into(),
        reference,
        source_read_id: read_id,
        listing_id: lead.listing_id.clone(),
        retained_operation_id: retention_id,
        source_id: source.source_id.clone(),
        posting_id: source.posting_id.clone(),
        source_url,
        title: lead.title.clone(),
        observed_at,
        last_checked_at,
        saved_state,
        reasons,
        snapshot_digest,
    })
}

pub fn resolve(root: &Path, reference: Reference) -> std::result::Result<Anchor, Error> {
    let goal = validate_reference(root, &reference)?;
    let snapshot = if let Some(id) = &reference.pending_id {
        Snapshot::Pending(Box::new(
            pending_source_store::get(root, &goal, id)
                .map_err(|_| Error::StoreUnavailable)?
                .ok_or(Error::ReviewUnavailable)?,
        ))
    } else {
        Snapshot::Saved(Box::new(
            VacancyStore::new(root)
                .get(
                    &goal,
                    reference
                        .vacancy_id
                        .as_deref()
                        .ok_or(Error::InvalidRequest)?,
                )
                .map_err(|_| Error::StoreUnavailable)?
                .ok_or(Error::ReviewUnavailable)?,
        ))
    };
    project(reference, snapshot)
}

/// Rejoin immediately before intake admission. Deletion or substitution closes it.
pub fn rejoin(root: &Path, expected: &Anchor) -> std::result::Result<Anchor, Error> {
    let current = resolve(root, expected.reference.clone())?;
    if &current != expected {
        return Err(Error::ReviewUnavailable);
    }
    Ok(current)
}

/// Hold the source database's write fence until the admission callback completes.
/// Callbacks must not initiate network I/O or reopen the same source database.
pub(crate) fn with_rejoined<T>(
    root: &Path,
    expected: &Anchor,
    commit: impl FnOnce() -> std::result::Result<T, Error>,
) -> std::result::Result<T, Error> {
    let goal = validate_reference(root, &expected.reference)?;
    let mut db = if expected.reference.pending_id.is_some() {
        pending_source_store::connection(root, false)
            .map_err(|_| Error::StoreUnavailable)?
            .ok_or(Error::ReviewUnavailable)?
    } else {
        VacancyStore::new(root)
            .connection(false)
            .map_err(|_| Error::StoreUnavailable)?
            .ok_or(Error::ReviewUnavailable)?
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(super::database_error)?;
    let snapshot = if let Some(id) = &expected.reference.pending_id {
        Snapshot::Pending(Box::new(
            pending_source_store::get_in(&tx, &goal, id)
                .map_err(|_| Error::StoreUnavailable)?
                .ok_or(Error::ReviewUnavailable)?,
        ))
    } else {
        Snapshot::Saved(Box::new(
            VacancyStore::get_in(
                &tx,
                &goal,
                expected
                    .reference
                    .vacancy_id
                    .as_deref()
                    .ok_or(Error::InvalidRequest)?,
            )
            .map_err(|_| Error::StoreUnavailable)?
            .ok_or(Error::ReviewUnavailable)?,
        ))
    };
    if project(expected.reference.clone(), snapshot)? != *expected {
        return Err(Error::ReviewUnavailable);
    }
    let result = commit()?;
    tx.commit().map_err(super::database_error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{goals::CreateGoalInput, vacancies::Lead};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    fn link_key(parts: &[&str]) -> String {
        let mut hash = Sha256::new();
        for part in parts {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }
        format!("{:x}", hash.finalize())
    }

    #[test]
    fn retained_source_is_bound_to_goal_and_snapshot_without_network() {
        let dir = tempfile::tempdir().unwrap();
        let goal = Uuid::parse_str("123e4567-e89b-42d3-a456-426614174000").unwrap();
        let other = Uuid::parse_str("223e4567-e89b-42d3-a456-426614174000").unwrap();
        for id in [goal, other] {
            GoalStore::new(dir.path())
                .create_goal(CreateGoalInput {
                    id: id.to_string(),
                    title: "Synthetic goal".into(),
                    aim: None,
                })
                .unwrap();
        }
        let url = "https://careers.example.org/jobs/synthetic";
        let index = "https://index.example.org/jobs/synthetic";
        let source_key = link_key(&["posting", "p1", "s1", url]);
        let index_key = link_key(&["listing", "synthetic", index]);
        let lead: Lead = serde_json::from_value(json!({"listingId":"synthetic","title":"Synthetic posting",
            "employer":null,"locationClass":"unknown","locationText":null,"employmentType":null,
            "jobUrl":index,"jobOpenKey":index_key.clone(),"activeInIndex":null,"matchedLocation":null,"countries":[],
            "sources":[{"postingId":"p1","sourceId":"s1","sourceName":"Synthetic source","sourceKind":null,
                "sourceUrl":url,"openKey":source_key.clone(),"linkStatus":"https","availability":"unknown","freshness":null,
                "observedOpenAt":null,"verifiedOpenAt":null,"lastSeenAt":null,"publishedAt":null,"active":null,"sourceEnabled":true}]})).unwrap();
        let for_vacancy = lead.clone();
        let saved = pending_source_store::keep(
            dir.path(),
            &goal.to_string(),
            "synthetic-read",
            "323e4567-e89b-42d3-a456-426614174000",
            lead,
            vec!["workplace".into()],
            "2026-01-01T00:00:00Z".into(),
        )
        .unwrap();
        let reference = Reference {
            goal_id: goal,
            pending_id: Some(saved.id.clone()),
            vacancy_id: None,
            source_key: source_key.clone(),
        };
        let anchor = resolve(dir.path(), reference.clone()).unwrap();
        assert_eq!(anchor.source_url, url);
        assert_eq!(anchor.source_kind, "panta");
        assert_eq!(anchor.listing_id, "synthetic");
        assert_eq!(rejoin(dir.path(), &anchor).unwrap(), anchor);
        with_rejoined(dir.path(), &anchor, || {
            let result = std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        pending_source_store::remove(dir.path(), &goal.to_string(), &saved.id)
                    })
                    .join()
                    .unwrap()
            });
            assert!(result.is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(rejoin(dir.path(), &anchor).unwrap(), anchor);
        let mut changed = anchor.clone();
        changed.source_url = "https://other.example.org/".into();
        assert!(rejoin(dir.path(), &changed).is_err());
        assert!(
            resolve(
                dir.path(),
                Reference {
                    goal_id: other,
                    ..reference.clone()
                }
            )
            .is_err()
        );
        assert!(
            resolve(
                dir.path(),
                Reference {
                    source_key: index_key,
                    ..reference.clone()
                }
            )
            .is_err()
        );
        let vacancy = VacancyStore::new(dir.path())
            .observe(
                &goal.to_string(),
                &for_vacancy,
                time::OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap(),
                true,
            )
            .unwrap()
            .unwrap();
        let saved_ref = Reference {
            goal_id: goal,
            pending_id: None,
            vacancy_id: Some(vacancy.vacancy_id.clone()),
            source_key: source_key.clone(),
        };
        let saved_anchor = resolve(dir.path(), saved_ref.clone()).unwrap();
        assert_eq!(saved_anchor.source_url, url);
        assert_eq!(saved_anchor.source_read_id, None);
        assert_eq!(saved_anchor.retained_operation_id, None);
        assert!(saved_anchor.saved_state.is_some());
        assert!(
            resolve(
                dir.path(),
                Reference {
                    goal_id: other,
                    ..saved_ref
                }
            )
            .is_err()
        );
        let mut updated = for_vacancy;
        updated.title = "Updated synthetic title".into();
        VacancyStore::new(dir.path())
            .observe(
                &goal.to_string(),
                &updated,
                time::OffsetDateTime::from_unix_timestamp(1_767_225_601).unwrap(),
                true,
            )
            .unwrap();
        assert!(rejoin(dir.path(), &saved_anchor).is_err());
        assert!(pending_source_store::remove(dir.path(), &goal.to_string(), &saved.id).unwrap());
        assert!(rejoin(dir.path(), &anchor).is_err());
    }
}
