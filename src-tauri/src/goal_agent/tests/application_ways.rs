use super::captured_packet_attachments::{attach_capture, save, stored_tree};
use super::saved_manual_listings::{manual, manual_id};
use super::*;
use crate::{
    application_actions::{self, ApplicationForm},
    application_commands, application_followup_commands,
    application_packet::{PacketVersion, VersionId},
    career_documents::{DocumentStore, inspect_history_document},
    career_history::inspect_history,
    goal_agent::{
        application_ways::{
            ApplicationWays, Browser, Form, Gmail, Listed, Portal, PortalAttempt, Posting,
            SavedPacket, Sent, describe, open_posting, version_gmail,
        },
        history,
    },
};
use std::fs;

fn version_id(goal: &str, vacancy: &str, operation: &str) -> VersionId {
    VersionId {
        goal_id: goal.into(),
        vacancy_id: vacancy.into(),
        operation_id: operation.into(),
    }
}

fn saved(version: &PacketVersion) -> SavedPacket {
    SavedPacket::Version {
        version: version_id(
            &version.operation.goal_id,
            &version.operation.vacancy_id,
            &version.operation.operation_id,
        ),
    }
}

fn reviewed(application: &Application, goal: &str) -> SavedPacket {
    SavedPacket::Version {
        version: version_id(
            goal,
            &application.review.vacancy_id,
            &application.review.packet_operation_id,
        ),
    }
}

/// Reading leaves every saved file as it was.
fn ways(f: &Fixture, packet: &SavedPacket) -> ApplicationWays {
    let before = stored_tree(f.root());
    let ways = describe(f.root(), packet, || {
        panic!("only a Campaign job can have a browser form")
    })
    .unwrap();
    assert!(
        stored_tree(f.root()) == before,
        "the read changed a saved file"
    );
    ways
}

fn send(f: &Fixture, goal: &str, application: Application, answer: Option<MailResult>) {
    let mail = FakeMail {
        response: Mutex::new(answer),
        ..FakeMail::default()
    };
    let request = f.approve(goal, application);
    tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        &mail,
        request,
    ))
    .unwrap();
    assert!(mail.sends.load(Ordering::SeqCst) == 1);
}

fn in_goal(f: &Fixture, goal: &str, confirmed: bool) -> Listed {
    Listed::GoalApplications(Sent {
        goal_title: Some(
            GoalStore::new(f.root())
                .get_existing_goal(goal)
                .unwrap()
                .title,
        ),
        goal_id: goal.into(),
        confirmed,
    })
}

#[test]
fn an_older_packet_names_the_reviewed_send_which_blocks_its_job() {
    for (answer, confirmed) in [(None, true), (Some(MailResult::Uncertain), false)] {
        let f = Fixture::new();
        f.fact(None, "Independent synthetic research.");
        let first = f.review(FIRST, "fixture/ways-older");
        let other = f.review(SECOND, "fixture/ways-older");
        let (first_packet, other_packet) = (reviewed(&first, FIRST), reviewed(&other, SECOND));

        let before = ways(&f, &first_packet);
        assert!(before.gmail == Gmail::UnverifiedAddress);
        assert!(before.form == Form::NotOffered);
        assert!(before.posting == Posting::NoAddress);
        assert!(before.test_portal.state == Portal::NotPaired);
        assert!(before.test_portal.attempt == PortalAttempt::None);
        assert!(before.earlier.applications.is_empty() && before.earlier.complete);

        send(&f, FIRST, first, answer);
        // The same job is named from every goal which has it.
        for packet in [&first_packet, &other_packet] {
            let after = ways(&f, packet);
            assert!(after.earlier.applications == [in_goal(&f, FIRST, confirmed)]);
            assert!(after.earlier.complete);
        }
    }
}

