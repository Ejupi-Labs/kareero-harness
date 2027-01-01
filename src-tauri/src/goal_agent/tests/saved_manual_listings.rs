use super::*;
use crate::manual_listings::{LinkListing, ListingStore, ManualListing, ReviewedListing};
use crate::vacancy_assessment::official_observation::OfficialObservation;
use provider_connections::greenhouse::PostingObservation;
use serde_json::json;

const TITLE: &str = "Coastal research assistant";
const POSTING_URL: &str =
    "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1";
const EXCERPT: &str = "SYNTHETIC_MANUAL_EXCERPT <b>Retained as written</b>";

pub(super) fn manual(
    f: &Fixture,
    goal: Option<&str>,
    title: &str,
    employer: Option<String>,
) -> ManualListing {
    let store = ListingStore::new(f.root());
    let listing = store
        .save(ReviewedListing {
            listing_id: new_id(),
            title: title.into(),
            url: POSTING_URL.into(),
            employer,
            excerpt: Some(EXCERPT.into()),
        })
        .unwrap();
    match goal {
        Some(goal_id) => store
            .link(LinkListing {
                listing,
                goal_id: goal_id.into(),
            })
            .unwrap(),
        None => listing,
    }
}

pub(super) fn manual_id(listing: &ManualListing) -> String {
    format!("manual:{}", listing.listing_id)
}

fn set_entry_time(f: &Fixture, listing: &ManualListing, time: &str) {
    let db = rusqlite::Connection::open(f.root().join("manual-listings.sqlite3")).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE manual_listings SET entered_at=?1 WHERE listing_id=?2",
            rusqlite::params![time, listing.listing_id],
        )
        .unwrap(),
        1,
    );
}

fn attach_browser(f: &Fixture) -> String {
    let inbox = listing_inbox::Inbox::new(f.root());
    let payload = json!({
        "schemaVersion": 1, "title": TITLE, "employer": null, "excerpt": null,
        "observedAt": "2026-11-30T12:00:00Z",
        "source": {"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669",
            "listingId":"1", "originalUrl": POSTING_URL}
    });
    let posting = serde_json::from_value::<listing_inbox::Listing>(payload.clone()).unwrap();
    let digest = posting.digest().unwrap();
    let operation = new_id();
    let request = json!({
        "kind":"SUBMIT","version":1,"exchangeId":new_id(),"operationId":operation,
        "payloadSha256":digest,"payload":payload
    });
    let response = inbox.exchange(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
        &listing_inbox::Request::decode(request.to_string().as_bytes()).unwrap(),
    );
    assert_eq!(response.outcome, listing_inbox::Outcome::Committed);
    let receipt = response.commit_receipt_id.unwrap();
    inbox.assign(&receipt, &operation, &digest, FIRST).unwrap();
    format!("browser:{receipt}:{operation}:{digest}")
}

pub(super) fn adopt_official(f: &Fixture) -> SavedVacancy {
    let observation = OfficialObservation::from_greenhouse(
        uuid::Uuid::new_v4(),
        1_798_000_000,
        &PostingObservation {
            source_url: "https://boards.greenhouse.io/fixture/jobs/1".into(),
            api_url: "https://boards-api.greenhouse.io/v1/boards/fixture/jobs/1".into(),
            tenant: "fixture".into(),
            posting_id: "1".into(),
            title: TITLE.into(),
            company_name: None,
            location: None,
            content: "<p>Synthetic requirements.</p>".into(),
            response_sha256: "f".repeat(64),
            contact_hints: Vec::new(),
            reported_posting_url: None,
        },
    );
    VacancyStore::new(f.root())
        .adopt_official(FIRST, &observation)
        .unwrap()
}

fn search(f: &Fixture, terms: &str) -> Session {
    f.update(
        FIRST,
        UpdateAction::SearchSavedVacancies {
            terms: terms.into(),
        },
    )
}

