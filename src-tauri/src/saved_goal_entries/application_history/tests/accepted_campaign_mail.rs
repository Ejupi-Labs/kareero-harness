//! An accepted Campaign message and personal report remain independently attributable.
use super::super::report_changes::{offer_change, review_changes, save_change};
use super::*;
#[cfg(feature = "protected-employer-discovery")]
use crate::applicant_enrollment_bootstrap::linux::{
    ObjectWitness, company_lifecycle::ShelfAttestation,
};
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
    prior_application_history::{ReportChangeRequest, ReportRequest},
};
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;

mod follow_inventory_tests;
#[cfg(feature = "protected-employer-discovery")]
mod publishing_employer;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct AcceptedCampaignMailEvidence {
    goal: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    namesake_assessment: Uuid,
    attempt: Uuid,
    report_id: Uuid,
    report_request: Uuid,
    withdrawal_request: Uuid,
    state_digest: String,
}

struct MailVisit {
    entries: Entries,
    caller: Caller,
    authority: FirstApplicantAuthority,
    child: Uuid,
}

fn decode<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap_or_else(|_| panic!("malformed registered history fixture"))
}

impl MailVisit {
    fn open(profile: &Path, config: &Path, goal: Uuid, row: ShortlistRow) -> Self {
        let (entries, caller, authority, child) =
            open_report_entry(profile, config, goal, row, |_| {});
        Self {
            entries,
            caller,
            authority,
            child,
        }
    }

    fn personal(
        &self,
        child: Uuid,
        operation: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
            &dyn HeldApplicantSelection,
        ) -> Result<String, Unavailable>,
    ) -> Value {
        let body = self
            .entries
            .with_original_history_authority(&self.caller, child, &self.authority, operation)
            .expect("held personal report");
        serde_json::from_str(&body).unwrap_or_else(|_| panic!("malformed personal projection"))
    }

    fn mail(&self) -> Result<String, Unavailable> {
        self.entries
            .read_original_campaign_email(&self.caller, self.child, &self.authority)
    }

    fn replies(&self, child: Uuid) -> Result<String, Unavailable> {
        self.entries
            .read_original_campaign_replies(&self.caller, child, &self.authority)
    }

    fn assert_replies(&self, posting: &Value, attempt: Uuid, expected: Value) {
        let wire = self
            .replies(self.child)
            .expect("read the original Campaign replies");
        let body: Value =
            serde_json::from_str(&wire).unwrap_or_else(|_| panic!("malformed employer replies"));
        assert!(
            body == json!({"posting":posting,"reference":attempt,"replies":expected}),
            "only the exact responses to this accepted email belong in Direct"
        );
    }

    fn assert_accepted(&self, posting: &Value, attempt: Uuid) {
        let body = self.mail().expect("reopen the exact accepted original");
        let body: Value =
            serde_json::from_str(&body).unwrap_or_else(|_| panic!("malformed mail projection"));
        assert!(posting["title"] == "Synthetic bakery posting");
        assert!(
            body == json!({"status":"accepted","posting":posting,"reference":attempt,
                           "preview":"Synthetic bakery posting"}),
            "accepted Campaign projection must have the exact public fields"
        );
    }

    fn assert_namesake(&self, namesake: ShortlistRow, original: &Value) {
        let direct = self
            .entries
            .return_to_saved_goal(&self.caller, self.child, &self.authority)
            .unwrap();
        let other = self
            .entries
            .open_application_history(&self.caller, direct, namesake, &self.authority)
            .unwrap();
        let projection = self.personal(other, read_personal_report);
        assert_empty_namesake(original, &projection);
        assert!(
            self.mail().is_err() && self.replies(self.child).is_err(),
            "retired History child retained authority"
        );
        assert!(
            self.replies(other).is_err(),
            "a namesake has no accepted email"
        );
        assert_campaign_email(
            &self.entries,
            &self.caller,
            &self.authority,
            other,
            &projection["posting"],
            None,
        );
    }

    fn assert_agent_handoff(&self, evidence: &AcceptedCampaignMailEvidence, expected: &Value) {
        let direct = self
            .entries
            .return_to_saved_goal(&self.caller, self.child, &self.authority)
            .unwrap();
        let (agent, snapshot) = self
            .entries
            .open_person_agent(&self.caller, direct, Some(&self.authority), |root, goal| {
                crate::goal_agent::original_person_session(root, &goal.to_string())
                    .map_err(|_| Unavailable)
            })
            .unwrap();
        let agent = Uuid::parse_str(&agent).unwrap();
        let snapshot = crate::goal_agent::present_person_session(
            snapshot,
            &self.caller.profile,
            &crate::goal_agent::LiveOperations::default(),
            &[],
        );
        assert!(self.entries.get(&self.caller, direct).is_err());
        assert!(
            matches!(self.entries.get(&self.caller, agent).unwrap().route,
            Route::Agent { session } if session == agent)
        );
        assert!(snapshot.goal_id == evidence.goal.to_string());
        let state = serde_json::to_value(snapshot).unwrap();
        let attempt = json!(evidence.attempt);
        let accepted: Vec<_> = state["applications"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["receipt"]["attemptId"] == attempt)
            .collect();
        let [application] = accepted.as_slice() else {
            panic!("expected exactly the original accepted attempt");
        };
        let packet = &application["review"]["campaignMail"]["packet"];
        assert!(
            application["status"] == "sent"
                && packet["campaignId"] == json!(evidence.campaign)
                && packet["assessmentId"] == json!(evidence.assessment),
            "Agent did not carry the original accepted Campaign application"
        );
        let reports: Vec<_> = state["reportedReplies"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .filter(|row| row["attemptId"] == attempt && row["applicationId"] == application["id"])
            .map(|row| {
                json!({"revision":row["revision"],"response":row["response"],"receivedOn":row["receivedOn"],
                       "note":row["note"],"recordedAt":row["recordedAt"]})
            })
            .collect();
        assert!(
            json!(reports) == *expected,
            "Agent did not carry the original accepted application's replies"
        );
    }
}

