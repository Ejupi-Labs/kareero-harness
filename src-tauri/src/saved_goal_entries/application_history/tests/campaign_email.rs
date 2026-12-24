//! The channel response cannot claim a delivery or disclose private mail.
use super::*;
use crate::goal_agent::campaign_history::OriginalCampaignMail;
use crate::prior_application_history::original_campaign_email_body;
use serde_json::json;

fn posting() -> PostingReference {
    PostingReference {
        goal_title: "Engineering work".into(),
        title: "Mechanical engineer".into(),
        organization: None,
        source_url: "https://boards.greenhouse.io/example/jobs/123".into(),
    }
}

#[test]
fn original_campaign_email_preserves_uncertain_and_proved_empty_shapes() {
    let reference = Uuid::new_v4().to_string();
    let preview = posting().title;
    let posting_json = serde_json::to_value(posting()).unwrap();
    let uncertain = original_campaign_email_body(
        posting(),
        OriginalCampaignMail::Uncertain {
            reference: reference.clone(),
            preview: preview.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&uncertain).unwrap(),
        json!({
            "status":"uncertain", "posting":posting_json, "reference":reference,
            "preview":preview, "receipt":null,
        })
    );

    let empty = original_campaign_email_body(posting(), OriginalCampaignMail::ProvedEmpty).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&empty).unwrap(),
        json!({"status":"proved_empty", "posting":posting_json})
    );

    for (reference, preview) in [
        (
            reference.clone(),
            "Same company in a different posting".into(),
        ),
        (reference.clone(), "".into()),
        (reference.clone(), "\n".into()),
        (reference.clone(), "a".repeat(401)),
        (Uuid::nil().to_string(), preview.clone()),
        (reference.replace('-', ""), preview.clone()),
        ("not an attempt".into(), preview.clone()),
    ] {
        assert!(
            original_campaign_email_body(
                posting(),
                OriginalCampaignMail::Uncertain { reference, preview },
            )
            .is_err()
        );
    }
    for (count, accepted) in [(400, true), (401, false)] {
        let mut selected = posting();
        selected.title = "é".repeat(count);
        let preview = selected.title.clone();
        let body = original_campaign_email_body(
            selected,
            OriginalCampaignMail::Uncertain {
                reference: reference.clone(),
                preview,
            },
        );
        assert_eq!(body.is_ok(), accepted);
    }
    assert!(serde_json::from_value::<EntryInput>(json!({"entry":reference})).is_ok());
    assert!(
        serde_json::from_value::<EntryInput>(json!({"entry":reference,"posting":posting_json}))
            .is_err()
    );
}

#[test]
fn accepted_campaign_email_exposes_only_the_original_public_cues() {
    let reference = Uuid::new_v4().to_string();
    let preview = posting().title;
    let body = original_campaign_email_body(
        posting(),
        OriginalCampaignMail::Accepted {
            reference: reference.clone(),
            preview: preview.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({
            "status":"accepted", "posting":posting(), "reference":reference, "preview":preview,
        })
    );

    for (reference, preview) in [
        (reference, "The namesake posting".to_owned()),
        (Uuid::nil().to_string(), preview),
    ] {
        assert!(
            original_campaign_email_body(
                posting(),
                OriginalCampaignMail::Accepted { reference, preview },
            )
            .is_err()
        );
    }
}
