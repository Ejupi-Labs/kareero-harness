mod competing_removal;
mod lost_reply;
mod next_page;
mod original_profile;
mod recovery_final_decisions;
mod recovery_process;

use super::*;
use crate::{
    pending_source_store,
    saved_goal_entries::{RetainedRowKind, RetainedRowReference, RetainedRowStatus},
    vacancy_store::VacancyStore,
};
use panta_source::{RetainedDispatchStatus, RetainedForgetStatus};
use std::io::{BufRead, BufReader, Write};
use std::time::Duration;
use tauri::ipc::{InvokeResponseBody, IpcResponse};

struct FirstPage {
    owner: Arc<Entries>,
    entry: Uuid,
    selection: (Uuid, Uuid),
    listener: tokio::net::TcpListener,
}

struct Shown {
    display: Uuid,
    saved: RetainedRowReference,
    pending: RetainedRowReference,
    when: String,
}

fn released(owner: &Entries, caller: &Caller, handle: Uuid, selection: (Uuid, Uuid)) -> Shown {
    let computed = owner
        .compute_first_result(caller, handle, selection)
        .unwrap();
    let (response, display, actions) = owner
        .release_first_with_actions(caller, handle, selection, computed)
        .unwrap();
    let InvokeResponseBody::Json(body) = response.body().unwrap() else {
        panic!("expected the original page")
    };
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    let result = &value["result"];
    assert_eq!(result["status"], "page");
    assert_eq!(actions.len(), 2);
    let [saved, pending]: [RetainedRowReference; 2] = actions.try_into().unwrap();
    assert_eq!(saved.kind, RetainedRowKind::SaveMatch);
    assert_eq!(pending.kind, RetainedRowKind::KeepSource);
    assert_eq!(saved.listing, "native-original");
    assert_eq!(pending.listing, "native-unresolved");
    assert_eq!(
        saved.listing,
        result["leads"][0]["listingId"].as_str().unwrap()
    );
    assert_eq!(
        pending.listing,
        result["unresolvedLeads"][0]["lead"]["listingId"]
            .as_str()
            .unwrap()
    );
    assert_ne!(saved.operation, pending.operation);
    for row in [&saved, &pending] {
        assert_eq!((row.collection, row.consent), selection);
        assert_eq!(row.operation.get_version_num(), 4);
        assert!(!body.contains(&row.operation.to_string()));
    }
    Shown {
        display,
        saved,
        pending,
        when: result["receivedAt"].as_str().unwrap().to_owned(),
    }
}

