use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{ObjectWitness, company_lifecycle::ShelfAttestation},
    goal_store::GoalStore,
    goals::CreateGoalInput,
};
use provider_connections::company_source::{CompanyIdentityProof, CompanyObservation};
use std::{
    fs::File,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const URL: &str = "https://alder.example/works";
const REASON: &str = "  Vorrei conoscere l’officina.  ";

fn owner() -> OwnerBinding {
    OwnerBinding {
        applicant: Uuid::new_v4(),
        enrollment: Uuid::new_v4(),
        selection: Uuid::new_v4(),
        enrollment_operation: Uuid::new_v4(),
        original_control_digest: [1; 32],
        settlement_digest: [2; 32],
        registry_scope: [3; 32],
        writing_child: Uuid::new_v4(),
    }
}

fn observation() -> CompanyObservation {
    CompanyObservation {
        source_url: URL.into(),
        final_url: URL.into(),
        publisher: "Alder Works".into(),
        observed_at: 1_700_000_000,
        publisher_date: None,
        excerpt: "An official view of the workshop.".into(),
        source_body_digest: [17; 32],
        source_proof: CompanyIdentityProof {
            version: 1,
            name: "Alder Works".into(),
            official_domain: "alder.example".into(),
            qualifier: None,
            publisher: "Alder Works".into(),
            source_authority: URL.into(),
            jurisdiction: None,
            organization_identifier: None,
            corroboration: "Alder Works official company information".into(),
        },
        channel: None,
    }
}

#[test]
fn the_approved_page_stays_with_its_own_job_without_exposing_a_second_source() {
    const JOB: &str = "https://alder.example/teams/rail/jobs/engineer";
    let page = br##"<html><head><script type="application/ld+json">
    {"@context":"https://schema.org","@graph":[
      {"@context":"https://schema.org","@type":"Organization","name":"Alder Works",
       "@id":"https://alder.example/teams/rail#organization","url":"https://alder.example/teams/rail",
       "identifier":{"@type":"PropertyValue","propertyID":"Trade register","value":"Synthetic 47"}},
      {"@type":"JobPosting","title":"Rail engineer",
       "hiringOrganization":{"@id":"https://alder.example/teams/rail#organization"},
       "mainEntityOfPage":"https://alder.example/teams/rail/jobs/engineer",
       "url":"https://boards.greenhouse.io/alder/jobs/41"},
      {"@type":"WebPage","url":"https://alder.example/teams/rail/jobs/engineer","datePublished":"2026-03-01"}
    ]}</script></head><body><main><h1>Alder Works</h1><p>Open position.</p></main></body></html>"##;
    let read = || company_source::observed_opening(page, JOB, 1_800_000_000).unwrap();
    let (observed, job) = read();
    assert!(job.is_some());
    let ordinary = ReviewedObservation::from_source(observed.clone()).unwrap();
    let public = serde_json::to_value(CompanySourcePreview::from(observed.clone())).unwrap();
    let (retained, preview) = review_selected_page((observed.clone(), job)).unwrap();
    let controlled = cfg!(feature = "verified-employer-openings");
    assert_eq!(retained.opening().is_some(), controlled);
    assert_eq!(retained != ordinary, controlled);
    assert_eq!(serde_json::to_value(&preview).unwrap(), public);
    assert!(!public.to_string().contains("greenhouse.io"));
    let (plain, preview) = review_selected_page((observed, None)).unwrap();
    assert!(plain == ordinary);
    assert_eq!(serde_json::to_value(preview).unwrap(), public);
    let (mut replaced, job) = read();
    replaced.source_body_digest[0] ^= 1;
    assert!(review_selected_page((replaced, job)).is_err());
    if controlled {
        println!("KAREERO_COMPANY_WRITE_CHECK verified-opening=1 private=1");
    }
}

#[test]
fn not_saved_is_certain_only_for_a_lapsed_review_which_cannot_have_written() {
    let now = Instant::now();
    let late = now + REVIEW_LIFETIME;
    let mut visit = CompanyVisit::default();
    let owner = owner();
    let goal = Uuid::new_v4();
    let token = visit.begin(now).unwrap();
    visit
        .publish(
            token,
            now,
            owner.clone(),
            goal,
            ReviewedObservation::from_source(observation()).unwrap(),
        )
        .unwrap();
    assert!(!visit.lapsed_without_writing(token, now));
    assert!(visit.lapsed_without_writing(token, late));
    assert!(!visit.lapsed_without_writing(Uuid::new_v4(), late));
    assert!(visit.consume(token, late, &owner, goal, REASON).is_err());
    assert!(visit.lapsed_without_writing(token, late));

    visit.consume(token, now, &owner, goal, REASON).unwrap();
    for (disposition, certain) in [
        (AttemptDisposition::Running, false),
        (AttemptDisposition::Uncertain, false),
        (AttemptDisposition::Stopped, true),
    ] {
        visit.record_mut(token).unwrap().disposition = disposition;
        assert!(!visit.lapsed_without_writing(token, now));
        assert!(visit.lapsed_without_writing(token, late) == certain);
    }
}

#[test]
fn the_exact_review_consumes_once_and_response_loss_cannot_write_again() {
    let now = Instant::now();
    let mut visit = CompanyVisit::default();
    let owner = owner();
    let goal = Uuid::new_v4();
    let token = visit.begin(now).unwrap();
    visit
        .publish(
            token,
            now,
            owner.clone(),
            goal,
            ReviewedObservation::from_source(observation()).unwrap(),
        )
        .unwrap();

    assert!(visit.consume(token, now, &owner, goal, "\0").is_err());
    assert!(
        visit
            .consume(token, now, &owner, Uuid::new_v4(), REASON)
            .is_err()
    );
    let Submission::New(first) = visit.consume(token, now, &owner, goal, REASON).unwrap() else {
        panic!("one new consent");
    };
    assert!(!first.request().is_nil());
    assert_eq!(first.reason(), REASON);
    assert!(visit.begin(now).is_err());
    assert!(
        visit
            .consume(token, now, &owner, goal, REASON.trim())
            .is_err()
    );
    let Submission::Existing(original) = visit.consume(token, now, &owner, goal, REASON).unwrap()
    else {
        panic!("replay must be passive");
    };
    assert!(Arc::ptr_eq(&first, &original));
    assert!(Arc::ptr_eq(&first, &visit.submitted(token).unwrap()));
    assert!(visit.submitted(Uuid::new_v4()).is_err());

    let receipt = follow::FollowReceipt {
        request: first.request(),
        goal,
        company: Uuid::new_v4(),
        association: Uuid::new_v4(),
        observation: Uuid::new_v4(),
        outcome: follow::FollowOutcome::AlreadyFollowed,
    };
    visit.settle(token, &first, receipt).unwrap();
    // Two new agreeing reads cannot replace an outcome this visit
    // already witnessed, even for an otherwise identical proposal.
    for replacement in [
        follow::FollowReceipt {
            outcome: follow::FollowOutcome::Saved,
            ..receipt
        },
        follow::FollowReceipt {
            observation: Uuid::new_v4(),
            ..receipt
        },
        follow::FollowReceipt {
            association: Uuid::new_v4(),
            ..receipt
        },
        follow::FollowReceipt {
            company: Uuid::new_v4(),
            ..receipt
        },
        follow::FollowReceipt {
            goal: Uuid::new_v4(),
            ..receipt
        },
        follow::FollowReceipt {
            request: Uuid::new_v4(),
            ..receipt
        },
    ] {
        assert!(visit.settle(token, &first, replacement).is_err());
    }
    visit.settle(token, &first, receipt).unwrap();
    let later = visit.begin(now).unwrap();
    assert_ne!(later, token);
    assert!(visit.submitted(token).is_err());
}

#[test]
fn expiry_replacement_and_url_edit_retire_only_the_current_review() {
    let now = Instant::now();
    let mut visit = CompanyVisit::default();
    let owner = owner();
    let goal = Uuid::new_v4();
    let first = visit.begin(now).unwrap();
    let current = visit.begin(now).unwrap();
    let data = ReviewedObservation::from_source(observation()).unwrap();
    assert!(
        visit
            .publish(first, now, owner.clone(), goal, data.clone())
            .is_err()
    );
    assert!(visit.retire_review(first).is_err());
    visit
        .publish(current, now, owner.clone(), goal, data.clone())
        .unwrap();
    assert!(
        visit
            .consume(current, now + REVIEW_LIFETIME, &owner, goal, REASON)
            .is_err()
    );
    let edited = visit.begin(now).unwrap();
    visit.retire_review(edited).unwrap();
    assert!(visit.publish(edited, now, owner, goal, data).is_err());
}

struct CurrentOwner(AtomicBool);
impl ApplicantContinuity for CurrentOwner {
    fn current(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

struct TestOwner {
    profile: File,
    original: File,
    original_path: std::path::PathBuf,
    witness: ObjectWitness,
    binding: OwnerBinding,
    continuity: Arc<CurrentOwner>,
}

struct CompanySelection<'a> {
    owner: &'a TestOwner,
    root: CompanyWritingRoot<'a>,
    purpose: ApplicantPurpose,
}

impl HeldApplicantSelection for CompanySelection<'_> {
    fn original_profile(&self) -> &File {
        &self.owner.profile
    }

    fn selection(&self) -> Result<ApplicantSelection, Unavailable> {
        self.owner
            .continuity
            .current()
            .then_some(ApplicantSelection {
                applicant_id: self.owner.binding.applicant,
                enrollment_generation: self.owner.binding.enrollment,
                selection_generation: self.owner.binding.selection,
            })
            .ok_or(Unavailable)
    }

    fn pending_continuity(&self) -> Continuity {
        Some(self.owner.continuity.clone())
    }

    fn company_writing_root(&self) -> Option<&CompanyWritingRoot<'_>> {
        (self.purpose == ApplicantPurpose::CompanyReview).then_some(&self.root)
    }

    fn company_review_owner(&self) -> Option<&OwnerBinding> {
        (self.purpose == ApplicantPurpose::CompanyReview).then_some(&self.owner.binding)
    }
}

