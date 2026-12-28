//! Passive file identification and comparison with the retained review.

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
#[path = "saved_binding/required_passages.rs"]
pub(crate) mod required_passages;
use super::{
    ExportReceipt, HistoricalSavedCv, HistoryAnchor, METADATA_LIMIT, Operation, SavedCvEntry,
    historical_file::read_saved_cv, read_historical_saved_cv, valid_id, validate_operation,
};
use crate::{
    career_document_db::check_read_snapshot,
    career_documents::StoredDocument,
    goal_store::GoalStore,
    goals::Goal,
    saved_cv_inspection::{
        contract::SavedBinding,
        plain_content::{self, ContentError, Provenance, Style, TextIssue},
    },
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

const RESPONSE_LIMIT: usize = 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ComparisonReason {
    UnsupportedDocument,
    #[serde(untagged)]
    Unavailable(Reason),
}

#[derive(Serialize)]
pub(crate) struct ComparedParagraph {
    style: Style,
    text: String,
    source: Provenance,
    equivalent: bool,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Comparison {
    Matches {
        binding: Box<SavedBinding>,
        paragraphs: Vec<ComparedParagraph>,
    },
    Different {
        binding: Box<SavedBinding>,
        issue: TextIssue,
        paragraph: usize,
    },
    Unavailable {
        reason: ComparisonReason,
    },
}

impl Comparison {
    pub(crate) fn unavailable(reason: Reason) -> Self {
        Self::Unavailable {
            reason: ComparisonReason::Unavailable(reason),
        }
    }

    fn bounded(self) -> Self {
        let mut output = vec![0; RESPONSE_LIMIT];
        if serde_json::to_writer(output.as_mut_slice(), &self).is_err() {
            return Self::unavailable(Reason::Evidence);
        }
        self
    }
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

    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    fn with_original_entry<T>(&self, action: impl FnOnce(SavedCvEntry<'_>) -> T) -> T {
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
        action(entry)
    }

    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    fn original(
        &self,
        owner: &crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner<'_>,
    ) -> Result<HistoricalSavedCv, Reason> {
        let saved = self
            .with_original_entry(|entry| super::original_export::verify(owner, entry))
            .map_err(|_| Reason::Evidence)?;
        if saved.version.binding().opportunity.goal_id != self.goal().to_string() {
            return Err(Reason::Evidence);
        }
        Ok(saved)
    }

    fn resolve(&self, root: &Path, include_content: bool) -> Result<HistoricalSavedCv, Reason> {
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
        let saved = if include_content {
            read_saved_cv(root, entry, true)
        } else {
            read_historical_saved_cv(root, entry)
        }
        .map_err(|_| Reason::Evidence)?;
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

    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    pub(crate) fn goal_id(&self) -> Uuid {
        self.0.goal()
    }
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    pub(crate) fn reference_identity(&self) -> Result<String, Reason> {
        serde_json::to_vec(&self.0)
            .map(|bytes| crate::saved_cv_inspection::contract::sha256(&bytes))
            .map_err(|_| Reason::Reference)
    }

    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    pub(crate) fn observe_original(
        &self,
        owner: &crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner<'_>,
    ) -> Result<OriginalObservation, Reason> {
        use std::{
            fs::OpenOptions,
            os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
        };
        let root = owner.workspace();
        let sources = SOURCES
            .into_iter()
            .map(|(leaf, private)| {
                let witness =
                    StoreFile::bind(root, leaf, private).map_err(|_| Reason::Workspace)?;
                let original = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                    .open(format!(
                        "/proc/self/fd/{}/{leaf}",
                        owner.directory().as_raw_fd()
                    ))
                    .map_err(|_| Reason::Workspace)?;
                if !witness
                    .matches_handle(&original)
                    .map_err(|_| Reason::Workspace)?
                {
                    return Err(Reason::Workspace);
                }
                owner
                    .observe_materials_original(&original, false)
                    .map_err(|_| Reason::Workspace)?;
                Ok(witness)
            })
            .collect::<Result<Vec<_>, _>>()?;
        verify_sources(root, &sources)?;
        let goal = read_goal(root, &self.0)?;
        let saved = self.0.original(owner)?;
        verify_sources(root, &sources)?;
        Ok(OriginalObservation {
            reference: serde_json::to_value(&self.0).map_err(|_| Reason::Reference)?,
            sources,
            goal,
            saved,
        })
    }

    pub(crate) fn read(self, root: &Path) -> Readback {
        match self.observe(root) {
            Ok(observation) => observation.finish(),
            Err(reason) => Readback::Unconfirmed { reason },
        }
    }

    pub(crate) fn compare(self, root: &Path) -> Comparison {
        match self.observe_content(root) {
            Ok(observation) => observation.finish_comparison(),
            Err(reason) => Comparison::unavailable(reason),
        }
    }

    pub(super) fn observe_content(self, root: &Path) -> Result<Observation<'_>, Reason> {
        self.observe_saved_file(root, true)
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn inspection_observation(self, root: &Path) -> Result<Observation<'_>, Reason> {
        self.observe_content(root)
    }

    pub(super) fn observe(self, root: &Path) -> Result<Observation<'_>, Reason> {
        self.observe_saved_file(root, false)
    }

    // Retain path witnesses only. No database lock crosses into another store owner.
    fn observe_saved_file(
        self,
        root: &Path,
        include_content: bool,
    ) -> Result<Observation<'_>, Reason> {
        let reference = self.0;
        let sources = SOURCES
            .into_iter()
            .map(|(leaf, private)| {
                StoreFile::bind(root, leaf, private).map_err(|_| Reason::Workspace)
            })
            .collect::<Result<Vec<_>, _>>()?;
        verify_sources(root, &sources)?;
        let goal = read_goal(root, &reference)?;
        let saved = reference.resolve(root, include_content)?;
        Ok(Observation {
            root,
            reference,
            sources,
            goal,
            saved,
        })
    }
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) struct OriginalObservation {
    reference: Value,
    sources: Vec<StoreFile>,
    goal: Goal,
    saved: HistoricalSavedCv,
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
impl OriginalObservation {
    pub(crate) fn version(&self) -> &crate::saved_cv_inspection::contract::VerifiedSavedVersion {
        &self.saved.version
    }

    #[cfg(all(test, target_arch = "aarch64"))]
    pub(crate) fn controlled_input(
        &self,
    ) -> Option<crate::saved_cv_inspection::controlled_render::Input<'_>> {
        self.installed_input()
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn installed_input(
        &self,
    ) -> Option<crate::saved_cv_inspection::controlled_render::Input<'_>> {
        let content = self.saved.content.as_ref()?;
        Some(crate::saved_cv_inspection::controlled_render::Input {
            original: &self.saved.version,
            bytes: &content.bytes,
            review: &content.review,
        })
    }

    pub(crate) fn physical_current(
        &self,
        owner: &crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner<'_>,
    ) -> Result<(), Reason> {
        owner.recheck().map_err(|_| Reason::Workspace)?;
        verify_sources(owner.workspace(), &self.sources)
    }

    /// Re-open the complete original before custody. Only the exact retained
    /// Materials claim and physical witnesses survive into the reservation.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn prepare_first_reservation(
        &self,
        owner: &crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner<'_>,
    ) -> Result<super::original_export::reservation_guard::FirstReservationProof, Reason> {
        use super::original_export::reservation_guard::FirstReservationProof;
        let reference = Reference::parse(&self.reference)?;
        let root = owner.workspace();
        self.physical_current(owner)?;
        let (proof, saved) = reference
            .with_original_entry(|entry| FirstReservationProof::open(owner, entry))
            .map_err(|_| Reason::Evidence)?;
        if saved.version.binding() != self.saved.version.binding()
            || saved.token != self.saved.token
            || saved.adoption != self.saved.adoption
            || saved.content != self.saved.content
            || read_goal(root, &reference)? != self.goal
        {
            return Err(Reason::Evidence);
        }
        self.physical_current(owner)?;
        Ok(proof)
    }

    pub(crate) fn recheck(
        &self,
        owner: &crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner<'_>,
    ) -> Result<(), Reason> {
        let reference = Reference::parse(&self.reference)?;
        let root = owner.workspace();
        verify_sources(root, &self.sources)?;
        let saved = reference.original(owner)?;
        if saved.token != self.saved.token
            || saved.version.binding() != self.saved.version.binding()
            || saved.adoption != self.saved.adoption
            || saved.content != self.saved.content
            || read_goal(root, &reference)? != self.goal
        {
            return Err(Reason::Evidence);
        }
        verify_sources(root, &self.sources)
    }
}

