//! The bounded current-goal projection from one independently held
//! company pair. Private reasons, proofs, observations and receipts are used only
//! to verify the result and never cross the renderer boundary.
use super::{
    super::{
        company_consent::{ReviewedChannel, ReviewedObservation, ReviewedOpening},
        company_lifecycle::{Hex, ReadyShelf},
    },
    schema::{self, StoreVersion},
    stores_openings,
};
use crate::saved_goal_entries::CompanyLabel;
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;

pub(super) fn id(bytes: Vec<u8>) -> Result<[u8; 16]> {
    let value: [u8; 16] = bytes.try_into().map_err(|_| PrivateStoreUnavailable)?;
    if value == [0; 16] {
        return Err(PrivateStoreUnavailable);
    }
    Ok(value)
}
pub(super) fn digest(bytes: Vec<u8>) -> Result<[u8; 32]> {
    bytes.try_into().map_err(|_| PrivateStoreUnavailable)
}

fn bounded_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.contains('\0')
}
fn identity_text(value: &str, max: usize) -> bool {
    bounded_text(value, max) && !value.chars().any(char::is_control)
}
fn label_text(value: &str, max: usize) -> bool {
    identity_text(value, max) && value.trim() == value
}
fn domain(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && value.split('.').all(|label| {
            let bytes = label.as_bytes();
            let lower_alphanum = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            !bytes.is_empty()
                && bytes.len() <= 63
                && lower_alphanum(bytes[0])
                && lower_alphanum(bytes[bytes.len() - 1])
                && bytes
                    .iter()
                    .all(|byte| lower_alphanum(*byte) || *byte == b'-')
        })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityProof {
    version: u8,
    name: String,
    official_domain: String,
    qualifier: Option<String>,
    publisher: String,
    source_authority: String,
    jurisdiction: Option<String>,
    organization_identifier: Option<String>,
    corroboration: String,
}
impl IdentityProof {
    fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 8192 {
            return Err(PrivateStoreUnavailable);
        }
        let proof: Self = serde_json::from_str(raw).map_err(|_| PrivateStoreUnavailable)?;
        if serde_json::to_string(&proof).map_err(|_| PrivateStoreUnavailable)? != raw
            || proof.version != 1
            || !label_text(&proof.name, 256)
            || !domain(&proof.official_domain)
            || !proof
                .qualifier
                .as_deref()
                .is_none_or(|value| label_text(value, 256))
            || !identity_text(&proof.publisher, 256)
            || !identity_text(&proof.source_authority, 1024)
            || !proof
                .jurisdiction
                .as_deref()
                .is_none_or(|value| identity_text(value, 128))
            || !proof
                .organization_identifier
                .as_deref()
                .is_none_or(|value| identity_text(value, 256))
            || !identity_text(&proof.corroboration, 4096)
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(proof)
    }
}

#[cfg(test)]
fn exclusion_cue(proof: &str) -> Result<String> {
    qualifying_cue(proof)?.ok_or(PrivateStoreUnavailable)
}

fn qualifying_cue(proof: &str) -> Result<Option<String>> {
    let proof = IdentityProof::parse(proof)?;
    let authority =
        url::Url::parse(&proof.source_authority).map_err(|_| PrivateStoreUnavailable)?;
    if authority.scheme() != "https"
        || authority.host_str() != Some(proof.official_domain.as_str())
        || !authority.username().is_empty()
        || authority.password().is_some()
    {
        return Err(PrivateStoreUnavailable);
    }
    let cue = if let Some(registration) = proof
        .organization_identifier
        .as_deref()
        .filter(|value| label_text(value, 256) && !value.contains("://"))
    {
        match proof.jurisdiction.as_deref() {
            Some(jurisdiction) => format!(
                "{} · {jurisdiction} · {registration}",
                proof.official_domain
            ),
            None => format!("{} · {registration}", proof.official_domain),
        }
    } else {
        // A node URL and a shared hostname are not a registration. Accept a
        // separately attributed, exact organization path when it is the cue
        // actually recorded in the verified company label.
        if authority.path() == "/" || proof.qualifier.as_deref() != Some(authority.path()) {
            return Ok(None);
        }
        format!("{}{}", proof.official_domain, authority.path())
    };
    Ok(label_text(&cue, 256).then_some(cue))
}

