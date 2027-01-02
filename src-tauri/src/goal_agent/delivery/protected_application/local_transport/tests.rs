use super::*;
use crate::{
    campaign_document_packet::Operation,
    goal_agent::{
        delivery::{Account, DOCX, MailAttachment, message_id, review_digest},
        store::sha_hex,
        types::{ApplicationReview, CampaignMailEvidence, CampaignMailPacket, PantaMailPacket},
    },
};

const PDF: &str = DocumentFormat::Pdf.content_type();

fn claimed() -> (Envelope, Application) {
    let account = Account {
        id: "synthetic-account".into(),
        label: "Sender example".into(),
        generation: "original-generation".into(),
        sender_key: "synthetic-sender".into(),
    };
    let attempt_id = new_id();
    let attachments = [
        ("synthetic.pdf", PDF, b"%PDF-synthetic CV".as_slice()),
        ("letter.docx", DOCX, b"PK-synthetic letter".as_slice()),
    ]
    .map(|(name, content_type, bytes)| MailAttachment {
        name: name.into(),
        bytes: bytes.to_vec(),
        content_type,
    });
    let packet = CampaignMailPacket {
        campaign_id: uuid::Uuid::new_v4(),
        assessment_id: uuid::Uuid::new_v4(),
        operation: Operation {
            packet_version_id: uuid::Uuid::new_v4(),
            review_digest: "0".repeat(64),
        },
    };
    let review = ApplicationReview {
        account_id: account.id.clone(),
        account_label: account.label.clone(),
        account_generation: account.generation.clone(),
        sender_key: account.sender_key.clone(),
        recipient: "hiring@example.invalid".into(),
        subject: "Application for the synthetic vacancy".into(),
        body: "Please find both reviewed documents.".into(),
        vacancy_id: new_id(),
        vacancy_title: "Synthetic bakery assistant".into(),
        posting_identity: "greenhouse:synthetic:42".into(),
        packet_operation_id: packet.operation.packet_version_id.to_string(),
        packet_version: 1,
        attachments: attachments
            .iter()
            .map(|file| Attachment {
                name: file.name.clone(),
                sha256: sha_hex(&file.bytes),
                bytes: file.bytes.len(),
            })
            .collect(),
        campaign_mail: Some(Box::new(CampaignMailEvidence {
            packet: MailPacketBinding::Campaign(packet),
            verification_id: uuid::Uuid::new_v4(),
            source_url: "https://boards.example.invalid/synthetic/42".into(),
            evidence_digest: "1".repeat(64),
            excerpt: "To apply, email your CV to hiring@example.invalid".into(),
        })),
    };
    let message = Envelope {
        account,
        message_id: message_id(&attempt_id),
        attempt_id: attempt_id.clone(),
        recipient: review.recipient.clone(),
        subject: review.subject.clone(),
        body: review.body.clone(),
        attachments: Vec::from(attachments),
        expires_at: None,
        authority: None,
        verified_expiring_account: None,
        native_admission: None,
    };
    let original = Application {
        id: new_id(),
        status: DeliveryStatus::Uncertain,
        review_digest: review_digest(&review).unwrap(),
        review,
        mandate_id: Some(new_id()),
        receipt: None,
        followup: None,
        attempt_id: Some(attempt_id),
        approved_until: None,
        batch_id: None,
        expiry_before_handoff: None,
    };
    (message, original)
}

#[test]
fn counts_the_guarded_transfer_and_verified_arrival_separately() {
    let (message, original) = claimed();
    let (transfer, receiver, counts) = prepare(message, &original).unwrap();
    let observer = counts.clone();
    assert_eq!((counts.entries(), counts.arrivals()), (0, 0));
    transfer.enter(super::super::EntryGuard(&mut ())).unwrap();
    assert_eq!((counts.entries(), counts.arrivals()), (1, 0));
    let arrival = std::thread::spawn(move || receiver.observe())
        .join()
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!((observer.entries(), observer.arrivals()), (1, 1));
    let reference = arrival
        .into_reference(original.attempt_id.as_deref().unwrap())
        .unwrap();
    assert!(reference.starts_with("local-application-receipt-"));
}

