use super::*;
use provider_connections::greenhouse::{PostingObservation, VerifyOutcome, VerifyRequest};

const API_HOST: &str = "boards-api.greenhouse.io";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    version: u8,
    campaign_id: Uuid,
    operation_id: Uuid,
    source_url: String,
    allowed_hosts: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Pending,
    Verified,
    Unsupported,
    Refused,
    Unavailable,
    InvalidResponse,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Posting {
    api_url: String,
    tenant: String,
    posting_id: String,
    title: String,
    company_name: Option<String>,
    location: Option<String>,
    response_sha256: String,
    content_sha256: String,
    observed_at: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    id: Uuid,
    approval: String,
    source_url: String,
    state: State,
    posting: Option<Posting>,
}

impl Receipt {
    pub(super) fn view(&self) -> Value {
        let state = match self.state {
            State::Pending => json!("uncertain"),
            result => json!(result),
        };
        json!({"verificationId":self.id,"sourceUrl":self.source_url,"status":state,"posting":self.posting})
    }
}

fn approved(input: &Input) -> Result<Option<VerifyRequest>> {
    ids(input.version, &[input.campaign_id, input.operation_id])?;
    if input.source_url.len() > 2048 || input.source_url.chars().any(char::is_control) {
        return Err(Error::InvalidRequest);
    }
    let source = reqwest::Url::parse(&input.source_url).map_err(|_| Error::InvalidRequest)?;
    let host = source.host_str().ok_or(Error::InvalidRequest)?;
    if !matches!(host, "boards.greenhouse.io" | "job-boards.greenhouse.io") {
        return Ok(None);
    }
    if source.scheme() != "https"
        || !source.username().is_empty()
        || source.password().is_some()
        || source.port().is_some()
        || input.allowed_hosts.len() != 2
        || !input.allowed_hosts.iter().any(|name| name == host)
        || !input.allowed_hosts.iter().any(|name| name == API_HOST)
    {
        return Err(Error::InvalidRequest);
    }
    Ok(Some(VerifyRequest {
        source_url: input.source_url.clone(),
        allowed_hosts: vec![host.to_owned(), API_HOST.to_owned()],
    }))
}

