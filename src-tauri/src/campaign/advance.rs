//! Continue one admitted occurrence. All external work uses an existing child claim.
use super::retained_browser::Reference;
use super::worker_report::{Passing, Subject};
use super::*;
use crate::vacancy_assessment::matching::{AssessmentBinding, Status as DecisionStatus};
use provider_connections::{ats_posting, greenhouse};
use serde::de::DeserializeOwned;

pub(super) mod recorded;

const KIND: &str = "candidate_continuation";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Occurrence {
    pub version: u8,
    pub campaign_id: Uuid,
    pub expected_revision: i64,
    pub operation_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Approval {
    version: u8,
    campaign_id: Uuid,
    expected_revision: i64,
    operation_id: Uuid,
    review_digest: String,
}

impl Approval {
    fn occurrence(&self) -> Occurrence {
        Occurrence {
            version: self.version,
            campaign_id: self.campaign_id,
            expected_revision: self.expected_revision,
            operation_id: self.operation_id,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Envelope<T> {
    pub goal_id: Uuid,
    pub request: T,
}

// A recorded selection fences this visit only. Never persist it in the
// occurrence, grant digest or child identities shared with other callers.
#[derive(Clone)]
enum Origin {
    Foreground,
    Background,
    Recorded(String),
}

impl Origin {
    fn check(&self, tx: &Transaction<'_>, goal: Uuid, scope: Occurrence, at: i64) -> Result<()> {
        if let Self::Recorded(key) = self {
            activity::check_recorded(tx, goal, scope, at, key)?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(super) struct Permit {
    goal: Uuid,
    scope: Occurrence,
    hash: String,
    origin: Origin,
    children: Vec<(Uuid, Uuid)>,
}

fn stable_id(domain: &str, data: impl Serialize) -> Result<Uuid> {
    let bytes = Sha256::digest(wire(&(domain, data))?.as_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&bytes[..16]);
    Ok(uuid::Builder::from_custom_bytes(id).into_uuid())
}

impl Permit {
    fn id(&self) -> Result<Uuid> {
        stable_id(KIND, (self.goal, self.scope))
    }
    fn record(
        &mut self,
        tx: &Transaction<'_>,
        count: usize,
        source_policy: Option<SourcePolicy>,
    ) -> Result<()> {
        self.children = (0..count)
            .map(|_| (Uuid::new_v4(), Uuid::new_v4()))
            .collect();
        let receipt = json!({
            "version":1,"kind":KIND,"goalId":self.goal,"scope":self.scope,
            "children":self.children,"sourcePolicy":source_policy
        });
        tx.execute(
            "INSERT INTO requests VALUES(?1,?2,?3)",
            params![self.id()?.to_string(), self.hash, wire(&receipt)?],
        )
        .map_err(database_error)?;
        Ok(())
    }
    fn recorded_children(&self, tx: &Transaction<'_>) -> Result<Option<Vec<(Uuid, Uuid)>>> {
        let Some(row) = replay(tx, self.id()?, &self.hash)? else {
            return Ok(None);
        };
        if row["kind"] != KIND
            || row["goalId"] != json!(self.goal)
            || row["scope"] != json!(self.scope)
        {
            return Err(Error::StoreUnavailable);
        }
        let children: Vec<(Uuid, Uuid)> = dto(row["children"].clone())?;
        if children
            .iter()
            .any(|(a, b)| ids(1, &[*a, *b]).is_err() || a == b)
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(Some(children))
    }
    pub(super) fn check(&self, tx: &Transaction<'_>, at: i64) -> Result<()> {
        self.origin.check(tx, self.goal, self.scope, at)?;
        let (plan, evidence) = load(tx, self.goal, self.scope)?;
        let hash = review_digest(self.goal, self.scope, &plan, &evidence)?;
        if hash != self.hash
            || self.recorded_children(tx)?.as_ref() != Some(&self.children)
            || blocked(
                tx,
                self.scope,
                &plan,
                at,
                matches!(self.origin, Origin::Background),
            )?
            .is_some()
        {
            return Err(Error::ReviewUnavailable);
        }
        Ok(())
    }
}

fn load(tx: &Transaction<'_>, goal: Uuid, scope: Occurrence) -> Result<(Plan, Evidence)> {
    ids(
        scope.version,
        &[goal, scope.campaign_id, scope.operation_id],
    )?;
    if scope.expected_revision < 1 {
        return Err(Error::InvalidRequest);
    }
    let record:Option<(i64,i64,String,String)>=tx.query_row(
        "SELECT a.revision,c.revision,c.plan,a.evidence FROM attempts a JOIN campaigns c ON c.id=a.campaign WHERE a.id=?1 AND c.id=?2 AND a.status='completed' AND json_extract(c.plan,'$.goalId')=?3",
        params![scope.operation_id.to_string(),scope.campaign_id.to_string(),goal.to_string()],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(database_error)?;
    let (observed, current, raw_plan, raw_evidence) = record.ok_or(Error::ReviewUnavailable)?;
    if observed != current || observed != scope.expected_revision {
        return Err(Error::StaleRevision);
    }
    let plan: Plan = stored(&raw_plan)?;
    let evidence: Evidence = stored(&raw_evidence)?;
    if plan.goal_id != goal
        || evidence.prior_response_rejection().is_some()
        || evidence.lead_rejection.is_some()
        || evidence.leads.len() > usize::from(plan.max_candidates)
        || evidence
            .leads
            .iter()
            .any(|lead| !lead_is_valid(lead, &plan))
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok((plan, evidence))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContinuationReceipt {
    version: u8,
    kind: String,
    goal_id: Uuid,
    scope: Occurrence,
    children: Vec<(Uuid, Uuid)>,
    source_policy: Option<SourcePolicy>,
    last_worker_admission: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeldAssessmentReceipt {
    version: u8,
    kind: String,
    child_id: Uuid,
    reason: String,
}

/// Rejoin the original admitted search and immutable target review. This never consults
/// current scheduling permission or starts a continuation.
pub(super) fn prove_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
    raw: &str,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<bool> {
    if kind == "candidate_assessment_hold" {
        let saved: HeldAssessmentReceipt = stored(raw)?;
        ids(saved.version, &[saved.child_id])?;
        let (expected, digest) = hold_key(saved.child_id)?;
        return Ok(saved.kind == kind
            && expected == id
            && digest == hash
            && matches!(
                saved.reason.as_str(),
                "evaluation_unavailable" | "connection_unavailable"
            ));
    }
    if kind != KIND {
        return Ok(false);
    }
    let saved: ContinuationReceipt = stored(raw)?;
    let scope = saved.scope;
    ids(saved.version, &[saved.goal_id])?;
    ids(scope.version, &[scope.campaign_id, scope.operation_id])?;
    if saved.kind != KIND
        || scope.expected_revision < 1
        || id != stable_id(KIND, (saved.goal_id, scope))?
        || saved.last_worker_admission.is_some_and(|at| at < 0)
        || saved
            .children
            .iter()
            .any(|(a, b)| ids(1, &[*a, *b]).is_err() || a == b)
    {
        return Err(Error::StoreUnavailable);
    }
    let Some(plan) = plans.get(&(scope.campaign_id, scope.expected_revision)) else {
        return Ok(false);
    };
    let source_policy_matches =
        saved.source_policy.is_none() || saved.source_policy == plan.source_policy;
    if plan.goal_id != saved.goal_id || !source_policy_matches {
        return Err(Error::StoreUnavailable);
    }
    let Some(evidence) = verify::historical_attempt(
        tx,
        scope.campaign_id,
        scope.operation_id,
        scope.expected_revision,
    )?
    else {
        return Ok(false);
    };
    Ok(evidence.prior_response_rejection().is_none()
        && evidence.lead_rejection.is_none()
        && evidence.leads.len() == saved.children.len()
        && evidence.leads.len() <= usize::from(plan.max_candidates)
        && evidence.leads.iter().all(|lead| lead_is_valid(lead, plan))
        && hash == review_digest(saved.goal_id, scope, plan, &evidence)?)
}

fn blocked(
    tx: &Transaction<'_>,
    scope: Occurrence,
    plan: &Plan,
    at: i64,
    background: bool,
) -> Result<Option<&'static str>> {
    let control = worker::settings(tx, &scope.campaign_id.to_string(), scope.expected_revision)?;
    Ok(if control.revoked {
        Some("revoked")
    } else if control.paused {
        Some("paused")
    } else if plan.expires_at <= at {
        Some("expired")
    } else if background && !control.background_enabled {
        Some("background_disabled")
    } else {
        None
    })
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Route {
    Greenhouse,
    OfficialApi,
    Unsupported,
}
fn route(url: &str) -> (Route, Option<String>) {
    if let Some((tenant, id)) = greenhouse::publication_identity(url) {
        (
            Route::Greenhouse,
            Some(format!(
                "https://boards-api.greenhouse.io/v1/boards/{tenant}/jobs/{id}"
            )),
        )
    } else if let Some(t) = ats_posting::target(url) {
        (Route::OfficialApi, Some(t.api_url))
    } else {
        (Route::Unsupported, None)
    }
}
fn review_digest(
    goal: Uuid,
    scope: Occurrence,
    plan: &Plan,
    evidence: &Evidence,
) -> Result<String> {
    let targets = evidence
        .leads
        .iter()
        .map(|lead| (&lead.title, &lead.source_url, route(&lead.source_url)))
        .collect::<Vec<_>>();
    digest(&("candidate-continuation-v1", goal, scope, plan, targets))
}

/// This policy covers the job boards named in the search review. Extending the
/// general reader registry does not widen existing plans.
fn official_boards_v1(url: &str) -> bool {
    greenhouse::publication_identity(url).is_some()
        || ats_posting::target(url).is_some_and(|target| {
            matches!(
                target.authority.as_str(),
                "lever" | "lever_eu" | "smartrecruiters"
            )
        })
}

pub(super) fn admit_from_search_plan(
    tx: &Transaction<'_>,
    claim: &Claim,
    evidence: &Evidence,
) -> Result<()> {
    let Some(policy) = claim.plan.source_policy else {
        return Ok(());
    };
    if evidence.leads.is_empty()
        || evidence.lead_rejection.is_some()
        || evidence.prior_response_rejection().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| official_boards_v1(&lead.source_url))
    {
        return Ok(());
    }
    let scope = Occurrence {
        version: 1,
        campaign_id: Uuid::parse_str(&claim.campaign).map_err(|_| Error::StoreUnavailable)?,
        expected_revision: claim.revision,
        operation_id: claim.id,
    };
    let goal = claim.plan.goal_id;
    let hash = review_digest(goal, scope, &claim.plan, evidence)?;
    let mut permit = Permit {
        goal,
        scope,
        hash,
        origin: Origin::Foreground,
        children: Vec::new(),
    };
    permit.record(tx, evidence.leads.len(), Some(policy))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate<'a> {
    title: &'a str,
    source_url: &'a str,
    api_url: Option<String>,
    stage: &'static str,
    reason: &'static str,
    verification_id: Option<Uuid>,
    assessment_id: Option<Uuid>,
    rank: Option<u8>,
}
fn hold_key(child: Uuid) -> Result<(Uuid, String)> {
    Ok((
        stable_id("candidate-assessment-hold", child)?,
        digest(&("candidate-assessment-hold", child))?,
    ))
}
fn held(tx: &Transaction<'_>, child: Uuid) -> Result<bool> {
    let (id, hash) = hold_key(child)?;
    Ok(replay(tx, id, &hash)?.is_some())
}
fn complete_assessment(
    root: &Path,
    permit: &Permit,
    child: Uuid,
    result: Result<Value>,
    at: i64,
) -> Result<()> {
    let reason = match result {
        Ok(_) => return Ok(()),
        // The request is built here, so only a posting too long to be asked about is invalid.
        Err(Error::ReviewUnavailable | Error::InvalidRequest) => "evaluation_unavailable",
        Err(Error::ConnectionUnavailable) => "connection_unavailable",
        Err(error) => return Err(error),
    };
    let mut db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    permit.check(&tx, at)?;
    let (id, hash) = hold_key(child)?;
    if replay(&tx, id, &hash)?.is_none() {
        record(
            tx,
            id,
            &hash,
            json!({"version":1,"kind":"candidate_assessment_hold","childId":child,"reason":reason}),
        )?;
    }
    Ok(())
}
enum Work {
    Read(verify::Input),
    Api(Reference),
    Assess(matching::Assess),
    Semantic(matching::Assess),
}
fn dto<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| Error::StoreUnavailable)
}

fn candidate<'a>(
    tx: &Transaction<'_>,
    root: &Path,
    permit: &Permit,
    plan: &Plan,
    evidence: &'a Evidence,
    index: usize,
    at: i64,
) -> Result<(Candidate<'a>, Option<Work>)> {
    let lead = &evidence.leads[index];
    let (route, api_url) = route(&lead.source_url);
    let s = permit.scope;
    let mut c = Candidate {
        title: &lead.title,
        source_url: &lead.source_url,
        api_url,
        stage: "blocked",
        reason: "unsupported_source",
        verification_id: None,
        assessment_id: None,
        rank: None,
    };
    if plan.source_policy == Some(SourcePolicy::OfficialBoardsV1)
        && !official_boards_v1(&lead.source_url)
    {
        return Ok((c, None));
    }
    let parent = evidence
        .postings
        .iter()
        .find(|r| r.official_api.is_none() && r.source_url == lead.source_url);
    let Some(parent) = parent else {
        let host = reqwest::Url::parse(&lead.source_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned));
        let (Some(host), true) = (host, !matches!(route, Route::Unsupported)) else {
            return Ok((c, None));
        };
        let (hosts, reader) = match route {
            Route::Greenhouse => (vec![host, "boards-api.greenhouse.io".into()], None),
            Route::OfficialApi => (vec![host], Some("job_posting")),
            Route::Unsupported => unreachable!(),
        };
        c.stage = "pending_source";
        c.reason = "source_read_pending";
        return Ok((
            c,
            Some(Work::Read(dto(
                json!({"version":1,"campaignId":s.campaign_id,"operationId":s.operation_id,"sourceUrl":lead.source_url,"allowedHosts":hosts,"sourceReader":reader}),
            )?)),
        ));
    };
    let reference = Reference {
        goal_id: permit.goal,
        campaign_id: s.campaign_id,
        operation_id: s.operation_id,
        verification_id: parent.id,
    };
    let mut children = evidence.postings.iter().filter(|r| {
        r.official_api
            .as_ref()
            .is_some_and(|a| a.reference == reference)
    });
    let child = children.next();
    if children.next().is_some() {
        return Err(Error::StoreUnavailable);
    }
    let row = child.unwrap_or(parent);
    c.verification_id = Some(row.id);
    let mut observation = row.id;
    use verify::State;
    match row.state {
        State::Verified
            if row
                .observation
                .as_ref()
                .is_some_and(|o| o.has_adoptable_identity()) => {}
        State::Verified => {
            c.reason = "unverified_publication_identity";
            return Ok((c, None));
        }
        State::NeedsReview | State::RequiresCompanion
            if child.is_none() && matches!(route, Route::OfficialApi) =>
        {
            c.stage = "pending_source";
            c.reason = "official_api_pending";
            return Ok((c, Some(Work::Api(reference))));
        }
        State::Pending => {
            c.reason = "source_read_unconfirmed";
            return Ok((c, None));
        }
        _ => {
            if parent.state != State::RequiresCompanion {
                c.reason = match row.state {
                    State::Unavailable => "source_unavailable",
                    State::Refused => "source_refused",
                    State::InvalidResponse => "invalid_source_response",
                    _ => "source_needs_review",
                };
                return Ok((c, None));
            }
            let read = retained_browser::settled_publication(tx, reference, s.expected_revision)?;
            let Some(id) = read else {
                c.stage = "waiting_for_companion";
                c.reason = "companion_read_required";
                return Ok((c, None));
            };
            observation = id;
            c.verification_id = Some(id);
        }
    }
    let binding = AssessmentBinding {
        goal_id: permit.goal,
        campaign_id: s.campaign_id,
        revision: s.expected_revision,
        operation_id: s.operation_id,
        verification_id: observation,
    };
    let prior = matching::decision_for(tx, &binding)?;
    let Some(decision) = prior else {
        if plan.matching.is_none() {
            c.reason = "matching_review_required";
            return Ok((c, None));
        }
        c.stage = "pending_assessment";
        c.reason = "assessment_pending";
        let id = permit
            .children
            .get(index)
            .map(|ids| ids.0)
            .unwrap_or_default();
        if held(tx, id)? {
            c.stage = "needs_review";
            c.reason = "assessment_unavailable";
            return Ok((c, None));
        }
        let input = dto(
            json!({"version":1,"requestId":id,"campaignId":s.campaign_id,"operationId":s.operation_id,"expectedRevision":s.expected_revision,"verificationId":observation}),
        )?;
        return Ok((c, Some(Work::Assess(input))));
    };
    c.assessment_id = Some(decision.assessment_id);
    c.rank = Some(decision.rank);
    match decision.status {
        DecisionStatus::Eligible => {
            match matching::eligible(root, tx, s.campaign_id, decision.assessment_id, at) {
                Ok(_) => {
                    c.stage = "eligible";
                    c.reason = "eligible";
                }
                Err(
                    Error::ReviewUnavailable | Error::ConnectionUnavailable | Error::StaleRevision,
                ) => {
                    c.reason = "eligibility_requires_review";
                }
                Err(e) => return Err(e),
            }
        }
        DecisionStatus::Skipped => {
            c.stage = "skipped";
            c.reason = "matching_skipped";
        }
        DecisionStatus::NeedsReview => {
            c.stage = "needs_review";
            c.reason = "matching_needs_review";
            if plan.matching.as_ref().is_some_and(|m| m.semantic.is_some())
                && decision.interpretation.is_none()
            {
                let id = permit
                    .children
                    .get(index)
                    .map(|ids| ids.1)
                    .unwrap_or_default();
                if held(tx, id)? {
                    c.reason = "semantic_assessment_unavailable";
                    return Ok((c, None));
                }
                if !tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM requests WHERE id=?1)",
                        [id.to_string()],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(database_error)?
                {
                    c.stage = "pending_assessment";
                    c.reason = "semantic_assessment_pending";
                    return Ok((
                        c,
                        Some(Work::Semantic(dto(
                            json!({"version":1,"requestId":id,"campaignId":s.campaign_id,"operationId":s.operation_id,"expectedRevision":s.expected_revision,"verificationId":observation}),
                        )?)),
                    ));
                }
            }
        }
    }
    Ok((c, None))
}

pub(super) struct Snapshot {
    reply: Value,
    work: Option<Work>,
    permit: Permit,
}
fn snapshot(
    root: &Path,
    goal: Uuid,
    scope: Occurrence,
    at: i64,
    approval: Option<&str>,
    review: bool,
    origin: Origin,
) -> Result<Snapshot> {
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(if approval.is_some() {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })
        .map_err(database_error)?;
    origin.check(&tx, goal, scope, at)?;
    let background = matches!(origin, Origin::Background);
    let (plan, evidence) = load(&tx, goal, scope)?;
    let hash = review_digest(goal, scope, &plan, &evidence)?;
    let mut permit = Permit {
        goal,
        scope,
        hash,
        origin,
        children: Vec::new(),
    };
    let prior = permit.recorded_children(&tx)?;
    let mut authorized = prior.is_some();
    if let Some(children) = prior {
        if children.len() != evidence.leads.len() {
            return Err(Error::StoreUnavailable);
        }
        permit.children = children;
    }
    let stop = blocked(&tx, scope, &plan, at, background)?;
    if let Some(wanted) = approval {
        if wanted != permit.hash {
            return Err(Error::ReviewUnavailable);
        }
        if !authorized && !background && stop.is_none() {
            permit.record(&tx, evidence.leads.len(), None)?;
            authorized = true;
        }
    }
    let mut rows = Vec::new();
    let mut work = None;
    for index in 0..evidence.leads.len() {
        let (mut row, next) = candidate(&tx, root, &permit, &plan, &evidence, index, at)?;
        if let Some(reason) = stop {
            // A stopped plan starts nothing new. What it found stays usable.
            if background || row.stage != "eligible" {
                row.stage = "blocked";
                row.reason = reason;
            }
        } else if work.is_none() {
            work = next;
        }
        rows.push(row);
    }
    let mut ranks = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.stage == "eligible")
        .collect::<Vec<_>>();
    ranks.sort_by_key(|(index, row)| (std::cmp::Reverse(row.rank), *index));
    let shortlist = ranks
        .iter()
        .filter_map(|(_, r)| r.assessment_id)
        .collect::<Vec<_>>();
    let status = if review {
        "review"
    } else if stop.is_some() && (background || shortlist.is_empty()) {
        "blocked"
    } else if stop.is_some() {
        "shortlisted"
    } else if work.is_some() {
        "progressed"
    } else if rows.iter().any(|r| r.stage == "waiting_for_companion") {
        "waiting_for_companion"
    } else if !shortlist.is_empty() {
        "shortlisted"
    } else if rows
        .iter()
        .any(|r| matches!(r.stage, "needs_review" | "blocked"))
    {
        "blocked"
    } else {
        "exhausted"
    };
    let mut reply = json!({"version":1,"goalId":goal,"campaignId":scope.campaign_id,"expectedRevision":scope.expected_revision,"operationId":scope.operation_id,
        "reviewDigest":permit.hash,"authorized":authorized,"expiresAt":plan.expires_at,"hasMatching":plan.matching.is_some(),"matching":plan.matching,"status":status,
        "candidates":rows,"shortlist":shortlist});
    if let Origin::Recorded(key) = &permit.origin {
        reply["recordKey"] = json!(key);
    }
    tx.commit().map_err(database_error)?;
    Ok(Snapshot {
        reply,
        work,
        permit,
    })
}
const GRANT_PAGE: usize = 16;

struct QueuedGrant {
    last_admission: i64,
    row_id: i64,
    // What of the saved grant can be read. Nothing when it names no search.
    grant: Option<(Uuid, Occurrence)>,
}

fn grant_page(db: &Connection, at: i64, cursor: (i64, i64)) -> Result<Vec<QueuedGrant>> {
    // Drop the read statement before reserving any step on another connection.
    // A row which is not JSON is passed over and fails no other row.
    let mut stmt = db
        .prepare(
            "WITH grants AS (
             SELECT CASE WHEN typeof(json_extract(r.receipt,'$.lastWorkerAdmission'))='integer'
                      THEN json_extract(r.receipt,'$.lastWorkerAdmission') ELSE 0 END AS last_admission,
                    r.position AS row_id, json_extract(r.receipt,'$.goalId') AS goal,
                    json_extract(r.receipt,'$.scope') AS scope
             FROM (SELECT rowid AS position,
                     CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests) r
             JOIN (SELECT id,revision,
                     CASE WHEN json_valid(plan) THEN plan END AS plan FROM campaigns) c
               ON c.id=json_extract(r.receipt,'$.scope.campaignId')
             WHERE json_extract(r.receipt,'$.kind')=?1
               AND c.revision=json_extract(r.receipt,'$.scope.expectedRevision')
               AND json_extract(c.plan,'$.expiresAt')>?2)
         SELECT last_admission,row_id,goal,scope FROM grants
           WHERE (last_admission,row_id)>(?3,?4)
         ORDER BY last_admission,row_id LIMIT ?5",
        )
        .map_err(database_error)?;
    let records = stmt
        .query_map(
            params![KIND, at, cursor.0, cursor.1, GRANT_PAGE as i64],
            |r| {
                let text = |column| Ok::<_, rusqlite::Error>(r.get_ref(column)?.as_str().ok());
                Ok(QueuedGrant {
                    last_admission: r.get(0)?,
                    row_id: r.get(1)?,
                    grant: text(2)?
                        .and_then(|goal| Uuid::parse_str(goal).ok())
                        .zip(text(3)?.and_then(|scope| stored(scope).ok())),
                })
            },
        )
        .map_err(database_error)?;
    records.map(|r| r.map_err(database_error)).collect()
}

// The UI needs explicit scope errors. A worker can move on from an obsolete scope,
// but a damaged goal or campaign store must remain an operational failure.
fn current_work<T>(root: &Path, goal: Uuid, result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Error::ReviewUnavailable | Error::StaleRevision) => Ok(None),
        Err(Error::GoalUnavailable) => {
            match GoalStore::new(root).get_existing_goal(&goal.to_string()) {
                Err(e) if e.code != crate::goals::ErrorCode::GoalNotFound => {
                    Err(Error::StoreUnavailable)
                }
                _ => Ok(None),
            }
        }
        Err(error) => Err(error),
    }
}

