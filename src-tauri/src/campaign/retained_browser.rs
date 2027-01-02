//! One explicit, read-only Companion handoff from a retained source receipt.
use super::*;

pub mod automatic;
pub mod publication;

const KIND: &str = "retained_companion_read";
const AUTO_KIND: &str = "retained_companion_automatic_read";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    pub goal_id: Uuid,
    pub campaign_id: Uuid,
    pub operation_id: Uuid,
    pub verification_id: Uuid,
}

impl Reference {
    pub(super) fn validate(self, version: u8) -> Result<()> {
        ids(
            version,
            &[
                self.goal_id,
                self.campaign_id,
                self.operation_id,
                self.verification_id,
            ],
        )
    }

    pub(super) fn posting(self) -> SavedPosting {
        SavedPosting {
            version: 1,
            campaign_id: self.campaign_id,
            operation_id: self.operation_id,
            verification_id: self.verification_id,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewInput {
    pub version: u8,
    pub reference: Reference,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartInput {
    pub version: u8,
    pub reference: Reference,
    pub read_id: Uuid,
    pub review_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusInput {
    pub version: u8,
    pub reference: Reference,
    pub read_id: Uuid,
}

struct Target {
    cited: String,
    full: reqwest::Url,
    display: reqwest::Url,
    revision: i64,
    review_digest: String,
}

fn target(tx: &Transaction<'_>, reference: Reference) -> Result<Target> {
    let (revision, cited) =
        verify::retained_for_companion(tx, &reference.posting(), reference.goal_id)?;
    let full = reqwest::Url::parse(&cited).map_err(|_| Error::ReviewUnavailable)?;
    if full.scheme() != "https" || !matches!(full.host(), Some(url::Host::Domain(_))) {
        return Err(Error::ReviewUnavailable);
    }
    if cited.len() > 2048
        || !full.username().is_empty()
        || full.password().is_some()
        || full.port().is_some()
    {
        return Err(Error::ReviewUnavailable);
    }
    let mut display = full.clone();
    display.set_query(None);
    display.set_fragment(None);
    let review_digest = digest(&("retained-companion-review-v1", reference, revision, &cited))?;
    Ok(Target {
        cited,
        full,
        display,
        revision,
        review_digest,
    })
}

#[derive(Clone, Copy, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Uncertain,
    SelectedPage,
    PublicationCandidate,
    NeedsNavigation,
    PermissionRequired,
    WrongDocument,
    InsufficientEvidence,
    Unavailable,
    Stale,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    url: String,
    title: String,
    text: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Navigation {
    grant_id: Uuid,
    grant_revision: u32,
    dispatched: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenderedPublication {
    observed_at: i64,
    evidence_digest: String,
    url: String,
    evidence: publication::Publication,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    version: u8,
    kind: String,
    reference: Reference,
    read_id: Uuid,
    campaign_revision: i64,
    status: Outcome,
    page: Option<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    navigation: Option<Navigation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publication: Option<RenderedPublication>,
}

fn saved(tx: &Connection, read_id: Uuid) -> Result<Option<(String, Receipt)>> {
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [read_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    row.map(|(digest, json)| {
        let receipt: Receipt = serde_json::from_str(&json).map_err(|_| Error::RequestConflict)?;
        if receipt.version != 1
            || receipt.read_id != read_id
            || !matches!(
                (receipt.kind.as_str(), receipt.navigation.is_some()),
                (KIND, false) | (AUTO_KIND, true)
            )
        {
            return Err(Error::RequestConflict);
        }
        Ok((digest, receipt))
    })
    .transpose()
}

pub(super) fn prove_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<bool> {
    if kind == automatic::GRANT {
        return automatic::historical_grant(tx, id, plans).map(|grant| grant.is_some());
    }
    if !matches!(kind, KIND | AUTO_KIND) {
        return Ok(false);
    }
    let (_, receipt) = saved(tx, id)?.ok_or(Error::ReviewUnavailable)?;
    let reference = receipt.reference;
    reference.validate(receipt.version)?;
    let Some(review) = historical_review(tx, reference, receipt.campaign_revision, plans)? else {
        return Ok(false);
    };
    if let Some(nav) = receipt.navigation {
        let grant = automatic::historical_grant(tx, nav.grant_id, plans)?;
        Ok(
            grant == Some((reference, receipt.campaign_revision, Some(id)))
                && nav.grant_revision > 0
                && hash
                    == digest(&(
                        "retained-companion-automatic-read-v1",
                        reference,
                        nav.grant_id,
                        nav.grant_revision,
                        id,
                    ))?,
        )
    } else {
        Ok(hash == digest(&("retained-companion-read-v1", reference, id, &review))?)
    }
}

fn historical_review(
    tx: &Transaction<'_>,
    reference: Reference,
    revision: i64,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<Option<String>> {
    let Some(plan) = plans.get(&(reference.campaign_id, revision)) else {
        return Ok(None);
    };
    if plan.goal_id != reference.goal_id {
        return Err(Error::StoreUnavailable);
    }
    let Some(evidence) =
        verify::historical_attempt(tx, reference.campaign_id, reference.operation_id, revision)?
    else {
        return Ok(None);
    };
    let source = verify::companion_source(&evidence, reference.verification_id)?;
    digest(&("retained-companion-review-v1", reference, revision, &source)).map(Some)
}

fn previous(tx: &Connection, scope: Reference) -> Result<Option<Uuid>> {
    let found: Option<String> = tx
        .query_row(
            "SELECT id FROM (SELECT id,
             CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
          WHERE json_extract(receipt,'$.kind')=?1
          AND json_extract(receipt,'$.reference.goalId')=?2
          AND json_extract(receipt,'$.reference.campaignId')=?3
          AND json_extract(receipt,'$.reference.operationId')=?4
          AND json_extract(receipt,'$.reference.verificationId')=?5",
            params![
                KIND,
                scope.goal_id.to_string(),
                scope.campaign_id.to_string(),
                scope.operation_id.to_string(),
                scope.verification_id.to_string()
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    found
        .map(|id| Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable))
        .transpose()
}

pub fn review(root: &Path, input: ReviewInput) -> Result<Value> {
    input.reference.validate(input.version)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    if let Some(read_id) = previous(&tx, input.reference)? {
        let (_, receipt) = saved(&tx, read_id)?.ok_or(Error::StoreUnavailable)?;
        return serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable);
    }
    GoalStore::new(root)
        .get_existing_goal(&input.reference.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let target = target(&tx, input.reference)?;
    Ok(
        json!({"version":1,"status":"review","reference":input.reference,
        "campaignRevision":target.revision,"reviewDigest":target.review_digest,
        "origin":target.display.origin().ascii_serialization(),"displayUrl":target.display.as_str(),
        "selection":"exact_saved_citation"}),
    )
}

pub fn status(root: &Path, input: StatusInput) -> Result<Value> {
    input.reference.validate(input.version)?;
    ids(input.version, &[input.read_id])?;
    let found = match open(root, false)? {
        Some(db) => saved(&db, input.read_id)?,
        None => None,
    };
    match found {
        Some((_, receipt)) if receipt.reference == input.reference => {
            serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)
        }
        Some(_) => Err(Error::RequestConflict),
        None => Ok(
            json!({"version":1,"status":"not_observed","reference":input.reference,"readId":input.read_id}),
        ),
    }
}

pub enum Admission {
    Ready(Box<Lease>),
    Existing(Box<Receipt>),
}

#[derive(Clone, Copy)]
pub struct AutomaticGrant {
    pub revision: u32,
    pub expires_at: i64,
}

/// Held only by the native caller admitted to start the paired read.
pub struct Lease {
    reference: Reference,
    read_id: Uuid,
    operation_digest: String,
    target: Target,
    automatic_grant: Option<AutomaticGrant>,
}

impl Lease {
    pub fn session_id(&self) -> Uuid {
        self.read_id
    }
    pub fn goal_id(&self) -> Uuid {
        self.reference.goal_id
    }
    pub fn automatic_grant(&self) -> Option<AutomaticGrant> {
        self.automatic_grant
    }
    pub fn display_url(&self) -> &str {
        self.target.display.as_str()
    }
    pub fn selection_digest(&self) -> String {
        selection_digest(self.read_id, self.target.full.as_str())
    }
}

fn selection_digest(read_id: Uuid, full_address: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("kareero-retained-tab-v1\0{read_id}\0{full_address}").as_bytes())
    )
}

/// The paired native entry calls this after its explicit confirmation action.
pub fn admit(root: &Path, input: StartInput) -> Result<Admission> {
    let scope = input.reference;
    scope.validate(input.version)?;
    ids(input.version, &[input.read_id])?;
    if input.review_digest.len() != 64
        || !input
            .review_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::InvalidRequest);
    }
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let operation_digest = digest(&(
        "retained-companion-read-v1",
        scope,
        input.read_id,
        &input.review_digest,
    ))?;
    if let Some((saved_digest, receipt)) = saved(&tx, input.read_id)? {
        return if saved_digest == operation_digest
            && receipt.reference == scope
            && receipt.kind == KIND
        {
            Ok(Admission::Existing(Box::new(receipt)))
        } else {
            Err(Error::RequestConflict)
        };
    }
    let target = target(&tx, scope)?;
    if target.review_digest != input.review_digest
        || previous(&tx, scope)?.is_some()
        || automatic::unsettled(&tx, scope)?
    {
        return Err(Error::ReviewUnavailable);
    }
    GoalStore::new(root)
        .get_existing_goal(&scope.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let lease = reserve(&tx, scope, input.read_id, operation_digest, target, None)?;
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(Admission::Ready(Box::new(lease)))
}

fn reserve(
    tx: &Transaction<'_>,
    scope: Reference,
    read_id: Uuid,
    operation_digest: String,
    target: Target,
    navigation: Option<Navigation>,
) -> Result<Lease> {
    let kind = if navigation.is_some() {
        AUTO_KIND
    } else {
        KIND
    };
    let receipt = Receipt {
        version: 1,
        kind: kind.into(),
        reference: scope,
        read_id,
        campaign_revision: target.revision,
        status: Outcome::Uncertain,
        page: None,
        navigation,
        publication: None,
    };
    tx.execute(
        "INSERT INTO requests VALUES (?1,?2,?3)",
        params![read_id.to_string(), operation_digest, wire(&receipt)?],
    )
    .map_err(database_error)?;
    Ok(Lease {
        reference: scope,
        read_id,
        operation_digest,
        target,
        automatic_grant: None,
    })
}

/// Only the authenticated native transport supplies results to this boundary.
pub enum Observation<'a> {
    Selected {
        display_url: &'a str,
        selection_digest: &'a str,
        title: &'a str,
        text: Option<&'a str>,
    },
    Publication {
        display_url: &'a str,
        selection_digest: &'a str,
        evidence_digest: &'a str,
        evidence: Box<publication::Publication>,
    },
    NeedsNavigation,
    PermissionRequired,
    WrongDocument,
    InsufficientEvidence,
    Unavailable,
}

fn bounded_text(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.trim() == text
        && text.encode_utf16().count() <= max
        && !text.chars().any(char::is_control)
}

pub fn finish(root: &Path, lease: Lease, observation: Observation<'_>) -> Result<Receipt> {
    let mut db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (saved_digest, mut receipt) = saved(&tx, lease.read_id)?.ok_or(Error::StoreUnavailable)?;
    if saved_digest != lease.operation_digest
        || receipt.reference != lease.reference
        || receipt.status != Outcome::Uncertain
    {
        return Err(Error::RequestConflict);
    }
    if matches!(&observation, Observation::Unavailable)
        && receipt
            .navigation
            .as_ref()
            .is_some_and(|nav| nav.dispatched)
    {
        return Ok(receipt);
    }
    let current = match target(&tx, lease.reference) {
        Ok(current) => current.review_digest == lease.target.review_digest,
        Err(Error::StaleRevision | Error::ReviewUnavailable) => false,
        Err(error) => return Err(error),
    };
    let navigation_current = match &receipt.navigation {
        Some(navigation) => automatic::current_navigation(&tx, &receipt, navigation, now())?,
        None => true,
    };
    if !current
        || !navigation_current
        || GoalStore::new(root)
            .get_existing_goal(&lease.reference.goal_id.to_string())
            .is_err()
    {
        receipt.status = Outcome::Stale;
    } else {
        receipt.status = match observation {
            Observation::Selected {
                display_url,
                selection_digest,
                title,
                text,
            } if receipt.navigation.is_none()
                && display_url == lease.display_url()
                && selection_digest == lease.selection_digest()
                && bounded_text(title, 200)
                && text.is_none_or(|value| bounded_text(value, 1000)) =>
            {
                receipt.page = Some(Page {
                    url: display_url.into(),
                    title: title.into(),
                    text: text.map(str::to_owned),
                });
                Outcome::SelectedPage
            }
            Observation::Selected { .. } | Observation::InsufficientEvidence => {
                Outcome::InsufficientEvidence
            }
            Observation::Publication {
                display_url,
                selection_digest,
                evidence_digest,
                evidence,
            } => {
                if let Some(navigation) = receipt.navigation.as_ref().filter(|nav| nav.dispatched)
                    && display_url == lease.display_url()
                    && selection_digest == lease.selection_digest()
                    && evidence.valid()
                    && publication::digest(
                        lease.read_id,
                        lease.goal_id(),
                        navigation.grant_revision,
                        selection_digest,
                        display_url,
                        &evidence,
                    )? == evidence_digest
                {
                    receipt.publication = Some(RenderedPublication {
                        observed_at: now(),
                        evidence_digest: evidence_digest.into(),
                        url: display_url.into(),
                        evidence: *evidence,
                    });
                    Outcome::PublicationCandidate
                } else {
                    Outcome::InsufficientEvidence
                }
            }
            Observation::NeedsNavigation => Outcome::NeedsNavigation,
            Observation::PermissionRequired => Outcome::PermissionRequired,
            Observation::WrongDocument => Outcome::WrongDocument,
            Observation::Unavailable => Outcome::Unavailable,
        };
    }
    update_read(&tx, &lease, &receipt)?;
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(receipt)
}

fn update_read(tx: &Transaction<'_>, lease: &Lease, receipt: &Receipt) -> Result<()> {
    if tx
        .execute(
            "UPDATE requests SET receipt=?3 WHERE id=?1 AND digest=?2",
            params![
                lease.read_id.to_string(),
                lease.operation_digest,
                wire(receipt)?
            ],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::RequestConflict);
    }
    Ok(())
}

pub(super) fn settled_publication(
    tx: &Transaction<'_>,
    reference: Reference,
    revision: i64,
) -> Result<Option<Uuid>> {
    let value:Option<String>=tx.query_row(
        "SELECT id FROM (SELECT rowid AS position,id,
             CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
         WHERE json_extract(receipt,'$.kind')=?1
         AND json_extract(receipt,'$.reference.goalId')=?2 AND json_extract(receipt,'$.reference.campaignId')=?3
         AND json_extract(receipt,'$.reference.operationId')=?4 AND json_extract(receipt,'$.reference.verificationId')=?5
         AND json_extract(receipt,'$.campaignRevision')=?6 AND json_extract(receipt,'$.status')='publication_candidate'
         ORDER BY position DESC LIMIT 1",
        params![AUTO_KIND,reference.goal_id.to_string(),reference.campaign_id.to_string(),reference.operation_id.to_string(),reference.verification_id.to_string(),revision],
        |r|r.get(0)).optional().map_err(database_error)?;
    value
        .map(|s| Uuid::parse_str(&s).map_err(|_| Error::StoreUnavailable))
        .transpose()
}

pub(super) fn matching_observation(
    tx: &Transaction<'_>,
    binding: &crate::vacancy_assessment::matching::AssessmentBinding,
) -> Result<Option<crate::vacancy_assessment::official_observation::OfficialObservation>> {
    use crate::vacancy_assessment::official_observation::{
        EvidenceTransport, OfficialIdentity, OfficialObservation,
    };
    let (_, receipt) = saved(tx, binding.verification_id)?.ok_or(Error::ReviewUnavailable)?;
    if receipt.reference.goal_id != binding.goal_id
        || receipt.reference.campaign_id != binding.campaign_id
        || receipt.reference.operation_id != binding.operation_id
        || receipt.campaign_revision != binding.revision
        || receipt.status != Outcome::PublicationCandidate
    {
        return Err(Error::ReviewUnavailable);
    }
    let navigation = receipt
        .navigation
        .filter(|nav| nav.dispatched)
        .ok_or(Error::StoreUnavailable)?;
    let rendered = receipt.publication.ok_or(Error::StoreUnavailable)?;
    let target = target(tx, receipt.reference)?;
    let selection = selection_digest(receipt.read_id, &target.cited);
    if rendered.url != target.display.as_str()
        || !rendered.evidence.valid()
        || publication::digest(
            receipt.read_id,
            receipt.reference.goal_id,
            navigation.grant_revision,
            &selection,
            &rendered.url,
            &rendered.evidence,
        )? != rendered.evidence_digest
    {
        return Err(Error::StoreUnavailable);
    }
    let text = rendered.evidence.text();
    let text_digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let observation = OfficialObservation {
        version: 1,
        verification_id: receipt.read_id,
        identity: OfficialIdentity {
            authority: "browser_rendered_url_only".into(),
            tenant: target
                .display
                .host_str()
                .ok_or(Error::StoreUnavailable)?
                .into(),
            posting_id: format!("{:x}", Sha256::digest(target.cited.as_bytes())),
        },
        source_url: rendered.url,
        api_url: String::new(),
        observed_at: rendered.observed_at,
        response_sha256: rendered.evidence_digest,
        content_sha256: text_digest.clone(),
        text_sha256: text_digest,
        text_complete: rendered.evidence.complete(),
        title: rendered.evidence.title().into(),
        organization: None,
        location: rendered.evidence.location().map(str::to_owned),
        text,
        heading_spans: Vec::new(),
        transport: Some(EvidenceTransport::RenderedBrowser),
        application_email: None,
    };
    if !observation.validate() {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(observation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_connections::discovery_diagnostics::{
        EnvelopeState, ProviderStatus, ResponseDiagnostic,
    };

    const CITED: &str = "https://workshop.example/jobs/42?ref=synthetic%2Btest#role";
    const DISPLAY: &str = "https://workshop.example/jobs/42";

    fn goal(root: &Path) -> Uuid {
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic retained posting".into(),
                aim: None,
            })
            .unwrap();
        goal
    }

    fn fixture(root: &Path, goal: Uuid, cited: &str) -> Reference {
        let campaign = Uuid::new_v4();
        let operation = Uuid::new_v4();
        let plan = Plan {
            goal_id: goal,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "synthetic listing".into(),
            allowed_domains: vec!["workshop.example".into()],
            max_candidates: 1,
            interval_minutes: 15,
            max_runs: 1,
            expires_at: 20,
            matching: None,
            source_policy: None,
            search_budget: None,
        };
        let db = open(root, true).unwrap().unwrap();
        db.execute(
            "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
            params![campaign.to_string(), wire(&plan).unwrap()],
        )
        .unwrap();
        let saved = Evidence {
            leads: vec![Lead {
                source_url: cited.into(),
                title: "Synthetic listing".into(),
            }],
            discovery_diagnostic: Some(ResponseDiagnostic {
                provider_status: ProviderStatus::Completed,
                envelope_state: Some(EnvelopeState::Consistent),
                ..ResponseDiagnostic::default()
            }),
            ..Evidence::default()
        };
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
            params![
                operation.to_string(),
                campaign.to_string(),
                wire(&saved).unwrap()
            ],
        )
        .unwrap();
        drop(db);
        let input = stored(
            &json!({"version":1,"campaignId":campaign,"operationId":operation,
            "sourceUrl":cited,"sourceReader":"job_posting","allowedHosts":["workshop.example"]})
            .to_string(),
        )
        .unwrap();
        let verified = tauri::async_runtime::block_on(verify::execute(
            root,
            input,
            || 10,
            |_| async {
                verify::RouteOutcome::JobPosting(
                    provider_connections::job_posting::ReadOutcome::RequiresCompanion,
                )
            },
        ))
        .unwrap();
        assert_eq!(verified["status"], "requires_companion");
        Reference {
            goal_id: goal,
            campaign_id: campaign,
            operation_id: operation,
            verification_id: Uuid::parse_str(verified["verificationId"].as_str().unwrap()).unwrap(),
        }
    }

    #[test]
    fn one_retained_citation_joins_only_exact_selection_and_reopens_without_new_io() {
        for altered in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let reference = fixture(root, goal(root), CITED);
            let audit = || {
                verify::saved_posting(root, reference.posting(), Some(reference.goal_id)).unwrap()
            };
            let original_http_receipt = audit();
            let view = review(
                root,
                ReviewInput {
                    version: 1,
                    reference,
                },
            )
            .unwrap();
            assert_eq!(view["displayUrl"], DISPLAY);
            assert!(!view.to_string().contains("synthetic%2Btest"));
            let foreign = Reference {
                goal_id: Uuid::new_v4(),
                ..reference
            };
            assert!(
                review(
                    root,
                    ReviewInput {
                        version: 1,
                        reference: foreign
                    }
                )
                .is_err()
            );
            let read_id = Uuid::new_v4();
            let start = |id| StartInput {
                version: 1,
                reference,
                read_id: id,
                review_digest: view["reviewDigest"].as_str().unwrap().into(),
            };
            let Admission::Ready(lease) = admit(root, start(read_id)).unwrap() else {
                panic!("expected one admission")
            };
            assert!(matches!(
                admit(root, start(read_id)),
                Ok(Admission::Existing(_))
            ));
            assert!(matches!(
                admit(root, start(Uuid::new_v4())),
                Err(Error::ReviewUnavailable)
            ));
            let expected = lease.selection_digest();
            let actual = if altered {
                let wrong = CITED.replace("#role", "#another-post");
                format!(
                    "{:x}",
                    Sha256::digest(
                        format!("kareero-retained-tab-v1\0{read_id}\0{wrong}").as_bytes()
                    )
                )
            } else {
                expected
            };
            let closed = finish(
                root,
                *lease,
                Observation::Selected {
                    display_url: DISPLAY,
                    selection_digest: &actual,
                    title: "Synthetic posting title",
                    text: None,
                },
            )
            .unwrap();
            let cold = status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id,
                },
            )
            .unwrap();
            assert_eq!(cold, serde_json::to_value(closed).unwrap());
            assert_eq!(
                cold["status"],
                if altered {
                    "insufficient_evidence"
                } else {
                    "selected_page"
                }
            );
            if altered {
                assert!(cold["page"].is_null());
            } else {
                assert_eq!(cold["page"]["url"], DISPLAY);
            }
            assert!(!cold.to_string().contains("synthetic%2Btest"));
            assert_eq!(
                review(
                    root,
                    ReviewInput {
                        version: 1,
                        reference
                    }
                )
                .unwrap(),
                cold
            );
            assert_eq!(audit(), original_http_receipt);
        }
    }

    #[test]
    fn two_retained_verifications_keep_separate_browser_reads_in_the_same_goal() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let goal_id = goal(root);
        let first = fixture(root, goal_id, CITED);
        let later = fixture(
            root,
            goal_id,
            "https://workshop.example/jobs/42?ref=second#role",
        );
        let start = |reference| {
            let review = review(
                root,
                ReviewInput {
                    version: 1,
                    reference,
                },
            )
            .unwrap();
            let read_id = Uuid::new_v4();
            let input = StartInput {
                version: 1,
                reference,
                read_id,
                review_digest: review["reviewDigest"].as_str().unwrap().into(),
            };
            let Admission::Ready(lease) = admit(root, input).unwrap() else {
                panic!("expected a fresh read")
            };
            (read_id, lease)
        };
        let (first_id, first_lease) = start(first);
        let (later_id, later_lease) = start(later);
        let prior_witness = first_lease.selection_digest();
        finish(root, *first_lease, Observation::NeedsNavigation).unwrap();
        finish(
            root,
            *later_lease,
            Observation::Selected {
                display_url: DISPLAY,
                selection_digest: &prior_witness,
                title: "Synthetic sibling",
                text: None,
            },
        )
        .unwrap();
        let check = |reference, read_id| {
            status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id,
                },
            )
        };
        assert_eq!(
            check(first, first_id).unwrap()["status"],
            "needs_navigation"
        );
        assert_eq!(
            check(later, later_id).unwrap()["status"],
            "insufficient_evidence"
        );
        assert_eq!(check(first, later_id), Err(Error::RequestConflict));
    }

    fn approve_automatic(root: &Path, reference: Reference) -> Uuid {
        let expires_at = now() + 120;
        let review = automatic::review(
            root,
            automatic::Review {
                version: 1,
                reference,
                expires_at,
            },
        )
        .unwrap();
        assert_eq!(review["navigationBudget"], 1);
        let grant_id = Uuid::new_v4();
        automatic::authorize(
            root,
            automatic::Authorize {
                version: 1,
                reference,
                expires_at,
                grant_id,
                review_digest: review["reviewDigest"].as_str().unwrap().into(),
            },
        )
        .unwrap();
        grant_id
    }

    #[test]
    fn a_new_grant_after_a_terminal_manual_read_can_navigate_once() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let reference = fixture(root, goal(root), CITED);
        let manual_id = Uuid::new_v4();
        let review = review(
            root,
            ReviewInput {
                version: 1,
                reference,
            },
        )
        .unwrap();
        let Admission::Ready(manual) = admit(
            root,
            StartInput {
                version: 1,
                reference,
                read_id: manual_id,
                review_digest: review["reviewDigest"].as_str().unwrap().into(),
            },
        )
        .unwrap() else {
            panic!("expected manual admission")
        };
        let grant = approve_automatic(root, reference);
        let input = |grant_id, read_id| automatic::Start {
            version: 1,
            reference,
            grant_id,
            expected_grant_revision: 1,
            read_id,
        };
        assert!(matches!(
            automatic::admit(root, input(grant, Uuid::new_v4())),
            Err(Error::ReviewUnavailable)
        ));
        finish(root, *manual, Observation::NeedsNavigation).unwrap();
        let read_id = Uuid::new_v4();
        let Admission::Ready(lease) = automatic::admit(root, input(grant, read_id)).unwrap() else {
            panic!("expected automatic admission")
        };
        assert!(matches!(
            automatic::admit(root, input(grant, read_id)),
            Ok(Admission::Existing(_))
        ));
        let second_grant = approve_automatic(root, reference);
        assert!(matches!(
            automatic::admit(root, input(second_grant, Uuid::new_v4())),
            Err(Error::ReviewUnavailable)
        ));
        assert_eq!(automatic::claim_navigation(root, &lease).unwrap(), CITED);
        assert_eq!(
            automatic::claim_navigation(root, &lease),
            Err(Error::ReviewUnavailable)
        );
        let witness = lease.selection_digest();
        let receipt = finish(
            root,
            *lease,
            Observation::Selected {
                display_url: DISPLAY,
                selection_digest: &witness,
                title: "Synthetic posting",
                text: Some("This is only an excerpt."),
            },
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(receipt).unwrap()["status"],
            "insufficient_evidence"
        );
        assert_eq!(
            status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id: manual_id
                }
            )
            .unwrap()["status"],
            "needs_navigation"
        );
        assert!(matches!(
            automatic::admit(root, input(second_grant, Uuid::new_v4())),
            Ok(Admission::Ready(_))
        ));
    }

    #[test]
    fn structured_browser_evidence_can_be_assessed_but_cannot_authorize_adoption() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let reference = fixture(root, goal(root), CITED);
        {
            let db = open(root, false).unwrap().unwrap();
            let body: String = db
                .query_row(
                    "SELECT plan FROM campaigns WHERE id=?1",
                    [reference.campaign_id.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            let mut plan: Plan = stored(&body).unwrap();
            plan.expires_at = now() + 120;
            plan.matching = Some(stored(&json!({
                "criteria":[{"key":"hours","label":"Weekly hours","mode":"required",
                    "rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],
                    "accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
                "selectedFacts":[],"unknownEvidence":"ask","coverage":{
                    "headings":["Requirements"],"obligationMarkers":["must"],
                    "contextSentences":[],"noRequirementsSentences":["None"]
                }
            }).to_string()).unwrap());
            db.execute(
                "UPDATE campaigns SET plan=?2 WHERE id=?1",
                params![reference.campaign_id.to_string(), wire(&plan).unwrap()],
            )
            .unwrap();
        }
        let grant_id = approve_automatic(root, reference);
        let read_id = Uuid::new_v4();
        let Admission::Ready(lease) = automatic::admit(
            root,
            automatic::Start {
                version: 1,
                reference,
                grant_id,
                expected_grant_revision: 1,
                read_id,
            },
        )
        .unwrap() else {
            panic!("expected automatic admission")
        };
        let grant = lease.automatic_grant().unwrap();
        assert_eq!(grant.revision, 1);
        assert!(grant.expires_at > now());
        assert_eq!(automatic::claim_navigation(root, &lease).unwrap(), CITED);
        let evidence = stored(&json!({
            "blocks":["Synthetic posting","Weekly hours: 20 hours"],
            "title":{"value":"Synthetic posting","source":{"kind":"text_span","block":0,"start":0,"end":17}},
            "description":{"value":"Weekly hours: 20 hours","source":{"kind":"semantic_field","field":"description"}},
            "complete":true,"requirements":[],"location":null,"identity":null,"channels":[]
        }).to_string()).unwrap();
        let selection = lease.selection_digest();
        let evidence_digest = publication::digest(
            read_id,
            reference.goal_id,
            grant.revision,
            &selection,
            DISPLAY,
            &evidence,
        )
        .unwrap();
        let receipt = finish(
            root,
            *lease,
            Observation::Publication {
                display_url: DISPLAY,
                selection_digest: &selection,
                evidence_digest: &evidence_digest,
                evidence: Box::new(evidence),
            },
        )
        .unwrap();
        let receipt = serde_json::to_value(receipt).unwrap();
        assert_eq!(receipt["status"], "publication_candidate");
        assert!(!receipt.to_string().contains("synthetic%2Btest"));

        let request_id = Uuid::new_v4();
        let input = stored(
            &json!({
                "version":1,"campaignId":reference.campaign_id,"requestId":request_id,
                "expectedRevision":1,"operationId":reference.operation_id,"verificationId":read_id
            })
            .to_string(),
        )
        .unwrap();
        let result = crate::campaign::matching::assess(root, input, now()).unwrap();
        let assessment = &result["assessment"];
        assert_eq!(assessment["observation"]["transport"], "rendered_browser");
        assert_eq!(assessment["findings"][0]["reason"], "match");
        assert_eq!(
            assessment["findings"][0]["finding"]["origin"],
            "Observed in the paired browser"
        );
        assert_eq!(assessment["status"], "needs_review");
        assert!(
            assessment["holds"]
                .as_array()
                .unwrap()
                .contains(&json!("unverified_publication_identity"))
        );
        assert!(
            crate::campaign::matching::eligible_for_packet(root, reference.campaign_id, request_id)
                .is_err()
        );
        assert_eq!(
            status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id
                }
            )
            .unwrap(),
            receipt
        );
    }

    #[test]
    fn lost_result_remains_uncertain_only_after_a_durable_navigation_claim() {
        for dispatched in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let reference = fixture(root, goal(root), CITED);
            let grant = approve_automatic(root, reference);
            let start = |grant_id, read_id| automatic::Start {
                version: 1,
                reference,
                grant_id,
                expected_grant_revision: 1,
                read_id,
            };
            let read_id = Uuid::new_v4();
            let Admission::Ready(lease) = automatic::admit(root, start(grant, read_id)).unwrap()
            else {
                panic!("expected automatic admission")
            };
            if dispatched {
                assert_eq!(automatic::claim_navigation(root, &lease).unwrap(), CITED);
                automatic::control(
                    root,
                    automatic::Control {
                        version: 1,
                        reference,
                        grant_id: grant,
                        expected_grant_revision: 1,
                        action: automatic::ControlAction::Revoke,
                    },
                )
                .unwrap();
            }
            finish(root, *lease, Observation::Unavailable).unwrap();
            let receipt = status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id,
                },
            )
            .unwrap();
            assert_eq!(
                receipt["status"],
                if dispatched {
                    "uncertain"
                } else {
                    "unavailable"
                }
            );
            assert_eq!(receipt["navigation"]["dispatched"], dispatched);
            let next_grant = approve_automatic(root, reference);
            let next = automatic::admit(root, start(next_grant, Uuid::new_v4()));
            if dispatched {
                assert!(matches!(next, Err(Error::ReviewUnavailable)));
            } else {
                assert!(matches!(next, Ok(Admission::Ready(_))));
            }
        }
    }

    #[test]
    fn stop_before_navigation_fences_the_old_lease_after_reopen() {
        for stop_campaign in [true, false] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let reference = fixture(root, goal(root), CITED);
            let grant_id = approve_automatic(root, reference);
            let read_id = Uuid::new_v4();
            let Admission::Ready(lease) = automatic::admit(
                root,
                automatic::Start {
                    version: 1,
                    reference,
                    grant_id,
                    expected_grant_revision: 1,
                    read_id,
                },
            )
            .unwrap() else {
                panic!("expected automatic admission")
            };
            if stop_campaign {
                let input = stored(
                    &json!({
                        "version":1,"requestId":Uuid::new_v4(),"goalId":reference.goal_id,
                        "campaignId":reference.campaign_id,"expectedRevision":1,
                        "expectedControlRevision":0,"action":"pause"
                    })
                    .to_string(),
                )
                .unwrap();
                worker::change(root, input, now()).unwrap();
            } else {
                automatic::control(
                    root,
                    automatic::Control {
                        version: 1,
                        reference,
                        grant_id,
                        expected_grant_revision: 1,
                        action: automatic::ControlAction::Revoke,
                    },
                )
                .unwrap();
            }
            assert_eq!(
                automatic::claim_navigation(root, &lease),
                Err(Error::ReviewUnavailable)
            );
            if stop_campaign {
                finish(root, *lease, Observation::Unavailable).unwrap();
            }
            let receipt = status(
                root,
                StatusInput {
                    version: 1,
                    reference,
                    read_id,
                },
            )
            .unwrap();
            assert_eq!(receipt["status"], "stale");
            assert_eq!(receipt["navigation"]["dispatched"], false);
            assert!(receipt["page"].is_null());
        }
    }
}
