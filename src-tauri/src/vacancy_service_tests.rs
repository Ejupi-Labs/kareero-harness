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
    let invalid = fixture.service.prepare(PrepareInput::Search {
        goal_id: SECOND.to_owned(),
        terms: String::new(),
        canton: None,
        location: None,
        internship_only: false,
    });
    assert_eq!(invalid.err().unwrap().code, "invalid_brief");
    #[cfg(any(target_os = "linux", windows))]
    assert!(!fixture.dir.path().join("swiss-listing-access").exists());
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
    assert_eq!(outcome.unresolved_leads.len(), 1);
    assert_eq!(outcome.unresolved_leads[0].reasons, ["engagement"]);
    let row = &outcome.unresolved_leads[0].lead;
    let key = row.sources[0].open_key.as_ref().unwrap();
    let input = |goal: &str, listing: &str, source: &str| OpenInput {
        goal_id: goal.into(),
        observation: OpenObservation::Read {
            read_id: outcome.read_id.clone(),
            listing_id: listing.into(),
        },
        source_key: source.into(),
    };
    let mut opened = Vec::new();
    fixture
        .service
        .open_source_with(input(FIRST, "panta/1", key), |url| {
            opened.push(url.to_owned());
            Ok(())
        })
        .unwrap();
    assert_eq!(opened, ["https://careers.example.org/water"]);
    for (goal, listing, source) in [
        (SECOND, "panta/1", key.as_str()),
        (FIRST, "other", key.as_str()),
        (FIRST, "panta/1", "other"),
    ] {
        assert!(
            fixture
                .service
                .open_source_with(input(goal, listing, source), |_| panic!("foreign source"))
                .is_err()
        );
    }
    assert!(
        fixture
            .service
            .keep(KeepInput {
                goal_id: FIRST.into(),
                read_id: outcome.read_id.clone(),
                listing_id: "panta/1".into()
            })
            .is_err()
    );
    assert!(
        fixture
            .service
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
}

#[test]
fn unresolved_source_can_be_explicitly_kept_and_reopened_without_becoming_a_vacancy() {
    let f = Fixture::new();
    let mut body = page();
    body["jobs"][0]
        .as_object_mut()
        .unwrap()
        .remove("location_class");
    let read = f.confirm(&f.prepare(FIRST), 200, body);
    let keep = || KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: read.read_id.clone(),
        listing_id: "panta/1".into(),
        operation_id: "123e4567-e89b-42d3-a456-426614174000".into(),
    };
    let retained = f.service.keep_pending_source(keep()).unwrap();
    assert_eq!(
        f.service.keep_pending_source(keep()).unwrap().id,
        retained.id
    );
    let reopened = VacancyService::new(f.dir.path());
    assert_eq!(
        reopened.keep_pending_source(keep()).unwrap().id,
        retained.id
    );
    assert_eq!(
        reopened
            .list_pending_sources(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .len(),
        1
    );
    assert!(
        reopened
            .list_pending_sources(ListInput {
                goal_id: SECOND.into()
            })
            .unwrap()
            .is_empty()
    );
    assert!(
        reopened
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
    let key = retained.lead.sources[0].open_key.clone().unwrap();
    let open = |goal: &str, source: &str| OpenInput {
        goal_id: goal.into(),
        observation: OpenObservation::Pending {
            pending_id: retained.id.clone(),
        },
        source_key: source.into(),
    };
    let mut url = String::new();
    assert!(
        reopened
            .open_source_with(open(FIRST, &key), |value| {
                url = value.into();
                Ok(())
            })
            .unwrap()
    );
    assert_eq!(url, "https://careers.example.org/water");
    assert!(
        reopened
            .open_source_with(open(SECOND, &key), |_| panic!("wrong goal"))
            .is_err()
    );
    assert!(
        reopened
            .open_source_with(open(FIRST, "foreign"), |_| panic!("wrong source"))
            .is_err()
    );
    verify_pending_in_fresh_process(f.dir.path(), &retained, false);
    let foreign = KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: read.read_id.clone(),
        listing_id: "another".into(),
        operation_id: retained.operation_id.clone(),
    };
    assert_eq!(
        f.service.keep_pending_source(foreign).unwrap_err().code,
        "validation"
    );
    let competing = || KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: read.read_id.clone(),
        listing_id: "panta/1".into(),
        operation_id: "223e4567-e89b-42d3-a456-426614174000".into(),
    };
    assert_eq!(
        f.service.keep_pending_source(competing()).unwrap_err().code,
        "source_already_kept"
    );
    assert!(
        reopened
            .remove_pending_source(PendingSourceInput {
                goal_id: FIRST.into(),
                pending_id: retained.id.clone()
            })
            .unwrap()
    );
    assert!(
        reopened
            .open_source_with(open(FIRST, &key), |_| panic!("deleted source"))
            .is_err()
    );
    verify_pending_in_fresh_process(f.dir.path(), &retained, true);
    assert_eq!(
        reopened.keep_pending_source(keep()).unwrap_err().code,
        "source_removed"
    );
    assert_eq!(
        reopened.keep_pending_source(competing()).unwrap_err().code,
        "source_already_kept"
    );
    let fresh = || KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: read.read_id.clone(),
        listing_id: "panta/1".into(),
        operation_id: "323e4567-e89b-42d3-a456-426614174000".into(),
    };
    assert_eq!(
        reopened.keep_pending_source(fresh()).unwrap_err().code,
        "stale_read"
    );
    let replacement = f.service.keep_pending_source(fresh()).unwrap();
    assert_ne!(replacement.id, retained.id);
    assert!(
        reopened
            .open_source_with(open(FIRST, &key), |_| panic!("old ID revived"))
            .is_err()
    );
}

