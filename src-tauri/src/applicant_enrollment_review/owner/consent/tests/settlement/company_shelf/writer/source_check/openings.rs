use super::*;
use provider_connections::company_source::observed_opening;
use std::io::{Write, stdin};
use std::process::{Command, Stdio};

const PAGE: &str = "https://alder.example/teams/rail/jobs/engineer";
const BOARD: &str = "https://boards.greenhouse.io/alder/jobs/41";
const TITLE: &str = "Rail engineer";
const REPLACEMENT: &str = "https://boards.greenhouse.io/alder/jobs/42";

fn reviewed(board: Option<&str>, date: i64, suffix: &str) -> ReviewedObservation {
    reviewed_company("rail", "Synthetic 47", board, date, suffix)
}

fn reviewed_company(
    team: &str,
    registration: &str,
    board: Option<&str>,
    date: i64,
    suffix: &str,
) -> ReviewedObservation {
    let authority = format!("https://alder.example/teams/{team}");
    let node = format!("{authority}#organization");
    let opening_page = format!("{authority}/jobs/engineer");
    let mut nodes = vec![
        json!({
            "@context": "https://schema.org",
            "@type": "Organization",
            "@id": node,
            "name": "Alder Works",
            "url": authority,
            "identifier": {"@type": "PropertyValue", "propertyID": "Trade register", "value": registration}
        }),
        json!({"@type": "WebPage", "url": opening_page, "datePublished": "2026-03-01"}),
    ];
    if let Some(board) = board {
        nodes.push(json!({
            "@type": "JobPosting",
            "title": TITLE,
            "hiringOrganization": {"@id": node},
            "mainEntityOfPage": opening_page,
            "url": board
        }));
    }
    let graph = json!({"@context": "https://schema.org", "@graph": nodes});
    let body = format!(
        r#"<html><head><script type="application/ld+json">{graph}</script></head><body><main><h1>Alder Works</h1><p>Open position.</p></main></body></html>{suffix}"#
    );
    let (page, job) = observed_opening(body.as_bytes(), &opening_page, date).unwrap();
    assert_eq!(job.is_some(), board.is_some());
    ReviewedObservation::from_source_with_opening(page, job).unwrap()
}

fn install(board: Option<&str>) -> Option<OriginalSourceFixture> {
    let (location, config) = isolated_application_paths()?;
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let prefix = original_bytes(&config).1;
    let mut submission = input(&initial, goal(&location));
    submission.observation = reviewed(board, DATE, "");
    let original = submission.freeze().unwrap();
    let receipt = submit_follow(&config, &location, &original).unwrap();
    let pair = pair_location(
        &config,
        &location,
        &initial,
        &frames(&original_bytes(&config).1, &prefix),
    );
    Some(OriginalSourceFixture {
        config,
        location,
        pair,
        initial,
        original,
        receipt,
    })
}