pub(super) fn unique_exclusion_cue(
    rows: &PreparedRows<'_>,
    company: Uuid,
    current: &ReviewedObservation,
    label: &CompanyLabel,
) -> Result<String> {
    qualifying_exclusion_cue(rows, company, current, label)?.ok_or(PrivateStoreUnavailable)
}

pub(super) fn qualifying_exclusion_cue(
    rows: &PreparedRows<'_>,
    company: Uuid,
    current: &ReviewedObservation,
    label: &CompanyLabel,
) -> Result<Option<String>> {
    if reviewed_company_label(current)? != *label {
        return Err(PrivateStoreUnavailable);
    }
    let Some(cue) = qualifying_cue(&current.source_proof)? else {
        return Ok(None);
    };
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_identities WHERE name=?1 AND official_domain=?2",
        rusqlite::params![label.name, label.official_domain],
        |row| row.get(0),
    )?;
    if count == 0 {
        return Err(PrivateStoreUnavailable);
    }
    if count > ACTIVE_GOAL_LIMIT {
        return Ok(None);
    }
    let mut matched = false;
    let mut ambiguous = false;
    for offset in 0..count {
        let (id, proof): (Vec<u8>, String) = rows.query_row(
            "SELECT id,identity_proof FROM followed_company_identities
             WHERE name=?1 AND official_domain=?2 AND length(CAST(identity_proof AS BLOB)) BETWEEN 1 AND 8192
             ORDER BY id LIMIT 1 OFFSET ?3",
            rusqlite::params![label.name, label.official_domain, offset],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let peer = IdentityProof::parse(&proof)?;
        if peer.name != label.name || peer.official_domain != label.official_domain {
            return Err(PrivateStoreUnavailable);
        }
        if Uuid::from_bytes(self::id(id)?) == company {
            if matched || proof != current.source_proof {
                return Err(PrivateStoreUnavailable);
            }
            matched = true;
        } else if qualifying_cue(&proof)?.is_none_or(|peer| peer == cue) {
            ambiguous = true;
        }
    }
    if !matched {
        return Err(PrivateStoreUnavailable);
    }
    Ok((!ambiguous).then_some(cue))
}

pub(super) fn check_reviewed_observation(value: &ReviewedObservation) -> Result<()> {
    reviewed_company_label(value).map(|_| ())
}

pub(super) fn reviewed_company_label(value: &ReviewedObservation) -> Result<CompanyLabel> {
    let proof = IdentityProof::parse(&value.source_proof)?;
    let address = |raw: &str| {
        let url = url::Url::parse(raw).map_err(|_| PrivateStoreUnavailable)?;
        if !identity_text(raw, 4096)
            || url.scheme() != "https"
            || url.host_str() != Some(proof.official_domain.as_str())
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(url.origin())
    };
    let origin = address(&value.source_url)?;
    if origin != address(&value.final_url)?
        || origin != address(&proof.source_authority)?
        || value.publisher != proof.publisher
        || value.observed_at < 0
        || !value
            .publisher_date
            .as_deref()
            .is_none_or(|day| identity_text(day, 128))
        || !bounded_text(&value.excerpt, 16384)
    {
        return Err(PrivateStoreUnavailable);
    }
    if let Some(channel) = &value.channel
        && (!identity_text(&channel.destination, 4096)
            || !bounded_text(&channel.scope, 1024)
            || !bounded_text(&channel.instructions, 16384)
            || !bounded_text(&channel.excerpt, 16384))
    {
        return Err(PrivateStoreUnavailable);
    }
    if value.opening().is_some()
        && (value.source_url != value.final_url
            || value.source_url == proof.source_authority
            || value.publisher != proof.name
            || proof.organization_identifier.is_none())
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(CompanyLabel {
        name: proof.name,
        official_domain: proof.official_domain,
        qualifier: proof.qualifier,
    })
}

