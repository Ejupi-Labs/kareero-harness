//! Synthetic adoption through the ordinary campaign and retained Panta commands.
use super::*;
use crate::{
    campaign_document_packet::Scope,
    vacancy_assessment::{Selection, matching::ObservationVersion},
};

const DEFAULT_SOURCE_LIFETIME: i64 = 600;

pub(crate) struct Adoption {
    pub scope: Scope,
    pub assessment: Uuid,
    pub selection: Selection,
    #[cfg(target_os = "linux")]
    source_created_at: i64,
}

fn matching(title: &str) -> Value {
    json!({
        "criteria":[{"key":"title","label":"Position","mode":"required","rule":{
            "kind":"metadata","field":"title","accepted":title,
            "values":{"kind":"choice","terms":[title],"alternativeSeparator":null}
        }}],"selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
            "obligationMarkers":["required"],"contextSentences":[],"noRequirementsSentences":["No requirements."]}
    })
}

async fn local(root: &Path, command: Command, input: Value) -> Value {
    execute_with_reader(
        root,
        command,
        input.to_string().as_bytes(),
        |_| async { panic!("unexpected discovery") },
        |_| async { panic!("unexpected publication read") },
    )
    .await
    .unwrap()
}

pub(crate) async fn assessment_only(root: &Path, goal: Uuid, posting_id: &str) -> Adoption {
    assessment_only_for_title(root, goal, posting_id, WAREHOUSE_TITLE).await
}

pub(crate) async fn assessment_only_for_title(
    root: &Path,
    goal: Uuid,
    posting_id: &str,
    title: &str,
) -> Adoption {
    campaign_adoption(
        root,
        goal,
        posting_id,
        false,
        title,
        DEFAULT_SOURCE_LIFETIME,
        None,
    )
    .await
}

pub(crate) async fn current_campaign(root: &Path, goal: Uuid, posting_id: &str) -> Adoption {
    campaign_adoption(
        root,
        goal,
        posting_id,
        true,
        WAREHOUSE_TITLE,
        DEFAULT_SOURCE_LIFETIME,
        None,
    )
    .await
}

pub(crate) fn read_current_campaign_packet_candidate(
    root: &Path,
    adopted: &Adoption,
    publication: &ObservationVersion,
) -> Result<Value> {
    let Scope::Campaign(campaign) = adopted.scope else {
        return Err(Error::ReviewUnavailable);
    };
    let input = stored(
        &json!({
            "version":1,"action":"get","goalId":adopted.selection.goal_id,
            "campaignId":campaign,"assessmentId":adopted.assessment,
            "draftSource":{"selection":adopted.selection,"publication":publication}
        })
        .to_string(),
    )?;
    packet_picker::execute(root, input, now())
}

pub(crate) async fn current_campaign_with_letter_employer(
    root: &Path,
    goal: Uuid,
    employer: &str,
) -> Adoption {
    campaign_adoption(
        root,
        goal,
        "42",
        true,
        WAREHOUSE_TITLE,
        DEFAULT_SOURCE_LIFETIME,
        Some(employer),
    )
    .await
}

pub(crate) async fn campaign_with_letter_employer(
    root: &Path,
    goal: Uuid,
    employer: &str,
) -> Adoption {
    campaign_adoption(
        root,
        goal,
        "484801",
        false,
        WAREHOUSE_TITLE,
        DEFAULT_SOURCE_LIFETIME,
        Some(employer),
    )
    .await
}