#[test]
fn an_unreadable_record_never_reads_as_no_earlier_application() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let first = f.review(FIRST, "fixture/ways-unreadable");
    let packet = reviewed(&first, FIRST);
    send(&f, FIRST, first, None);
    f.update(
        SECOND,
        UpdateAction::SaveContext {
            note: "Synthetic note.".into(),
        },
    );
    rusqlite::Connection::open(f.root().join("goal-agent.sqlite3"))
        .unwrap()
        .execute("UPDATE sessions SET state='{' WHERE goal_id=?1", [SECOND])
        .unwrap();
    let partial = ways(&f, &packet);
    assert!(partial.earlier.applications == [in_goal(&f, FIRST, true)]);
    assert!(!partial.earlier.complete);
    fs::write(f.root().join("application-actions.sqlite3"), "not a store").unwrap();
    let partial = ways(&f, &packet);
    assert!(partial.test_portal.attempt == PortalAttempt::Unreadable);
    assert!(!partial.earlier.complete);
}

#[test]
fn a_captured_packet_opens_its_saved_address_and_tells_the_portal_pairings_apart() {
    let f = Fixture::new();
    let fact = f.fact(None, "Independent synthetic research.");
    let posting = new_id();
    let address = format!("https://jobs.lever.co/synthetic/{posting}");
    let listing = serde_json::from_value(serde_json::json!({
        "schemaVersion": 2, "title": "Coastal research assistant", "employer": null,
        "excerpt": null, "observedAt": "2026-11-30T12:00:00.000Z",
        "source": {"kind": "lever-posting", "origin": "https://jobs.lever.co",
            "listingId": posting, "originalUrl": address}
    }))
    .unwrap();
    let vacancy = attach_capture(&f, FIRST, listing);
    let version = save(&f, FIRST, &vacancy, "Original motivation.");
    let packet = saved(&version);

    let read = ways(&f, &packet);
    assert!(read.gmail == Gmail::UnverifiedAddress);
    assert!(
        read.posting
            == Posting::Ready {
                address: address.clone()
            }
    );
    let before = stored_tree(f.root());
    let opened = std::cell::RefCell::new(Vec::new());
    open_posting(f.root(), &packet, |address| {
        opened.borrow_mut().push(address.to_owned());
        Ok(())
    })
    .unwrap();
    assert!(opened.into_inner() == [address]);
    let closed = open_posting(f.root(), &packet, |_| Err(std::io::Error::other("no")));
    assert!(closed.unwrap_err().code == "open_unavailable");
    assert!(stored_tree(f.root()) == before);

    let pairing = f.root().join("controlled-portal.json");
    fs::write(&pairing, "{}").unwrap();
    assert!(ways(&f, &packet).test_portal.state == Portal::Damaged);
    fs::write(
        &pairing,
        serde_json::json!({
            "version":1,"destinationId":new_id(),"port":40000,"token":"0".repeat(64),
            "certificate":crate::controlled_portal::PORTAL_CERTIFICATE,"requireCheckpoint":false,
        })
        .to_string(),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&pairing, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(ways(&f, &packet).test_portal.state == Portal::Paired);

    f.fact(Some(&fact), "Corrected synthetic research.");
    let changed = ways(&f, &packet);
    assert!(changed.gmail == Gmail::DocumentsChanged);
    fs::remove_file(&pairing).unwrap();
    assert!(ways(&f, &packet).test_portal.state == Portal::NotPaired);
}

/// Pair the controlled test portal of this computer.
fn pair(f: &Fixture) {
    let pairing = f.root().join("controlled-portal.json");
    fs::write(
        &pairing,
        serde_json::json!({
            "version":1,"destinationId":new_id(),"port":40000,"token":"0".repeat(64),
            "certificate":crate::controlled_portal::PORTAL_CERTIFICATE,"requireCheckpoint":false,
        })
        .to_string(),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&pairing, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn a_saved_job_which_cannot_be_read_is_not_changed_documents() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let application = f.review(FIRST, "fixture/ways-lost-job");
    let packet = reviewed(&application, FIRST);
    pair(&f);
    let store = f.root().join("goal-vacancies.sqlite3");
    let saved = fs::read(&store).unwrap();
    assert!(ways(&f, &packet).gmail == Gmail::UnverifiedAddress);
    for broken in [Some(&b"not a store"[..]), Some(&[]), None] {
        match broken {
            Some(bytes) => fs::write(&store, bytes).unwrap(),
            None => fs::remove_file(&store).unwrap(),
        }
        // `ways` also asserts that every file stays byte for byte the same.
        let read = ways(&f, &packet);
        assert!(read.gmail == Gmail::Unreadable);
        assert!(read.test_portal.state == Portal::NotOffered);
        fs::write(&store, &saved).unwrap();
    }
}

#[test]
fn a_test_portal_attempt_is_recorded_and_named() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let application = f.review(FIRST, "fixture/ways-portal");
    let packet = reviewed(&application, FIRST);
    pair(&f);
    let version = version_id(
        FIRST,
        &application.review.vacancy_id,
        &application.review.packet_operation_id,
    );
    let review = application_commands::review_packet(
        f.root(),
        version,
        ApplicationForm {
            name: "Synthetic applicant".into(),
            reply_address: "candidate@example.invalid".into(),
            message: String::new(),
        },
    )
    .unwrap();
    let attempt = application_actions::approve(f.root(), &review)
        .unwrap()
        .attempt_id;
    let approved = ways(&f, &packet);
    assert!(approved.test_portal.attempt == PortalAttempt::Recorded);
    assert!(approved.earlier.applications.is_empty());

    // What a submission reserves before it contacts the portal.
    let source = crate::application_packet::require_delivery_packet(
        f.root(),
        &version_id(
            FIRST,
            &application.review.vacancy_id,
            &application.review.packet_operation_id,
        ),
    )
    .unwrap()
    .reviewed
    .source;
    history::claim_portal(f.root(), &source, &attempt).unwrap();
    let claimed = ways(&f, &packet);
    assert!(matches!(claimed.earlier.applications.as_slice(),
            [Listed::TestPortalApplications(sent)] if sent.goal_id == FIRST && !sent.confirmed));

    // A reservation which no saved attempt explains is listed nowhere.
    let g = Fixture::new();
    g.fact(None, "Independent synthetic research.");
    let other = g.review(FIRST, "fixture/ways-portal");
    let other_packet = reviewed(&other, FIRST);
    history::claim_portal(g.root(), &source_of(&g, &other), &new_id()).unwrap();
    assert!(matches!(
        ways(&g, &other_packet).earlier.applications.as_slice(),
        [Listed::Unlisted(_)]
    ));
}

fn source_of(f: &Fixture, application: &Application) -> crate::vacancy_assessment::EvidenceSource {
    crate::application_packet::require_delivery_packet(
        f.root(),
        &version_id(
            FIRST,
            &application.review.vacancy_id,
            &application.review.packet_operation_id,
        ),
    )
    .unwrap()
    .reviewed
    .source
}

#[test]
fn an_imported_history_and_an_older_official_packet_are_named() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let posting = new_id();
    let address = format!("https://jobs.lever.co/synthetic/{posting}");
    let listing = serde_json::from_value(serde_json::json!({
        "schemaVersion": 2, "title": "Coastal research assistant", "employer": null,
        "excerpt": null, "observedAt": "2026-11-30T12:00:00.000Z",
        "source": {"kind": "lever-posting", "origin": "https://jobs.lever.co",
            "listingId": posting, "originalUrl": address}
    }))
    .unwrap();
    let vacancy = attach_capture(&f, FIRST, listing);
    let version = save(&f, FIRST, &vacancy, "Original motivation.");
    let packet = saved(&version);
    assert!(ways(&f, &packet).earlier.applications.is_empty());

    let rows = serde_json::json!({"version":1,"rows":[
        {"source":"https://jobs.lever.co","posting":posting,"kind":"apply","status":"sent"}]});
    let imported = inspect_history_document(
        "previous-applications.json",
        &inspect_history(rows.to_string().into_bytes()).unwrap(),
    )
    .unwrap();
    let meta = imported.metadata();
    let stored = DocumentStore::new(f.root())
        .import(
            &imported,
            &meta.token,
            &meta.content_digest,
            "history",
            None,
            &new_id(),
        )
        .unwrap();
    let mapping = serde_json::json!({
        "sourceAuthority":"source","postingId":"posting","outcome":"status",
        "reportedValues":["sent"],"uncertainValues":[],"recordKind":"kind",
        "applicationValues":["apply"]});
    let input = serde_json::from_value(serde_json::json!({"version":1,
        "fileVersionId":stored.file_version_id,"contentDigest":stored.content_digest,
        "mapping":mapping}))
    .unwrap();
    let reviewed_rows = history::review(f.root(), input, 100).unwrap();
    let input = serde_json::from_value(serde_json::json!({"version":1,"operationId":new_id(),
        "previewToken":reviewed_rows["previewToken"],"fileVersionId":stored.file_version_id,
        "contentDigest":stored.content_digest,
        "mappingDigest":reviewed_rows["batch"]["mappingDigest"],"mapping":mapping,
        "acceptedRowIds":[reviewed_rows["batch"]["rows"][0]["rowId"]]}))
    .unwrap();
    history::confirm(f.root(), input, 101).unwrap();
    assert!(ways(&f, &packet).earlier.applications == [Listed::ImportedHistory]);

    // Versions before the searches could save a packet of an official source.
    let mut older = version.clone();
    older.reviewed.source.browser_observation = None;
    older.reviewed.source.official_source = Some(
        serde_json::from_value(serde_json::json!({
            "authority":"lever","tenant":"synthetic","postingId":posting,
            "verificationId":new_id(),"responseSha256":"a".repeat(64),
            "contentSha256":"a".repeat(64),"textSha256":"a".repeat(64)
        }))
        .unwrap(),
    );
    assert!(version_gmail(f.root(), &older, true) == Gmail::CampaignPacketNeeded);
}