type NativeRecords = BTreeMap<String, (u64, u64, u32, String)>;

fn records(profile: &Path, config: &Path) -> NativeRecords {
    fn collect(current: &Path, key: &str, state: &mut NativeRecords) {
        let info = fs::symlink_metadata(current).expect("native evidence metadata");
        let body = if info.is_dir() {
            for entry in fs::read_dir(current).expect("native evidence tree") {
                let entry = entry.expect("native evidence entry");
                let name = entry.file_name();
                let name = name.to_str().expect("synthetic native entry name");
                collect(&entry.path(), &format!("{key}/{name}"), state);
            }
            String::new()
        } else {
            assert!(
                info.is_file(),
                "fixture contains an unexpected native object"
            );
            format!(
                "{:x}",
                Sha256::digest(fs::read(current).expect("native evidence bytes"))
            )
        };
        assert!(
            state
                .insert(key.into(), (info.dev(), info.ino(), info.mode(), body))
                .is_none()
        );
    }
    let mut state = BTreeMap::new();
    collect(profile, "profile", &mut state);
    collect(config, "config", &mut state);
    state
}

pub(super) fn native_state(profile: &Path, config: &Path) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&records(profile, config)).unwrap())
    )
}

fn simple_original_id(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|id| {
        Uuid::parse_str(id)
            .is_ok_and(|parsed| !parsed.is_nil() && parsed.simple().to_string() == id)
    })
}

fn original_writing_root(inventory: &NativeRecords) -> Option<&str> {
    let mut reports = inventory
        .keys()
        .filter_map(|key| key.strip_suffix("/prior-application-reports.sqlite3"));
    let writing_root = reports.next()?;
    let (registry_root, writing) = writing_root.rsplit_once('/')?;
    let registry = registry_root.strip_prefix("profile/")?;
    if reports.next().is_some()
        || !simple_original_id(registry, "applicant-registry-")
        || !simple_original_id(writing, "applicant-writing-")
        || [registry_root, writing_root].iter().any(|key| {
            inventory
                .get(*key)
                .is_none_or(|entry| entry.2 != (libc::S_IFDIR | 0o700))
        })
    {
        return None;
    }
    let main = inventory.get(&format!("{writing_root}/prior-application-reports.sqlite3"))?;
    let journal = inventory.get(&format!(
        "{writing_root}/prior-application-reports.sqlite3-journal"
    ))?;
    (main.2 == (libc::S_IFREG | 0o600)
        && journal.2 == (libc::S_IFREG | 0o600)
        && (main.0, main.1) != (journal.0, journal.1))
        .then_some(writing_root)
}