pub(crate) fn retain_newer_observation(root: &Path, campaign: Uuid, malformed: bool) {
    let mut db = open(root, false).unwrap().unwrap();
    let (revision, due, raw): (i64, i64, String) = db
        .query_row(
            "SELECT revision,due,evidence FROM attempts WHERE campaign=? ORDER BY due DESC LIMIT 1",
            [campaign.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let mut evidence: Value = stored(&raw).unwrap();
    let newer = evidence["postings"][0]["posting"]["observedAt"]
        .as_i64()
        .unwrap()
        + 1;
    let id = Uuid::new_v4();
    let operation = Uuid::new_v4();
    let posting = &mut evidence["postings"][0];
    posting["id"] = json!(id);
    let producer = verify::PublicationProducer::new(
        campaign,
        operation,
        id,
        posting["sourceUrl"].as_str().unwrap(),
        posting["approval"].as_str().unwrap(),
        verify::ProducerRoute::Greenhouse,
    )
    .unwrap();
    posting["posting"]["observedAt"] = json!(newer);
    posting["observation"]["verificationId"] = json!(id);
    posting["observation"]["observedAt"] = json!(newer);
    if malformed {
        posting["observation"]["responseSha256"] = json!("invalid digest");
    }
    let tx = db.transaction().unwrap();
    tx.execute(
        "INSERT INTO attempts VALUES(?,?,?,?,?,'completed',?)",
        params![
            operation.to_string(),
            campaign.to_string(),
            revision,
            due + 1,
            due + 1,
            evidence.to_string()
        ],
    )
    .unwrap();
    producer.record(&tx, operation, 0).unwrap();
    tx.commit().unwrap();
}

pub(crate) fn edit_newest_campaign_publication(
    root: &Path,
    campaign: Uuid,
    edit: impl FnOnce(&mut Value),
) {
    let db = open(root, false).unwrap().unwrap();
    let (id, raw): (String, String) = db
        .query_row(
            "SELECT id,evidence FROM attempts WHERE campaign=? ORDER BY due DESC LIMIT 1",
            [campaign.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let mut evidence: Value = stored(&raw).unwrap();
    edit(&mut evidence["postings"][0]);
    assert_eq!(
        db.execute(
            "UPDATE attempts SET evidence=? WHERE id=?",
            params![evidence.to_string(), id]
        )
        .unwrap(),
        1
    );
}

pub(crate) fn set_newest_campaign_attempt_status(root: &Path, campaign: Uuid, status: &str) {
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(
        db.execute(
            "UPDATE attempts SET status=? WHERE id=(SELECT id FROM attempts
             WHERE campaign=? ORDER BY due DESC LIMIT 1)",
            params![status, campaign.to_string()],
        )
        .unwrap(),
        1
    );
}

pub(crate) fn alias_newest_campaign_publication(root: &Path, campaign: Uuid) {
    let mut db = open(root, false).unwrap().unwrap();
    let host = "job-boards.greenhouse.io";
    let source = "https://job-boards.greenhouse.io/synthetic/jobs/42";
    let approval = digest(&(source, [host, "boards-api.greenhouse.io"])).unwrap();
    let (operation, verification): (String, String) = db
        .query_row(
            "SELECT id, json_extract(evidence,'$.postings[0].id') FROM attempts
         WHERE campaign=? ORDER BY due DESC LIMIT 1",
            [campaign.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let operation = Uuid::parse_str(&operation).unwrap();
    let producer = verify::PublicationProducer::new(
        campaign,
        operation,
        Uuid::parse_str(&verification).unwrap(),
        source,
        &approval,
        verify::ProducerRoute::Greenhouse,
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE attempts SET evidence=json_set(evidence,
              '$.leads[0].sourceUrl', ?1, '$.postings[0].sourceUrl', ?1,
              '$.postings[0].observation.sourceUrl', ?1, '$.postings[0].approval', ?2)
             WHERE id=(SELECT id FROM attempts WHERE campaign=?3 ORDER BY due DESC LIMIT 1)",
            params![source, approval, campaign.to_string()],
        )
        .unwrap(),
        1
    );
    assert_eq!(
        tx.execute(
            "DELETE FROM requests WHERE id=?1",
            [verify::producer_key(operation, 0)]
        )
        .unwrap(),
        1
    );
    producer.record(&tx, operation, 0).unwrap();
    tx.commit().unwrap();
}

pub(crate) fn edit_panta_request(root: &Path, id: &Value, edit: impl FnOnce(&mut Value)) {
    let db = open(root, false).unwrap().unwrap();
    let id = id.as_str().unwrap();
    let raw: String = db
        .query_row("SELECT receipt FROM requests WHERE id=?", [id], |row| {
            row.get(0)
        })
        .unwrap();
    let mut receipt: Value = stored(&raw).unwrap();
    edit(&mut receipt);
    assert_eq!(
        db.execute(
            "UPDATE requests SET receipt=? WHERE id=?",
            params![receipt.to_string(), id]
        )
        .unwrap(),
        1
    );
}

pub(crate) fn retain_newer_observation_with_integer_id(root: &Path, campaign: Uuid, goal: Uuid) {
    retain_newer_observation(root, campaign, false);
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(
        db.execute(
            "UPDATE attempts SET evidence=json_set(evidence,'$.postings[0].id',42)
          WHERE id=(SELECT id FROM attempts WHERE campaign=? ORDER BY due DESC LIMIT 1)",
            [campaign.to_string()],
        )
        .unwrap(),
        1
    );
    let ordinary =
        serde_json::to_value(matching::shortlist::list(root, goal, now()).unwrap()).unwrap();
    assert_eq!(ordinary["eligible"], json!([]));
    assert_eq!(ordinary["otherDecisions"][0]["disposition"], "historical");
}

const GREENHOUSE_HOST: &str = "boards.greenhouse.io";
const WAREHOUSE_TITLE: &str = "Synthetic warehouse role";

struct CampaignDiscovery {
    campaign_id: Uuid,
    operation: Value,
    at: i64,
    url: String,
    title: String,
}

async fn discover_campaign(
    root: &Path,
    goal: Uuid,
    posting_id: &str,
    current: bool,
    other_posting: Option<&str>,
    title: &str,
    source_lifetime: i64,
) -> CampaignDiscovery {
    let at = now();
    let campaign_id = Uuid::new_v4();
    let host = GREENHOUSE_HOST;
    let url = format!("https://{host}/synthetic/jobs/{posting_id}");
    let planned = review(
        root,
        Review {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id,
            expected_revision: 0,
            goal_id: goal,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "warehouse".into(),
            allowed_domains: vec![host.into()],
            max_candidates: 2,
            interval_minutes: 15,
            max_runs: 1,
            expires_at: if current {
                at + source_lifetime
            } else {
                at - 1
            },
            matching: current.then(|| serde_json::from_value(matching(title)).unwrap()),
            source_policy: None,
            search_budget: None,
        },
        at - 60,
        |_, _| Ok(()),
    )
    .unwrap();
    authorize(
        root,
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id,
            expected_revision: 0,
            review_digest: planned["reviewDigest"].as_str().unwrap().into(),
        },
        at - 60,
        |_, _| Ok(()),
    )
    .unwrap();
    let attempt = run_due(
        root,
        RunDue { version: 1 },
        worker::Mode::Manual,
        || at - 60,
        |_, _| Ok(()),
        |_| async {
            use provider_connections::discovery_diagnostics as diagnostics;
            DiscoveryResult::Completed {
                leads: std::iter::once(url.clone())
                    .chain(other_posting.map(|id| format!("https://{host}/synthetic/jobs/{id}")))
                    .map(|source_url| Lead {
                        source_url,
                        title: title.into(),
                    })
                    .collect(),
                model: "synthetic-model".into(),
                usage: Some(provider_connections::discovery::ObservedUsage {
                    input_tokens: 7,
                    output_tokens: 3,
                    total_tokens: 10,
                }),
                diagnostic: ResponseDiagnostic {
                    provider_status: diagnostics::ProviderStatus::Completed,
                    envelope_state: Some(diagnostics::EnvelopeState::Consistent),
                    model_relation: diagnostics::ModelRelation::Exact,
                    counts: diagnostics::Counts {
                        web_calls: 1,
                        web_completed: 1,
                        ..diagnostics::Counts::default()
                    },
                    ..ResponseDiagnostic::default()
                },
            }
        },
    )
    .await
    .unwrap();
    CampaignDiscovery {
        campaign_id,
        operation: attempt["operationId"].clone(),
        at,
        url,
        title: title.into(),
    }
}

async fn leave_admitted_verification<F>(read: impl FnOnce(tokio::sync::oneshot::Sender<()>) -> F)
where
    F: std::future::Future<Output = Result<Value>>,
{
    let (entered, ready) = tokio::sync::oneshot::channel();
    tokio::select! {
        result = read(entered) => panic!("read settled before its native reservation: {result:?}"),
        result = ready => result.expect("native reservation reached its reader"),
    }
}

pub(crate) async fn leave_campaign_verification_pending(root: &Path, goal: Uuid, posting_id: &str) {
    let discovery = discover_campaign(
        root,
        goal,
        posting_id,
        true,
        None,
        WAREHOUSE_TITLE,
        DEFAULT_SOURCE_LIFETIME,
    )
    .await;
    let input = serde_json::from_value(json!({
        "version":1,"campaignId":discovery.campaign_id,"operationId":discovery.operation,
        "sourceUrl":discovery.url,"allowedHosts":[GREENHOUSE_HOST,"boards-api.greenhouse.io"]
    }))
    .unwrap();
    leave_admitted_verification(|entered| {
        verify::execute(
            root,
            input,
            || discovery.at - 59,
            move |_| async move {
                entered.send(()).unwrap();
                std::future::pending().await
            },
        )
    })
    .await;
}

async fn verify_campaign_posting(
    root: &Path,
    discovery: &CampaignDiscovery,
    posting_id: &str,
    url: &str,
    current: bool,
    observed_at: i64,
) -> Value {
    verify_campaign_posting_with_employer(
        root,
        discovery,
        posting_id,
        url,
        current,
        observed_at,
        None,
    )
    .await
}

async fn verify_campaign_posting_with_employer(
    root: &Path,
    discovery: &CampaignDiscovery,
    posting_id: &str,
    url: &str,
    current: bool,
    observed_at: i64,
    employer: Option<&str>,
) -> Value {
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
    let host = GREENHOUSE_HOST;
    let verified = verify::execute(
        root,
        serde_json::from_value(json!({
            "version":1,"campaignId":discovery.campaign_id,"operationId":discovery.operation,"sourceUrl":url,
            "allowedHosts":[host,"boards-api.greenhouse.io"]
        }))
        .unwrap(),
        || observed_at,
        |_| async {
            verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(
                PostingObservation {
                    source_url: url.into(),
                    api_url: format!(
                        "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{posting_id}"
                    ),
                    tenant: "synthetic".into(),
                    posting_id: posting_id.into(),
                    title: discovery.title.clone(),
                    company_name: employer.map(str::to_owned),
                    location: None,
                    content: if current {
                        "<h2>Requirements</h2><p>No requirements.</p><h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>".into()
                    } else {
                        "<h2>Requirements</h2><p>No requirements.</p>".into()
                    },
                    response_sha256: "d".repeat(64),
                    contact_hints: Vec::new(),
                    reported_posting_url: None,
                },
            )))
        },
    )
    .await
    .unwrap();
    assert_eq!(verified["status"], "verified");
    verified
}

pub(crate) async fn retain_campaign_competitor_pair(
    root: &Path,
    goal: Uuid,
    observed_at: i64,
    copy_foreign_producer: bool,
    edit: impl FnOnce(&mut Value, &Value),
) {
    let discovery = discover_campaign(
        root,
        goal,
        "42",
        true,
        Some("43"),
        WAREHOUSE_TITLE,
        DEFAULT_SOURCE_LIFETIME,
    )
    .await;
    let same =
        verify_campaign_posting(root, &discovery, "42", &discovery.url, true, observed_at).await;
    let foreign_url = format!("https://{GREENHOUSE_HOST}/synthetic/jobs/43");
    let foreign =
        verify_campaign_posting(root, &discovery, "43", &foreign_url, true, observed_at).await;
    assert_ne!(same["verificationId"], foreign["verificationId"]);
    let mut db = open(root, false).unwrap().unwrap();
    let attempt = discovery.operation.as_str().unwrap();
    let raw: String = db
        .query_row(
            "SELECT evidence FROM attempts WHERE id=?1",
            [attempt],
            |row| row.get(0),
        )
        .unwrap();
    let mut evidence: Value = stored(&raw).unwrap();
    let receipts = evidence["postings"].as_array_mut().unwrap();
    assert_eq!(receipts.len(), 2);
    let [same_row, foreign_row] = receipts.as_mut_slice() else {
        unreachable!()
    };
    assert_eq!(same_row["id"], same["verificationId"]);
    assert_eq!(foreign_row["id"], foreign["verificationId"]);
    edit(same_row, foreign_row);
    let tx = db.transaction().unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE attempts SET evidence=?1 WHERE id=?2",
            params![evidence.to_string(), attempt]
        )
        .unwrap(),
        1
    );
    if copy_foreign_producer {
        let operation = Uuid::parse_str(attempt).unwrap();
        assert_eq!(tx.execute(
            "UPDATE requests SET (digest,receipt)=(SELECT digest,receipt FROM requests WHERE id=?2) WHERE id=?1",
            params![verify::producer_key(operation,0),verify::producer_key(operation,1)],
        ).unwrap(), 1);
    }
    tx.commit().unwrap();
}