/// Save the person's approval of a reviewed result without taking its first step.
#[cfg(test)]
pub(super) fn approve(root: &Path, goal: Uuid, scope: Occurrence, digest: &str) -> Result<()> {
    let origin = Origin::Foreground;
    snapshot(root, goal, scope, 10, Some(digest), false, origin).map(drop)
}

/// The next step for found jobs, as the tests of one search ask for it. An error is theirs to see.
#[cfg(test)]
pub(super) fn background_step(root: &Path, at: i64) -> Result<Option<Snapshot>> {
    next_step(root, at, None).map(|step| step.map(|(step, _)| step))
}

/// The worker's next step for found jobs, and what to hold if it fails. Saved jobs
/// which are held or cannot be read are passed over, and the next ones are tried.
/// A managed worker calls this synchronously under its launcher's admission lock.
pub(super) fn background_step_passing(
    root: &Path,
    at: i64,
    passing: &mut Passing<'_>,
) -> Result<Option<(Snapshot, Subject)>> {
    Ok(next_step(root, at, Some(passing))?
        .and_then(|(step, subject)| subject.map(|subject| (step, subject))))
}

fn next_step(
    root: &Path,
    at: i64,
    mut passing: Option<&mut Passing<'_>>,
) -> Result<Option<(Snapshot, Option<Subject>)>> {
    let Some(mut db) = open(root, false)? else {
        return Ok(None);
    };
    let mut cursor = (-1, 0);
    loop {
        let grants = grant_page(&db, at, cursor)?;
        let last_page = grants.len() < GRANT_PAGE;
        for g in grants {
            cursor = (g.last_admission, g.row_id);
            let Some((goal, scope)) = g.grant else {
                match passing {
                    Some(_) => continue,
                    None => return Err(Error::StoreUnavailable),
                }
            };
            let subject = passing.as_ref().map(|_| {
                let campaign = scope.campaign_id.to_string();
                Subject {
                    control_revision: worker::settings(&db, &campaign, scope.expected_revision)
                        .map_or(0, |settings| settings.control_revision),
                    campaign,
                    revision: scope.expected_revision,
                    operation: Some(scope.operation_id.to_string()),
                }
            });
            if let (Some(passing), Some(subject)) = (&passing, &subject)
                && passing.held(subject)
            {
                continue;
            }
            match admit_grant(root, &mut db, goal, scope, at) {
                Ok(Some(state)) => return Ok(Some((state, subject))),
                // Nothing of this one waits any more, which ends an earlier hold.
                Ok(None) => {
                    if let (Some(passing), Some(subject)) = (&mut passing, subject) {
                        passing.succeeded.push(subject);
                    }
                }
                Err(error) => match (&mut passing, subject) {
                    (Some(passing), Some(subject)) => passing.failed.push(subject),
                    _ => return Err(error),
                },
            }
        }
        if last_page {
            return Ok(None);
        }
    }
}