struct Association {
    id: Vec<u8>,
    company: Vec<u8>,
    reason: String,
    reviewed: Vec<u8>,
    current: Vec<u8>,
    status: String,
    label: CompanyLabel,
    proof: String,
}
pub(super) struct ScopedAssociation {
    pub(super) id: Uuid,
    pub(super) company: Uuid,
    pub(super) current: Uuid,
    pub(super) status: String,
    pub(super) label: CompanyLabel,
}

impl Association {
    fn read(rows: &PreparedRows<'_>, goal: Uuid, offset: u32) -> Result<Self> {
        Ok(rows.query_row(
            "SELECT f.id,f.company,f.reason,f.reviewed_observation,f.current_observation,f.check_status,
                    i.name,i.official_domain,i.qualifier,i.identity_proof
             FROM followed_company_follows AS f
             JOIN followed_company_identities AS i ON i.id=f.company
             WHERE f.goal=?1
               AND length(f.id)=16 AND length(f.company)=16
               AND length(f.reviewed_observation)=16 AND length(f.current_observation)=16
               AND length(CAST(f.reason AS BLOB)) BETWEEN 1 AND 4096
               AND length(CAST(f.check_status AS BLOB)) BETWEEN 1 AND 32
               AND length(CAST(i.name AS BLOB)) BETWEEN 1 AND 256
               AND length(CAST(i.official_domain AS BLOB)) BETWEEN 1 AND 253
               AND (i.qualifier IS NULL OR length(CAST(i.qualifier AS BLOB)) BETWEEN 1 AND 256)
               AND length(CAST(i.identity_proof AS BLOB)) BETWEEN 1 AND 8192
             ORDER BY i.name COLLATE BINARY, i.official_domain COLLATE BINARY, i.qualifier COLLATE BINARY, i.id
             LIMIT 1 OFFSET ?2",
            rusqlite::params![goal.as_bytes().as_slice(), offset],
            |row| Ok(Self {
                id: row.get(0)?, company: row.get(1)?, reason: row.get(2)?, reviewed: row.get(3)?,
                current: row.get(4)?, status: row.get(5)?,
                label: CompanyLabel { name: row.get(6)?, official_domain: row.get(7)?, qualifier: row.get(8)? },
                proof: row.get(9)?,
            }),
        )?)
    }

    fn verify(self, rows: &PreparedRows<'_>, goal: Uuid) -> Result<ScopedAssociation> {
        let association = id(self.id)?;
        let company = id(self.company)?;
        let reviewed = id(self.reviewed)?;
        let current = id(self.current)?;
        let proof = IdentityProof::parse(&self.proof)?;
        if !bounded_text(&self.reason, 4096)
            || !matches!(
                self.status.as_str(),
                "confirmed" | "unchanged" | "changed" | "unavailable" | "wrong_publisher"
            )
            || proof.name != self.label.name
            || proof.official_domain != self.label.official_domain
            || proof.qualifier != self.label.qualifier
        {
            return Err(PrivateStoreUnavailable);
        }
        Observation::read(rows, reviewed, association, company)?.verify(
            reviewed,
            association,
            company,
        )?;
        if reviewed != current {
            Observation::read(rows, current, association, company)?.verify(
                current,
                association,
                company,
            )?;
        }
        require_outcomes(rows, goal, association, company, reviewed)?;
        Ok(ScopedAssociation {
            id: Uuid::from_bytes(association),
            company: Uuid::from_bytes(company),
            current: Uuid::from_bytes(current),
            status: self.status,
            label: self.label,
        })
    }
}

struct Observation {
    id: Vec<u8>,
    association: Vec<u8>,
    company: Vec<u8>,
    source_url: String,
    final_url: String,
    publisher: String,
    observed_at: i64,
    publisher_date: Option<String>,
    excerpt: String,
    body_digest: Vec<u8>,
    source_proof: String,
    channel_destination: Option<String>,
    channel_scope: Option<String>,
    channel_instructions: Option<String>,
    channel_excerpt: Option<String>,
    evidence_digest: Vec<u8>,
    opening: Option<ReviewedOpening>,
}

