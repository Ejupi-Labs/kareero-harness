use super::*;
use crate::{
    application_packet as packet, packet_export,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, ProfileFact, normalize},
};
use packet::{FactWording, PacketDraft, PacketReviews, VersionId};
use std::fs;
use uuid::Uuid;

fn fact(f: &Fixture, old: Option<&ProfileFact>, contribution: &str) -> ProfileFact {
    let input = normalize(ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: old.map(|f| f.id.clone()),
        expected_revision: old.map(|f| f.revision.clone()),
        kind: "project".into(),
        contribution: contribution.into(),
        source: "Private field notebook, page 17".into(),
    })
    .unwrap();
    match ProfileFactStore::new(f.dir.path()).confirm(input).unwrap() {
        ConfirmationResult::Committed { current_fact, .. } => current_fact,
        _ => panic!("expected confirmation"),
    }
}
fn input(f: &Fixture, scope: GetInput) -> PacketDraft {
    let chosen = packet::context(f.dir.path(), scope)
        .unwrap()
        .postings
        .remove(0);
    PacketDraft{selection:chosen.selection,base_version:0,name:"Alex Marin".into(),contact:"alex@example.invalid".into(),narrative:"I would like to bring my fieldwork experience to the water quality team and learn how your team interprets seasonal changes.".into(),narrative_approved:true,facts:vec![]}
}
fn wording(f: &ProfileFact) -> FactWording {
    FactWording {
        id: f.id.clone(),
        revision: f.revision.clone(),
        cv: f.contribution.clone(),
        letter: f.contribution.clone(),
        wording_approved: false,
    }
}
fn scope(v: &SavedVacancy) -> GetInput {
    GetInput {
        goal_id: v.goal_id.clone(),
        vacancy_id: v.vacancy_id.clone(),
    }
}
fn id(v: &packet::PacketVersion) -> VersionId {
    VersionId {
        goal_id: v.operation.goal_id.clone(),
        vacancy_id: v.operation.vacancy_id.clone(),
        operation_id: v.operation.operation_id.clone(),
    }
}
fn sample(f: &Fixture) -> (SavedVacancy, PacketDraft, ProfileFact) {
    let vacancy = f.keep(&f.search(FIRST));
    let fact = fact(
        f,
        None,
        "I analysed water samples from three local streams and documented the seasonal differences.",
    );
    let mut d = input(f, scope(&vacancy));
    d.facts.push(wording(&fact));
    (vacancy, d, fact)
}