// Only the enrolled registry, preparation log and employer decision files
// may change. The Follow pair is separately admitted once, then retained here.
#[cfg(feature = "protected-employer-discovery")]
fn application_records(mut original: NativeRecords, writing_root: &str) -> NativeRecords {
    assert!(
        original_writing_root(&original) == Some(writing_root),
        "original report writing root changed"
    );
    let (registry_root, _) = writing_root.rsplit_once('/').unwrap();
    let registry_main = format!("{registry_root}/applicant-registry.sqlite3");
    let registry_journal = format!("{registry_main}-journal");
    let decisions_main = format!("{writing_root}/employer-exclusions.sqlite3");
    let decisions_journal = format!("{decisions_main}-journal");
    original.retain(|name, _| {
        let registration = name == "config/applicant-enrollment/applicant-preparation.log"
            || name == &registry_main
            || name == &registry_journal;
        let decision = matches!(
            name.as_str(),
            "config/applicant-enrollment/employer-exclusions.owner"
                | "config/applicant-enrollment/employer-exclusions.spent"
                | "config/applicant-enrollment/employer-exclusions.requests"
        ) || name == &decisions_main
            || name == &decisions_journal;
        !registration && !decision
    });
    assert!(original.contains_key("profile/goal-agent.sqlite3"));
    assert!(original.contains_key("config/applicant-enrollment/prior-application-reports.owner"));
    original
}

fn first_follow_inventory(
    before: &NativeRecords,
    after: &NativeRecords,
    writing_root: &str,
) -> bool {
    let expected_root = format!("{writing_root}/");
    if original_writing_root(before) != Some(writing_root)
        || before.keys().any(|key| {
            key.strip_prefix(expected_root.as_str())
                .is_some_and(|leaf| leaf.starts_with("followed-companies"))
        })
        || before
            .iter()
            .any(|(key, value)| after.get(key) != Some(value))
    {
        return false;
    }
    let added: Vec<_> = after
        .iter()
        .filter(|(key, _)| !before.contains_key(*key))
        .collect();
    let [(directory, folder), (main, database), (journal, peer)] = added.as_slice() else {
        return false;
    };
    let expected_main = format!("{directory}/followed-companies.sqlite3");
    let expected_journal = format!("{expected_main}-journal");
    if !directory
        .strip_prefix(expected_root.as_str())
        .is_some_and(|leaf| simple_original_id(leaf, "followed-companies-"))
        || main.as_str() != expected_main.as_str()
        || journal.as_str() != expected_journal.as_str()
        || folder.2 != (libc::S_IFDIR | 0o700)
        || database.2 != (libc::S_IFREG | 0o600)
        || peer.2 != (libc::S_IFREG | 0o600)
    {
        return false;
    }
    let device = before[writing_root].0;
    let originals: std::collections::BTreeSet<_> =
        before.values().map(|entry| (entry.0, entry.1)).collect();
    let new: std::collections::BTreeSet<_> = [folder, database, peer]
        .into_iter()
        .map(|entry| (entry.0, entry.1))
        .collect();
    new.len() == 3 && new.is_disjoint(&originals) && new.iter().all(|(dev, _)| *dev == device)
}

fn second_follow_inventory(
    before: &NativeRecords,
    after: &NativeRecords,
    writing_root: &str,
) -> bool {
    if original_writing_root(before) != Some(writing_root) || before.len() != after.len() {
        return false;
    }
    let prefix = format!("{writing_root}/");
    let mut mains = before.keys().filter(|name| {
        name.strip_prefix(prefix.as_str())
            .and_then(|leaf| leaf.strip_suffix("/followed-companies.sqlite3"))
            .is_some_and(|namespace| simple_original_id(namespace, "followed-companies-"))
    });
    let Some(main) = mains.next() else {
        return false;
    };
    let journal = format!("{main}-journal");
    if mains.next().is_some()
        || !before.contains_key(&journal)
        || before.get(main) == after.get(main)
    {
        return false;
    }
    before.iter().all(|(name, original)| {
        after.get(name).is_some_and(|current| {
            if name == main || name == &journal {
                (current.0, current.1, current.2) == (original.0, original.1, original.2)
            } else {
                current == original
            }
        })
    })
}