#[test]
fn shared_search_matches_past_the_first_page_and_keeps_source_identities() {
    let f = Fixture::new();
    let linked = manual(&f, Some(FIRST), TITLE, None);
    let foreign = manual(&f, Some(SECOND), TITLE, None);
    let pending = manual(&f, None, TITLE, None);
    for _ in 0..21 {
        manual(&f, Some(FIRST), "Unrelated synthetic job", None);
    }
    let browser = attach_browser(&f);
    let panta = f.vacancy(FIRST, "fixture/coastal");
    let official = adopt_official(&f);

    let recent = search(&f, "");
    assert_eq!(recent.vacancies.len(), tools::SAVED_SEARCH_LIMIT);
    let instant = |time: &str| {
        OffsetDateTime::parse(time, &Rfc3339)
            .unwrap()
            .unix_timestamp_nanos()
    };
    assert!(recent.vacancies.windows(2).all(|pair| {
        let times = (instant(&pair[0].observed_at), instant(&pair[1].observed_at));
        times.0 > times.1 || (times.0 == times.1 && pair[0].id < pair[1].id)
    }));
    let matching = search(&f, "COASTAL research");
    let expected = [
        (manual_id(&linked), "Manual", linked.entered_at.as_str()),
        (browser, "Browser", "2026-11-30T12:00:00Z"),
        (
            panta.vacancy_id,
            panta.provider.as_str(),
            panta.observed_at.as_str(),
        ),
        (
            official.vacancy_id,
            official.provider.as_str(),
            official.observed_at.as_str(),
        ),
    ];
    assert_eq!(matching.vacancies.len(), expected.len());
    for (id, provider, time) in expected {
        assert!(matching.vacancies.iter().any(|result| {
            result.id == id
                && result.provider == provider
                && result.observed_at == time
                && result.title == TITLE
        }));
    }
    assert!(matching.context.selected_vacancy_id.is_none());
    assert!(matching.assessment.is_none() && matching.packet.is_none());
    assert_eq!(f.session(SECOND).revision, 0);
    for listing in [&foreign, &pending] {
        assert_eq!(
            ListingStore::new(f.root())
                .get_for_goal(FIRST, &listing.listing_id)
                .unwrap(),
            None
        );
    }
    for _ in 0..6 {
        let filler = manual(&f, Some(FIRST), "Coastal research archive", None);
        set_entry_time(&f, &filler, "2025-01-01T13:00:00Z");
    }
    let matching = search(&f, "coastal research");
    assert_eq!(matching.vacancies.len(), 10);
    let standard = serde_json::to_value(&matching.vacancies).unwrap();
    let ordered_prefix = serde_json::to_value(&matching.vacancies[..8]).unwrap();
    let sources: std::collections::BTreeSet<_> = matching.vacancies[..8]
        .iter()
        .map(|listing| listing.provider.as_str())
        .collect();
    assert_eq!(sources.len(), 4);
    let reply_only = [("stop", r#"{"reply":"I found saved vacancies."}"#)];
    let model_led = [
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"coastal research"}]}"#,
        ),
        ("stop", r#"{"reply":"I found saved vacancies.","tools":[]}"#),
    ];
    let reviewed = SavedVacancySearch {
        terms: "coastal research".into(),
    };
    for (responses, request) in [
        (reply_only.as_slice(), Some(reviewed)),
        (model_led.as_slice(), None),
    ] {
        let (session, wire) = local_turn_response_in(&f, responses, request);
        assert_eq!(serde_json::to_value(&session.vacancies).unwrap(), standard);
        let tool_result = session
            .turns
            .last()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.kind == "tool_result")
            .unwrap()
            .result
            .as_ref()
            .unwrap();
        assert_eq!(tool_result["vacancies"], ordered_prefix);
        assert!(
            !wire
                .last()
                .unwrap()
                .to_string()
                .contains("SYNTHETIC_MANUAL_EXCERPT")
        );
    }
    let mixed_fields = manual(&f, Some(FIRST), "Trainee", Some("Coastal Museum".into()));
    assert_eq!(
        search(&f, "mUsEuM trainee").vacancies[0].id,
        manual_id(&mixed_fields)
    );
}

#[test]
fn shared_cap_orders_different_time_precisions_by_instant() {
    let f = Fixture::new();
    let browser = attach_browser(&f);
    for _ in 0..19 {
        let later = manual(&f, Some(FIRST), TITLE, None);
        set_entry_time(&f, &later, "2026-11-30T12:00:01Z");
    }
    let subsecond = manual(&f, Some(FIRST), TITLE, None);
    set_entry_time(&f, &subsecond, "2026-11-30T12:00:00.5Z");

    let found = search(&f, "coastal");
    assert_eq!(found.vacancies.len(), 20);
    let last = found.vacancies.last().unwrap();
    assert_eq!(last.id, manual_id(&subsecond));
    assert_eq!(last.observed_at, "2026-11-30T12:00:00.5Z");
    assert!(found.vacancies.iter().all(|vacancy| vacancy.id != browser));
}