fn inspect<T>(
    fixture: &OriginalSourceFixture,
    read: impl Fn(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, Unconfirmed> {
    write_company_follow(
        &fixture.config,
        &fixture.location,
        &fixture.original,
        &|selection, goal| held(&fixture.original, selection, goal),
        |_, _, _| panic!("the previously committed Follow must remain passive"),
        read,
    )
}

fn verified(
    fixture: &OriginalSourceFixture,
    company: &SavedCompany,
) -> Result<follow::VerifiedEmployerEvidence, Unconfirmed> {
    inspect(fixture, |rows, ready| {
        follow::read_verified_employer(rows, ready, fixture.original.goal(), company)
            .map(|(_, evidence)| evidence)
    })
}

#[test]
fn unchanged_text_refreshes_and_withdraws_the_verified_opening() {
    let Some(fixture) = install(Some(BOARD)) else {
        return;
    };
    let receipt = fixture.receipt;
    let (company, detail) = fixture.read(&fixture.original, receipt);
    assert_eq!(detail.current.opening().unwrap().board_url(), BOARD);
    assert_eq!(detail.current.opening().unwrap().title(), TITLE);

    let mut history_count = 0;
    for (board, time, suffix, advances) in [
        (Some(BOARD), DATE, "", false),
        (Some(BOARD), DATE + 1, "", true),
        (Some(BOARD), DATE + 1, " ", true),
        (Some(REPLACEMENT), DATE + 1, "", true),
        (None, DATE + 1, "", true),
        (None, DATE + 2, " ", false),
        (Some(BOARD), DATE + 2, "", true),
    ] {
        let (_, before) = fixture.read(&fixture.original, receipt);
        assert!(matches!(
            fixture.apply(
                &company,
                &before.expected,
                SourceCheckResponse::Page(reviewed(board, time, suffix)),
                &|_| true,
            ),
            Ok(CompanyCheckStatus::Unchanged)
        ));
        let (_, after) = fixture.read(&fixture.original, receipt);
        assert_eq!(
            after.current.opening().map(|opening| opening.board_url()),
            board
        );
        assert_eq!(
            verified(&fixture, &company).unwrap().opening(),
            board.map(|board| (PAGE, board, TITLE))
        );
        assert_eq!(after.current.excerpt, detail.current.excerpt);
        assert_eq!(
            before.expected == after.expected,
            !advances && history_count > 0
        );
        history_count += usize::from(advances);
        assert_eq!(after.history.len(), history_count);
        assert!(after.original == detail.original);
    }

    let (_, before_duplicate) = fixture.read(&fixture.original, receipt);
    let mut duplicate = input(&fixture.initial, receipt.goal);
    duplicate.observation = reviewed(Some(REPLACEMENT), DATE + 3, "");
    let duplicate = duplicate.freeze().unwrap();
    let duplicate_receipt = submit_follow(&fixture.config, &fixture.location, &duplicate).unwrap();
    assert_eq!(duplicate_receipt.outcome, FollowOutcome::AlreadyFollowed);
    assert_eq!(duplicate_receipt.company, receipt.company);
    assert_eq!(duplicate_receipt.association, receipt.association);
    assert_eq!(duplicate_receipt.observation, receipt.observation);
    let (_, after_duplicate) = fixture.read(&fixture.original, receipt);
    assert!(after_duplicate == before_duplicate);

    let unchanged = fixture.store();
    assert!(
        fixture
            .apply(
                &company,
                &after_duplicate.expected,
                SourceCheckResponse::Page(reviewed(None, DATE + 3, "")),
                &|cut| cut == SourceCheckCut::Verify,
            )
            .is_err()
    );
    assert_eq!(fixture.store(), unchanged);

    for response in [
        SourceCheckResponse::Unavailable,
        SourceCheckResponse::WrongPublisher,
    ] {
        let (_, prior) = fixture.read(&fixture.original, receipt);
        fixture
            .apply(&company, &prior.expected, response, &|_| true)
            .unwrap();
        assert!(verified(&fixture, &company).is_err());
        let (_, failed) = fixture.read(&fixture.original, receipt);
        assert!(failed.current == prior.current && failed.history == prior.history);
    }
    let (_, failed) = fixture.read(&fixture.original, receipt);
    fixture
        .apply(
            &company,
            &failed.expected,
            SourceCheckResponse::Page(reviewed(Some(REPLACEMENT), DATE + 3, "")),
            &|_| true,
        )
        .unwrap();
    assert_eq!(
        verified(&fixture, &company).unwrap().opening(),
        Some((PAGE, REPLACEMENT, TITLE))
    );
    prove_cold_opening(&fixture);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK unchanged_text_refreshes_and_withdraws_the_verified_opening"
    );
}

fn prove_cold_opening(fixture: &OriginalSourceFixture) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::read_the_original_opening_in_a_fresh_process");
    let before = fixture.store();
    let mut reader = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &test,
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut send = reader.stdin.take().unwrap();
    send.write_all(fixture.receipt.goal.as_bytes()).unwrap();
    send.write_all(fixture.receipt.request.as_bytes()).unwrap();
    drop(send);
    let outcome = reader.wait_with_output().unwrap();
    assert!(
        outcome.status.success(),
        "opening read failed in the fresh process"
    );
    assert!(
        String::from_utf8_lossy(&outcome.stdout)
            .lines()
            .any(|line| line == "COLD_COMPANY_OPENING_CONFIRMED")
    );
    assert_eq!(fixture.store(), before);
}

#[test]
#[ignore = "launched with the original opening receipt by the prepared-shelf control"]
fn read_the_original_opening_in_a_fresh_process() {
    let (location, config) =
        isolated_application_paths().expect("marked isolated employer account");
    let mut ids = [0; 32];
    stdin().lock().read_exact(&mut ids).unwrap();
    let goal = Uuid::from_slice(&ids[..16]).unwrap();
    let request = Uuid::from_slice(&ids[16..]).unwrap();
    let mut original = input(&start_frame(&config, &location), goal);
    original.request = request;
    original.observation = reviewed(Some(BOARD), DATE, "");
    let original = original.freeze().unwrap();
    write_company_follow(
        &config,
        &location,
        &original,
        &|selection, goal| held(&original, selection, goal),
        |_, _, _| panic!("a fresh reader cannot write a Follow"),
        |rows, ready| {
            let receipt = follow::cold(rows, ready, goal, request)?;
            let mut companies = follow::saved_companies(rows, ready, goal)?;
            assert_eq!(companies.len(), 1);
            let company = companies.pop().unwrap();
            assert!(company.original_receipt() == &receipt);
            let (_, current) = follow::read_verified_employer(rows, ready, goal, &company)?;
            assert_eq!(current.opening(), Some((PAGE, REPLACEMENT, TITLE)));
            let detail = follow::read_company(rows, ready, goal, &company)?;
            assert_eq!(detail.original.opening().unwrap().board_url(), BOARD);
            assert_eq!(detail.check_status, CompanyCheckStatus::Unchanged);
            assert_eq!(detail.history.len(), 6);
            Ok(())
        },
    )
    .unwrap();
    println!("\nCOLD_COMPANY_OPENING_CONFIRMED");
}

