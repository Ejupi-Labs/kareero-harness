use super::*;
use serde_json::json;
use std::{cell::RefCell, future::ready, net::SocketAddr};

const PAGE: &str = "https://alder.example/teams/rail/careers?language=en#applications";
const FINAL: &str = "https://alder.example/teams/rail/careers?language=en";
const OFFICIAL: &str = "https://alder.example/teams/rail";
const NAME: &str = "Alder Works";
const OPENING_PAGE: &str = "https://alder.example/teams/rail/jobs/engineer";
const BOARD_JOB: &str = "https://boards.greenhouse.io/alder/jobs/41";
const OPENING_TITLE: &str = "Rail engineer";

fn organization() -> serde_json::Value {
    json!({
        "@context": "https://schema.org",
        "@type": "Organization",
        "@id": "https://alder.example/teams/rail#organization",
        "name": NAME,
        "url": OFFICIAL,
        "identifier": {"@type": "PropertyValue", "propertyID": "Trade register", "value": "Synthetic 47"}
    })
}

fn html(organization: &serde_json::Value, heading: &str, content: &str) -> String {
    format!(
        r#"<html><head><script type="application/ld+json">{organization}</script></head>
        <body><main>{heading}{content}</main></body></html>"#
    )
}

fn page(content: &str) -> String {
    html(&organization(), "<h1>Alder Works</h1>", content)
}

fn parse(body: &str) -> Result<CompanyObservation, ReadError> {
    parse_page(body.as_bytes(), PAGE, &Url::parse(FINAL).unwrap(), 1)
}

fn peer() -> SocketAddr {
    "8.8.8.8:443".parse().unwrap()
}

fn reply(status: u16, location: Option<&str>, body: impl Into<Vec<u8>>) -> PageReply {
    PageReply {
        peer: peer(),
        status,
        location: location.map(str::to_owned),
        content_type: Some("text/html; charset=utf-8".into()),
        body: body.into(),
    }
}

fn opening_graph() -> serde_json::Value {
    json!({
        "@context": "https://schema.org",
        "@graph": [
            organization(),
            {"@type": "JobPosting", "title": OPENING_TITLE,
             "hiringOrganization": {"@id": "https://alder.example/teams/rail#organization"},
             "mainEntityOfPage": OPENING_PAGE, "url": BOARD_JOB},
            {"@type": "WebPage", "url": OPENING_PAGE, "datePublished": "2026-03-01"}
        ],
    })
}

fn opening_html(graph: &serde_json::Value) -> String {
    html(graph, "<h1>Alder Works</h1>", "<p>Open position.</p>")
}

#[test]
fn supplies_an_opening_only_with_its_precise_standalone_company_observation() {
    let mut graph = opening_graph();
    for location in [json!(OPENING_PAGE), json!({"@id": OPENING_PAGE})] {
        graph["@graph"][1]["mainEntityOfPage"] = location;
        let body = opening_html(&graph);
        let bytes = body.as_bytes();
        let (company, opening) = observed_opening(bytes, OPENING_PAGE, 1).unwrap();
        let opening = opening.unwrap();
        assert_eq!(opening.board_url(), BOARD_JOB);
        assert_eq!(opening.title(), OPENING_TITLE);
        assert!(opening.matches(&company));
        assert_eq!(
            company,
            parse_page(bytes, OPENING_PAGE, &Url::parse(OPENING_PAGE).unwrap(), 1).unwrap()
        );
        let (later, _) = observed_opening(bytes, OPENING_PAGE, 2).unwrap();
        assert!(!opening.matches(&later));
        let (different_bytes, _) =
            observed_opening(format!("{body} ").as_bytes(), OPENING_PAGE, 1).unwrap();
        assert!(!opening.matches(&different_bytes));
        let mut substituted = company.clone();
        substituted.source_proof.qualifier = Some("Different authority".into());
        assert!(!opening.matches(&substituted));
        let mut edited = company;
        edited.excerpt.clear();
        assert!(!opening.matches(&edited));
    }
}