#[test]
fn equivalent_time_spellings_at_the_cap_tie_break_by_identity() {
    let f = Fixture::new();
    for _ in 0..19 {
        let later = manual(&f, Some(FIRST), TITLE, None);
        set_entry_time(&f, &later, "2026-11-30T12:00:01Z");
    }
    let one = manual(&f, Some(FIRST), TITLE, None);
    let two = manual(&f, Some(FIRST), TITLE, None);
    let (first, last) = if one.listing_id < two.listing_id {
        (one, two)
    } else {
        (two, one)
    };
    set_entry_time(&f, &first, "2026-11-30T12:00:00.000Z");
    set_entry_time(&f, &last, "2026-11-30T12:00:00Z");

    let found = search(&f, "coastal");
    let retained = found.vacancies.last().unwrap();
    assert_eq!(retained.id, manual_id(&first));
    assert_eq!(retained.observed_at, "2026-11-30T12:00:00.000Z");
    let excluded = manual_id(&last);
    assert!(found.vacancies.iter().all(|vacancy| vacancy.id != excluded));
}

#[test]
fn manual_followup_refuses_without_changing_existing_work_or_authority() {
    let f = Fixture::new();
    let linked = manual(&f, Some(FIRST), TITLE, None);
    let foreign = manual(&f, Some(SECOND), TITLE, None);
    let id = manual_id(&linked);
    let manual_only = snapshot(search(&f, "coastal"), f.root(), &LiveOperations::default());
    assert_eq!(
        manual_only
            .plan
            .iter()
            .find(|step| step.id == "search")
            .unwrap()
            .status,
        "complete"
    );
    assert!(
        manual_only
            .plan
            .iter()
            .filter(|step| matches!(step.id, "assessment" | "materials"))
            .all(|step| step.status == "pending")
    );

    f.fact(None, "Independent synthetic research.");
    f.review(FIRST, "fixture/prior-selection");
    let before = f.session(FIRST);
    let mail = FakeMail::default();
    let actions = [
        (
            UpdateAction::RecordVacancySearch {
                vacancy_id: id.clone(),
            },
            "manual_listing_read_only",
        ),
        (
            UpdateAction::AssessVacancy {
                vacancy_id: id.clone(),
                criteria: None,
            },
            "manual_listing_read_only",
        ),
        (
            UpdateAction::PrepareMaterials {
                vacancy_id: id.clone(),
            },
            "manual_listing_read_only",
        ),
        (
            UpdateAction::RecordVacancySearch {
                vacancy_id: manual_id(&foreign),
            },
            "vacancy_not_found",
        ),
        (
            UpdateAction::RecordVacancySearch {
                vacancy_id: format!("manual:{}", new_id()),
            },
            "vacancy_not_found",
        ),
        (
            UpdateAction::UseReviewedPacket {
                vacancy_id: id.clone(),
                packet_operation_id: new_id(),
            },
            "manual_listing_read_only",
        ),
    ];
    for (action, expected) in actions {
        let error = update(
            f.root(),
            &mail,
            UpdateInput {
                goal_id: FIRST.into(),
                request_id: new_id(),
                expected_revision: before.revision,
                action,
            },
        )
        .unwrap_err();
        assert_eq!(error.code, expected);
    }
    assert_eq!(
        serde_json::to_value(f.session(FIRST)).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);

    let proposal = json!({"reply":"","tools":[
        {"kind":"assess_vacancy","vacancyId":id},{"kind":"prepare_materials","vacancyId":id}
    ]})
    .to_string();
    let (after, wire) = local_turn_response_in(
        &f,
        &[
            ("stop", &proposal),
            (
                "stop",
                r#"{"reply":"I need verified evidence.","tools":[]}"#,
            ),
        ],
        None,
    );
    assert_eq!(after.turns[0].tool_calls, 2);
    assert_eq!(
        after.turns[0]
            .entries
            .iter()
            .filter(|entry| entry
                .result
                .as_ref()
                .is_some_and(|result| result["code"] == "manual_listing_read_only"))
            .count(),
        2
    );
    assert!(wire[1].to_string().contains("manual_listing_read_only"));
    let (before, after) = (
        serde_json::to_value(before).unwrap(),
        serde_json::to_value(after).unwrap(),
    );
    for field in ["context", "assessment", "packet", "applications", "batches"] {
        assert_eq!(after[field], before[field], "{field}");
    }
}

