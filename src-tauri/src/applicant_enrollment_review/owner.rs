//! A person can review a proposed separate applicant in the main window. The
//! proposal owns no enrollment, selected applicant, writing root or first-use grant.
use crate::applicant_enrollment_commands::NamedEnrollmentResult;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[cfg(target_os = "linux")]
use crate::applicant_enrollment_bootstrap::linux::anchor::{FirstUseAnchor, ReviewWorkspace};
#[cfg(target_os = "linux")]
pub(crate) use consent::{FreshWritingSetup, NamedRegistryPreparation};
#[cfg(target_os = "linux")]
pub(super) use writing::WritingVisit;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    predecessor: Uuid,
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ReviewAction {
    ReadGeneration,
    ReviewDistinctNew {
        request: Request,
    },
    ReviewNamedNew {
        request: Request,
        #[serde(rename = "displayName")]
        display_name: String,
    },
    ReviewNamedNewForWriting {
        request: Request,
        #[serde(rename = "displayName")]
        display_name: String,
    },
    Withdraw {
        request: Request,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplicantReviewPresentation {
    pub(crate) review_id: Uuid,
    pub(crate) display_name: String,
    pub(crate) workspace_code: String,
}

#[cfg(target_os = "linux")]
impl ApplicantReviewPresentation {
    fn new(display_name: String) -> Self {
        let review_id = Uuid::new_v4();
        Self {
            review_id,
            display_name,
            workspace_code: Self::workspace_code(review_id),
        }
    }

    fn workspace_code(review_id: Uuid) -> String {
        let code = review_id.simple().to_string();
        format!("{}-{}", &code[..6], &code[6..12])
    }

    pub(crate) fn from_original(
        review_id: Uuid,
        display_name: String,
        workspace_code: String,
    ) -> Option<Self> {
        (!review_id.is_nil()
            && review_display_name(&display_name) == Some(display_name.as_str())
            && workspace_code == Self::workspace_code(review_id))
        .then_some(Self {
            review_id,
            display_name,
            workspace_code,
        })
    }

    pub(crate) fn original_intent(
        &self,
        reviewed: &crate::applicant_enrollment_bootstrap::linux::ReviewedPreparation,
        principal: u32,
        workspace: &crate::applicant_enrollment_bootstrap::linux::ObjectWitness,
    ) -> Option<[u8; 32]> {
        consent::frozen_intent(reviewed, principal, workspace, Some(self))
    }
}

fn review_display_name(value: &str) -> Option<&str> {
    if value.len() > 400 || value.chars().any(|character| {
        character.is_control()
            || matches!(character, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return None;
    }
    let name = value.trim();
    let recognizable = name.chars().any(|character| {
        character.is_alphanumeric()
            && !matches!(character, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
    });
    (recognizable && name.chars().count() <= 100).then_some(name)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum ReviewStatus {
    Generation {
        generation: Uuid,
    },
    #[cfg(target_os = "linux")]
    Proposed {
        operation: Uuid,
        generation: Uuid,
    },
    #[cfg(target_os = "linux")]
    NamedProposal {
        presentation: ApplicantReviewPresentation,
    },
    Unavailable,
    Withdrawn,
}

struct Proposal {
    request: Request,
    #[cfg(target_os = "linux")]
    operation: Uuid,
    #[cfg(target_os = "linux")]
    presentation: Option<ApplicantReviewPresentation>,
    #[cfg(target_os = "linux")]
    writing_requested: bool,
    #[cfg(target_os = "linux")]
    workspace: ReviewWorkspace,
    #[cfg(target_os = "linux")]
    intent: consent::SeparateApplicantIntent,
    #[cfg(target_os = "linux")]
    control: Option<(std::path::PathBuf, FirstUseAnchor)>,
}

struct CurrentReview {
    generation: Uuid,
    proposal: Option<Arc<Proposal>>,
    #[cfg(target_os = "linux")]
    attempt: Option<Arc<Proposal>>,
    #[cfg(target_os = "linux")]
    returning: Option<returning::ReturnFlow>,
    #[cfg(target_os = "linux")]
    writing: writing::WritingVisits,
}

#[derive(Clone)]
pub(crate) struct ApplicantSetupReviews(Arc<Mutex<CurrentReview>>);

impl Default for ApplicantSetupReviews {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(CurrentReview {
            generation: Uuid::new_v4(),
            proposal: None,
            #[cfg(target_os = "linux")]
            attempt: None,
            #[cfg(target_os = "linux")]
            returning: None,
            #[cfg(target_os = "linux")]
            writing: writing::WritingVisits::default(),
        })))
    }
}

impl ApplicantSetupReviews {
    #[cfg(all(target_os = "linux", test))]
    pub(crate) fn review(&self, action: ReviewAction, workspace: Option<&Path>) -> ReviewStatus {
        self.review_for_window(action, workspace, None)
    }

    pub(crate) fn review_for_window(
        &self,
        action: ReviewAction,
        workspace: Option<&Path>,
        config: Option<&Path>,
    ) -> ReviewStatus {
        let Ok(mut current) = self.0.lock() else {
            return ReviewStatus::Unavailable;
        };
        current.handle_with_config(action, workspace, config)
    }
    pub(crate) fn page_replaced(&self) {
        if let Ok(mut current) = self.0.lock() {
            current.retire();
            #[cfg(target_os = "linux")]
            {
                current.attempt = None;
                current.returning = None;
                current.writing.replace_document();
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl ApplicantSetupReviews {
    pub(crate) fn admit_return(
        &self,
        _: crate::applicant_enrollment_commands::NamedCheckTarget,
    ) -> Option<Uuid> {
        None
    }

    pub(crate) fn returning_admitted(&self, _: &Path, _: &Path, _: Uuid) -> NamedEnrollmentResult {
        NamedEnrollmentResult::Held
    }

    pub(crate) fn first_use_status(&self, _: &Path, _: &Path) -> NamedEnrollmentResult {
        NamedEnrollmentResult::Held
    }

    pub(crate) fn confirm_named(&self, _: &Path, _: &Path, _: Uuid) -> NamedEnrollmentResult {
        NamedEnrollmentResult::Held
    }

    pub(crate) fn confirm_named_with_writing(
        &self,
        _: &Path,
        _: &Path,
        _: Uuid,
    ) -> (NamedEnrollmentResult, Option<bool>) {
        (NamedEnrollmentResult::Held, None)
    }

    pub(crate) fn check_named(&self, _: &Path, _: &Path, _: Uuid) -> NamedEnrollmentResult {
        NamedEnrollmentResult::Held
    }
}

impl CurrentReview {
    fn retire(&mut self) {
        if let Some(previous) = self.proposal.take() {
            #[cfg(target_os = "linux")]
            previous.intent.withdraw();
            #[cfg(not(target_os = "linux"))]
            let _ = previous;
        }
        self.generation = Uuid::new_v4();
    }
    #[cfg(test)]
    fn handle(&mut self, action: ReviewAction, workspace: Option<&Path>) -> ReviewStatus {
        self.handle_with_config(action, workspace, None)
    }

    fn handle_with_config(
        &mut self,
        action: ReviewAction,
        workspace: Option<&Path>,
        config: Option<&Path>,
    ) -> ReviewStatus {
        let (request, display_name, writing_requested) = match &action {
            ReviewAction::ReadGeneration => {
                return ReviewStatus::Generation {
                    generation: self.generation,
                };
            }
            ReviewAction::ReviewDistinctNew { request } | ReviewAction::Withdraw { request } => {
                (*request, None, false)
            }
            ReviewAction::ReviewNamedNew {
                request,
                display_name,
            }
            | ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name,
            } => {
                let Some(name) = review_display_name(display_name) else {
                    return ReviewStatus::Unavailable;
                };
                (
                    *request,
                    Some(name),
                    matches!(&action, ReviewAction::ReviewNamedNewForWriting { .. }),
                )
            }
        };
        if request.request_id.is_nil() || request.predecessor.is_nil() {
            return ReviewStatus::Unavailable;
        }
        let original = self.proposal.as_ref().is_some_and(|p| p.request == request);
        if matches!(action, ReviewAction::Withdraw { .. }) {
            // Withdrawal can arrive before the first review or after it. An
            // older request cannot retire a different, subsequently opened view.
            if original || self.generation == request.predecessor {
                self.retire();
            }
            return ReviewStatus::Withdrawn;
        }
        if !original && self.generation != request.predecessor {
            return ReviewStatus::Unavailable;
        }
        #[cfg(target_os = "linux")]
        {
            self.release_unwritten_attempt();
            if self.attempt.is_some() {
                return ReviewStatus::Unavailable;
            }
            if original {
                let p = self.proposal.as_ref().expect("matched current proposal");
                if p.writing_requested != writing_requested {
                    return ReviewStatus::Unavailable;
                }
                if !workspace.is_some_and(|location| p.workspace.is_current(location)) {
                    self.retire();
                    return ReviewStatus::Unavailable;
                }
                if p.presentation
                    .as_ref()
                    .map(|value| value.display_name.as_str())
                    != display_name
                {
                    return ReviewStatus::Unavailable;
                }
                if p.control
                    .as_ref()
                    .is_some_and(|(_, anchor)| !anchor.available())
                {
                    self.retire();
                    return ReviewStatus::Unavailable;
                }
                return p.status(self.generation);
            }
            self.retire();
            let Some(workspace) =
                workspace.and_then(|location| ReviewWorkspace::open(location).ok())
            else {
                return ReviewStatus::Unavailable;
            };
            let control = if let Some(config) = config.filter(|_| display_name.is_some()) {
                let Ok(anchor) = FirstUseAnchor::open(config, &workspace) else {
                    return ReviewStatus::Unavailable;
                };
                Some((config.to_owned(), anchor))
            } else {
                None
            };
            let operation = Uuid::new_v4();
            let presentation =
                display_name.map(|name| ApplicantReviewPresentation::new(name.into()));
            let Some(intent) = consent::SeparateApplicantIntent::new(
                operation,
                self.generation,
                &workspace,
                presentation.as_ref(),
            ) else {
                return ReviewStatus::Unavailable;
            };
            if !workspace.original_route_is_current() {
                return ReviewStatus::Unavailable;
            }
            let proposal = Proposal {
                intent,
                request,
                operation,
                presentation,
                writing_requested,
                workspace,
                control,
            };
            let status = proposal.status(self.generation);
            self.proposal = Some(Arc::new(proposal));
            status
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (workspace, config, display_name, writing_requested);
            self.retire();
            ReviewStatus::Unavailable
        }
    }
}

#[cfg(target_os = "linux")]
impl Proposal {
    fn status(&self, generation: Uuid) -> ReviewStatus {
        match &self.presentation {
            Some(presentation) => ReviewStatus::NamedProposal {
                presentation: presentation.clone(),
            },
            None => ReviewStatus::Proposed {
                operation: self.operation,
                generation,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn withdrawn_review_generation_cannot_open_another_proposal_or_retire_its_successor() {
        let reviews = ApplicantSetupReviews::default();
        let mut current = reviews.0.lock().unwrap();
        let original = Request {
            predecessor: current.generation,
            request_id: Uuid::new_v4(),
        };
        assert_eq!(
            current.handle(ReviewAction::ReadGeneration, None),
            ReviewStatus::Generation {
                generation: original.predecessor
            }
        );
        assert_eq!(
            current.handle(ReviewAction::Withdraw { request: original }, None),
            ReviewStatus::Withdrawn
        );
        let later_generation = current.generation;
        assert_ne!(original.predecessor, later_generation);
        assert_eq!(
            current.handle(ReviewAction::ReviewDistinctNew { request: original }, None),
            ReviewStatus::Unavailable
        );
        assert_eq!(
            current.handle(ReviewAction::Withdraw { request: original }, None),
            ReviewStatus::Withdrawn
        );
        assert_eq!(later_generation, current.generation);
        drop(current);
        reviews.page_replaced();
        assert_ne!(reviews.0.lock().unwrap().generation, later_generation);
    }

    #[test]
    fn applicant_review_accepts_only_opaque_navigation_input() {
        let request = serde_json::json!({"predecessor":Uuid::new_v4(),"requestId":Uuid::new_v4()});
        for (field, value) in [
            ("applicantId", serde_json::json!(Uuid::new_v4())),
            ("workspace", serde_json::json!("selected")),
            ("active", serde_json::json!(true)),
        ] {
            let mut foreign = request.clone();
            foreign[field] = value;
            assert!(
                serde_json::from_value::<ReviewAction>(
                    serde_json::json!({"action":"review_distinct_new","request":foreign})
                )
                .is_err()
            );
        }
        assert!(
            serde_json::from_value::<ReviewAction>(
                serde_json::json!({"action":"review_distinct_new","request":request})
            )
            .is_ok()
        );
    }

    #[test]
    fn named_writing_review_accepts_only_the_named_review_fields() {
        let input = serde_json::json!({
            "action": "review_named_new_for_writing",
            "request": {"predecessor": Uuid::new_v4(), "requestId": Uuid::new_v4()},
            "displayName": "Synthetic applicant",
        });
        assert!(serde_json::from_value::<ReviewAction>(input.clone()).is_ok());
        for field in [
            "workspace",
            "profile",
            "applicantId",
            "permission",
            "writingPrepared",
        ] {
            let mut foreign = input.clone();
            foreign[field] = serde_json::json!(true);
            assert!(serde_json::from_value::<ReviewAction>(foreign).is_err());
            let mut foreign_request = input.clone();
            foreign_request["request"][field] = serde_json::json!(true);
            assert!(serde_json::from_value::<ReviewAction>(foreign_request).is_err());
        }
        let mut missing = input;
        missing.as_object_mut().unwrap().remove("displayName");
        assert!(serde_json::from_value::<ReviewAction>(missing).is_err());
    }

    #[test]
    fn named_review_validates_the_label_before_retiring_the_current_view() {
        let reviews = ApplicantSetupReviews::default();
        let mut current = reviews.0.lock().unwrap();
        let request = Request {
            predecessor: current.generation,
            request_id: Uuid::new_v4(),
        };
        for invalid in [
            "   ".into(),
            "\u{200b}".into(),
            " \u{200c}\u{fe0f}\u{3164} ".into(),
            "One\nTwo".into(),
            "Name\u{202e}Cue".into(),
            "é".repeat(101),
        ] {
            assert_eq!(
                current.handle(
                    ReviewAction::ReviewNamedNew {
                        request,
                        display_name: invalid
                    },
                    None
                ),
                ReviewStatus::Unavailable
            );
            assert_eq!(current.generation, request.predecessor);
            assert!(current.proposal.is_none());
        }
        assert_eq!(
            review_display_name("  Amélie Sàndor  "),
            Some("Amélie Sàndor")
        );
        assert_eq!(review_display_name("نور"), Some("نور"));
        assert_eq!(
            review_display_name("نور\u{200c}محمد"),
            Some("نور\u{200c}محمد")
        );
        assert_eq!(review_display_name("小川"), Some("小川"));
        let supplied_cue = serde_json::json!({
            "action": "review_named_new",
            "request": {"predecessor": request.predecessor, "requestId": request.request_id},
            "displayName": "Amélie Sàndor",
            "workspaceCode": "a copied code",
        });
        assert!(serde_json::from_value::<ReviewAction>(supplied_cue).is_err());
    }
}

#[cfg(target_os = "linux")]
mod consent;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use consent::local_letter_test_owner;
#[cfg(target_os = "linux")]
mod returning;
#[cfg(target_os = "linux")]
mod writing;