async fn campaign_adoption(
    root: &Path,
    goal: Uuid,
    posting_id: &str,
    current: bool,
    title: &str,
    source_lifetime: i64,
    employer: Option<&str>,
) -> Adoption {
    let discovery = discover_campaign(
        root,
        goal,
        posting_id,
        current,
        None,
        title,
        source_lifetime,
    )
    .await;
    let verified = verify_campaign_posting_with_employer(
        root,
        &discovery,
        posting_id,
        &discovery.url,
        current,
        discovery.at - 59,
        employer,
    )
    .await;
    let CampaignDiscovery {
        campaign_id,
        operation,
        at,
        ..
    } = discovery;
    if current {
        let assessment = Uuid::new_v4();
        let evaluated = local(
            root,
            Command::Assess,
            json!({
                "version":1,"campaignId":campaign_id,"requestId":assessment,"expectedRevision":1,
                "operationId":operation,"verificationId":verified["verificationId"]
            }),
        )
        .await;
        assert_eq!(evaluated["assessment"]["status"], "eligible");
        let adopted = local(
            root,
            Command::AdoptVacancy,
            json!({
                "version":1,"campaignId":campaign_id,"assessmentId":assessment
            }),
        )
        .await;
        assert_eq!(adopted["status"], "adopted");
        return Adoption {
            scope: Scope::Campaign(campaign_id),
            #[cfg(target_os = "linux")]
            source_created_at: at,
            assessment,
            selection: serde_json::from_value(adopted["selection"].clone()).unwrap(),
        };
    }
    let reviewed = local(root, Command::Review, json!({"version":1,"requestId":Uuid::new_v4(),"assessmentOnly":{
        "goalId":goal,"campaignId":campaign_id,"operationId":operation,"sourceRevision":1,
        "verificationId":verified["verificationId"],"matching":matching(title),"expiresAt":at+600
    }})).await;
    let assessment = Uuid::new_v4();
    let evaluated = local(
        root,
        Command::Authorize,
        json!({"version":1,"requestId":assessment,"assessmentOnly":{
            "goalId":goal,"reviewId":reviewed["reviewId"],"reviewDigest":reviewed["reviewDigest"]
        }}),
    )
    .await;
    assert_eq!(evaluated["assessment"]["status"], "eligible");
    let approval = local(
        root,
        Command::Review,
        json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
            "goalId":goal,"campaignId":campaign_id,"assessmentId":assessment,"expiresAt":at+600
        }}),
    )
    .await;
    let adopted = local(
        root,
        Command::Authorize,
        json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
            "goalId":goal,"reviewId":approval["reviewId"],"reviewDigest":approval["reviewDigest"]
        }}),
    )
    .await;
    assert_eq!(adopted["status"], "adopted");
    Adoption {
        scope: Scope::Campaign(campaign_id),
        #[cfg(target_os = "linux")]
        source_created_at: at,
        assessment,
        selection: serde_json::from_value(adopted["selection"].clone()).unwrap(),
    }
}