#[test]
fn authorized_model_searches_keep_manual_detail_private_and_preserve_distinct_bounds() {
    let proposals = [
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"coastal"}]}"#,
        ),
        ("stop", r#"{"reply":"I found saved vacancies.","tools":[]}"#),
    ];
    for reviewed in [false, true] {
        for oversized in [false, true] {
            let f = Fixture::new();
            let listings: Vec<_> = (0..if oversized { 21 } else { 1 })
                .map(|_| {
                    if oversized {
                        manual(
                            &f,
                            Some(FIRST),
                            &format!("Coastal {}", "é".repeat(188)),
                            Some("界".repeat(198)),
                        )
                    } else {
                        manual(&f, Some(FIRST), TITLE, None)
                    }
                })
                .collect();
            let reply = [("stop", r#"{"reply":"I found saved vacancies."}"#)];
            let (session, wire) = if reviewed {
                local_turn_response_in(
                    &f,
                    &reply,
                    Some(SavedVacancySearch {
                        terms: "coastal".into(),
                    }),
                )
            } else {
                local_turn_response_in(&f, &proposals, None)
            };
            let result = session.turns[0]
                .entries
                .iter()
                .find(|entry| entry.kind == "tool_result")
                .unwrap()
                .result
                .as_ref()
                .unwrap();
            let observed = wire.last().unwrap().to_string();
            assert!(!observed.contains("kareero-fixture-synthetic-research-associate-1"));
            assert!(!observed.contains("SYNTHETIC_MANUAL_EXCERPT"));
            assert!(serde_json::to_vec(result).unwrap().len() <= 4096);
            assert_eq!(session.vacancies.len(), if oversized { 20 } else { 1 });
            if oversized && !reviewed {
                assert_eq!(result["outcome"], "result_omitted_from_model");
                assert!(observed.contains("result_omitted_from_model"));
                continue;
            }
            let summaries = result["vacancies"].as_array().unwrap();
            assert!(!summaries.is_empty() && summaries.len() <= 8);
            if oversized {
                assert!(summaries.len() < 8);
                assert_eq!(result["matchCount"], 20);
                assert_eq!(result["matchesMayBeLimited"], true);
            } else {
                assert_eq!(
                    summaries,
                    &[json!({"id":manual_id(&listings[0]),"title":TITLE,
                    "employer":null,"provider":"Manual","observedAt":listings[0].entered_at})]
                );
            }
            for summary in summaries {
                assert_eq!(summary.as_object().unwrap().len(), 5);
                assert!(observed.contains(summary["id"].as_str().unwrap()));
            }
        }
    }
}

#[test]
fn a_new_process_reopens_the_saved_search_and_exact_manual_evidence() {
    let f = Fixture::new();
    let listing = manual(&f, Some(FIRST), TITLE, None);
    let saved = search(&f, "coastal");
    manual(&f, Some(FIRST), "Coastal vacancy saved after search", None);
    let process = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "goal_agent::tests::saved_manual_listings::reopen_saved_search_child",
        ])
        .env("KAREERO_SAVED_SEARCH_TEST_PROFILE", f.root())
        .env(
            "KAREERO_SAVED_SEARCH_TEST_REVISION",
            saved.revision.to_string(),
        )
        .env(
            "KAREERO_SAVED_SEARCH_TEST_LISTING",
            serde_json::to_string(&listing).unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        process.status.success() && String::from_utf8_lossy(&process.stdout).contains("1 passed"),
        "{}",
        String::from_utf8_lossy(&process.stdout)
    );
}

#[test]
#[ignore = "spawned by the saved search cold reopen test"]
fn reopen_saved_search_child() {
    let Some(root) = std::env::var_os("KAREERO_SAVED_SEARCH_TEST_PROFILE") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let listing: ManualListing =
        serde_json::from_str(&std::env::var("KAREERO_SAVED_SEARCH_TEST_LISTING").unwrap()).unwrap();
    let session = Store::new(&root).read(FIRST).unwrap();
    assert_eq!(
        session.revision.to_string(),
        std::env::var("KAREERO_SAVED_SEARCH_TEST_REVISION").unwrap()
    );
    assert_eq!(session.vacancies.len(), 1);
    assert_eq!(session.vacancies[0].id, manual_id(&listing));
    assert_eq!(session.vacancies[0].observed_at, listing.entered_at);
    assert!(session.turns.is_empty() && session.applications.is_empty());
    assert_eq!(
        ListingStore::new(&root)
            .get_for_goal(FIRST, &listing.listing_id)
            .unwrap(),
        Some(listing)
    );
}

