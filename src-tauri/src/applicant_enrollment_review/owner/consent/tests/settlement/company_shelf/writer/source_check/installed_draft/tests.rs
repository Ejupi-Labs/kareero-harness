use super::{priorities::priority_visits_match, *};

fn evidence() -> Evidence {
    Evidence {
        goal: Uuid::new_v4(),
        applicant: Applicant {
            applicant_id: Uuid::new_v4(),
            enrollment_generation: Uuid::new_v4(),
            selection_generation: Uuid::new_v4(),
        },
        companies: std::array::from_fn(|_| Company {
            request: Uuid::new_v4(),
            company: Uuid::new_v4(),
            association: Uuid::new_v4(),
            observation: Uuid::new_v4(),
        }),
        documents: std::array::from_fn(|index| Document {
            filename: FILENAME.into(),
            file_version_id: Uuid::new_v4(),
            content_digest: hex(&Sha256::digest(PDFS[index])),
        }),
        original_digest: "a".repeat(64),
    }
}

#[test]
fn installed_draft_fixture_accepts_only_the_designated_home_and_exact_role() {
    for (path, allowed) in [
        ("/var/lib/kareero-draft.Abc0123456/home", true),
        ("/var/lib/kareero-draft.Abc0123456/home/elsewhere", false),
        ("/var/lib/kareero-draft.Abc012345_/home", false),
        ("/var/lib/kareero-draft.Abc012345/home", false),
        ("/var/lib/kareero-cv.Abc0123456/home", false),
    ] {
        assert_eq!(fixture_home(Path::new(path)), allowed);
    }
    let good = [
        SEED,
        "--exact",
        "--ignored",
        "--show-output",
        "--test-threads=1",
    ];
    assert!(exact_role(good.iter().map(OsStr::new), SEED));
    assert!(!exact_role(good.iter().map(OsStr::new), READ));
    assert!(!exact_role(
        good.iter().map(OsStr::new).chain([OsStr::new(SEED)]),
        SEED
    ));
    assert!(!exact_role(good[..4].iter().map(OsStr::new), SEED));
}

#[test]
fn installed_draft_handoff_rejects_replaced_identity_and_noncanonical_evidence() {
    let original = evidence();
    let canonical = serde_json::to_vec(&original).unwrap();
    assert!(decode(&canonical).is_some());
    let mut reversed = evidence();
    reversed.documents.swap(0, 1);
    assert!(decode(&serde_json::to_vec(&reversed).unwrap()).is_none());
    let mut same_company = evidence();
    same_company.companies[1].company = same_company.companies[0].company;
    assert!(decode(&serde_json::to_vec(&same_company).unwrap()).is_none());
    let mut padded = canonical;
    padded.extend_from_slice(b"\n\n");
    assert!(decode(&padded).is_none());
    assert!(decode(&vec![b'a'; MAX_INPUT + 1]).is_none());
}

