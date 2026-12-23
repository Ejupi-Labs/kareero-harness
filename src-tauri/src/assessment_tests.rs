use super::*;
use crate::manual_listings::{LinkListing, ListingStore, ManualListing, ReviewedListing};
use crate::{assessment_store as store, vacancy_assessment::*};
use time::Duration;

pub(super) fn entered_listing(
    f: &Fixture,
    goal: Option<&str>,
    excerpt: Option<&str>,
) -> ManualListing {
    let store = ListingStore::new(f.dir.path());
    let saved = store
        .save(ReviewedListing {
            listing_id: uuid::Uuid::new_v4().to_string(),
            title: "Synthetic Research Assistant".into(),
            url: "https://jobs.example.invalid/roles/sample".into(),
            employer: excerpt.map(|_| "Synthetic Laboratory".into()),
            excerpt: excerpt.map(str::to_owned),
        })
        .unwrap();
    match goal {
        Some(goal) => store
            .link(LinkListing {
                listing: saved,
                goal_id: goal.into(),
            })
            .unwrap(),
        None => saved,
    }
}

pub(super) fn manual_scope(goal: &str, item: &ManualListing) -> GetInput {
    GetInput {
        goal_id: goal.into(),
        vacancy_id: format!("manual:{}", item.listing_id),
    }
}

fn manual_criteria(quote: Option<&str>) -> Criteria {
    Criteria {
        placement: None,
        pay: None,
        office: Some(Office {
            maximum: 4,
            evidence: quote.map(|quote| OfficeEvidence {
                quote: quote.into(),
                low: Some(4),
                high: Some(4),
                mandatory_weekly: true,
            }),
        }),
    }
}

#[test]
fn linked_manual_assessment_uses_the_exact_entered_snapshot_and_recovers_cold() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let excerpt = "Work on site in Lausanne. One day a week from home.";
    let entered = entered_listing(&f, Some(FIRST), Some(excerpt));
    let other = entered_listing(&f, Some(SECOND), None);
    let unassigned = entered_listing(&f, None, Some(excerpt));
    let selected = store::choices(dir, manual_scope(FIRST, &entered))
        .unwrap()
        .remove(0);
    let source = serde_json::to_value(&selected.source).unwrap();
    assert_eq!(
        source["manualObservation"],
        serde_json::to_value(&entered).unwrap()
    );
    assert_eq!(source["provider"], "Manual");
    assert_eq!(source["referenceState"], "entered");
    assert_eq!(source["goalId"], FIRST);
    assert_eq!(source["goalTitle"], "Local private goal");
    assert_eq!(source["listingId"], entered.listing_id);
    assert_eq!(source["listingTitle"], entered.title);
    assert_eq!(source["observedAt"], entered.entered_at);
    for key in ["source", "postingIndex", "advertisedType", "lastCheckedAt"] {
        assert!(source[key].is_null());
    }
    assert!(source.get("browserObservation").is_none());
    assert!(source.get("officialSource").is_none());
    for wrong in [
        manual_scope(SECOND, &entered),
        manual_scope(FIRST, &other),
        manual_scope(FIRST, &unassigned),
    ] {
        assert_eq!(
            store::choices(dir, wrong).err().unwrap().code,
            "vacancy_not_found"
        );
    }
    for invalid in [
        format!("manual:{}:extra", entered.listing_id),
        format!("manual:{}", entered.listing_id.to_uppercase()),
    ] {
        assert_eq!(
            store::choices(
                dir,
                GetInput {
                    goal_id: FIRST.into(),
                    vacancy_id: invalid
                }
            )
            .err()
            .unwrap()
            .code,
            "invalid_selection"
        );
    }
    let draft = AssessmentDraft {
        selection: selected.selection,
        criteria: manual_criteria(Some("One day a week from home.")),
    };
    let preview = store::preview(dir, draft.clone()).unwrap();
    assert_eq!(
        preview.findings[0].quote.as_deref(),
        Some("One day a week from home.")
    );
    assert!(preview.findings[0].origin.contains("interpretation"));
    assert!(preview.findings[0].origin.contains("entered"));
    let mut wrong_index = draft.clone();
    wrong_index.selection.posting_index = Some(0);
    assert!(store::preview(dir, wrong_index).is_err());
    let receipt = input(draft, &f);
    assert!(store::check(dir, receipt.clone()).unwrap().is_none());
    assert!(
        store::history(dir, manual_scope(FIRST, &entered))
            .unwrap()
            .is_empty()
    );
    assert!(!dir.join("goal-vacancies.sqlite3").exists());
    let saved = store::save(dir, receipt.clone()).unwrap();
    assert_eq!(store::save(dir, receipt.clone()).unwrap(), saved);
    assert_eq!(
        store::check(dir, receipt.clone()).unwrap(),
        Some(saved.clone())
    );
    assert!(
        store::history(dir, manual_scope(SECOND, &other))
            .unwrap()
            .is_empty()
    );
    let mut changed = receipt;
    changed.draft.criteria.office.as_mut().unwrap().maximum = 3;
    assert_eq!(
        store::save(dir, changed).unwrap_err().code,
        "assessment_conflict"
    );
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &format!("{module}::read_entered_assessment_from_disk"),
        ])
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &saved).unwrap();
    let reopened = child.wait_with_output().unwrap();
    assert!(
        reopened.status.success() && String::from_utf8_lossy(&reopened.stdout).contains("1 passed")
    );
    let db = Connection::open(dir.join("goal-vacancies.sqlite3")).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM vacancies", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM browser_assessments", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(!dir.join("swiss-listing-access").exists());
}

