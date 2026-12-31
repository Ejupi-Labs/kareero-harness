use super::*;
use serde_json::{Value, json};

const ID: &str = "b3cecb39-6c8c-498d-ac8e-6a1a1f82a9cc";
const LEVER: &str = "https://jobs.lever.co/bakery/b3cecb39-6c8c-498d-ac8e-6a1a1f82a9cc";
const SMART: &str = "https://jobs.smartrecruiters.com/Workshop/7520103-inspection";

fn lever() -> Value {
    json!({
        "id":ID, "text":"Baker", "categories":{"location":"Sample city"},
        "description":"<p>Prepare dough.</p>",
        "lists":[{"text":"Skills & training","content":"<li>Read batch sheets.</li>"},
                 {"text":"Hours","content":"<li>Early shift.</li>"}],
        "additional":"<p>On site.</p>", "hostedUrl":LEVER, "applyUrl":format!("{LEVER}/apply"),
        "workplaceType":"on-site","country":"CH"
    })
}

fn smart() -> Value {
    json!({
        "id":"7520103", "name":"Quality inspector", "company":{"identifier":"Workshop","name":"Fixture workshop"},
        "location":{"city":"Sample city","country":"ch"}, "postingUrl":SMART,
        "applyUrl":format!("{SMART}?oga=true"), "active":true,
        "jobAd":{"sections":{
            "jobDescription":{"title":"Job description", "text":"<p>Inspect packaged goods.</p>"},
            "qualifications":{"title":"Requisiti","text":"<p>Misurare le tolleranze.</p>"}
        }}
    })
}

#[test]
fn publisher_and_tenant_come_from_the_retained_url_only() {
    let cited = format!("{LEVER}?utm_source=fixture");
    let t = target(&cited).unwrap();
    assert_eq!(t.source_url, cited);
    assert_eq!(
        t.api_url,
        format!("https://api.lever.co/v0/postings/bakery/{ID}")
    );
    let eu = target(&LEVER.replace("jobs.lever.co", "jobs.eu.lever.co")).unwrap();
    assert_eq!(eu.authority, "lever_eu");
    assert_eq!(
        eu.api_url,
        format!("https://api.eu.lever.co/v0/postings/bakery/{ID}")
    );
    let t = target(&format!("{SMART}?trid=example")).unwrap();
    assert_eq!(
        t.api_url,
        "https://api.smartrecruiters.com/v1/companies/Workshop/postings/7520103"
    );
    for bad in [
        format!("{LEVER}/apply"),
        format!("{LEVER}#another"),
        LEVER.replace("https:", "http:"),
        LEVER.replace("jobs.lever.co", "app@jobs.lever.co"),
        LEVER.replace("jobs.lever.co", "jobs.lever.co:444"),
        LEVER.replace("jobs.lever.co", "jobs.lever.co.example"),
        LEVER.replace("/bakery/", "/one/../bakery/"),
        LEVER.replace("/bakery/", "?shortcut=/bakery/"),
        LEVER.replace(ID, "bad-id"),
        SMART.replace("7520103-", "unrelated-"),
        SMART.replace("-inspection", "-a%2fb"),
        SMART.replace("Workshop", "%2e%2e"),
    ] {
        assert!(target(&bad).is_none(), "{bad}");
    }
}

#[test]
fn lever_preserves_sections_and_only_the_returned_same_job_application_url() {
    let source = target(&format!("{LEVER}?lever-source=fixture")).unwrap();
    let bytes = serde_json::to_vec(&lever()).unwrap();
    let Outcome::Verified(p) = parse(&bytes, source.clone()) else {
        panic!("posting rejected");
    };
    assert_eq!(p.target, source);
    assert_eq!(p.response_sha256, format!("{:x}", Sha256::digest(&bytes)));
    assert_eq!(p.apply_url, Some(format!("{LEVER}/apply")));
    assert_eq!(p.location.as_deref(), Some("Sample city, CH"));
    assert!(p.content.contains("on-site"));
    assert!(p.organization.is_none());
    assert!(p.content.contains("<h2>Skills &amp; training</h2>"));
    let mut previous = 0;
    for section in [
        "Prepare dough",
        "Skills &amp; training",
        "Read batch",
        "Hours",
        "Early shift",
        "On site",
    ] {
        let pos = p.content.find(section).unwrap();
        assert!(pos >= previous);
        previous = pos;
    }
    let mut data = lever();
    data["applyUrl"] = json!(format!("{LEVER}/apply").replace("bakery", "other"));
    let Outcome::Verified(p) = parse(&serde_json::to_vec(&data).unwrap(), source) else {
        panic!()
    };
    assert!(p.apply_url.is_none());
}

#[test]
fn smartrecruiters_binds_the_company_id_and_posting_and_preserves_information_gaps() {
    let source = target(&format!("{SMART}?trid=fixture")).unwrap();
    let Outcome::Verified(p) = parse(&serde_json::to_vec(&smart()).unwrap(), source.clone()) else {
        panic!()
    };
    assert_eq!(p.title, "Quality inspector");
    assert_eq!(p.organization.as_deref(), Some("Fixture workshop"));
    assert_eq!(p.location.as_deref(), Some("Sample city, ch"));
    assert!(p.content.contains("<h2>Requisiti</h2>"));
    assert_eq!(p.apply_url, Some(format!("{SMART}?oga=true")));
    let mut data = smart();
    data["jobAd"]["sections"]
        .as_object_mut()
        .unwrap()
        .remove("qualifications");
    data.as_object_mut().unwrap().remove("applyUrl");
    let Outcome::Verified(p) = parse(&serde_json::to_vec(&data).unwrap(), source) else {
        panic!()
    };
    assert!(p.apply_url.is_none());
    assert!(!p.content.contains("Requisiti"));
}

