use super::super::{Store, claim, ensure_mandates, verified_application_history_version};
use super::*;
use crate::goal_agent::{
    delivery::{delivery_key, review_digest},
    employer_replies,
    types::{
        Application, ApplicationReview, DeliveryReceipt, DeliveryStatus, EmployerResponse,
        UpdateAction, UpdateInput, new_id,
    },
};
use rusqlite::params;
use std::fs;

fn ordinary_reply(store: &Store<'_>, goal: &str) -> UpdateInput {
    let review = ApplicationReview {
        account_id: "synthetic-account".into(),
        account_label: "Sender example".into(),
        account_generation: "original-generation".into(),
        sender_key: "synthetic-sender".into(),
        recipient: "hiring@example.invalid".into(),
        subject: "Application for the original opening".into(),
        body: "A previously accepted application.".into(),
        vacancy_id: new_id(),
        vacancy_title: "Field surveyor".into(),
        posting_identity: "ab".repeat(32),
        packet_operation_id: new_id(),
        packet_version: 1,
        attachments: Vec::new(),
        campaign_mail: None,
    };
    let application_id = new_id();
    let review_digest = review_digest(&review).unwrap();
    let key = delivery_key(&review).unwrap();
    let receipt = DeliveryReceipt {
        attempt_id: new_id(),
        provider_ref: "synthetic-acceptance".into(),
        settled_at: "2026-03-01T10:00:00Z".into(),
    };
    let accepted = store
        .apply(
            Request {
                id: &new_id(),
                goal,
                revision: 0,
            },
            "fixture",
            &(),
            |tx, session| {
                claim(tx, goal, &key, &receipt.attempt_id)?;
                session.applications.push(Application {
                    id: application_id.clone(),
                    status: DeliveryStatus::Sent,
                    review_digest: review_digest.clone(),
                    review,
                    mandate_id: Some(new_id()),
                    receipt: Some(receipt.clone()),
                    followup: None,
                    attempt_id: Some(receipt.attempt_id.clone()),
                    approved_until: None,
                    batch_id: None,
                    expiry_before_handoff: None,
                });
                Ok(())
            },
        )
        .unwrap();
    let input = UpdateInput {
        goal_id: goal.into(),
        request_id: new_id(),
        expected_revision: accepted.session.revision,
        action: UpdateAction::RecordEmployerReply {
            application_id,
            review_digest,
            attempt_id: receipt.attempt_id,
            provider_ref: receipt.provider_ref,
            settled_at: receipt.settled_at,
            response: EmployerResponse::Interview,
            received_on: Some("2026-03-02".into()),
            note: "The employer invited me to an interview.".into(),
        },
    };
    let recorded = store
        .apply_existing(input.request(), "update", &input, |tx, session| {
            employer_replies::record(tx, session, &input)
        })
        .unwrap();
    employer_replies::confirms_request(&recorded.session, &input).unwrap();
    input
}

