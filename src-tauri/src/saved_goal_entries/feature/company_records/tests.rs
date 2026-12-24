use super::*;
use serde_json::json;
use tauri::ipc::InvokeBody;

#[test]
fn the_only_page_input_is_the_selected_child_and_public_url() {
    let entry = Uuid::new_v4().to_string();
    let review = Uuid::new_v4().to_string();
    let company = Uuid::new_v4().to_string();
    let after = Uuid::new_v4().to_string();
    let url = "https://officine.example/carriere";
    let good = InvokeBody::Json(json!({"input":{"entry":entry,"url":url}}));
    let input = decode::<Lookup>("main", &good).unwrap();
    assert_eq!(input.entry.to_string(), entry);
    assert_eq!(input.url, url);
    assert!(decode::<Lookup>("secondary", &good).is_err());
    assert!(decode::<Lookup>("main", &InvokeBody::Raw(vec![])).is_err());

    for bad in [
        json!([{"entry":entry,"url":url}]),
        json!({"input":[entry,url]}),
        json!({"entry":entry,"url":url}),
        json!({"input":{"entry":entry,"url":url},"reason":"private"}),
        json!({"input":{"entry":entry,"url":url,"goal":"same name"}}),
        json!({"input":{"entry":entry,"url":url,"reason":"private"}}),
        json!({"input":{"entry":entry,"url":url,"company":company}}),
        json!({"input":{"entry":entry,"url":url,"review":review}}),
        json!({"input":{"entry":Uuid::nil(),"url":url}}),
        json!({"input":{"entry":entry.replace('-',""),"url":url}}),
    ] {
        assert!(decode::<Lookup>("main", &InvokeBody::Json(bad)).is_err())
    }

    let exact = |input| InvokeBody::Json(json!({"input":input}));
    let name = "  Impresa con sede a Torino.\n";
    let submit = decode::<Confirm>(
        "main",
        &exact(json!({"entry":entry,"review":review,"reason":name})),
    )
    .unwrap();
    for payload in [
        json!([{"entry":entry,"review":review,"reason":name}]),
        json!({"input":[entry,review,name]}),
        json!([[entry, review, name]]),
    ] {
        assert!(decode::<Confirm>("main", &InvokeBody::Json(payload)).is_err());
    }
    assert_eq!(submit.reason, name);
    assert_eq!(submit.review.to_string(), review);
    assert_eq!(submit.entry.to_string(), entry);
    for bad in [
        json!({"entry":entry,"review":review,"reason":name,"source":url}),
        json!({"entry":entry,"review":review,"reason":name,"request":after}),
        json!({"entry":entry,"company":company,"reason":name}),
        json!({"entry":entry,"review":Uuid::nil(),"reason":name}),
    ] {
        assert!(decode::<Confirm>("main", &exact(bad)).is_err())
    }

    let check = exact(json!({"entry":entry,"review":review}));
    assert!(decode::<ReviewHandle>("main", &check).is_ok());
    assert!(decode::<Confirm>("main", &check).is_err());
    assert!(decode::<Selected>("main", &check).is_err());
    let saved = exact(json!({"entry":entry,"company":company}));
    assert!(decode::<Selected>("main", &saved).is_ok());
    assert!(decode::<Selected>("main", &exact(json!([entry, company]))).is_err());
    assert!(decode::<HistoryPage>("main", &exact(json!([entry, company, after]))).is_err());
    assert!(decode::<ReviewHandle>("main", &exact(json!([entry, review]))).is_err());
    assert!(decode::<ReviewHandle>("main", &saved).is_err());
    assert!(decode::<HistoryPage>("main", &saved).is_err());
    let more = exact(json!({"entry":entry,"company":company,"after":after}));
    assert!(decode::<HistoryPage>("main", &more).is_ok());
    assert!(decode::<Selected>("main", &more).is_err());
    assert!(
        decode::<HistoryPage>(
            "main",
            &exact(json!({"entry":entry,"company":company,"after":Uuid::nil()}))
        )
        .is_err()
    );
}

