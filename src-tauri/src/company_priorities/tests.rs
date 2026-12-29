use super::*;
use serde_json::json;

fn id(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

fn today() -> Date {
    Date::parse("2026-12-27").unwrap()
}

fn company() -> CompanyEvidence {
    CompanyEvidence {
        association: id(2),
        company: id(91),
        follow_request: id(92),
        authority_url: "https://example.org/alder".into(),
        label: "Alder Works".into(),
        official: None,
    }
}

fn save(history: &mut GoalHistory, request: u128, change: serde_json::Value) -> Preview {
    let preview = history
        .preview(
            Draft {
                association: id(2),
                request: id(request),
                at: 1_798_329_600 + request as i64,
                today: today(),
                change: Change::decode(&change.to_string()).unwrap(),
                first_save: request == 3,
            },
            &[company()],
        )
        .unwrap();
    history.apply(preview.event.clone()).unwrap();
    preview
}

fn personal(team: Option<&str>) -> serde_json::Value {
    json!({"kind":"personal","description":"An attributed account","sourceType":"Interview",
        "url":"https://example.org/account","quote":"Literal \n evidence · 𝄞",
        "accessed":"2026-12-27","published":null,"team":team})
}

#[test]
fn wire_rejects_unscoped_or_malformed_input_and_keeps_literal_unicode() {
    for input in [
        json!({"kind":"criteria","criteria":[[null,"Shift",null,1]]}),
        json!({"kind":"criteria","criteria":[{"text":"Shift","team":null,"importance":true}]}),
        json!({"kind":"withdraw","judgment":id(9),"company":id(2)}),
        json!({"kind":"add","criterion":id(3),"direction":"supports","source":{"kind":"official","digest":"mine"}}),
    ] {
        assert!(Change::decode(&input.to_string()).is_err());
    }
    for url in [
        "http://example.org/a",
        "https://127.0.0.1/a",
        "https://[::1]/a",
        "https://10.2.3.4/a",
        "https://user@example.org/a",
        "https://example.org/a?q=x",
        "https://example.org/a#x",
        "https://example.local/a",
        "https://localhost/a",
    ] {
        let mut source = personal(None);
        source["url"] = json!(url);
        assert!(
            Change::decode(
                &json!({"kind":"add","criterion":id(3),"direction":"supports","source":source})
                    .to_string()
            )
            .is_err()
        );
    }
    assert!(Date::parse("2026-02-29").is_err());
    assert!(Date::parse("2024-02-29").is_ok());
    let source = personal(None);
    let change = Change::decode(
        &json!({"kind":"add","criterion":id(3),"direction":"supports","source":source}).to_string(),
    )
    .unwrap();
    assert!(
        serde_json::to_string(&change)
            .unwrap()
            .contains("Literal \\n evidence · 𝄞")
    );
}

#[test]
fn preserves_the_exact_scope_and_counts_each_priority_once() {
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    let first = save(
        &mut history,
        3,
        json!({"kind":"criteria","criteria":[
            {"text":"Predictable shifts","team":"Platform","importance":3},
            {"text":"Remote","team":null,"importance":2},
            {"text":"Training","team":null,"importance":1},
            {"text":"Nearby","team":null,"importance":2}
        ]}),
    );
    assert!(first.first_save);
    assert_eq!(first.assessment.attention, None);
    let ids: Vec<_> = first
        .assessment
        .criteria
        .iter()
        .map(|row| row.criterion.id)
        .collect();
    let original = history.clone();
    assert!(history.preview(Draft { association:id(2), request:id(4), at:1_798_329_604, today:today(),
        change: Change::decode(&json!({"kind":"add","criterion":ids[0],"direction":"supports","source":personal(None)}).to_string()).unwrap(),
        first_save:false,
    }, &[company()]).is_err());
    assert_eq!(
        history
            .assessment(id(2), &[company()], 1_798_329_612)
            .unwrap(),
        original
            .assessment(id(2), &[company()], 1_798_329_612)
            .unwrap()
    );

    for (request, index, direction, team) in [
        (4, 0, "supports", Some("Platform")),
        (5, 0, "supports", Some("Platform")),
        (6, 1, "opposes", None),
        (7, 2, "supports", None),
        (8, 2, "opposes", None),
    ] {
        save(
            &mut history,
            request,
            json!({"kind":"add","criterion":ids[index],
            "direction":direction,"source":personal(team)}),
        );
    }
    let scored = history
        .assessment(id(2), &[company()], 1_798_329_612)
        .unwrap();
    assert_eq!(
        (
            scored.components.favorable,
            scored.components.contrary,
            scored.components.conflicting,
            scored.components.unknown,
            scored.attention
        ),
        (3, 2, 1, 2, Some(1))
    );
    let next = save(
        &mut history,
        9,
        json!({"kind":"criteria","criteria":[
            {"id":ids[0],"text":"Predictable shifts","team":"Platform","importance":3},
            {"id":ids[1],"text":"Remote","team":null,"importance":3},
            {"id":ids[2],"text":"Training","team":null,"importance":1},
            {"id":ids[3],"text":"Nearby","team":null,"importance":2}
        ]}),
    );
    assert_eq!(next.assessment.attention, Some(0));
    assert_eq!(history.historical(id(2), id(8)).unwrap().attention, Some(1));
    assert!(history.apply(next.event.clone()).is_err());
    assert!(GoalHistory::replay(id(99), &[next.event]).is_err());
}

#[test]
fn same_observation_reconfirmed_later_does_not_rewrite_unavailable_history() {
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    let mut subject = company();
    subject.official = Some(OfficialEvidence {
        observation: id(90),
        digest: [42; 32],
        publisher: "Alder Works".into(),
        excerpt: "The team can work remotely.".into(),
        final_url: "https://example.org/about".into(),
        observed_at: 1_798_329_600,
        publisher_date: None,
        outcome: OfficialOutcome::Confirmed,
    });
    let propose =
        |history: &GoalHistory, request, input: serde_json::Value, company: &CompanyEvidence| {
            history
                .preview(
                    Draft {
                        association: id(2),
                        request: id(request),
                        at: 1_798_329_600 + request as i64,
                        today: today(),
                        change: Change::decode(&input.to_string()).unwrap(),
                        first_save: request == 3,
                    },
                    std::slice::from_ref(company),
                )
                .unwrap()
        };
    let initial = propose(
        &history,
        3,
        json!({"kind":"criteria","criteria":[{"text":"Remote","team":null,"importance":1}]}),
        &subject,
    );
    let criterion = initial.assessment.criteria[0].criterion.id;
    history.apply(initial.event).unwrap();
    let original = propose(
        &history,
        4,
        json!({"kind":"add","criterion":criterion,"direction":"supports","source":{"kind":"official"}}),
        &subject,
    );
    let mut different = subject.clone();
    different.official.as_mut().unwrap().excerpt = "A substituted passage.".into();
    assert!(
        history
            .validate_review(&original.event, &[different])
            .is_err()
    );
    let payload = serde_json::to_vec(&original.event).unwrap();
    assert_eq!(Event::decode(&payload).unwrap(), original.event);
    history.apply(original.event).unwrap();
    subject.official.as_mut().unwrap().outcome = OfficialOutcome::Unavailable;
    let revised = propose(
        &history,
        5,
        json!({"kind":"criteria","criteria":[
        {"id":criterion,"text":"Remote","team":null,"importance":3}]}),
        &subject,
    );
    assert_eq!(revised.assessment.attention, None);
    history.apply(revised.event).unwrap();
    subject.official.as_mut().unwrap().outcome = OfficialOutcome::Unchanged;
    assert_eq!(
        history
            .assessment(id(2), &[subject], 1_798_329_612)
            .unwrap()
            .attention,
        Some(3)
    );
    assert_eq!(history.historical(id(2), id(4)).unwrap().attention, Some(1));
    let unavailable = history.historical(id(2), id(5)).unwrap();
    assert_eq!(unavailable.attention, None);
    assert_eq!(
        unavailable.criteria[0].judgments[0].status,
        JudgmentStatus::OfficialUnavailable
    );
}

#[test]
fn correction_withdrawal_and_recreation_never_inherit_old_judgments() {
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    assert!(history.preview(Draft {
        association:id(2), request:id(3),at:1_798_329_603,today:today(),first_save:true,
        change:Change::decode(r#"{"kind":"criteria","criteria":[{"text":"Remote","team":null,"importance":2},{"text":"REMOTE","team":null,"importance":1}]}"#).unwrap(),
    }, &[company()]).is_err());
    let first = save(
        &mut history,
        3,
        json!({"kind":"criteria","criteria":[{"text":"Remote","team":null,"importance":2}]}),
    );
    let criterion = first.assessment.criteria[0].criterion.id;
    save(
        &mut history,
        4,
        json!({"kind":"add","criterion":criterion,"direction":"supports","source":personal(None)}),
    );
    save(
        &mut history,
        5,
        json!({"kind":"correct","judgment":id(4),"direction":"opposes","source":personal(None)}),
    );
    let withdrawn = save(&mut history, 6, json!({"kind":"withdraw","judgment":id(5)}));
    assert_eq!(withdrawn.assessment.attention, None);
    assert_eq!(
        withdrawn.assessment.criteria[0]
            .judgments
            .iter()
            .map(|j| j.status)
            .collect::<Vec<_>>(),
        [JudgmentStatus::Corrected, JudgmentStatus::Withdrawn]
    );
    save(&mut history, 7, json!({"kind":"criteria","criteria":[]}));
    let restored = save(
        &mut history,
        8,
        json!({"kind":"criteria","criteria":[{"text":"Remote","team":null,"importance":2}]}),
    );
    assert_ne!(restored.assessment.criteria[0].criterion.id, criterion);
    assert!(restored.assessment.criteria[0].judgments.is_empty());
    assert_eq!(history.historical(id(2), id(4)).unwrap().attention, Some(2));
    assert_eq!(
        history.historical(id(2), id(5)).unwrap().attention,
        Some(-2)
    );
    for n in 9..=10 {
        save(
            &mut history,
            n,
            json!({"kind":"criteria","criteria":[{"text":format!("Priority {n}"),"team":null,"importance":2}]}),
        );
    }
    let (page, next) = history.history(id(2), 0).unwrap();
    assert_eq!(page.len(), 8);
    assert_eq!(next, None);
    save(&mut history, 11, json!({"kind":"criteria","criteria":[]}));
    let (page, next) = history.history(id(2), 0).unwrap();
    assert_eq!(page.len(), 8);
    assert_eq!(next, Some(8));
    let (page, next) = history.history(id(2), next.unwrap()).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(next, None);
}

#[test]
fn goal_and_association_are_independent_even_with_identical_company_text() {
    let mut first_goal = GoalHistory::replay(id(1), &[]).unwrap();
    let mut second_goal = GoalHistory::replay(id(99), &[]).unwrap();
    let original = company();
    let namesake = CompanyEvidence {
        association: id(93),
        company: id(94),
        follow_request: id(95),
        ..company()
    };
    let companies = [namesake.clone(), original.clone()];
    let draft = |request, change: serde_json::Value| Draft {
        association: id(2),
        request: id(request),
        at: 1_798_329_600 + request as i64,
        today: today(),
        change: Change::decode(&change.to_string()).unwrap(),
        first_save: false,
    };
    let initial = first_goal
        .preview(
            draft(
                3,
                json!({"kind":"criteria","criteria":[
        {"text":"Remote","team":null,"importance":3}]}),
            ),
            &companies,
        )
        .unwrap();
    let criterion = initial.assessment.criteria[0].criterion.id;
    first_goal.apply(initial.event).unwrap();
    let second = second_goal
        .preview(
            draft(
                3,
                json!({"kind":"criteria","criteria":[
        {"text":"Short commute","team":null,"importance":2}]}),
            ),
            &companies,
        )
        .unwrap();
    second_goal.apply(second.event).unwrap();
    let change = draft(
        4,
        json!({"kind":"add","criterion":criterion,"direction":"supports","source":personal(None)}),
    );
    let preview = first_goal.preview(change, &companies).unwrap();
    assert_eq!(
        preview
            .comparison
            .iter()
            .map(|item| item.attention)
            .collect::<Vec<_>>(),
        [Some(3), None]
    );
    assert!(
        first_goal
            .validate_review(&preview.event, &[original.clone(), namesake.clone()])
            .is_err()
    );
    first_goal.apply(preview.event).unwrap();
    let replacement = CompanyEvidence {
        company: id(96),
        ..original
    };
    assert!(
        first_goal
            .assessment(id(2), &[replacement], 1_798_329_612)
            .is_err()
    );
    assert_eq!(
        second_goal
            .assessment(id(2), &companies, 1_798_329_612)
            .unwrap()
            .attention,
        None
    );
    assert_eq!(
        first_goal
            .assessment(namesake.association, &companies, 1_798_329_612)
            .unwrap()
            .attention,
        None
    );
}

#[test]
fn full_shelf_retains_real_official_text_and_rechecks_archives() {
    let source = OfficialEvidence {
        observation: id(3000),
        digest: [250; 32],
        publisher: "P".repeat(256),
        excerpt: "\"".repeat(16_384),
        final_url: "https://example.org/actual".into(),
        observed_at: 1_798_329_600,
        publisher_date: Some("2026-03-04T10:00:00Z".into()),
        outcome: OfficialOutcome::Confirmed,
    };
    let companies: Vec<_> = (2..=201)
        .map(|n| CompanyEvidence {
            association: id(n),
            company: id(1000 + n),
            follow_request: id(2000 + n),
            label: format!("{} · {} · {n}", "P".repeat(256), "Q".repeat(256)),
            authority_url: "https://example.org/authority".into(),
            official: Some(OfficialEvidence {
                observation: id(3000 + n),
                ..source.clone()
            }),
        })
        .collect();
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    let draft = |request, change: serde_json::Value| Draft {
        association: id(2),
        request: id(request),
        at: 1_798_329_601,
        today: today(),
        change: Change::decode(&change.to_string()).unwrap(),
        first_save: false,
    };
    let criteria = history
        .preview(
            draft(
                500,
                json!({"kind":"criteria","criteria":[
        {"text":"Remote","team":null,"importance":2}]}),
            ),
            &companies,
        )
        .unwrap();
    let criterion = criteria.assessment.criteria[0].criterion.id;
    assert_eq!(criteria.event.owner_association(), id(2));
    history.apply(criteria.event).unwrap();
    let saved = history
        .preview(
            draft(
                501,
                json!({"kind":"add","criterion":criterion,
        "direction":"supports","source":{"kind":"official"}}),
            ),
            &companies,
        )
        .unwrap();
    let payload = serde_json::to_vec(&saved.event).unwrap();
    assert!(payload.len() <= MAX_EVENT_BYTES);
    assert_eq!(Event::decode(&payload).unwrap(), saved.event);
    assert_eq!(
        saved.assessment.criteria[0].judgments[0]
            .passage
            .published
            .as_deref(),
        Some("2026-03-04T10:00:00Z")
    );
    let archived = |association, company, follow, observation| {
        let row = companies.iter().find(|row| {
            row.association == association && row.company == company && row.follow_request == follow
        })?;
        let mut source = row
            .official
            .clone()
            .filter(|source| source.observation == observation)?;
        source.outcome = OfficialOutcome::Unavailable;
        Some(source)
    };
    assert!(saved.event.verify_sources(archived).is_ok());
    assert!(
        saved
            .event
            .verify_sources(|a, c, f, o| {
                let mut record = archived(a, c, f, o)?;
                if a == id(2) {
                    record.publisher = "Substituted".into();
                }
                Some(record)
            })
            .is_err()
    );
    assert!(
        saved
            .event
            .verify_sources(|a, c, f, o| if a == id(201) {
                None
            } else {
                archived(a, c, f, o)
            })
            .is_err()
    );
    assert!(
        saved
            .event
            .verify_associations(|a, c, f| companies.iter().any(|row| (
                row.association,
                row.company,
                row.follow_request
            ) == (a, c, f)))
            .is_ok()
    );
    assert!(
        saved
            .event
            .verify_associations(|a, _, _| a != id(201))
            .is_err()
    );
}

#[test]
fn criteria_history_remains_readable_for_a_company_followed_later() {
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    let draft = |request, association, criteria: serde_json::Value| Draft {
        association,
        request: id(request),
        at: 1_798_329_601,
        today: today(),
        change: Change::decode(&json!({"kind":"criteria","criteria":criteria}).to_string())
            .unwrap(),
        first_save: request == 3,
    };
    assert!(
        history
            .preview(draft(3, id(2), json!([])), &[company()])
            .is_err()
    );
    let first = history
        .preview(
            draft(
                3,
                id(2),
                json!([{"text":"Remote","team":null,"importance":2}]),
            ),
            &[company()],
        )
        .unwrap();
    let key = first.assessment.criteria[0].criterion.id;
    history.apply(first.event).unwrap();
    let later = CompanyEvidence {
        association: id(91),
        company: id(92),
        follow_request: id(93),
        ..company()
    };
    let companies = [company(), later.clone()];
    assert!(
        history
            .preview(
                draft(
                    4,
                    id(2),
                    json!([{"id":key,"text":"Remote","team":null,"importance":2}])
                ),
                &companies
            )
            .is_err()
    );
    let (prior, next) = history.history(later.association, 0).unwrap();
    assert_eq!(prior.len(), 1);
    assert_eq!(next, None);
    assert!(prior[0].evidence.is_empty());
    assert_eq!(prior[0].assessment.components.unknown, 2);
    let remove = history
        .preview(draft(4, id(2), json!([])), &companies)
        .unwrap();
    assert!(remove.assessment.criteria.is_empty());
    history.apply(remove.event).unwrap();
    assert!(
        history
            .preview(draft(5, id(2), json!([])), &companies)
            .is_err()
    );
}