const PANTA_FIXTURE_POSTING: &str =
    "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa";

fn panta_listing(url: &str) -> (crate::vacancies::Lead, String) {
    let title = "Synthetic warehouse role";
    let mut hash = Sha256::new();
    for part in ["posting", "p1", "s1", url] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    let source_key = format!("{:x}", hash.finalize());
    let lead = serde_json::from_value(json!({"listingId":"synthetic","title":title,"employer":null,
        "locationClass":"unknown","locationText":null,"employmentType":null,"jobUrl":null,"jobOpenKey":null,
        "activeInIndex":null,"matchedLocation":null,"countries":[],"sources":[{"postingId":"p1","sourceId":"s1",
        "sourceName":"Synthetic source","sourceKind":null,"sourceUrl":url,"openKey":source_key,"linkStatus":"https",
        "availability":"unknown","freshness":null,"observedOpenAt":null,"verifiedOpenAt":null,"lastSeenAt":null,
        "publishedAt":null,"active":null,"sourceEnabled":true}]})).unwrap();
    (lead, source_key)
}

pub(crate) fn saved_panta_anchor(root: &Path, goal: Uuid) -> panta_source::Anchor {
    let (lead, key) = panta_listing(PANTA_FIXTURE_POSTING);
    let saved = crate::vacancy_store::VacancyStore::new(root)
        .observe(
            &goal.to_string(),
            &lead,
            time::OffsetDateTime::now_utc(),
            true,
        )
        .unwrap()
        .unwrap();
    panta_source::resolve(
        root,
        panta_source::Reference {
            goal_id: goal,
            pending_id: None,
            vacancy_id: Some(saved.vacancy_id),
            source_key: key,
        },
    )
    .unwrap()
}

