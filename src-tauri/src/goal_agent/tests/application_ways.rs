use super::captured_packet_attachments::{attach_capture, save, stored_tree};
use super::saved_manual_listings::{manual, manual_id};
use super::*;
use crate::{
    application_packet::{PacketVersion, VersionId},
    goal_agent::application_ways::{
        ApplicationWays, Browser, Form, Gmail, Listed, Portal, PortalAttempt, Posting, SavedPacket,
        Sent, describe, open_posting,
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

    let form = Listed::FormPage {
        sent: Sent {
            goal_id: FIRST.into(),
            goal_title: None,
            confirmed: false,
        },
        packet: crate::campaign_document_packet::Operation {
            packet_version_id: uuid::Uuid::nil(),
            review_digest: "0".repeat(64),
        },
    };
    assert!(
        serde_json::to_value(form).unwrap()
            == serde_json::json!({
                "listed":"form_page","goalId":FIRST,"goalTitle":null,"confirmed":false,
                "packet":{"packetVersionId":uuid::Uuid::nil(),"reviewDigest":"0".repeat(64)},
            })
    );
}