#[test]
fn dropped_transfer_proves_no_local_arrival_but_an_open_channel_does_not() {
    let (message, original) = claimed();
    let (transfer, receiver, counts) = prepare(message, &original).unwrap();
    drop(transfer);
    assert!(receiver.observe().unwrap().is_none());
    assert_eq!((counts.entries(), counts.arrivals()), (0, 0));

    let (message, original) = claimed();
    let (transfer, receiver, counts) = prepare(message, &original).unwrap();
    assert!(receiver.observe().is_err());
    assert!(transfer.enter(super::super::EntryGuard(&mut ())).is_err());
    assert_eq!((counts.entries(), counts.arrivals()), (1, 0));
}

#[test]
fn mismatched_claim_or_transport_data_never_produces_a_sender() {
    type Alteration = fn(&mut Envelope, &mut Application);
    let cases: [(&str, Alteration); 14] = [
        ("wrong status", |_, original| {
            original.status = DeliveryStatus::Approved
        }),
        ("batch", |_, original| original.batch_id = Some(new_id())),
        ("missing mandate", |_, original| original.mandate_id = None),
        ("Panta", |_, original| {
            original.review.campaign_mail.as_mut().unwrap().packet =
                MailPacketBinding::Panta(PantaMailPacket {
                    context_id: uuid::Uuid::new_v4(),
                    assessment_id: uuid::Uuid::new_v4(),
                    operation: Operation {
                        packet_version_id: uuid::Uuid::new_v4(),
                        review_digest: "0".repeat(64),
                    },
                });
            original.review_digest = review_digest(&original.review).unwrap();
        }),
        ("different attempt", |message, _| {
            message.attempt_id = new_id();
            message.message_id = message_id(&message.attempt_id);
        }),
        ("different message id", |message, _| {
            message.message_id = message_id(&new_id());
        }),
        ("different review digest", |_, original| {
            original.review_digest = "f".repeat(64)
        }),
        ("other account generation", |message, original| {
            message.account.generation = "other-generation".into();
            original.review.account_generation = message.account.generation.clone();
            original.review_digest = review_digest(&original.review).unwrap();
        }),
        ("other recipient", |message, original| {
            message.recipient = "other@example.invalid".into();
            original.review.recipient = message.recipient.clone();
            original.review_digest = review_digest(&original.review).unwrap();
        }),
        ("different body", |message, _| message.body.push('!')),
        ("different bytes", |message, _| {
            message.attachments[0].bytes[0] = b'?'
        }),
        ("different length", |message, _| {
            message.attachments[0].bytes.push(b'?');
        }),
        ("different filename case", |message, _| {
            message.attachments[0].name = "Synthetic.pdf".into()
        }),
        ("different MIME", |message, _| {
            message.attachments[1].content_type = PDF
        }),
    ];
    for (name, alter) in cases {
        let (mut message, mut original) = claimed();
        alter(&mut message, &mut original);
        assert!(prepare(message, &original).is_err(), "{name}");
    }
}

#[test]
fn receiver_checks_transferred_bytes_even_after_sender_preparation() {
    let (message, original) = claimed();
    let (mut transfer, receiver, counts) = prepare(message, &original).unwrap();
    // This mutation is available only inside the transport's unit tests.
    transfer.message.envelope.attachments[1].bytes[0] = b'?';
    transfer.enter(super::super::EntryGuard(&mut ())).unwrap();
    assert!(receiver.observe().is_err());
    assert_eq!((counts.entries(), counts.arrivals()), (1, 0));
}

#[test]
fn an_arrival_can_be_dropped_or_consumed_only_for_its_original_attempt() {
    for lose_acknowledgement in [true, false] {
        let (message, original) = claimed();
        let (transfer, receiver, counts) = prepare(message, &original).unwrap();
        transfer.enter(super::super::EntryGuard(&mut ())).unwrap();
        let arrival = receiver.observe().unwrap().unwrap();
        if lose_acknowledgement {
            drop(arrival);
        } else {
            assert!(arrival.into_reference(&new_id()).is_err());
        }
        assert_eq!((counts.entries(), counts.arrivals()), (1, 1));
    }
}