#[test]
fn a_typed_packet_offers_no_send() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let listing = manual(&f, Some(FIRST), "Coastal research assistant", None);
    let version = save(&f, FIRST, &manual_id(&listing), "Original motivation.");
    let read = ways(&f, &saved(&version));
    assert!(read.gmail == Gmail::TypedListing);
    assert!(read.form == Form::NotOffered);
    // The typed address is not `https`.
    assert!(read.posting == Posting::NoAddress);
    assert!(read.test_portal.state == Portal::TypedListing);
    assert!(read.earlier.applications.is_empty() && read.earlier.complete);
    let refused = open_posting(f.root(), &saved(&version), |_| {
        panic!("no address may be opened")
    });
    assert!(refused.unwrap_err().code == "source_unavailable");
}

#[test]
fn a_packet_which_is_not_saved_is_refused() {
    let f = Fixture::new();
    let missing = SavedPacket::Version {
        version: version_id(FIRST, "fixture/nothing", &new_id()),
    };
    let error = describe(f.root(), &missing, || Browser::Unsupported).unwrap_err();
    assert!(error.code == "packet_not_found");
}

/// The page sends these two requests and reads these names.
#[test]
fn the_page_and_the_native_read_agree_on_the_names() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let application = f.review(FIRST, "fixture/ways-names");
    let request = serde_json::json!({"kind":"version","version":{
        "goalId": FIRST,
        "vacancyId": application.review.vacancy_id,
        "operationId": application.review.packet_operation_id,
    }});
    let packet: SavedPacket = serde_json::from_value(request.clone()).unwrap();
    send(&f, FIRST, application, None);
    let answer = serde_json::to_value(ways(&f, &packet)).unwrap();
    assert!(
        answer
            == serde_json::json!({
                "gmail": {"state":"unverified_address"},
                "form": {"state":"not_offered"},
                "posting": {"state":"no_address"},
                "testPortal": {"state":"not_paired","attempt":"none"},
                "earlier": {"complete":true,"applications":[{
                    "listed":"goal_applications","goalId":FIRST,
                    "goalTitle":"Synthetic coastal goal","confirmed":true,
                }]},
            })
    );
    let documents = serde_json::json!({"kind":"documents","operation":{
        "packetVersionId": new_id(), "reviewDigest": "0".repeat(64),
    }});
    let documents: SavedPacket = serde_json::from_value(documents).unwrap();
    let error = describe(f.root(), &documents, || Browser::Unsupported).unwrap_err();
    assert!(error.code == "packet_not_found");
    let mut extra = request;
    extra["address"] = serde_json::json!("https://jobs.example.com/other");
    assert!(serde_json::from_value::<SavedPacket>(extra).is_err());

    // The page's tests read the same file, so a renamed field fails one side.
    let shared: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../src/filled-form-entry.fixture.json"
    ))
    .unwrap();
    let form = |filled_only| {
        serde_json::to_value(Listed::FormPage {
            sent: Sent {
                goal_id: shared["goalId"].as_str().unwrap().into(),
                goal_title: None,
                confirmed: false,
            },
            packet: crate::campaign_document_packet::Operation {
                packet_version_id: shared["packet"]["packetVersionId"]
                    .as_str()
                    .unwrap()
                    .parse()
                    .unwrap(),
                review_digest: "0".repeat(64),
            },
            filled_only,
        })
        .unwrap()
    };
    assert!(form(true) == shared);
    // A form which was submitted is sent without the field.
    assert!(form(false).get("filledOnly").is_none());
}

