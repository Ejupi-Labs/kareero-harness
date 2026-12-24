//! Native-only consent for the exact company page the applicant reviewed.
//! No caller can deserialize a confirmed decision or change its private reason.
use super::{Unconfirmed, company_lifecycle::Hex, company_shelf};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use provider_connections::company_source::{CompanyJob, CompanyObservation};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use uuid::Uuid;

#[cfg(test)]
mod tests;

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct OwnerBinding {
    pub(crate) applicant: Uuid,
    pub(crate) enrollment: Uuid,
    pub(crate) selection: Uuid,
    pub(crate) enrollment_operation: Uuid,
    pub(crate) original_control_digest: [u8; 32],
    pub(crate) settlement_digest: [u8; 32],
    pub(crate) registry_scope: [u8; 32],
    pub(crate) writing_child: Uuid,
}

fn id_hex(value: Uuid) -> Hex<16> {
    Hex(*value.as_bytes())
}

impl OwnerBinding {
    fn canonical(&self) -> impl Serialize {
        (
            id_hex(self.applicant),
            id_hex(self.enrollment),
            id_hex(self.selection),
            id_hex(self.enrollment_operation),
            Hex(self.original_control_digest),
            Hex(self.settlement_digest),
            Hex(self.registry_scope),
            id_hex(self.writing_child),
        )
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(crate) fn discovery_binding(&self) -> Result<[u8; 32], Unconfirmed> {
        binding(
            b"original employer discovery enrollment v1",
            self.canonical(),
        )
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ReviewedChannel {
    pub(crate) destination: String,
    pub(crate) scope: String,
    pub(crate) instructions: String,
    pub(crate) excerpt: String,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ReviewedOpening {
    board_url: String,
    title: String,
}

impl ReviewedOpening {
    pub(crate) fn board_url(&self) -> &str {
        &self.board_url
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(super) fn read_fields(
        page: &str,
        board_url: String,
        title: String,
    ) -> Result<Self, PrivateStoreUnavailable> {
        if !CompanyJob::canonical_fields(page, &board_url, &title) {
            return Err(PrivateStoreUnavailable);
        }
        Ok(Self { board_url, title })
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ReviewedObservation {
    pub(crate) source_url: String,
    pub(crate) final_url: String,
    pub(crate) publisher: String,
    pub(crate) observed_at: i64,
    pub(crate) publisher_date: Option<String>,
    pub(crate) excerpt: String,
    pub(crate) source_body_digest: [u8; 32],
    pub(crate) source_proof: String,
    pub(crate) channel: Option<ReviewedChannel>,
    pub(crate) opening: Option<ReviewedOpening>,
}

impl ReviewedObservation {
    pub(crate) fn from_source(value: CompanyObservation) -> Result<Self, Unconfirmed> {
        Self::from_source_with_opening(value, None)
    }

    pub(crate) fn from_source_with_opening(
        value: CompanyObservation,
        job: Option<CompanyJob>,
    ) -> Result<Self, Unconfirmed> {
        let opening = if let Some(job) = job {
            let (board_url, title) = job.fields_for(&value).ok_or(Unconfirmed)?;
            cfg!(feature = "verified-employer-openings").then(|| ReviewedOpening {
                board_url: board_url.to_owned(),
                title: title.to_owned(),
            })
        } else {
            None
        };
        // Keep the typed proof's canonical field order. Passing through a
        // generic JSON object would change the exact approved input.
        let reviewed = Self {
            source_url: value.source_url,
            final_url: value.final_url,
            publisher: value.publisher,
            observed_at: value.observed_at,
            publisher_date: value.publisher_date,
            excerpt: value.excerpt,
            source_body_digest: value.source_body_digest,
            source_proof: serde_json::to_string(&value.source_proof).map_err(|_| Unconfirmed)?,
            channel: value.channel.map(|v| ReviewedChannel {
                destination: v.destination,
                scope: v.scope,
                instructions: v.instructions,
                excerpt: v.excerpt,
            }),
            opening,
        };
        company_shelf::check_reviewed_observation(&reviewed)?;
        Ok(reviewed)
    }

    pub(crate) fn opening(&self) -> Option<&ReviewedOpening> {
        self.opening.as_ref()
    }

    pub(super) fn for_store<'a>(
        &'a self,
        rows: &PreparedRows<'_>,
    ) -> Result<Cow<'a, Self>, PrivateStoreUnavailable> {
        if self.opening.is_some() && !company_shelf::stores_openings(rows)? {
            let mut legacy = self.clone();
            legacy.opening = None;
            Ok(Cow::Owned(legacy))
        } else {
            Ok(Cow::Borrowed(self))
        }
    }

    fn canonical(&self) -> impl Serialize {
        let channel = self.channel.as_ref();
        (
            &self.source_url,
            &self.final_url,
            &self.publisher,
            self.observed_at,
            &self.publisher_date,
            &self.excerpt,
            Hex(self.source_body_digest),
            &self.source_proof,
            channel.map(|value| &value.destination),
            channel.map(|value| &value.scope),
            channel.map(|value| &value.instructions),
            channel.map(|value| &value.excerpt),
        )
    }
}

pub(crate) struct FollowInput {
    pub(crate) owner: OwnerBinding,
    pub(crate) goal: Uuid,
    pub(crate) request: Uuid,
    pub(crate) reason: String,
    pub(crate) observation: ReviewedObservation,
}

pub(crate) struct ConfirmedFollow {
    submitted: FollowInput,
    digest: [u8; 32],
    legacy_digest: [u8; 32],
}

fn binding(tag: &[u8], fields: impl Serialize) -> Result<[u8; 32], Unconfirmed> {
    let mut sha = Sha256::new();
    sha.update(tag);
    sha.update([0]);
    sha.update(serde_json::to_vec(&fields).map_err(|_| Unconfirmed)?);
    Ok(sha.finalize().into())
}

impl FollowInput {
    pub(crate) fn freeze(self) -> Result<ConfirmedFollow, Unconfirmed> {
        let owner = &self.owner;
        if [
            owner.applicant,
            owner.enrollment,
            owner.selection,
            owner.enrollment_operation,
            owner.writing_child,
            self.goal,
            self.request,
        ]
        .iter()
        .any(Uuid::is_nil)
            || self.reason.trim().is_empty()
            || self.reason.len() > 4096
            || self.reason.contains('\0')
        {
            return Err(Unconfirmed);
        }
        company_shelf::check_reviewed_observation(&self.observation)?;
        let legacy_digest = binding(
            b"kareero-company-follow-v1",
            (
                owner.canonical(),
                id_hex(self.goal),
                id_hex(self.request),
                &self.reason,
                self.observation.canonical(),
            ),
        )?;
        let digest = match self.observation.opening() {
            Some(opening) => binding(
                b"kareero-company-follow-opening-v2",
                (
                    Hex(legacy_digest),
                    1u8,
                    opening.board_url(),
                    opening.title(),
                ),
            )?,
            None => legacy_digest,
        };
        Ok(ConfirmedFollow {
            submitted: self,
            digest,
            legacy_digest,
        })
    }
}

impl ConfirmedFollow {
    pub(crate) fn reason(&self) -> &str {
        &self.submitted.reason
    }
    pub(crate) fn observation(&self) -> &ReviewedObservation {
        &self.submitted.observation
    }

    pub(crate) fn owner(&self) -> &OwnerBinding {
        &self.submitted.owner
    }

    pub(crate) fn goal(&self) -> Uuid {
        self.submitted.goal
    }

    pub(crate) fn request(&self) -> Uuid {
        self.submitted.request
    }

    pub(crate) fn intent_digest(&self) -> [u8; 32] {
        self.digest
    }

    pub(super) fn intent_for_store(
        &self,
        rows: &PreparedRows<'_>,
    ) -> Result<[u8; 32], PrivateStoreUnavailable> {
        if self.observation().opening().is_some() && !company_shelf::stores_openings(rows)? {
            Ok(self.legacy_digest)
        } else {
            Ok(self.digest)
        }
    }

    pub(crate) fn migration_digest(
        &self,
        namespace: Uuid,
        migration: Uuid,
    ) -> Result<[u8; 32], Unconfirmed> {
        if namespace.is_nil() || migration.is_nil() || migration == self.request() {
            return Err(Unconfirmed);
        }
        binding(
            b"kareero-company-migration-v1",
            (
                self.owner().canonical(),
                id_hex(namespace),
                id_hex(migration),
                id_hex(self.goal()),
                id_hex(self.request()),
                Hex(self.intent_digest()),
            ),
        )
    }

    pub(crate) fn provisioning_digest(
        &self,
        namespace: Uuid,
        migration: Uuid,
        original_migration: [u8; 32],
        provisioning: Uuid,
    ) -> Result<[u8; 32], Unconfirmed> {
        self.owner().provisioning_digest(
            namespace,
            migration,
            original_migration,
            provisioning,
            (self.goal(), self.request(), self.intent_digest()),
        )
    }
}

impl OwnerBinding {
    /// Use the same canonical decision for a submitted intent and a stored
    /// receipt. A discarded duplicate proposal is never reconstructed.
    pub(super) fn provisioning_digest(
        &self,
        namespace: Uuid,
        migration: Uuid,
        original_migration: [u8; 32],
        provisioning: Uuid,
        (goal, request, intent): (Uuid, Uuid, [u8; 32]),
    ) -> Result<[u8; 32], Unconfirmed> {
        if goal.is_nil()
            || request.is_nil()
            || namespace.is_nil()
            || migration.is_nil()
            || migration == request
            || provisioning.is_nil()
            || provisioning == migration
            || provisioning == request
        {
            return Err(Unconfirmed);
        }
        // NeverUsed may have settled on an earlier review. Bind the original
        // attested migration without recomputing it from this newer request.
        binding(
            b"kareero-company-provisioning-v1",
            (
                self.canonical(),
                id_hex(namespace),
                id_hex(migration),
                Hex(original_migration),
                id_hex(provisioning),
                id_hex(goal),
                id_hex(request),
                Hex(intent),
            ),
        )
    }
}