#[test]
fn manual_packet_reviews_the_exact_entered_job_and_exports_one_cold_version() {
    use super::assessment_tests::{entered_listing, manual_scope};
    let f = Fixture::new();
    let dir = f.dir.path();
    let entered = entered_listing(
        &f,
        Some(FIRST),
        Some("Work on site in Lausanne. One day a week from home."),
    );
    let other = entered_listing(&f, Some(SECOND), None);
    let previous = f.keep(&f.search(FIRST));
    let reviewer = PacketReviews::default();
    let mut previous_draft = input(&f, scope(&previous));
    let confirmed = fact(&f, None, "Wrote and reviewed four laboratory reports.");
    previous_draft.facts.push(wording(&confirmed));
    let old = reviewer
        .save(
            dir,
            reviewer
                .preview(dir, previous_draft)
                .unwrap()
                .operation
                .unwrap(),
        )
        .unwrap();
    let old_bytes = packet_export::version_documents(dir, &id(&old)).unwrap();
    assert!(
        serde_json::to_value(&old.reviewed.source)
            .unwrap()
            .get("manualObservation")
            .is_none()
    );

    let mut draft = input(&f, manual_scope(FIRST, &entered));
    draft.narrative_approved = false;
    let missing = reviewer.preview(dir, draft.clone()).unwrap();
    assert!(missing.operation.is_none());
    assert!(!missing.questions.is_empty());
    draft.facts.push(wording(&confirmed));
    draft.narrative_approved = true;
    let reviewed = reviewer.preview(dir, draft.clone()).unwrap();
    assert!(reviewed.questions.is_empty());
    let source = serde_json::to_value(reviewed.reviewed.source.clone()).unwrap();
    assert_eq!(
        source["manualObservation"],
        serde_json::to_value(&entered).unwrap()
    );
    assert_eq!(source["provider"], "Manual");
    for paragraph in reviewed
        .reviewed
        .documents
        .cv
        .iter()
        .chain(&reviewed.reviewed.documents.letter)
    {
        assert!(!paragraph.text.contains(&entered.url));
        assert!(!paragraph.text.contains(entered.excerpt.as_deref().unwrap()));
        assert!(!paragraph.text.contains("Entered manually"));
    }
    let stale = reviewer
        .preview(dir, draft.clone())
        .unwrap()
        .operation
        .unwrap();
    let changed = fact(&f, Some(&confirmed), "Reviewed five laboratory reports.");
    assert_eq!(reviewer.save(dir, stale).unwrap_err().code, "stale_fact");
    draft.facts = vec![wording(&changed)];
    let operation = reviewer.preview(dir, draft).unwrap().operation.unwrap();
    let saved = reviewer.save(dir, operation.clone()).unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(
        PacketReviews::default()
            .save(dir, operation.clone())
            .unwrap(),
        saved
    );
    assert_eq!(packet::check(dir, &operation).unwrap(), Some(saved.clone()));
    assert!(
        packet::context(dir, manual_scope(SECOND, &other))
            .unwrap()
            .history
            .is_empty()
    );
    let mut foreign = id(&saved);
    foreign.goal_id = SECOND.into();
    assert!(packet_export::version_documents(dir, &foreign).is_err());

    let module = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &format!("{module}::check_and_export_entered_packet_cold"),
        ])
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &saved).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed")
    );
    let old_again = packet_export::version_documents(dir, &id(&old)).unwrap();
    assert_eq!(old_again.version, old);
    assert_eq!(old_again.cv, old_bytes.cv);
    assert_eq!(old_again.letter, old_bytes.letter);
    let context = packet::context(dir, manual_scope(FIRST, &entered)).unwrap();
    assert_eq!(context.history.len(), 1);
    assert_eq!(context.history[0].operation_id, operation.operation_id);
}

#[test]
#[ignore = "cold child of the explicitly entered packet test"]
fn check_and_export_entered_packet_cold() {
    let expected: packet::PacketVersion = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert_eq!(
        packet::check(&dir, &expected.operation).unwrap(),
        Some(expected.clone())
    );
    let bytes = packet_export::version_documents(&dir, &id(&expected)).unwrap();
    assert_eq!(bytes.version, expected);
    let exported = packet_export::export(&dir, &id(&expected)).unwrap();
    assert_eq!(fs::read(exported.cv).unwrap(), bytes.cv);
    assert_eq!(fs::read(exported.letter).unwrap(), bytes.letter);
}