impl Observation<'_> {
    fn recheck(&self) -> Result<HistoricalSavedCv, Reason> {
        verify_sources(self.root, &self.sources)?;
        let saved = self
            .reference
            .resolve(self.root, self.saved.content.is_some())?;
        if saved.token != self.saved.token
            || saved.version.binding() != self.saved.version.binding()
            || saved.adoption != self.saved.adoption
            || saved.content != self.saved.content
        {
            return Err(Reason::Evidence);
        }
        if read_goal(self.root, &self.reference)? != self.goal {
            return Err(Reason::Workspace);
        }
        verify_sources(self.root, &self.sources)?;
        Ok(saved)
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn inspection_input(
        &self,
    ) -> crate::saved_cv_inspection::controlled_render::Input<'_> {
        let content = self
            .saved
            .content
            .as_ref()
            .expect("inspection retains document content");
        crate::saved_cv_inspection::controlled_render::Input {
            original: &self.saved.version,
            bytes: &content.bytes,
            review: &content.review,
        }
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    pub(crate) fn recheck_inspection_source(&self) -> Result<HistoricalSavedCv, Reason> {
        self.recheck()
    }

    pub(super) fn finish_comparison(self) -> Comparison {
        let Some(content) = &self.saved.content else {
            return Comparison::unavailable(Reason::Evidence);
        };
        let compared = plain_content::compare(&self.saved.version, &content.bytes, &content.review);
        let matches = compared.map(|paragraphs| {
            paragraphs
                .into_iter()
                .zip(content.review.paragraphs())
                .map(|(actual, (source, expected))| ComparedParagraph {
                    style: actual.style,
                    equivalent: actual.text != expected.text,
                    text: actual.text,
                    source: source.clone(),
                })
                .collect()
        });
        let saved = match self.recheck() {
            Ok(saved) => saved,
            Err(reason) => return Comparison::unavailable(reason),
        };
        let binding = || Box::new(saved.version.binding().clone());
        let reply = match matches {
            Ok(paragraphs) => Comparison::Matches {
                binding: binding(),
                paragraphs,
            },
            Err(ContentError::Different { issue, index }) => Comparison::Different {
                binding: binding(),
                issue,
                paragraph: index + 1,
            },
            Err(ContentError::UnsupportedDocument) => Comparison::Unavailable {
                reason: ComparisonReason::UnsupportedDocument,
            },
            Err(ContentError::BindingUnconfirmed | ContentError::UnreadableDocument) => {
                Comparison::unavailable(Reason::Evidence)
            }
        };
        reply.bounded()
    }

    pub(super) fn finish(self) -> Readback {
        match self.recheck() {
            Ok(saved) => Readback::Confirmed {
                binding: Box::new(saved.version.binding().clone()),
            },
            Err(reason) => Readback::Unconfirmed { reason },
        }
    }
}
