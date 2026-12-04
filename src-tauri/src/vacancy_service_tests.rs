use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput};
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "assessment_tests.rs"]
mod assessment_tests;
#[path = "packet_tests.rs"]
mod packet_tests;

const FIRST: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const SECOND: &str = "8be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";

#[test]
fn checking_an_unknown_goal_leaves_a_fresh_profile_empty() {
    let dir = tempfile::tempdir().unwrap();
    let service = VacancyService::new(dir.path());
    let result = service.list(ListInput {
        goal_id: FIRST.to_owned(),
    });
    assert_eq!(result.err().unwrap().code, "goal_not_found");
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn an_invalid_replacement_preserves_the_previously_reviewed_request() {
    let fixture = Fixture::new();
    let review = fixture.prepare(FIRST);
    let rejected = fixture.service.prepare(PrepareInput::NextPage {
        goal_id: SECOND.to_owned(),
        from_read_id: "missing-read".to_owned(),
    });
    assert_eq!(rejected.err().unwrap().code, "stale_read");
    assert_eq!(fixture.count(), 0);
    let returned = fixture.confirm(&review, 200, page());
    assert_eq!(returned.goal_id, FIRST);
    assert_eq!(fixture.count(), 1);
}

struct Fixture {
    dir: TempDir,
    service: VacancyService,
}
impl Fixture {
    fn new() -> Self {
        Self::in_directory(tempfile::tempdir().unwrap())
    }
    fn in_directory(dir: TempDir) -> Self {
        let goals = GoalStore::new(dir.path());
        for id in [FIRST, SECOND] {
            goals
                .create_goal(CreateGoalInput {
                    id: id.to_owned(),
                    title: "Local private goal".to_owned(),
                    aim: Some("Private goal note".to_owned()),
                })
                .unwrap();
        }
        Self {
            service: VacancyService::new(dir.path()),
            dir,
        }
    }
    fn count(&self) -> i64 {
        let p = self
            .dir
            .path()
            .join("swiss-listing-access/request-budget.sqlite3");
        if !p.exists() {
            return 0;
        }
        Connection::open(p)
            .unwrap()
            .query_row("SELECT count(*) FROM attempts", [], |r| r.get(0))
            .unwrap()
    }
    fn prepare(&self, goal: &str) -> VacancyReview {
        self.service
            .prepare(PrepareInput::Search {
                goal_id: goal.to_owned(),
                terms: "environmental".to_owned(),
                canton: None,
                location: Some(Geography::PhysicalCh),
                internship_only: true,
            })
            .unwrap()
    }
    fn confirm(&self, review: &VacancyReview, status: u16, body: Value) -> ReadOutcome {
        tauri::async_runtime::block_on(self.service.confirm_fixture(
            ReviewInput {
                goal_id: review.goal_id.clone(),
                review_id: review.review_id.clone(),
            },
            status,
            serde_json::to_vec(&body).unwrap(),
        ))
        .unwrap()
    }
    fn search(&self, goal: &str) -> ReadOutcome {
        let review = self.prepare(goal);
        self.confirm(&review, 200, page())
    }
    fn keep(&self, read: &ReadOutcome) -> SavedVacancy {
        self.service
            .keep(KeepInput {
                goal_id: read.goal_id.clone(),
                read_id: read.read_id.clone(),
                listing_id: "panta/1".to_owned(),
            })
            .unwrap()
    }
    fn detail(&self, read: &ReadOutcome, status: u16, body: Value) -> ReadOutcome {
        let review = self
            .service
            .prepare(PrepareInput::Detail {
                goal_id: read.goal_id.clone(),
                from_read_id: read.read_id.clone(),
                listing_id: "panta/1".to_owned(),
            })
            .unwrap();
        assert_eq!(review.fields.len(), 1);
        assert_eq!(
            (&*review.fields[0].name, &*review.fields[0].value),
            ("id", "panta/1")
        );
        self.confirm(&review, status, body)
    }
    fn get(&self, goal: &str, id: &str) -> Option<SavedVacancy> {
        self.service
            .get(GetInput {
                goal_id: goal.to_owned(),
                vacancy_id: id.to_owned(),
            })
            .unwrap()
    }
}
fn page() -> Value {
    json!({"count":null,"page_count":1,"limit":5,"offset":0,"has_more":false,"next_offset":null,"snapshot_at":"2026-10-10T00:00:00Z",
    "query":"environmental","interpreted_terms":["environmental"],"query_truncated":false,
    "jobs":[{"id":"panta/1","title":"Water quality intern","company":"Synthetic lab","location_class":"physical_ch","employment_type":"Internship","source_enabled":true,"matched_posting_id":"lab1",
    "source_name":"Synthetic employer board","source_id":"lab","source_url":"https://careers.example.org/water","source_freshness":"stale","verified_open_at":"2026-10-08T09:00:00Z"}]})
}

#[test]
fn missing_internship_evidence_remains_partial_at_service_boundary() {
    let fixture = Fixture::new();
    let mut body = page();
    body["jobs"][0]
        .as_object_mut()
        .unwrap()
        .remove("employment_type");
    let outcome = fixture.confirm(&fixture.prepare(FIRST), 200, body);
    assert_eq!(outcome.status, "partial");
    assert_eq!(outcome.unresolved, Some(1));
    assert!(outcome.leads.is_empty());
    assert!(!outcome.can_read_detail);
}

#[test]
fn provider_bad_request_exposes_only_closed_diagnostics() {
    let fixture = Fixture::new();
    let outcome = fixture.confirm(&fixture.prepare(FIRST), 400,
        json!({"error":{"code":"invalid_request","message":"limit must be an integer.","request_id":"synthetic-request"}}));
    assert_eq!(outcome.status, "failed");
    assert_eq!(outcome.error_code, Some("invalid_brief"));
    let wire = serde_json::to_value(outcome).unwrap();
    assert_eq!(wire["providerDiagnostic"]["code"], "invalid_request");
    assert_eq!(wire["providerDiagnostic"]["parameter"], "limit");
    assert!(!wire.to_string().contains("limit must be an integer"));
    assert!(!wire.to_string().contains("synthetic-request"));
}
fn detail(title: &str, active: bool) -> Value {
    json!({"job":{"id":"panta/1","title":title,"location_class":"physical_ch","active":active},
       "postings":[{"id":"lab1","source_id":"lab","source_url":"https://careers.example.org/water","availability":if active{"open"}else{"closed"},"active":active}], "countries":[]})
}
#[test]
fn goal_review_is_local_only_and_old_or_cross_goal_confirmations_cannot_read() {
    let f = Fixture::new();
    let stale = f.prepare(FIRST);
    assert_eq!(f.count(), 0);
    assert!(
        !serde_json::to_string(&stale)
            .unwrap()
            .contains("Private goal")
    );
    let other = f.prepare(SECOND);
    for input in [
        ReviewInput {
            goal_id: FIRST.into(),
            review_id: stale.review_id,
        },
        ReviewInput {
            goal_id: FIRST.into(),
            review_id: other.review_id.clone(),
        },
    ] {
        assert_eq!(
            tauri::async_runtime::block_on(f.service.confirm_fixture(input, 200, vec![]))
                .unwrap_err()
                .code,
            "stale_review"
        );
    }
    assert!(
        f.service
            .dismiss(ReviewInput {
                goal_id: SECOND.into(),
                review_id: other.review_id
            })
            .unwrap()
    );
    assert_eq!(f.count(), 0);
}
#[test]
fn explicitly_kept_vacancy_reopens_from_the_same_goal_without_an_http_read() {
    let f = Fixture::new();
    let result = f.search(FIRST);
    assert_eq!(result.status, "matches");
    assert_eq!(result.goal_id, FIRST);
    assert_eq!(result.snapshot_at.as_deref(), Some("2026-10-10T00:00:00Z"));
    assert!(result.can_read_detail);
    assert!(
        f.service
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
    assert_eq!(
        f.service
            .keep(KeepInput {
                goal_id: SECOND.into(),
                read_id: result.read_id.clone(),
                listing_id: "panta/1".into()
            })
            .unwrap_err()
            .code,
        "stale_read"
    );
    let saved = f.keep(&result);
    assert_eq!(saved, f.keep(&result));
    assert_eq!(saved.provider, "Panta");
    assert_eq!(saved.lead.sources[0].source_id.as_deref(), Some("lab"));
    assert_eq!(
        saved.lead.sources[0].verified_open_at.as_deref(),
        Some("2026-10-08T09:00:00Z")
    );
    assert_ne!(saved.observed_at.as_str(), "2026-10-08T09:00:00Z");
    assert!(f.get(SECOND, &saved.vacancy_id).is_none());
    let other = f.keep(&f.search(SECOND));
    assert_ne!(other.vacancy_id, saved.vacancy_id);
    let count = f.count();
    let reopened = VacancyService::new(f.dir.path());
    assert_eq!(
        reopened
            .get(GetInput {
                goal_id: FIRST.into(),
                vacancy_id: saved.vacancy_id.clone()
            })
            .unwrap(),
        Some(saved)
    );
    assert_eq!(
        reopened
            .list(ListInput {
                goal_id: SECOND.into()
            })
            .unwrap()
            .vacancies,
        vec![other]
    );
    assert_eq!(f.count(), count);
}
#[test]
fn details_mark_changed_or_inactive_and_an_old_keep_cannot_revert_them() {
    let f = Fixture::new();
    let first = f.search(FIRST);
    let original = f.keep(&first);
    let changed = f.detail(&first, 200, detail("Water quality field intern", true));
    assert_eq!(changed.status, "detail");
    let revised = f.get(FIRST, &original.vacancy_id).unwrap();
    assert_eq!(revised.state, ObservationState::Changed);
    assert_eq!(revised.lead.title, "Water quality field intern");
    assert_eq!(revised, f.keep(&first));
    let current = f.search(FIRST);
    f.detail(&current, 200, detail("Water quality field intern", false));
    let inactive = f.get(FIRST, &original.vacancy_id).unwrap();
    assert_eq!(inactive.state, ObservationState::Inactive);
    assert_eq!(inactive.lead.active_in_index, Some(false));
    assert_eq!(f.count(), 4);
}

#[test]
fn closed_source_does_not_assert_an_inactive_vacancy_without_index_evidence() {
    let f = Fixture::new();
    let mut body = page();
    body["jobs"][0]["availability"] = json!("closed");
    let read = f.confirm(&f.prepare(FIRST), 200, body);
    let kept = f.keep(&read);
    assert_eq!(kept.lead.sources[0].availability, "closed");
    assert_eq!(kept.lead.active_in_index, None);
    assert_eq!(kept.state, ObservationState::Observed);
    let mut expanded = detail("Water quality intern", true);
    expanded["job"].as_object_mut().unwrap().remove("active");
    expanded["postings"] = json!([
        {"id":"lab1","source_id":"lab","availability":"closed"},
        {"id":"agency2","source_id":"agency","availability":"open"}
    ]);
    let observed = f.detail(&read, 200, expanded);
    let current = &observed.leads[0];
    assert_eq!(current.sources[0].availability, "closed");
    assert_eq!(current.sources[1].availability, "open");
    assert!(!current.inactive());
    assert_eq!(
        f.get(FIRST, &kept.vacancy_id).unwrap().state,
        ObservationState::Changed
    );
}
#[test]
fn missing_detail_preserves_last_source_evidence_and_never_marks_it_closed() {
    let f = Fixture::new();
    let first = f.search(FIRST);
    let original = f.keep(&first);
    let failure = f.detail(&first, 404, json!({"error":{"code":"not_found"}}));
    assert_eq!(failure.status, "failed");
    assert_eq!(failure.error_code, Some("missing_detail"));
    assert_eq!(failure.loaded, None);
    let saved = f.get(FIRST, &original.vacancy_id).unwrap();
    assert_eq!(saved.state, ObservationState::Unavailable);
    assert_eq!(
        saved.last_check_error_code.as_deref(),
        Some("missing_detail")
    );
    assert_eq!(saved.lead, original.lead);
    assert_eq!(saved.observed_at, original.observed_at);
    assert_eq!(saved.last_checked_at, failure.received_at);
}
#[test]
fn empty_failures_and_a_durable_rate_limit_produce_distinct_goal_results() {
    let f = Fixture::new();
    let review = f.prepare(FIRST);
    let mut empty = page();
    empty["page_count"] = json!(0);
    empty["jobs"] = json!([]);
    let completed = f.confirm(&review, 200, empty);
    assert_eq!((completed.status, completed.loaded), ("empty", Some(0)));
    let denied = f.confirm(&f.prepare(FIRST), 403, json!({}));
    assert_eq!(denied.error_code, Some("access_refused"));
    assert_eq!(denied.loaded, None);
    let limited = f.confirm(&f.prepare(FIRST), 429, json!({}));
    assert!(limited.can_retry && limited.retry_after_ms.is_some());
    let calls = f.count();
    let service = VacancyService::new(f.dir.path());
    let review = service
        .prepare(PrepareInput::Search {
            goal_id: SECOND.into(),
            terms: "developer".into(),
            canton: None,
            location: None,
            internship_only: false,
        })
        .unwrap();
    let refused = tauri::async_runtime::block_on(service.confirm_fixture(
        ReviewInput {
            goal_id: SECOND.into(),
            review_id: review.review_id,
        },
        200,
        vec![],
    ))
    .unwrap();
    assert_eq!(refused.error_code, Some("wait_until"));
    assert_eq!(f.count(), calls);
    let retried = service
        .prepare(PrepareInput::Retry {
            goal_id: SECOND.into(),
            from_read_id: refused.read_id,
        })
        .unwrap();
    assert!(retried.retry);
    assert_eq!(f.count(), calls);
}

#[test]
fn observed_detail_survives_a_busy_store_and_can_be_kept_after_release_without_rereading() {
    let f = Fixture::new();
    let first = f.search(FIRST);
    let initial = f.keep(&first);
    let locked = Connection::open(f.dir.path().join("goal-vacancies.sqlite3")).unwrap();
    locked.execute_batch("BEGIN IMMEDIATE").unwrap();
    let observation = f.detail(&first, 200, detail("Water and air intern", true));
    assert_eq!(observation.status, "detail");
    assert_eq!(observation.local_update, Some("unconfirmed"));
    assert_eq!(observation.leads[0].title, "Water and air intern");
    locked.execute_batch("ROLLBACK").unwrap();
    assert_eq!(f.get(FIRST, &initial.vacancy_id), Some(initial.clone()));
    let updated = f.keep(&observation);
    assert_eq!(updated.vacancy_id, initial.vacancy_id);
    assert_eq!(updated.state, ObservationState::Changed);
    assert_eq!(
        updated.previous_observation.as_ref().unwrap().lead,
        initial.lead
    );
    assert_eq!(f.count(), 2);
}

#[test]
fn unknown_vacancy_schema_and_mismatched_stored_owner_are_rejected_without_affecting_goals() {
    let f = Fixture::new();
    let kept = f.keep(&f.search(FIRST));
    let native = Connection::open(f.dir.path().join("goal-vacancies.sqlite3")).unwrap();
    native.pragma_update(None, "user_version", 9).unwrap();
    assert_eq!(
        f.service
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap_err()
            .code,
        "store_unavailable"
    );
    assert_eq!(
        native
            .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        9
    );
    native.pragma_update(None, "user_version", 1).unwrap();
    let mut invalid = kept.clone();
    invalid.goal_id = SECOND.into();
    native
        .execute(
            "UPDATE vacancies SET record=?1 WHERE vacancy_id=?2",
            rusqlite::params![serde_json::to_string(&invalid).unwrap(), kept.vacancy_id],
        )
        .unwrap();
    assert_eq!(
        f.service
            .get(GetInput {
                goal_id: FIRST.into(),
                vacancy_id: kept.vacancy_id
            })
            .unwrap_err()
            .code,
        "store_unavailable"
    );
    assert_eq!(
        GoalStore::new(f.dir.path()).get_goal(SECOND).unwrap().title,
        "Local private goal"
    );
}

#[test]
fn renderer_contract_accepts_only_the_declared_fields_and_keeps_source_dates_utc() {
    let search = json!({"operation":"search","goalId":FIRST,"terms":"research","location":"physical_ch","canton":"BS","internshipOnly":false});
    assert!(serde_json::from_value::<PrepareInput>(search.clone()).is_ok());
    let mut extra = search;
    extra["notes"] = json!("private");
    assert!(serde_json::from_value::<PrepareInput>(extra).is_err());
    let f = Fixture::new();
    let mut result = page();
    result["jobs"][0]["verified_open_at"] = json!("2026-10-08T11:00:00+02:00");
    let reply = f.confirm(&f.prepare(FIRST), 200, result);
    let wire = serde_json::to_value(reply).unwrap();
    assert_eq!(wire["goalId"], FIRST);
    assert_eq!(
        wire["leads"][0]["sources"][0]["verifiedOpenAt"],
        "2026-10-08T09:00:00Z"
    );
    assert_eq!(wire["canReadDetail"], true);
    assert_eq!(wire["canReadNext"], false);
}

#[test]
fn original_source_opens_only_for_the_exact_displayed_listing_and_goal() {
    let f = Fixture::new();
    let mut body = page();
    body["jobs"][0]["job_url"] = json!("https://index.example.org/listing/1");
    let read = f.confirm(&f.prepare(FIRST), 200, body);
    let lead = &read.leads[0];
    let posting_key = lead.sources[0].open_key.as_deref().unwrap();
    let job_key = lead.job_open_key.as_deref().unwrap();
    let read_input = |goal: &str, listing: &str, key: &str| OpenInput {
        goal_id: goal.into(),
        observation: OpenObservation::Read {
            read_id: read.read_id.clone(),
            listing_id: listing.into(),
        },
        source_key: key.into(),
    };
    for (key, expected) in [
        (posting_key, "https://careers.example.org/water"),
        (job_key, "https://index.example.org/listing/1"),
    ] {
        let mut opened = Vec::new();
        assert!(
            f.service
                .open_source_with(read_input(FIRST, "panta/1", key), |url| {
                    opened.push(url.to_owned());
                    Ok(())
                })
                .unwrap()
        );
        assert_eq!(opened, [expected]);
    }
    for (goal, listing, key) in [
        (SECOND, "panta/1", posting_key),
        (FIRST, "another", posting_key),
        (FIRST, "panta/1", "https://other.example.org"),
    ] {
        assert!(
            f.service
                .open_source_with(read_input(goal, listing, key), |_| panic!(
                    "unexpected handoff"
                ))
                .is_err()
        );
    }
    assert_eq!(
        f.service
            .open_source_with(read_input(FIRST, "panta/1", posting_key), |_| Err(
                std::io::Error::other("no handler")
            ))
            .unwrap_err()
            .code,
        "open_unavailable"
    );
    let kept = f.keep(&read);
    let saved_input = |goal: &str, key: &str| OpenInput {
        goal_id: goal.into(),
        observation: OpenObservation::Saved {
            vacancy_id: kept.vacancy_id.clone(),
        },
        source_key: key.into(),
    };
    let reopened = VacancyService::new(f.dir.path());
    assert!(
        reopened
            .open_source_with(saved_input(FIRST, posting_key), |url| {
                assert_eq!(url, "https://careers.example.org/water");
                Ok(())
            })
            .unwrap()
    );
    assert!(
        reopened
            .open_source_with(saved_input(SECOND, posting_key), |_| panic!(
                "cross-goal open"
            ))
            .is_err()
    );
    assert_eq!(f.count(), 1);
    let mut detail = detail("Water quality intern", true);
    detail["postings"][0]["source_url"] = json!("https://careers.example.org/new");
    detail["countries"] = json!([{"country_code":"CH","eligibility_type":"physical","evidence":"Listed workplace","updated_at":"2026-10-10T01:00:00+01:00"}]);
    let updated = f.detail(&read, 200, detail);
    assert_eq!(
        updated.leads[0].countries[0].updated_at.as_deref(),
        Some("2026-10-10T00:00:00Z")
    );
    assert_eq!(
        reopened
            .open_source_with(saved_input(FIRST, posting_key), |_| panic!("stale link"))
            .unwrap_err()
            .code,
        "source_unavailable"
    );
    let exact = updated.leads[0].sources[0].open_key.as_deref().unwrap();
    assert!(
        reopened
            .open_source_with(saved_input(FIRST, exact), |url| {
                assert_eq!(url, "https://careers.example.org/new");
                Ok(())
            })
            .unwrap()
    );
    assert_eq!(f.count(), 2);
}

#[test]
fn missing_unsafe_or_tampered_link_is_inert_even_with_a_previously_valid_key() {
    let f = Fixture::new();
    let saved = f.keep(&f.search(FIRST));
    let key = saved.lead.sources[0].open_key.clone().unwrap();
    let db = Connection::open(f.dir.path().join("goal-vacancies.sqlite3")).unwrap();
    for value in [
        None,
        Some("file:///C:/Windows"),
        Some("https://127.0.0.1/"),
        Some("https://person:token@careers.example.org/job"),
    ] {
        let mut altered = saved.clone();
        altered.lead.sources[0].source_url = value.map(str::to_owned);
        db.execute(
            "UPDATE vacancies SET record=?1 WHERE vacancy_id=?2",
            rusqlite::params![serde_json::to_string(&altered).unwrap(), saved.vacancy_id],
        )
        .unwrap();
        let input = OpenInput {
            goal_id: FIRST.into(),
            observation: OpenObservation::Saved {
                vacancy_id: saved.vacancy_id.clone(),
            },
            source_key: key.clone(),
        };
        assert_eq!(
            f.service
                .open_source_with(input, |_| panic!("unsafe source"))
                .unwrap_err()
                .code,
            "source_unavailable"
        );
    }
    let forged = json!({"goalId":FIRST,"observation":{"kind":"saved","vacancyId":saved.vacancy_id},"sourceKey":key,"url":"https://other.example.org/"});
    assert!(serde_json::from_value::<OpenInput>(forged).is_err());
    assert_eq!(f.count(), 1);
}

#[test]
fn reading_without_a_kept_vacancy_creates_no_store_and_preserves_orphan_journals() {
    let f = Fixture::new();
    let read = f.search(FIRST);
    let path = f.dir.path().join("goal-vacancies.sqlite3");
    let list = || {
        f.service.list(ListInput {
            goal_id: FIRST.into(),
        })
    };
    assert!(list().unwrap().vacancies.is_empty());
    assert!(!path.exists());
    let result = f.detail(&read, 200, detail("Water quality intern", true));
    assert_eq!(result.local_update, Some("not_kept"));
    assert!(!path.exists());
    let orphan = f.dir.path().join("goal-vacancies.sqlite3-journal");
    std::fs::write(&orphan, b"existing journal").unwrap();
    assert_eq!(list().unwrap_err().code, "store_unavailable");
    let kept = f.service.keep(KeepInput {
        goal_id: FIRST.into(),
        read_id: read.read_id,
        listing_id: "panta/1".into(),
    });
    assert_eq!(kept.unwrap_err().code, "store_unavailable");
    assert_eq!(std::fs::read(orphan).unwrap(), b"existing journal");
    assert!(!path.exists());
}
