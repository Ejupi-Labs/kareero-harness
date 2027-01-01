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

    assert_eq!(submit.retry, None);
    let retry = Uuid::new_v4();
    let input = decode::<Confirm>(
        "main",
        &exact(json!({"entry":entry,"review":review,"reason":name,"retry":retry})),
    )
    .unwrap();
    assert_eq!(input.retry, Some(retry));
    assert_eq!(input.reason, name);
    for invalid in [
        json!(null),
        json!(Uuid::nil()),
        json!(retry.simple().to_string()),
        json!(7),
    ] {
        assert!(
            decode::<Confirm>(
                "main",
                &exact(json!({"entry":entry,"review":review,"reason":name,"retry":invalid})),
            )
            .is_err()
        );
    }
    assert!(
        decode::<Confirm>(
            "main",
            &exact(
                json!({"entry":entry,"review":review,"reason":name,"retry":retry,"request":after})
            ),
        )
        .is_err()
    );
    assert!(
        decode::<ReviewHandle>(
            "main",
            &exact(json!({"entry":entry,"review":review,"retry":retry})),
        )
        .is_err()
    );
    assert_eq!(
        serde_json::to_value(Decision::NotSaved { retry: Some(retry) }).unwrap(),
        json!({"status":"not_saved","retry":retry})
    );
    assert_eq!(
        serde_json::to_value(Decision::NotSaved { retry: None }).unwrap(),
        json!({"status":"not_saved","retry":null})
    );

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
    assert!(selected.finish(earlier, 10, || ()).is_err());
    selected.finish(current, 20, || ()).unwrap();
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
    selected.finish(successor, 30, || ()).unwrap();
    selected.retire(current);
    assert_eq!(selected.claim(successor).unwrap(), 30);
    selected.retire(successor);
    selected.retire(successor);
    assert!(!selected.checking(successor));
    assert!(selected.claim(successor).is_err());
    assert!(selected.finish(successor, 40, || ()).is_err());
}