/// The list under Today, Applications. Reading leaves every saved file as it was.
fn listed(f: &Fixture) -> serde_json::Value {
    let before = stored_tree(f.root());
    let history = application_followup_commands::history(f.root()).unwrap();
    assert!(
        stored_tree(f.root()) == before,
        "the read changed a saved file"
    );
    serde_json::to_value(history).unwrap()
}

fn title_of(f: &Fixture, goal: &str) -> String {
    GoalStore::new(f.root())
        .get_existing_goal(goal)
        .unwrap()
        .title
}

#[test]
fn sent_applications_of_every_goal_are_listed_with_their_state() {
    let f = Fixture::new();
    assert!(listed(&f)["sent"] == serde_json::json!({"applications":[],"unreadableGoals":[]}));
    f.fact(None, "Independent synthetic research.");
    let confirmed = f.review(FIRST, "fixture/sent-confirmed");
    let unconfirmed = f.review(SECOND, "fixture/sent-unconfirmed");
    let expected = |goal: &str, application: &Application, confirmed: bool| {
        serde_json::json!({
            "listed":"goal_applications","applicationId":application.id,"goalId":goal,
            "goalTitle":title_of(&f, goal),"role":application.review.vacancy_title,
            "confirmed":confirmed,
        })
    };
    let rows = [
        expected(FIRST, &confirmed, true),
        expected(SECOND, &unconfirmed, false),
    ];
    send(&f, FIRST, confirmed, None);
    send(&f, SECOND, unconfirmed, Some(MailResult::Uncertain));
    // A review which was not sent is no application.
    f.review(SECOND, "fixture/sent-drafted");
    let read = listed(&f);
    let applications = read["sent"]["applications"].as_array().unwrap();
    assert!(applications.len() == 2 && rows.iter().all(|row| applications.contains(row)));
    assert!(read["sent"]["unreadableGoals"] == serde_json::json!([]));

    // One unreadable goal hides only its own rows.
    rusqlite::Connection::open(f.root().join("goal-agent.sqlite3"))
        .unwrap()
        .execute("UPDATE sessions SET state='{' WHERE goal_id=?1", [SECOND])
        .unwrap();
    let partial = listed(&f);
    assert!(partial["sent"]["applications"] == serde_json::json!([rows[0]]));
    assert!(partial["sent"]["unreadableGoals"] == serde_json::json!([title_of(&f, SECOND)]));

    fs::write(f.root().join("goal-agent.sqlite3"), "not a store").unwrap();
    assert!(listed(&f)["sent"].is_null());
}