#[test]
fn corrupted_manual_packet_history_cannot_be_authorized_by_a_matching_digest() {
    use super::assessment_tests::{entered_listing, manual_scope};
    let f = Fixture::new();
    let dir = f.dir.path();
    let entered = entered_listing(&f, Some(FIRST), None);
    let reviewer = PacketReviews::default();
    let mut draft = input(&f, manual_scope(FIRST, &entered));
    draft
        .facts
        .push(wording(&fact(&f, None, "Reviewed synthetic reports.")));
    let mut saved = reviewer
        .save(
            dir,
            reviewer.preview(dir, draft).unwrap().operation.unwrap(),
        )
        .unwrap();
    // A replacement row can recompute its digest. Native validation must still
    // reject inconsistent reviewed documents and never export them.
    saved.reviewed.documents.letter[0].text = "Different application wording".into();
    saved.operation.digest = packet::evidence_digest(&saved.reviewed).unwrap();
    Connection::open(dir.join("application-packets.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE packet_versions SET record=? WHERE operation=?",
            rusqlite::params![
                serde_json::to_string(&saved).unwrap(),
                saved.operation.operation_id
            ],
        )
        .unwrap();
    assert!(packet::context(dir, manual_scope(FIRST, &entered)).is_err());
    assert!(packet::check(dir, &saved.operation).is_err());
    assert!(packet_export::version_documents(dir, &id(&saved)).is_err());
    assert!(!dir.join("application-exports").exists());
}
#[test]
fn a_leftover_empty_packet_file_is_initialised_by_the_first_save() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (vacancy, draft, _) = sample(&f);
    let path = dir.join("application-packets.sqlite3");
    private_file(&path, b"");

    // Reading shows no saved version and writes nothing.
    let context = packet::context(dir, scope(&vacancy)).unwrap();
    assert!(context.history.is_empty());
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);

    let reviews = PacketReviews::default();
    let operation = reviews.preview(dir, draft).unwrap().operation.unwrap();
    let saved = reviews.save(dir, operation.clone()).unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(packet::check(dir, &operation).unwrap(), Some(saved));
    assert_eq!(
        packet::context(dir, scope(&vacancy)).unwrap().history.len(),
        1
    );
}

#[test]
fn a_packet_file_with_unknown_content_is_refused_unchanged() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (vacancy, draft, _) = sample(&f);
    let path = dir.join("application-packets.sqlite3");
    let reviews = PacketReviews::default();
    let operation = reviews.preview(dir, draft).unwrap().operation.unwrap();
    private_file(&path, b"");
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE unrelated(note TEXT)")
        .unwrap();
    for unknown in [fs::read(&path).unwrap(), b"not a database".to_vec()] {
        fs::write(&path, &unknown).unwrap();
        assert!(packet::context(dir, scope(&vacancy)).is_err());
        assert!(reviews.save(dir, operation.clone()).is_err());
        assert_eq!(fs::read(&path).unwrap(), unknown);
    }
}