#[test]
fn preserves_the_ordinary_company_without_exact_opening_evidence() {
    let variants: &[(&str, usize, &str, serde_json::Value)] = &[
        ("identifier is an address", 0, "identifier", json!(OFFICIAL)),
        (
            "identifier is a host",
            0,
            "identifier",
            json!("alder.example"),
        ),
        ("title is not exact", 1, "title", json!(" Rail engineer")),
        (
            "hiring organization is a namesake",
            1,
            "hiringOrganization",
            json!({"@id": "https://alder.example/teams/rail#publisher"}),
        ),
        (
            "hiring organization has an extra claim",
            1,
            "hiringOrganization",
            json!({"@id": "https://alder.example/teams/rail#organization", "name": NAME}),
        ),
        (
            "hiring organization is only display text",
            1,
            "hiringOrganization",
            json!(NAME),
        ),
        ("page differs", 1, "mainEntityOfPage", json!(OFFICIAL)),
        (
            "page contains a fragment",
            1,
            "mainEntityOfPage",
            json!(format!("{OPENING_PAGE}#jobs")),
        ),
        (
            "board is not canonical",
            1,
            "url",
            json!(format!("{BOARD_JOB}?source=other")),
        ),
        (
            "posting uses an ambiguous type",
            1,
            "@type",
            json!(["JobPosting", "WebPage"]),
        ),
        (
            "contact page is not the opening",
            2,
            "@type",
            json!("ContactPage"),
        ),
        (
            "collection is not the opening",
            2,
            "@type",
            json!("CollectionPage"),
        ),
    ];
    for (problem, index, field, value) in variants {
        let mut graph = opening_graph();
        graph["@graph"][index][field] = value.clone();
        let body = opening_html(&graph);
        let (company, proof) = observed_opening(body.as_bytes(), OPENING_PAGE, 1).unwrap();
        assert_eq!(company.publisher, NAME, "{problem}");
        assert!(proof.is_none(), "{problem}");
    }

    let mut absent = opening_graph();
    absent["@graph"][0]
        .as_object_mut()
        .unwrap()
        .remove("identifier");
    let mut no_id = opening_graph();
    no_id["@graph"][0].as_object_mut().unwrap().remove("@id");
    let mut nested = opening_graph();
    let job = nested["@graph"].as_array_mut().unwrap().remove(1);
    nested["@graph"][1]["mainEntity"] = job;
    let mut duplicate_organization = opening_graph();
    duplicate_organization["@graph"]
        .as_array_mut()
        .unwrap()
        .push(organization());
    let mut duplicate_posting = opening_graph();
    duplicate_posting["@graph"]
        .as_array_mut()
        .unwrap()
        .push(opening_graph()["@graph"][1].clone());
    let mut conflicting_reference = opening_graph();
    conflicting_reference["@graph"][1]["@id"] = json!(format!("{OPENING_PAGE}#jobs"));
    conflicting_reference["@graph"]
        .as_array_mut()
        .unwrap()
        .push(json!({"@id":"#jobs", "title":"Different position"}));
    let mut aliased_company = opening_graph();
    aliased_company["@graph"]
        .as_array_mut()
        .unwrap()
        .push(json!({"@id":"/teams/rail#organization", "name":"Different publisher"}));
    for graph in [
        absent,
        no_id,
        nested,
        duplicate_organization,
        duplicate_posting,
        conflicting_reference,
        aliased_company,
    ] {
        let (company, proof) =
            observed_opening(opening_html(&graph).as_bytes(), OPENING_PAGE, 1).unwrap();
        assert_eq!(company.publisher, NAME);
        assert!(proof.is_none(), "{graph}");
    }
}

#[test]
fn alternate_properties_and_contexts_cannot_redefine_the_hiring_organization() {
    for (field, value) in [
        (
            "https://schema.org/hiringOrganization",
            json!({"@id":"#other"}),
        ),
        ("schema:hiringOrganization", json!({"@id":"#other"})),
        (
            "https://schema.org/url",
            json!("https://alder.example/another"),
        ),
        (
            "company",
            json!({"@context":{"name":"https://schema.org/hiringOrganization"},"name":"Other"}),
        ),
        (
            "different",
            json!({"@context":["https://schema.org",{"@vocab":"https://other.example/"}]}),
        ),
    ] {
        let mut graph = opening_graph();
        graph["@graph"][1][field] = value;
        let (company, proof) =
            observed_opening(opening_html(&graph).as_bytes(), OPENING_PAGE, 1).unwrap();
        assert_eq!(company.publisher, NAME);
        assert!(proof.is_none(), "{field}");
    }
}

