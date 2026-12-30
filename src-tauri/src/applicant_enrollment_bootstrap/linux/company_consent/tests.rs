use super::*;

// Values also calculated independently using UTF-8 compact JSON arrays.
// Keep a non-ASCII reason, a newline, absent dates and the exact invitation.
const PASSAGE: &str = "Accettiamo candidature spontanee via email a lavoro@arco.example.";
const SOURCE: &str = r#"{"version":1,"name":"Officine Arco","official_domain":"arco.example","qualifier":"Torino","publisher":"Officine Arco","source_authority":"https://arco.example/torino","jurisdiction":null,"organization_identifier":"TO-17","corroboration":"Officine Arco · Torino"}"#;

fn id(value: u8) -> Uuid {
    Uuid::from_u128(0x00000000_0000_4000_8000_000000000000 + u128::from(value))
}

fn example() -> FollowInput {
    FollowInput {
        owner: OwnerBinding {
            applicant: id(1),
            enrollment: id(2),
            selection: id(3),
            enrollment_operation: id(4),
            original_control_digest: [5; 32],
            settlement_digest: [6; 32],
            registry_scope: [7; 32],
            writing_child: id(8),
        },
        goal: id(9),
        request: id(10),
        reason: "Mi interessa l’officina di Torino.\nLavoro di qualità.".into(),
        observation: ReviewedObservation {
            source_url: "https://arco.example/torino/carriere".into(),
            final_url: "https://arco.example/torino/lavoro".into(),
            publisher: "Officine Arco".into(),
            observed_at: 1_772_366_400,
            publisher_date: None,
            excerpt: PASSAGE.into(),
            source_body_digest: [15; 32],
            source_proof: SOURCE.into(),
            opening: None,
            channel: Some(ReviewedChannel {
                destination: "lavoro@arco.example".into(),
                scope: "Candidature spontanee".into(),
                instructions: PASSAGE.into(),
                excerpt: PASSAGE.into(),
            }),
        },
    }
}

fn bytes(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64);
    std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

#[test]
fn the_original_and_both_first_use_decisions_have_separate_canonical_inputs() {
    let confirmed = example().freeze().unwrap();
    assert_eq!(
        confirmed.intent_digest(),
        bytes("48bbd6f4ea764bff28ce8636c4fdc248f8505394fded7f9c4da3eb21e57919c8")
    );
    let migration = confirmed.migration_digest(id(11), id(12)).unwrap();
    assert_eq!(
        migration,
        bytes("63d260e837a97e957b3b1cdd678aabcc19362e96e1c716a4c0ac0d386b86654f")
    );
    let provision = confirmed
        .provisioning_digest(id(11), id(12), migration, id(13))
        .unwrap();
    assert_eq!(
        provision,
        bytes("9a3b114f5a9bd2e09baadd08f606b167251c64413e112b3e1d155e886b28f205")
    );
    let mut unknown = example();
    unknown.observation.channel = None;
    assert_eq!(
        unknown.freeze().unwrap().intent_digest(),
        bytes("82411675d70754cd6b62b5c579f318a25f48aadbe99cadd9cb3621697d7afd85")
    );
}

#[test]
fn a_new_consent_after_settled_never_used_preserves_the_original_migration() {
    let migration = example()
        .freeze()
        .unwrap()
        .migration_digest(id(11), id(12))
        .unwrap();
    let mut later = example();
    later.request = id(14);
    let next = later.freeze().unwrap();
    let wrong = next.migration_digest(id(11), id(12)).unwrap();
    assert_ne!(wrong, migration);
    let binding = next
        .provisioning_digest(id(11), id(12), migration, id(13))
        .unwrap();
    assert_eq!(
        binding,
        bytes("3f4193c83733d4db3442148ed7ea2adfe61a722debb9ac47ede21c7b445448e3")
    );
    assert_ne!(
        binding,
        next.provisioning_digest(id(11), id(12), wrong, id(13))
            .unwrap()
    );
    assert_ne!(
        binding,
        next.provisioning_digest(id(11), id(12), migration, id(15))
            .unwrap()
    );
    assert_ne!(
        binding,
        next.provisioning_digest(id(15), id(12), migration, id(13))
            .unwrap()
    );
    assert_ne!(
        binding,
        next.provisioning_digest(id(11), id(15), migration, id(13))
            .unwrap()
    );
}

#[test]
fn no_two_authorizations_can_share_an_operation_id() {
    let original = example().freeze().unwrap();
    let migration = original.migration_digest(id(11), id(12)).unwrap();
    for invalid in [Uuid::nil(), id(10)] {
        assert!(original.migration_digest(id(11), invalid).is_err());
        assert!(
            original
                .provisioning_digest(id(11), invalid, migration, id(13))
                .is_err()
        );
        assert!(
            original
                .provisioning_digest(id(11), id(12), migration, invalid)
                .is_err()
        );
    }
    assert!(
        original
            .provisioning_digest(id(11), id(12), migration, id(12))
            .is_err()
    );
    assert!(original.migration_digest(Uuid::nil(), id(12)).is_err());
    assert!(
        original
            .provisioning_digest(Uuid::nil(), id(12), migration, id(13))
            .is_err()
    );
}

