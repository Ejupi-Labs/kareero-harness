use super::*;
use crate::goal_agent::types::{DeliveryReceipt, EmployerResponse, new_id};
use serde_json::json;

fn recorded(revision: u64) -> ReportedReply {
    ReportedReply {
        goal_id: new_id(),
        request_id: new_id(),
        revision,
        application_id: new_id(),
        review_digest: "a".repeat(64),
        attempt_id: new_id(),
        provider_ref: "synthetic-acceptance".into(),
        settled_at: "2026-02-01T10:34:27Z".into(),
        response: EmployerResponse::Interview,
        received_on: Some("2024-02-29".into()),
        note: "Screening call\nMonday".into(),
        recorded_at: "2026-02-03T20:01:09.2Z".into(),
    }
}

fn receipt(reply: &ReportedReply) -> DeliveryReceipt {
    DeliveryReceipt {
        attempt_id: reply.attempt_id.clone(),
        provider_ref: reply.provider_ref.clone(),
        settled_at: reply.settled_at.clone(),
    }
}

fn select(original: &ReportedReply, rows: Vec<ReportedReply>) -> Result<Vec<CampaignReply>> {
    select_campaign_replies(
        rows,
        &original.goal_id,
        &original.application_id,
        &original.review_digest,
        &receipt(original),
    )
}

#[test]
fn the_campaign_projection_keeps_equal_reports_latest_first_and_removes_private_fields() {
    let first = recorded(3);
    let mut same = first.clone();
    same.revision = 8;
    same.request_id = new_id();
    let mut another = recorded(5);
    another.goal_id.clone_from(&first.goal_id);
    let selected = select(&first, vec![first.clone(), another.clone(), same]).unwrap();
    let wire = serde_json::to_value(selected).unwrap();
    let visible = |revision| {
        json!({
            "revision": revision, "response": "interview", "receivedOn": "2024-02-29",
            "note": "Screening call\nMonday", "recordedAt": "2026-02-03T20:01:09.2Z"
        })
    };
    assert_eq!(wire, json!([visible(8), visible(3)]));
    assert!(select(&first, vec![another]).unwrap().is_empty());
}

#[test]
fn a_crossed_reply_cannot_turn_into_positive_absence_for_its_application() {
    let original = recorded(4);
    for changed in [
        ReportedReply {
            application_id: new_id(),
            ..original.clone()
        },
        ReportedReply {
            attempt_id: new_id(),
            ..original.clone()
        },
        ReportedReply {
            review_digest: "b".repeat(64),
            ..original.clone()
        },
        ReportedReply {
            provider_ref: "different-acceptance".into(),
            ..original.clone()
        },
        ReportedReply {
            settled_at: "2026-02-02T10:34:27Z".into(),
            ..original.clone()
        },
        ReportedReply {
            goal_id: new_id(),
            ..original.clone()
        },
    ] {
        assert!(select(&original, vec![changed]).is_err());
    }
    let earlier = ReportedReply {
        revision: 3,
        request_id: new_id(),
        ..original.clone()
    };
    assert!(select(&original, vec![original.clone(), earlier]).is_err());
    let duplicate = ReportedReply {
        request_id: new_id(),
        ..original.clone()
    };
    assert!(select(&original, vec![original.clone(), duplicate]).is_err());
}

#[test]
fn reply_validation_keeps_the_native_note_day_and_clock_contract() {
    let original = recorded(2);
    validate_reply(&original).unwrap();
    let no_day = ReportedReply {
        received_on: None,
        note: "é".repeat(2000),
        recorded_at: now().unwrap(),
        ..original.clone()
    };
    let visible = serde_json::to_value(select(&no_day, vec![no_day.clone()]).unwrap()).unwrap();
    assert!(visible[0]["receivedOn"].is_null());
    for invalid in [
        ReportedReply {
            note: "é".repeat(2001),
            ..original.clone()
        },
        ReportedReply {
            note: " untrimmed ".into(),
            ..original.clone()
        },
        ReportedReply {
            note: "private\0control".into(),
            ..original.clone()
        },
        ReportedReply {
            received_on: Some("2026-02-29".into()),
            ..original.clone()
        },
        ReportedReply {
            received_on: Some("0000-01-01".into()),
            ..original.clone()
        },
        ReportedReply {
            recorded_at: "2026-02-30T20:01:09Z".into(),
            ..original.clone()
        },
        ReportedReply {
            recorded_at: "2026-02-03T20:01:09+00:00".into(),
            ..original.clone()
        },
        ReportedReply {
            revision: 1,
            ..original.clone()
        },
        ReportedReply {
            revision: MAX_WIRE_REVISION + 1,
            ..original.clone()
        },
    ] {
        assert!(validate_reply(&invalid).is_err());
    }
}
