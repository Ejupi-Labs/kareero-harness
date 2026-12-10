use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput};
use listing_inbox::{Inbox, Listing, Outcome, Request};
use serde_json::json;
use std::sync::{Arc, Barrier};
use uuid::Uuid;

fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn review() -> ReviewedListing {
    ReviewedListing {
        listing_id: uuid(),
        title: "Assistante – Zürich 🔧".into(),
        url: "HTTPS://example.test/Stage%2fAccès?x=%2F#é".into(),
        employer: None,
        excerpt: Some("Travail — <b>en équipe</b>\n3 jours/semaine".into()),
    }
}
fn goal(directory: &Path) -> String {
    GoalStore::new(directory)
        .create_goal(CreateGoalInput {
            id: uuid(),
            title: "Local role".into(),
            aim: None,
        })
        .unwrap()
        .id
}
fn link(store: &ListingStore, listing: &ManualListing, goal_id: &str) -> Result<ManualListing> {
    store.link(LinkListing {
        listing: listing.clone(),
        goal_id: goal_id.to_owned(),
    })
}

fn goal_listings(store: &ListingStore, goal_id: &str) -> Result<Vec<ManualListing>> {
    let mut rows = Vec::new();
    store.visit_goal_listings(goal_id, |listing| {
        rows.push(listing);
        Ok(())
    })?;
    Ok(rows)
}

#[test]
fn literal_urls_and_reviewed_unicode_text_are_validated_without_rewriting() {
    let dir = tempfile::tempdir().unwrap();
    let store = ListingStore::new(dir.path().join("unopened"));
    for url in [
        "javascript:alert(1)",
        "file:///tmp/listing",
        "https:/only-path",
        "https://",
        "https:///path",
        "https://@example.test/",
        "https://name:password@example.test/",
        "https://example.test/\nabc",
        "https://exa\tmple.test",
        "https://example.test/\u{85}",
        "https://example.test/post ing",
        "https://example.test/post\u{a0}ing",
        "https://example.test/post\u{feff}ing",
        "https://example.test\\@other.test/",
        " https://example.test/",
        "https://example.test/\r",
    ] {
        let input = ReviewedListing {
            url: url.to_owned(),
            ..review()
        };
        assert_eq!(store.save(input), Err(ImportError::InvalidInput), "{url:?}");
    }
    for field in [
        ReviewedListing {
            title: "Job\nname".into(),
            ..review()
        },
        ReviewedListing {
            title: "Job\u{2028}name".into(),
            ..review()
        },
        ReviewedListing {
            employer: Some("A\tB".into()),
            ..review()
        },
        ReviewedListing {
            employer: Some("\u{feff}A".into()),
            ..review()
        },
        ReviewedListing {
            excerpt: Some("A\0B".into()),
            ..review()
        },
        ReviewedListing {
            title: " ".into(),
            ..review()
        },
        ReviewedListing {
            title: "🧭".repeat(201),
            ..review()
        },
        ReviewedListing {
            employer: Some("".into()),
            ..review()
        },
        ReviewedListing {
            employer: Some(" x".into()),
            ..review()
        },
        ReviewedListing {
            excerpt: Some("x".repeat(4001)),
            ..review()
        },
        ReviewedListing {
            url: format!("https://example.test/{}", "x".repeat(2048)),
            ..review()
        },
        ReviewedListing {
            listing_id: "NEW".into(),
            ..review()
        },
    ] {
        assert_eq!(store.save(field), Err(ImportError::InvalidInput));
    }
    assert!(!store.0.exists());
    let mut input = review();
    input.title = "🧭".repeat(200);
    input.employer = Some("É".repeat(200));
    input.excerpt = Some("Stage\tlocale\nprès du lac".into());
    for url in [
        input.url.clone(),
        "http://127.0.0.1:18669/jobs/test?email=a@b".into(),
    ] {
        input.listing_id = uuid();
        input.url = url;
        let result = store.save(input.clone()).unwrap();
        assert!(result.matches_review(&input));
        assert!(result.entered_at.ends_with('Z'));
        assert!(result.goal_id.is_none());
    }
}

