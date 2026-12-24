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