fn private_file(path: &std::path::Path, content: &[u8]) {
    fs::write(path, content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn missing_evidence_and_unapproved_changes_ask_questions_without_writing() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let v = f.keep(&f.search(FIRST));
    let mut d = input(&f, scope(&v));
    d.narrative.clear();
    let r = PacketReviews::default();
    let p = r.preview(dir, d.clone()).unwrap();
    assert_eq!(p.questions.len(), 3);
    assert!(p.operation.is_none());
    let confirmed = fact(&f, None, "Compared soil and water samples.");
    let mut pick = wording(&confirmed);
    pick.letter = "Wrote a comparison of the samples.".into();
    d.facts.push(pick);
    d.narrative = "I want to work on water quality.".into();
    let p = r.preview(dir, d.clone()).unwrap();
    assert!(p.questions.iter().any(|q| q.contains("revised wording")));
    assert!(p.operation.is_none());
    assert!(!dir.join("application-packets.sqlite3").exists());
    assert!(!dir.join("application-exports").exists());
}
#[test]
fn immutable_versions_replay_on_cold_return_and_export_the_selected_review() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (v, mut d, _) = sample(&f);
    let r = PacketReviews::default();
    let a = r.preview(dir, d.clone()).unwrap().operation.unwrap();
    let b = r.preview(dir, d.clone()).unwrap().operation.unwrap();
    let first = r.save(dir, a.clone()).unwrap();
    assert_eq!(r.save(dir, b).unwrap_err().code, "packet_conflict");
    let cold = PacketReviews::default();
    assert_eq!(cold.save(dir, a.clone()).unwrap(), first);
    assert_eq!(packet::check(dir, &a).unwrap(), Some(first.clone()));
    let mut wrong = id(&first);
    wrong.goal_id = SECOND.into();
    assert!(packet_export::version_documents(dir, &wrong).is_err());
    d.base_version = 1;
    d.narrative = "My edited motivation for the second version.".into();
    d.facts
        .push(wording(&fact(&f, None, "Wrote a separate field report.")));
    let p = r.preview(dir, d).unwrap();
    let second = r.save(dir, p.operation.unwrap()).unwrap();
    assert_eq!(second.version, 2);
    let ctx = packet::context(dir, scope(&v)).unwrap();
    assert_eq!(
        ctx.history.iter().map(|h| h.version).collect::<Vec<_>>(),
        [2, 1]
    );
    let bytes = packet_export::version_documents(dir, &id(&first)).unwrap();
    assert_eq!(bytes.version, first);
    packet::validate_delivery_source(dir, &bytes.version).unwrap();
    assert_ne!(
        bytes.cv,
        packet_export::version_documents(dir, &id(&second))
            .unwrap()
            .cv
    );
    assert!(!dir.join("application-exports").exists());
    let exported = packet_export::export(dir, &id(&first)).unwrap();
    let copy = packet_export::export(dir, &id(&first)).unwrap();
    assert_ne!(exported.cv, copy.cv);
    assert_eq!(fs::read(&exported.cv).unwrap(), bytes.cv);
    assert_eq!(fs::read(&exported.letter).unwrap(), bytes.letter);
    assert_ne!(
        bytes.letter,
        packet_export::version_documents(dir, &id(&second))
            .unwrap()
            .letter
    );
    assert!(
        zip::ZipArchive::new(std::io::Cursor::new(bytes.cv))
            .unwrap()
            .by_name("word/document.xml")
            .is_ok()
    );
}
#[test]
fn a_fact_edit_before_save_requires_review_and_one_after_validation_preserves_the_original() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (_, mut d, original) = sample(&f);
    let r = PacketReviews::default();
    let stale = r.preview(dir, d.clone()).unwrap().operation.unwrap();
    let changed = fact(
        &f,
        Some(&original),
        "Revised and documented every water sample.",
    );
    assert_eq!(r.save(dir, stale).unwrap_err().code, "stale_fact");
    assert!(!dir.join("application-packets.sqlite3").exists());
    d.facts = vec![wording(&changed)];
    let op = r.preview(dir, d).unwrap().operation.unwrap();
    let version = r
        .save_checked(dir, op, || {
            fact(&f, Some(&changed), "Archived the corrected dataset.");
        })
        .unwrap();
    assert_eq!(version.reviewed.facts, [changed]);
    assert!(
        version
            .reviewed
            .documents
            .cv
            .iter()
            .any(|p| p.text.contains("Revised and documented"))
    );
}
#[test]
fn a_ready_checkpoint_cannot_authorize_a_posting_replaced_during_the_wait() {
    use std::{
        cell::Cell,
        future::poll_fn,
        task::{Context, Poll, Waker},
    };

    let f = Fixture::new();
    let dir = f.dir.path();
    let read = f.search(FIRST);
    let kept = f.keep(&read);
    let mut draft = input(&f, scope(&kept));
    draft
        .facts
        .push(wording(&fact(&f, None, "I sampled a river.")));
    let reviews = PacketReviews::default();
    let operation = reviews.preview(dir, draft).unwrap().operation.unwrap();
    let packet = reviews.save(dir, operation.clone()).unwrap();
    let ready = Cell::new(false);
    let mut cx = Context::from_waker(Waker::noop());
    {
        let response = poll_fn(|_| {
            if ready.get() {
                Poll::Ready(Ok(()))
            } else {
                Poll::Pending
            }
        });
        let mut attempt = std::pin::pin!(async {
            crate::application_actions::await_delivery_checkpoint(dir, &packet, response).await?;
            crate::goal_agent::history::claim_portal(
                dir,
                &packet.reviewed.source,
                &Uuid::new_v4().to_string(),
            )
            .map_err(|error| error.code)
        });
        assert!(attempt.as_mut().poll(&mut cx).is_pending());
        f.detail(&read, 200, detail("Revised river technician", true));
        ready.set(true);
        assert_eq!(
            attempt.as_mut().poll(&mut cx),
            Poll::Ready(Err("stale_evidence"))
        );
    }
    assert!(!dir.join("goal-agent.sqlite3").exists());
    assert!(!dir.join("application-actions.sqlite3").exists());
    assert_eq!(packet::check(dir, &operation).unwrap(), Some(packet));
}

