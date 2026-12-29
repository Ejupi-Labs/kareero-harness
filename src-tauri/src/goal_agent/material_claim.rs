use super::types::{AgentError, Result};
use crate::{
    campaign_materials::{self, Origin},
    career_documents::{DocumentOrigin, VerifiedMember},
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
};
use std::{cell::Cell, path::Path};

#[derive(Default)]
pub(super) struct MaterialClaim {
    expected: Option<Vec<ProfileFact>>,
}

impl MaterialClaim {
    pub(super) fn from_files(root: &Path, files: &[VerifiedMember]) -> Result<Self> {
        let mut result = Self::default();
        for file in files {
            let DocumentOrigin::Generated {
                review_operation,
                review_digest,
            } = &file.origin
            else {
                continue;
            };
            // Nothing here has the applicant a personal letter is verified
            // with, so name it and leave it unsent.
            let personal = uuid::Uuid::parse_str(review_operation).is_ok_and(|operation_id| {
                campaign_materials::prepared_letter::is_personal_letter(
                    root,
                    &campaign_materials::Operation {
                        operation_id,
                        review_digest: review_digest.clone(),
                    },
                )
                .unwrap_or(false)
            });
            if personal {
                return Err(AgentError::personal_letter(&file.member.file_version_id));
            }
            let Origin::Generated { review } = campaign_materials::document_origin(
                root,
                &file.member.file_version_id,
                &file.member.content_digest,
            )
            .map_err(|_| AgentError::new("stale_packet"))?
            else {
                return Err(AgentError::new("stale_packet"));
            };
            if review.operation.operation_id.to_string() != *review_operation
                || review.operation.review_digest != *review_digest
            {
                return Err(AgentError::new("stale_packet"));
            }
            result
                .expected
                .get_or_insert_with(Vec::new)
                .extend(review.draft.facts);
        }
        Ok(result)
    }

    /// The application transaction is already reserved. Hold the fact snapshot
    /// through its commit. The callback only commits the local application DB.
    pub(super) fn commit(self, root: &Path, persist: impl FnOnce() -> Result<()>) -> Result<()> {
        let Some(expected) = self.expected else {
            return persist();
        };
        let committing = Cell::new(false);
        ProfileFactStore::new(root).with_stable_facts(
            |current| {
                if expected.iter().any(|reviewed| !current.contains(reviewed)) {
                    return Err(AgentError::new("stale_packet"));
                }
                committing.set(true);
                persist()
            },
            |_| {
                AgentError::new(if committing.get() {
                    "write_outcome_unknown"
                } else {
                    "store_unavailable"
                })
            },
        )
    }
}

#[cfg(test)]
mod tests;