#[test]
fn test_portal_attempts_are_listed_only_while_a_portal_is_paired() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let application = f.review(FIRST, "fixture/sent-portal");
    let packet = reviewed(&application, FIRST);
    pair(&f);
    let version = version_id(
        FIRST,
        &application.review.vacancy_id,
        &application.review.packet_operation_id,
    );
    let review = application_commands::review_packet(
        f.root(),
        version,
        ApplicationForm {
            name: "Synthetic applicant".into(),
            reply_address: "candidate@example.invalid".into(),
            message: String::new(),
        },
    )
    .unwrap();
    let attempt = application_actions::approve(f.root(), &review)
        .unwrap()
        .attempt_id;
    history::claim_portal(f.root(), &source_of(&f, &application), &attempt).unwrap();
    let attempts = |read: &serde_json::Value| read["applications"].as_array().unwrap().len();

    let paired = listed(&f);
    assert!(attempts(&paired) == 1);
    // A test portal attempt is no Gmail or browser application.
    assert!(paired["sent"]["applications"] == serde_json::json!([]));

    let pairing = f.root().join("controlled-portal.json");
    fs::write(&pairing, "{}").unwrap();
    assert!(attempts(&listed(&f)) == 1);
    fs::remove_file(&pairing).unwrap();
    assert!(attempts(&listed(&f)) == 0);
    // The ways do not name a list which does not show it.
    assert!(matches!(
        ways(&f, &packet).earlier.applications.as_slice(),
        [Listed::Unlisted(_)]
    ));
    pair(&f);
    assert!(attempts(&listed(&f)) == 1);
}