pub(crate) async fn new_panta_context(root: &Path, goal: Uuid, expires: i64) -> Uuid {
    let context = Uuid::new_v4();
    let title = "Synthetic warehouse role";
    let context_review = local(
        root,
        Command::ReviewLocalContext,
        json!({
            "version":1,"requestId":Uuid::new_v4(),"goalId":goal,"contextId":context,
            "expectedRevision":0,"expiresAt":expires,"matching":matching(title)
        }),
    )
    .await;
    local(root, Command::AuthorizeLocalContext, json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
        "contextId":context,"expectedRevision":0,"reviewId":context_review["reviewId"],"reviewDigest":context_review["reviewDigest"]
    })).await;
    context
}

const PANTA_CONTENT: &str = "<h2>Requirements</h2><p>No requirements.</p>";

pub(crate) async fn retained_panta(root: &Path, goal: Uuid) -> Adoption {
    retained_panta_with_content(root, goal, PANTA_CONTENT).await
}

pub(crate) async fn retained_panta_with_content(
    root: &Path,
    goal: Uuid,
    content: &str,
) -> Adoption {
    retained_panta_for_posting_with_content(root, goal, PANTA_FIXTURE_POSTING, content).await
}

pub(crate) async fn retained_panta_for_posting(root: &Path, goal: Uuid, posting: &str) -> Adoption {
    retained_panta_for_posting_with_content(root, goal, posting, PANTA_CONTENT).await
}