#[test]
fn legacy_shelf_stays_writable_without_opening_evidence() {
    let Some(fixture) = install(None) else {
        return;
    };
    // Build the exact former shelf from its identical no-proof rows. The
    // independent owner and original observation are still from real Follow.
    edit_controlled_company_pair(&fixture.pair, |rows| {
        let marker: (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
            "SELECT scope,applicant,enrollment FROM followed_company_store",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        rows.execute_batch(
            "DROP TABLE followed_company_openings;
             DROP TABLE followed_company_store;
             CREATE TABLE followed_company_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-followed-companies'),
    version INTEGER NOT NULL CHECK (version = 1),
    scope BLOB NOT NULL CHECK (length(scope) = 32),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16)
) STRICT",
        )?;
        rows.execute(
            "INSERT INTO followed_company_store VALUES (1,'kareero-followed-companies',1,?1,?2,?3)",
            rusqlite::params![marker.0, marker.1, marker.2],
        )?;
        Ok(())
    });
    let store = fixture.store();
    let (company, detail) = fixture.read(&fixture.original, fixture.receipt);
    assert!(detail.current.opening().is_none());
    assert!(verified(&fixture, &company).unwrap().opening().is_none());
    assert_eq!(fixture.store(), store);
    assert!(matches!(
        fixture.apply(
            &company,
            &detail.expected,
            SourceCheckResponse::Page(reviewed(Some(BOARD), DATE + 1, "")),
            &|_| true,
        ),
        Ok(CompanyCheckStatus::Unchanged)
    ));
    let (_, after) = fixture.read(&fixture.original, fixture.receipt);
    assert!(after.current == detail.current);
    assert!(after.history.is_empty());

    let goal = goal(&fixture.location);
    let mut follow = input(&fixture.initial, goal);
    let mut legacy = input(&fixture.initial, goal);
    follow.observation = reviewed(Some(BOARD), DATE, "");
    legacy.observation = follow.observation.clone();
    legacy.observation.opening = None;
    legacy.request = follow.request;
    let follow = follow.freeze().unwrap();
    let legacy = legacy.freeze().unwrap();
    assert_ne!(follow.intent_digest(), legacy.intent_digest());
    let saved = submit_follow(&fixture.config, &fixture.location, &follow).unwrap();
    assert_eq!(saved.company, fixture.receipt.company);
    assert_eq!(saved.outcome, FollowOutcome::Saved);
    let store = fixture.store();
    let (_, after) = fixture.read(&legacy, saved);
    assert!(after.current.opening().is_none() && after.original.opening().is_none());
    assert!(submit_follow(&fixture.config, &fixture.location, &follow).unwrap() == saved);
    assert_eq!(fixture.store(), store);
    println!("\nKAREERO_COMPANY_WRITE_CHECK legacy_shelf_stays_writable_without_opening_evidence");
}

#[test]
fn missing_or_substituted_company_openings_refuse_cold_reuse() {
    let Some(fixture) = install(Some(BOARD)) else {
        return;
    };
    let mut namesake = input(&fixture.initial, fixture.receipt.goal);
    namesake.observation = reviewed_company("works", "Synthetic 48", Some(REPLACEMENT), DATE, "");
    let namesake = namesake.freeze().unwrap();
    let peer = submit_follow(&fixture.config, &fixture.location, &namesake).unwrap();
    let (company, _) = fixture.read(&fixture.original, fixture.receipt);
    let (other, _) = fixture.read(&namesake, peer);
    assert_eq!(company.label().name, other.label().name);
    assert_eq!(
        company.label().official_domain,
        other.label().official_domain
    );
    assert_ne!(peer.company, fixture.receipt.company);
    assert_eq!(
        verified(&fixture, &company).unwrap().opening(),
        Some((PAGE, BOARD, TITLE))
    );
    assert_eq!(
        verified(&fixture, &other).unwrap().opening(),
        Some((
            "https://alder.example/teams/works/jobs/engineer",
            REPLACEMENT,
            TITLE
        ))
    );

    let original = fixture.receipt.observation;
    let swap = |original_board: &str, peer_board: &str| {
        edit_controlled_company_pair(&fixture.pair, |rows| {
            assert_eq!(
                rows.execute(
                    "UPDATE followed_company_openings
                 SET board_url=CASE WHEN observation=?1 THEN ?2 ELSE ?3 END",
                    rusqlite::params![original.as_bytes().as_slice(), original_board, peer_board],
                )?,
                2
            );
            Ok(())
        });
    };
    swap(REPLACEMENT, BOARD);
    let changed = fixture.store();
    assert!(verified(&fixture, &company).is_err());
    assert!(verified(&fixture, &other).is_err());
    assert_eq!(fixture.store(), changed);

    swap(BOARD, REPLACEMENT);
    assert!(verified(&fixture, &company).is_ok());
    assert!(verified(&fixture, &other).is_ok());
    edit_controlled_company_pair(&fixture.pair, |rows| {
        assert_eq!(
            rows.execute(
                "DELETE FROM followed_company_openings WHERE observation=?1",
                [original.as_bytes().as_slice()],
            )?,
            1
        );
        Ok(())
    });
    let missing = fixture.store();
    assert!(verified(&fixture, &company).is_err());
    assert_eq!(fixture.store(), missing);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK missing_or_substituted_company_openings_refuse_cold_reuse"
    );
}