impl ApplicantAuthority for TestOwner {
    fn permits(&self, purpose: ApplicantPurpose) -> bool {
        matches!(
            purpose,
            ApplicantPurpose::Capture
                | ApplicantPurpose::CompanyReview
                | ApplicantPurpose::Feature(SavedGoalFeature::FollowedCompanies)
        )
    }

    fn with_hold(
        &self,
        profile: &std::path::Path,
        goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        self.with_purpose_hold(ApplicantPurpose::Capture, profile, goal, visit)
    }

    fn with_purpose_hold(
        &self,
        purpose: ApplicantPurpose,
        _profile: &std::path::Path,
        _goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        if !self.permits(purpose) {
            return Err(Unavailable);
        }
        visit(&CompanySelection {
            owner: self,
            root: CompanyWritingRoot {
                directory: &self.original,
                location: self.original_path.clone(),
                original: &self.witness,
                attestation: ShelfAttestation::Unextended,
                review_continuity: self.continuity.clone(),
            },
            purpose,
        })
    }
}

#[test]
fn actual_current_company_entry_binds_the_original_goal_and_discards_late_evidence() {
    let scratch = tempfile::tempdir().unwrap();
    let profile = scratch.path().join("profile");
    let store = GoalStore::new(&profile);
    let goal = |title: &str| {
        let id = Uuid::new_v4();
        store
            .create_goal(CreateGoalInput {
                id: id.to_string(),
                title: title.into(),
                aim: None,
            })
            .unwrap();
        id
    };
    let original = goal("Original goal");
    let replacement = goal("Replacement goal");
    let original_path = scratch.path().join("original-writing");
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&original_path)
        .unwrap();
    let directory = File::open(&original_path).unwrap();
    let authority = TestOwner {
        profile: File::open(&profile).unwrap(),
        witness: ObjectWitness::original(&directory, true).unwrap(),
        original: directory,
        original_path,
        binding: owner(),
        continuity: Arc::new(CurrentOwner(AtomicBool::new(true))),
    };
    let entries = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile,
    };
    let enter = |goal| {
        let handle = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, handle, goal, Some(&authority))
            .unwrap();
        entries
            .change_feature(
                &caller,
                handle,
                SavedGoalFeature::FollowedCompanies,
                false,
                &authority,
            )
            .unwrap()
    };
    let child = enter(original);
    let admitted = entries
        .begin_company_lookup_for(&caller, child, &authority, URL.into())
        .unwrap();
    let visible = entries
        .finish_company_lookup_for(&caller, child, &authority, admitted, (observation(), None))
        .unwrap();
    assert_eq!(visible.goal, "Original goal");
    assert_eq!(visible.source.source_url, URL);
    assert!(visible.first_use);
    let old = entries
        .begin_company_lookup_for(&caller, child, &authority, URL.into())
        .unwrap();
    let newer = enter(replacement);
    assert!(
        entries
            .finish_company_lookup_for(&caller, child, &authority, old, (observation(), None))
            .is_err()
    );
    assert!(
        entries
            .begin_company_lookup_for(&caller, child, &authority, URL.into())
            .is_err()
    );
    // A lookup whose page was read but which gets no second turn is withdrawn.
    let waiting = entries
        .begin_company_lookup_for(&caller, newer, &authority, URL.into())
        .unwrap();
    let token = waiting.token;
    let looking_up = || {
        entries
            .with_locked_entry(&caller, newer, |entry| {
                let visit = entry.company_visit.lock().unwrap();
                Ok(visit.looking_up(token, Instant::now()))
            })
            .unwrap()
    };
    assert!(looking_up());
    tauri::async_runtime::block_on(async {
        let _held = entries.company_turn().await.unwrap();
        entries.wait_for_the_turn_at_most(std::time::Duration::from_millis(20));
        let ended = entries
            .end_company_lookup(&caller, newer, token, Ok((observation(), None)), |_| {
                panic!("published without a turn")
            })
            .await;
        assert!(ended.is_err());
    });
    assert!(!looking_up());
    let next = entries
        .begin_company_lookup_for(&caller, newer, &authority, URL.into())
        .unwrap();
    authority.continuity.0.store(false, Ordering::Release);
    assert!(
        entries
            .finish_company_lookup_for(&caller, newer, &authority, next, (observation(), None))
            .is_err()
    );
}