#[test]
fn consent_attaches_to_the_observed_posting_and_stale_or_unassigned_sources_are_rejected() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let read = f.search(FIRST);
    let v = f.keep(&read);
    let r = PacketReviews::default();
    let mut d = input(&f, scope(&v));
    d.facts
        .push(wording(&fact(&f, None, "Reviewed water samples.")));
    let op = r.preview(dir, d.clone()).unwrap().operation.unwrap();
    let saved = r.save(dir, op).unwrap();
    let mut revision = d;
    revision.base_version = saved.version;
    let op = r.preview(dir, revision).unwrap().operation.unwrap();
    f.detail(&read, 200, detail("Changed water research role", true));
    assert_eq!(r.save(dir, op).unwrap_err().code, "stale_evidence");
    assert_eq!(
        packet::validate_delivery_source(dir, &saved)
            .unwrap_err()
            .code,
        "stale_evidence"
    );
    let browser =
        super::assessment_tests::sent_browser_listing(&f, Some("Field research on water quality."));
    let scope = || super::assessment_tests::browser_scope(FIRST, &browser);
    assert!(packet::context(dir, scope()).is_err());
    super::assessment_tests::attach(&f, &browser);
    let mut d = input(&f, scope());
    d.facts
        .push(wording(&fact(&f, None, "Mapped three stream basins.")));
    let p = r.preview(dir, d).unwrap();
    assert_eq!(
        p.reviewed.source.browser_observation.as_ref(),
        Some(&browser)
    );
    assert!(r.save(dir, p.operation.unwrap()).is_ok());
}
#[test]
fn a_new_posting_committed_after_its_recheck_keeps_the_reviewed_evidence_in_the_packet() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let read = f.search(FIRST);
    let kept = f.keep(&read);
    let reviews = PacketReviews::default();
    let mut draft = input(&f, scope(&kept));
    draft
        .facts
        .push(wording(&fact(&f, None, "Reviewed water samples.")));
    let preview = reviews.preview(dir, draft).unwrap();
    let saved = reviews
        .save_checked(dir, preview.operation.unwrap(), || {
            f.detail(&read, 200, detail("Revised catchment analyst", false));
        })
        .unwrap();
    assert_eq!(saved.reviewed, preview.reviewed);
    let current = packet::context(dir, scope(&kept))
        .unwrap()
        .postings
        .remove(0);
    assert_eq!(current.source.listing_title, "Revised catchment analyst");
    assert_ne!(
        saved.reviewed.draft.selection.revision,
        current.selection.revision
    );
    assert_eq!(saved.reviewed.source.listing_title, kept.lead.title);
    assert_eq!(packet::get(dir, &id(&saved)).unwrap(), Some(saved));
}
#[test]
fn contention_and_failed_second_file_preserve_the_first_version_and_export() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (_, mut d, _) = sample(&f);
    let r = PacketReviews::default();
    let first = r
        .save(dir, r.preview(dir, d.clone()).unwrap().operation.unwrap())
        .unwrap();
    let retained = packet_export::export(dir, &id(&first)).unwrap();
    let result = packet_export::version_documents(dir, &id(&first)).unwrap();
    let root = dir.join("application-exports");
    let failed = packet_export::publish(dir, &result, |p, b| {
        if p.ends_with("Cover letter.docx") {
            Err(std::io::Error::other("synthetic write failure"))
        } else {
            fs::write(p, b)
        }
    });
    assert_eq!(failed.unwrap_err().code, "packet_export_unavailable");
    assert_eq!(root.read_dir().unwrap().count(), 1);
    assert_eq!(fs::read(retained.cv).unwrap(), result.cv);
    assert_eq!(fs::read(retained.letter).unwrap(), result.letter);
    d.base_version = 1;
    d.narrative = "I want to work in monitored catchments near Zürich.".into();
    let op = r.preview(dir, d).unwrap().operation.unwrap();
    let writer = Connection::open(dir.join("application-packets.sqlite3")).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(r.save(dir, op.clone()).is_err());
    assert!(packet::check(dir, &op).unwrap().is_none());
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(r.save(dir, op.clone()).unwrap().version, 2);
    assert_eq!(r.save(dir, op).unwrap().version, 2);
}
#[test]
fn ordinary_provider_packets_do_not_consult_the_manual_closure_store() {
    let f = Fixture::new();
    let dir = f.dir.path();
    let (_, draft, _) = sample(&f);
    let reviews = PacketReviews::default();
    let operation = reviews.preview(dir, draft).unwrap().operation.unwrap();
    let path = dir.join("application-packet-closures.sqlite3");
    assert!(packet::close_unfinished_save(dir, operation.clone()).is_err());
    assert!(!path.exists());
    assert!(!dir.join("application-packets.sqlite3").exists());
    fs::write(&path, b"unrelated old bytes").unwrap();
    let saved = reviews.save(dir, operation.clone()).unwrap();
    assert_eq!(packet::check(dir, &operation).unwrap(), Some(saved));
    assert_eq!(fs::read(path).unwrap(), b"unrelated old bytes");
}
#[test]
#[ignore = "Retain an explicitly requested synthetic Word-export sample"]
fn retain_synthetic_word_documents() {
    let f = Fixture::new();
    let (_, mut d, _) = sample(&f);
    let dir = f.dir.path();
    d.facts[0].cv =
        "Analysed water samples from three local streams and documented seasonal differences."
            .into();
    d.facts[0].letter="For a recent field project, I analysed samples from three streams and documented how the results changed with the seasons.".into();
    d.facts[0].wording_approved = true;
    let r = PacketReviews::default();
    let preview = r.preview(dir, d).unwrap();
    let saved = r.save(dir, preview.operation.unwrap()).unwrap();
    let result = packet_export::export(dir, &id(&saved)).unwrap();
    let destination = tempfile::Builder::new()
        .prefix("kareero-packet-example-")
        .tempdir()
        .unwrap();
    fs::copy(result.cv, destination.path().join("CV.docx")).unwrap();
    fs::copy(result.letter, destination.path().join("Cover letter.docx")).unwrap();
    fs::write(
        destination.path().join("review.json"),
        serde_json::to_vec_pretty(&saved.reviewed.documents).unwrap(),
    )
    .unwrap();
    println!("Synthetic packet: {}", destination.keep().display());
}