#[test]
fn unreadable_manual_storage_refuses_search_and_keeps_previous_results() {
    let f = Fixture::new();
    let saved = f.vacancy(FIRST, "fixture/coastal");
    let before = search(&f, "coastal");
    let manual_path = f.root().join("manual-listings.sqlite3");
    std::fs::write(&manual_path, b"unreadable synthetic store").unwrap();
    let error = update(
        f.root(),
        &FakeMail::default(),
        UpdateInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: before.revision,
            action: UpdateAction::SearchSavedVacancies { terms: "".into() },
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "store_unavailable");
    assert_eq!(f.session(FIRST).revision, before.revision);
    assert_eq!(f.session(FIRST).vacancies[0].id, saved.vacancy_id);
    assert_eq!(
        std::fs::read(&manual_path).unwrap(),
        b"unreadable synthetic store"
    );
    let model = FakeModel {
        replies: Mutex::default(),
        calls: Mutex::default(),
    };
    let reviewed = tauri::async_runtime::block_on(turns::run(
        f.root(),
        &LiveOperations::default(),
        &model,
        RunTurnInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: before.revision,
            model_id: "synthetic-model".into(),
            connection_generation: "original-generation".into(),
            instruction: "Find saved vacancies.".into(),
            context_scope: ContextScope {
                include_session_note: false,
                include_selected_vacancy: false,
            },
            saved_vacancy_search: Some(SavedVacancySearch {
                terms: "coastal".into(),
            }),
        },
    ))
    .unwrap();
    assert_eq!(reviewed.turns[0].status, TurnStatus::ToolUnavailable);
    assert_eq!(reviewed.turns[0].model_calls, 0);
    assert_eq!(reviewed.vacancies[0].id, saved.vacancy_id);
    assert!(model.calls.lock().unwrap().is_empty());
    std::fs::remove_file(manual_path).unwrap();
    assert!(search(&f, "unrelated search").vacancies.is_empty());
}