fn verify_pending_in_fresh_process(
    dir: &std::path::Path,
    retained: &crate::pending_source_store::PendingSource,
    removed: bool,
) {
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &format!("{module}::read_pending_source_in_fresh_process"),
        ])
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &(retained, removed)).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed")
    );
}

#[test]
#[ignore = "test-owned fresh process"]
fn read_pending_source_in_fresh_process() {
    let (expected, removed): (crate::pending_source_store::PendingSource, bool) =
        serde_json::from_reader(std::io::stdin()).unwrap();
    let service = VacancyService::new(std::env::current_dir().unwrap());
    let replay = || KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: expected.read_id.clone(),
        listing_id: expected.lead.listing_id.clone(),
        operation_id: expected.operation_id.clone(),
    };
    if removed {
        assert_eq!(
            service.keep_pending_source(replay()).unwrap_err().code,
            "source_removed"
        );
        assert!(
            service
                .list_pending_sources(ListInput {
                    goal_id: FIRST.into()
                })
                .unwrap()
                .is_empty()
        );
        return;
    }
    assert_eq!(
        service.keep_pending_source(replay()).unwrap().id,
        expected.id
    );
    let rows = service
        .list_pending_sources(ListInput {
            goal_id: FIRST.into(),
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, expected.id);
    assert_eq!(rows[0].lead.listing_id, "panta/1");
    assert_eq!(rows[0].reasons, ["workplace"]);
    assert!(
        service
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
    let key = rows[0].lead.sources[0].open_key.as_ref().unwrap();
    let mut opened = String::new();
    assert!(
        service
            .open_source_with(
                OpenInput {
                    goal_id: FIRST.into(),
                    observation: OpenObservation::Pending {
                        pending_id: expected.id
                    },
                    source_key: key.clone()
                },
                |url| {
                    opened = url.into();
                    Ok(())
                }
            )
            .unwrap()
    );
    assert_eq!(opened, "https://careers.example.org/water");
}

#[test]
fn pending_first_read_waits_for_schema_without_creating_it() {
    use std::{sync::mpsc, time::Duration};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pending-panta-sources-v2.sqlite3");
    std::fs::File::create(&path).unwrap();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            ready_tx.send(()).unwrap();
            let result = crate::pending_source_store::operation(
                dir.path(),
                FIRST,
                "synthetic-read",
                "panta/1",
                "123e4567-e89b-42d3-a456-426614174000",
            );
            result_tx
                .send(result.map(|v| matches!(v, crate::pending_source_store::Existing::Missing)))
                .unwrap();
        });
        ready_rx.recv().unwrap();
        let early = result_rx.recv_timeout(Duration::from_millis(100));
        let waited = matches!(early, Err(mpsc::RecvTimeoutError::Timeout));
        // Only the creator is allowed to initialize the file.
        crate::pending_source_store::connection(dir.path(), true)
            .unwrap()
            .unwrap();
        let result = match early {
            Ok(value) => value,
            Err(_) => result_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        };
        assert!(waited);
        assert!(result.is_ok_and(|missing| missing));
    });
}