#[test]
fn keep_both_company_owner_checks_through_the_last_published_row() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Owner(AtomicBool);
    impl ApplicantContinuity for Owner {
        fn current(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }
    for drop_first in [true, false] {
        let first = Arc::new(Owner(AtomicBool::new(true)));
        let last = Arc::new(Owner(AtomicBool::new(true)));
        let original: Continuity = Some(first.clone());
        let current: Continuity = Some(last.clone());
        let lost = if drop_first { first } else { last };
        assert_eq!(
            publish_current_company(&original, &current, || Ok(2)).unwrap(),
            2
        );
        assert!(
            publish_current_company(&original, &current, || {
                lost.0.store(false, Ordering::SeqCst);
                Ok(2)
            })
            .is_err()
        );
        assert!(
            publish_current_company::<()>(&original, &current, || panic!("stale owner was used"))
                .is_err()
        );
    }
}

#[test]
fn the_only_page_check_input_is_the_current_saved_detail() {
    let entry = Uuid::new_v4();
    let company = Uuid::new_v4();
    let evidence = Uuid::new_v4();
    let body = |input| InvokeBody::Json(json!({"input": input}));
    let valid = json!({"entry":entry,"company":company,"evidence":evidence});
    let handle = decode::<EvidenceKey>("main", &body(valid.clone())).unwrap();
    assert_eq!(
        handle,
        EvidenceKey {
            entry,
            company,
            evidence
        }
    );
    assert!(decode::<EvidenceKey>("other", &body(valid.clone())).is_err());
    assert!(decode::<Selected>("main", &body(valid)).is_err());
    for bad in [
        json!([entry, company, evidence]),
        json!({"entry":entry,"company":company}),
        json!({"entry":entry,"company":company,"evidence":Uuid::nil()}),
        json!({"entry":entry,"company":company,"evidence":evidence.simple().to_string()}),
        json!({"entry":entry,"company":company,"evidence":evidence,"reason":"a private note"}),
        json!({"entry":entry,"company":company,"evidence":evidence,"url":"https://other.example/"}),
        json!({"entry":entry,"company":company,"evidence":evidence,"status":"changed"}),
    ] {
        assert!(decode::<EvidenceKey>("main", &body(bad)).is_err());
    }
}

#[test]
fn leaving_or_replacing_either_namesake_revokes_only_the_current_page_check() {
    use super::official_page::SourceSelection;
    let entry = Uuid::new_v4();
    let company = Uuid::new_v4();
    let other = Uuid::new_v4();
    let mut selected = SourceSelection::default();
    let earlier = selected.begin(entry, company);
    assert!(selected.claim(earlier).is_err());
    let current = selected.begin(entry, other);
    assert!(selected.finish(earlier, 10).is_err());
    selected.finish(current, 20).unwrap();
    for displaced in [
        earlier,
        EvidenceKey {
            entry: Uuid::new_v4(),
            ..current
        },
        EvidenceKey { company, ..current },
        EvidenceKey {
            evidence: earlier.evidence,
            ..current
        },
    ] {
        assert!(selected.claim(displaced).is_err());
        selected.retire(displaced);
    }
    assert_eq!(selected.claim(current).unwrap(), 20);
    assert!(selected.claim(current).is_err());
    assert!(selected.checking(current));
    selected.retire(earlier);
    assert!(selected.checking(current));
    let successor = selected.begin(entry, other);
    assert!(!selected.checking(current));
    assert_ne!(successor.evidence, current.evidence);
    selected.finish(successor, 30).unwrap();
    selected.retire(current);
    assert_eq!(selected.claim(successor).unwrap(), 30);
    selected.retire(successor);
    selected.retire(successor);
    assert!(!selected.checking(successor));
    assert!(selected.claim(successor).is_err());
    assert!(selected.finish(successor, 40).is_err());
}