#[cfg(feature = "protected-employer-discovery")]
fn check_follow_root(
    authority: &FirstApplicantAuthority,
    profile: &Path,
    goal: Uuid,
    applicant: ApplicantSelection,
    inventory: &NativeRecords,
    writing_root: &str,
    followed: bool,
) {
    let original = &inventory[writing_root];
    let location = profile.join(writing_root.strip_prefix("profile/").unwrap());
    authority
        .with_purpose_hold(ApplicantPurpose::CompanyShelf, profile, goal, &mut |held| {
            let root = held.company_writing_root().ok_or(Unavailable)?;
            let metadata = root.directory.metadata().map_err(|_| Unavailable)?;
            if held.selection()? != applicant
                || root.location != location
                || (metadata.dev(), metadata.ino(), metadata.mode())
                    != (original.0, original.1, original.2)
                || ObjectWitness::original(root.directory, true).ok().as_ref()
                    != Some(root.original)
                || !matches!(
                    (&root.attestation, followed),
                    (
                        ShelfAttestation::Unextended | ShelfAttestation::NeverUsed { .. },
                        false
                    ) | (ShelfAttestation::Ready(_), true)
                )
                || !root.review_continuity.current()
            {
                return Err(Unavailable);
            }
            Ok(())
        })
        .expect("the original enrolled writing root and its company lifecycle");
}