#[test]
fn withholds_opening_evidence_from_normalized_sources_and_the_company_home() {
    let html = opening_html(&opening_graph());
    for source in [
        OPENING_PAGE.replace("alder.example", "ALDER.example"),
        OPENING_PAGE.replace("alder.example", "alder.example:443"),
        format!("{OPENING_PAGE}?language=en"),
        format!("{OPENING_PAGE}#jobs"),
    ] {
        let (_, proof) = observed_opening(html.as_bytes(), &source, 1).unwrap();
        assert!(proof.is_none(), "{source}");
    }
    let home = format!("{OFFICIAL}/");
    let body = html.replace(OPENING_PAGE, &home);
    let (_, proof) = observed_opening(body.as_bytes(), &home, 1).unwrap();
    assert!(proof.is_none());
}

#[test]
fn detects_repeated_json_keys_at_every_depth() {
    assert!(unique_json(br#"{"outer":[{"id":1,"id":2}]}"#).is_none());
    assert!(unique_json(br#"{"outer":[{"id":1}]} null"#).is_none());
    assert_eq!(
        unique_json(br#"{"outer":[{"id":1}]}"#),
        Some(json!({"outer": [{"id": 1}]}))
    );
}

#[tokio::test]
async fn uses_the_original_transport_and_refuses_proof_after_redirecting_back_to_the_same_page() {
    for redirected in [false, true] {
        let requests = RefCell::new(Vec::new());
        let resolutions = RefCell::new(Vec::new());
        let html = opening_html(&opening_graph());
        let (observed, proof) = read_observation_with(
            OPENING_PAGE,
            Instant::now() + Duration::from_secs(8),
            |host| {
                resolutions.borrow_mut().push(host);
                ready(Ok(vec![peer()]))
            },
            |url, _, remaining| {
                let mut requests = requests.borrow_mut();
                requests.push((url.to_string(), remaining));
                ready(Ok(match (redirected, requests.len()) {
                    (true, 1) => reply(302, Some("/teams/rail/temporary"), Vec::new()),
                    (true, 2) => reply(302, Some(OPENING_PAGE), Vec::new()),
                    _ => reply(200, None, html.as_bytes().to_vec()),
                }))
            },
            true,
        )
        .await
        .unwrap();
        let expected = if redirected {
            vec![
                OPENING_PAGE,
                "https://alder.example/teams/rail/temporary",
                OPENING_PAGE,
            ]
        } else {
            vec![OPENING_PAGE]
        };
        assert_eq!(
            resolutions.into_inner(),
            vec!["alder.example"; expected.len()]
        );
        assert_eq!(
            requests.into_inner(),
            expected
                .into_iter()
                .map(|url| (url.to_owned(), MAX_BODY_BYTES))
                .collect::<Vec<_>>()
        );
        assert_eq!(observed.final_url, OPENING_PAGE);
        assert_eq!(proof.is_some(), !redirected);
    }
}

#[test]
fn attributes_the_visible_identity_and_publisher_date_to_the_selected_page() {
    let source = json!({
        "@context": "https://schema.org",
        "@graph": [
            organization(),
            {"@type": "WebPage", "url": FINAL, "publisher": {"@id": "https://alder.example/teams/rail#organization"},
             "datePublished": "2026-03-01"}
        ]
    });
    let body = html(
        &source,
        "<h1>Alder <span>Works</span></h1>",
        "<p>We build rail equipment.</p>",
    );
    let found = parse(&body).unwrap();
    assert_eq!(found.source_url, PAGE);
    assert_eq!(found.final_url, FINAL);
    assert_eq!(found.publisher, NAME);
    assert_eq!(found.publisher_date.as_deref(), Some("2026-03-01"));
    assert_eq!(found.observed_at, 1);
    assert_eq!(found.source_proof.name, NAME);
    assert_eq!(found.source_proof.official_domain, "alder.example");
    assert_eq!(found.source_proof.qualifier.as_deref(), Some("/teams/rail"));
    assert_eq!(found.source_proof.source_authority, OFFICIAL);
    assert_eq!(
        found.source_proof.organization_identifier.as_deref(),
        Some("Trade register: Synthetic 47")
    );
    assert_eq!(found.excerpt, "We build rail equipment.");
    assert!(found.source_proof.corroboration.contains("Alder Works"));
    assert!(!found.source_proof.corroboration.contains("<span>"));
    assert_eq!(
        found.source_body_digest,
        <[u8; 32]>::from(Sha256::digest(body))
    );
    assert!(found.channel.is_none());
}

#[test]
fn refuses_hidden_unrelated_conflicting_or_unbound_organization_evidence() {
    let mut cross_origin = organization();
    cross_origin["url"] = json!("https://other.example/teams/rail");
    let mut sibling = organization();
    sibling["url"] = json!("https://alder.example/teams/railing");
    let mut other = organization();
    other["name"] = json!("Other Works");
    other["@id"] = json!("https://alder.example/teams/rail#other");
    let conflict = json!({"@context":"https://schema.org","@graph":[organization(),other]});
    let wrong_publisher = json!({"@context":"https://schema.org","@graph":[organization(),{
        "@type":"WebPage","url":FINAL,"publisher":{"@id":"https://other.example/#publisher"}
    }]});
    let nested = json!({"@context":"https://schema.org","@type":"JobPosting","hiringOrganization":organization()});
    for body in [
        html(
            &organization(),
            "<h1 hidden>Alder Works</h1>",
            "<p>Alder Works recruits.</p>",
        ),
        html(
            &organization(),
            "<div style='display: none'><h1>Alder Works</h1></div>",
            "",
        ),
        html(
            &organization(),
            "<template><h1>Alder Works</h1></template>",
            "",
        ),
        html(
            &organization(),
            "<h1>Unrelated Works</h1>",
            "<p>Alder Works works with us.</p>",
        ),
        html(&cross_origin, "<h1>Alder Works</h1>", ""),
        html(&sibling, "<h1>Alder Works</h1>", ""),
        html(&conflict, "<h1>Alder Works</h1>", ""),
        html(&wrong_publisher, "<h1>Alder Works</h1>", ""),
        html(&nested, "<h1>Alder Works</h1>", ""),
    ] {
        assert!(matches!(parse(&body), Err(ReadError::Unattributable)));
    }
}

#[test]
fn refuses_a_same_identifier_publisher_with_contrary_identity_fields() {
    for (field, expected, contrary) in [
        (
            "identifier",
            organization()["identifier"].clone(),
            json!("Unrelated registry 18"),
        ),
        (
            "jurisdiction",
            json!("Synthetic jurisdiction A"),
            json!("Synthetic jurisdiction B"),
        ),
    ] {
        let mut original = organization();
        original[field] = expected;
        let mut publisher = json!({"@id":"https://alder.example/teams/rail#organization"});
        publisher[field] = contrary;
        let document = json!({"@context":"https://schema.org","@graph":[original,{
            "@type":"WebPage","url":FINAL,"publisher":publisher
        }]});
        let body = html(&document, "<h1>Alder Works</h1>", "");
        assert!(
            matches!(parse(&body), Err(ReadError::Unattributable)),
            "{field}"
        );
    }
}

#[test]
fn attributes_the_channel_to_the_company_section_instead_of_a_namesake_or_neighbor() {
    let instructions = "<p>Send your unsolicited application to jobs@alder.example.</p>";
    let department = page(&format!(
        "<section><h2>Careers</h2>{instructions}</section>"
    ));
    assert!(parse(&department).unwrap().channel.is_some());
    let other = page(&format!(
        "<section><h2>Other Works</h2>{instructions}</section>"
    ));
    assert!(parse(&other).unwrap().channel.is_none());
    let sibling = html(
        &organization(),
        "<section><h1>Alder Works</h1></section>",
        &format!("<section>{instructions}</section>"),
    );
    assert!(parse(&sibling).unwrap().channel.is_none());
}

#[test]
fn attributes_the_rail_company_link_in_the_adjacent_instruction_sentence() {
    const RAIL_PAGE: &str = "https://alder-rail.example/careers";
    let organization = json!({
        "@context":"https://schema.org", "@type":"Organization",
        "name":"Alder Works", "url":RAIL_PAGE, "identifier":"alder-rail",
        "department":{"@type":"Organization","name":"Rail Systems"}
    });
    let checked = checked_url(RAIL_PAGE).unwrap();
    let heading = "<h1>Alder Works</h1><h2>Rail Systems</h2>";
    let input = html(
        &organization,
        heading,
        "<p>We welcome unsolicited rail applications. Follow the directions at the <a href='/unsolicited-applications'>Rail Applications page</a>.</p>",
    );
    let found = parse_page(input.as_bytes(), RAIL_PAGE, &checked, 1).unwrap();
    let channel = found.channel.unwrap();
    assert_eq!(
        channel.destination,
        "https://alder-rail.example/unsolicited-applications"
    );
    assert_eq!(channel.scope, "Rail Systems");
    assert_eq!(
        channel.excerpt,
        "We welcome unsolicited rail applications. Follow the directions at the Rail Applications page."
    );

    let split = html(
        &organization,
        heading,
        "<p>We welcome unsolicited rail applications.</p><p>For general enquiries, contact <a href='mailto:hello@alder-rail.example'>hello@alder-rail.example</a>.</p>",
    );
    assert!(
        parse_page(split.as_bytes(), RAIL_PAGE, &checked, 1)
            .unwrap()
            .channel
            .is_none()
    );
}

#[test]
fn retains_the_attributed_hospitality_excerpt_without_admitting_a_channel() {
    const HOSPITALITY: &str = "https://alder-hospitality.example/about";
    let organization = json!({
        "@context":"https://schema.org", "@type":"Organization",
        "name":"Alder Works", "url":HOSPITALITY, "identifier":"alder-hospitality",
        "department":{"@type":"Organization","name":"Hospitality"}
    });
    let body = html(
        &organization,
        "<h1>Alder Works</h1><h2>Hospitality</h2>",
        "<p>For general enquiries, contact hello@alder-hospitality.example.</p><p>For this vacancy, contact jobs@alder-hospitality.example.</p>",
    );
    let found = parse_page(
        body.as_bytes(),
        HOSPITALITY,
        &checked_url(HOSPITALITY).unwrap(),
        1,
    )
    .unwrap();
    assert_eq!(
        found.excerpt,
        "For general enquiries, contact hello@alder-hospitality.example."
    );
    assert!(found.channel.is_none());
}

#[test]
fn compares_publisher_and_date_at_a_fragment_only_document_identity() {
    assert!(
        checked_url("https://alder.example/teams/rail/careers?language=en#careers-page").is_none()
    );
    let document = json!({"@context":"https://schema.org","@graph":[organization(),{
        "@type":"WebPage", "@id":"#careers-page",
        "publisher":{"@id":"https://alder.example/teams/rail#organization"},
        "datePublished":"2026-03-01"
    }]});
    let body = html(&document, "<h1>Alder Works</h1>", "");
    assert_eq!(
        parse(&body).unwrap().publisher_date.as_deref(),
        Some("2026-03-01")
    );

    let mut conflicting = document.clone();
    conflicting["@graph"][1]["publisher"]["name"] = json!("Another publisher");
    let mut two_dates = document.clone();
    two_dates["@graph"].as_array_mut().unwrap().push(json!({
        "@type":"WebPage", "url":FINAL, "datePublished":"2026-03-02"
    }));
    let mut two_documents = document;
    two_documents["@graph"][1]["url"] = json!("https://other.example/careers");
    for value in [conflicting, two_dates, two_documents] {
        assert!(matches!(
            parse(&html(&value, "<h1>Alder Works</h1>", "")),
            Err(ReadError::Unattributable)
        ));
    }
}

#[test]
fn rejects_questions_quotes_and_retired_or_closed_application_instructions() {
    for markup in [
        "<p>Do we accept unsolicited applications at jobs@alder.example?</p><p>No, we are closed.</p>",
        "<p>We accept unsolicited applications at jobs@alder.example?</p>",
        "<p>We used to say: Send your unsolicited application to jobs@alder.example.</p>",
        "<p>Unsolicited applications are accepted at jobs@alder.example?</p>",
        "<p>“Send your unsolicited application to jobs@alder.example.”</p>",
        "<p><q>Send your unsolicited application to jobs@alder.example.</q></p>",
        "<blockquote><p>Send your unsolicited application to jobs@alder.example.</p></blockquote>",
        "<p><del>Send your unsolicited application to jobs@alder.example.</del></p>",
        "<p>Send your unsolicited application to jobs@alder.example.</p><p>No, we are closed.</p>",
        "<p>We welcome unsolicited applications. Send your CV to jobs@alder.example?</p>",
        "<p>We welcome unsolicited applications. “Send your CV to jobs@alder.example.”</p>",
    ] {
        assert!(parse(&page(markup)).unwrap().channel.is_none(), "{markup}");
    }
    let direct = parse(&page(
        "<p>Please send your unsolicited application to jobs@alder.example.</p>",
    ))
    .unwrap();
    assert_eq!(
        direct.channel.unwrap().destination,
        "mailto:jobs@alder.example"
    );
}

#[test]
fn retains_the_exact_affirmative_unsolicited_passage_and_destination() {
    for (markup, destination, scope, excerpt) in [
        (
            "<p>Send your unsolicited application to <a href='mailto:careers@alder.example'>careers@alder.example</a> with your CV.</p>",
            "mailto:careers@alder.example",
            "unsolicited application",
            "Send your unsolicited application to careers@alder.example with your CV.",
        ),
        (
            "<p>Invia la tua candidatura spontanea <a href='/teams/rail/candidature'>con il tuo CV</a>.</p>",
            "https://alder.example/teams/rail/candidature",
            "candidatura spontanea",
            "Invia la tua candidatura spontanea con il tuo CV.",
        ),
        (
            "<p>Envoyez votre candidature spontanée à jobs@alder.example avec votre CV.</p>",
            "mailto:jobs@alder.example",
            "candidature spontanée",
            "Envoyez votre candidature spontanée à jobs@alder.example avec votre CV.",
        ),
    ] {
        let found = parse(&page(markup)).unwrap();
        let channel = found.channel.unwrap();
        assert_eq!(channel.destination, destination);
        assert_eq!(channel.scope, scope);
        assert_eq!(channel.instructions, excerpt);
        assert_eq!(channel.excerpt, excerpt);
        assert!(found.excerpt.contains(excerpt));
    }
}

#[test]
fn leaves_the_channel_unknown_for_generic_uncertain_detached_or_competing_directions() {
    for markup in [
        "<p>Contact us at jobs@alder.example.</p>",
        "<p>Send your application for this vacancy to jobs@alder.example.</p>",
        "<p>Do not send unsolicited applications to jobs@alder.example.</p>",
        "<p>Please don't send your unsolicited application to jobs@alder.example.</p>",
        "<p>We have stopped accepting unsolicited applications at jobs@alder.example.</p>",
        "<p>We welcome unsolicited applications, see our <a href='/privacy'>privacy policy</a>.</p>",
        "<p>We welcome unsolicited applications. <a href='/privacy'>Read our privacy policy</a>.</p>",
        "<p>Send your unsolicited application and read our <a href='/privacy'>privacy policy</a>.</p>",
        "<p>We welcome speculative applications and disputes may be sent to jobs@alder.example.</p>",
        "<p>Send your questions about unsolicited applications to jobs@alder.example.</p>",
        "<p>We accept unsolicited applications. General contact: jobs@alder.example.</p>",
        "<p>Send your unsolicited application to jobs@alder.example if invited.</p>",
        "<p>Non inviare candidature spontanee a jobs@alder.example.</p>",
        "<p>Nous n’acceptons pas les candidatures spontanées. jobs@alder.example.</p>",
        "<p>We welcome unsolicited applications.</p><p>General enquiries: jobs@alder.example.</p>",
        "<p>Send your unsolicited application to jobs@alder.example or cv@alder.example.</p>",
        "<p>Send your unsolicited application to jobs@alder.example.</p><p>Submit your speculative application to cv@alder.example.</p>",
        "<p>Send your unsolicited application to <a hidden href='mailto:jobs@alder.example'>jobs</a>.</p>",
        "<p>Send your unsolicited application at <a href='https://127.0.0.1/apply'>our form</a>.</p>",
        "<p>Send your unsolicited application to <a href='mailto:jobs@alder.example?bcc=other@alder.example'>HR</a>.</p>",
    ] {
        assert!(parse(&page(markup)).unwrap().channel.is_none(), "{markup}");
    }
}

#[tokio::test]
async fn resolves_and_verifies_each_same_origin_hop_under_one_budget() {
    let resolved = RefCell::new(Vec::new());
    let sent = RefCell::new(Vec::new());
    let landing = page("<p>We build rail equipment.</p>");
    let result = read_with(
        PAGE,
        Instant::now() + Duration::from_secs(8),
        |host| {
            resolved.borrow_mut().push(host);
            ready(Ok(vec![peer()]))
        },
        |url, addresses, remaining| {
            assert_eq!(addresses, vec![peer()]);
            let next = sent.borrow().len();
            sent.borrow_mut().push((url.to_string(), remaining));
            ready(Ok(match next {
                0 => reply(302, Some("/teams/rail/one"), b"a".to_vec()),
                1 => reply(307, Some("/teams/rail/two"), b"bc".to_vec()),
                2 => reply(308, Some("/teams/rail/careers?language=en"), b"d".to_vec()),
                _ => reply(200, None, landing.as_bytes().to_vec()),
            }))
        },
    )
    .await
    .unwrap();
    assert_eq!(resolved.into_inner(), vec!["alder.example"; 4]);
    assert_eq!(
        sent.into_inner(),
        vec![
            (FINAL.into(), MAX_BODY_BYTES),
            (
                "https://alder.example/teams/rail/one".into(),
                MAX_BODY_BYTES - 1
            ),
            (
                "https://alder.example/teams/rail/two".into(),
                MAX_BODY_BYTES - 3
            ),
            (FINAL.into(), MAX_BODY_BYTES - 4),
        ]
    );
    assert_eq!(
        (result.source_url.as_str(), result.final_url.as_str()),
        (PAGE, FINAL)
    );
}

#[tokio::test]
async fn refuses_forbidden_targets_and_peers_without_following_or_retrying() {
    for url in [
        "http://alder.example/jobs",
        "https://person:token@alder.example/jobs",
        "https://127.0.0.1/jobs",
        "https://service.internal/jobs",
        "https://@alder.example/jobs",
        "https:///alder.example/jobs",
        "https://alder.example/jobs?access_token=synthetic-secret",
        "https://alder.example/jobs?apiKey=synthetic-secret",
        "https://alder.example/jobs?signature=synthetic-secret",
        "https://alder.example/jobs?language=token%3Dsynthetic-secret",
        "https://alder.example/jobs#access_token=synthetic-secret",
        "https://alder.example/jobs#vSoF4O8b3epT0psRIy9R7dNq",
        "https://alder.example:8443/jobs",
    ] {
        let result = read_with(
            url,
            Instant::now() + Duration::from_secs(8),
            |_| -> std::future::Ready<Result<Vec<SocketAddr>, ReadError>> {
                panic!("no resolution")
            },
            |_, _, _| -> std::future::Ready<Result<PageReply, ReadError>> { panic!("no request") },
        )
        .await;
        assert!(matches!(result, Err(ReadError::Refused)));
    }
    for addresses in [
        vec![peer(), "127.0.0.1:443".parse().unwrap()],
        vec![peer(), "[::1]:443".parse().unwrap()],
    ] {
        let result = read_with(
            PAGE,
            Instant::now() + Duration::from_secs(8),
            |_| ready(Ok(addresses.clone())),
            |_, _, _| -> std::future::Ready<Result<PageReply, ReadError>> { panic!("no request") },
        )
        .await;
        assert!(matches!(result, Err(ReadError::Refused)));
    }
    for (location, actual_peer) in [
        ("https://other.example/path", peer()),
        ("//127.0.0.1/path", peer()),
        ("/teams/rail/careers?signature=synthetic-secret", peer()),
        ("/teams/rail/careers#access_token=synthetic-secret", peer()),
        ("/teams/rail/careers", "8.8.4.4:443".parse().unwrap()),
    ] {
        let mut requests = 0;
        let result = read_with(
            PAGE,
            Instant::now() + Duration::from_secs(8),
            |_| ready(Ok(vec![peer()])),
            |_, _, _| {
                requests += 1;
                let mut response = reply(302, Some(location), Vec::new());
                response.peer = actual_peer;
                ready(Ok(response))
            },
        )
        .await;
        assert!(matches!(result, Err(ReadError::Refused)));
        assert_eq!(requests, 1);
    }
}

#[tokio::test]
async fn refuses_exhausted_redirect_bytes_time_and_unsupported_content_without_retrying() {
    for case in ["redirects", "bytes", "content", "timeout"] {
        let mut requests = 0;
        let result = read_with(
            PAGE,
            if case == "timeout" {
                Instant::now()
            } else {
                Instant::now() + Duration::from_secs(8)
            },
            |_| ready(Ok(vec![peer()])),
            |_, _, remaining| {
                requests += 1;
                ready(Ok(match case {
                    "bytes" if requests == 1 => reply(
                        302,
                        Some("/teams/rail/next"),
                        vec![b' '; MAX_BODY_BYTES - 1],
                    ),
                    "bytes" => {
                        assert_eq!(remaining, 1);
                        reply(200, None, b"too much".to_vec())
                    }
                    "content" => PageReply {
                        content_type: Some("application/json".into()),
                        ..reply(200, None, Vec::new())
                    },
                    _ => reply(302, Some("/teams/rail/next"), Vec::new()),
                }))
            },
        )
        .await;
        match case {
            "redirects" => {
                assert_eq!(requests, 4);
                assert!(matches!(result, Err(ReadError::Refused)));
            }
            "bytes" => {
                assert_eq!(requests, 2);
                assert!(matches!(result, Err(ReadError::UnsupportedContent)));
            }
            "content" => {
                assert_eq!(requests, 1);
                assert!(matches!(result, Err(ReadError::UnsupportedContent)));
            }
            _ => {
                assert_eq!(requests, 0);
                assert!(matches!(result, Err(ReadError::Timeout)));
            }
        }
    }
}

#[test]
fn constructs_only_the_public_get_with_no_private_headers() {
    let url = checked_url(PAGE).unwrap();
    let client = source_client("alder.example", &[peer()]).unwrap();
    let request = source_request(&client, url).unwrap();
    assert_eq!(request.method(), reqwest::Method::GET);
    assert_eq!(request.url().as_str(), FINAL);
    assert!(request.body().is_none());
    let actual: std::collections::BTreeSet<_> =
        request.headers().keys().map(|name| name.as_str()).collect();
    assert_eq!(actual, ["accept", "accept-encoding"].into_iter().collect());
}

#[test]
fn saved_browser_address_must_satisfy_company_page_policy() {
    assert!(is_public_company_page(
        "https://alder.example/works?lang=it&page=2#careers"
    ));
    for address in [
        "http://alder.example/works",
        "https://alder.example/works?token=private",
        "https://alder.example/works?page=1&page=2",
        "https://alder.example/works#unapproved",
        "https://user@alder.example/works",
        "https://127.0.0.1/works",
        "https://alder.example:8080/works",
    ] {
        assert!(!is_public_company_page(address), "{address}");
    }
}

#[tokio::test]
async fn a_page_which_is_slow_to_tokenize_neither_blocks_a_poll_nor_outlasts_the_deadline() {
    // Tokenizing compares each attribute of one tag with all earlier ones.
    let attributes: String = (0..30_000).map(|index| format!(" a{index}")).collect();
    let body = format!("<p{attributes}>");
    let started = Instant::now();
    let mut read = std::pin::pin!(read_with(
        PAGE,
        started + Duration::from_millis(200),
        |_| ready(Ok(vec![peer()])),
        |_, _, _| ready(Ok(reply(200, None, body.clone()))),
    ));
    let mut longest_poll = Duration::ZERO;
    let result = std::future::poll_fn(|context| {
        let polled = Instant::now();
        let outcome = read.as_mut().poll(context);
        longest_poll = longest_poll.max(polled.elapsed());
        outcome
    })
    .await;
    assert_eq!(result, Err(ReadError::Timeout));
    assert!(
        longest_poll < Duration::from_millis(100),
        "{longest_poll:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}