#[test]
#[ignore = "read-only child of the manual assessment reopen test"]
fn read_entered_assessment_from_disk() {
    let expected: Assessment = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    let selection = &expected.request.draft.selection;
    assert_eq!(
        store::check(&dir, expected.request.clone()).unwrap(),
        Some(expected.clone())
    );
    assert_eq!(
        store::history(
            &dir,
            GetInput {
                goal_id: selection.goal_id.clone(),
                vacancy_id: selection.vacancy_id.clone()
            }
        )
        .unwrap(),
        vec![expected]
    );
}

#[test]
fn manual_assessment_rejects_unentered_quotes_and_provider_fields() {
    let f = Fixture::new();
    let dir = f.dir.path();
    for excerpt in [None, Some("One day a week from home.")] {
        let listing = entered_listing(&f, Some(FIRST), excerpt);
        let selection = store::choices(dir, manual_scope(FIRST, &listing))
            .unwrap()
            .remove(0)
            .selection;
        let mut draft = AssessmentDraft {
            selection,
            criteria: manual_criteria(None),
        };
        let unknown = store::preview(dir, draft.clone()).unwrap();
        assert_eq!(unknown.findings[0].outcome, "unknown");
        assert!(unknown.findings[0].quote.is_none());
        draft.criteria = manual_criteria(Some("One day every week from home."));
        assert_eq!(
            store::preview(dir, draft.clone()).unwrap_err().code,
            "invalid_criteria"
        );
        draft.criteria = Criteria {
            placement: Some(Placement {
                wanted: "internship".into(),
                evidence: PlacementEvidence::Advertised,
            }),
            pay: None,
            office: None,
        };
        assert_eq!(
            store::preview(dir, draft).unwrap_err().code,
            "invalid_criteria"
        );
    }
    assert!(!dir.join("goal-vacancies.sqlite3").exists());
}

