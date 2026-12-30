use super::*;

// Model a second writer using the same qualified association. Only the
// uncommitted in-memory offer is held aside. Both reads, the other write,
// the original Check and the next review go through the native command.
impl Entries {
    pub(in super::super) fn with_priority_save_interrupted(
        &self,
        caller: &Caller,
        key: EvidenceKey,
        competing_save: impl FnOnce(),
    ) {
        let mut interrupted = Progress::default();
        let exchange = |other: &mut Progress| {
            self.with_company_records(caller, key.entry, |records| {
                let detail = records.current_detail_for_local_review(key.entry, key.evidence)?;
                std::mem::swap(&mut *detail.priorities.0.lock().unwrap(), other);
                Ok(())
            })
            .unwrap();
        };
        exchange(&mut interrupted);
        interrupted.submitted = interrupted.offered.take();
        assert!(interrupted.submitted.is_some() && interrupted.shown.is_some());
        interrupted.pending = true;
        competing_save();
        exchange(&mut interrupted);
    }
}

fn invoke(action: &str, extras: Value) -> InvokeBody {
    let mut request = json!({"entry":Uuid::new_v4(),"evidence":Uuid::new_v4(),"operation":action});
    request
        .as_object_mut()
        .unwrap()
        .extend(extras.as_object().unwrap().clone());
    InvokeBody::Json(json!({"request":request}))
}

#[test]
fn an_existing_direct_company_lends_only_the_named_review_and_original_request() {
    for operation in ["read", "review", "save", "check", "history"] {
        let input = match operation {
            "review" => {
                json!({"change":{"kind":"criteria","criteria":[{"text":"Close to home","team":null,"importance":3}]}})
            }
            "save" | "check" => json!({"requestId":Uuid::new_v4()}),
            "history" => json!({"after":null}),
            _ => json!({}),
        };
        let request = invoke(operation, input.clone());
        assert!(decode("main", &request).is_ok());
        assert!(decode("other", &request).is_err());
        for extra in [
            "applicant",
            "goal",
            "authority",
            "supported",
            "url",
            "score",
            "path",
            "assessedAt",
        ] {
            let mut forged = input.clone();
            forged[extra] = json!("substituted");
            assert!(decode("main", &invoke(operation, forged)).is_err());
        }
    }
}

#[test]
fn a_new_change_cannot_travel_with_a_receipt_or_replace_official_input() {
    for input in [
        invoke("history", json!({})),
        invoke("history", json!({"after":0})),
        invoke("history", json!({"after":513})),
        invoke(
            "save",
            json!({"requestId":Uuid::new_v4(),"change":{"kind":"criteria","criteria":[]}}),
        ),
        invoke("check", json!({"requestId":Uuid::nil()})),
        invoke("read", json!({"evidence":"invalid"})),
        invoke(
            "review",
            json!({"change":{"kind":"add","criterion":Uuid::new_v4(),"direction":"supports","source":{"kind":"official","digest":"forged"}}}),
        ),
        invoke(
            "review",
            json!({"change":[{"kind":"withdraw","judgment":Uuid::new_v4()}]}),
        ),
        InvokeBody::Json(json!({"request":["read",Uuid::new_v4(),Uuid::new_v4()]})),
    ] {
        assert!(decode("main", &input).is_err());
    }
}