#[test]
fn original_history_and_the_controlled_profile_never_adopt_one_another() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = Store::new(root);
    let goal = uuid::Uuid::new_v4().to_string();
    let path = root.join(LEGACY_DATABASE);
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
    assert!(!path.exists());

    initialize(root).unwrap();
    let protected_request = new_id();
    let request = Request {
        id: &protected_request,
        goal: &goal,
        revision: 0,
    };
    let hash = digest(&"original protected application").unwrap();
    let original_protected = apply(
        root,
        request,
        hash,
        |_, session| {
            assert!(session.reported_replies.is_none());
            Ok(())
        },
        |_, session| {
            session.context.note = "Original protected session.".into();
            Ok((MaterialClaim::default(), ()))
        },
        |_, _, _| Ok(()),
    )
    .unwrap();
    assert_eq!(original_protected.session.revision, 1);
    assert!(original_protected.session.reported_replies.is_none());
    let bytes = fs::read(&path).unwrap();
    assert!(initialize(root).is_err());
    read(root, |db| {
        assert_eq!(db.session(&goal)?.revision, 1);
        assert!(super::super::verified_application_history_version(db).is_err());
        let state: String = db.query_row(
            "SELECT state FROM sessions WHERE goal_id=?1",
            [&goal],
            |row| row.get(0),
        )?;
        let state: serde_json::Value = serde_json::from_str(&state).unwrap();
        assert!(state.get("reportedReplies").is_none());
        assert!(state.get("employerReplyCount").is_none());
        Ok(())
    })
    .unwrap();
    assert!(original.read(&goal).is_err());
    assert!(original.open(true).is_err());
    assert!(
        original
            .write_history::<()>(|_| panic!("ordinary History took an application-only file"))
            .is_err()
    );
    assert!(
        original
            .apply::<()>(
                Request {
                    id: &uuid::Uuid::new_v4().to_string(),
                    goal: &goal,
                    revision: 0
                },
                "ordinary",
                &(),
                |_, _| panic!("ordinary command reached a protected session")
            )
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);

    for (field, value) in [
        ("$.employerReplyCount", "0"),
        ("$.employerReplyCount", "1"),
        ("$.reportedReplies", "[]"),
        ("$.reportedReplies", "null"),
    ] {
        write(root, |tx, current| {
            assert_eq!(
                tx.execute(
                    "UPDATE sessions SET state=json_set(state,?1,json(?2)) WHERE goal_id=?3",
                    params![field, value, goal],
                )?,
                1
            );
            assert!(tx.session(&goal).is_err());
            current()?;
            tx.rollback()?;
            Ok(())
        })
        .unwrap();
    }
    write(root, |tx, current| {
        let mut candidate = tx.session(&goal)?;
        candidate.reported_replies = Some(Vec::new());
        assert!(tx.write_state(&candidate).is_err());
        candidate.reported_replies = None;
        candidate.employer_reply_count = 1;
        assert!(tx.write_state(&candidate).is_err());
        current()?;
        tx.rollback()?;
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let ordinary_dir = tempfile::tempdir().unwrap();
    let ordinary = ordinary_dir.path();
    let ordinary_store = Store::new(ordinary);
    ordinary_store.open(true).unwrap().unwrap();
    for version in 1..=3 {
        if version > 1 {
            ordinary_store
                .write_history(|tx| {
                    if version == 3 {
                        ensure_mandates(tx)
                    } else {
                        Ok(())
                    }
                })
                .unwrap();
        }
        let before = fs::read(ordinary.join(LEGACY_DATABASE)).unwrap();
        assert!(initialize(ordinary).is_err());
        assert!(read(ordinary, |_| Ok(())).is_err());
        assert!(write(ordinary, |_, _| Ok(())).is_err());
        assert_eq!(fs::read(ordinary.join(LEGACY_DATABASE)).unwrap(), before);
        assert_eq!(ordinary_store.read(&goal).unwrap().revision, 0);
    }

    let ordinary_input = ordinary_reply(&ordinary_store, &goal);
    let ordinary_path = ordinary.join(LEGACY_DATABASE);
    let ordinary_bytes = fs::read(&ordinary_path).unwrap();
    assert_eq!(
        ordinary_store
            .read_history(verified_application_history_version)
            .unwrap(),
        Some(4)
    );
    assert!(initialize(ordinary).is_err());
    assert!(
        read::<()>(ordinary, |_| panic!(
            "protected reader reached the ordinary reply store"
        ))
        .is_err()
    );
    assert!(
        write::<()>(ordinary, |_, _| panic!(
            "protected writer reached the ordinary reply store"
        ))
        .is_err()
    );
    assert!(
        apply(
            ordinary,
            Request {
                id: &protected_request,
                goal: &goal,
                revision: 0,
            },
            hash,
            |_, _| panic!("protected replay reached the ordinary reply store"),
            |_, _| panic!("protected mutation reached the ordinary reply store"),
            |_, _, _: &()| panic!("protected commit reached the ordinary reply store"),
        )
        .is_err()
    );
    assert_eq!(fs::read(&ordinary_path).unwrap(), ordinary_bytes);
    let ordinary_replay = ordinary_store
        .replay(ordinary_input.request(), "update", &ordinary_input)
        .unwrap()
        .unwrap();
    assert_eq!(ordinary_replay.revision, 2);
    employer_replies::confirms_request(&ordinary_replay, &ordinary_input).unwrap();
    assert_eq!(ordinary_replay.reported_replies.as_ref().unwrap().len(), 1);
    let reviewed = ordinary_store
        .checkpoint(&goal, |_, session| {
            session.context.note = "Original ordinary session.".into();
            Ok(())
        })
        .unwrap()
        .0;
    employer_replies::confirms_request(&reviewed, &ordinary_input).unwrap();

    let protected_read = read(root, |db| db.session(&goal)).unwrap();
    assert_eq!(protected_read.context.note, "Original protected session.");
    assert!(protected_read.reported_replies.is_none());
    let protected_replay = apply(
        root,
        request,
        hash,
        |_, session| {
            assert!(session.reported_replies.is_none());
            Ok(())
        },
        |_, _| panic!("protected replay reached a second application mutation"),
        |_, _, _: &()| panic!("protected replay reached a second commit"),
    )
    .unwrap();
    assert_eq!(protected_replay.session.revision, 1);
    assert!(protected_replay.effect.is_none());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let protected_next = checkpoint(
        root,
        &goal,
        |_, session| {
            assert!(session.reported_replies.is_none());
            Ok(())
        },
        |_, session| {
            session.context.note = "Continued protected session.".into();
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(protected_next.revision, 2);
    assert!(protected_next.reported_replies.is_none());
    let protected_read = read(root, |db| db.session(&goal)).unwrap();
    assert_eq!(protected_read.context.note, "Continued protected session.");
    assert_eq!(protected_read.revision, 2);
    assert!(protected_read.reported_replies.is_none());
}

#[test]
fn a_replaced_file_or_a_version_number_with_incomplete_tables_cannot_claim() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    initialize(root).unwrap();
    let path = root.join(LEGACY_DATABASE);
    let displaced = root.join("original-history");
    fs::rename(&path, &displaced).unwrap();
    fs::copy(&displaced, &path).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::rename(displaced, &path).unwrap();
    write(root, |tx, current| {
        current()?;
        tx.execute("DROP TABLE application_preventions", [])?;
        tx.commit()?;
        Ok(())
    })
    .unwrap();
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
}

#[test]
fn the_final_original_file_check_and_commit_share_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    initialize(root).unwrap();
    let path = root.join(LEGACY_DATABASE);
    let before = fs::read(&path).unwrap();
    let goal = uuid::Uuid::new_v4().to_string();
    write(root, |tx, current| {
        let mut session = tx.session(&goal)?;
        tx.persist(&mut session)?;
        current()?;
        let mut other = open_private_database(&path, false).unwrap().unwrap();
        other.busy_timeout(std::time::Duration::ZERO)?;
        assert!(
            other
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .is_err()
        );
        current()?;
        // Simulate an interrupted approval before commit.
        drop(tx);
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(read(root, |db| db.session(&goal)).unwrap().revision, 0);
}