#[test]
fn smartrecruiters_accepts_a_bound_api_reference_when_the_posting_page_is_omitted() {
    let source = target(SMART).unwrap();
    let mut posting = smart();
    posting.as_object_mut().unwrap().remove("postingUrl");
    posting["uuid"] = json!(ID);
    for path in ["v1", "api-v1"] {
        for id in ["7520103", ID] {
            posting["ref"] = json!(format!(
                "https://api.smartrecruiters.com/{path}/companies/Workshop/postings/{id}"
            ));
            assert!(matches!(
                parse(&serde_json::to_vec(&posting).unwrap(), source.clone()),
                Outcome::Verified(_)
            ));
        }
    }
    posting.as_object_mut().unwrap().remove("ref");
    assert!(matches!(
        parse(&serde_json::to_vec(&posting).unwrap(), source.clone()),
        Outcome::InvalidResponse
    ));
    for other in [
        source.api_url.replace("Workshop", "Other"),
        source.api_url.replace("7520103", "7520104"),
        source
            .api_url
            .replace("api.smartrecruiters.com", "elsewhere.example"),
        source
            .api_url
            .replace("7520103", "d1536ff5-8e34-4505-93f5-dd246df851f8"),
    ] {
        posting["ref"] = json!(other);
        assert!(matches!(
            parse(&serde_json::to_vec(&posting).unwrap(), source.clone()),
            Outcome::InvalidResponse
        ));
    }
    posting["postingUrl"] = json!(SMART);
    assert!(matches!(
        parse(&serde_json::to_vec(&posting).unwrap(), source.clone()),
        Outcome::InvalidResponse
    ));
    posting["ref"] = json!(source.api_url);
    posting["postingUrl"] = json!(SMART.replace("7520103", "7520104"));
    assert!(matches!(
        parse(&serde_json::to_vec(&posting).unwrap(), source),
        Outcome::InvalidResponse
    ));
}

#[test]
fn mismatched_api_records_are_not_promoted() {
    for (template, source, changes) in [
        (
            lever(),
            LEVER,
            vec![
                ("/id", json!("different")),
                ("/hostedUrl", json!(LEVER.replace("bakery", "other"))),
                (
                    "/hostedUrl",
                    json!(LEVER.replace("jobs.lever", "jobs.eu.lever")),
                ),
                ("/lists", json!([{"text":"Required","content":4}])),
            ],
        ),
        (
            smart(),
            SMART,
            vec![
                ("/company/identifier", json!("Other")),
                ("/id", json!("7520104")),
                ("/postingUrl", json!(SMART.replace("7520103", "7520104"))),
                ("/active", json!(false)),
                ("/jobAd/sections/jobDescription/text", json!("")),
            ],
        ),
    ] {
        for (pointer, value) in changes {
            let mut corrupted = template.clone();
            *corrupted.pointer_mut(pointer).unwrap() = value;
            assert!(matches!(
                parse(
                    &serde_json::to_vec(&corrupted).unwrap(),
                    target(source).unwrap()
                ),
                Outcome::InvalidResponse
            ));
        }
    }
}

#[tokio::test]
async fn tampering_with_reviewed_target_is_refused_before_any_connection() {
    let mut t = target(LEVER).unwrap();
    t.api_url = "https://example.invalid/another".into();
    assert!(matches!(read(t).await, Outcome::Refused));
}

#[tokio::test]
async fn bounded_transport_does_a_single_get_and_refuses_a_redirect_response() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    let t = target(&format!("{LEVER}?utm_source=fixture")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut bytes = [0; 4096];
        let count = socket.read(&mut bytes).unwrap();
        let headers = String::from_utf8_lossy(&bytes[..count]);
        assert!(headers.starts_with(&format!("GET /v0/postings/bakery/{ID} HTTP/1.1")));
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("accept: application/json"))
        );
        assert!(!headers.contains("utm_source"));
        socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /wrong\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let bytes = official_get::get_with(client, &t.api_url, |client, mut request| async move {
        assert_eq!(request.url().host_str(), Some("api.lever.co"));
        let test_url = format!("http://{address}{}", request.url().path());
        *request.url_mut() = Url::parse(&test_url).unwrap();
        client.execute(request).await
    })
    .await;
    server.join().unwrap();
    assert!(matches!(bytes, Err(ReadError::Unavailable)));
}

#[tokio::test]
async fn a_source_without_the_posting_answers_gone() {
    for status in ["404 Not Found", "410 Gone"] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut socket, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            assert!(socket.read(&mut input).unwrap() > 0);
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let bytes = official_get::get_with(
            client,
            "https://api.lever.co/v0/postings/synthetic/123",
            move |client, mut request| async move {
                let test_url = format!("http://{address}{}", request.url().path());
                *request.url_mut() = Url::parse(&test_url).unwrap();
                client.execute(request).await
            },
        )
        .await;
        server.join().unwrap();
        assert!(matches!(bytes, Err(ReadError::Gone)));
    }
}

#[test]
fn a_posting_which_says_it_is_not_active_is_gone_on_a_second_read() {
    let target = target(SMART).unwrap();
    let again = |value: &Value| parse_again(&serde_json::to_vec(value).unwrap(), target.clone());
    let mut off = smart();
    off["active"] = json!(false);
    assert!(again(&off).is_none());
    // A switched-off posting need not keep its advertisement.
    off.as_object_mut().unwrap().remove("jobAd");
    assert!(again(&off).is_none());
    // Another posting's answer says nothing about this one.
    off["id"] = json!("1");
    assert!(matches!(again(&off), Some(Outcome::InvalidResponse)));
    assert!(matches!(again(&smart()), Some(Outcome::Verified(_))));
}