#[test]
fn reads_and_failed_links_leave_missing_or_unknown_storage_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let store = ListingStore::new(dir.path().join("unopened"));
    assert_eq!(store.get(&uuid()).unwrap(), None);
    assert!(store.page(None, None).unwrap().listings.is_empty());
    assert!(matches!(
        store.page(Some(&uuid()), None),
        Err(ImportError::NotFound)
    ));
    assert!(!store.0.exists());
    let out = ListingStore::new(dir.path().join("synthetic"))
        .save(review())
        .unwrap();
    assert_eq!(link(&store, &out, &uuid()), Err(ImportError::NotFound));
    assert!(!store.0.exists());
    let explicit = goal(&store.0);
    assert_eq!(link(&store, &out, &explicit), Err(ImportError::NotFound));
    assert!(
        store
            .page(Some(&explicit), None)
            .unwrap()
            .listings
            .is_empty()
    );
    let path = store.0.join(FILE);
    assert!(!path.exists());
    assert!(goal_listings(&store, &explicit).unwrap().is_empty());
    assert_eq!(
        store.get_for_goal(&explicit, &out.listing_id).unwrap(),
        None
    );
    assert!(!path.exists());
    let orphan = store.0.join(format!("{FILE}-journal"));
    fs::write(&orphan, b"existing").unwrap();
    assert_eq!(store.get(&out.listing_id), Err(ImportError::Unavailable));
    assert_eq!(store.save(review()), Err(ImportError::Unavailable));
    assert!(!path.exists());
    assert_eq!(fs::read(orphan).unwrap(), b"existing");
    fs::write(&path, b"existing database of unknown format").unwrap();
    assert_eq!(store.get(&out.listing_id), Err(ImportError::Unavailable));
    assert_eq!(
        goal_listings(&store, &explicit),
        Err(ImportError::Unavailable)
    );
    assert_eq!(
        store.get_for_goal(&explicit, &out.listing_id),
        Err(ImportError::Unavailable)
    );
    assert_eq!(store.save(review()), Err(ImportError::Unavailable));
    assert_eq!(
        fs::read(path).unwrap(),
        b"existing database of unknown format"
    );
}

#[test]
fn scoped_read_reopens_the_exact_linked_listing_and_hides_other_records() {
    let dir = tempfile::tempdir().unwrap();
    let first = goal(dir.path());
    let second = goal(dir.path());
    let store = ListingStore::new(dir.path());
    let original = store
        .save(ReviewedListing {
            excerpt: None,
            ..review()
        })
        .unwrap();
    let linked = link(&store, &original, &first).unwrap();
    let unassigned = store.save(review()).unwrap();

    let reopened = ListingStore::new(dir.path());
    assert_eq!(
        goal_listings(&reopened, &first).unwrap().as_slice(),
        std::slice::from_ref(&linked)
    );
    assert!(goal_listings(&reopened, &second).unwrap().is_empty());
    assert_eq!(
        reopened.get_for_goal(&first, &original.listing_id).unwrap(),
        Some(linked)
    );
    for (goal, listing_id) in [
        (&second, &original.listing_id),
        (&first, &unassigned.listing_id),
        (&first, &uuid()),
    ] {
        assert_eq!(reopened.get_for_goal(goal, listing_id).unwrap(), None);
    }
    assert_eq!(
        reopened.get(&unassigned.listing_id).unwrap(),
        Some(unassigned)
    );
    assert_eq!(
        reopened.get_for_goal(&first, "invalid"),
        Err(ImportError::InvalidInput)
    );
}

#[test]
fn separate_identical_imports_and_a_lost_ack_reopen_exactly_without_replaying() {
    let dir = tempfile::tempdir().unwrap();
    let input = review();
    let second = ReviewedListing {
        listing_id: uuid(),
        ..input.clone()
    };
    let selected = goal(dir.path());
    let other = goal(dir.path());
    let latest = GoalStore::new(dir.path()).get_today().unwrap().recent_goal;
    let (one, two) = {
        let store = ListingStore::new(dir.path());
        let one = store.save(input.clone()).unwrap();
        drop(store.save(second.clone()).unwrap()); // The renderer never receives the second reply.
        let two = store.get(&second.listing_id).unwrap().unwrap();
        assert_eq!(store.save(second.clone()).unwrap(), two);
        (one, two)
    };
    let reopened = ListingStore::new(dir.path());
    assert_eq!(reopened.get(&second.listing_id).unwrap(), Some(two.clone()));
    assert_eq!(
        reopened.page(None, None).unwrap().listings,
        [two.clone(), one.clone()]
    );
    assert_eq!(
        reopened.save(ReviewedListing {
            title: "different".into(),
            ..second
        }),
        Err(ImportError::Conflict)
    );
    let mut changed = two.clone();
    changed.entered_at = "2025-01-01T00:00:00Z".into();
    assert_eq!(
        link(&reopened, &changed, &selected),
        Err(ImportError::Conflict)
    );
    changed = two.clone();
    changed.excerpt = Some("changed text".into());
    assert_eq!(
        link(&reopened, &changed, &selected),
        Err(ImportError::Conflict)
    );
    drop(link(&reopened, &two, &selected).unwrap()); // Lose the Link acknowledgement as well.
    let cold = ListingStore::new(dir.path());
    let assigned = ManualListing {
        goal_id: Some(selected.clone()),
        ..two.clone()
    };
    let before = fs::read(dir.path().join(FILE)).unwrap();
    assert_eq!(cold.get(&two.listing_id).unwrap(), Some(assigned.clone()));
    assert_eq!(
        cold.page(Some(&selected), None)
            .unwrap()
            .listings
            .as_slice(),
        std::slice::from_ref(&assigned)
    );
    assert_eq!(cold.page(None, None).unwrap().listings, [one]);
    assert!(cold.page(Some(&other), None).unwrap().listings.is_empty());
    assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), before);
    assert_eq!(link(&cold, &two, &selected).unwrap(), assigned);
    assert_eq!(link(&cold, &assigned, &selected).unwrap(), assigned);
    assert_eq!(link(&cold, &two, &other), Err(ImportError::Conflict));
    assert_eq!(
        GoalStore::new(dir.path()).get_today().unwrap().recent_goal,
        latest
    );
}