#[test]
fn entered_packet_cannot_be_used_for_portal_or_mail_delivery() {
    use crate::{
        application_actions::ApplicationForm,
        application_commands,
        application_packet::{self, PacketOperation, PacketVersion, VersionId, evidence_digest},
        assessment_store::evidence_revision,
        packet_export,
        packet_store::PacketStore,
        vacancies::GetInput,
    };

    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    f.review(FIRST, "fixture/delivery-boundary");
    let mut session = f.session(FIRST);
    let ordinary = session.packet.clone().unwrap();
    let packets = PacketStore::new(f.root());
    let saved = packets
        .get(&VersionId {
            goal_id: FIRST.into(),
            vacancy_id: ordinary.vacancy_id.clone(),
            operation_id: ordinary.operation_id.clone().unwrap(),
        })
        .unwrap()
        .unwrap();
    let linked = manual(&f, Some(FIRST), TITLE, None);
    let mail = FakeMail::default();
    for mixed in [false, true] {
        let version = if mixed {
            // Ordinary evidence carrying a false Manual label must be refused at
            // Save and when an otherwise digest-consistent row is found in storage.
            let mut reviewed = saved.reviewed.clone();
            reviewed.source.provider = "Manual".into();
            reviewed.draft.selection.revision = evidence_revision(&reviewed.source).unwrap();
            reviewed.draft.base_version = saved.version;
            let operation = PacketOperation {
                goal_id: FIRST.into(),
                vacancy_id: ordinary.vacancy_id.clone(),
                operation_id: new_id(),
                digest: evidence_digest(&reviewed).unwrap(),
            };
            assert_eq!(
                packets
                    .save(operation.clone(), reviewed.clone())
                    .unwrap_err()
                    .code,
                "store_unavailable"
            );
            let id = VersionId {
                goal_id: operation.goal_id.clone(),
                vacancy_id: operation.vacancy_id.clone(),
                operation_id: operation.operation_id.clone(),
            };
            assert!(packets.get(&id).unwrap().is_none());
            assert_eq!(
                packets.history(FIRST, &ordinary.vacancy_id).unwrap().len(),
                1
            );
            let forged = PacketVersion {
                operation,
                version: saved.version + 1,
                saved_at: saved.saved_at.clone(),
                reviewed,
            };
            {
                let db = rusqlite::Connection::open(f.root().join("application-packets.sqlite3"))
                    .unwrap();
                assert_eq!(
                    db.execute(
                        "INSERT INTO packet_versions(operation,goal,vacancy,version,record) VALUES(?,?,?,?,?)",
                        rusqlite::params![
                            forged.operation.operation_id,
                            forged.operation.goal_id,
                            forged.operation.vacancy_id,
                            forged.version,
                            serde_json::to_string(&forged).unwrap(),
                        ],
                    )
                    .unwrap(),
                    1
                );
            }
            assert_eq!(packets.get(&id).unwrap_err().code, "store_unavailable");
            assert_eq!(
                packets
                    .history(FIRST, &ordinary.vacancy_id)
                    .unwrap_err()
                    .code,
                "store_unavailable"
            );
            forged
        } else {
            // The linked manual listing supports normal local review, save and export.
            let context = application_packet::context(
                f.root(),
                GetInput {
                    goal_id: FIRST.into(),
                    vacancy_id: manual_id(&linked),
                },
            )
            .unwrap();
            let mut draft = saved.reviewed.draft.clone();
            draft.selection = context.postings[0].selection.clone();
            draft.base_version = 0;
            let reviewer = PacketReviews::default();
            let preview = reviewer.preview(f.root(), draft).unwrap();
            assert!(preview.questions.is_empty());
            let version = reviewer.save(f.root(), preview.operation.unwrap()).unwrap();
            assert_eq!(
                version.reviewed.source.manual_observation.as_ref(),
                Some(&linked)
            );
            let id = VersionId {
                goal_id: version.operation.goal_id.clone(),
                vacancy_id: version.operation.vacancy_id.clone(),
                operation_id: version.operation.operation_id.clone(),
            };
            assert_eq!(packets.get(&id).unwrap(), Some(version.clone()));
            let files = packet_export::version_documents(f.root(), &id).unwrap();
            assert_eq!(files.version, version);
            assert!(files.cv.starts_with(b"PK") && files.letter.starts_with(b"PK"));
            version
        };
        let expected = if mixed {
            "store_unavailable"
        } else {
            "manual_listing_read_only"
        };
        assert_eq!(
            captured_packet_attachments(
                f.root(),
                CapturedPacketAttachmentsInput {
                    operation: version.operation.clone(),
                    version: version.version,
                },
            )
            .unwrap_err()
            .code,
            "invalid_selection"
        );
        let operation = version.operation;
        let vacancy = operation.vacancy_id.clone();
        let id = VersionId {
            goal_id: FIRST.into(),
            vacancy_id: vacancy.clone(),
            operation_id: operation.operation_id.clone(),
        };
        assert_eq!(
            tools::posting_identity(&version.reviewed.source)
                .unwrap_err()
                .code,
            "manual_listing_read_only"
        );
        assert_eq!(
            application_commands::review_packet(
                f.root(),
                id.clone(),
                ApplicationForm {
                    name: "Synthetic Applicant".into(),
                    reply_address: "candidate@example.invalid".into(),
                    message: String::new(),
                }
            )
            .err()
            .unwrap(),
            expected
        );
        let before_selection = serde_json::to_value(&session).unwrap();
        assert_eq!(
            tools::use_packet(f.root(), &mut session, &vacancy, &operation.operation_id)
                .unwrap_err()
                .code,
            expected
        );
        assert_eq!(session.packet.as_ref(), Some(&ordinary));
        assert_eq!(serde_json::to_value(&session).unwrap(), before_selection);
        session.packet = Some(Packet {
            vacancy_id: vacancy,
            operation_id: Some(operation.operation_id),
            version: Some(version.version),
            facts: Vec::new(),
            draft: None,
        });
        let before = serde_json::to_value(&session).unwrap();
        assert_eq!(
            delivery::review(
                f.root(),
                &mut session,
                &mail,
                delivery::MailDraft {
                    account_id: "synthetic-account",
                    account_generation: "original-generation",
                    recipient: "hiring@example.invalid",
                    subject: "Research application",
                    body: "Please find my materials attached.",
                    campaign_packet: None,
                    panta_packet: None,
                }
            )
            .unwrap_err()
            .code,
            expected
        );
        assert_eq!(serde_json::to_value(&session).unwrap(), before);
        assert_eq!(mail.accounts.load(Ordering::SeqCst), 0);
        assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
        session.packet = Some(ordinary.clone());
        if mixed {
            assert_eq!(packets.get(&id).unwrap_err().code, "store_unavailable");
        } else {
            assert_eq!(
                packets.get(&id).unwrap().unwrap().operation.operation_id,
                id.operation_id
            );
        }
    }
    assert!(
        crate::application_actions::application_history(f.root())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn persisted_entered_or_missing_packet_has_no_mail_authority() {
    for manual_source in [true, false] {
        let f = Fixture::new();
        f.fact(None, "Independent synthetic research.");
        let app = f.review(FIRST, "fixture/saved-mail-boundary");
        let entered = manual(&f, Some(FIRST), TITLE, None);
        let store = Store::new(f.root());
        let (before, ()) = store
            .checkpoint(FIRST, |_, session| {
                let app = session.application(&app.id)?;
                if manual_source {
                    app.review.vacancy_id = manual_id(&entered);
                } else {
                    app.review.packet_operation_id = new_id();
                }
                app.review_digest = delivery::review_digest(&app.review)?;
                Ok(())
            })
            .unwrap();
        let digest = before.applications[0].review_digest.clone();
        let account_error = if manual_source {
            "manual_listing_read_only"
        } else {
            "stale_packet"
        };
        let recovery_error = if manual_source {
            "manual_listing_read_only"
        } else {
            "packet_not_found"
        };
        let mail = FakeMail::default();
        let live = LiveOperations::default();
        assert_eq!(
            update(
                f.root(),
                &mail,
                UpdateInput {
                    goal_id: FIRST.into(),
                    request_id: new_id(),
                    expected_revision: before.revision,
                    action: UpdateAction::ApproveApplication {
                        application_id: app.id.clone(),
                        review_digest: digest.clone(),
                    },
                }
            )
            .unwrap_err()
            .code,
            account_error
        );
        assert_eq!(
            tauri::async_runtime::block_on(delivery::batch(
                f.root(),
                &live,
                &mail,
                BatchInput {
                    goal_id: FIRST.into(),
                    request_id: new_id(),
                    expected_revision: before.revision,
                    expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(2))
                        .format(&Rfc3339)
                        .unwrap(),
                    applications: vec![BatchItem {
                        application_id: app.id.clone(),
                        review_digest: digest,
                    }],
                }
            ))
            .unwrap_err()
            .code,
            recovery_error
        );
        assert_eq!(f.session(FIRST).revision, before.revision);
        let mandate = new_id();
        let (approved, ()) = store
            .checkpoint(FIRST, |_, session| {
                let app = session.application(&app.id)?;
                app.status = DeliveryStatus::Approved;
                app.mandate_id = Some(mandate.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(
            tauri::async_runtime::block_on(delivery::send(
                f.root(),
                &live,
                &mail,
                SendInput {
                    goal_id: FIRST.into(),
                    request_id: new_id(),
                    expected_revision: approved.revision,
                    application_id: app.id.clone(),
                    mandate_id: mandate,
                }
            ))
            .unwrap_err()
            .code,
            account_error
        );
        assert_eq!(f.session(FIRST).revision, approved.revision);
        let (uncertain, ()) = store
            .checkpoint(FIRST, |_, session| {
                let app = session.application(&app.id)?;
                app.status = DeliveryStatus::Uncertain;
                app.attempt_id = Some(new_id());
                Ok(())
            })
            .unwrap();
        assert_eq!(
            tauri::async_runtime::block_on(delivery::reconcile(
                f.root(),
                &live,
                &mail,
                ReconcileInput {
                    goal_id: FIRST.into(),
                    request_id: new_id(),
                    expected_revision: uncertain.revision,
                    application_id: app.id.clone(),
                }
            ))
            .unwrap_err()
            .code,
            recovery_error
        );
        assert_eq!(
            serde_json::to_value(f.session(FIRST)).unwrap(),
            serde_json::to_value(&uncertain).unwrap()
        );
        assert_eq!(mail.accounts.load(Ordering::SeqCst), 0);
        assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
    }
}
