//! Page views are read-only and shorter-lived than an open goal.
use super::super::tests::goal_profile;
use super::*;
use serde_json::json;

fn identity() -> (tempfile::TempDir, Arc<Entries>, InspectionOwner) {
    let (root, caller, entries, goal) = goal_profile();
    let owner = entries.inspection_owner(&caller, goal).unwrap();
    (root, Arc::new(entries), owner)
}

fn begin(views: &Views, entries: &Entries, owner: &InspectionOwner, key: &str) -> Arc<Visit> {
    views
        .begin(Uuid::new_v4(), entries, owner.clone(), key.to_owned())
        .unwrap()
}

fn complete(view: &Visit) -> Uuid {
    view.confirm(&crate::fault_controls::binding(), &"a".repeat(64))
        .unwrap()
}

#[test]
fn closing_the_receipt_revokes_the_pending_check_and_a_returned_page_in_the_same_goal() {
    let (_root, entries, owner) = identity();
    let views = Views::default();
    let pending = begin(&views, &entries, &owner, "earlier");
    assert!(pending.current(&entries));
    views.cancel(pending.request);
    assert!(!pending.current(&entries));
    assert!(
        pending
            .confirm(&crate::fault_controls::binding(), &"a".repeat(64))
            .is_none()
    );
    assert!(owner.current(&entries));

    let reading = begin(&views, &entries, &owner, "earlier");
    let id = complete(&reading);
    let active = views.acquire(id, &owner, "earlier").unwrap();
    assert!(active.visit.current(&entries));
    assert!(views.acquire(id, &owner, "earlier").is_none());
    views.cancel(reading.request);
    assert!(!active.visit.current(&entries));
    drop(active);
    assert!(views.acquire(id, &owner, "earlier").is_none());
    assert!(owner.current(&entries));
}

#[test]
fn a_cancelled_or_replayed_check_cannot_replace_the_newer_receipt() {
    let (_root, entries, owner) = identity();
    let views = Views::default();
    let first = begin(&views, &entries, &owner, "first");
    let before_dispatch = Uuid::new_v4();
    views.cancel(before_dispatch);
    let current = begin(&views, &entries, &owner, "second");
    let id = complete(&current);
    assert_ne!(id, current.request);
    assert!(!first.current(&entries));
    for older in [before_dispatch, first.request] {
        assert!(
            views
                .begin(older, &entries, owner.clone(), "first".into())
                .is_none()
        );
        views.cancel(older);
    }
    assert!(views.acquire(current.request, &owner, "second").is_none());
    assert!(views.acquire(id, &owner, "first").is_none());
    let (_other, _, alien) = identity();
    assert!(views.acquire(id, &alien, "second").is_none());
    for _ in 0..2 {
        let page = views.acquire(id, &owner, "second").unwrap();
        assert!(page.visit.current(&entries));
    }
    let busy = views.acquire(id, &owner, "second").unwrap();
    let newer = begin(&views, &entries, &owner, "second");
    assert!(!busy.visit.current(&entries));
    drop(busy);
    views.cancel(current.request);
    assert!(newer.current(&entries));
    assert!(views.acquire(id, &owner, "second").is_none());
}

#[test]
fn retiring_the_window_does_not_consume_a_write_permission() {
    let (_root, entries, owner) = identity();
    let offers = Offers::default();
    let pending = offers.start(owner.clone(), "request".into()).unwrap();
    let view = begin(&offers.pages, &entries, &owner, "earlier");
    let id = complete(&view);
    offers.pages.cancel(view.request);
    assert!(pending.permission.current());
    assert!(offers.pages.acquire(id, &owner, "earlier").is_none());
    let next = begin(&offers.pages, &entries, &owner, "earlier");
    let active = complete(&next);
    offers.retire();
    assert!(!next.current(&entries));
    assert!(offers.pages.acquire(active, &owner, "earlier").is_none());
}

#[test]
fn an_older_native_entry_cannot_revoke_a_page_in_the_newer_visit() {
    let (_directory, caller, entries, goal) = goal_profile();
    let old = entries.inspection_owner(&caller, goal).unwrap();
    let handle = entries.begin_open().unwrap();
    entries.accept_goal(&caller, handle, goal).unwrap();
    let current = entries.inspection_owner(&caller, goal).unwrap();
    let views = Views::default();
    let active = begin(&views, &entries, &current, "original");
    let id = complete(&active);
    assert!(!old.current(&entries));
    assert!(
        views
            .begin(Uuid::new_v4(), &entries, old.clone(), "delayed".into())
            .is_none()
    );
    views.clear_current(&entries, &old);
    assert!(views.acquire(id, &current, "original").is_some());
    views.clear_current(&entries, &current);
    assert!(views.acquire(id, &current, "original").is_none());
}

#[test]
fn a_view_is_bound_only_once_to_the_original_file_and_reservation() {
    let (_root, entries, owner) = identity();
    let views = Views::default();
    let view = begin(&views, &entries, &owner, "receipt");
    let binding = crate::fault_controls::binding();
    assert!(view.confirm(&binding, &"A".repeat(64)).is_none());
    let _ = complete(&view);
    assert!(view.confirm(&binding, &"b".repeat(64)).is_none());
    let query = json!({"binding": binding});
    let answer = json!({"binding":binding, "reservationDigest":"a".repeat(64)});
    assert!(view.matches(&query, &answer));
    let mut crossed = answer.clone();
    crossed["reservationDigest"] = json!("d".repeat(64));
    assert!(!view.matches(&query, &crossed));
    crossed = answer.clone();
    crossed["binding"]["filename"] = json!("another.docx");
    assert!(!view.matches(&query, &crossed));
    assert!(!view.matches(&json!({"binding":crossed["binding"]}), &crossed));
}

#[test]
fn both_page_envelopes_are_closed_and_never_admit_setup_or_a_path() {
    let id = Uuid::new_v4();
    let retire = json!({"action":"retire","requestId":id});
    let reference = json!({"kind":"history"});
    let check = json!({"action":"check_pages","requestId":id,"reference":reference});
    assert_eq!(parse_check(&check), Some((id, &reference)));
    assert!(matches!(parse(&retire), Some(Action::Retire(request)) if request == id));
    let query = json!({"kind":"metadata","reference":reference,"binding":{}});
    assert!(matches!(
        parse(&json!({"viewId":id,"query":query})),
        Some(Action::Read(..))
    ));
    for bad in [
        Value::Null,
        json!({}),
        json!({"action":"retire","requestId":Uuid::nil()}),
        json!({"action":"retire","requestId":id,"reference":reference}),
        json!({"action":"confirm","requestId":id}),
        json!({"action":"check_pages","requestId":id}),
        json!({"action":"check_pages","requestId":id,"reference":reference,"path":"supplied"}),
        json!({"viewId":id,"query":query,"path":"outside"}),
        json!({"requestId":id,"query":query}),
        json!({"viewId":id,"query":{"kind":"metadata","reference":reference,"binding":{},"path":"inside"}}),
        json!({"viewId":id,"query":{"kind":"page","reference":reference,"binding":{}}}),
        json!({"viewId":id,"query":{"kind":"metadata","reference":reference,"binding":"x".repeat(256*1024)}}),
        json!({"viewId":id,"query":{"kind":"metadata","reference":{"kind":"material_receipt"},"binding":{}}}),
    ] {
        assert!(parse(&bad).is_none());
        assert!(parse_check(&bad).is_none());
    }
    assert!(parse(&check).is_none());
    assert!(parse_check(&retire).is_none());
}