#[test]
fn the_same_review_cannot_confirm_a_changed_reason_goal_owner_or_source() {
    let original = example().freeze().unwrap().intent_digest();
    let changes: &[fn(&mut FollowInput)] = &[
        |v| v.owner.applicant = id(31),
        |v| v.owner.enrollment = id(32),
        |v| v.owner.selection = id(33),
        |v| v.owner.enrollment_operation = id(34),
        |v| v.owner.original_control_digest[0] ^= 1,
        |v| v.owner.settlement_digest[0] ^= 1,
        |v| v.owner.registry_scope[0] ^= 1,
        |v| v.owner.writing_child = id(38),
        |v| v.goal = id(39),
        |v| v.request = id(40),
        |v| v.reason.push(' '),
        |v| v.observation.source_url.push('s'),
        |v| v.observation.final_url.push('s'),
        |v| v.observation.publisher.push('s'),
        |v| v.observation.observed_at += 1,
        |v| v.observation.publisher_date = Some("2026-03-01".into()),
        |v| v.observation.excerpt.push('!'),
        |v| v.observation.source_body_digest[31] ^= 1,
        |v| v.observation.source_proof = SOURCE.replace("TO-17", "TO-18"),
        |v| v.observation.channel.as_mut().unwrap().destination = "altro@arco.example".into(),
        |v| v.observation.channel.as_mut().unwrap().scope.push('!'),
        |v| {
            v.observation
                .channel
                .as_mut()
                .unwrap()
                .instructions
                .push('!')
        },
        |v| v.observation.channel.as_mut().unwrap().excerpt.push('!'),
    ];
    for change in changes {
        let mut current = example();
        change(&mut current);
        if let Ok(other) = current.freeze() {
            assert_ne!(other.intent_digest(), original);
        }
    }
}

#[test]
fn enforce_private_reason_length_in_bytes_and_refuse_missing_identifiers() {
    for reason in [
        String::new(),
        " \n ".into(),
        "before\0after".into(),
        "ò".repeat(2049),
    ] {
        let mut intent = example();
        intent.reason = reason;
        assert!(intent.freeze().is_err());
    }
    let mut limit = example();
    limit.reason = "ò".repeat(2048);
    assert!(limit.freeze().is_ok());
    let changes: &[fn(&mut FollowInput)] = &[
        |v| v.owner.applicant = Uuid::nil(),
        |v| v.owner.enrollment = Uuid::nil(),
        |v| v.owner.selection = Uuid::nil(),
        |v| v.owner.enrollment_operation = Uuid::nil(),
        |v| v.owner.writing_child = Uuid::nil(),
        |v| v.goal = Uuid::nil(),
        |v| v.request = Uuid::nil(),
    ];
    for change in changes {
        let mut invalid = example();
        change(&mut invalid);
        assert!(invalid.freeze().is_err());
    }
}

#[test]
fn the_approved_page_must_belong_to_the_original_publisher_and_fit_the_store() {
    let changes: &[fn(&mut FollowInput)] = &[
        |v| v.observation.source_url = "https://other.example/torino".into(),
        |v| v.observation.final_url = "https://other.example/lavoro".into(),
        |v| v.observation.final_url = "https://user@arco.example/lavoro".into(),
        |v| v.observation.publisher = "Another company".into(),
        |v| v.observation.observed_at = -1,
        |v| v.observation.publisher_date = Some(" ".into()),
        |v| v.observation.excerpt = "è".repeat(8193),
        |v| v.observation.source_proof.push(' '),
        |v| {
            v.observation.source_proof =
                SOURCE.replace("https://arco.example", "https://other.example")
        },
        |v| v.observation.channel.as_mut().unwrap().destination.clear(),
        |v| v.observation.channel.as_mut().unwrap().scope = "a".repeat(1025),
        |v| v.observation.channel.as_mut().unwrap().instructions.clear(),
        |v| v.observation.channel.as_mut().unwrap().excerpt.clear(),
    ];
    for change in changes {
        let mut proposal = example();
        change(&mut proposal);
        assert!(proposal.freeze().is_err());
    }
}

#[test]
fn the_read_page_becomes_the_exact_reviewed_observation_and_private_reason() {
    use provider_connections::company_source::{
        ApplicationChannel, CompanyIdentityProof, CompanyObservation,
    };
    let mut page = CompanyObservation {
        source_url: "https://arco.example/torino/carriere".into(),
        final_url: "https://arco.example/torino/lavoro".into(),
        publisher: "Officine Arco".into(),
        observed_at: 1_772_366_400,
        publisher_date: None,
        excerpt: PASSAGE.into(),
        source_body_digest: [15; 32],
        source_proof: CompanyIdentityProof {
            version: 1,
            name: "Officine Arco".into(),
            official_domain: "arco.example".into(),
            qualifier: Some("Torino".into()),
            publisher: "Officine Arco".into(),
            source_authority: "https://arco.example/torino".into(),
            jurisdiction: None,
            organization_identifier: Some("TO-17".into()),
            corroboration: "Officine Arco · Torino".into(),
        },
        channel: Some(ApplicationChannel {
            destination: "lavoro@arco.example".into(),
            scope: "Candidature spontanee".into(),
            instructions: PASSAGE.into(),
            excerpt: PASSAGE.into(),
        }),
    };
    let mut submitted = example();
    submitted.observation = ReviewedObservation::from_source(page.clone()).unwrap();
    let confirmed = submitted.freeze().unwrap();
    assert!(confirmed.observation() == &example().observation);
    assert_eq!(confirmed.reason(), example().reason);
    assert_eq!(
        confirmed.intent_digest(),
        example().freeze().unwrap().intent_digest()
    );
    page.channel = None;
    page.publisher_date = Some("2026-03-01".into());
    let without_invitation = ReviewedObservation::from_source(page.clone()).unwrap();
    assert!(without_invitation.channel.is_none());
    assert_eq!(
        without_invitation.publisher_date.as_deref(),
        Some("2026-03-01")
    );
    assert_eq!(without_invitation.source_proof, SOURCE);
    page.publisher = "Unrelated employer".into();
    assert!(ReviewedObservation::from_source(page).is_err());
}