fn evidence(tx: &Transaction<'_>, input: &Input) -> Result<Evidence> {
    let saved: Option<String> = tx
        .query_row(
            "SELECT evidence FROM attempts WHERE campaign=?1 AND id=?2 AND status='completed'",
            params![
                input.campaign_id.to_string(),
                input.operation_id.to_string()
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    let saved = stored::<Evidence>(&saved.ok_or(Error::ReviewUnavailable)?)?;
    if saved.prior_response_rejection().is_some()
        || !saved
            .leads
            .iter()
            .any(|item| item.source_url == input.source_url)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

fn update(tx: Transaction<'_>, input: &Input, saved: &Evidence) -> Result<()> {
    if tx
        .execute(
            "UPDATE attempts SET evidence=?2 WHERE id=?1 AND status='completed'",
            params![input.operation_id.to_string(), wire(saved)?],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::StoreUnavailable);
    }
    tx.commit().map_err(database_error)
}

fn view(input: &Input, receipt: &Receipt) -> Value {
    let mut reply = receipt.view();
    reply["version"] = json!(1);
    reply["campaignId"] = json!(input.campaign_id);
    reply["operationId"] = json!(input.operation_id);
    reply
}

fn posting(source_url: &str, observation: PostingObservation, at: i64) -> Option<Posting> {
    if observation.source_url != source_url
        || observation.response_sha256.len() != 64
        || !observation
            .response_sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    Some(Posting {
        api_url: observation.api_url,
        tenant: observation.tenant,
        posting_id: observation.posting_id,
        title: observation.title,
        company_name: observation.company_name,
        location: observation.location,
        response_sha256: observation.response_sha256,
        content_sha256: format!("{:x}", Sha256::digest(observation.content.as_bytes())),
        observed_at: at,
    })
}

pub(super) async fn execute<F>(
    root: &Path,
    input: Input,
    clock: impl Fn() -> i64,
    verify: impl FnOnce(VerifyRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = VerifyOutcome>,
{
    let request = approved(&input)?;
    let Some(mut db) = open(root, false)? else {
        return Err(Error::ReviewUnavailable);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let mut saved = evidence(&tx, &input)?;
    let Some(request) = request else {
        return Ok(
            json!({"version":1,"status":"unsupported","campaignId":input.campaign_id,
            "operationId":input.operation_id,"sourceUrl":input.source_url}),
        );
    };
    let approval = digest(&(&request.source_url, &request.allowed_hosts))?;
    if let Some(prior) = saved
        .postings
        .iter()
        .find(|row| row.source_url == input.source_url)
    {
        if prior.approval != approval {
            return Err(Error::RequestConflict);
        }
        return Ok(view(&input, prior));
    }
    let id = Uuid::new_v4();
    saved.postings.push(Receipt {
        id,
        approval,
        source_url: input.source_url.clone(),
        state: State::Pending,
        posting: None,
    });
    update(tx, &input, &saved)?;

    let (state, posting) = match verify(request).await {
        VerifyOutcome::Verified(value) => match posting(&input.source_url, *value, clock()) {
            Some(posting) => (State::Verified, Some(posting)),
            None => (State::InvalidResponse, None),
        },
        VerifyOutcome::Unsupported => (State::Unsupported, None),
        VerifyOutcome::Refused => (State::Refused, None),
        VerifyOutcome::Unavailable => (State::Unavailable, None),
        VerifyOutcome::InvalidResponse => (State::InvalidResponse, None),
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let mut saved = evidence(&tx, &input)?;
    let row = saved
        .postings
        .iter_mut()
        .find(|row| row.id == id && row.state == State::Pending)
        .ok_or(Error::StoreUnavailable)?;
    row.state = state;
    row.posting = posting;
    let reply = view(&input, row);
    update(tx, &input, &saved)?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::ready};

    #[test]
    fn previously_stored_but_unqualified_leads_cannot_start_a_source_read() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let source = "https://boards.greenhouse.io/example/jobs/42";
            let plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: Vec::new(),
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                search_budget: None,
            };

            for (diagnostic, reason) in [
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        incomplete_reason: IncompleteReason::MaxOutputTokens,
                        ..ResponseDiagnostic::default()
                    }),
                    "response_envelope",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        provider_error_present: true,
                        ..ResponseDiagnostic::default()
                    }),
                    "response_envelope",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        counts: provider_connections::discovery_diagnostics::Counts {
                            malformed_urls: 1,
                            ..Default::default()
                        },
                        ..ResponseDiagnostic::default()
                    }),
                    "citation",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        ..ResponseDiagnostic::default()
                    }),
                    "envelope_unverified",
                ),
                (None, "envelope_unverified"),
            ] {
                let campaign = Uuid::new_v4();
                let operation = Uuid::new_v4();
                let verification = Uuid::new_v4();
                let response_digest = "d".repeat(64);
                let mut archived = json!(Evidence {
                    leads: vec![Lead {
                        source_url: source.into(),
                        title: "Fixture lead".into(),
                    }],
                    discovery_diagnostic: diagnostic,
                    postings: vec![Receipt {
                        id: verification,
                        approval: "c".repeat(64),
                        source_url: source.into(),
                        state: State::Verified,
                        posting: Some(Posting {
                            api_url: format!("https://{API_HOST}/v1/boards/example/jobs/42"),
                            tenant: "example".into(),
                            posting_id: "42".into(),
                            title: "Fixture posting".into(),
                            company_name: None,
                            location: None,
                            response_sha256: response_digest.clone(),
                            content_sha256: "e".repeat(64),
                            observed_at: 11,
                        }),
                    }],
                    ..Evidence::default()
                });
                if let Some(record) = archived["discoveryDiagnostic"].as_object_mut() {
                    record.remove("envelopeState");
                }
                let original = archived.to_string();
                {
                    let db = open(root, true).unwrap().unwrap();
                    db.execute(
                        "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
                        params![campaign.to_string(), wire(&plan).unwrap()],
                    )
                    .unwrap();
                    db.execute(
                        "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
                        params![operation.to_string(), campaign.to_string(), original],
                    )
                    .unwrap();
                }

                let stored = status(
                    root,
                    Status {
                        version: 1,
                        campaign_id: Some(campaign),
                        ..Status::default()
                    },
                    12,
                )
                .unwrap();
                let view = &stored["campaigns"][0]["attempts"][0];
                assert_eq!(view["status"], "completed");
                assert_eq!(view["leadRejection"], reason);
                assert_eq!(view["leads"], json!([]));
                assert_eq!(view["postings"], json!([]));
                let history = view["historicalPostings"].as_array().unwrap();
                assert_eq!(history.len(), 1);
                assert_eq!(history[0]["verificationId"], verification.to_string());
                assert_eq!(history[0]["status"], "verified");
                assert_eq!(history[0]["posting"]["postingId"], "42");
                assert_eq!(history[0]["posting"]["responseSha256"], response_digest);

                let result = execute(
                    root,
                    Input {
                        version: 1,
                        campaign_id: campaign,
                        operation_id: operation,
                        source_url: source.into(),
                        allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
                    },
                    || 12,
                    |_| -> std::future::Ready<VerifyOutcome> {
                        panic!("an unqualified lead must not enter the connector")
                    },
                )
                .await;
                assert_eq!(result, Err(Error::ReviewUnavailable));
                let db = open(root, false).unwrap().unwrap();
                let evidence: String = db
                    .query_row(
                        "SELECT evidence FROM attempts WHERE id=?1",
                        [operation.to_string()],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(evidence, original);
            }
        });
    }

    #[test]
    fn partial_response_keeps_the_original_budget_and_only_authorizes_the_saved_candidate() {
        use provider_connections::discovery_diagnostics::{
            Counts, FinalMessagePhase, ModelRelation, PartialValidation,
        };
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let campaign = Uuid::new_v4();
            let source = "https://boards.greenhouse.io/example/jobs/42";
            let mut plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: vec!["boards.greenhouse.io".into()],
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                search_budget: Some(SearchBudget {
                    max_web_calls: 4,
                    max_output_tokens: 4096,
                }),
            };
            {
                let db = open(root, true).unwrap().unwrap();
                db.execute(
                    "INSERT INTO campaigns VALUES(?1,1,?2,10,0)",
                    params![campaign.to_string(), wire(&plan).unwrap()],
                )
                .unwrap();
            }
            let work = claim(root, 10).unwrap().unwrap();
            let operation = work.id;
            let reason = PartialReason::UnfinishedSearchItems;
            let result = finish(
                root,
                work,
                DiscoveryResult::Partial {
                    leads: vec![Lead {
                        source_url: source.into(),
                        title: "Fixture lead".into(),
                    }],
                    model: "fixture-model".into(),
                    usage: None,
                    reason,
                    diagnostic: ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        envelope_state: Some(EnvelopeState::Consistent),
                        model_relation: ModelRelation::Exact,
                        partial_reason: Some(reason),
                        partial_validation: Some(PartialValidation {
                            phase: FinalMessagePhase::FinalAnswer,
                            commentary_messages: 1,
                            output_text: 1,
                            citations: 1,
                            outside_scope: 0,
                        }),
                        counts: Counts {
                            web_calls: 5,
                            web_completed: 4,
                            web_completed_search: 4,
                            web_action_search: 5,
                            web_searching: 1,
                            web_incomplete: 1,
                            assistant_messages: 2,
                            message_completed: 2,
                            output_text: 2,
                            citation: 2,
                            offset_scalar_valid: 2,
                            malformed_urls: 1,
                            ..Counts::default()
                        },
                        ..ResponseDiagnostic::default()
                    },
                },
            )
            .unwrap();
            assert_eq!(result["status"], "partial");
            assert!(result["leadRejection"].is_null());
            assert_eq!(result["discoveryDiagnostic"]["counts"]["malformedUrls"], 1);
            assert_eq!(result["partialReason"], "unfinished_search_items");
            assert_eq!(result["admittedSearchBudget"]["maxWebCalls"], 4);

            plan.search_budget = None;
            {
                let db = open(root, false).unwrap().unwrap();
                db.execute(
                    "UPDATE campaigns SET revision=2,plan=?2 WHERE id=?1",
                    params![campaign.to_string(), wire(&plan).unwrap()],
                )
                .unwrap();
            }
            let view = status(
                root,
                Status {
                    version: 1,
                    campaign_id: Some(campaign),
                    ..Status::default()
                },
                11,
            )
            .unwrap();
            assert_eq!(view["campaigns"][0]["used"], 1);
            let saved = &view["campaigns"][0]["attempts"][0];
            for key in [
                "status",
                "operationId",
                "leads",
                "partialReason",
                "admittedSearchBudget",
                "discoveryDiagnostic",
            ] {
                assert_eq!(saved[key], result[key], "{key}");
            }
            let request = |url: &str| Input {
                version: 1,
                campaign_id: campaign,
                operation_id: operation,
                source_url: url.into(),
                allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
            };
            assert_eq!(
                execute(
                    root,
                    request("https://boards.greenhouse.io/example/jobs/43"),
                    || 12,
                    |_| -> std::future::Ready<VerifyOutcome> {
                        panic!("foreign candidate dispatched")
                    }
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
            let reads = Cell::new(0);
            let verified = execute(
                root,
                request(source),
                || 12,
                |bound| {
                    assert_eq!(bound.source_url, source);
                    reads.set(reads.get() + 1);
                    ready(VerifyOutcome::Refused)
                },
            )
            .await
            .unwrap();
            assert_eq!(verified["status"], "refused");
            assert_eq!(
                execute(
                    root,
                    request(source),
                    || 13,
                    |_| -> std::future::Ready<VerifyOutcome> { panic!("replayed source read") }
                )
                .await
                .unwrap(),
                verified
            );
            assert_eq!(reads.get(), 1);
        });
    }

    #[test]
    fn only_a_saved_exact_citation_can_receive_one_read_receipt() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let campaign = Uuid::new_v4();
            let operation = Uuid::new_v4();
            let source = "https://boards.greenhouse.io/example/jobs/42";
            let plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: Vec::new(),
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                search_budget: None,
            };
            let db = open(root, true).unwrap().unwrap();
            db.execute(
                "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
                params![campaign.to_string(), wire(&plan).unwrap()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
                params![
                    operation.to_string(),
                    campaign.to_string(),
                    wire(&Evidence {
                        leads: vec![Lead {
                            source_url: source.into(),
                            title: "Fixture lead".into()
                        }],
                        discovery_diagnostic: Some(ResponseDiagnostic {
                            provider_status: ProviderStatus::Completed,
                            envelope_state: Some(EnvelopeState::Consistent),
                            ..ResponseDiagnostic::default()
                        }),
                        ..Evidence::default()
                    })
                    .unwrap()
                ],
            )
            .unwrap();
            drop(db);
            let request = |url: &str| Input {
                version: 1,
                campaign_id: campaign,
                operation_id: operation,
                source_url: url.into(),
                allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
            };
            assert_eq!(
                execute(
                    root,
                    request("https://boards.greenhouse.io/example/jobs/41"),
                    || 11,
                    |_| -> std::future::Ready<VerifyOutcome> { panic!("foreign source read") }
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
            let reads = Cell::new(0);
            let first = execute(
                root,
                request(source),
                || 11,
                |wanted| {
                    assert_eq!(wanted.source_url, source);
                    reads.set(reads.get() + 1);
                    ready(VerifyOutcome::Verified(Box::new(PostingObservation {
                        source_url: source.into(),
                        api_url: "https://boards-api.greenhouse.io/v1/boards/example/jobs/42"
                            .into(),
                        tenant: "example".into(),
                        posting_id: "42".into(),
                        title: "Fixture posting".into(),
                        company_name: None,
                        location: None,
                        content: "<b>Private raw fixture content</b>".into(),
                        response_sha256: "d".repeat(64),
                        contact_hints: Vec::new(),
                        reported_posting_url: None,
                    })))
                },
            )
            .await
            .unwrap();
            assert_eq!(first["status"], "verified");
            assert_eq!(first["posting"]["postingId"], "42");
            assert!(!first.to_string().contains("Private raw fixture content"));
            assert_eq!(
                execute(
                    root,
                    request(source),
                    || 12,
                    |_| -> std::future::Ready<VerifyOutcome> { panic!("replayed source read") }
                )
                .await
                .unwrap(),
                first
            );
            assert_eq!(reads.get(), 1);
            let stored = status(
                root,
                Status {
                    version: 1,
                    campaign_id: Some(campaign),
                    ..Status::default()
                },
                12,
            )
            .unwrap();
            assert_eq!(
                stored["campaigns"][0]["attempts"][0]["postings"][0]["verificationId"],
                first["verificationId"]
            );
            assert_eq!(
                stored["campaigns"][0]["attempts"][0]["historicalPostings"],
                json!([])
            );
        });
    }
}