async fn retained_panta_for_posting_with_content(
    root: &Path,
    goal: Uuid,
    posting: &str,
    content: &str,
) -> Adoption {
    retained_panta_with_lifetime(root, goal, posting, content, DEFAULT_SOURCE_LIFETIME, None).await
}

pub(crate) async fn panta_with_letter_employer(
    root: &Path,
    goal: Uuid,
    employer: &str,
) -> Adoption {
    retained_panta_with_lifetime(
        root,
        goal,
        PANTA_FIXTURE_POSTING,
        PANTA_CONTENT,
        DEFAULT_SOURCE_LIFETIME,
        Some(employer),
    )
    .await
}

async fn retained_panta_with_lifetime(
    root: &Path,
    goal: Uuid,
    posting: &str,
    content: &str,
    source_lifetime: i64,
    employer: Option<&str>,
) -> Adoption {
    let at = now();
    let expires = at + source_lifetime;
    let context = new_panta_context(root, goal, expires).await;
    let read = prepare_panta_verification_for_posting(root, goal, context, posting).await;
    let operation = read["operationId"].clone();
    let verification = read["requestId"].clone();
    let verified =
        persist_panta_verification_with_employer(root, &read, &"a".repeat(64), content, employer)
            .await
            .unwrap();
    assert_eq!(verified["status"], "verified");
    let review_id = Uuid::new_v4();
    let reviewed = local(
        root,
        Command::ReviewPantaAssessment,
        json!({"version":1,"requestId":review_id,"goalId":goal,
        "operationId":operation,"verificationId":verification,"expiresAt":expires}),
    )
    .await;
    let assessment = Uuid::new_v4();
    let assessed = local(
        root,
        Command::AuthorizePantaAssessment,
        json!({"version":1,"requestId":assessment,"goalId":goal,
        "reviewId":review_id,"reviewDigest":reviewed["reviewDigest"]}),
    )
    .await;
    assert_eq!(assessed["assessment"]["status"], "eligible");
    let approval_id = Uuid::new_v4();
    let approval = local(
        root,
        Command::ReviewPantaAdoption,
        json!({"version":1,"requestId":approval_id,"goalId":goal,
        "assessmentId":assessment,"expiresAt":expires}),
    )
    .await;
    let adopted = local(
        root,
        Command::AdoptPanta,
        json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
        "reviewId":approval_id,"reviewDigest":approval["reviewDigest"]}),
    )
    .await;
    assert_eq!(adopted["status"], "adopted");
    Adoption {
        scope: Scope::Panta { goal, context },
        #[cfg(target_os = "linux")]
        source_created_at: at,
        assessment,
        selection: serde_json::from_value(adopted["selection"].clone()).unwrap(),
    }
}