/// A certificate which only lets the portal client be built. Its key was not
/// kept, so the receiver below counts a connection and answers nothing.
const PORTAL_CERTIFICATE: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIBbDCCAROgAwIBAgIUXJlXMJTIkvo1X8vwRqUgGFz/PIswCgYIKoZIzj0EAwIw\n\
FDESMBAGA1UEAwwJMTI3LjAuMC4xMB4XDTI2MTIzMTA4NDg1MFoXDTM2MTIyODA4\n\
NDg1MFowFDESMBAGA1UEAwwJMTI3LjAuMC4xMFkwEwYHKoZIzj0CAQYIKoZIzj0D\n\
AQcDQgAEHnInFfcIrJr5Mq7LAQz1HUE+YRi7JawuxKu1YNvuOy2y6ShaiCeSoGyZ\n\
a7Ea3kKF8zcYnaIShO29LE+3SjslQaNDMEEwHQYDVR0OBBYEFFwu2crqdC4TOkFt\n\
o3KKGz7pWlrVMA8GA1UdEwEB/wQFMAMBAf8wDwYDVR0RBAgwBocEfwAAATAKBggq\n\
hkjOPQQDAgNHADBEAiB/+ew/V/4AIMYb1YuoDQ5QkMa5GQvlEDojU5QMyAjXIAIg\n\
TY/bXCfoEtcVhu5lJWZ01LCEcsHzZMVMbhOhgksyGe4=\n\
-----END CERTIFICATE-----\n\
";