impl Entries {
    /// Real registered home, native owner and guarded files. Substitute
    /// only the exact connector future so this test never contacts a site.
    pub(crate) fn verify_official_page(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        addresses: (&str, &str, &str),
        reviewed: (&str, &ReviewedObservation),
        registration: &str,
        assert_saved_unchanged: impl Fn(),
    ) {
        let (url, final_url, unsafe_address) = addresses;
        let (reason, original_page) = reviewed;
        use crate::applicant_enrollment_bootstrap::linux::company_shelf::follow::SourceCheckResponse;
        use provider_connections::company_source::{
            CompanyIdentityProof, CompanyObservation, ReadError,
        };
        use std::{cell::Cell, future::ready};
        use tauri::{
            WebviewUrl, WebviewWindowBuilder,
            async_runtime::block_on,
            ipc::CallbackFn,
            test::{INVOKE_KEY, get_ipc_response, mock_builder},
            webview::InvokeRequest,
        };

        let entries = Arc::new(Self::default());
        let app = mock_builder()
            .manage(Arc::clone(&entries))
            .invoke_handler(tauri::generate_handler![read_followed_companies_shelf])
            .build(tauri::generate_context!())
            .unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .build()
            .unwrap();
        let caller = Caller::from_window(&main).unwrap();
        assert_eq!(caller.profile, profile);
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
            .unwrap();
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let response = get_ipc_response(
            &main,
            InvokeRequest {
                cmd: "read_followed_companies_shelf".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(json!({"input": {"entry": entry}})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        let rows = response["companies"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let company_at = |domain| {
            let item = rows
                .iter()
                .find(|row| row["officialDomain"] == domain)
                .unwrap();
            Uuid::parse_str(item["company"].as_str().unwrap()).unwrap()
        };
        let company = company_at("alder.example");
        let namesake = company_at("other-alder.example");
        let read = || {
            let key = entries
                .select_company_detail(&caller, Selected { entry, company })
                .unwrap();
            let detail = entries.read_current_company(&main, key).unwrap();
            assert_eq!(detail.company.company, company);
            assert_eq!(detail.evidence, key.evidence);
            assert_eq!(detail.reason, reason);
            assert_eq!(detail.current.source_url, url);
            assert_eq!(detail.current.final_url, final_url);
            assert!(detail.current.channel.is_some());
            (key, detail.check_status)
        };
        let calls = Cell::new(0);
        let refused = || async {
            calls.set(calls.get() + 1);
            ready(Err(ReadError::Unavailable)).await
        };
        let handed_off = std::cell::RefCell::new(Vec::new());
        let sink = |address: &str| {
            handed_off.borrow_mut().push(address.to_owned());
            Ok(())
        };
        let open = |key| entries.open_official_page_with(&main, key, sink).unwrap();
        let (stale, _) = read();
        let excluded = entries
            .review_saved_employer(&main, entry, company, stale.evidence)
            .unwrap();
        let projection = excluded.evidence();
        assert_eq!(projection.goal, goal);
        assert_eq!(projection.observed_at, original_page.observed_at);
        assert_eq!(projection.name, "Alder Works");
        assert!(projection.cue.contains(registration));
        assert_ne!(
            projection.company, company,
            "never project the UI handle as native identity"
        );
        assert_ne!(projection.association, projection.observation);
        assert_saved_unchanged();
        entries
            .with_company_visit(&caller, entry, |visit| {
                excluded.require_live(visit, &caller, entry, goal)
            })
            .unwrap();
        let (live_open, _) = read();
        assert!(
            entries
                .with_company_visit(&caller, entry, |visit| excluded
                    .require_live(visit, &caller, entry, goal))
                .is_err()
        );
        assert!(
            entries
                .review_saved_employer(&main, entry, company, stale.evidence)
                .is_err()
        );
        assert!(
            entries
                .review_saved_employer(&main, entry, namesake, live_open.evidence)
                .is_err()
        );
        let again = entries
            .review_saved_employer(&main, entry, company, live_open.evidence)
            .unwrap();
        assert!(again.evidence() == projection);

        assert!(handed_off.borrow().is_empty());
        for key in [
            stale,
            EvidenceKey {
                company: Uuid::new_v4(),
                ..live_open
            },
            EvidenceKey {
                evidence: Uuid::new_v4(),
                ..live_open
            },
        ] {
            assert_eq!(open(key), WebsiteDecision::STALE);
        }
        let namesake_key = entries
            .select_company_detail(
                &caller,
                Selected {
                    entry,
                    company: namesake,
                },
            )
            .unwrap();
        let namesake_detail = entries.read_current_company(&main, namesake_key).unwrap();
        assert_eq!(namesake_detail.company.company, namesake);
        assert_eq!(namesake_detail.current.source_url, unsafe_address);
        assert_eq!(
            open(EvidenceKey {
                evidence: live_open.evidence,
                ..namesake_key
            }),
            WebsiteDecision::STALE
        );
        assert_eq!(
            open(EvidenceKey {
                company,
                ..namesake_key
            }),
            WebsiteDecision::STALE
        );
        assert_eq!(open(namesake_key), WebsiteDecision::STALE);
        assert!(handed_off.borrow().is_empty());
        let (live_open, _) = read();
        let pending_open = entries.begin_website_open(&caller, live_open).unwrap();
        assert_eq!(open(live_open), WebsiteDecision::STALE);
        assert!(entries.begin_official_check(&main, live_open).is_err());
        let status = entries
            .finish_website_open(&main, pending_open, |address| {
                assert!(entries.begin_official_check(&main, live_open).is_err());
                sink(address)
            })
            .unwrap();
        assert_eq!(status, WebsiteDecision::HANDED_OFF);
        assert_eq!(handed_off.borrow().as_slice(), [url]);
        assert_eq!(
            entries
                .open_official_page_with(&main, live_open, |_| Err(std::io::Error::other(
                    "test browser failure"
                )))
                .unwrap(),
            WebsiteDecision::BROWSER_ERROR
        );
        let check_first = entries.begin_official_check(&main, live_open).unwrap();
        assert_eq!(open(live_open), WebsiteDecision::STALE);
        assert_eq!(check_first.source_url(), url);
        entries.retire_official_page(&caller, live_open).unwrap();

        let (withdrawn, _) = read();
        let open_before_withdrawal = entries.begin_website_open(&caller, withdrawn).unwrap();
        entries.retire_official_page(&caller, withdrawn).unwrap();
        assert_eq!(
            entries
                .finish_website_open(&main, open_before_withdrawal, sink)
                .unwrap(),
            WebsiteDecision::STALE
        );
        assert_eq!(handed_off.borrow().as_slice(), [url]);
        assert_eq!(calls.get(), 0);
        assert_saved_unchanged();
        let (departing, _) = read();
        assert_eq!(
            entries
                .open_official_page_with(&main, departing, |address| {
                    sink(address)?;
                    entries.retire_official_page(&caller, departing).unwrap();
                    Ok(())
                })
                .unwrap(),
            WebsiteDecision::STALE
        );
        assert_eq!(handed_off.borrow().as_slice(), [url, url]);
        assert_eq!(calls.get(), 0);
        // The next command need not wait for the browser.
        let (held, _) = read();
        let turn = block_on(entries.company_turn()).unwrap();
        let opened = entries.open_official_page_in_turn(&main, held, turn, |_| {
            assert!(block_on(entries.company_turn()).is_ok());
            Ok(())
        });
        assert_eq!(opened.unwrap(), WebsiteDecision::HANDED_OFF);

        let (stale, _) = read();
        let (retired, _) = read();
        assert!(entries.begin_official_check(&main, stale).is_err());
        let pending = entries.begin_official_check(&main, retired).unwrap();
        entries.retire_official_page(&caller, retired).unwrap();
        assert!(block_on(entries.observe_official_page(&pending, refused())).is_err());
        assert_eq!(calls.get(), 0);

        let (displaced, _) = read();
        let pending = entries.begin_official_check(&main, displaced).unwrap();
        assert!(entries.begin_official_check(&main, displaced).is_err());
        let page = block_on(entries.observe_official_page(&pending, refused())).unwrap();
        assert_eq!(calls.get(), 1);
        entries.retire_official_page(&caller, displaced).unwrap();
        assert!(entries.finish_official_check(&main, pending, page).is_err());
        let (live, status) = read();
        assert_eq!(status, "confirmed");
        let pending = entries.begin_official_check(&main, live).unwrap();
        assert_eq!(pending.source_url(), url);
        let page = block_on(entries.observe_official_page(&pending, refused())).unwrap();
        let checked = entries.finish_official_check(&main, pending, page).unwrap();
        assert_eq!(
            serde_json::to_value(checked).unwrap(),
            json!({"status":"unavailable"})
        );
        assert!(entries.begin_official_check(&main, live).is_err());

        // Losing a reply authorizes only the independent local detail.
        let (last, status) = read();
        assert_eq!(status, "unavailable");
        assert!(
            entries
                .review_saved_employer(&main, entry, company, last.evidence)
                .is_err()
        );
        assert_eq!(open(last), WebsiteDecision::HANDED_OFF);
        assert_eq!(handed_off.borrow().as_slice(), [url, url, url]);
        assert_eq!(calls.get(), 2);
        let observed = |identifier: Option<&str>, corroboration: &str| CompanyObservation {
            source_url: url.into(),
            final_url: final_url.into(),
            publisher: "Alder Works".into(),
            observed_at: 1_700_000_001,
            publisher_date: None,
            excerpt: "An official view of the workshop.".into(),
            source_body_digest: [17; 32],
            source_proof: CompanyIdentityProof {
                version: 1,
                name: "Alder Works".into(),
                official_domain: "alder.example".into(),
                qualifier: identifier.map(str::to_owned),
                publisher: "Alder Works".into(),
                source_authority: "https://alder.example/".into(),
                jurisdiction: Some("Synthetic jurisdiction".into()),
                organization_identifier: identifier.map(str::to_owned),
                corroboration: corroboration.into(),
            },
            channel: None,
        };
        let recheck = |key, observation| {
            let pending = entries.begin_official_check(&main, key).unwrap();
            let response =
                block_on(entries.observe_official_page(&pending, ready(Ok((observation, None)))))
                    .unwrap();
            let reply = entries
                .finish_official_check(&main, pending, response)
                .unwrap();
            serde_json::to_value(reply).unwrap()
        };
        let mut current = last;
        for identifier in [
            None,
            Some(registration),
            Some("https://alder.example/#organization"),
            Some("Another register: Synthetic 47"),
        ] {
            assert_eq!(
                recheck(
                    current,
                    observed(identifier, "Updated official company heading")
                ),
                json!({"status":"unavailable"})
            );
            let (fresh, status) = read();
            assert_eq!(status, "unavailable");
            current = fresh;
        }
        // Both independently attributed observations supply different IDs
        // in the same registry. The real classifier must withdraw Open.
        let reply = recheck(
            current,
            observed(
                Some("Trade register: Synthetic 91"),
                "Updated official company heading",
            ),
        );
        assert_eq!(reply, json!({"status":"wrong_publisher"}));
        let (mismatch, status) = read();
        assert_eq!(status, "wrong_publisher");
        assert!(
            entries
                .review_saved_employer(&main, entry, company, mismatch.evidence)
                .is_err()
        );
        assert_eq!(open(mismatch), WebsiteDecision::STALE);
        assert_eq!(handed_off.borrow().as_slice(), [url, url, url]);
        assert_eq!(calls.get(), 2);

        // Neither loss of identity evidence nor a network failure proves
        // the saved publisher has returned.
        assert_eq!(
            recheck(mismatch, observed(None, "Updated official company heading")),
            json!({"status":"wrong_publisher"})
        );
        let (inconclusive, status) = read();
        assert_eq!(status, "wrong_publisher");
        assert_eq!(open(inconclusive), WebsiteDecision::STALE);
        let pending = entries.begin_official_check(&main, inconclusive).unwrap();
        let page = block_on(entries.observe_official_page(&pending, refused())).unwrap();
        let reply = entries.finish_official_check(&main, pending, page).unwrap();
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"status":"wrong_publisher"})
        );
        let (held, status) = read();
        assert_eq!(status, "wrong_publisher");
        assert_eq!(open(held), WebsiteDecision::STALE);
        assert_eq!(calls.get(), 3);
        assert_eq!(handed_off.borrow().as_slice(), [url, url, url]);

        let pending = entries.begin_official_check(&main, held).unwrap();
        let matching = SourceCheckResponse::Page(original_page.clone());
        let reply = entries
            .finish_official_check(&main, pending, matching)
            .unwrap();
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"status":"unchanged"})
        );
        assert_eq!(open(held), WebsiteDecision::STALE);
        let (last, status) = read();
        assert_eq!(status, "unchanged");
        let recovered = entries
            .review_saved_employer(&main, entry, company, last.evidence)
            .unwrap();
        assert!(recovered.evidence() == projection);
        assert!(
            entries
                .with_company_visit(&caller, entry, |visit| excluded
                    .require_live(visit, &caller, entry, goal))
                .is_err()
        );
        assert_eq!(handed_off.borrow().as_slice(), [url, url, url]);
        assert_eq!(open(last), WebsiteDecision::HANDED_OFF);
        assert_eq!(handed_off.borrow().as_slice(), [url, url, url, url]);
        println!("\nKAREERO_COMPANY_SHELF_CHECK website exact=1 crossed=0 withdrawn=0");
        entries
            .change_feature(
                &caller,
                entry,
                SavedGoalFeature::FollowedCompanies,
                true,
                issuer,
            )
            .unwrap();
        assert!(entries.begin_official_check(&main, last).is_err());
        assert!(
            entries
                .with_company_visit(&caller, entry, |visit| recovered
                    .require_live(visit, &caller, entry, goal))
                .is_err()
        );
    }
}

#[test]
fn an_overtaken_read_cannot_replace_the_newer_history_cursor_on_the_same_company() {
    use super::official_page::SourceSelection;
    let entry = Uuid::new_v4();
    let company = Uuid::new_v4();
    let mut selected = SourceSelection::default();
    let early = selected.begin(entry, company);
    let late = selected.begin(entry, company);
    let earlier_page = [Uuid::new_v4(); 20];
    let actual_page = [Uuid::new_v4(); 20];
    let mut cursor = None;
    selected
        .finish(late, 2, || cursor = actual_page.last().copied())
        .unwrap();
    assert!(
        selected
            .finish(early, 1, || cursor = earlier_page.last().copied())
            .is_err()
    );
    assert_eq!(cursor, actual_page.last().copied());
    assert_eq!(selected.claim(late).unwrap(), 2);
}

#[test]
fn website_handoff_has_only_the_narrow_browser_status() {
    for (reply, status) in [
        (WebsiteDecision::HANDED_OFF, "handed_off"),
        (WebsiteDecision::BROWSER_ERROR, "browser_error"),
        (WebsiteDecision::STALE, "stale"),
        (WebsiteDecision::UNCONFIRMED, "unconfirmed"),
    ] {
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"status":status})
        );
    }
}