#[test]
fn installed_readback_requires_both_original_revisions_and_a_separate_private_note() {
    let witness = evidence();
    let source =
        json!({"officialDomain":"alder.example","channel":{"scope":"Unsolicited applications"}});
    let history = json!([
        {"revision":2,"savedAt":20,"document":draft_document(&witness.documents[1]),"source":source,"introduction":INTRODUCTIONS[1]},
        {"revision":1,"savedAt":10,"document":draft_document(&witness.documents[0]),"source":source,"introduction":INTRODUCTIONS[0]}
    ]);
    assert!(drafts_match(&history, &source, &witness.documents));
    let rows = [
        json!({"note":NOTE,"source":source,"drafts":history}),
        json!({"note":null,"drafts":[]}),
    ];
    assert!(visit_matches(&rows, &witness.documents));
    for (index, field, wrong) in [
        (0, "note", json!(INTRODUCTIONS[0])),
        (1, "note", json!(NOTE)),
        (1, "drafts", history.clone()),
    ] {
        let mut changed = rows.clone();
        changed[index][field] = wrong;
        assert!(!visit_matches(&changed, &witness.documents));
    }
    for (field, wrong) in [
        ("introduction", json!(NOTE)),
        ("revision", json!(1)),
        ("document", draft_document(&witness.documents[0])),
        ("source", json!({})),
    ] {
        let mut changed = history.clone();
        changed[0][field] = wrong;
        assert!(!drafts_match(&changed, &source, &witness.documents));
    }
    for changed in [
        json!([]),
        json!([history[0]]),
        json!([history[1], history[0]]),
        json!([history[0], history[1], history[1]]),
    ] {
        assert!(!drafts_match(&changed, &source, &witness.documents));
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn installed_company_follow_uses_the_admitted_original_owner_and_first_confirmation() {
    let (profile, config) = isolated_application_paths();
    let original = confirm_with_original_writing(&profile, &config);
    let frame = start_frame(&config, &profile);
    let exact_goal = goal(&profile);
    let mut crossed = input(&frame, exact_goal);
    crossed.owner.writing_child = Uuid::new_v4();
    let seen = std::cell::RefCell::new(Vec::new());
    assert!(
        seed_company_follow(&config, &profile, exact_goal, crossed, true, |stage| {
            seen.borrow_mut().push(stage)
        })
        .is_err()
    );
    assert_eq!(seen.replace(Vec::new()), ["writer"]);

    let [first, peer] = company_inputs(&frame, exact_goal);
    for (record, domain) in [(&first, "alder.example"), (&peer, "other-alder.example")] {
        let proof: Value = serde_json::from_str(&record.observation.source_proof).unwrap();
        assert_eq!(proof["official_domain"], domain);
        assert_eq!(proof["qualifier"], "/works");
        assert_eq!(proof["source_authority"], record.observation.source_url);
    }
    let exact_request = first.request;
    let saved = seed_company_follow(&config, &profile, exact_goal, first, true, |stage| {
        seen.borrow_mut().push(stage)
    })
    .unwrap();
    assert_eq!(
        *seen.borrow(),
        ["writer", "proof", "save", "confirmation", "follow"]
    );
    assert_eq!(saved.request, exact_request);
    assert_eq!(saved.goal, exact_goal);
    assert!(saved.outcome == FollowOutcome::Saved);
    seen.borrow_mut().clear();
    let other = seed_company_follow(&config, &profile, exact_goal, peer, false, |stage| {
        seen.borrow_mut().push(stage)
    })
    .unwrap();
    assert_eq!(
        *seen.borrow(),
        ["writer", "proof", "save", "confirmation", "follow"]
    );
    assert_eq!(other.goal, exact_goal);
    assert_ne!(other.company, saved.company);
    assert_ne!(other.association, saved.association);
    assert_ne!(other.request, saved.request);
    assert!(other.outcome == FollowOutcome::Saved);

    assert_eq!(
        original.applicant_id,
        Uuid::parse_str(&frame.applicant).unwrap()
    );
    println!("KAREERO_COMPANY_SHELF_CHECK draft original=1 peer=1");
}

#[test]
fn installed_priority_readback_requires_the_two_exact_cold_projections() {
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    let requests = [Uuid::new_v4(), Uuid::new_v4()];
    let times = [DATE + 300, DATE + 301];
    let commits = std::array::from_fn(|index| (requests[index], times[index]));
    let criteria = [
        json!({"id":ids[0],"text":"Publishes company information","team":null,"importance":3}),
        json!({"id":ids[1],"text":"Predictable shifts","team":"Platform","importance":2}),
    ];
    let passage = |url| {
        json!({"description":"Alder Works","sourceType":"Official company evidence",
        "url":url,"quote":"Alder Works company information","accessed":"2023-11-14","published":null,"team":null})
    };
    let official = |url| json!({"passage":passage(url),"outcome":"confirmed","observedAt":DATE});
    let judgment = json!({"id":requests[1],"criterion":ids[0],"direction":"supports","passage":passage(URL),
        "official":true,"at":times[1],"status":"active","statusAt":null});
    let unknown = json!({"favorable":0,"contrary":0,"conflicting":0,"unknown":5});
    let supported = json!({"favorable":3,"contrary":0,"conflicting":0,"unknown":2});
    let initial = json!({"criteriaRevision":1,"criteriaEffectiveAt":times[0],"evidenceRevision":0,
    "components":unknown,"attention":null,"criteria":[
      {"criterion":criteria[0],"outcome":"unknown","judgments":[]},
      {"criterion":criteria[1],"outcome":"unknown","judgments":[]}
    ]});
    let mut assessed = initial.clone();
    assessed["evidenceRevision"] = json!(1);
    assessed["components"] = supported.clone();
    assessed["attention"] = json!(3);
    assessed["criteria"][0]["outcome"] = json!("favorable");
    assessed["criteria"][0]["judgments"] = json!([judgment]);
    let comparison = json!([
        {"label":"Alder Works · /works","authorityUrl":URL,"attention":3,"components":supported},
        {"label":"Alder Works · /works","authorityUrl":PEER_PAGE,"attention":null,"components":unknown}
    ]);
    let current = [
        json!({"assessment":assessed,"comparison":comparison,"official":official(URL)}),
        json!({"assessment":initial,"comparison":comparison,"official":official(PEER_PAGE)}),
    ];
    let first =
        json!({"position":1,"at":times[0],"kind":"criteria","assessment":initial,"evidence":[]});
    let second = json!({"position":2,"at":times[1],"kind":"add","assessment":assessed,"evidence":[judgment]});
    let history = [
        json!({"entries":[first,second],"after":null}),
        json!({"entries":[first],"after":null}),
    ];
    assert!(priority_visits_match(&current, &history, commits));
    for (index, field, wrong) in [
        (0, "attention", json!(5)),
        (1, "attention", json!(0)),
        (0, "criteriaEffectiveAt", json!(times[1])),
    ] {
        let mut changed = current.clone();
        changed[index]["assessment"][field] = wrong;
        assert!(!priority_visits_match(&changed, &history, commits));
    }
    for (name, wrong) in [
        ("accessed", json!("2023-11-15")),
        ("url", json!(PEER_PAGE)),
        ("quote", json!("We welcome unsolicited applications.")),
        ("team", json!("Platform")),
    ] {
        let mut changed = current.clone();
        changed[0]["assessment"]["criteria"][0]["judgments"][0]["passage"][name] = wrong;
        assert!(!priority_visits_match(&changed, &history, commits));
    }
    let mut changed = history.clone();
    changed[1]["entries"] = changed[0]["entries"].clone();
    assert!(!priority_visits_match(&current, &changed, commits));
    assert!(!priority_visits_match(
        &current,
        &history,
        [commits[1], commits[0]]
    ));
}

#[test]
fn installed_priorities_is_a_separate_exact_read_only_role() {
    let good = [
        PRIORITIES_READ,
        "--exact",
        "--ignored",
        "--show-output",
        "--test-threads=1",
    ];
    assert!(exact_role(good.iter().map(OsStr::new), PRIORITIES_READ));
    assert!(!exact_role(good.iter().map(OsStr::new), READ));
    assert!(!exact_role(good.iter().map(OsStr::new), SEED));
}

#[test]
fn the_ordinary_draft_reader_rejects_even_a_partial_comparison_or_history_extension() {
    for name in [
        "followed_company_priority_events",
        "followed_company_priority_head",
        "followed_company_application_events",
        "followed_company_application_head",
        "followed_company_application_format",
    ] {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        assert!(draft_only(&db));
        db.execute(&format!("CREATE TABLE {name} (slot INTEGER)"), [])
            .unwrap();
        assert!(!draft_only(&db));
    }
}

#[test]
fn installed_history_handoff_requires_exact_seed_and_lowercase_marker() {
    let seed = serde_json::to_vec(&evidence()).unwrap();
    let marker = "a".repeat(64);
    let joined = [seed.as_slice(), b"\n", marker.as_bytes()].concat();
    assert_eq!(
        history::parse_handoff(&joined),
        Some((seed.as_slice(), marker.as_str()))
    );
    for wrong in [
        seed.clone(),
        [joined.as_slice(), b"\n"].concat(),
        [seed.as_slice(), b"\n\n", marker.as_bytes()].concat(),
        [seed.as_slice(), b"\n", &marker.as_bytes()[1..]].concat(),
        [seed.as_slice(), b"\n", marker.to_uppercase().as_bytes()].concat(),
    ] {
        assert!(history::parse_handoff(&wrong).is_none());
    }
    for role in [BIND_DRAFTS, HISTORY_READ] {
        let args = [
            role,
            "--exact",
            "--ignored",
            "--show-output",
            "--test-threads=1",
        ];
        assert!(exact_role(args.iter().map(OsStr::new), role));
        for other in [SEED, READ, PRIORITIES_READ, BIND_DRAFTS, HISTORY_READ] {
            assert_eq!(
                exact_role(args.iter().map(OsStr::new), other),
                role == other
            );
        }
    }
}