#[test]
fn an_unreadable_test_portal_history_hides_only_its_own_rows() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let application = f.review(FIRST, "fixture/sent-beside-portal");
    send(&f, FIRST, application, None);
    pair(&f);
    assert!(listed(&f)["testPortalUnreadable"].is_null());
    fs::write(f.root().join("application-actions.sqlite3"), "not a store").unwrap();
    let read = listed(&f);
    assert!(read["testPortalUnreadable"] == true);
    assert!(read["applications"] == serde_json::json!([]));
    assert!(read["sent"]["applications"].as_array().unwrap().len() == 1);
}

#[test]
fn the_records_which_the_list_leaves_out_are_named() {
    let f = Fixture::new();
    f.fact(None, "Independent synthetic research.");
    let none = listed(&f);
    assert!(none["sent"]["importedHistory"].is_null() && none["sent"]["ownReports"].is_null());
    let add = |id: &str, state: &str| {
        Store::new(f.root())
            .write_history(|tx| {
                tx.execute(
                    "INSERT INTO history_rows VALUES ('synthetic',?1,?2,NULL,NULL)",
                    [id, state],
                )?;
                Ok(())
            })
            .unwrap();
    };
    // A contact alone is no application.
    add("first", "contact");
    assert!(listed(&f)["sent"]["importedHistory"].is_null());
    add("second", "review_required");
    assert!(listed(&f)["sent"]["importedHistory"] == true);

    let writing = f
        .root()
        .join("applicant-registry-synthetic/applicant-writing-synthetic");
    fs::create_dir_all(&writing).unwrap();
    assert!(listed(&f)["sent"]["ownReports"].is_null());
    fs::write(writing.join("prior-application-reports.sqlite3"), "").unwrap();
    assert!(listed(&f)["sent"]["ownReports"] == true);
}