pub(crate) fn write_accepted_campaign_mail(
    profile: &Path,
    config: &Path,
    restore_employer: bool,
) -> AcceptedCampaignMailEvidence {
    #[cfg(not(feature = "protected-employer-discovery"))]
    assert!(!restore_employer);
    #[cfg(feature = "protected-employer-discovery")]
    let (goal, [original, namesake], attempt) = if restore_employer {
        publishing_employer::save_accepted_publication(profile)
    } else {
        crate::campaign::save_accepted_report_email_occurrences(profile)
    };
    #[cfg(not(feature = "protected-employer-discovery"))]
    let (goal, [original, namesake], attempt) =
        crate::campaign::save_accepted_report_email_occurrences(profile);
    assert!(
        original.campaign_id == namesake.campaign_id
            && original.assessment_id != namesake.assessment_id
    );
    let visit = MailVisit::open(profile, config, goal, original);
    let empty = visit.personal(visit.child, read_personal_report);
    assert!(empty["kind"] == "available" && empty["reports"] == json!([]));
    let posting = &empty["posting"];
    visit.assert_accepted(posting, attempt);
    let before_read = native_state(profile, config);
    visit.assert_replies(posting, attempt, json!([]));
    assert!(native_state(profile, config) == before_read);
    drop(visit);

    let goal_id = goal.to_string();
    crate::goal_agent::tests::record_original_campaign_responses(profile, &goal_id, attempt);
    let expected =
        crate::goal_agent::tests::expected_campaign_responses(profile, &goal_id, attempt);
    let retained = native_state(profile, config);
    let visit = MailVisit::open(profile, config, goal, original);
    assert!(visit.personal(visit.child, read_personal_report) == empty);
    visit.assert_accepted(posting, attempt);
    visit.assert_replies(posting, attempt, expected.clone());
    assert!(native_state(profile, config) == retained);
    let unchanged_by_reporting = unrelated_report_state(profile, config);

    let offer = visit.personal(visit.child, offer_personal_report);
    let request: ReportRequest = decode(json!({
        "requestId":offer["requestId"],"reportedChannel":"employer_website","applicationDate":"2024-02-29"
    }));
    let report = visit.personal(visit.child, |held, posting, original, selected| {
        save_personal_report(held, posting, original, selected, &request)
    });
    assert!(report["kind"] == "committed_original" && report["posting"] == *posting);
    let identity =
        json!({"reportId":report["report"]["reportId"],"originalRequestId":report["requestId"]});
    let offer_input: ChangeOfferInput = decode(json!({
        "entry":visit.child,"identity":identity,"expectedRevision":1,"action":"withdraw"
    }));
    let offer = visit.personal(visit.child, |held, posting, original, selected| {
        offer_change(held, posting, original, selected, &offer_input)
    });
    let withdrawal: ReportChangeRequest = decode(json!({
        "reportId":identity["reportId"],"originalRequestId":identity["originalRequestId"],
        "requestId":offer["requestId"],"expectedRevision":1,"action":"withdraw"
    }));
    let withdrawn = visit.personal(visit.child, |held, posting, original, selected| {
        save_change(held, posting, original, selected, &withdrawal)
    });
    assert!(
        withdrawn["kind"] == "committed_change"
            && withdrawn["posting"] == *posting
            && withdrawn["report"]["withdrawn"] == true
            && withdrawn["report"]["revision"] == 2
    );
    assert!(
        unrelated_report_state(profile, config) == unchanged_by_reporting,
        "personal withdrawal changed other native records"
    );
    let before_namesake = native_state(profile, config);
    visit.assert_accepted(posting, attempt);
    visit.assert_replies(posting, attempt, expected.clone());
    #[cfg(feature = "protected-employer-discovery")]
    let applicant = restore_employer.then(|| {
        visit
            .entries
            .get(&visit.caller, visit.child)
            .unwrap()
            .applicant
            .expect("the original History selection")
    });
    visit.assert_namesake(namesake, posting);
    assert!(native_state(profile, config) == before_namesake);
    drop(visit);

    #[cfg(feature = "protected-employer-discovery")]
    if let Some(applicant) = applicant {
        use std::{cell::Cell, io::Write as _};
        let stages = [
            "accepted-original",
            "followed-publishers",
            "selected-excluded",
            "active-history",
            "renewed-history",
            "reinstated",
            "closed-originals",
        ];
        let stage = Cell::new(0);
        let checkpoint = || {
            writeln!(
                std::io::stderr().lock(),
                "KAREERO_RESTORED_WRITER_STAGE {}",
                stages[stage.get()]
            )
            .expect("record fixed restored writer milestone");
            stage.set(stage.get() + 1);
        };
        checkpoint();
        let authority = FirstApplicantAuthority::new(config.to_path_buf());
        let before = records(profile, config);
        let writing_root = original_writing_root(&before)
            .expect("the original report pair identifies one enrolled writing root")
            .to_owned();
        check_follow_root(
            &authority,
            profile,
            goal,
            applicant,
            &before,
            &writing_root,
            false,
        );
        let application = application_records(before, &writing_root);
        let selected = publishing_employer::follow(profile, config, &authority, goal, true);
        let followed = records(profile, config);
        let first = application_records(followed.clone(), &writing_root);
        assert!(
            first_follow_inventory(&application, &first, &writing_root),
            "first company follow changed the original files or added an unexpected file"
        );
        check_follow_root(
            &authority,
            profile,
            goal,
            applicant,
            &followed,
            &writing_root,
            true,
        );
        let other = publishing_employer::follow(profile, config, &authority, goal, false);
        let second = records(profile, config);
        check_follow_root(
            &authority,
            profile,
            goal,
            applicant,
            &second,
            &writing_root,
            true,
        );
        assert!(
            second_follow_inventory(&followed, &second, &writing_root),
            "the second follow must append to only the same held company pair"
        );
        let application_with_companies = application_records(second, &writing_root);
        let follows = [selected, other];
        let rows = [original, namesake];
        let check_publishers = |excluded| {
            let before = native_state(profile, config);
            let publishers = publishing_employer::verify(profile, config, goal, rows, excluded);
            publishing_employer::assert_followed(publishers, follows);
            assert!(native_state(profile, config) == before);
            publishers
        };
        check_publishers(false);
        checkpoint();
        let confirm_original = |excluded| {
            assert!(
                application_records(records(profile, config), &writing_root)
                    == application_with_companies,
                "company decision changed an original application record"
            );
            let before = native_state(profile, config);
            check_publishers(excluded);
            let returned = MailVisit::open(profile, config, goal, original);
            assert!(
                returned
                    .entries
                    .get(&returned.caller, returned.child)
                    .unwrap()
                    .applicant
                    == Some(applicant),
                "the original History selection changed"
            );
            let saved = returned.personal(returned.child, read_personal_report);
            assert!(
                saved["posting"] == *posting && saved["reports"] == json!([withdrawn["report"]])
            );
            returned.assert_accepted(posting, attempt);
            returned.assert_replies(posting, attempt, expected.clone());
            returned.assert_namesake(namesake, posting);
            assert!(native_state(profile, config) == before);
        };
        let accepted_at = publishing_employer::accepted_timestamp(profile, goal, attempt);
        publishing_employer::wait_for_exclusion_clock(&accepted_at);
        let unchanged = |read: &dyn Fn()| {
            let before = native_state(profile, config);
            read();
            assert!(native_state(profile, config) == before);
        };
        Entries::restore_employer_under_original_goal(
            profile,
            &authority,
            follows,
            publishing_employer::CUES,
            &accepted_at,
            unchanged,
            (confirm_original, &checkpoint),
        );
        let publishers = check_publishers(false);
        let closed_records = native_state(profile, config);
        Entries::verify_returned_employer(
            profile,
            &authority,
            goal,
            publishers,
            publishing_employer::CUES,
            None,
            unchanged,
        );
        assert!(native_state(profile, config) == closed_records);
        assert!(
            application_records(records(profile, config), &writing_root)
                == application_with_companies
        );
        checkpoint();
    }
    let state_digest = native_state(profile, config);
    AcceptedCampaignMailEvidence {
        goal,
        campaign: original.campaign_id,
        assessment: original.assessment_id,
        namesake_assessment: namesake.assessment_id,
        attempt,
        report_id: uuid(&identity["reportId"]),
        report_request: uuid(&identity["originalRequestId"]),
        withdrawal_request: uuid(&withdrawn["requestId"]),
        state_digest,
    }
}