async fn first_page(f: &Fixture, agent: bool) -> FirstPage {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(f._temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let caller = &f.caller;
    fs::remove_dir_all(caller.profile.join("swiss-listing-access")).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let owner = Arc::new(Entries::default());
    let entry = open_first_search(f, &owner, agent);
    let reviewed = owner
        .review_retained_first(caller, entry, first_fields("synthetic engineer", true))
        .unwrap()
        .unwrap();
    let selection = (reviewed.collection, reviewed.consent);
    let waiter = owner
        .confirm_retained_fixture(
            caller,
            entry,
            reviewed.consent,
            listener.local_addr().unwrap(),
        )
        .unwrap();
    // Before the first poll, an unresolved debit has no row authority.
    let waiting = owner
        .compute_first_result(caller, entry, selection)
        .unwrap();
    let (_, display, actions) = owner
        .release_first_with_actions(caller, entry, selection, waiting)
        .unwrap();
    assert!(actions.is_empty());
    assert!(
        owner
            .inspect_displayed_next(caller, entry, display, |_| panic!("unsettled first page"))
            .is_err()
    );
    let (client, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let socket = client.into_std().unwrap();
    let reply = std::thread::spawn(move || {
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(
            line,
            "GET /api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship HTTP/1.1\r\n"
        );
        while line != "\r\n" {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        }
        let body = r#"{"count":null,"page_count":2,"limit":5,"offset":0,"has_more":true,"next_offset":18,"snapshot_at":"2026-12-01T10:00:00Z","query":"synthetic engineer","interpreted_terms":["synthetic","engineer"],"query_truncated":false,"jobs":[{"id":"native-original","title":"Synthetic role","source_enabled":true,"location_class":"physical_ch","employment_type":"Internship","job_url":"https://example.invalid/match","source_url":"https://example.invalid/match"},{"id":"native-unresolved","title":"Synthetic lead","source_enabled":true,"location_class":"physical_ch","job_url":"https://example.invalid/unresolved","source_url":"https://example.invalid/unresolved"}]}"#;
        write!(&socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    });
    assert_eq!(waiter.wait().await, RetainedDispatchStatus::Settled);
    reply.join().unwrap();
    FirstPage {
        owner,
        entry,
        selection,
        listener,
    }
}

async fn no_more_reads(page: &FirstPage) {
    assert!(
        tokio::time::timeout(Duration::from_millis(100), page.listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn each_deliberate_keep_needs_its_original_released_row_and_survives_forget() {
    use RetainedRowStatus::*;
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let entry = page.entry;
        let owner = &page.owner;
        let original = original_files(&caller.profile);
        let old = released(owner, caller, entry, page.selection);
        let view = released(owner, caller, entry, page.selection);
        assert_eq!(view.saved.goal, f.first);
        assert_eq!(view.pending.goal, f.first);
        let apply =
            |r: &RetainedRowReference| owner.keep_retained_row(caller, entry, view.display, r);
        let check = |r: &RetainedRowReference| owner.check_retained_row(caller, entry, r);
        for row in [&view.saved, &view.pending] {
            assert_eq!(check(row).unwrap(), Missing);
        }
        assert!(
            owner
                .keep_retained_row(caller, entry, old.display, &old.saved)
                .is_err()
        );
        assert!(apply(&old.pending).is_err());
        let mut mixed = view.saved.clone();
        mixed.kind = RetainedRowKind::KeepSource;
        assert!(apply(&mixed).is_err());
        let mut other = view.pending.clone();
        other.listing = view.saved.listing.clone();
        assert!(apply(&other).is_err());
        other = view.saved.clone();
        other.operation = Uuid::new_v4();
        assert!(apply(&other).is_err());
        let removal = owner
            .review_retained_forget(caller, entry, view.display)
            .unwrap();
        assert!(apply(&view.saved).is_err());
        owner
            .cancel_retained_forget(caller, entry, view.display, removal.reference)
            .unwrap();
        assert_eq!(original_files(&caller.profile), original);
        let provider = caller.profile.join("swiss-listing-access");
        let debit = original_files(&provider);
        assert_eq!(apply(&view.saved).unwrap(), Saved);
        assert!(apply(&view.saved).is_err());
        assert_eq!(check(&view.pending).unwrap(), Missing);
        assert_eq!(apply(&view.pending).unwrap(), SourceKept);
        assert!(apply(&view.pending).is_err());
        let goal = f.first.to_string();
        let store = VacancyStore::new(&caller.profile);
        let saved = store
            .get(&goal, &VacancyStore::id(&goal, &view.saved.listing))
            .unwrap()
            .unwrap();
        assert_eq!(saved.observed_at, view.when);
        assert_eq!(saved.lead.listing_id, view.saved.listing);
        assert!(
            store
                .get(&goal, &VacancyStore::id(&goal, &view.pending.listing))
                .unwrap()
                .is_none()
        );
        let sources = pending_source_store::list(&caller.profile, &goal).unwrap();
        assert_eq!(sources.len(), 1);
        let source = &sources[0];
        assert_eq!(source.observed_at, view.when);
        assert_eq!(
            source.read_id,
            format!(
                "panta-retained-first:{}:{}",
                page.selection.0, page.selection.1
            )
        );
        assert_eq!(source.operation_id, view.pending.operation.to_string());
        assert_eq!(source.lead.listing_id, view.pending.listing);
        assert_eq!(source.reasons, ["engagement"]);
        let next = released(owner, caller, entry, page.selection);
        assert_eq!(
            owner
                .keep_retained_row(caller, entry, next.display, &next.pending)
                .unwrap(),
            SourceAlreadyKept
        );
        assert_eq!(check(&view.pending).unwrap(), SourceKept);
        assert_eq!(check(&next.pending).unwrap(), SourceAlreadyKept);
        assert_eq!(original_files(&provider), debit);
        let removal = owner
            .review_retained_forget(caller, entry, next.display)
            .unwrap();
        assert_eq!(
            owner
                .confirm_retained_forget(caller, entry, next.display, removal.reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        owner.teardown("main");
        let cold = Entries::default();
        let handle = open_first_search(&f, &cold, !agent);
        assert!(cold.list(caller, handle, || ()).unwrap().rows.is_empty());
        let after = original_files(&caller.profile);
        let inspect = |row: &RetainedRowReference| cold.check_retained_row(caller, handle, row);
        for _ in 0..2 {
            assert_eq!(inspect(&view.saved).unwrap(), Saved);
            assert_eq!(inspect(&view.pending).unwrap(), SourceKept);
            assert_eq!(inspect(&next.pending).unwrap(), SourceAlreadyKept);
            assert_eq!(inspect(&old.pending).unwrap(), Missing);
        }
        assert_eq!(original_files(&caller.profile), after);
        assert!(pending_source_store::remove(&caller.profile, &goal, &source.id).unwrap());
        assert_eq!(inspect(&view.pending).unwrap(), SourceRemoved);
        assert_eq!(inspect(&next.pending).unwrap(), SourceAlreadyKept);
        assert_eq!(inspect(&view.saved).unwrap(), Saved);
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn removal_by_another_owner_or_changed_scope_rejects_both_kinds_of_retained_action() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let owner = &page.owner;
        let view = released(owner, caller, page.entry, page.selection);
        let other = Entries::default();
        let foreign = f.open(&other, f.other);
        assert!(
            other
                .check_retained_row(caller, foreign, &view.saved)
                .is_err()
        );
        let independent = Entries::default();
        let entry = open_first_search(&f, &independent, !agent);
        let original = released(&independent, caller, entry, page.selection);
        let review = independent
            .review_retained_forget(caller, entry, original.display)
            .unwrap();
        assert_eq!(
            independent
                .confirm_retained_forget(caller, entry, original.display, review.reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        let bytes = original_files(&caller.profile);
        for row in [&view.saved, &view.pending] {
            assert!(
                owner
                    .keep_retained_row(caller, page.entry, view.display, row)
                    .is_err()
            );
            assert_eq!(
                owner.check_retained_row(caller, page.entry, row).unwrap(),
                RetainedRowStatus::Missing
            );
        }
        assert_eq!(original_files(&caller.profile), bytes);
        owner.teardown("main");
        assert!(
            owner
                .check_retained_row(caller, page.entry, &view.pending)
                .is_err()
        );
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn retained_eligibility_validates_the_original_protected_pair_without_sending() {
    for agent in [false, true] {
        let f = Fixture::new();
        let page = first_page(&f, agent).await;
        let probe = || {
            page.owner
                .compute_retained_eligibility(&f.caller, page.entry)
                .and_then(|pending| {
                    page.owner
                        .release_retained_eligibility(&f.caller, page.entry, pending)
                })
        };
        let before = original_files(&f.caller.profile);
        assert_eq!(probe().unwrap(), RetainedEligibility::Protected);
        assert_eq!(original_files(&f.caller.profile), before);

        let pending = page
            .owner
            .compute_retained_eligibility(&f.caller, page.entry)
            .unwrap();
        let provider = f.caller.profile.join("swiss-listing-access");
        let displaced = f._temp.path().join("protected-provider");
        fs::rename(&provider, &displaced).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&provider).unwrap();
        assert!(probe().is_err());
        fs::remove_dir(&provider).unwrap();
        fs::rename(&displaced, &provider).unwrap();
        assert!(
            page.owner
                .release_retained_eligibility(&f.caller, page.entry, pending)
                .is_err()
        );
        assert_eq!(original_files(&f.caller.profile), before);
        let ledger = provider.join("request-budget-v3.sqlite3");
        let mut invalid = fs::read(&ledger).unwrap();
        assert_eq!(&invalid[..16], b"SQLite format 3\0");
        invalid[0] = 0;
        fs::write(&ledger, invalid).unwrap();
        let corrupt = original_files(&f.caller.profile);
        assert!(probe().is_err());
        assert_eq!(original_files(&f.caller.profile), corrupt);
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn deliberate_display_wire_binds_exact_rows_and_removal_without_exporting_custody() {
    use crate::retained_entries::display_requests::{
        DisplayFirstInput, DisplayInput, ForgetCheckInput, ForgetInput, RowInput, cancel_forget,
        check_forget, confirm_forget, dismiss_display, display_first, keep_row, review_forget,
    };
    use serde_json::{Value, json};

    for agent in [false, true] {
        let f = Fixture::new();
        let page = first_page(&f, agent).await;
        let entries = page.owner.as_ref();
        let caller = &f.caller;
        let current_caller = || Ok(caller.clone());
        let entry = page.entry;
        let selection = json!({
            "entry": entry, "collection": page.selection.0, "originalRead": page.selection.1
        });
        let open = || {
            display_first(
                entries,
                caller,
                current_caller,
                serde_json::from_value(selection.clone()).unwrap(),
            )
            .unwrap()
        };
        let row = |display: &Value, operation: &Value, kind: &str| -> RowInput {
            serde_json::from_value(json!({
                "entry": entry, "display": display, "operation": operation, "kind": kind
            }))
            .unwrap()
        };
        let forget = |display: &Value, operation: &Value| -> ForgetInput {
            serde_json::from_value(json!({
                "entry": entry, "display": display, "operation": operation
            }))
            .unwrap()
        };
        let shown = |display: &Value| -> DisplayInput {
            serde_json::from_value(json!({ "entry": entry, "display": display })).unwrap()
        };
        let first = open();
        let replacement = open();
        let (old, current) = (&first["display"], &replacement["display"]);
        assert_ne!(old, current);
        assert!(dismiss_display(entries, caller, current_caller, shown(old)).is_err());

        let actions = replacement["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 2);
        let matched = &actions[0];
        let pending = &actions[1];
        assert_eq!(matched["kind"], "saveMatch");
        assert_eq!(pending["kind"], "keepSource");
        assert_eq!(
            matched["listingId"],
            replacement["result"]["leads"][0]["listingId"]
        );
        assert_eq!(
            pending["listingId"],
            replacement["result"]["unresolvedLeads"][0]["lead"]["listingId"]
        );
        assert_eq!(matched.as_object().unwrap().len(), 3);
        assert_eq!(pending.as_object().unwrap().len(), 3);
        assert_eq!(replacement.as_object().unwrap().len(), 5);
        assert_eq!(replacement["canForget"], true);
        assert!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &first["actions"][0]["operation"], "saveMatch")
            )
            .is_err()
        );
        assert!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &matched["operation"], "keepSource")
            )
            .is_err()
        );

        let removal = review_forget(entries, caller, current_caller, shown(current)).unwrap();
        assert_eq!(removal.as_object().unwrap().len(), 4);
        assert_eq!(
            removal["scope"],
            json!({
                "collection": page.selection.0, "originalRead": page.selection.1, "pages": 1
            })
        );
        assert!(review_forget(entries, caller, || Err(Unavailable), shown(current)).is_err());
        assert!(
            confirm_forget(
                entries,
                caller,
                current_caller,
                forget(old, &removal["operation"])
            )
            .is_err()
        );
        assert!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &matched["operation"], "saveMatch")
            )
            .is_err()
        );
        assert!(
            cancel_forget(
                entries,
                caller,
                current_caller,
                forget(current, &matched["operation"])
            )
            .is_err()
        );
        cancel_forget(
            entries,
            caller,
            current_caller,
            forget(current, &removal["operation"]),
        )
        .unwrap();

        assert_eq!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &matched["operation"], "saveMatch")
            )
            .unwrap(),
            "saved"
        );
        assert_eq!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &pending["operation"], "keepSource")
            )
            .unwrap(),
            "sourceKept"
        );
        assert!(
            keep_row(
                entries,
                caller,
                current_caller,
                row(current, &matched["operation"], "saveMatch")
            )
            .is_err()
        );
        let next = review_forget(entries, caller, current_caller, shown(current)).unwrap();
        assert!(
            confirm_forget(
                entries,
                caller,
                current_caller,
                forget(current, &removal["operation"])
            )
            .is_err()
        );
        assert_eq!(
            confirm_forget(
                entries,
                caller,
                current_caller,
                forget(current, &next["operation"])
            )
            .unwrap(),
            "confirmed"
        );
        assert!(dismiss_display(entries, caller, current_caller, shown(current)).is_err());
        let removal_check = || {
            serde_json::from_value::<ForgetCheckInput>(json!({
                "entry": entry, "collection": page.selection.0, "originalRead": page.selection.1,
                "operation": next["operation"]
            }))
            .unwrap()
        };
        assert!(check_forget(entries, caller, || Err(Unavailable), removal_check()).is_err());
        assert_eq!(
            check_forget(entries, caller, current_caller, removal_check()).unwrap(),
            "confirmed"
        );

        assert!(
            serde_json::from_value::<DisplayFirstInput>(json!([
                entry,
                page.selection.0,
                page.selection.1
            ]))
            .is_err()
        );
        assert!(serde_json::from_value::<DisplayInput>(json!([entry, current])).is_err());
        assert!(
            serde_json::from_value::<ForgetInput>(json!([entry, current, next["operation"]]))
                .is_err()
        );
        assert!(
            serde_json::from_value::<ForgetCheckInput>(json!([
                entry,
                page.selection.0,
                page.selection.1,
                next["operation"]
            ]))
            .is_err()
        );
        assert!(
            serde_json::from_value::<RowInput>(json!([
                entry,
                current,
                matched["operation"],
                "saveMatch"
            ]))
            .is_err()
        );
        assert!(serde_json::from_value::<RowInput>(json!({
            "entry": entry, "display": current, "operation": matched["operation"], "kind": {"saveMatch":null}
        })).is_err());

        let mut forbidden = selection.clone();
        forbidden["goal"] = json!(f.first);
        assert!(serde_json::from_value::<DisplayFirstInput>(forbidden).is_err());
        assert!(serde_json::from_value::<RowInput>(json!({
            "entry": entry, "display": current, "operation": matched["operation"], "kind": "saveMatch",
            "listingId": matched["listingId"]
        })).is_err());
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn older_protected_first_page_grants_no_forget_affordance() {
    use crate::retained_entries::display_requests::{DisplayInput, display_first, review_forget};
    use serde_json::json;
    let f = Fixture::new();
    let page = first_page(&f, false).await;
    let caller = &f.caller;
    let current_caller = || Ok(caller.clone());

    // Fixture-only conversion to the recognized original unindexed schema.
    // Preserve the main inode, first-page bytes and every other table.
    let ledger = caller
        .profile
        .join("swiss-listing-access/request-budget-v3.sqlite3");
    let db =
        Connection::open_with_flags(ledger, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=OFF;
         PRAGMA legacy_alter_table=ON;
         PRAGMA journal_mode=PERSIST;
         BEGIN IMMEDIATE;
         DROP INDEX active_collections_by_goal;
         ALTER TABLE retained_collections RENAME TO indexed_collections;
         CREATE TABLE retained_collections (
        collection TEXT PRIMARY KEY NOT NULL CHECK(length(collection)=36),
        goal TEXT NOT NULL CHECK(length(goal)=36),
        brief TEXT NOT NULL UNIQUE CHECK(length(brief)=36),
        provider TEXT NOT NULL CHECK(provider='Panta'),
        header BLOB NOT NULL CHECK(length(header) BETWEEN 1 AND 4096),
        created INTEGER NOT NULL CHECK(created>=0)
    ) STRICT;
         INSERT INTO retained_collections SELECT collection,goal,brief,provider,header,created
             FROM indexed_collections;
         DROP TABLE indexed_collections;
         CREATE INDEX collections_by_goal ON retained_collections(goal,created,collection);
         COMMIT;",
    )
    .unwrap();
    db.close().unwrap();

    let display = display_first(
        &page.owner,
        caller,
        current_caller,
        serde_json::from_value(json!({
            "entry": page.entry, "collection": page.selection.0, "originalRead": page.selection.1
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(display["result"]["status"], "page");
    assert_eq!(display["canForget"], false);
    let input: DisplayInput = serde_json::from_value(json!({
        "entry": page.entry, "display": display["display"]
    }))
    .unwrap();
    assert!(review_forget(&page.owner, caller, current_caller, input).is_err());
    no_more_reads(&page).await;
}

#[tokio::test]
async fn durable_destination_check_reopens_by_operation_after_forget_without_a_row_reference() {
    use RetainedRowStatus::*;
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let view = released(&page.owner, caller, page.entry, page.selection);
        let saved = view.saved.operation;
        let pending = view.pending.operation;
        assert!(
            page.owner
                .list_retained_recovery(caller, page.entry)
                .unwrap()
                .is_empty()
        );
        assert!(
            page.owner
                .check_retained_recovery(caller, page.entry, saved)
                .is_err()
        );
        assert_eq!(
            page.owner
                .keep_retained_row_losing_fixture_reply(
                    caller,
                    page.entry,
                    view.display,
                    &view.saved,
                )
                .unwrap(),
            Uncertain
        );
        assert_eq!(
            page.owner
                .keep_retained_row_losing_fixture_reply(
                    caller,
                    page.entry,
                    view.display,
                    &view.pending,
                )
                .unwrap(),
            Uncertain
        );
        let removal = page
            .owner
            .review_retained_forget(caller, page.entry, view.display)
            .unwrap();
        assert_eq!(
            page.owner
                .confirm_retained_forget(caller, page.entry, view.display, removal.reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        drop(view);
        page.owner.teardown("main");
        let cold = Entries::default();
        let other = f.open(&cold, f.other);
        assert!(
            cold.list_retained_recovery(caller, other)
                .unwrap()
                .is_empty()
        );
        assert!(cold.check_retained_recovery(caller, other, saved).is_err());
        let entry = open_first_search(&f, &cold, !agent);
        let records = cold.list_retained_recovery(caller, entry).unwrap();
        assert_eq!(records.len(), 2);
        assert!(records.contains(&(saved, RetainedRowKind::SaveMatch)));
        assert!(records.contains(&(pending, RetainedRowKind::KeepSource)));
        let before = original_files(&caller.profile);
        for _ in 0..2 {
            assert_eq!(
                cold.check_retained_recovery(caller, entry, saved).unwrap(),
                Saved
            );
            assert_eq!(
                cold.check_retained_recovery(caller, entry, pending)
                    .unwrap(),
                SourceKept
            );
            assert!(
                cold.check_retained_recovery(caller, entry, Uuid::new_v4())
                    .is_err()
            );
        }
        assert_eq!(original_files(&caller.profile), before);
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn acknowledgement_rechecks_the_destination_and_retires_only_the_original_reference() {
    use RetainedRowStatus::*;
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let view = released(&page.owner, caller, page.entry, page.selection);
        let owner = &page.owner;
        let entry = page.entry;
        let first = view.pending.operation;
        assert_eq!(
            owner
                .keep_retained_row(caller, entry, view.display, &view.pending)
                .unwrap(),
            SourceKept
        );
        let second_view = released(owner, caller, entry, page.selection);
        let second = second_view.pending.operation;
        assert_eq!(
            owner
                .keep_retained_row(caller, entry, second_view.display, &second_view.pending)
                .unwrap(),
            SourceAlreadyKept
        );
        assert_eq!(
            owner
                .check_retained_recovery(caller, entry, second)
                .unwrap(),
            SourceAlreadyKept
        );
        assert_eq!(
            owner.check_retained_recovery(caller, entry, first).unwrap(),
            SourceKept
        );
        let (stale, status) = owner
            .review_retained_recovery_ack(caller, entry, first)
            .unwrap();
        assert_eq!(status, SourceKept);
        assert!(
            owner
                .ack_retained_recovery(caller, entry, second, stale)
                .is_err()
        );
        let goal = f.first.to_string();
        let sources = pending_source_store::list(&caller.profile, &goal).unwrap();
        assert_eq!(sources.len(), 1);
        assert!(pending_source_store::remove(&caller.profile, &goal, &sources[0].id).unwrap());
        assert_eq!(
            owner.check_retained_recovery(caller, entry, first).unwrap(),
            SourceRemoved
        );
        assert!(
            owner
                .ack_retained_recovery(caller, entry, first, stale)
                .is_err()
        );
        let (current, status) = owner
            .review_retained_recovery_ack(caller, entry, first)
            .unwrap();
        assert_eq!(status, SourceRemoved);
        let provider = caller.profile.join("swiss-listing-access");
        let before = original_files(&provider);
        let destination = caller.profile.join("pending-panta-sources-v2.sqlite3");
        let destination_before = fs::read(&destination).unwrap();
        owner
            .ack_retained_recovery(caller, entry, first, current)
            .unwrap();
        assert!(
            owner
                .ack_retained_recovery(caller, entry, first, current)
                .is_err()
        );
        assert!(owner.check_retained_recovery(caller, entry, first).is_err());
        assert_eq!(
            owner
                .check_retained_recovery(caller, entry, second)
                .unwrap(),
            SourceAlreadyKept
        );
        assert_eq!(original_files(&provider), before);
        assert_eq!(fs::read(destination).unwrap(), destination_before);
        let vacancy = second_view.saved.operation;
        assert_eq!(
            owner
                .keep_retained_row(caller, entry, second_view.display, &second_view.saved)
                .unwrap(),
            Saved
        );
        assert_eq!(
            owner
                .check_retained_recovery(caller, entry, vacancy)
                .unwrap(),
            Saved
        );
        let db = Connection::open(caller.profile.join("goal-vacancies.sqlite3")).unwrap();
        let vacancy_id = VacancyStore::id(&goal, &second_view.saved.listing);
        db.execute(
            "UPDATE vacancies SET vacancy_id=?1 WHERE vacancy_id=?2",
            params!["x".repeat(64), vacancy_id],
        )
        .unwrap();
        drop(db);
        assert!(
            owner
                .check_retained_recovery(caller, entry, vacancy)
                .is_err()
        );
        let db = Connection::open(caller.profile.join("goal-vacancies.sqlite3")).unwrap();
        db.execute("DELETE FROM vacancies WHERE goal_id=?1", [&goal])
            .unwrap();
        drop(db);
        assert_eq!(
            owner
                .check_retained_recovery(caller, entry, vacancy)
                .unwrap(),
            Missing
        );

        let source_db =
            Connection::open(caller.profile.join("pending-panta-sources-v2.sqlite3")).unwrap();
        source_db
            .execute(
                "UPDATE pending_sources SET operation_id=?1 WHERE operation_id=?2",
                params![Uuid::new_v4().to_string(), second.to_string()],
            )
            .unwrap();
        drop(source_db);
        assert!(
            owner
                .check_retained_recovery(caller, entry, second)
                .is_err()
        );

        assert!(
            tokio::time::timeout(Duration::from_millis(100), page.listener.accept())
                .await
                .is_err()
        );
    }
}
