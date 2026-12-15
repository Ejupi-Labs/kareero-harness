//! Passive file identification. This read creates no inspection or admission state.
use super::{
    ExportReceipt, HistoricalSavedCv, HistoryAnchor, METADATA_LIMIT, Operation, SavedCvEntry,
    read_historical_saved_cv, valid_id, validate_operation,
};
use crate::{
    career_document_db::check_read_snapshot, career_documents::StoredDocument,
    goal_store::GoalStore, goals::Goal, saved_cv_inspection::contract::SavedBinding,
    store_file::StoreFile,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Reference {
    DraftReceipt {
        goal_id: Uuid,
        receipt: Box<ExportReceipt>,
    },
    MaterialReceipt {
        goal_id: Uuid,
        operation: Operation,
        document: StoredDocument,
    },
    History {
        goal_id: Uuid,
        operation: Operation,
        document: StoredDocument,
    },
}

#[derive(Debug, Serialize)]
pub(crate) enum Reason {
    #[serde(rename = "reference_unavailable")]
    Reference,
    #[serde(rename = "workspace_unavailable")]
    Workspace,
    #[serde(rename = "evidence_unavailable")]
    Evidence,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Readback {
    Confirmed { binding: Box<SavedBinding> },
    Unconfirmed { reason: Reason },
}

impl Reference {
    fn parse(input: &Value) -> Result<Self, Reason> {
        // Allow one full draft scope plus its receipt. Stop before decoding an
        // oversized tagged value, including any unexpected nested fields.
        let mut limit = vec![0; 2 * METADATA_LIMIT as usize];
        serde_json::to_writer(limit.as_mut_slice(), input).map_err(|_| Reason::Reference)?;
        let reference = Self::deserialize(input).map_err(|_| Reason::Reference)?;
        // Native UUID parsing accepts alternate spellings and Option accepts a
        // missing key. Only the exact shape emitted by Save or Check is evidence.
        if !valid_id(reference.goal())
            || serde_json::to_value(&reference).map_err(|_| Reason::Reference)? != *input
        {
            return Err(Reason::Reference);
        }
        let operation = match &reference {
            Self::DraftReceipt { goal_id, receipt } => {
                if receipt.binding.scope.context.selection.goal_id != goal_id.to_string() {
                    return Err(Reason::Reference);
                }
                receipt
                    .binding
                    .validate_request(receipt.revision.operation_id)
                    .map_err(|_| Reason::Reference)?;
                &receipt.revision
            }
            Self::MaterialReceipt { operation, .. } | Self::History { operation, .. } => operation,
        };
        validate_operation(operation).map_err(|_| Reason::Reference)?;
        Ok(reference)
    }

    fn goal(&self) -> Uuid {
        match self {
            Self::DraftReceipt { goal_id, .. }
            | Self::MaterialReceipt { goal_id, .. }
            | Self::History { goal_id, .. } => *goal_id,
        }
    }

    fn resolve(&self, root: &Path) -> Result<HistoricalSavedCv, Reason> {
        let anchor;
        let entry = match self {
            Self::DraftReceipt { receipt, .. } => SavedCvEntry::Receipt(receipt),
            Self::MaterialReceipt {
                goal_id,
                operation,
                document,
            }
            | Self::History {
                goal_id,
                operation,
                document,
            } => {
                anchor = HistoryAnchor {
                    goal_id: *goal_id,
                    review: operation.clone(),
                };
                SavedCvEntry::History {
                    anchor: &anchor,
                    document,
                }
            }
        };
        // A missing draft claim cannot establish the route of an earlier Save.
        let saved = read_historical_saved_cv(root, entry).map_err(|_| Reason::Evidence)?;
        let binding = saved.version.binding();
        if !binding.valid() || binding.opportunity.goal_id != self.goal().to_string() {
            return Err(Reason::Evidence);
        }
        Ok(saved)
    }
}

const SOURCES: [(&str, bool); 4] = [
    ("goals.sqlite3", false),
    (crate::campaign_materials::FILE, true),
    (crate::career_documents::FILE, true),
    ("campaigns.sqlite3", true),
];

pub(crate) struct Observation<'a> {
    root: &'a Path,
    reference: Reference,
    sources: Vec<StoreFile>,
    goal: Goal,
    saved: HistoricalSavedCv,
}

fn verify_sources(root: &Path, sources: &[StoreFile]) -> Result<(), Reason> {
    for (file, (leaf, _)) in sources.iter().zip(SOURCES) {
        check_read_snapshot(file, root, leaf).map_err(|_| Reason::Workspace)?;
    }
    Ok(())
}

fn read_goal(root: &Path, reference: &Reference) -> Result<Goal, Reason> {
    GoalStore::new(root).with_draft_goal(&reference.goal().to_string(), Ok, |_| Reason::Workspace)
}

// Parse the bounded request before dispatching storage work. Only this owned
// reference crosses the worker queue, never a copy of the raw invocation.
pub(crate) struct Lookup(Reference);

impl Lookup {
    pub(crate) fn parse(window: &str, input: &Value) -> Result<Self, Reason> {
        if window != "main" {
            return Err(Reason::Workspace);
        }
        Reference::parse(input).map(Self)
    }

    pub(crate) fn read(self, root: &Path) -> Readback {
        match self.observe(root) {
            Ok(observation) => observation.finish(),
            Err(reason) => Readback::Unconfirmed { reason },
        }
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn inspection_observation(self, root: &Path) -> Result<Observation<'_>, Reason> {
        self.observe(root)
    }

    // Retain path witnesses only. No database lock crosses into another store owner.
    pub(super) fn observe(self, root: &Path) -> Result<Observation<'_>, Reason> {
        let reference = self.0;
        let sources = SOURCES
            .into_iter()
            .map(|(leaf, private)| {
                StoreFile::bind(root, leaf, private).map_err(|_| Reason::Workspace)
            })
            .collect::<Result<Vec<_>, _>>()?;
        verify_sources(root, &sources)?;
        let goal = read_goal(root, &reference)?;
        let saved = reference.resolve(root)?;
        Ok(Observation {
            root,
            reference,
            sources,
            goal,
            saved,
        })
    }
}