#[test]
fn repeating_a_reviewed_save_after_link_returns_the_same_goal_and_entry_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = ListingStore::new(dir.path());
    let selected = goal(dir.path());
    let input = review();
    let original = store.save(input.clone()).unwrap();
    let assigned = link(&store, &original, &selected).unwrap();
    let reopened = ListingStore::new(dir.path());
    let replayed = reopened.save(input).unwrap();
    assert_eq!(replayed, assigned);
    assert_eq!(replayed.entered_at, original.entered_at);
    assert_eq!(replayed.goal_id.as_deref(), Some(selected.as_str()));
    assert_eq!(
        reopened.page(Some(&selected), None).unwrap().listings,
        [replayed]
    );
    assert!(reopened.page(None, None).unwrap().listings.is_empty());
}

#[test]
fn interrupted_first_publication_leaves_an_absent_or_single_linked_database() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    for phase in ["staged", "published"] {
        let dir = tempfile::Builder::new()
            .prefix("manual-import-start-")
            .tempdir()
            .unwrap();
        let challenge = uuid();
        fs::write(dir.path().join("test-owner"), &challenge).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "manual_listings::tests::first_publication_child",
            ])
            .env("KAREERO_MANUAL_IMPORT_START_CHILD", &challenge)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = serde_json::to_vec(&(dir.path(), phase)).unwrap();
        child.stdin.take().unwrap().write_all(&input).unwrap();
        let status = child.wait_with_output().unwrap();
        assert_eq!(status.status.code(), Some(41), "{status:?}");
        let path = dir.path().join(FILE);
        assert_eq!(path.exists(), phase == "published");
        #[cfg(unix)]
        if path.exists() {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(fs::metadata(&path).unwrap().nlink(), 1);
        }
        let store = ListingStore::new(dir.path());
        assert!(store.page(None, None).unwrap().listings.is_empty());
        let row = store.save(review()).unwrap();
        assert_eq!(store.get(&row.listing_id).unwrap().as_ref(), Some(&row));
    }
}

#[test]
#[ignore = "invoked by the parent first-publication test in its owned temporary directory"]
fn first_publication_child() {
    let Ok(challenge) = std::env::var("KAREERO_MANUAL_IMPORT_START_CHILD") else {
        return;
    };
    assert!(id(&challenge).is_ok());
    let (directory, phase): (PathBuf, String) = serde_json::from_reader(std::io::stdin()).unwrap();
    assert_eq!(directory.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        directory
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("manual-import-start-")
    );
    assert_eq!(
        fs::read_to_string(directory.join("test-owner")).unwrap(),
        challenge
    );
    let store = ListingStore::new(directory);
    let staged = store.stage_database().unwrap();
    match phase.as_str() {
        "staged" => (),
        "published" => ListingStore::publish_database(staged, &store.0.join(FILE)).unwrap(),
        _ => panic!("unexpected publication phase"),
    }
    // End the process without Rust destructors, as at an interrupted first Save.
    std::process::exit(41);
}