fn stored_files(root: &Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    for child in std::fs::read_dir(root).unwrap() {
        let path = child.unwrap().path();
        if path.is_dir() {
            found.extend(stored_files(&path));
        } else if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            found.insert(path, bytes);
        }
    }
    found
}

/// Reuse the stock company authority, database, pager and original entry with
/// one controlled source reply per deliberate lookup.
pub(crate) fn assert_direct_company_follow(
    config: &Path,
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    other_goal: Uuid,
) {
    use std::{cell::Cell, future::ready};
    let entries = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile: profile.to_owned(),
    };
    let enter = |entries: &Entries, goal| {
        let handle = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, handle, goal, Some(issuer))
            .unwrap();
        entries
            .change_feature(
                &caller,
                handle,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap()
    };
    let transports = Cell::new(0);
    let review = |entries: &Entries, child| {
        let pending = entries
            .begin_company_lookup_for(&caller, child, issuer, URL.into())
            .unwrap();
        let reply =
            tauri::async_runtime::block_on(entries.observe_company_source(&pending, async {
                transports.set(transports.get() + 1);
                ready(Ok((observation(), None))).await
            }))
            .unwrap();
        entries
            .finish_company_lookup_for(&caller, child, issuer, pending, reply)
            .unwrap()
    };
    let first_child = enter(&entries, goal);
    let first_review = review(&entries, first_child);
    assert!(first_review.first_use);
    let token = first_review.review;
    let submit = |child, token| {
        let submitted =
            entries.submit_company_follow_for(config, &caller, child, issuer, token, REASON.into());
        entries.company_follow_submission(&caller, child, token, submitted)
    };
    // A review past its deadline is refused before either store changes.
    let reviewed_deadline = |replace| {
        entries
            .with_locked_entry(&caller, first_child, |entry| {
                let mut visit = entry.company_visit.lock().unwrap();
                let VisitState::Reviewed(review) = &mut visit.state else {
                    panic!("the review is not submitted yet");
                };
                Ok(std::mem::replace(&mut review.ticket.expires, replace))
            })
            .unwrap()
    };
    let original_deadline = reviewed_deadline(Instant::now());
    let stored = (stored_files(config), stored_files(profile));
    assert!(matches!(
        submit(first_child, token),
        Ok(FollowCheck::NotSaved(None))
    ));
    assert!(stored == (stored_files(config), stored_files(profile)));
    reviewed_deadline(original_deadline);
    // Keep the accepted inner result out of the caller's response. Check
    // must independently read the exact receipt without replaying the write.
    use std::{fs::File, os::fd::AsRawFd};
    let reader = File::open(config).unwrap();
    assert_eq!(
        unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
        0
    );
    let visited = std::cell::Cell::new(false);
    assert!(
        with_original_company_writer(config, profile, |_| {
            visited.set(true);
            Ok(())
        })
        .is_err()
    );
    assert!(!visited.get());
    assert!(
        entries
            .submit_company_follow_for(config, &caller, first_child, issuer, token, REASON.into())
            .is_err()
    );
    entries
        .with_locked_entry(&caller, first_child, |entry| {
            let visit = entry.company_visit.lock().unwrap();
            let record = visit.record(token)?;
            assert_eq!(record.follow.reason(), REASON);
            assert!(record.disposition == AttemptDisposition::Stopped);
            Ok(())
        })
        .unwrap();
    drop(reader);
    assert!(
        entries
            .submit_company_follow_for(config, &caller, first_child, issuer, token, REASON.into())
            .is_err()
    );
    let choice = || match entries
        .deliberate_company_follow_check(&caller, first_child, issuer, token)
        .unwrap()
    {
        FollowCheck::NotSaved(Some(retry)) => retry,
        _ => panic!("a settled original refusal can offer a retry"),
    };
    let deadline = |replace| {
        entries
            .with_locked_entry(&caller, first_child, |entry| {
                let mut visit = entry.company_visit.lock().unwrap();
                let record = visit.record_mut(token)?;
                Ok(std::mem::replace(&mut record.ticket.expires, replace))
            })
            .unwrap()
    };
    let original_deadline = deadline(Instant::now());
    assert!(matches!(
        entries
            .deliberate_company_follow_check(&caller, first_child, issuer, token)
            .unwrap(),
        FollowCheck::NotSaved(None)
    ));
    // Every claimed attempt stopped before any effect, so this is certain too.
    assert!(matches!(
        submit(first_child, token),
        Ok(FollowCheck::NotSaved(None))
    ));
    deadline(original_deadline);
    assert!(submit(first_child, token).is_err());
    let first_visit = FollowVisit {
        caller: &caller,
        child: first_child,
        token,
    };
    let stale = choice();
    let retry = choice();
    assert_ne!(stale, retry);
    for (proof, reason) in [(stale, REASON), (retry, REASON.trim())] {
        assert!(
            entries
                .submit_company_follow_attempt(
                    config,
                    first_visit,
                    issuer,
                    FollowSubmission {
                        reason,
                        retry: Some(proof)
                    },
                )
                .is_err()
        );
    }
    let retry_input = || FollowSubmission {
        reason: REASON,
        retry: Some(retry),
    };
    // Finish the actual writer and drop its reply before the native command
    // can independently settle the receipt. The attempt must still be held.
    let lost = entries
        .execute_company_follow_attempt(config, first_visit, issuer, retry_input())
        .unwrap()
        .unwrap();
    assert!(
        entries
            .submit_company_follow_attempt(config, first_visit, issuer, retry_input())
            .is_err()
    );
    assert!(
        entries
            .begin_company_lookup_for(&caller, first_child, issuer, URL.into())
            .is_err()
    );
    let FollowCheck::Receipt(saved) = entries
        .deliberate_company_follow_check(&caller, first_child, issuer, token)
        .unwrap()
    else {
        panic!("Check must recover the committed original");
    };
    assert!(same_receipt(&saved, &lost));
    assert_eq!(saved.goal, goal);
    assert!(matches!(saved.outcome, follow::FollowOutcome::Saved));
    assert!(!saved.request.is_nil());
    assert!(
        entries
            .submit_company_follow_for(
                config,
                &caller,
                first_child,
                issuer,
                token,
                REASON.trim().into()
            )
            .is_err()
    );
    let repeated = entries
        .submit_company_follow_for(config, &caller, first_child, issuer, token, REASON.into())
        .unwrap();
    assert!(same_receipt(&saved, &repeated));
    println!("\nKAREERO_COMPANY_SHELF_CHECK exact retry refusal=1 recovered=1");
    assert_eq!(transports.get(), 1);
    let duplicate_token = review(&entries, first_child).review;
    let duplicate = entries
        .submit_company_follow_for(
            config,
            &caller,
            first_child,
            issuer,
            duplicate_token,
            "A distinct private reason".into(),
        )
        .unwrap();
    assert!(matches!(
        duplicate.outcome,
        follow::FollowOutcome::AlreadyFollowed
    ));
    assert_eq!(duplicate.association, saved.association);
    assert_eq!(duplicate.observation, saved.observation);
    assert_ne!(duplicate.request, saved.request);
    let other_child = enter(&entries, other_goal);
    assert!(
        entries
            .check_company_follow_for(&caller, first_child, issuer, token)
            .is_err()
    );
    assert!(
        entries
            .check_company_follow_for(&caller, other_child, issuer, token)
            .is_err()
    );
    let other_token = review(&entries, other_child).review;
    let reader = File::open(config).unwrap();
    assert_eq!(
        unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
        0
    );
    let other_reason = "A reason for the other goal";
    assert!(
        entries
            .submit_company_follow_for(
                config,
                &caller,
                other_child,
                issuer,
                other_token,
                other_reason.into()
            )
            .is_err()
    );
    drop(reader);
    entries
        .with_company_review_owner(
            &caller,
            other_child,
            issuer,
            ApplicantPurpose::CompanyFollowCheck,
            |_, root, _, _, _| {
                let ShelfAttestation::Ready(ready) = &root.attestation else {
                    panic!("the first goal's committed store must still be Ready");
                };
                let first = ready.first_provisioning();
                let original_unused = ShelfAttestation::NeverUsed {
                    abandoned: Vec::new(),
                    namespace: first.namespace,
                    migration_operation: first.migration_operation,
                    migration_intent: first.migration_intent,
                };
                assert!(allows_retry_lifecycle(&original_unused, &root.attestation));
                assert!(!allows_retry_lifecycle(&root.attestation, &original_unused));
                assert!(!allows_retry_lifecycle(
                    &root.attestation,
                    &ShelfAttestation::Unextended
                ));
                Ok(())
            },
        )
        .unwrap();
    let check_other =
        || entries.deliberate_company_follow_check(&caller, other_child, issuer, other_token);
    let FollowCheck::NotSaved(Some(other_retry)) = check_other().unwrap() else {
        panic!("a company followed on the other goal cannot consume this goal's key");
    };

    let winner = Entries::default();
    let winner_child = enter(&winner, other_goal);
    let winner_token = review(&winner, winner_child).review;
    let other = winner
        .submit_company_follow_for(
            config,
            &caller,
            winner_child,
            issuer,
            winner_token,
            "The later winner's unchanged reason".into(),
        )
        .unwrap();
    assert!(
        entries
            .submit_company_follow_attempt(
                config,
                FollowVisit {
                    caller: &caller,
                    child: other_child,
                    token: other_token
                },
                issuer,
                FollowSubmission {
                    reason: other_reason,
                    retry: Some(other_retry)
                },
            )
            .is_err()
    );
    assert!(
        entries
            .submit_company_follow_for(
                config,
                &caller,
                other_child,
                issuer,
                other_token,
                other_reason.into()
            )
            .is_err()
    );
    assert!(matches!(
        check_other().unwrap(),
        FollowCheck::NotSaved(None)
    ));
    let purpose = ApplicantPurpose::CompanyFollowCheck;
    let (pending, frozen) = entries
        .with_company_review_owner(
            &caller,
            other_child,
            issuer,
            purpose,
            |entry, root, _, held, _| {
                let frozen = entry.company_visit.lock().unwrap().submitted(other_token)?;
                // This projection fails if the competing retry left even a duplicate receipt.
                let pending = PendingFollowRetry::read(root, other_goal, held, &frozen)?;
                Ok((pending, frozen))
            },
        )
        .unwrap();
    let released = entries
        .with_company_review_owner(
            &caller,
            other_child,
            issuer,
            purpose,
            |_, root, _, held, _| pending.release(root, other_goal, held, &frozen),
        )
        .unwrap();
    assert!(!released.finish().unwrap());
    println!("\nKAREERO_COMPANY_SHELF_CHECK exact retry winner=1 extra_receipt=0");
    assert!(matches!(other.outcome, follow::FollowOutcome::Saved));
    assert_eq!(other.goal, other_goal);
    assert_eq!(saved.company, other.company);
    assert_ne!(saved.association, other.association);
    assert_ne!(saved.observation, other.observation);
    assert_ne!(saved.request, other.request);
    assert_eq!(transports.get(), 4);

    // The five minutes can end after the claim. The writer is entered, the
    // company store is not called, and the refusal is certain.
    let late = Entries::default();
    let late_child = enter(&late, goal);
    let late_token = review(&late, late_child).review;
    let stored = (stored_files(config), stored_files(profile));
    LAPSE_AFTER_CLAIM.set(true);
    let submitted = late.submit_company_follow_for(
        config,
        &caller,
        late_child,
        issuer,
        late_token,
        REASON.into(),
    );
    assert!(submitted.is_err());
    assert!(!LAPSE_AFTER_CLAIM.get());
    assert!(matches!(
        late.company_follow_submission(&caller, late_child, late_token, submitted),
        Ok(FollowCheck::NotSaved(None))
    ));
    assert!(matches!(
        late.deliberate_company_follow_check(&caller, late_child, issuer, late_token),
        Ok(FollowCheck::NotSaved(None))
    ));
    assert!(stored == (stored_files(config), stored_files(profile)));
}