impl Observation<'_> {
    fn recheck(self) -> Result<SavedBinding, Reason> {
        verify_sources(self.root, &self.sources)?;
        let saved = self.reference.resolve(self.root)?;
        if saved.token != self.saved.token
            || saved.version.binding() != self.saved.version.binding()
            || saved.adoption != self.saved.adoption
        {
            return Err(Reason::Evidence);
        }
        if read_goal(self.root, &self.reference)? != self.goal {
            return Err(Reason::Workspace);
        }
        verify_sources(self.root, &self.sources)?;
        Ok(saved.version.binding().clone())
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn inspection_input(
        &self,
    ) -> crate::saved_cv_inspection::controlled_render::Input<'_> {
        crate::saved_cv_inspection::controlled_render::Input {
            original: &self.saved.version,
            bytes: &self.saved.inspection_input.0,
            review: &self.saved.inspection_input.1,
        }
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn recheck_inspection_source(&self) -> Result<HistoricalSavedCv, Reason> {
        verify_sources(self.root, &self.sources)?;
        let saved = self.reference.resolve(self.root)?;
        if saved.token != self.saved.token
            || saved.version.binding() != self.saved.version.binding()
            || saved.adoption != self.saved.adoption
            || saved.inspection_input != self.saved.inspection_input
        {
            return Err(Reason::Evidence);
        }
        if read_goal(self.root, &self.reference)? != self.goal {
            return Err(Reason::Workspace);
        }
        verify_sources(self.root, &self.sources)?;
        Ok(saved)
    }

    pub(super) fn finish(self) -> Readback {
        match self.recheck() {
            Ok(binding) => Readback::Confirmed {
                binding: Box::new(binding),
            },
            Err(reason) => Readback::Unconfirmed { reason },
        }
    }
}