/// Reserve the next step of one grant, if it has one.
fn admit_grant(
    root: &Path,
    db: &mut Connection,
    goal: Uuid,
    scope: Occurrence,
    at: i64,
) -> Result<Option<Snapshot>> {
    let Some(state) = current_work(
        root,
        goal,
        snapshot(root, goal, scope, at, None, false, Origin::Background),
    )?
    else {
        return Ok(None);
    };
    if state.work.is_none() {
        return Ok(None);
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if current_work(root, goal, state.permit.check(&tx, at))?.is_none() {
        return Ok(None);
    }
    let changed = tx
        .execute(
            "UPDATE requests SET receipt=json_set(receipt,'$.lastWorkerAdmission',?2) WHERE id=?1",
            params![state.permit.id()?.to_string(), at],
        )
        .map_err(database_error)?;
    if changed != 1 {
        return Err(Error::StoreUnavailable);
    }
    tx.commit().map_err(database_error)?;
    Ok(Some(state))
}

pub(super) async fn run_background<F>(
    root: &Path,
    step: Snapshot,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(verify::RouteRequest) -> F,
) -> Result<()>
where
    F: Future<Output = verify::RouteOutcome>,
{
    let goal = step.permit.goal;
    current_work(root, goal, act(root, step, clock, reader).await)?;
    Ok(())
}
pub(super) fn inspect(
    root: &Path,
    goal: Uuid,
    scope: Occurrence,
    at: i64,
    review: bool,
) -> Result<Value> {
    Ok(snapshot(root, goal, scope, at, None, review, Origin::Foreground)?.reply)
}
pub(super) async fn execute<F>(
    root: &Path,
    goal: Uuid,
    auth: Approval,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(verify::RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = verify::RouteOutcome>,
{
    let scope = auth.occurrence();
    let first = snapshot(
        root,
        goal,
        scope,
        clock(),
        Some(&auth.review_digest),
        false,
        Origin::Foreground,
    )?;
    act(root, first, clock, reader).await
}
pub(super) async fn act<F>(
    root: &Path,
    first: Snapshot,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(verify::RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = verify::RouteOutcome>,
{
    let permit = first.permit;
    match first.work {
        None => return Ok(first.reply),
        Some(_) if !first.reply["authorized"].as_bool().unwrap_or(false) => return Ok(first.reply),
        Some(Work::Read(input)) => {
            verify::execute_guarded(root, input, &clock, reader, Some(&permit)).await?;
        }
        Some(Work::Api(reference)) => {
            let review = verify::official_api::review(
                root,
                dto(json!({"version":1,"reference":reference}))?,
            )?;
            let input = dto(
                json!({"version":1,"reference":reference,"reviewDigest":review["reviewDigest"]}),
            )?;
            verify::official_api::read_guarded(root, input, &clock, reader, Some(&permit)).await?;
        }
        Some(Work::Assess(input)) => {
            let child = input.request_id;
            let result = matching::assess_guarded(root, input, clock(), Some(&permit));
            complete_assessment(root, &permit, child, result, clock())?;
        }
        Some(Work::Semantic(input)) => {
            let child = input.request_id;
            let result =
                matching::production_assessment_guarded(root, input, &clock, Some(&permit)).await;
            complete_assessment(root, &permit, child, result, clock())?;
        }
    }
    let after = snapshot(
        root,
        permit.goal,
        permit.scope,
        clock(),
        None,
        false,
        permit.origin,
    )?;
    Ok(after.reply)
}

#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod worker_tests;