#[test]
fn retry_lifecycle_does_not_restore_an_earlier_namespace_phase() {
    let empty = ShelfAttestation::Unextended;
    let never_used = ShelfAttestation::NeverUsed {
        abandoned: Vec::new(),
        namespace: Uuid::new_v4(),
        migration_operation: Uuid::new_v4(),
        migration_intent: [5; 32],
    };
    let other_namespace = ShelfAttestation::NeverUsed {
        abandoned: Vec::new(),
        namespace: Uuid::new_v4(),
        migration_operation: Uuid::new_v4(),
        migration_intent: [9; 32],
    };
    assert!(allows_retry_lifecycle(&empty, &empty));
    assert!(allows_retry_lifecycle(&empty, &never_used));
    assert!(allows_retry_lifecycle(&never_used, &never_used));
    assert!(!allows_retry_lifecycle(&never_used, &empty));
    assert!(!allows_retry_lifecycle(&never_used, &other_namespace));
    assert!(!allows_retry_lifecycle(
        &empty,
        &ShelfAttestation::Unavailable
    ));
}

fn interview_employer() -> CompanyObservation {
    // Let the same page reader as a person following an employer attribute
    // the organization. The job and its interview belong to a different source.
    let page = br#"<html><head><script type="application/ld+json">
    {"@context":"https://schema.org","@type":"Organization","name":"Alder Works",
     "url":"https://alder.example/works"}
    </script></head><body><main><h1>Alder Works</h1>
    <p>An official view of the workshop.</p></main></body></html>"#;
    let (observed, job) = company_source::observed_opening(page, URL, 1_700_000_000).unwrap();
    assert!(job.is_none());
    observed
}

