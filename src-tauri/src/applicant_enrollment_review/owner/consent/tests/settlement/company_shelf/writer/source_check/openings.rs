use super::*;
use provider_connections::company_source::observed_opening;

const PAGE: &str = "https://alder.example/teams/rail/jobs/engineer";
const BOARD: &str = "https://boards.greenhouse.io/alder/jobs/41";
const TITLE: &str = "Rail engineer";

fn reviewed(board: Option<&str>, date: i64, suffix: &str) -> ReviewedObservation {
    let mut nodes = vec![
        json!({
            "@context": "https://schema.org",
            "@type": "Organization",
            "@id": "https://alder.example/teams/rail#organization",
            "name": "Alder Works",
            "url": "https://alder.example/teams/rail",
            "identifier": {"@type": "PropertyValue", "propertyID": "Trade register", "value": "Synthetic 47"}
        }),
        json!({"@type": "WebPage", "url": PAGE, "datePublished": "2026-03-01"}),
    ];
    if let Some(board) = board {
        nodes.push(json!({
            "@type": "JobPosting",
            "title": TITLE,
            "hiringOrganization": {"@id": "https://alder.example/teams/rail#organization"},
            "mainEntityOfPage": PAGE,
            "url": board
        }));
    }
    let graph = json!({"@context": "https://schema.org", "@graph": nodes});
    let body = format!(
        r#"<html><head><script type="application/ld+json">{graph}</script></head><body><main><h1>Alder Works</h1><p>Open position.</p></main></body></html>{suffix}"#
    );
    let (page, job) = observed_opening(body.as_bytes(), PAGE, date).unwrap();
    assert_eq!(job.is_some(), board.is_some());
    ReviewedObservation::from_source_with_opening(page, job).unwrap()
}

#[test]
fn unchanged_text_refreshes_and_withdraws_the_verified_opening() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let prefix = original_bytes(&config).1;
    let mut submission = input(&initial, goal(&location));
    submission.observation = reviewed(Some(BOARD), DATE, "");
    let original = submission.freeze().unwrap();
    let receipt = submit_follow(&config, &location, &original).unwrap();
    let pair = pair_location(
        &config,
        &location,
        &initial,
        &frames(&original_bytes(&config).1, &prefix),
    );
    let fixture = OriginalSourceFixture {
        config,
        location,
        pair,
        initial,
        original,
        receipt,
    };
    let (company, detail) = fixture.read(&fixture.original, receipt);
    assert_eq!(detail.current.opening().unwrap().board_url(), BOARD);
    assert_eq!(detail.current.opening().unwrap().title(), TITLE);

    let mut history_count = 0;
    for (board, time, suffix, advances) in [
        (Some(BOARD), DATE, "", false),
        (Some(BOARD), DATE + 1, "", true),
        (Some(BOARD), DATE + 1, " ", true),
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
        assert_eq!(after.current.excerpt, detail.current.excerpt);
        assert_eq!(
            before.expected == after.expected,
            !advances && history_count > 0
        );
        history_count += usize::from(advances);
        assert_eq!(after.history.len(), history_count);
        assert!(after.original == detail.original);
    }
}