pub(crate) async fn prepare_panta_verification(root: &Path, goal: Uuid, context: Uuid) -> Value {
    prepare_panta_verification_for_posting(root, goal, context, PANTA_FIXTURE_POSTING).await
}

pub(crate) async fn prepare_panta_verification_for_posting(
    root: &Path,
    goal: Uuid,
    context: Uuid,
    posting: &str,
) -> Value {
    let expires = now() + 600;
    let occurrence = Uuid::new_v4().to_string();
    let (lead, source_key) = panta_listing(&format!("{posting}?ref={occurrence}"));
    let pending = crate::pending_source_store::keep(
        root,
        &goal.to_string(),
        &occurrence,
        &occurrence,
        lead,
        vec!["workplace".into()],
        time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap(),
    )
    .unwrap();
    let intake_id = Uuid::new_v4();
    let intake = local(root, Command::ReviewPantaIntake, json!({"version":1,"requestId":intake_id,"goalId":goal,
        "scope":{"kind":"local","contextId":context,"expectedRevision":1},
        "source":{"goalId":goal,"pendingId":pending.id,"sourceKey":source_key},"expiresAt":expires
    })).await;
    let operation = Uuid::new_v4();
    local(
        root,
        Command::AuthorizePantaIntake,
        json!({"version":1,"requestId":operation,"goalId":goal,
        "reviewId":intake_id,"reviewDigest":intake["reviewDigest"]}),
    )
    .await;
    let official = local(
        root,
        Command::ReviewPantaOfficial,
        json!({"version":1,"goalId":goal,"operationId":operation}),
    )
    .await;
    let verification = Uuid::new_v4();
    json!({"version":1,"requestId":verification,"goalId":goal,"operationId":operation,"reviewDigest":official["reviewDigest"]})
}

pub(crate) async fn leave_panta_verification_pending(root: &Path, read: &Value) {
    let input = read.to_string();
    leave_admitted_verification(|entered| {
        execute_with_reader(
            root,
            Command::ReadPantaOfficial,
            input.as_bytes(),
            |_| async { panic!("unexpected discovery") },
            move |_| async move {
                entered.send(()).unwrap();
                std::future::pending().await
            },
        )
    })
    .await;
}

pub(crate) async fn persist_panta_verification(
    root: &Path,
    read: &Value,
    response_sha256: &str,
) -> Result<Value> {
    persist_panta_verification_with_content(root, read, response_sha256, PANTA_CONTENT).await
}

pub(crate) async fn persist_panta_verification_with_content(
    root: &Path,
    read: &Value,
    response_sha256: &str,
    content: &str,
) -> Result<Value> {
    persist_panta_verification_with_employer(root, read, response_sha256, content, None).await
}

async fn persist_panta_verification_with_employer(
    root: &Path,
    read: &Value,
    response_sha256: &str,
    content: &str,
    employer: Option<&str>,
) -> Result<Value> {
    execute_with_reader(
        root,
        Command::ReadPantaOfficial,
        read.to_string().as_bytes(),
        |_| async { panic!("unexpected discovery") },
        |route| async move {
            crate::campaign_materials::draft_order::tests::pause_at(
                root,
                "panta-publication-admitted",
            );
            let verify::RouteRequest::OfficialApi(target) = route else {
                panic!("unexpected reader");
            };
            verify::RouteOutcome::OfficialApi(provider_connections::ats_posting::Outcome::Verified(
                Box::new(provider_connections::ats_posting::Posting {
                    target,
                    title: "Synthetic warehouse role".into(),
                    organization: employer.map(str::to_owned),
                    location: None,
                    content: content.into(),
                    response_sha256: response_sha256.to_string(),
                    apply_url: None,
                }),
            ))
        },
    )
    .await
}