#[test]
fn pending_first_read_refuses_stalled_or_invalid_store_without_rewriting() {
    for contents in [&b""[..], &b"not a SQLite database"[..]] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending-panta-sources-v2.sqlite3");
        std::fs::write(&path, contents).unwrap();
        let result = crate::pending_source_store::operation(
            dir.path(),
            FIRST,
            "synthetic-read",
            "panta/1",
            "123e4567-e89b-42d3-a456-426614174000",
        );
        assert!(result.is_err_and(|e| e.code == "store_unavailable"));
        assert_eq!(std::fs::read(path).unwrap(), contents);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pending-panta-sources-v2.sqlite3");
    let db = Connection::open(&path).unwrap();
    db.execute("CREATE TABLE foreign_store(value TEXT)", [])
        .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let result = crate::pending_source_store::operation(
        dir.path(),
        FIRST,
        "synthetic-read",
        "panta/1",
        "123e4567-e89b-42d3-a456-426614174000",
    );
    assert!(result.is_err_and(|e| e.code == "store_unavailable"));
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn concurrent_pending_keeps_fence_the_losing_operation() {
    let f = Fixture::new();
    let mut body = page();
    body["jobs"][0]
        .as_object_mut()
        .unwrap()
        .remove("location_class");
    let read = f.confirm(&f.prepare(FIRST), 200, body);
    let barrier = std::sync::Barrier::new(3);
    let input = |operation: &str| KeepPendingInput {
        goal_id: FIRST.into(),
        read_id: read.read_id.clone(),
        listing_id: "panta/1".into(),
        operation_id: operation.into(),
    };
    let operations = [
        "123e4567-e89b-42d3-a456-426614174000",
        "223e4567-e89b-42d3-a456-426614174000",
    ];
    let outcomes = std::thread::scope(|scope| {
        let threads: Vec<_> = operations
            .iter()
            .map(|operation| {
                let barrier = &barrier;
                let service = &f.service;
                let value = input(operation);
                scope.spawn(move || {
                    barrier.wait();
                    service.keep_pending_source(value)
                })
            })
            .collect();
        barrier.wait();
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outcomes.iter().filter(|v| v.is_ok()).count(), 1);
    assert_eq!(
        outcomes
            .iter()
            .filter(|v| v.as_ref().is_err_and(|e| e.code == "source_already_kept"))
            .count(),
        1
    );
    let winner = outcomes.iter().find_map(|v| v.as_ref().ok()).unwrap();
    let loser = *operations
        .iter()
        .find(|op| **op != winner.operation_id.as_str())
        .unwrap();
    assert!(
        f.service
            .remove_pending_source(PendingSourceInput {
                goal_id: FIRST.into(),
                pending_id: winner.id.clone()
            })
            .unwrap()
    );
    assert_eq!(
        f.service
            .keep_pending_source(input(loser))
            .unwrap_err()
            .code,
        "source_already_kept"
    );
    let new = f
        .service
        .keep_pending_source(input("323e4567-e89b-42d3-a456-426614174000"))
        .unwrap();
    assert_ne!(winner.id, new.id);
    assert_eq!(
        f.service
            .list_pending_sources(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn corrupted_pending_source_is_not_opened_or_listed() {
    let f = Fixture::new();
    let mut body = page();
    body["jobs"][0]
        .as_object_mut()
        .unwrap()
        .remove("location_class");
    let read = f.confirm(&f.prepare(FIRST), 200, body);
    let saved = f
        .service
        .keep_pending_source(KeepPendingInput {
            goal_id: FIRST.into(),
            read_id: read.read_id,
            listing_id: "panta/1".into(),
            operation_id: "123e4567-e89b-42d3-a456-426614174000".into(),
        })
        .unwrap();
    let db = Connection::open(f.dir.path().join("pending-panta-sources-v2.sqlite3")).unwrap();
    let original: String = db
        .query_row(
            "SELECT record FROM pending_sources WHERE id=?1",
            [&saved.id],
            |r| r.get(0),
        )
        .unwrap();
    let mut altered: Value = serde_json::from_str(&original).unwrap();
    altered["lead"]["title"] = json!("Synthetic altered title");
    db.execute(
        "UPDATE pending_sources SET record=?1 WHERE id=?2",
        [&altered.to_string(), &saved.id],
    )
    .unwrap();
    let reopened = VacancyService::new(f.dir.path());
    assert!(
        reopened
            .list_pending_sources(ListInput {
                goal_id: FIRST.into()
            })
            .is_err()
    );
    altered = serde_json::from_str(&original).unwrap();
    altered["lead"]["sources"][0]["sourceUrl"] = json!("https://other.example.org/changed");
    let inconsistent = altered.to_string();
    use sha2::{Digest, Sha256};
    let digest = format!("{:x}", Sha256::digest(inconsistent.as_bytes()));
    db.execute(
        "UPDATE pending_sources SET record=?1,digest=?2 WHERE id=?3",
        [&inconsistent, &digest, &saved.id],
    )
    .unwrap();
    assert!(
        reopened
            .list_pending_sources(ListInput {
                goal_id: FIRST.into()
            })
            .is_err()
    );
    let oversized = "x".repeat(65537);
    db.execute(
        "UPDATE pending_sources SET record=?1 WHERE id=?2",
        [&oversized, &saved.id],
    )
    .unwrap();
    assert!(
        reopened
            .list_pending_sources(ListInput {
                goal_id: FIRST.into()
            })
            .is_err()
    );
    assert!(
        reopened
            .open_source_with(
                OpenInput {
                    goal_id: FIRST.into(),
                    observation: OpenObservation::Pending {
                        pending_id: saved.id
                    },
                    source_key: "foreign".into()
                },
                |_| panic!("corrupt record")
            )
            .is_err()
    );
    assert_eq!(f.count(), 1);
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
    #[cfg(any(target_os = "linux", windows))]
    let provider = f.dir.path().join("swiss-listing-access");
    let stale = f.prepare(FIRST);
    #[cfg(any(target_os = "linux", windows))]
    assert!(!provider.exists());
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
    #[cfg(any(target_os = "linux", windows))]
    assert!(!provider.exists());
    assert!(
        f.service
            .dismiss(ReviewInput {
                goal_id: SECOND.into(),
                review_id: other.review_id
            })
            .unwrap()
    );
    #[cfg(any(target_os = "linux", windows))]
    assert!(!provider.exists());
    let abandoned = f.prepare(FIRST);
    let Fixture { dir, service } = f;
    drop(service);
    let reopened = VacancyService::new(dir.path());
    let input = ReviewInput {
        goal_id: FIRST.into(),
        review_id: abandoned.review_id,
    };
    assert_eq!(
        tauri::async_runtime::block_on(reopened.confirm_fixture(input, 200, vec![]))
            .unwrap_err()
            .code,
        "stale_review"
    );
    #[cfg(any(target_os = "linux", windows))]
    assert!(!provider.exists());
    assert!(!dir.path().join("goal-vacancies.sqlite3").exists());
}

#[test]
fn an_unreadable_goal_store_on_confirm_reports_that_nothing_was_sent() {
    let f = Fixture::new();
    let review = f.prepare(FIRST);
    let goals = f.dir.path().join("goals.sqlite3");
    assert!(goals.exists());
    std::fs::write(&goals, b"not a SQLite database").unwrap();
    let refused = tauri::async_runtime::block_on(f.service.confirm_fixture(
        ReviewInput {
            goal_id: FIRST.into(),
            review_id: review.review_id,
        },
        200,
        vec![],
    ));
    assert_eq!(refused.unwrap_err().code, "store_unavailable_not_sent");
    assert_eq!(f.count(), 0);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn a_partial_provider_directory_appearing_after_preview_refuses_the_original_confirmation() {
    let f = Fixture::new();
    let review = f.prepare(FIRST);
    let provider = f.dir.path().join("swiss-listing-access");
    assert!(!provider.exists());
    std::fs::create_dir(&provider).unwrap();
    let outcome = f.confirm(&review, 200, page());
    assert_eq!(outcome.error_code, Some("store_unavailable_not_sent"));
    assert!(outcome.leads.is_empty());
    let replay = ReviewInput {
        goal_id: FIRST.into(),
        review_id: review.review_id,
    };
    assert_eq!(
        tauri::async_runtime::block_on(f.service.confirm_fixture(replay, 200, vec![]))
            .unwrap_err()
            .code,
        "stale_review"
    );
    assert_eq!(std::fs::read_dir(provider).unwrap().count(), 0);
    assert!(!f.dir.path().join("goal-vacancies.sqlite3").exists());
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

#[test]
fn a_fresh_process_cannot_recover_the_next_page_from_an_unretained_read() {
    let fixture = Fixture::new();
    let first = fixture.prepare(FIRST);
    let mut body = page();
    body["has_more"] = json!(true);
    body["next_offset"] = json!(7);
    let observed = fixture.confirm(&first, 200, body);
    assert!(observed.can_read_next);
    let review = fixture
        .service
        .prepare(PrepareInput::NextPage {
            goal_id: FIRST.to_owned(),
            from_read_id: observed.read_id.clone(),
        })
        .unwrap();
    assert_eq!(review.operation, "next_page");
    assert!(
        review
            .fields
            .iter()
            .any(|field| field.name == "offset" && field.value == "7")
    );
    assert_eq!(fixture.count(), 1);
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &format!("{module}::check_unretained_page_in_a_fresh_process"),
        ])
        .current_dir(fixture.dir.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &observed.read_id).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed")
    );
    assert_eq!(fixture.count(), 1);
}

#[test]
#[ignore = "test-owned fresh process"]
fn check_unretained_page_in_a_fresh_process() {
    let read_id: String = serde_json::from_reader(std::io::stdin()).unwrap();
    let service = VacancyService::new(std::env::current_dir().unwrap());
    for goal in [FIRST, SECOND] {
        let error = service
            .prepare(PrepareInput::NextPage {
                goal_id: goal.to_owned(),
                from_read_id: read_id.clone(),
            })
            .err()
            .unwrap();
        assert_eq!(error.code, "stale_read");
        assert!(
            service
                .list(ListInput {
                    goal_id: goal.into()
                })
                .unwrap()
                .vacancies
                .is_empty()
        );
    }
}