#[test]
fn the_interview_follow_has_an_attributed_organization_path() {
    let source = interview_employer();
    assert_eq!(source.source_url, URL);
    assert_eq!(source.source_proof.source_authority, URL);
    assert_eq!(source.source_proof.qualifier.as_deref(), Some("/works"));
    assert!(source.source_proof.organization_identifier.is_none());
    // The existing generic observation alone cannot supply an employer cue.
    assert!(observation().source_proof.qualifier.is_none());
    assert!(observation().source_proof.organization_identifier.is_none());
}

// Only the external company-page response is supplied by the fixture.
#[cfg(feature = "protected-employer-discovery")]
impl Entries {
    pub(crate) fn follow_company_for_interview_history(
        profile: &Path,
        config: &Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        source: (CompanyObservation, Option<company_source::CompanyJob>),
        first_use: bool,
    ) -> follow::FollowReceipt {
        let entries = Self::default();
        let caller = Caller {
            window: "main".into(),
            profile: profile.to_owned(),
        };
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
            .unwrap();
        let child = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let pending = entries
            .begin_company_lookup_for(&caller, child, issuer, source.0.source_url.clone())
            .unwrap();
        let reply = tauri::async_runtime::block_on(
            entries.observe_company_source(&pending, async { Ok(source) }),
        )
        .unwrap();
        let review = entries
            .finish_company_lookup_for(&caller, child, issuer, pending, reply)
            .unwrap();
        assert_eq!(review.first_use, first_use);
        let receipt = entries
            .submit_company_follow_for(config, &caller, child, issuer, review.review, REASON.into())
            .unwrap();
        assert_eq!(receipt.goal, goal);
        assert!(receipt.outcome == follow::FollowOutcome::Saved);
        receipt
    }
}