#[test]
fn manual_and_provider_assessments_share_operation_conflicts_without_first_row_fallback() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let provider = f.keep(&f.search(FIRST));
    let provider_request = input(draft(&provider, &f), &f);
    let saved = store::save(dir, provider_request.clone()).unwrap();
    let database = Connection::open(dir.join("goal-vacancies.sqlite3")).unwrap();
    let original: String = database
        .query_row(
            "SELECT record FROM vacancy_assessments WHERE operation_id=?",
            [&provider_request.operation_id],
            |r| r.get(0),
        )
        .unwrap();
    let manual = entered_listing(&f, Some(FIRST), None);
    let selection = store::choices(dir, manual_scope(FIRST, &manual))
        .unwrap()
        .remove(0)
        .selection;
    let mut request = input(
        AssessmentDraft {
            selection,
            criteria: manual_criteria(None),
        },
        &f,
    );
    let manual_saved = store::save(dir, request.clone()).unwrap();
    request.operation_id = provider_request.operation_id.clone();
    assert_eq!(
        store::save(dir, request).unwrap_err().code,
        "assessment_conflict"
    );
    let same_bytes: String = database
        .query_row(
            "SELECT record FROM vacancy_assessments WHERE operation_id=?",
            [&provider_request.operation_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(same_bytes, original);
    assert_eq!(
        store::check(dir, provider_request.clone()).unwrap(),
        Some(saved)
    );
    let mut colliding = manual_saved;
    colliding.request.operation_id = provider_request.operation_id.clone();
    database.execute("INSERT INTO browser_assessments(operation_id,goal_id,vacancy_id,record) VALUES(?,?,?,?)",
        rusqlite::params![provider_request.operation_id, FIRST, colliding.request.draft.selection.vacancy_id, serde_json::to_string(&colliding).unwrap()]).unwrap();
    assert_eq!(
        store::check(dir, provider_request.clone())
            .unwrap_err()
            .code,
        "store_unavailable"
    );
    assert_eq!(
        store::save(dir, provider_request).unwrap_err().code,
        "store_unavailable"
    );
    assert_eq!(
        store::history(dir, scope(&provider)).unwrap_err().code,
        "store_unavailable"
    );
    assert_eq!(
        store::history(dir, manual_scope(FIRST, &manual))
            .unwrap_err()
            .code,
        "store_unavailable"
    );
}

#[test]
fn a_redigested_manual_assessment_cannot_replace_the_original_entered_identity() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let manual = entered_listing(&f, Some(FIRST), None);
    let other = entered_listing(&f, Some(FIRST), None);
    let selection = store::choices(dir, manual_scope(FIRST, &manual))
        .unwrap()
        .remove(0)
        .selection;
    let saved = store::save(
        dir,
        input(
            AssessmentDraft {
                selection,
                criteria: manual_criteria(None),
            },
            &f,
        ),
    )
    .unwrap();
    let mut corrupted = serde_json::to_value(&saved).unwrap();
    corrupted["preview"]["source"]["manualObservation"] = serde_json::to_value(other).unwrap();
    let mut malformed: Assessment = serde_json::from_value(corrupted).unwrap();
    malformed.request.draft.selection.revision =
        store::evidence_revision(&malformed.preview.source).unwrap();
    Connection::open(dir.join("goal-vacancies.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE browser_assessments SET record=? WHERE operation_id=?",
            rusqlite::params![
                serde_json::to_string(&malformed).unwrap(),
                saved.request.operation_id
            ],
        )
        .unwrap();
    assert_eq!(
        store::history(dir, manual_scope(FIRST, &manual))
            .unwrap_err()
            .code,
        "store_unavailable"
    );
    assert_eq!(
        store::check(dir, malformed.request.clone())
            .unwrap_err()
            .code,
        "store_unavailable"
    );
}

pub(super) fn sent_browser_listing(
    f: &Fixture,
    excerpt: Option<&str>,
) -> listing_inbox::SavedListing {
    let listing: listing_inbox::Listing = serde_json::from_value(json!({
        "schemaVersion": 1,
        "title": "Browser research placement",
        "employer": null,
        "excerpt": excerpt,
        "observedAt": "2026-11-30T12:00:00.001200Z",
        "source": {
            "kind": "odoo-recruitment",
            "origin": "http://127.0.0.1:18669",
            "listingId": "1",
            "originalUrl": "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"
        }
    })).unwrap();
    let id = || uuid::Uuid::new_v4().to_string();
    let send = json!({
        "kind": "SUBMIT", "version": 1, "exchangeId": id(), "operationId": id(),
        "payloadSha256": listing.digest().unwrap(), "payload": listing
    });
    let inbox = listing_inbox::Inbox::new(f.dir.path());
    let response = inbox.exchange(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
        &listing_inbox::Request::decode(send.to_string().as_bytes()).unwrap(),
    );
    assert_eq!(response.outcome, listing_inbox::Outcome::Committed);
    inbox.pending().unwrap().unwrap()
}
pub(super) fn browser_scope(goal: &str, item: &listing_inbox::SavedListing) -> GetInput {
    GetInput {
        goal_id: goal.into(),
        vacancy_id: format!(
            "browser:{}:{}:{}",
            item.commit_receipt_id, item.operation_id, item.payload_sha256
        ),
    }
}
pub(super) fn attach(f: &Fixture, item: &listing_inbox::SavedListing) {
    listing_inbox::Inbox::new(f.dir.path())
        .assign(
            &item.commit_receipt_id,
            &item.operation_id,
            &item.payload_sha256,
            FIRST,
        )
        .unwrap();
}
#[test]
fn only_the_exact_explicitly_attached_browser_observation_can_be_reviewed_saved_and_reopened() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let read = sent_browser_listing(
        &f,
        Some("Six-month internship. Gross base allowance CHF 2,000 per month."),
    );
    let vacancy_db = dir.join("goal-vacancies.sqlite3");
    assert!(
        matches!(store::choices(dir,browser_scope(FIRST,&read)),Err(e) if e.code=="vacancy_not_found")
    );
    assert!(
        matches!(store::history(dir,browser_scope(FIRST,&read)),Err(e) if e.code=="vacancy_not_found")
    );
    assert!(!vacancy_db.exists());
    attach(&f, &read);
    let mut wrong_receipt = read.clone();
    wrong_receipt.commit_receipt_id = uuid::Uuid::new_v4().to_string();
    let mut wrong_send = read.clone();
    wrong_send.operation_id = uuid::Uuid::new_v4().to_string();
    let mut wrong_digest = read.clone();
    wrong_digest.payload_sha256 = "b".repeat(64);
    for incorrect in [wrong_receipt, wrong_send, wrong_digest] {
        assert!(
            matches!(store::choices(dir,browser_scope(FIRST,&incorrect)),Err(e) if e.code=="vacancy_not_found")
        );
    }
    assert!(
        matches!(store::choices(dir,browser_scope(SECOND,&read)),Err(e) if e.code=="vacancy_not_found")
    );
    let current = store::choices(dir, browser_scope(FIRST, &read))
        .unwrap()
        .remove(0);
    assert_eq!(current.source.browser_observation.as_ref(), Some(&read));
    assert_eq!(current.source.observed_at, read.payload.observed_at);
    assert_eq!(current.source.last_checked_at, None);
    assert!(current.source.source.is_none());
    let mut review = AssessmentDraft {
        selection: current.selection.clone(),
        criteria: criteria(),
    };
    let receipt = input(review.clone(), &f);
    assert!(store::check(dir, receipt.clone()).unwrap().is_none());
    let explained = store::preview(dir, review.clone()).unwrap();
    assert!(
        explained.findings[0]
            .origin
            .contains("quoted text appears in the captured browser excerpt")
    );
    assert_eq!(explained.findings[1].outcome, "gap");
    assert!(explained.findings[2].follow_up.is_some());
    review.criteria.placement.as_mut().unwrap().evidence = PlacementEvidence::Advertised;
    assert_eq!(
        store::preview(dir, review).unwrap_err().code,
        "invalid_criteria"
    );
    assert!(
        store::history(dir, browser_scope(FIRST, &read))
            .unwrap()
            .is_empty()
    );
    assert!(!vacancy_db.exists());
    let saved = store::save(dir, receipt.clone()).unwrap();
    assert_eq!(
        store::check(dir, receipt.clone()).unwrap(),
        Some(saved.clone())
    );
    assert_eq!(store::save(dir, receipt).unwrap(), saved);
    assert_eq!(
        store::history(dir, browser_scope(FIRST, &read)).unwrap(),
        vec![saved.clone()]
    );
    assert_eq!(
        saved.preview.source.browser_observation.as_ref(),
        Some(&read)
    );
    // A separate process receives only the expected record and the test's private directory.
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &format!("{module}::read_attached_snapshot_from_disk"),
        ])
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &saved).unwrap();
    let reopened = child.wait_with_output().unwrap();
    assert!(
        reopened.status.success() && String::from_utf8_lossy(&reopened.stdout).contains("1 passed")
    );
    let database = Connection::open(vacancy_db).unwrap();
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM vacancies", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM browser_assessments", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM vacancy_assessments", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(!dir.join("swiss-listing-access").exists());
}