impl Observation {
    fn read(
        rows: &PreparedRows<'_>,
        id: [u8; 16],
        association: [u8; 16],
        company: [u8; 16],
    ) -> Result<Self> {
        let count: u32 = rows.query_row(
            "SELECT count(*) FROM followed_company_observations WHERE id=?1",
            [id.as_slice()],
            |row| row.get(0),
        )?;
        if count != 1 {
            return Err(PrivateStoreUnavailable);
        }
        let mut observed = rows.query_row(
            "SELECT id,association,company,source_url,final_url,publisher,observed_at,publisher_date,excerpt,
                    source_body_digest,source_proof,channel_destination,channel_scope,channel_instructions,
                    channel_excerpt,evidence_digest
             FROM followed_company_observations
             WHERE id=?1 AND association=?2 AND company=?3
               AND length(CAST(source_url AS BLOB)) BETWEEN 1 AND 4096
               AND length(CAST(final_url AS BLOB)) BETWEEN 1 AND 4096
               AND length(CAST(publisher AS BLOB)) BETWEEN 1 AND 256
               AND (publisher_date IS NULL OR length(CAST(publisher_date AS BLOB)) BETWEEN 1 AND 128)
               AND length(CAST(excerpt AS BLOB)) BETWEEN 1 AND 16384
               AND length(source_body_digest)=32 AND length(evidence_digest)=32
               AND length(CAST(source_proof AS BLOB)) BETWEEN 1 AND 8192
               AND (channel_destination IS NULL OR length(CAST(channel_destination AS BLOB)) BETWEEN 1 AND 4096)
               AND (channel_scope IS NULL OR length(CAST(channel_scope AS BLOB)) BETWEEN 1 AND 1024)
               AND (channel_instructions IS NULL OR length(CAST(channel_instructions AS BLOB)) BETWEEN 1 AND 16384)
               AND (channel_excerpt IS NULL OR length(CAST(channel_excerpt AS BLOB)) BETWEEN 1 AND 16384)",
            rusqlite::params![id.as_slice(), association.as_slice(), company.as_slice()],
            |row| Ok(Self {
                id: row.get(0)?, association: row.get(1)?, company: row.get(2)?,
                source_url: row.get(3)?, final_url: row.get(4)?, publisher: row.get(5)?,
                observed_at: row.get(6)?, publisher_date: row.get(7)?, excerpt: row.get(8)?,
                body_digest: row.get(9)?, source_proof: row.get(10)?, channel_destination: row.get(11)?,
                channel_scope: row.get(12)?, channel_instructions: row.get(13)?, channel_excerpt: row.get(14)?,
                evidence_digest: row.get(15)?,
                opening: None,
            }),
        )?;
        if stores_openings(rows)? {
            let companion: Option<(i64, String, String)> = rows
                .query_row(
                    "SELECT version,board_url,title FROM followed_company_openings
                     WHERE observation=?1 AND association=?2 AND company=?3",
                    rusqlite::params![id.as_slice(), association.as_slice(), company.as_slice()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            if let Some((version, board_url, title)) = companion {
                if version != 1 {
                    return Err(PrivateStoreUnavailable);
                }
                observed.opening = Some(ReviewedOpening::read_fields(
                    &observed.final_url,
                    board_url,
                    title,
                )?);
            }
        }
        Ok(observed)
    }

    fn verify(
        self,
        expected: [u8; 16],
        association: [u8; 16],
        company: [u8; 16],
    ) -> Result<ReviewedObservation> {
        if id(self.id)? != expected
            || id(self.association)? != association
            || id(self.company)? != company
        {
            return Err(PrivateStoreUnavailable);
        }
        let proof = IdentityProof::parse(&self.source_proof)?;
        let body_digest = digest(self.body_digest)?;
        let expected_digest = digest(self.evidence_digest)?;
        if !identity_text(&self.source_url, 4096)
            || !identity_text(&self.final_url, 4096)
            || self.publisher != proof.publisher
            || self.observed_at < 0
            || !self
                .publisher_date
                .as_deref()
                .is_none_or(|value| identity_text(value, 128))
            || !bounded_text(&self.excerpt, 16384)
        {
            return Err(PrivateStoreUnavailable);
        }
        let channel = match (
            self.channel_destination,
            self.channel_scope,
            self.channel_instructions,
            self.channel_excerpt,
        ) {
            (None, None, None, None) => None,
            (Some(destination), Some(scope), Some(instructions), Some(excerpt))
                if identity_text(&destination, 4096)
                    && bounded_text(&scope, 1024)
                    && bounded_text(&instructions, 16384)
                    && bounded_text(&excerpt, 16384) =>
            {
                Some(ReviewedChannel {
                    destination,
                    scope,
                    instructions,
                    excerpt,
                })
            }
            _ => return Err(PrivateStoreUnavailable),
        };
        let observed = ReviewedObservation {
            source_url: self.source_url,
            final_url: self.final_url,
            publisher: self.publisher,
            observed_at: self.observed_at,
            publisher_date: self.publisher_date,
            excerpt: self.excerpt,
            source_body_digest: body_digest,
            source_proof: self.source_proof,
            channel,
            opening: self.opening,
        };
        if observed.opening().is_some() {
            check_reviewed_observation(&observed)?;
        }
        if evidence_digest(&observed, expected, association, company)? != expected_digest {
            return Err(PrivateStoreUnavailable);
        }
        Ok(observed)
    }
}

pub(super) fn read_reviewed_observation(
    rows: &PreparedRows<'_>,
    observation: Uuid,
    association: Uuid,
    company: Uuid,
) -> Result<ReviewedObservation> {
    let observation = *observation.as_bytes();
    let association = *association.as_bytes();
    let company = *company.as_bytes();
    Observation::read(rows, observation, association, company)?.verify(
        observation,
        association,
        company,
    )
}

pub(super) fn evidence_digest(
    observed: &ReviewedObservation,
    observation: [u8; 16],
    association: [u8; 16],
    company: [u8; 16],
) -> Result<[u8; 32]> {
    let channel = observed.channel.as_ref();
    let canonical = serde_json::to_vec(&(
        Hex(observation),
        Hex(association),
        Hex(company),
        &observed.source_url,
        &observed.final_url,
        &observed.publisher,
        observed.observed_at,
        &observed.publisher_date,
        &observed.excerpt,
        Hex(observed.source_body_digest),
        &observed.source_proof,
        channel.map(|value| &value.destination),
        channel.map(|value| &value.scope),
        channel.map(|value| &value.instructions),
        channel.map(|value| &value.excerpt),
    ))
    .map_err(|_| PrivateStoreUnavailable)?;
    let mut actual = Sha256::new();
    actual.update(b"kareero-company-observation-v1\0");
    actual.update(canonical);
    let legacy: [u8; 32] = actual.finalize().into();
    let Some(opening) = observed.opening() else {
        return Ok(legacy);
    };
    let mut positive = Sha256::new();
    positive.update(b"kareero-company-observation-opening-v2\0");
    positive.update(
        serde_json::to_vec(&(Hex(legacy), 1u8, opening.board_url(), opening.title()))
            .map_err(|_| PrivateStoreUnavailable)?,
    );
    Ok(positive.finalize().into())
}

fn require_outcomes(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    association: [u8; 16],
    company: [u8; 16],
    reviewed: [u8; 16],
) -> Result<()> {
    let original_count: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_follow_outcomes WHERE association=?1 AND outcome='saved'",
        [association.as_slice()],
        |row| row.get(0),
    )?;
    if original_count != 1 {
        return Err(PrivateStoreUnavailable);
    }
    let original: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_follow_outcomes
               WHERE association=?1 AND outcome='saved' AND goal=?2 AND company=?3
                 AND original_observation=?4 AND length(request)=16 AND request!=?5 AND length(intent_digest)=32)",
        rusqlite::params![association.as_slice(), goal.as_bytes().as_slice(), company.as_slice(), reviewed.as_slice(), [0u8;16].as_slice()],
        |row| row.get(0),
    )?;
    let damaged_related: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_follow_outcomes AS outcome
         LEFT JOIN followed_company_observations AS evidence
          ON (evidence.id,evidence.association,evidence.company)
           = (outcome.original_observation,outcome.association,outcome.company)
         WHERE outcome.association=?1 AND (
             outcome.goal!=?2 OR outcome.company!=?3
             OR length(outcome.request)!=16 OR outcome.request=?4
             OR length(outcome.intent_digest)!=32 OR evidence.id IS NULL
             OR outcome.original_observation!=?5
             OR outcome.outcome NOT IN ('saved','already_followed')))",
        rusqlite::params![
            association.as_slice(),
            goal.as_bytes().as_slice(),
            company.as_slice(),
            [0u8; 16].as_slice(),
            reviewed.as_slice()
        ],
        |row| row.get(0),
    )?;
    let conflicting_observations: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_observations WHERE association=?1 AND company!=?2)",
        rusqlite::params![association.as_slice(), company.as_slice()],
        |row| row.get(0),
    )?;
    if !original || damaged_related || conflicting_observations {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

pub(super) fn qualify_store(rows: &PreparedRows<'_>, ready: &ReadyShelf) -> Result<()> {
    let version = schema::require(rows)?;
    let owner_count: u32 =
        rows.query_row("SELECT count(*) FROM followed_company_store", [], |row| {
            row.get(0)
        })?;
    let owner: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_store WHERE slot=1 AND signature='kareero-followed-companies'
            AND version=?1 AND scope=?2 AND applicant=?3 AND enrollment=?4)",
        rusqlite::params![version as i64, ready.scope.as_slice(), ready.applicant.as_bytes().as_slice(), ready.enrollment.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    if owner_count != 1 || !owner {
        return Err(PrivateStoreUnavailable);
    }
    if version == StoreVersion::Openings {
        let invalid: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM followed_company_openings AS o
                LEFT JOIN followed_company_observations AS evidence
                  ON (evidence.id,evidence.association,evidence.company)
                   = (o.observation,o.association,o.company)
               WHERE evidence.id IS NULL OR o.version!=1
                  OR length(CAST(o.board_url AS BLOB)) NOT BETWEEN 1 AND 2048
                  OR length(CAST(o.title AS BLOB)) NOT BETWEEN 1 AND 256)",
            [],
            |row| row.get(0),
        )?;
        if invalid {
            return Err(PrivateStoreUnavailable);
        }
    }
    for (table, limit) in STORE_LIMITS {
        if row_count(rows, table)? > limit {
            return Err(PrivateStoreUnavailable);
        }
    }
    Ok(())
}