pub(crate) fn malform_panta_verification(root: &Path, verification: &Value) {
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(db.execute(
        "UPDATE requests SET receipt=json_set(receipt,'$.observation.contentSha256','invalid') WHERE id=?",
        [verification.as_str().unwrap()],
    ).unwrap(), 1);
}

#[cfg(target_os = "linux")]
pub(crate) async fn published_original(root: &Path, goal: Uuid, panta: bool) -> Adoption {
    // The published qualification has a fixed 74-minute outer limit.
    const PUBLISHED_SOURCE_LIFETIME: i64 = 4_500;
    if panta {
        retained_panta_with_lifetime(
            root,
            goal,
            PANTA_FIXTURE_POSTING,
            PANTA_CONTENT,
            PUBLISHED_SOURCE_LIFETIME,
            None,
        )
        .await
    } else {
        campaign_adoption(
            root,
            goal,
            "42",
            true,
            WAREHOUSE_TITLE,
            PUBLISHED_SOURCE_LIFETIME,
            None,
        )
        .await
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn published_original_source_covers_the_visit_and_expires_at_its_original_boundary() {
    check_original_source_lifetimes(true, 4_440, 4_500).await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn ordinary_original_source_keeps_its_ten_minute_expiration() {
    check_original_source_lifetimes(false, 599, 600).await;
}

#[cfg(target_os = "linux")]
async fn check_original_source_lifetimes(published: bool, accepted: i64, expired: i64) {
    for panta in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic warehouse goal".into(),
                aim: None,
            })
            .unwrap();
        let adoption = if published {
            published_original(root, goal, panta).await
        } else if panta {
            retained_panta(root, goal).await
        } else {
            current_campaign(root, goal, "42").await
        };
        let (mut db, witness) =
            crate::career_document_db::open_initialized_read(root, FILE).unwrap();
        let tx = db.transaction().unwrap();
        validate_campaign_store(&tx).unwrap();
        let original_evidence = |offset| {
            let at = adoption.source_created_at + offset;
            match adoption.scope {
                Scope::Campaign(id) => {
                    matching::draft_evidence(root, &tx, id, adoption.assessment, at)
                }
                Scope::Panta { goal, context } => panta_assessment::draft_evidence(
                    root,
                    &tx,
                    goal,
                    context,
                    adoption.assessment,
                    at,
                ),
            }
        };
        let evidence = original_evidence(accepted).unwrap_or_else(|error| {
            panic!("original draft evidence refused: published={published} panta={panta} error={error:?}")
        });
        let choices = crate::assessment_store::choices(
            root,
            crate::vacancies::GetInput {
                goal_id: goal.to_string(),
                vacancy_id: adoption.selection.vacancy_id.clone(),
            },
        )
        .unwrap();
        let [choice] = choices.as_slice() else {
            panic!("expected exactly the original adopted choice");
        };
        assert_eq!(choice.selection, adoption.selection);
        if panta {
            assert_eq!(evidence.adopted_selection.as_ref(), Some(&choice.selection));
        } else {
            assert!(evidence.adopted_selection.is_none());
        }
        let eligible = (evidence.certify)(&evidence.observation, &[]).unwrap();
        assert_eq!(eligible.goal_id, goal);
        assert_eq!(eligible.assessment_id, adoption.assessment);
        // A campaign result outlives the plan's permission to search; a
        // separately approved Panta selection keeps its own expiry.
        if panta {
            assert_eq!(evidence.expires_at, adoption.source_created_at + expired);
            assert!(matches!(
                original_evidence(expired),
                Err(Error::StaleRevision)
            ));
        } else {
            assert_eq!(evidence.expires_at, i64::MAX);
            assert!(original_evidence(expired).is_ok());
        }
        crate::career_document_db::check_read_snapshot(&witness, root, FILE).unwrap();
    }
}