#[test]
fn omitted_fields_cannot_stand_in_for_an_explicitly_absent_value() {
    let input = review();
    let json = serde_json::to_value(&input).unwrap();
    assert_eq!(json["employer"], serde_json::Value::Null);
    for missing in ["listingId", "title", "url", "employer", "excerpt"] {
        let mut partial = json.clone();
        partial.as_object_mut().unwrap().remove(missing);
        assert!(serde_json::from_value::<ReviewedListing>(partial).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let row = ListingStore::new(dir.path()).save(input).unwrap();
    let mut link = serde_json::to_value(&row).unwrap();
    link.as_object_mut().unwrap().remove("goalId");
    assert!(serde_json::from_value::<ManualListing>(link).is_err());
}

#[test]
fn a_busy_writer_keeps_the_review_unassigned_and_a_retry_links_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = ListingStore::new(dir.path());
    let chosen = goal(dir.path());
    let row = store.save(review()).unwrap();
    let db = Connection::open(dir.path().join(FILE)).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(store.get(&row.listing_id).unwrap().as_ref(), Some(&row));
    assert_eq!(link(&store, &row, &chosen), Err(ImportError::Unavailable));
    assert_eq!(store.get(&row.listing_id).unwrap().as_ref(), Some(&row));
    db.execute_batch("ROLLBACK").unwrap();
    let confirmed = link(&store, &row, &chosen).unwrap();
    assert_eq!(link(&store, &row, &chosen).unwrap(), confirmed);
    assert_eq!(
        store.page(Some(&chosen), None).unwrap().listings,
        [confirmed]
    );
}

#[test]
fn bounded_pages_keep_the_insertion_order_when_newer_items_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let store = ListingStore::new(dir.path());
    let chosen = goal(dir.path());
    let mut kept = Vec::new();
    for _ in 0..PAGE_SIZE + 3 {
        kept.push(store.save(review()).unwrap());
    }
    let first = store.page(None, None).unwrap();
    let cursor = first.next_after_listing_id.unwrap();
    assert_eq!(first.listings.len(), PAGE_SIZE);
    assert_eq!(cursor, first.listings.last().unwrap().listing_id);
    store.save(review()).unwrap();
    let tail = store.page(None, Some(&cursor)).unwrap();
    assert_eq!(
        tail.listings,
        kept[..3].iter().rev().cloned().collect::<Vec<_>>()
    );
    assert!(tail.next_after_listing_id.is_none());
    assert!(matches!(
        store.page(Some(&chosen), Some(&cursor)),
        Err(ImportError::NotFound)
    ));
}

#[test]
fn simultaneous_first_saves_and_competing_links_preserve_one_observation_and_one_goal() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ListingStore::new(dir.path()));
    let input = review();
    let barrier = Arc::new(Barrier::new(2));
    std::thread::scope(|s| {
        let handles = (0..2)
            .map(|_| {
                let store = store.clone();
                let barrier = barrier.clone();
                let input = input.clone();
                s.spawn(move || {
                    barrier.wait();
                    store.save(input)
                })
            })
            .collect::<Vec<_>>();
        let mut results = handles.into_iter().map(|t| t.join().unwrap().unwrap());
        assert_eq!(results.next(), results.next());
    });
    let row = store.get(&input.listing_id).unwrap().unwrap();
    let a = goal(dir.path());
    let b = goal(dir.path());
    std::thread::scope(|s| {
        let handles = [&a, &b]
            .into_iter()
            .map(|g| {
                let store = store.clone();
                let barrier = barrier.clone();
                let row = row.clone();
                s.spawn(move || {
                    barrier.wait();
                    link(&store, &row, g)
                })
            })
            .collect::<Vec<_>>();
        let results = handles
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(results.contains(&Err(ImportError::Conflict)));
    });
    assert!(store.page(None, None).unwrap().listings.is_empty());
}

#[test]
fn importing_and_linking_preserve_the_occupied_native_slot_and_its_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let listing:Listing=serde_json::from_value(json!({"schemaVersion":1,"title":"Native posting","employer":null,
       "excerpt":null,"observedAt":"2026-11-30T12:00:00Z","source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669",
       "listingId":"1","originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"}})).unwrap();
    let send = json!({"kind":"SUBMIT","version":1,"exchangeId":uuid(),"operationId":uuid(),
        "payloadSha256":listing.digest().unwrap(),"payload":listing});
    let receipt = inbox.exchange(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
        &Request::decode(send.to_string().as_bytes()).unwrap(),
    );
    assert_eq!(receipt.outcome, Outcome::Committed);
    let waiting = inbox.pending().unwrap().unwrap();
    let chosen = goal(dir.path());
    let store = ListingStore::new(dir.path());
    let manual = store.save(review()).unwrap();
    assert_eq!(
        link(&store, &manual, &chosen).unwrap().goal_id,
        Some(chosen.clone())
    );
    let after = Inbox::new(dir.path()).pending().unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(waiting).unwrap()
    );
    assert!(inbox.for_goal(&chosen).unwrap().is_empty());
    let found = ListingStore::new(dir.path())
        .page(Some(&chosen), None)
        .unwrap();
    assert_eq!(found.listings[0].listing_id, manual.listing_id);
    assert_eq!(found.listings[0].entered_at, manual.entered_at);
}