#[test]
fn the_test_portal_is_not_contacted_for_an_excluded_employer() {
    use crate::{
        application_actions as actions, application_commands, controlled_portal::ControlledPortal,
    };
    use std::{net::TcpListener, thread, time::Duration};

    let f = Fixture::new();
    let dir = f.dir.path();
    let (_, draft, _) = sample(&f);
    let packets = PacketReviews::default();
    let saved = packets
        .save(dir, packets.preview(dir, draft).unwrap().operation.unwrap())
        .unwrap();
    let receiver = TcpListener::bind("127.0.0.1:0").unwrap();
    receiver.set_nonblocking(true).unwrap();
    fs::write(
        dir.join("controlled-portal.json"),
        serde_json::json!({
            "version":1,"destinationId":Uuid::new_v4().to_string(),
            "port":receiver.local_addr().unwrap().port(),"token":"0".repeat(64),
            "certificate":PORTAL_CERTIFICATE,"requireCheckpoint":false,
        })
        .to_string(),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            dir.join("controlled-portal.json"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    let form = actions::ApplicationForm {
        name: "Alex Marin".into(),
        reply_address: "alex@example.invalid".into(),
        message: "Please review the enclosed water research application.".into(),
    };
    let review = application_commands::review_packet(dir, id(&saved), form).unwrap();
    let approved = actions::approve(dir, &review).unwrap();
    let authority = actions::approved(dir, &approved.attempt_id, &approved.preview_id).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let send = || {
        runtime.block_on(async {
            let portal = ControlledPortal::open(dir).unwrap();
            actions::dispatch(dir, &authority, &portal).await
        })
    };
    let goal = Uuid::parse_str(&saved.operation.goal_id).unwrap();
    let excluded =
        crate::goal_agent::tests::exclude_employer_of(dir, goal, &saved.operation.vacancy_id);

    assert_eq!(send().unwrap_err(), "employer_excluded");
    assert_eq!(
        receiver.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        actions::application_history(dir).unwrap()[0].state,
        actions::ActionState::Approved
    );

    // Allowed again, the same approval reaches the receiver once.
    crate::goal_agent::tests::allow_employer_again(dir, goal, excluded);
    let listening = receiver.try_clone().unwrap();
    let counted = thread::spawn(move || {
        for _ in 0..500 {
            if listening.accept().is_ok() {
                return 1;
            }
            thread::sleep(Duration::from_millis(10));
        }
        0
    });
    assert_eq!(send().unwrap_err(), "portal_unconfirmed");
    assert_eq!(counted.join().unwrap(), 1);
}

#[test]
#[ignore = "Requires a fresh paired synthetic HTTPS receiver"]
fn deliver_saved_word_packet_to_paired_receiver() {
    use crate::{
        application_actions as actions, application_commands, controlled_portal::ControlledPortal,
    };
    let pairing = std::path::PathBuf::from(
        std::env::var_os("KAREERO_TEST_PORTAL_PAIRING").expect("owned test pairing required"),
    );
    let fixture = Fixture::in_directory(tempfile::tempdir_in(pairing.parent().unwrap()).unwrap());
    let dir = fixture.dir.path();
    let (_, draft, _) = sample(&fixture);
    let packets = PacketReviews::default();
    let saved = packets
        .save(dir, packets.preview(dir, draft).unwrap().operation.unwrap())
        .unwrap();
    fs::copy(pairing, dir.join("controlled-portal.json")).unwrap();
    let form = actions::ApplicationForm {
        name: "Alex Marin".into(),
        reply_address: "alex@example.invalid".into(),
        message: "Please review the enclosed water research application.".into(),
    };
    let review = application_commands::review_packet(dir, id(&saved), form).unwrap();
    assert!(actions::application_history(dir).unwrap().is_empty());
    assert!(!dir.join("application-actions.sqlite3").exists());
    let bytes = packet_export::version_documents(dir, &id(&saved)).unwrap();
    use sha2::{Digest, Sha256};
    for (doc, expected) in review
        .preview
        .documents
        .iter()
        .zip([bytes.cv, bytes.letter])
    {
        assert_eq!(doc.sha256, format!("{:x}", Sha256::digest(expected)));
        assert!(
            doc.paragraphs
                .iter()
                .all(|p| !p.contains("Private field notebook"))
        );
    }
    let approved = actions::approve(dir, &review).unwrap();
    let authority = actions::approved(dir, &approved.attempt_id, &approved.preview_id).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let lose_reply = std::env::var_os("KAREERO_TEST_LOST_RECEIPT").is_some();
    let item = runtime.block_on(async {
        let portal = ControlledPortal::open(dir).unwrap();
        let reply = actions::dispatch(dir, &authority, &portal).await;
        let item = if lose_reply {
            assert_eq!(reply.unwrap_err(), "portal_unconfirmed");
            let rows = actions::application_history(dir).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, actions::ActionState::Unconfirmed);
            rows.into_iter().next().unwrap()
        } else {
            let item = reply.unwrap();
            assert_eq!(item.state, actions::ActionState::Sent);
            item
        };
        assert!(actions::dispatch(dir, &authority, &portal).await.is_err());
        item
    });
    assert_eq!(
        actions::stored_review(dir, &item.attempt_id, &item.preview_id).unwrap(),
        review.preview
    );
    let name = dir.file_name().unwrap().to_os_string();
    let _owned_by_caller = fixture.dir.keep();
    let result_file =
        std::env::var_os("KAREERO_TEST_PORTAL_RESULT").expect("owned result path required");
    let result = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(result_file)
        .unwrap();
    serde_json::to_writer(
        result,
        &serde_json::json!({"summary":item,"documents":review.preview.documents,"profile":name.to_str().unwrap()}),
    )
    .unwrap();
}

#[test]
#[ignore = "Cold reader of the owned application delivery test"]
fn check_saved_word_delivery_after_restart() {
    use crate::application_actions as actions;
    let dir = std::path::PathBuf::from(
        std::env::var_os("KAREERO_TEST_REOPEN_PROFILE").expect("owned profile required"),
    );
    let prior = actions::application_history(&dir).unwrap();
    assert_eq!(prior.len(), 1);
    let item = &prior[0];
    assert_eq!(
        item.attempt_id,
        std::env::var("KAREERO_TEST_ORIGINAL_ATTEMPT").unwrap()
    );
    assert_eq!(
        item.preview_id,
        std::env::var("KAREERO_TEST_ORIGINAL_PREVIEW").unwrap()
    );
    let resolved = tauri::async_runtime::block_on(actions::reconcile(
        &dir,
        &item.attempt_id,
        &item.preview_id,
    ))
    .unwrap();
    assert_eq!(resolved.state, actions::ActionState::Sent);
    let after = actions::application_history(&dir).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].receipt, resolved.receipt);
    let output = std::env::var_os("KAREERO_TEST_COLD_RECEIPT").unwrap();
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)
        .unwrap();
    serde_json::to_writer(file, &resolved.receipt.unwrap()).unwrap();
}