pub(crate) fn read_accepted_campaign_mail(
    profile: &Path,
    config: &Path,
    evidence: &AcceptedCampaignMailEvidence,
    restored_employer: bool,
) {
    #[cfg(not(feature = "protected-employer-discovery"))]
    assert!(!restored_employer);
    let ids = [
        evidence.goal,
        evidence.campaign,
        evidence.assessment,
        evidence.namesake_assessment,
        evidence.attempt,
        evidence.report_id,
        evidence.report_request,
        evidence.withdrawal_request,
    ];
    assert!(
        ids.iter().all(|id| !id.is_nil())
            && ids.iter().collect::<std::collections::BTreeSet<_>>().len() == ids.len()
    );
    assert!(
        native_state(profile, config) == evidence.state_digest,
        "original records changed before cold read"
    );
    #[cfg(feature = "protected-employer-discovery")]
    if restored_employer {
        let issuer = FirstApplicantAuthority::new(config.to_path_buf());
        let rows =
            [evidence.assessment, evidence.namesake_assessment].map(|assessment_id| ShortlistRow {
                campaign_id: evidence.campaign,
                assessment_id,
            });
        let publishers = publishing_employer::verify(profile, config, evidence.goal, rows, false);
        let accepted_at =
            publishing_employer::accepted_timestamp(profile, evidence.goal, evidence.attempt);
        Entries::verify_returned_employer(
            profile,
            &issuer,
            evidence.goal,
            publishers,
            publishing_employer::CUES,
            Some(&accepted_at),
            |read| {
                assert!(native_state(profile, config) == evidence.state_digest);
                read();
                assert!(native_state(profile, config) == evidence.state_digest);
            },
        );
        assert!(native_state(profile, config) == evidence.state_digest);
    }
    let visit = MailVisit::open(
        profile,
        config,
        evidence.goal,
        ShortlistRow {
            campaign_id: evidence.campaign,
            assessment_id: evidence.assessment,
        },
    );
    let projection = visit.personal(visit.child, read_personal_report);
    let posting = &projection["posting"];
    let input: ReadChangesInput = decode(json!({
        "entry":visit.child,"identity":{"reportId":evidence.report_id,"originalRequestId":evidence.report_request},
        "afterRevision":null
    }));
    let check_withdrawal = || {
        let chain = visit.personal(visit.child, |held, posting, original, selected| {
            review_changes(held, posting, original, selected, &input)
        });
        let Some([first, last]) = chain["entries"].as_array().map(Vec::as_slice) else {
            panic!("retained original and withdrawn personal report");
        };
        assert!(
            chain["posting"] == *posting
                && chain["changeAllowed"] == false
                && first["requestId"] == json!(evidence.report_request)
                && first["action"] == "recorded"
                && first["report"]["revision"] == 1
                && first["report"]["reportedChannel"] == "employer_website"
                && last["requestId"] == json!(evidence.withdrawal_request)
                && last["report"]["reportId"] == json!(evidence.report_id)
                && last["action"] == "withdrawn"
                && last["report"]["revision"] == 2
                && last["report"]["withdrawn"] == true
                && chain["current"] == last["report"]
        );
    };
    check_withdrawal();
    crate::campaign_document_packet::while_enrolled_packet_is_busy(profile, || {
        assert!(visit.mail().is_err() && visit.replies(visit.child).is_err());
        check_withdrawal();
    });
    visit.assert_accepted(posting, evidence.attempt);
    let expected = crate::goal_agent::tests::expected_campaign_responses(
        profile,
        &evidence.goal.to_string(),
        evidence.attempt,
    );
    visit.assert_replies(posting, evidence.attempt, expected.clone());
    visit.assert_namesake(
        ShortlistRow {
            campaign_id: evidence.campaign,
            assessment_id: evidence.namesake_assessment,
        },
        posting,
    );
    MailVisit::open(
        profile,
        config,
        evidence.goal,
        ShortlistRow {
            campaign_id: evidence.campaign,
            assessment_id: evidence.assessment,
        },
    )
    .assert_agent_handoff(evidence, &expected);
    assert!(
        native_state(profile, config) == evidence.state_digest,
        "original records changed in cold read"
    );
}