const STORE_LIMITS: [(&str, u32); 4] = [
    ("followed_company_identities", 10_000),
    ("followed_company_follows", 10_000),
    ("followed_company_observations", 50_000),
    ("followed_company_follow_outcomes", 50_000),
];

fn row_count(rows: &PreparedRows<'_>, table: &str) -> Result<u32> {
    Ok(
        rows.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })?,
    )
}

pub(super) fn has_follow_capacity(rows: &PreparedRows<'_>, new_identity: bool) -> Result<bool> {
    for (table, limit) in STORE_LIMITS.into_iter().skip(usize::from(!new_identity)) {
        if row_count(rows, table)? >= limit {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) const ACTIVE_GOAL_LIMIT: u32 = 200;

pub(super) fn read(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<Vec<CompanyLabel>> {
    Ok(read_scope(rows, ready, goal)?
        .into_iter()
        .map(|association| association.label)
        .collect())
}

/// Validate the same bounded shelf once while retaining native row identities
/// for separate exact detail reads. IDs never pass through the shelf IPC.
pub(super) fn read_scope(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<Vec<ScopedAssociation>> {
    super::qualify_company_store(rows, ready)?;
    // A surviving committed outcome also claims an association in this goal.
    // Check that direction before any empty or partial projection can succeed.
    // The global outcome bound above also bounds this current-goal scan.
    let orphaned_outcome: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_follow_outcomes AS outcome
         LEFT JOIN followed_company_follows AS follow
          ON (follow.id,follow.goal,follow.company)
           = (outcome.association,outcome.goal,outcome.company)
         WHERE outcome.goal=?1 AND follow.id IS NULL)",
        [goal.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    if orphaned_outcome {
        return Err(PrivateStoreUnavailable);
    }
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_follows WHERE goal=?1",
        [goal.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    if count > ACTIVE_GOAL_LIMIT {
        return Err(PrivateStoreUnavailable);
    }
    let cardinality: (u32, u32, u32) = rows.query_row(
        "SELECT count(*),count(DISTINCT f.id),count(DISTINCT f.company)
         FROM followed_company_follows AS f JOIN followed_company_identities AS i ON i.id=f.company
         WHERE f.goal=?1",
        [goal.as_bytes().as_slice()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if cardinality != (count, count, count) {
        return Err(PrivateStoreUnavailable);
    }
    let mut companies: Vec<ScopedAssociation> = Vec::with_capacity(count as usize);
    for offset in 0..count {
        let company = Association::read(rows, goal, offset)?.verify(rows, goal)?;
        if companies
            .last()
            .is_some_and(|earlier| earlier.label == company.label)
        {
            return Err(PrivateStoreUnavailable);
        }
        companies.push(company);
    }
    super::follow::verify_duplicate_decisions(rows, ready, goal)?;
    Ok(companies)
}

#[cfg(test)]
mod employer_cue_tests {
    use super::*;
    use provider_connections::company_source::{CompanyIdentityProof, CompanyObservation};

    fn observed(
        identifier: Option<&str>,
        authority: &str,
        qualifier: Option<&str>,
    ) -> ReviewedObservation {
        ReviewedObservation::from_source(CompanyObservation {
            source_url: "https://alder.example/teams/rail/office".into(),
            final_url: "https://alder.example/teams/rail/office".into(),
            publisher: "Alder Works".into(),
            observed_at: 1_700_000_000,
            publisher_date: None,
            excerpt: "Public company evidence.".into(),
            source_body_digest: [17; 32],
            source_proof: CompanyIdentityProof {
                version: 1,
                name: "Alder Works".into(),
                official_domain: "alder.example".into(),
                qualifier: qualifier.map(str::to_owned),
                publisher: "Alder Works".into(),
                source_authority: authority.into(),
                jurisdiction: Some("Synthetic jurisdiction".into()),
                organization_identifier: identifier.map(str::to_owned),
                corroboration: "Independently attributed company evidence.".into(),
            },
            channel: None,
        })
        .unwrap()
    }

    #[test]
    fn exact_registrations_distinguish_same_name_and_domain_without_using_private_reason() {
        let registration = |id| {
            let page = observed(Some(id), "https://alder.example/", Some(id));
            exclusion_cue(&page.source_proof).unwrap()
        };
        let rail = registration("Trade register: Synthetic 47");
        let maritime = registration("Trade register: Synthetic 91");
        assert_ne!(rail, maritime);
        assert!(rail.contains("Trade register: Synthetic 47"));
        assert!(maritime.contains("Trade register: Synthetic 91"));
        assert!(rail.len() <= 256 && maritime.len() <= 256);
    }

    #[test]
    fn a_root_hostname_or_url_fragment_is_not_a_positive_organization_cue() {
        for identifier in [None, Some("https://alder.example/#organization")] {
            let page = observed(identifier, "https://alder.example/", identifier);
            assert!(exclusion_cue(&page.source_proof).is_err());
        }
        let page = observed(
            None,
            "https://alder.example/teams/rail",
            Some("/teams/rail"),
        );
        assert_eq!(
            exclusion_cue(&page.source_proof).unwrap(),
            "alder.example/teams/rail"
        );
        let page = observed(
            None,
            "https://alder.example/teams/rail",
            Some("/teams/maritime"),
        );
        assert!(exclusion_cue(&page.source_proof).is_err());
        let registration = "é".repeat(120);
        let page = observed(Some(&registration), "https://alder.example/", None);
        assert!(exclusion_cue(&page.source_proof).is_err());
    }
}