#[test]
#[ignore = "read-only child of the attached-observation reopen test"]
fn read_attached_snapshot_from_disk() {
    let expected: Assessment = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    let item = expected
        .preview
        .source
        .browser_observation
        .as_ref()
        .unwrap();
    let scope = browser_scope(FIRST, item);
    assert_eq!(
        store::check(&dir, expected.request.clone()).unwrap(),
        Some(expected.clone())
    );
    assert_eq!(store::history(&dir, scope).unwrap(), vec![expected]);
    assert!(!dir.join("swiss-listing-access").exists());
}

#[test]
fn first_browser_snapshot_preserves_existing_provider_records_and_conflicts_on_a_reused_operation()
{
    let f = Fixture::new();
    let dir = f.dir.path();
    let v = f.keep(&f.search(FIRST));
    let panta_request = input(draft(&v, &f), &f);
    let provider = store::save(dir, panta_request.clone()).unwrap();
    let raw = || {
        Connection::open(dir.join("goal-vacancies.sqlite3"))
            .unwrap()
            .query_row(
                "SELECT record FROM vacancy_assessments WHERE operation_id=?",
                [&panta_request.operation_id],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
    };
    let before = raw();
    assert!(!before.contains("browserObservation"));
    let read = sent_browser_listing(&f, None);
    attach(&f, &read);
    let selected = store::choices(dir, browser_scope(FIRST, &read))
        .unwrap()
        .remove(0);
    let a = input(
        AssessmentDraft {
            criteria: criteria(),
            selection: selected.selection,
        },
        &f,
    );
    let mut conflict = a.clone();
    conflict.operation_id = panta_request.operation_id.clone();
    assert_eq!(
        store::save(dir, conflict).unwrap_err().code,
        "assessment_conflict"
    );
    let browser = store::save(dir, a.clone()).unwrap();
    assert_eq!(
        browser
            .preview
            .source
            .browser_observation
            .as_ref()
            .unwrap()
            .payload
            .excerpt,
        None
    );
    assert!(
        browser.preview.findings[0]
            .origin
            .contains("does not contain this quotation")
    );
    let mut reverse = panta_request.clone();
    reverse.operation_id = a.operation_id;
    assert_eq!(
        store::save(dir, reverse).unwrap_err().code,
        "assessment_conflict"
    );
    assert_eq!(raw(), before);
    assert_eq!(
        store::history(dir, scope(&v)).unwrap(),
        vec![provider.clone()]
    );
    assert_eq!(store::save(dir, panta_request).unwrap(), provider);
    assert_eq!(
        store::history(dir, browser_scope(FIRST, &read)).unwrap(),
        vec![browser]
    );
    assert_eq!(
        f.service
            .store()
            .get(&v.goal_id, &v.vacancy_id)
            .unwrap()
            .unwrap(),
        v
    );
}

fn scope(v: &SavedVacancy) -> GetInput {
    GetInput {
        goal_id: v.goal_id.clone(),
        vacancy_id: v.vacancy_id.clone(),
    }
}
fn criteria() -> Criteria {
    serde_json::from_value(json!({
        "placement":{"wanted":"internship","evidence":{"kind":"quote","quote":"Six-month internship","value":"internship"}},
        "pay":{"minimum":"2400.00","units":{"currency":"CHF","period":"month","basis":"gross"},
        "evidence":{"quote":"Gross base allowance CHF 2,000 per month.","low":"2000","high":"2000.000",
        "units":{"currency":"CHF","period":"month","basis":"gross"},"exactBase":true}},
        "office":{"maximum":2,"evidence":null}
    })).unwrap()
}
fn draft(v: &SavedVacancy, f: &Fixture) -> AssessmentDraft {
    AssessmentDraft {
        selection: store::choices(f.dir.path(), scope(v))
            .unwrap()
            .remove(0)
            .selection,
        criteria: criteria(),
    }
}
fn input(draft: AssessmentDraft, f: &Fixture) -> SaveAssessment {
    let preview = store::preview(f.dir.path(), draft.clone()).unwrap();
    SaveAssessment {
        draft,
        interpreted_at: preview.interpreted_at,
        operation_id: uuid::Uuid::new_v4().to_string(),
    }
}
#[test]
fn assessment_commands_never_initialize_a_missing_or_foreign_goal_profile() {
    let f = Fixture::new();
    let kept = f.keep(&f.search(FIRST));
    let proposed = draft(&kept, &f);
    let intent = input(proposed.clone(), &f);
    let other = tempfile::tempdir().unwrap();
    let dir = other.path();
    assert_eq!(
        store::choices(dir, scope(&kept)).err().unwrap().code,
        "goal_not_found"
    );
    assert_eq!(
        store::preview(dir, proposed).unwrap_err().code,
        "goal_not_found"
    );
    assert_eq!(
        store::save(dir, intent.clone()).unwrap_err().code,
        "goal_not_found"
    );
    assert_eq!(
        store::check(dir, intent).unwrap_err().code,
        "goal_not_found"
    );
    assert_eq!(
        store::history(dir, scope(&kept)).unwrap_err().code,
        "goal_not_found"
    );
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
}
#[test]
fn explicit_save_restores_the_original_posting_after_update_and_replays_one_exact_operation() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let first = f.keep(&f.search(FIRST));
    let second = f.keep(&f.search(SECOND));
    let now = OffsetDateTime::now_utc() + Duration::seconds(1);
    let mut lead = first.lead.clone();
    let mut b = lead.sources[0].clone();
    b.posting_id = Some("second-posting".into());
    b.source_name = Some("Separate employer".into());
    lead.sources.push(b);
    // A missing link is also part of the revision.
    lead.sources[0].source_url = None;
    let both = f
        .service
        .store()
        .observe(FIRST, &lead, now, false)
        .unwrap()
        .unwrap();
    let original = input(draft(&both, &f), &f);
    assert!(store::history(dir, scope(&both)).unwrap().is_empty());
    assert!(store::check(dir, original.clone()).unwrap().is_none());
    let saved = store::save(dir, original.clone()).unwrap();
    assert_eq!(
        saved
            .preview
            .findings
            .iter()
            .map(|f| f.outcome.as_str())
            .collect::<Vec<_>>(),
        ["match", "gap", "unknown"]
    );
    let mut updated = lead.clone();
    updated.sources[0].source_name = Some("Revised source".into());
    let newer = f
        .service
        .store()
        .observe(FIRST, &updated, now + Duration::seconds(1), false)
        .unwrap()
        .unwrap();
    let mut stale = original.clone();
    stale.operation_id = uuid::Uuid::new_v4().to_string();
    assert_eq!(store::save(dir, stale).unwrap_err().code, "stale_evidence");
    let mut swapped = original.clone();
    swapped.operation_id = uuid::Uuid::new_v4().to_string();
    swapped.draft.selection.posting_index = Some(1);
    assert_eq!(
        store::save(dir, swapped).unwrap_err().code,
        "stale_evidence"
    );
    assert_eq!(store::save(dir, original.clone()).unwrap(), saved);
    assert_eq!(
        store::check(dir, original.clone()).unwrap(),
        Some(saved.clone())
    );
    let mut conflict = original.clone();
    conflict.draft.criteria.office = None;
    assert_eq!(
        store::save(dir, conflict).unwrap_err().code,
        "assessment_conflict"
    );
    let mut foreign = original.clone();
    foreign.draft.selection.goal_id = SECOND.into();
    assert_eq!(
        store::save(dir, foreign).unwrap_err().code,
        "vacancy_not_found"
    );
    assert_eq!(store::history(dir, scope(&second)).unwrap(), vec![]);
    let later = store::save(dir, input(draft(&newer, &f), &f)).unwrap();
    assert_ne!(saved.request.operation_id, later.request.operation_id);
    updated.sources.remove(0);
    f.service
        .store()
        .observe(FIRST, &updated, now + Duration::seconds(2), false)
        .unwrap();
    let again = store::history(dir, scope(&newer)).unwrap();
    assert_eq!(again, vec![later, saved.clone()]);
    assert_eq!(
        again[1].preview.source.source.as_ref().unwrap().source_url,
        None
    );
    assert_eq!(again[1].preview.source.observed_at, both.observed_at);
    assert_ne!(
        again[1]
            .preview
            .source
            .source
            .as_ref()
            .unwrap()
            .source_name
            .as_deref(),
        Some("Separate employer")
    );
}
#[test]
fn exact_amounts_require_matching_currency_period_basis_and_an_unambiguous_range() {
    let f = Fixture::new();
    let kept = f.keep(&f.search(FIRST));
    let mut draft = draft(&kept, &f);
    for (low, high, currency, period, basis, exact, want) in [
        (
            "2400",
            "2400.00000000",
            "CHF",
            "month",
            "gross",
            true,
            "match",
        ),
        (
            "2399.99999999",
            "2399.99999999",
            "CHF",
            "month",
            "gross",
            true,
            "gap",
        ),
        ("2000", "2500", "CHF", "month", "gross", true, "unknown"),
        ("2400", "2400", "EUR", "month", "gross", true, "unknown"),
        ("2400", "2400", "CHF", "year", "gross", true, "unknown"),
        ("2400", "2400", "CHF", "month", "unknown", true, "unknown"),
        ("2400", "2400", "CHF", "month", "gross", false, "unknown"),
        ("", "", "unknown", "unknown", "unknown", false, "unknown"),
    ] {
        let e = draft
            .criteria
            .pay
            .as_mut()
            .unwrap()
            .evidence
            .as_mut()
            .unwrap();
        e.low = low.into();
        e.high = high.into();
        e.units = PayUnits {
            currency: currency.into(),
            period: period.into(),
            basis: basis.into(),
        };
        e.exact_base = exact;
        let p = store::preview(f.dir.path(), draft.clone()).unwrap();
        assert_eq!(p.findings[1].outcome, want);
        assert!(p.findings[1].quote.is_some());
    }
    for (lo, hi) in [
        ("-1", "1"),
        ("1", "0"),
        ("12,5", "12,5"),
        ("", "1"),
        ("2400.", "2401"),
    ] {
        let e = draft
            .criteria
            .pay
            .as_mut()
            .unwrap()
            .evidence
            .as_mut()
            .unwrap();
        e.low = lo.into();
        e.high = hi.into();
        assert_eq!(
            store::preview(f.dir.path(), draft.clone())
                .unwrap_err()
                .code,
            "invalid_criteria"
        );
    }
}
#[test]
fn attendance_uses_required_weekly_bounds_and_employment_uses_an_explicit_placement() {
    let f = Fixture::new();
    let kept = f.keep(&f.search(FIRST));
    let mut draft = draft(&kept, &f);
    for (low, high, mandatory, outcome) in [
        (Some(0), Some(2), true, "match"),
        (Some(3), Some(5), true, "gap"),
        (Some(1), Some(3), true, "unknown"),
        (Some(3), Some(3), false, "unknown"),
        (None, None, true, "unknown"),
    ] {
        draft.criteria.office.as_mut().unwrap().evidence = Some(OfficeEvidence {
            quote: "Office attendance varies.".into(),
            low,
            high,
            mandatory_weekly: mandatory,
        });
        assert_eq!(
            store::preview(f.dir.path(), draft.clone())
                .unwrap()
                .findings[2]
                .outcome,
            outcome
        );
    }
    let evidence = draft
        .criteria
        .office
        .as_mut()
        .unwrap()
        .evidence
        .as_mut()
        .unwrap();
    evidence.low = Some(5);
    evidence.high = Some(3);
    assert_eq!(
        store::preview(f.dir.path(), draft.clone())
            .unwrap_err()
            .code,
        "invalid_criteria"
    );
    let mut lead = kept.lead.clone();
    lead.employment_type = Some("full-time".into());
    let v = f
        .service
        .store()
        .observe(
            FIRST,
            &lead,
            OffsetDateTime::now_utc() + Duration::seconds(5),
            false,
        )
        .unwrap()
        .unwrap();
    let mut c = criteria();
    c.placement = Some(Placement {
        wanted: "permanent".into(),
        evidence: PlacementEvidence::Advertised,
    });
    let source = &store::choices(f.dir.path(), scope(&v)).unwrap()[0].source;
    assert_eq!(compare(source, &c).unwrap()[0].outcome, "unknown");
}
#[test]
fn real_write_contention_preserves_an_uncommitted_review_and_history_failure_is_distinct() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let v = f.keep(&f.search(FIRST));
    let request = input(draft(&v, &f), &f);
    let lock = Connection::open(dir.join("goal-vacancies.sqlite3")).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        store::save(dir, request.clone()).unwrap_err().code,
        "store_unavailable"
    );
    assert!(store::check(dir, request.clone()).unwrap().is_none());
    lock.execute_batch("ROLLBACK").unwrap();
    store::save(dir, request.clone()).unwrap();
    assert_eq!(store::history(dir, scope(&v)).unwrap().len(), 1);
    lock.execute("UPDATE vacancy_assessments SET record='{}'", [])
        .unwrap();
    assert_eq!(
        store::history(dir, scope(&v)).unwrap_err().code,
        "store_unavailable"
    );
}
