use super::*;
use crate::goal_agent::material_claim::MaterialClaim;
use crate::goal_agent::{
    delivery::{
        Envelope, ExpiringAccountVerification, MailAttachment, MailResult, OriginalMailAuthority,
    },
    employer_exclusions::{self, Contact, Mode},
    history::{self, SubmissionChannel},
    types::MailExpiryClosure,
};
use crate::{
    campaign::{RouteRequest, matching, source_check::Reread},
    campaign_document_packet::{self, Member, Role},
    vacancy_assessment::{
        EvidenceSource,
        matching::Eligibility,
        official_observation::{OfficialIdentity, OfficialObservation},
    },
};
use provider_connections::gmail_handoff::HandoffClock;
use std::{
    collections::BTreeMap,
    future::Future,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

struct Ready {
    mandate: Mandate,
    cursor: i64,
    assessment_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attempt {
    attempt_id: String,
    assessment_id: Uuid,
    claimed_at: i64,
    status: String,
    selection: crate::vacancy_assessment::Selection,
    packet_digest: String,
    destination_digest: String,
    disclosure_digest: String,
    verification_id: Uuid,
    provider_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    snapshot: Option<AttemptSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    employer_destination: Option<LegacyEmployerDestination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    document_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    document_origin: Option<OriginalOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expiry_before_handoff: Option<MailExpiryClosure>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyEmployerDestination {
    board: String,
    posting_id: String,
    publication_url: String,
    recipient: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AttemptSnapshot {
    title: String,
    official_identity: OfficialIdentity,
    organization: Option<String>,
    recipient: String,
    document: Original,
}

pub(in crate::goal_agent) struct EmployerMailClaim {
    prior: Mandate,
    charged_use: u8,
    attempt: Attempt,
    reserved: history::SubmissionIdentity,
}

impl EmployerMailClaim {
    pub(in crate::goal_agent) fn cutoff(&self) -> Result<OffsetDateTime> {
        OffsetDateTime::from_unix_timestamp(self.prior.review.draft.expires_at)
            .map_err(|_| unavailable())
    }

    pub(in crate::goal_agent) fn reservation(&self) -> &history::SubmissionIdentity {
        &self.reserved
    }

    #[cfg(target_os = "linux")]
    pub(in crate::goal_agent) fn rolled_back(
        &self,
        db: &Connection,
        goal: &str,
        attempt: &str,
    ) -> Result<bool> {
        store::verify_mail_history(db, true)?;
        let prior = &self.prior;
        let mandate = load(db, &prior.id)?;
        let no_attempt: bool = db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM gmail_mandate_attempts WHERE id=?1 OR (mandate=?2 AND assessment=?3))",
            params![attempt, prior.id, self.attempt.assessment_id.to_string()], |row| row.get(0),
        )?;
        Ok(goal == prior.review.class.goal_id.to_string()
            && attempt == self.attempt.attempt_id
            && mandate == *prior
            && no_attempt
            && self.reserved.unclaimed(db, attempt)?)
    }

    pub(in crate::goal_agent) fn current(
        &self,
        db: &Connection,
        goal: &str,
        attempt: &str,
    ) -> Result<bool> {
        let prior = &self.prior;
        if self.attempt.attempt_id != attempt || prior.review.class.goal_id.to_string() != goal {
            return Err(unavailable());
        }
        let mandate = load(db, &prior.id)?;
        let joined: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM gmail_mandates WHERE id=?1 AND goal=?2 AND campaign=?3 AND review=?4)",
            params![prior.id, goal, prior.review.class.campaign_id.to_string(), prior.review.id],
            |row| row.get(0),
        )?;
        let stored: String = db.query_row(
            "SELECT record FROM gmail_mandate_attempts WHERE id=?1 AND mandate=?2 AND assessment=?3",
            params![attempt, prior.id, self.attempt.assessment_id.to_string()],
            |row| row.get(0),
        )?;
        let original: Attempt = decode(&stored)?;
        if !joined
            || original != self.attempt
            || mandate.authorized_at != prior.authorized_at
            || mandate.review != prior.review
            || mandate.review_digest != prior.review_digest
            || mandate.used < self.charged_use
            || mandate.used > mandate.review.draft.max_attempts
            || mandate.revision < prior.revision
            || !self.reserved.matches_pending_mail(db, goal, attempt)?
        {
            return Err(unavailable());
        }
        Ok(mandate.state == State::Active && mandate.revision == prior.revision)
    }
}

/// The attempts of an approval as the page lists them. One which cannot be read is
/// named and never left out.
pub(super) fn attempts(conn: &Connection, mandate: &str) -> Result<Vec<Value>> {
    let mut statement = conn.prepare(
        "SELECT id,record FROM gmail_mandate_attempts WHERE mandate=?1 ORDER BY rowid DESC LIMIT 20",
    )?;
    let rows = statement.query_map([mandate], |row| {
        // A record which is not text is as unreadable as one which does not decode.
        let record = row.get_ref(1)?.as_str().ok();
        Ok(record
            .and_then(|record| decode::<Attempt>(record).ok())
            .map_or(
                json!({"attemptId":saved_text(row, 0)?,"status":"unreadable"}),
                |attempt| json!(attempt),
            ))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Created only after the pending outcome and shared submission identity commit.
pub(crate) struct Admission {
    outcome: Value,
    delivery: Option<(Attempt, Envelope)>,
}

pub(crate) type ClaimResult = std::result::Result<Admission, AgentError>;

struct Payload {
    material_claim: MaterialClaim,
    source: EvidenceSource,
    selection: crate::vacancy_assessment::Selection,
    packet_digest: String,
    destination_digest: String,
    verification_id: Uuid,
    snapshot: AttemptSnapshot,
    document_origin: OriginalOrigin,
    recipient: String,
    files: Vec<MailAttachment>,
}

fn due(mandate: &Mandate, at: i64) -> bool {
    mandate.state == State::Active
        && mandate.used < mandate.review.draft.max_attempts
        && mandate.next_at <= at
        && mandate.review.draft.expires_at > at
}

#[derive(Debug, PartialEq, Eq)]
enum Next<T> {
    Idle,
    Held,
    Ready(T),
}

// Preserve the stored order without recording a turn for a mandate that
// lacks a writer. One held employer must not stall unrelated goals.
fn first_runnable<T>(
    ordered: impl IntoIterator<Item = Option<T>>,
    eligible: impl Fn(&T) -> bool,
) -> Next<T> {
    let mut none = Next::Idle;
    for candidate in ordered.into_iter().flatten() {
        if eligible(&candidate) {
            return Next::Ready(candidate);
        }
        none = Next::Held;
    }
    none
}

/// `connected` passes over an approval whose account cannot be used, and an
/// approval whose vacancies cannot be read is held, so that the others are served.
fn select_ready(
    root: &Path,
    at: i64,
    connected: impl Fn(&Mandate) -> bool,
    eligible: impl Fn(&Ready) -> bool,
) -> Result<Next<Ready>> {
    let due_grants: Vec<Mandate> = Store::new(root)
        .read_history(|conn| {
            if conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 2 {
                return Ok(Vec::new());
            }
            let mut waiting = readable_approvals(conn)?;
            waiting.retain(|mandate| due(mandate, at));
            // The one served least recently comes first.
            waiting.sort_by_key(|mandate| (poll_order(mandate), mandate.next_at));
            Ok(waiting)
        })?
        .unwrap_or_default();
    let ordered = due_grants.into_iter().map(|mandate| {
        let class = &mandate.review.class;
        if gmail_candidates::current(root, class, at).is_err() || !connected(&mandate) {
            return None;
        }
        // One which came back is served before the next new vacancy.
        match returned(root, &mandate, at).map_or_else(
            || gmail_candidates::next(root, class, mandate.cursor),
            |vacancy| Ok(Some(vacancy)),
        ) {
            Ok(Some((cursor, assessment_id))) => Some(Ready {
                mandate,
                cursor,
                assessment_id,
            }),
            Ok(None) => {
                // A hold which cannot be ended stays and is ended at a later turn.
                let _ = end_hold_without_vacancy(root, &mandate, at);
                None
            }
            Err(_) => {
                // A hold which cannot be saved changes nothing and is met again.
                let _ = hold_failed(root, &mandate, None, unavailable().code, at);
                None
            }
        }
    });
    Ok(first_runnable(ordered, eligible))
}

#[cfg(test)]
fn next_ready(root: &Path, at: i64) -> Result<Option<Ready>> {
    match select_ready(root, at, |_| true, |_| true)? {
        Next::Idle => Ok(None),
        Next::Ready(value) => Ok(Some(value)),
        Next::Held => unreachable!("synthetic selection accepts every candidate"),
    }
}

/// The place of an approval's last turn among all turns. One without comes first.
fn poll_order(mandate: &Mandate) -> i64 {
    mandate
        .last_check
        .as_ref()
        .and_then(|check| check["pollOrder"].as_i64())
        .unwrap_or_default()
}

fn record_turn(tx: &Transaction<'_>, mandate: &mut Mandate, mut outcome: Value) -> Result<()> {
    let order = readable_approvals(tx)?
        .iter()
        .map(poll_order)
        .max()
        .unwrap_or_default();
    outcome["pollOrder"] = json!(order.checked_add(1).ok_or_else(unavailable)?);
    // What the approval passed by outlives the later checks.
    for key in [PASSED_UNREAD, SET_ASIDE] {
        if outcome.get(key).is_none()
            && let Some(kept) = mandate.last_check.as_ref().and_then(|check| check.get(key))
        {
            outcome[key] = kept.clone();
        }
    }
    mandate.last_check = Some(outcome);
    save(tx, mandate)
}

/// The reason of a check whose vacancy has a saved record which cannot be read.
const VACANCY_UNREADABLE: &str = "vacancy_unreadable";
/// After this many such checks in a row the approval passes the vacancy by.
const VACANCY_TRIES: u64 = 5;
/// Where the last-check receipt counts the vacancies passed by for their record.
const PASSED_UNREAD: &str = "passedUnreadable";

/// Where the last-check receipt keeps the vacancies which were passed by for a
/// changed or closed posting, and which a later check can bring back.
const SET_ASIDE: &str = "setAside";
/// The reason of a check which could not read an old posting again.
const VACANCY_UNREACHABLE: &str = "vacancy_unreachable";
/// When this program last failed to read the posting of a vacancy of a profile.
static FAILED_READS: Mutex<BTreeMap<(PathBuf, Uuid), i64>> = Mutex::new(BTreeMap::new());
/// A posting is not read again sooner than this after a read which failed.
const FAILED_READ_SECONDS: u64 = 60;
/// The posting of a vacancy needs a recent read before it is sent from.
const CHECK_NEEDED: &str = "vacancy_check_needed";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SetAside {
    assessment_id: Uuid,
    /// The place of the vacancy among the saved records.
    cursor: i64,
    title: String,
    employer: String,
    reason: String,
    at: i64,
}

/// The vacancies an approval can come back to. An entry which cannot be read is
/// none.
fn set_aside(mandate: &Mandate) -> Vec<SetAside> {
    mandate
        .last_check
        .as_ref()
        .and_then(|check| check[SET_ASIDE].as_array())
        .into_iter()
        .flatten()
        .filter_map(|entry| SetAside::deserialize(entry).ok())
        .collect()
}

/// Replace what is kept for one vacancy, keeping the latest entries.
fn keep_set_aside(mandate: &mut Mandate, assessment_id: Uuid, entry: Option<SetAside>) {
    let mut kept = set_aside(mandate);
    let before = kept.len();
    kept.retain(|other| other.assessment_id != assessment_id);
    if kept.len() == before && entry.is_none() {
        return;
    }
    kept.extend(entry);
    let extra = kept.len().saturating_sub(PASSED_BY_KEPT);
    kept.drain(..extra);
    let check = mandate.last_check.get_or_insert_with(|| json!({}));
    if !check.is_object() {
        *check = json!({});
    }
    check[SET_ASIDE] = json!(kept);
}

/// The first vacancy passed by whose posting a later check found unchanged.
fn returned(root: &Path, mandate: &Mandate, at: i64) -> Option<(i64, Uuid)> {
    let campaign = mandate.review.class.campaign_id;
    set_aside(mandate).into_iter().find_map(|entry| {
        let status =
            campaign::source_check::status(root, campaign, entry.assessment_id, at).ok()?;
        (status.found == Some(campaign::source_check::Found::Unchanged))
            .then_some((entry.cursor, entry.assessment_id))
    })
}

/// The troubles which pass or which only the person ends. Each is looked at again
/// after a minute; every other failure waits longer each time.
const EVERY_MINUTE: [&str; 9] = [
    "account_unavailable",
    "account_changed",
    "connection_unavailable",
    "connection_unsupported",
    "campaign_changed",
    "mandate_expired",
    "stale_packet",
    "original_required",
    "unsupported_mail_attachments",
];

/// How long an approval waits after this many failed checks in a row.
fn hold_delay(reason: &str, failures: u64) -> i64 {
    if EVERY_MINUTE.contains(&reason) {
        return 60;
    }
    campaign::growing_delay(failures)
}

/// Record a check which failed on the approval it selected. Nothing is written once
/// the approval differs, as it does after a claim, so a hold never gives back a use
/// or a vacancy.
fn hold_failed(
    root: &Path,
    selected: &Mandate,
    vacancy: Option<(i64, Uuid)>,
    reason: &'static str,
    at: i64,
) -> Result<Value> {
    let mut outcome = json!({"status":"held","reason":reason,"at":at});
    if let Some((_, assessment_id)) = vacancy {
        outcome["assessmentId"] = json!(assessment_id);
    }
    let failures = selected
        .last_check
        .as_ref()
        .filter(|check| {
            check["status"] == "held"
                && check["reason"] == reason
                && check["assessmentId"] == outcome["assessmentId"]
        })
        .and_then(|check| check["failures"].as_u64())
        .unwrap_or(0)
        .saturating_add(1);
    let passed_by = vacancy.filter(|_| reason == VACANCY_UNREADABLE && failures >= VACANCY_TRIES);
    // The person is told when what cannot be read is damaged, and not only busy.
    // Earlier versions read the same reason and say only that the check failed.
    if reason == unavailable().code && gmail_candidates::damaged(root) {
        outcome["damaged"] = json!(true);
    }
    // Named, so that the person can check the same posting.
    if reason == VACANCY_UNREACHABLE
        && let Some((_, assessment_id)) = vacancy
        && let Ok(Some(posting)) =
            gmail_candidates::assessed_posting(root, &selected.review.class, assessment_id)
    {
        outcome["title"] = json!(posting.title);
        outcome["employer"] = json!(posting.organization.unwrap_or(posting.identity.tenant));
    }
    // Neither of these two waits for anything at the vacancy.
    let waits = passed_by.is_none() && !matches!(reason, "campaign_changed" | "mandate_expired");
    if waits {
        outcome["waiting"] = json!(true);
        outcome["failures"] = json!(failures);
    }
    Store::new(root).write_history(|tx| {
        let mut active = load(tx, &selected.id)?;
        if active != *selected || !due(&active, at) {
            return Ok(());
        }
        let mut outcome = outcome.clone();
        if let Some((cursor, assessment_id)) = passed_by {
            let passed = active
                .last_check
                .as_ref()
                .and_then(|check| check[PASSED_UNREAD].as_u64())
                .unwrap_or(0);
            outcome[PASSED_UNREAD] = json!(passed.saturating_add(1));
            active.cursor = active.cursor.max(cursor);
            keep_set_aside(&mut active, assessment_id, None);
            active.next_at = at + 60;
        } else {
            active.next_at = at + hold_delay(reason, failures);
        }
        record_turn(tx, &mut active, outcome)
    })?;
    Ok(outcome)
}

/// A hold which names no vacancy came from a failed search for one. A search which
/// now finds none waiting ends it, because no claim will come to do so.
fn end_hold_without_vacancy(root: &Path, selected: &Mandate, at: i64) -> Result<()> {
    let held = selected.last_check.as_ref().is_some_and(|check| {
        check["status"] == "held" && check["waiting"] == true && check.get("assessmentId").is_none()
    });
    if !held {
        return Ok(());
    }
    Store::new(root).write_history(|tx| {
        let mut active = load(tx, &selected.id)?;
        if active != *selected {
            return Ok(());
        }
        record_turn(tx, &mut active, json!({"status":"idle","at":at}))
    })
}

/// How many passed-by vacancies an approval keeps.
const PASSED_BY_KEPT: usize = 20;

impl Mandate {
    fn pass_by(
        &mut self,
        (title, employer): (&str, &str),
        reason: &str,
        exclusion: Option<String>,
        at: i64,
    ) {
        self.passed_by.push(PassedBy {
            title: title.into(),
            employer: employer.into(),
            reason: reason.into(),
            exclusion,
            at,
        });
        let extra = self.passed_by.len().saturating_sub(PASSED_BY_KEPT);
        self.passed_by.drain(..extra);
    }
}

impl Ready {
    fn source(&self, root: &Path, at: i64) -> Result<(Eligibility, OfficialObservation)> {
        let review = &self.mandate.review;
        let authorized = self.mandate.authorized_at;
        match &review.draft.future_employers {
            Some(scope) => gmail_candidates::check_future_employer(
                root,
                &review.class,
                self.assessment_id,
                &scope.domains,
                authorized,
                at,
            ),
            None => gmail_candidates::check(
                root,
                &review.class,
                self.assessment_id,
                review.instruction_policy(),
                authorized,
                at,
            ),
        }
        .map_err(|error| {
            let store_failed = matches!(
                error,
                campaign::Error::StoreUnavailable | campaign::Error::GoalUnavailable
            );
            match gmail_candidates::unreadable(
                root,
                &review.class,
                self.assessment_id,
                store_failed,
            ) {
                Ok(true) => AgentError::new(VACANCY_UNREADABLE),
                Ok(false) if !store_failed => AgentError::new("candidate_outside_class"),
                _ => unavailable(),
            }
        })
    }

    fn has_specific_approval(
        &self,
        conn: &Connection,
        source: &OfficialObservation,
    ) -> Result<bool> {
        let class = &self.mandate.review.class;
        // One which cannot be read may be the one which keeps this employer out.
        if campaign_has_unreadable(conn, class)? {
            return Err(AgentError::new(APPROVAL_UNREADABLE));
        }
        Ok(readable_approvals(conn)?.iter().any(|mandate| {
            mandate.belongs_to(class)
                && !mandate.employer_released
                && mandate.names_board(&source.identity.tenant)
        }))
    }

    fn check(&self, root: &Path, tx: &Transaction<'_>, at: i64) -> Result<Payload> {
        let review = &self.mandate.review;
        let class = &review.class;
        let draft = &review.draft;
        gmail_candidates::current(root, class, at)
            .map_err(|_| AgentError::new("campaign_changed"))?;
        let (eligible, source) = self.source(root, at)?;
        if draft.future_employers.is_some() && self.has_specific_approval(tx, &source)? {
            return Err(AgentError::new("employer_has_specific_approval"));
        }
        let recipient = source
            .application_email
            .as_ref()
            .ok_or_else(unavailable)?
            .mailbox
            .clone();
        // Only a vacancy which no longer matches is passed by. A store which cannot
        // be read or is locked holds the approval at it; a saved job which cannot be
        // read counts like the vacancy's other records.
        let adopted = matching::adopt_for_packet(root, class.campaign_id, self.assessment_id)
            .map_err(|error| match error {
                campaign::Error::StoreUnavailable | campaign::Error::GoalUnavailable => {
                    match gmail_candidates::unreadable(root, class, self.assessment_id, true) {
                        Ok(true) => AgentError::new(VACANCY_UNREADABLE),
                        _ => unavailable(),
                    }
                }
                _ => AgentError::new("stale_evidence"),
            })?;
        if adopted.eligibility != eligible {
            return Err(AgentError::new("stale_evidence"));
        }
        let member = Member {
            role: Role::Cv,
            file_version_id: draft.document.file_version_id.clone(),
            filename: draft.document.filename.clone(),
            content_digest: draft.document.content_digest.clone(),
        };
        let (source_ref, packet_digest, mut files) = campaign_document_packet::bind_delegated(
            root,
            class.campaign_id,
            &eligible,
            &source,
            &adopted.selection,
            &member,
        )
        .map_err(|_| AgentError::new("stale_packet"))?;
        let file = files.pop().ok_or_else(|| AgentError::new("stale_packet"))?;
        let document_origin = require_original(&file, Some(review.document_bytes))?;
        let material_claim = MaterialClaim::from_files(root, std::slice::from_ref(&file))?;
        let content_type = draft.document.content_type()?;
        if !provider_connections::gmail::supports_attachments(
            draft.body.len(),
            std::iter::once((
                file.member.filename.as_str(),
                content_type,
                file.bytes.len(),
            )),
        ) {
            return Err(AgentError::new("unsupported_mail_attachments"));
        }
        Ok(Payload {
            material_claim,
            source: source_ref,
            selection: adopted.selection,
            packet_digest,
            destination_digest: source.application_email_digest().ok_or_else(unavailable)?,
            verification_id: source.verification_id,
            snapshot: AttemptSnapshot {
                title: source.title,
                official_identity: source.identity,
                organization: source.organization,
                recipient: recipient.clone(),
                document: draft.document.clone(),
            },
            document_origin,
            recipient,
            files: vec![MailAttachment {
                name: file.member.filename,
                bytes: file.bytes,
                content_type,
            }],
        })
    }

    fn hold(
        &self,
        tx: &Transaction<'_>,
        mandate: &mut Mandate,
        reason: &str,
        at: i64,
    ) -> ClaimResult {
        let outcome =
            json!({"status":"held","assessmentId":self.assessment_id,"reason":reason,"at":at});
        mandate.cursor = mandate.cursor.max(self.cursor);
        keep_set_aside(mandate, self.assessment_id, None);
        record_turn(tx, mandate, outcome.clone())?;
        Ok(Admission {
            outcome,
            delivery: None,
        })
    }

    /// Keep the approval at this vacancy until the person changes what stops it.
    fn wait(
        &self,
        tx: &Transaction<'_>,
        mandate: &mut Mandate,
        reason: &str,
        at: i64,
    ) -> ClaimResult {
        let outcome =
            json!({"status":"held","assessmentId":self.assessment_id,"reason":reason,"at":at});
        mandate.next_at = at + 60;
        record_turn(tx, mandate, outcome.clone())?;
        Ok(Admission {
            outcome,
            delivery: None,
        })
    }

    /// What a saved check found against a vacancy which this approval would
    /// otherwise serve.
    fn withdrawn(&self, root: &Path, at: i64) -> Option<(&'static str, OfficialObservation)> {
        let review = &self.mandate.review;
        let class = &review.class;
        let status =
            campaign::source_check::status(root, class.campaign_id, self.assessment_id, at).ok()?;
        let reason = match status.found? {
            campaign::source_check::Found::Changed => "vacancy_changed",
            campaign::source_check::Found::Closed => "vacancy_closed",
            campaign::source_check::Found::Unchanged => return None,
        };
        // A newer read took its place, and that one is served by its own record.
        if status.replaced {
            return None;
        }
        let posting =
            gmail_candidates::assessed_posting(root, class, self.assessment_id).ok()??;
        let mailbox = &posting.application_email.as_ref()?.mailbox;
        let within_approval = match &review.draft.future_employers {
            Some(scope) => {
                posting.observed_at > self.mandate.authorized_at
                    && (scope.domains.is_empty()
                        || mailbox.rsplit_once('@').is_some_and(|(_, domain)| {
                            scope.domains.iter().any(|allowed| allowed == domain)
                        }))
            }
            None => {
                posting.identity.tenant == review.draft.tenant && *mailbox == review.draft.mailbox
            }
        };
        within_approval.then_some((reason, posting))
    }

    /// Pass by a vacancy whose posting changed or closed. A recorded application
    /// is named before that, and then an excluded employer.
    fn pass_by_withdrawn(
        &self,
        root: &Path,
        tx: &Transaction<'_>,
        mandate: &mut Mandate,
        at: i64,
    ) -> Result<Option<Admission>> {
        let Some((reason, posting)) = self.withdrawn(root, at) else {
            return Ok(None);
        };
        gmail_candidates::current(root, &self.mandate.review.class, at)
            .map_err(|_| AgentError::new("campaign_changed"))?;
        // A repeated search can save a posting again after it was applied to. Of
        // that one nobody is told that nothing was sent.
        if let Some(recorded) = history::already_applied(root, tx, &posting)? {
            return self.hold(tx, mandate, recorded, at).map(Some);
        }
        let employer = posting
            .organization
            .clone()
            .unwrap_or_else(|| posting.identity.tenant.clone());
        let goal = self.mandate.review.class.goal_id.to_string();
        let stopped = employer_exclusions::stopped_posting(
            root,
            tx,
            &goal,
            &posting,
            self.contact(&posting),
        )?;
        if let Some((code, exclusion)) = stopped {
            return match code {
                employer_exclusions::NEEDS_DOMAINS | employer_exclusions::UNREADABLE => {
                    self.wait(tx, mandate, code, at).map(Some)
                }
                _ => {
                    mandate.pass_by((&posting.title, &employer), code, exclusion, at);
                    self.hold(tx, mandate, code, at).map(Some)
                }
            };
        }
        let outcome =
            json!({"status":"held","assessmentId":self.assessment_id,"reason":reason,"at":at});
        mandate.cursor = mandate.cursor.max(self.cursor);
        keep_set_aside(
            mandate,
            self.assessment_id,
            Some(SetAside {
                assessment_id: self.assessment_id,
                cursor: self.cursor,
                title: posting.title,
                employer,
                reason: reason.into(),
                at,
            }),
        );
        record_turn(tx, mandate, outcome.clone())?;
        Ok(Some(Admission {
            outcome,
            delivery: None,
        }))
    }

    fn contact<'a>(&self, posting: &'a OfficialObservation) -> Contact<'a> {
        Contact {
            recipient: posting
                .application_email
                .as_ref()
                .map(|email| email.mailbox.as_str()),
            mode: Mode::Automatic {
                any_domain: self
                    .mandate
                    .review
                    .draft
                    .future_employers
                    .as_ref()
                    .is_some_and(|policy| policy.domains.is_empty()),
            },
        }
    }

    /// Read the posting of a vacancy once when this approval would send for it and
    /// the last read is older than a reviewed send allows.
    async fn read_again_if_old<F: Future<Output = Reread>>(
        &self,
        root: &Path,
        clock: &impl Fn() -> i64,
        read: impl FnOnce(RouteRequest) -> F,
    ) -> Result<()> {
        let class = &self.mandate.review.class;
        let at = clock();
        let old =
            campaign::source_check::send_hold(root, class.campaign_id, self.assessment_id, at);
        if !matches!(old, Ok(Some(CHECK_NEEDED))) {
            return Ok(());
        }
        // One which the approval does not serve anyway is not read.
        let Ok((_, source)) = self.source(root, at) else {
            return Ok(());
        };
        let goal = class.goal_id.to_string();
        let passed_over = Store::new(root).read_history(|db| {
            if self.mandate.review.draft.future_employers.is_some()
                && self.has_specific_approval(db, &source)?
            {
                return Ok(true);
            }
            let contact = self.contact(&source);
            Ok(
                employer_exclusions::stopped_posting(root, db, &goal, &source, contact)?.is_some()
                    || history::already_applied(root, db, &source)?.is_some(),
            )
        })?;
        if passed_over != Some(false) {
            return Ok(());
        }
        // The saved hold sets the delay. This one stands when it cannot be saved.
        let vacancy = (root.to_path_buf(), self.assessment_id);
        let failed = || FAILED_READS.lock().unwrap_or_else(PoisonError::into_inner);
        if failed()
            .get(&vacancy)
            .is_some_and(|last| at.abs_diff(*last) < FAILED_READ_SECONDS)
        {
            return Err(AgentError::new(VACANCY_UNREACHABLE));
        }
        let answer =
            campaign::source_check::check(root, class.campaign_id, self.assessment_id, clock, read)
                .await;
        match answer.as_ref().map(|answer| answer["result"].as_str()) {
            Ok(Some("unchanged" | "changed" | "closed")) => {
                failed().remove(&vacancy);
                Ok(())
            }
            Ok(_) => {
                failed().insert(vacancy, at);
                Err(AgentError::new(VACANCY_UNREACHABLE))
            }
            Err(_) => {
                failed().insert(vacancy, at);
                Err(unavailable())
            }
        }
    }

    fn claim(
        &self,
        root: &Path,
        mail: &impl Mail,
        // What was checked before the claim: the account, and its timed proof.
        (verified, verified_expiring): (Option<Account>, Option<&ExpiringAccountVerification>),
        clock: &impl Fn() -> i64,
        observed_clock: HandoffClock,
        saving: &mut Option<Attempt>,
    ) -> ClaimResult {
        campaign::with_application_claim(root, || {
            Store::new(root).write_history_with_materials_commit(
                verified_expiring,
                |tx, materials| {
                    let mut active = load(tx, &self.mandate.id)?;
                    let at = clock();
                    if active != self.mandate || !due(&active, at) {
                        return Ok(Admission {
                            outcome: json!({"status":"mandate_changed"}),
                            delivery: None,
                        });
                    }
                    if let Some(passed) = self.pass_by_withdrawn(root, tx, &mut active, at)? {
                        return Ok(passed);
                    }
                    let payload = match self.check(root, tx, at) {
                        Ok(payload) => payload,
                        Err(error)
                            if matches!(
                                error.code,
                                "candidate_outside_class"
                                    | "stale_evidence"
                                    | "employer_has_specific_approval"
                            ) =>
                        {
                            return self.hold(tx, &mut active, error.code, at);
                        }
                        Err(error) => return Err(error),
                    };
                    let current_account = if active.review.draft.future_employers.is_none() {
                        reviewed_account(&active.review)
                    } else {
                        bound_account(&active.review, mail)?
                    };
                    let account = verified
                        .filter(|account| *account == current_account)
                        .ok_or_else(|| AgentError::new("account_unavailable"))?;
                    let at = clock();
                    if at >= active.review.draft.expires_at {
                        return Err(AgentError::new("mandate_expired"));
                    }
                    let draft = &active.review.draft;
                    let attempt_id = new_id();
                    let record = Attempt {
                        attempt_id: attempt_id.clone(),
                        assessment_id: self.assessment_id,
                        claimed_at: at,
                        status: "uncertain".into(),
                        selection: payload.selection,
                        packet_digest: payload.packet_digest,
                        destination_digest: payload.destination_digest,
                        verification_id: payload.verification_id,
                        disclosure_digest: digest(&(
                            &active.review_digest,
                            &payload.recipient,
                            &draft.subject,
                            &draft.body,
                            &draft.document,
                        ))?,
                        provider_reference: None,
                        snapshot: Some(payload.snapshot),
                        employer_destination: None,
                        document_bytes: Some(active.review.document_bytes),
                        document_origin: Some(payload.document_origin),
                        expiry_before_handoff: None,
                    };
                    let reserved = match history::claim_application(
                        root,
                        tx,
                        &payload.source,
                        &attempt_id,
                        SubmissionChannel::Mail,
                        Contact {
                            recipient: Some(&payload.recipient),
                            mode: Mode::Automatic {
                                any_domain: draft
                                    .future_employers
                                    .as_ref()
                                    .is_some_and(|policy| policy.domains.is_empty()),
                            },
                        },
                    ) {
                        Ok(reserved) => reserved,
                        Err(error)
                            if matches!(
                                error.code,
                                "duplicate_application"
                                    | "application_history_requires_review"
                                    | employer_exclusions::EXCLUDED
                                    | employer_exclusions::NEEDS_ANSWER
                                    | employer_exclusions::UNKNOWN
                            ) =>
                        {
                            if let Some(job) = record.snapshot.as_ref().filter(|_| {
                                matches!(
                                    error.code,
                                    employer_exclusions::EXCLUDED
                                        | employer_exclusions::NEEDS_ANSWER
                                        | employer_exclusions::UNKNOWN
                                )
                            }) {
                                let exclusion = employer_exclusions::stopped_by(
                                    root,
                                    tx,
                                    &payload.source,
                                    Some(&job.recipient),
                                );
                                let employer = job
                                    .organization
                                    .as_deref()
                                    .unwrap_or(&job.official_identity.tenant);
                                active.pass_by((&job.title, employer), error.code, exclusion, at);
                            }
                            return self.hold(tx, &mut active, error.code, at);
                        }
                        Err(error)
                            if matches!(
                                error.code,
                                employer_exclusions::NEEDS_DOMAINS
                                    | employer_exclusions::UNREADABLE
                            ) =>
                        {
                            return self.wait(tx, &mut active, error.code, at);
                        }
                        Err(error) => return Err(error),
                    };
                    // Asked in the save which claims. An excluded employer was
                    // named above; what fails here saves nothing of the claim.
                    match campaign::source_check::send_hold(
                        root,
                        active.review.class.campaign_id,
                        self.assessment_id,
                        at,
                    ) {
                        Ok(None) => (),
                        Ok(Some(_)) => return Err(AgentError::new(CHECK_NEEDED)),
                        Err(_) => return Err(unavailable()),
                    }
                    *materials = payload.material_claim;
                    let envelope = Envelope {
                        account,
                        attempt_id: attempt_id.clone(),
                        message_id: delivery::message_id(&attempt_id),
                        recipient: payload.recipient,
                        subject: draft.subject.clone(),
                        body: draft.body.clone(),
                        attachments: payload.files,
                        expires_at: Some(
                            OffsetDateTime::from_unix_timestamp(draft.expires_at)
                                .map_err(|_| unavailable())?,
                        ),
                        authority: if draft.future_employers.is_none() {
                            Some(OriginalMailAuthority::EmployerMandate(Box::new(
                                EmployerMailClaim {
                                    prior: active.clone(),
                                    charged_use: active
                                        .used
                                        .checked_add(1)
                                        .ok_or_else(unavailable)?,
                                    attempt: record.clone(),
                                    reserved,
                                },
                            )))
                        } else {
                            None
                        },
                        #[cfg(target_os = "linux")]
                        verified_expiring_account: None,
                        #[cfg(target_os = "linux")]
                        native_admission: None,
                    };
                    tx.execute(
                        "INSERT INTO gmail_mandate_attempts VALUES(?1,?2,?3,?4)",
                        params![
                            attempt_id,
                            active.id,
                            self.assessment_id.to_string(),
                            encode(&record)?
                        ],
                    )?;
                    // A claim without a timed admission is one ordinary save.
                    if envelope.authority.is_none() {
                        *saving = Some(record.clone());
                    }
                    active.used += 1;
                    active.next_at = at + i64::from(draft.interval_minutes) * 60;
                    active.cursor = active.cursor.max(self.cursor);
                    keep_set_aside(&mut active, self.assessment_id, None);
                    record_turn(
                        tx,
                        &mut active,
                        json!({"status":"uncertain","assessmentId":self.assessment_id,"at":at}),
                    )?;
                    Ok(Admission {
                        outcome: json!({"status":"uncertain"}),
                        delivery: Some((record, envelope)),
                    })
                },
                |tx, admission| match admission.delivery.as_mut() {
                    Some((_, message)) if message.authority.is_some() => {
                        let verification = verified_expiring.ok_or_else(unavailable)?;
                        mail.commit_expiring_claim(tx, message, verification, observed_clock)
                    }
                    _ => tx
                        .commit()
                        .map_err(|_| AgentError::new("write_outcome_unknown")),
                },
            )
        })
        .map_err(|_| AgentError::new("campaign_changed"))?
    }
}

/// Whether an earlier try of this same save already stored this answer.
fn already_saved(claimed: &Attempt, current: &Attempt, reply: &MailResult) -> bool {
    let mut before = current.clone();
    before.status.clone_from(&claimed.status);
    before.provider_reference = None;
    before.expiry_before_handoff = None;
    before == *claimed
        && match reply {
            MailResult::Sent(reference) => {
                current.status == "connector_accepted"
                    && current.provider_reference.as_ref() == Some(reference)
            }
            MailResult::NotSent
            | MailResult::NotConnected
            | MailResult::ExpiredBeforeHandoff { .. } => current.status == "not_sent",
            _ => false,
        }
}

fn settle(root: &Path, goal: &str, claimed: &Attempt, reply: &MailResult) -> Result<Value> {
    Store::new(root).write_history(|tx| settle_in(tx, goal, claimed, reply))
}

/// A claim whose save reported a failure was never handed to Gmail. Close it as
/// not sent if it was saved after all, and answer `None` if it was not.
fn close_unconfirmed_claim(root: &Path, goal: &str, claimed: &Attempt) -> Result<Option<Value>> {
    Store::new(root).write_history(|tx| {
        let saved: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM gmail_mandate_attempts WHERE id=?1)",
            [&claimed.attempt_id],
            |row| row.get(0),
        )?;
        saved
            .then(|| settle_in(tx, goal, claimed, &MailResult::NotSent))
            .transpose()
    })
}

fn settle_in(
    tx: &Transaction<'_>,
    goal: &str,
    claimed: &Attempt,
    reply: &MailResult,
) -> Result<Value> {
    let current: String = tx.query_row(
        "SELECT record FROM gmail_mandate_attempts WHERE id=?1 AND assessment=?2",
        params![claimed.attempt_id, claimed.assessment_id.to_string()],
        |row| row.get(0),
    )?;
    let current_record: Attempt = decode(&current)?;
    if current_record != *claimed {
        if already_saved(claimed, &current_record, reply) {
            return Ok(json!({"status":current_record.status,"attempt":current_record}));
        }
        return Err(unavailable());
    }
    let mut record = claimed.clone();
    match reply {
        MailResult::Sent(reference)
            if text(reference, 256, false, false).as_deref() == Ok(reference.as_str()) =>
        {
            history::settle_mail(tx, &record.attempt_id, true)?;
            record.status = "connector_accepted".into();
            record.provider_reference = Some(reference.clone());
        }
        MailResult::NotSent | MailResult::NotConnected => {
            history::settle_mail(tx, &record.attempt_id, false)?;
            record.status = "not_sent".into();
        }
        MailResult::ExpiredBeforeHandoff {
            proof,
            original: original @ OriginalMailAuthority::EmployerMandate(_),
        } => {
            record.expiry_before_handoff =
                Some(original.close_expired(tx, goal, &record.attempt_id, *proof)?);
            record.status = "not_sent".into();
        }
        MailResult::HandoffRefused(
            provider_connections::gmail_handoff::HandoffRefusal::AuthorityEnded,
        ) => {
            return Ok(
                json!({"status":record.status,"attempt":record,"handoffRefusal":"authority_ended_before_first_write"}),
            );
        }
        _ => return Ok(json!({"status":record.status,"attempt":record})),
    }
    if tx.execute(
        "UPDATE gmail_mandate_attempts SET record=?2 WHERE id=?1 AND record=?3",
        params![record.attempt_id, encode(&record)?, current],
    )? != 1
    {
        return Err(unavailable());
    }
    Ok(json!({"status":record.status,"attempt":record}))
}

/// A turn for a vacancy whose last read is recent, which reads nothing.
#[cfg(test)]
async fn run(
    root: &Path,
    ready: &Ready,
    mail: &impl Mail,
    clock: impl Fn() -> i64,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let read = |_: RouteRequest| async { panic!("this turn reads no posting") };
    run_reading(root, ready, mail, read, clock, gate).await
}

async fn run_reading<F: Future<Output = Reread>>(
    root: &Path,
    ready: &Ready,
    mail: &impl Mail,
    read: impl FnOnce(RouteRequest) -> F,
    clock: impl Fn() -> i64,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let review = &ready.mandate.review;
    let observation = if review.draft.future_employers.is_some() {
        crate::mail_request_observer::Operation::new()
    } else {
        crate::mail_request_observer::Operation::default()
    };
    if !kind_can_send(&review.draft, || mail.expiring_ready()) {
        return Ok(json!({"status":"held","reason":"mail_authority_unavailable"}));
    }
    let observed_clock = HandoffClock::sample();
    // An old read is made again before anything is asked about the account.
    ready.read_again_if_old(root, &clock, read).await?;
    // Avoid even probing the connector until current, retained data qualifies.
    let at = clock();
    let may_probe = match ready.source(root, at) {
        Ok((_, source)) if review.draft.future_employers.is_some() => {
            Store::new(root).read_history(|conn| ready.has_specific_approval(conn, &source))?
                == Some(false)
        }
        Ok(_) => true,
        Err(error) if error.code == "candidate_outside_class" => false,
        Err(error) => return Err(error),
    };
    let (mut verified, verified_expiring) = if may_probe {
        if review.draft.future_employers.is_none() {
            let account = reviewed_account(review);
            let verification = delivery::verify_expiring(mail, &account).await?;
            (Some(account), Some(verification))
        } else {
            let account = bound_account(review, mail)?;
            delivery::verify(mail, &account, observation).await?;
            (Some(account), None)
        }
    } else {
        (None, None)
    };
    let claimed_at = std::time::Instant::now();
    let mut saving = None;
    let mut claimed = false;
    let admission = gate(&mut || {
        if std::mem::replace(&mut claimed, true) {
            return Err(unavailable());
        }
        ready.claim(
            root,
            mail,
            (verified.take(), verified_expiring.as_ref()),
            &clock,
            observed_clock,
            &mut saving,
        )
    });
    let Some(admission) = admission else {
        return Ok(json!({"status":"idle"}));
    };
    let goal = review.class.goal_id.to_string();
    let Admission { outcome, delivery } = match admission {
        Ok(admission) => admission,
        Err(refusal) => {
            if let Some(attempt) = &saving
                && let Ok(Some(closed)) = delivery::save_until_limit(root, claimed_at, || {
                    close_unconfirmed_claim(root, &goal, attempt)
                })
                .await
            {
                return Ok(closed);
            }
            return Err(refusal);
        }
    };
    if let Some((attempt, mut envelope)) = delivery {
        let observation = if envelope.authority.is_some() {
            // The campaign admission callback and its history writer have returned.
            envelope.retain_expiring_account(verified_expiring.ok_or_else(unavailable)?);
            mail.verify_expiring_admission(&envelope)?;
            observation
        } else {
            observation.claimed(&attempt.attempt_id)
        };
        let reply = delivery::dispatch(mail, envelope, observation).await;
        return delivery::save_until_limit(root, claimed_at, || {
            settle(root, &goal, &attempt, &reply)
        })
        .await;
    }
    Ok(outcome)
}

/// How often a waiting approval's check time is written again.
const CHECK_REFRESH_SECONDS: i64 = 60;

/// A worker turn considers every approval it can serve, whether or not a vacancy
/// is waiting. Record that, so that a person can tell the worker is running.
fn record_checks(root: &Path, at: i64, expiring_ready: impl Fn(&str) -> bool) -> Result<()> {
    let due: Vec<Mandate> = Store::new(root)
        .read_history(|conn| {
            if conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 2 {
                return Ok(Vec::new());
            }
            let mut open = readable_approvals(conn)?;
            open.retain(|mandate| {
                mandate.state == State::Active && mandate.review.draft.expires_at > at
            });
            Ok(open)
        })?
        .unwrap_or_default();
    let due: Vec<_> = due
        .into_iter()
        .filter(|mandate| {
            mandate.used < mandate.review.draft.max_attempts
                && checked_at(mandate, at)
                    .is_none_or(|checked| at.abs_diff(checked) >= CHECK_REFRESH_SECONDS as u64)
                && kind_can_send(&mandate.review.draft, || {
                    expiring_ready(&mandate.review.class.goal_id.to_string())
                })
        })
        .collect();
    if due.is_empty() {
        return Ok(());
    }
    Store::new(root).write_history(|tx| {
        for seen in &due {
            let mut mandate = load(tx, &seen.id)?;
            if mandate != *seen {
                continue;
            }
            let check = mandate.last_check.get_or_insert_with(|| json!({}));
            if !check.is_object() {
                *check = json!({});
            }
            check["checkedAt"] = json!(at);
            save(tx, &mandate)?;
        }
        Ok(())
    })
}

/// How many mail turns in a row could not read the application history of a profile.
static UNREAD_TURNS: Mutex<BTreeMap<PathBuf, u32>> = Mutex::new(BTreeMap::new());
/// From this such turn on, the worker asks for the repair of a stopped save.
const TURNS_BEFORE_REPAIR: u32 = 2;

fn history_reads(root: &Path) -> bool {
    let readable = Store::new(root).read_history(|_| Ok(())).is_ok();
    let unread = {
        let mut turns = UNREAD_TURNS.lock().unwrap_or_else(PoisonError::into_inner);
        if readable {
            turns.remove(root);
            0
        } else {
            let count = turns.entry(root.to_path_buf()).or_default();
            *count = count.saturating_add(1);
            *count
        }
    };
    if unread >= TURNS_BEFORE_REPAIR {
        // It leaves a save alone which is still being made.
        store::end_stopped_save(root);
    }
    readable
}

/// The runner supplies its own device/campaign admission fence around the
/// synchronous claim callback. No provider future runs under that fence.
/// No error leaves a mail turn: mail waits and the worker goes on.
pub(crate) async fn poll_ready(
    root: &Path,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let waiting = |reason: &str| json!({"status":"waiting","reason":reason});
    if !history_reads(root) {
        return Ok(waiting("history_unreadable"));
    }
    Ok(mail_turn(root, gate)
        .await
        .unwrap_or_else(|error| waiting(error.code)))
}

async fn mail_turn(
    root: &Path,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let expiring_ready = |goal: &str| Connections::new(root, goal).expiring_ready();
    // A check which cannot be recorded leaves the approval shown as not running.
    let _ = record_checks(root, time_now(), expiring_ready);
    let connected = |mandate: &Mandate| {
        let goal = mandate.review.class.goal_id.to_string();
        account_hold(&Connections::new(root, &goal), &mandate.review).is_none()
    };
    let selected = select_ready(root, time_now(), connected, |candidate| {
        let review = &candidate.mandate.review;
        kind_can_send(&review.draft, || {
            expiring_ready(&review.class.goal_id.to_string())
        })
    })?;
    poll_selected(root, selected, time_now, async |candidate, goal| {
        run_reading(
            root,
            candidate,
            &Connections::new(root, goal),
            campaign::source_check::dispatch_again,
            time_now,
            gate,
        )
        .await
    })
    .await
}

#[cfg(test)]
async fn poll_using(
    root: &Path,
    at: i64,
    poll: impl AsyncFnOnce(&Ready, &str) -> Result<Value>,
) -> Result<Value> {
    let selected = select_ready(root, at, |_| true, |_| true)?;
    poll_selected(root, selected, || at, poll).await
}

async fn poll_selected(
    root: &Path,
    selected: Next<Ready>,
    clock: impl Fn() -> i64,
    poll: impl AsyncFnOnce(&Ready, &str) -> Result<Value>,
) -> Result<Value> {
    let candidate = match selected {
        Next::Idle => return Ok(json!({"status":"idle"})),
        Next::Held => return Ok(json!({"status":"held","reason":"mail_authority_unavailable"})),
        Next::Ready(candidate) => candidate,
    };
    let goal = candidate.mandate.review.class.goal_id.to_string();
    poll(&candidate, &goal).await.or_else(|error| {
        let vacancy = (candidate.cursor, candidate.assessment_id);
        hold_failed(root, &candidate.mandate, Some(vacancy), error.code, clock())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::provider_connection_commands::tests::leave_a_stopped_connections_save;
    use crate::{
        career_documents, goal_agent::delivery::Lookup,
        vacancy_assessment::official_observation::OfficialIdentity,
    };
    use provider_connections::{config::ProviderStore, gmail::GmailAccount, vault::SecretRef};

    use provider_connections::campaign_fixture::Receiver;

    #[test]
    fn a_held_employer_does_not_consume_the_turn_of_another_goal() {
        let first = Uuid::new_v4();
        let other = Uuid::new_v4();
        let pending = [Some(first), None, Some(other), Some(first)];
        for _ in 0..2 {
            assert_eq!(
                first_runnable(pending, |goal| *goal != first),
                Next::Ready(other)
            );
        }
        assert_eq!(first_runnable(pending, |_| false), Next::Held);
        assert_eq!(first_runnable(pending, |_| true), Next::Ready(first));
        assert_eq!(first_runnable([None::<Uuid>], |_| true), Next::Idle);
    }

    #[test]
    fn a_failed_check_waits_a_minute_or_longer_each_time() {
        for failures in [1, 2, 9] {
            assert_eq!(hold_delay("account_unavailable", failures), 60);
        }
        let growing: Vec<_> = (1..=8)
            .map(|failures| hold_delay("vault_unavailable", failures) / 60)
            .collect();
        assert_eq!(growing, [1, 2, 4, 8, 16, 32, 60, 60]);
    }

    pub(crate) fn network_command(
        root: &Path,
        goal: Uuid,
        input: Value,
        receiver: &Receiver,
    ) -> Value {
        let id = goal.to_string();
        execute(
            root,
            serde_json::from_value(input).unwrap(),
            &Connections::with_receiver(root, &id, receiver),
            time_now(),
        )
        .unwrap()
    }

    /// The same command on a build which still offered approvals for one employer.
    pub(crate) fn network_earlier_command(
        root: &Path,
        goal: Uuid,
        input: Value,
        receiver: &Receiver,
    ) -> Value {
        let id = goal.to_string();
        execute(
            root,
            serde_json::from_value(input).unwrap(),
            &Connections::with_receiver(root, &id, receiver).offering_one_employer(),
            time_now(),
        )
        .unwrap()
    }

    pub(crate) fn network_status(root: &Path, goal: Uuid) -> Value {
        let id = goal.to_string();
        let installed = Connections::new(root, &id).expiring_ready();
        list(root, goal, time_now(), installed).unwrap()
    }

    pub(crate) async fn network_poll(root: &Path, receiver: &Receiver) -> Result<Value> {
        poll_using(root, time_now(), async |candidate, goal| {
            run(
                root,
                candidate,
                &Connections::with_receiver(root, goal, receiver),
                time_now,
                |claim| Some(claim()),
            )
            .await
        })
        .await
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn network_poll_legacy_fixture(
        root: &Path,
        receiver: &Receiver,
        phase: Option<private_sqlite::MailAdmissionPhase>,
    ) -> Result<Value> {
        poll_using(root, time_now(), async |candidate, goal| {
            let mail = Connections::legacy_transport_fixture(root, goal, receiver);
            let mail = match phase {
                Some(phase) => mail.with_admission_pause(phase),
                None => mail,
            };
            run(root, candidate, &mail, time_now, |claim| Some(claim())).await
        })
        .await
    }
    pub(crate) async fn no_remaining_delivery(root: &Path, at: i64) {
        let state = poll_using(root, at, async |_, _| {
            panic!("closed attempts must not reach a transport")
        })
        .await
        .unwrap();
        assert_eq!(state["status"], "idle");
    }

    /// Whether the ways to apply name this application under the approvals.
    fn listed_under_approvals(root: &Path, goal: Uuid, posting: &str, states: &[bool]) -> bool {
        use crate::goal_agent::application_ways::{Job, Listed, earlier};
        use crate::goal_agent::sent_applications::{self, Record};
        // Applications under Today lists it with the same state.
        let sent = sent_applications::read(root).unwrap();
        assert!(sent.unreadable_goals.is_empty());
        // Every recorded attempt and no other, the latest first.
        let listed: Vec<_> = sent
            .applications
            .iter()
            .filter(|row| row.record == Record::GmailApprovals)
            .map(|row| {
                assert!(row.goal_id == goal.to_string() && row.role.is_some());
                row.confirmed
            })
            .collect();
        assert_eq!(listed, states);
        let confirmed = states[0];
        let job = Job::posting(history::posting_key("greenhouse:synthetic", posting).unwrap());
        matches!(
            earlier(root, &job).applications.as_slice(),
            [Listed::GmailApprovals(sent)]
                if sent.goal_id == goal.to_string() && sent.confirmed == confirmed
        )
    }

    struct SyntheticMail {
        id: String,
        generation: String,
        messages: Mutex<Vec<Envelope>>,
    }

    /// Answers like `inner`, while another process starts to save the profile.
    struct AnswersDuringAnotherSave<'a> {
        inner: &'a SyntheticMail,
        root: &'a Path,
        refused: bool,
    }

    impl Mail for AnswersDuringAnotherSave<'_> {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            self.inner.account(id, generation)
        }

        async fn send(&self, envelope: Envelope) -> MailResult {
            let answer = self.inner.send(envelope).await;
            crate::goal_agent::tests::save_elsewhere(self.root);
            if self.refused {
                MailResult::NotSent
            } else {
                // The first synthetic reply is lost, so answer in its place.
                drop(answer);
                MailResult::Sent("synthetic-gmail-receipt".into())
            }
        }

        async fn reconcile(&self, lookup: Lookup) -> MailResult {
            self.inner.reconcile(lookup).await
        }
    }

    /// Answers like `inner`, after another process died in the middle of a save.
    struct AnswersBesideAStoppedSave<'a> {
        inner: &'a SyntheticMail,
        root: &'a Path,
        cut: crate::stopped_save::tests::Cut,
    }

    impl Mail for AnswersBesideAStoppedSave<'_> {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            self.inner.account(id, generation)
        }

        async fn send(&self, envelope: Envelope) -> MailResult {
            drop(self.inner.send(envelope).await);
            crate::goal_agent::tests::leave_a_stopped_save(self.root, self.cut);
            // The first synthetic reply is lost, so answer in its place.
            MailResult::Sent("synthetic-gmail-receipt".into())
        }

        async fn reconcile(&self, lookup: Lookup) -> MailResult {
            self.inner.reconcile(lookup).await
        }
    }

    /// Ten more turns by two workers on one profile reach nobody a second time.
    async fn no_second_message(root: &Path, workers: [&SyntheticMail; 2], from: i64, sent: usize) {
        for turn in 0..10 {
            let at = from + turn * 300;
            let clock = || at;
            if let Some(ready) = next_ready(root, at).unwrap() {
                let worker = workers[usize::try_from(turn % 2).unwrap()];
                run(root, &ready, worker, clock, |claim| Some(claim()))
                    .await
                    .unwrap();
            }
        }
        let recipients: Vec<_> = workers
            .iter()
            .flat_map(|worker| {
                let messages = worker.messages.lock().unwrap();
                messages
                    .iter()
                    .map(|message| message.recipient.clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        let distinct: std::collections::HashSet<_> = recipients.iter().collect();
        assert_eq!(distinct.len(), recipients.len());
        assert!(recipients.len() >= sent);
    }

    impl Mail for SyntheticMail {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            if id != self.id || generation != self.generation {
                return Err(AgentError::new("account_changed"));
            }
            Ok(Account {
                id: id.into(),
                generation: generation.into(),
                label: "sender@example.invalid".into(),
                sender_key: "synthetic-sender".into(),
            })
        }

        async fn verify(&self, _: &Account) -> Result<()> {
            tokio::task::yield_now().await;
            Ok(())
        }

        async fn send(&self, envelope: Envelope) -> MailResult {
            let mut messages = self.messages.lock().unwrap();
            messages.push(envelope);
            if messages.len() == 1 {
                MailResult::Uncertain
            } else {
                MailResult::Sent("synthetic-gmail-receipt".into())
            }
        }

        async fn reconcile(&self, _: Lookup) -> MailResult {
            MailResult::Uncertain
        }
    }

    /// Takes the message like `inner` and never answers.
    struct NeverAnswers<'a> {
        inner: &'a SyntheticMail,
    }

    impl Mail for NeverAnswers<'_> {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            self.inner.account(id, generation)
        }

        async fn send(&self, envelope: Envelope) -> MailResult {
            drop(self.inner.send(envelope).await);
            std::future::pending().await
        }

        async fn reconcile(&self, lookup: Lookup) -> MailResult {
            self.inner.reconcile(lookup).await
        }
    }

    fn import_cv(root: &Path, bytes: &[u8]) -> career_documents::StoredDocument {
        let inspected = career_documents::inspect("synthetic-cv.pdf", bytes.to_vec()).unwrap();
        DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap()
    }

    fn document_counts(root: &Path, mail: &SyntheticMail) -> (i64, i64, i64, usize) {
        let (grants, attempts, reservations) = Store::new(root)
            .read_history(|db| {
                Ok(db.query_row(
                    "SELECT (SELECT count(*) FROM gmail_mandates),
                        (SELECT count(*) FROM gmail_mandate_attempts),
                        (SELECT count(*) FROM submission_sources)",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?)
            })
            .unwrap()
            .unwrap();
        (
            grants,
            attempts,
            reservations,
            mail.messages.lock().unwrap().len(),
        )
    }

    fn check_readable_changed_original(
        root: &Path,
        goal: Uuid,
        at: i64,
        mail: &SyntheticMail,
        review: &Value,
    ) {
        let document = &review["review"]["draft"]["document"];
        let version = document["fileVersionId"].as_str().unwrap();
        let length = &review["review"]["documentBytes"];
        let db = Connection::open(root.join("career-documents.sqlite3")).unwrap();
        let original: Vec<u8> = db
            .query_row(
                "SELECT bytes FROM document_versions WHERE version_id=?1",
                [version],
                |row| row.get(0),
            )
            .unwrap();
        let mut changed = original.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert_eq!(changed.len(), original.len());
        assert_ne!(store::sha_hex(&changed), store::sha_hex(&original));
        let library = DocumentStore::new(root);
        for number in 0..99 {
            let note = career_documents::inspect(
                "synthetic-notes.txt",
                format!("Synthetic notes {number}").into_bytes(),
            )
            .unwrap();
            library
                .import(
                    &note,
                    &note.metadata().token,
                    &note.metadata().content_digest,
                    "narrative",
                    None,
                    &new_id(),
                )
                .unwrap();
        }
        let mut other = import_cv(root, b"%PDF-1.7\nSynthetic same-name replacement");
        assert_eq!(document["filename"], other.filename);
        assert_ne!(version, other.file_version_id);
        let shared_prefix_version = format!("{}{}", &version[..8], &other.file_version_id[8..]);
        assert_ne!(shared_prefix_version, version);
        assert_eq!(
            db.execute(
                "UPDATE document_versions SET version_id=?2 WHERE version_id=?1",
                params![other.file_version_id, shared_prefix_version]
            )
            .unwrap(),
            1
        );
        other.file_version_id = shared_prefix_version;
        let readable = || {
            let first = library.list_documents(None).unwrap();
            let later = library
                .list_documents(first.next_before.as_deref())
                .unwrap();
            assert_eq!(first.documents.len(), 100);
            assert_eq!(later.documents.len(), 1);
            assert!(later.next_before.is_none());
            (json!(first), json!(later))
        };
        let pages = readable();
        let alternative_row = &pages.0["documents"][0];
        let selected_row = &pages.1["documents"][0];
        assert_eq!(alternative_row["fileVersionId"], other.file_version_id);
        assert_eq!(selected_row["fileVersionId"], version);
        assert_eq!(selected_row["byteLength"], *length);
        assert_eq!(selected_row["contentDigest"], document["contentDigest"]);
        for row in [alternative_row, selected_row] {
            assert_eq!(row["origin"], "provided");
            assert_eq!(row["filename"], document["filename"]);
        }
        let baseline = document_counts(root, mail);
        let invoke = |input: Value| execute(root, serde_json::from_value(input).unwrap(), mail, at);
        let verify = || {
            invoke(json!({"version":1,"goalId":goal,"action":"verify_original",
            "document":document,"byteLength":length}))
        };
        let expected = verify().unwrap();
        assert_eq!(
            expected,
            json!({"version":1,"status":"original_verified","document":{
                "fileVersionId":version,"filename":document["filename"],
                "contentDigest":document["contentDigest"],"byteLength":length,"origin":"provided",
            }})
        );
        let authorize = || {
            invoke(
                json!({"version":1,"goalId":goal,"action":"authorize","requestId":new_id(),
            "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            )
        };
        db.execute(
            "UPDATE document_versions SET bytes=?2 WHERE version_id=?1",
            params![version, changed],
        )
        .unwrap();
        assert_eq!(readable(), pages);
        for _ in 0..2 {
            assert_eq!(verify().unwrap_err().code, "stale_packet");
        }
        assert_eq!(authorize().unwrap_err().code, "stale_packet");
        let mut draft = review["review"]["draft"].clone();
        assert_eq!(
            invoke(
                json!({"version":1,"goalId":goal,"action":"review","requestId":new_id(),
            "draft":draft})
            )
            .unwrap_err()
            .code,
            "stale_packet"
        );
        assert_eq!(document_counts(root, mail), baseline);
        db.execute(
            "UPDATE document_versions SET bytes=?2 WHERE version_id=?1",
            params![version, original],
        )
        .unwrap();
        assert_eq!(verify().unwrap(), expected);
        for (field, wrong) in [
            ("filename", json!("different.pdf")),
            ("fileVersionId", json!(new_id())),
            ("contentDigest", json!("f".repeat(64))),
        ] {
            draft["document"] = document.clone();
            draft["document"][field] = wrong;
            assert_eq!(
                invoke(
                    json!({"version":1,"goalId":goal,"action":"review","requestId":new_id(),
                "draft":draft})
                )
                .unwrap_err()
                .code,
                "stale_packet"
            );
        }
        assert_eq!(
            invoke(
                json!({"version":1,"goalId":goal,"action":"verify_original","document":document,
            "byteLength":original.len() + 1})
            )
            .unwrap_err()
            .code,
            "stale_packet"
        );
        assert_eq!(document_counts(root, mail), baseline);
    }

    fn remove_retained_original(root: &Path, document: &Value) {
        let version = document["fileVersionId"].as_str().unwrap();
        let db = Connection::open(root.join("career-documents.sqlite3")).unwrap();
        assert_eq!(
            db.execute(
                "DELETE FROM document_versions WHERE version_id=?1",
                [version]
            )
            .unwrap(),
            1
        );
        let has_origins: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='document_origins')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        if has_origins {
            assert_eq!(
                db.execute(
                    "DELETE FROM document_origins WHERE version_id=?1",
                    [version]
                )
                .unwrap(),
                1
            );
        }
    }

    fn review_replacement_after_original_is_unavailable(
        root: &Path,
        goal: Uuid,
        at: i64,
        mail: &SyntheticMail,
        approval: &Value,
    ) -> String {
        let id = approval["id"].as_str().unwrap();
        let baseline = document_counts(root, mail);
        let invoke = |input: Value| execute(root, serde_json::from_value(input).unwrap(), mail, at);
        let mut draft = approval["review"]["draft"].clone();
        let review = |draft: &Value| {
            invoke(json!({"version":1,"goalId":goal,"action":"review",
            "requestId":new_id(),"draft":draft}))
        };
        assert_eq!(review(&draft).unwrap_err().code, "stale_packet");
        let alternative = DocumentStore::new(root)
            .list_documents(None)
            .unwrap()
            .documents
            .into_iter()
            .map(|entry| entry.document)
            .find(|entry| entry.filename == draft["document"]["filename"].as_str().unwrap())
            .unwrap();
        assert_ne!(
            draft["document"]["fileVersionId"],
            alternative.file_version_id
        );
        draft["document"] = json!({"fileVersionId":alternative.file_version_id,"filename":alternative.filename,
            "contentDigest":alternative.content_digest});
        let replacement = review(&draft).unwrap();
        assert_eq!(
            replacement["review"]["draft"]["document"],
            draft["document"]
        );
        assert_eq!(replacement["review"]["documentOrigin"], "provided");
        assert_eq!(document_counts(root, mail), baseline);
        let authorized = invoke(
            json!({"version":1,"goalId":goal,"action":"authorize","requestId":new_id(),
            "reviewId":replacement["review"]["id"],"reviewDigest":replacement["reviewDigest"]}),
        )
        .unwrap();
        assert_eq!(authorized["mandate"]["used"], 0);
        let after = list(root, goal, at, true).unwrap();
        let historical = after["mandates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        assert_eq!(historical, approval);
        assert_eq!(
            document_counts(root, mail),
            (baseline.0 + 1, baseline.1, baseline.2, baseline.3)
        );
        authorized["mandate"]["id"].as_str().unwrap().to_owned()
    }

    async fn check_original_at_claim(root: &Path, ready: &Ready, mail: &SyntheticMail, at: i64) {
        use crate::{
            campaign_materials::{FactChoice, Kind, Request, Reviews},
            profile_fact_store::ProfileFactStore,
            profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
        };
        let class = &ready.mandate.review.class;
        let original = &ready.mandate.review.draft.document;
        let adopted =
            matching::adopt_for_packet(root, class.campaign_id, ready.assessment_id).unwrap();
        let input = normalize(ConfirmationInput {
            request_id: new_id(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: "I prepared dough.".into(),
            source: "Synthetic work notes".into(),
        })
        .unwrap();
        let ConfirmationResult::Committed {
            current_fact: fact, ..
        } = ProfileFactStore::new(root).confirm(input).unwrap()
        else {
            panic!("expected a confirmed fact")
        };
        let reviews = Reviews::default();
        let review = reviews
            .review(
                root,
                Request {
                    operation_id: None,
                    campaign_id: Some(class.campaign_id),
                    panta_context_id: None,
                    assessment_id: ready.assessment_id,
                    selection: adopted.selection.clone(),
                    kind: Kind::Cv,
                    language: "en".into(),
                    facts: vec![FactChoice {
                        id: fact.id,
                        revision: fact.revision,
                        wording: fact.contribution,
                    }],
                    narrative: None,
                },
            )
            .unwrap();
        let generated = reviews.save(root, &review.operation).unwrap();
        let member = Member {
            role: Role::Cv,
            file_version_id: generated.file_version_id.clone(),
            filename: generated.filename.clone(),
            content_digest: generated.content_digest.clone(),
        };
        let individual = campaign_document_packet::Reviews::default();
        let packet = individual
            .review(
                root,
                class.campaign_id,
                ready.assessment_id,
                &adopted.selection,
                &[member],
            )
            .unwrap();
        let packet = individual.save(root, &packet.operation).unwrap();
        let (eligible, source) = ready.source(root, at).unwrap();
        assert_eq!(
            packet.members()[0].file_version_id,
            generated.file_version_id
        );
        let (_, verified) = campaign_document_packet::verify_for_claim(
            root,
            class.campaign_id,
            &packet.operation,
            &eligible,
            &source,
        )
        .unwrap();
        assert_eq!(verified[0].bytes.len(), generated.byte_length as usize);
        assert_eq!(store::sha_hex(&verified[0].bytes), generated.content_digest);
        assert_eq!(verified[0].member.filename, generated.filename);
        assert!(matches!(
            &verified[0].origin,
            DocumentOrigin::Generated { .. }
        ));

        let baseline = document_counts(root, mail);
        let invoke = |input: Value| execute(root, serde_json::from_value(input).unwrap(), mail, at);
        let review_input = |draft: &Draft| {
            invoke(json!({"version":1,"goalId":class.goal_id,
            "action":"review","requestId":new_id(),"draft":draft}))
        };
        let mut legacy = ready.mandate.clone();
        legacy.review.id = new_id();
        legacy.review.draft.document = Original {
            file_version_id: generated.file_version_id,
            filename: generated.filename,
            content_digest: generated.content_digest,
        };
        legacy.review.document_bytes = generated.byte_length as usize;
        legacy.review.document_origin = None;
        legacy.review_digest = digest(&legacy.review).unwrap();
        assert_eq!(
            review_input(&legacy.review.draft).unwrap_err().code,
            "original_required"
        );
        assert_eq!(
            invoke(
                json!({"version":1,"goalId":class.goal_id,"action":"verify_original",
                "document":legacy.review.draft.document,"byteLength":legacy.review.document_bytes})
            )
            .unwrap_err()
            .code,
            "original_required"
        );
        Store::new(root)
            .write_history(|tx| {
                tx.execute("INSERT INTO gmail_mandate_requests VALUES(?1,?2,?3)",
                params![legacy.review.id, "synthetic-legacy", encode(&json!({
                    "status":"review","review":legacy.review,"reviewDigest":legacy.review_digest,
                }))?])?;
                save(tx, &legacy)
            })
            .unwrap();
        assert_eq!(
            invoke(json!({"version":1,"goalId":class.goal_id,
            "action":"authorize","requestId":new_id(),"reviewId":legacy.review.id,
            "reviewDigest":legacy.review_digest}))
            .unwrap_err()
            .code,
            "original_required"
        );
        let legacy_ready = Ready {
            mandate: legacy,
            cursor: ready.cursor,
            assessment_id: ready.assessment_id,
        };
        let held = poll_using(root, at, async |candidate, _| {
            assert_eq!(candidate.assessment_id, legacy_ready.assessment_id);
            run(root, &legacy_ready, mail, || at, |claim| Some(claim())).await
        })
        .await
        .unwrap();
        assert_eq!(held["reason"], "original_required");
        assert_eq!(document_counts(root, mail), baseline);
        assert_eq!(
            list(root, class.goal_id, at, true).unwrap()["mandates"][0]["used"],
            ready.mandate.used
        );
        Store::new(root)
            .write_history(|tx| save(tx, &ready.mandate))
            .unwrap();

        let db = Connection::open(root.join("career-documents.sqlite3")).unwrap();
        let id = &original.file_version_id;
        let saved: Vec<u8> = db
            .query_row(
                "SELECT bytes FROM document_versions WHERE version_id=?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        let mut changed = saved.clone();
        *changed.last_mut().unwrap() ^= 1;
        enum OriginalChange {
            DifferentBytes,
            MissingVersion,
            UnknownOrigin,
        }
        let hidden_version = new_id();
        let change_bytes = "UPDATE document_versions SET bytes=?2 WHERE version_id=?1";
        let change_version = "UPDATE document_versions SET version_id=?2 WHERE version_id=?1";
        for change in [
            OriginalChange::DifferentBytes,
            OriginalChange::MissingVersion,
            OriginalChange::UnknownOrigin,
        ] {
            let affected = match change {
                OriginalChange::DifferentBytes => db.execute(change_bytes, params![id, changed]),
                OriginalChange::MissingVersion => {
                    db.execute(change_version, params![id, hidden_version])
                }
                OriginalChange::UnknownOrigin => {
                    db.execute("DELETE FROM document_origins WHERE version_id=?1", [id])
                }
            };
            assert_eq!(affected.unwrap(), 1);
            assert_eq!(
                review_input(&ready.mandate.review.draft).unwrap_err().code,
                "stale_packet"
            );
            assert_eq!(
                invoke(json!({"version":1,"goalId":class.goal_id,"action":"authorize","requestId":new_id(),
                    "reviewId":ready.mandate.review.id,"reviewDigest":ready.mandate.review_digest}))
                    .unwrap_err().code,
                "stale_packet"
            );
            let held = poll_using(root, at, async |candidate, _| {
                run(root, candidate, mail, || at, |claim| Some(claim())).await
            })
            .await
            .unwrap();
            assert_eq!(held["reason"], "stale_packet");
            assert_eq!(document_counts(root, mail), baseline);
            let current = Store::new(root)
                .read_history(|conn| load(conn, &ready.mandate.id))
                .unwrap()
                .unwrap();
            assert_eq!(current.used, ready.mandate.used);
            assert_eq!(current.review, ready.mandate.review);
            let restored = match change {
                OriginalChange::DifferentBytes => db.execute(change_bytes, params![id, saved]),
                OriginalChange::MissingVersion => {
                    db.execute(change_version, params![hidden_version, id])
                }
                OriginalChange::UnknownOrigin => db.execute(
                    "INSERT INTO document_origins(version_id,kind) VALUES(?1,'provided')",
                    [id],
                ),
            };
            assert_eq!(restored.unwrap(), 1);
            Store::new(root)
                .write_history(|tx| save(tx, &ready.mandate))
                .unwrap();
        }
    }

    /// A second profile with the same records, to try one decision on its own.
    fn copy_profile(root: &Path) -> tempfile::TempDir {
        fn copy(from: &Path, to: &Path) {
            for entry in std::fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let target = to.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    std::fs::create_dir(&target).unwrap();
                    copy(&entry.path(), &target);
                } else {
                    std::fs::copy(entry.path(), target).unwrap();
                }
            }
        }
        let profile = tempfile::tempdir().unwrap();
        copy(root, profile.path());
        profile
    }

    fn exclude(root: &Path, goal: Uuid, name: &str, domain: Option<&str>) {
        employer_exclusions::execute(
            root,
            employer_exclusions::Input::Add {
                goal_id: goal.to_string(),
                name: name.into(),
                domain: domain.map(str::to_owned),
                all_goals: false,
                vacancy_id: None,
                include_board: false,
            },
        )
        .unwrap();
    }

    async fn a_disconnected_account_holds_its_approvals(
        root: &Path,
        goal: Uuid,
        mail: &SyntheticMail,
    ) {
        let saved = |generation: &str| GmailAccount {
            id: Uuid::parse_str(&mail.id).unwrap(),
            generation: Uuid::parse_str(generation).unwrap(),
            google_subject: "synthetic-subject".into(),
            label: "sender@example.invalid".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        };
        for signed_in_again in [false, true] {
            let profile = copy_profile(root);
            let root = profile.path();
            let catalog = root.join(crate::provider_connection_commands::CATALOG);
            let owner = goal.to_string();
            let open_row = |status: &str, holding: Option<&str>| {
                let listed = execute(
                    root,
                    serde_json::from_value(json!({"version":1,"action":"list","goalId":goal}))
                        .unwrap(),
                    &Connections::new(root, &owner),
                    time_now(),
                )
                .unwrap();
                let rows = listed["mandates"].as_array().unwrap();
                let open: Vec<_> = rows
                    .iter()
                    .filter(|row| row["status"] != "revoked")
                    .collect();
                assert!(!open.is_empty());
                for row in open {
                    assert_eq!(row["status"], status);
                    assert_eq!(row["holdReason"].as_str(), holding);
                }
            };
            let mut store = ProviderStore::open(&catalog).unwrap();
            store.save_gmail(&saved(&mail.generation), None).unwrap();
            // A full turn with this account saved would ask Google.
            record_checks(root, time_now(), |_| false).unwrap();
            open_row("active", None);
            // Another saved connection which cannot be read holds nothing.
            let other = rusqlite::Connection::open(&catalog).unwrap();
            other
                .execute(
                    "INSERT INTO provider_connections VALUES ('other','other',1,'{}')",
                    [],
                )
                .unwrap();
            open_row("active", None);
            other
                .execute("DELETE FROM provider_connections", [])
                .unwrap();
            drop(other);
            leave_a_stopped_connections_save(&catalog);
            open_row("active", None);
            // The account choices of a new approval end a stopped save too.
            leave_a_stopped_connections_save(&catalog);
            let choices = Connections::new(root, &owner).choices().unwrap();
            assert_eq!(
                serde_json::to_value(choices).unwrap()["accounts"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            if signed_in_again {
                let previous = Uuid::parse_str(&mail.generation).unwrap();
                store.save_gmail(&saved(&new_id()), Some(previous)).unwrap();
            } else {
                let generation = Uuid::parse_str(&mail.generation).unwrap();
                store
                    .disable_gmail(Uuid::parse_str(&mail.id).unwrap(), generation)
                    .unwrap();
            }
            drop(store);
            let connections = std::fs::read(&catalog).unwrap();
            // The worker ends a stopped save by itself and passes the approval over.
            leave_a_stopped_connections_save(&catalog);
            let turn = poll_ready(root, |_| panic!("no claim without the account"))
                .await
                .unwrap();
            assert_eq!(turn["status"], "idle");
            let mut journal = catalog.clone().into_os_string();
            journal.push("-journal");
            assert!(!Path::new(&journal).exists());
            open_row("held", Some("account_disconnected"));
            assert_eq!(std::fs::read(&catalog).unwrap(), connections);
            std::fs::write(&catalog, b"not a database").unwrap();
            open_row("held", Some("account_unreadable"));
        }
    }

    /// A trouble at Gmail keeps the approval at its vacancy, says so while the
    /// check is recent, and ends no worker.
    async fn a_trouble_at_gmail_holds_the_approval(root: &Path, goal: Uuid, at: i64) {
        for reason in [
            "account_unavailable",
            "sign_in_refused",
            "vault_unavailable",
        ] {
            let profile = copy_profile(root);
            let root = profile.path();
            let before = next_ready(root, at).unwrap().unwrap();
            let turn = poll_using(root, at, async |_, _| Err(AgentError::new(reason)))
                .await
                .unwrap();
            assert_eq!(turn["status"], "held");
            assert_eq!(turn["reason"], reason);
            let saved = Store::new(root)
                .read_history(|db| load(db, &before.mandate.id))
                .unwrap()
                .unwrap();
            assert_eq!(saved.cursor, before.mandate.cursor);
            assert_eq!(saved.used, before.mandate.used);
            assert!(saved.next_at > at);
            let row = |when| {
                let listed = list(root, goal, when, false).unwrap();
                let rows = listed["mandates"].as_array().unwrap();
                rows.iter()
                    .find(|row| row["id"] == before.mandate.id.as_str())
                    .unwrap()
                    .clone()
            };
            let now = time_now();
            assert_eq!(row(now)["status"], "held");
            assert_eq!(row(now)["holdReason"], reason);
            // A worker which has stopped leaves no time for a new try.
            assert_eq!(row(now + 600)["status"], "not_running");
        }
    }

    fn saved_approval(root: &Path, id: &str) -> Mandate {
        Store::new(root)
            .read_history(|db| load(db, id))
            .unwrap()
            .unwrap()
    }

    fn listed_approval(listed: &Value, id: &str) -> Value {
        let rows = listed["mandates"].as_array().unwrap();
        rows.iter().find(|row| row["id"] == id).unwrap().clone()
    }

    /// Change one stored record behind the back of Kareero.
    fn damage(root: &Path, file: &str, sql: &str, id: &str) {
        let db = Connection::open(root.join(file)).unwrap();
        assert!(db.execute(sql, [id]).unwrap() > 0);
    }

    /// Turns of the worker at one time, each through its own selection, until no
    /// approval is due.
    async fn turns(root: &Path, mail: &SyntheticMail, at: i64) {
        for _ in 0..12 {
            let selected = select_ready(root, at, |_| true, |_| true).unwrap();
            if matches!(selected, Next::Idle) {
                return;
            }
            poll_selected(
                root,
                selected,
                || at,
                async |candidate, _| run(root, candidate, mail, || at, |claim| Some(claim())).await,
            )
            .await
            .unwrap();
        }
    }

    /// One turn for `approval`, whose check fails with `code`.
    async fn fail_a_check(root: &Path, approval: &str, code: &'static str, at: i64) {
        let selected = select_ready(root, at, |mandate| mandate.id == approval, |_| true).unwrap();
        assert!(matches!(selected, Next::Ready(_)));
        let turn = poll_selected(
            root,
            selected,
            || at,
            async |_, _| Err(AgentError::new(code)),
        )
        .await
        .unwrap();
        assert_eq!(turn["reason"], code);
    }

    /// Let `approval` pass the vacancies which are not for it, up to its own.
    async fn reach_own_vacancy(root: &Path, approval: &str, mail: &SyntheticMail, at: i64) {
        for _ in 0..12 {
            let Next::Ready(ready) =
                select_ready(root, at, |mandate| mandate.id == approval, |_| true).unwrap()
            else {
                break;
            };
            if ready.source(root, at).is_ok() {
                return;
            }
            poll_selected(
                root,
                Next::Ready(ready),
                || at,
                async |candidate, _| run(root, candidate, mail, || at, |claim| Some(claim())).await,
            )
            .await
            .unwrap();
        }
        panic!("the approval has no vacancy of its own");
    }

    /// Turns for `approval` until it claims, then a failure of that same check.
    async fn fail_after_claim(root: &Path, approval: &str, mail: &SyntheticMail, at: i64) {
        for _ in 0..12 {
            let selected =
                select_ready(root, at, |mandate| mandate.id == approval, |_| true).unwrap();
            poll_selected(
                root,
                selected,
                || at,
                async |candidate, _| {
                    let turn = run(root, candidate, mail, || at, |claim| Some(claim())).await?;
                    if turn["status"] == "uncertain" {
                        Err(unavailable())
                    } else {
                        Ok(turn)
                    }
                },
            )
            .await
            .unwrap();
            if !mail.messages.lock().unwrap().is_empty() {
                return;
            }
        }
        panic!("the approval reached no claim");
    }

    /// One due check of one approval, with its claim.
    async fn check_once(root: &Path, approval: &str, mail: &SyntheticMail, at: i64) -> Value {
        let selected = select_ready(root, at, |mandate| mandate.id == approval, |_| true).unwrap();
        poll_selected(
            root,
            selected,
            || at,
            async |candidate, _| run(root, candidate, mail, || at, |claim| Some(claim())).await,
        )
        .await
        .unwrap()
    }

    /// Overwrite one page in the middle of the long filler of one saved value, so that
    /// only reading that value fails.
    fn damage_filler_page(file: &Path) {
        use std::io::{Seek, SeekFrom, Write};
        let size: i64 = Connection::open(file)
            .unwrap()
            .query_row("PRAGMA page_size", [], |row| row.get(0))
            .unwrap();
        let size = usize::try_from(size).unwrap();
        let bytes = std::fs::read(file).unwrap();
        let page = bytes
            .chunks(size)
            .position(|page| page.iter().filter(|byte| **byte == b'#').count() > size - 8)
            .unwrap();
        let mut file = std::fs::OpenOptions::new().write(true).open(file).unwrap();
        file.seek(SeekFrom::Start((page * size) as u64)).unwrap();
        file.write_all(&vec![0xff; size]).unwrap();
    }

    /// Overwrite the first page of one table, so that only reading it fails.
    fn damage_table_page(file: &Path, table: &str) {
        use std::io::{Seek, SeekFrom, Write};
        let db = Connection::open(file).unwrap();
        let (size, page): (i64, i64) = db
            .query_row(
                "SELECT page_size,rootpage FROM pragma_page_size,sqlite_schema WHERE name=?1",
                [table],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let (size, page) = (size.unsigned_abs(), page.unsigned_abs());
        drop(db);
        let mut bytes = std::fs::OpenOptions::new().write(true).open(file).unwrap();
        bytes.seek(SeekFrom::Start((page - 1) * size)).unwrap();
        bytes.write_all(&vec![0xff; size as usize]).unwrap();
    }

    /// Change the last character of one saved identifier in an index, so that the
    /// record looks absent although reading its page succeeds.
    fn hide_from_index(file: &Path, index: &str, id: &str) {
        use std::io::{Seek, SeekFrom, Write};
        let db = Connection::open(file).unwrap();
        let (size, page): (i64, i64) = db
            .query_row(
                "SELECT page_size,rootpage FROM pragma_page_size,sqlite_schema WHERE name=?1",
                [index],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let size = usize::try_from(size).unwrap();
        let start = (usize::try_from(page).unwrap() - 1) * size;
        drop(db);
        let bytes = std::fs::read(file).unwrap();
        let found = bytes[start..start + size]
            .windows(id.len())
            .position(|window| window == id.as_bytes())
            .unwrap();
        let last = start + found + id.len() - 1;
        let mut out = std::fs::OpenOptions::new().write(true).open(file).unwrap();
        out.seek(SeekFrom::Start(last as u64)).unwrap();
        out.write_all(if bytes[last] == b'0' { b"1" } else { b"0" })
            .unwrap();
        drop(out);
        let sound: String = Connection::open(file)
            .unwrap()
            .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))
            .unwrap();
        assert!(sound != "ok");
    }

    /// Whatever cannot be checked holds its own approval, says so and leaves the
    /// other one sending.
    async fn a_failed_check_holds_only_its_approval(
        root: &Path,
        goal: Uuid,
        first: &str,
        mail: &SyntheticMail,
        at: i64,
    ) {
        let synthetic = || SyntheticMail {
            id: mail.id.clone(),
            generation: mail.generation.clone(),
            messages: Mutex::default(),
        };
        let recipients = |mail: &SyntheticMail| {
            let messages = mail.messages.lock().unwrap();
            messages
                .iter()
                .map(|message| message.recipient.clone())
                .collect::<Vec<_>>()
        };
        let other = "hire@second.example.invalid";

        for damaged in ["json_set(record,'$.unread',1)", "'not a record'"] {
            let profile = copy_profile(root);
            let root = profile.path();
            let sql = format!("UPDATE gmail_mandates SET record={damaged} WHERE id=?1");
            damage(root, "goal-agent.sqlite3", &sql, first);
            let stored = || {
                Store::new(root)
                    .read_history(|db| {
                        Ok(db.query_row(
                            "SELECT record FROM gmail_mandates WHERE id=?1",
                            [first],
                            |row| row.get::<_, String>(0),
                        )?)
                    })
                    .unwrap()
                    .unwrap()
            };
            let left = stored();
            let sent = synthetic();
            turns(root, &sent, at).await;
            record_checks(root, at + 120, |_| true).unwrap();
            assert!(recipients(&sent) == [other]);
            assert!(stored() == left);
            let listed = list(root, goal, at, true).unwrap();
            assert_eq!(listed["mandates"].as_array().unwrap().len(), 1);
            assert_eq!(listed["unreadable"][0]["id"], first);
            assert!(listed["unreadable"][0]["campaignId"].is_string());
        }

        // A record which does not decode, and one which is not even text.
        for damaged in ["'{}'", "CAST(x'ff' AS TEXT)"] {
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            turns(root, &sent, at).await;
            let sql =
                format!("UPDATE gmail_mandate_attempts SET record={damaged} WHERE mandate=?1");
            damage(root, "goal-agent.sqlite3", &sql, first);
            let row = listed_approval(&list(root, goal, at, true).unwrap(), first);
            assert_eq!(row["attempts"].as_array().unwrap().len(), 1);
            assert_eq!(row["attempts"][0]["status"], "unreadable");
            assert!(row["attempts"][0]["attemptId"].is_string());
            assert_eq!(row["used"], 1);
            // Its vacancy stays taken and it goes on only with another one.
            let before = recipients(&sent).len();
            turns(root, &sent, at + 1900).await;
            assert_eq!(recipients(&sent).len(), before);
        }

        {
            // Rows which are not JSON, in the searches of this and another plan.
            let profile = copy_profile(root);
            let root = profile.path();
            let campaigns = Connection::open(root.join("campaigns.sqlite3")).unwrap();
            campaigns
                .execute_batch(
                    "INSERT INTO requests VALUES('unread','unread','not a record');
                     INSERT INTO campaigns VALUES('unread',1,'not a record',0,0);
                     INSERT INTO attempts SELECT 'stray',campaign,revision,due+2,started,
                       status,'{\"postings\":[\"not a posting\"]}' FROM attempts
                       WHERE status='completed' LIMIT 1;
                     INSERT INTO attempts SELECT 'unread',campaign,revision,due+1,started,
                       status,'not a record' FROM attempts LIMIT 1;",
                )
                .unwrap();
            drop(campaigns);
            let sent = synthetic();
            turns(root, &sent, at).await;
            assert!(recipients(&sent) == ["cv@first.example.invalid", other]);
            let listed = list(root, goal, at, true).unwrap();
            assert_eq!(listed["unreadableSearchRecords"], 1);
            assert_eq!(listed["campaigns"].as_array().unwrap().len(), 1);
        }

        for (reason, delays) in [
            ("account_unavailable", [1, 1, 1, 1, 1]),
            ("account_changed", [1, 1, 1, 1, 1]),
            ("original_required", [1, 1, 1, 1, 1]),
            ("vault_unavailable", [1, 2, 4, 8, 16]),
            ("store_unavailable", [1, 2, 4, 8, 16]),
        ] {
            let profile = copy_profile(root);
            let root = profile.path();
            let before = saved_approval(root, first);
            let mut now = at;
            for (failures, minutes) in (1..).zip(delays) {
                fail_a_check(root, first, reason, now).await;
                // A reopened profile keeps the count and the delay.
                let reopened = copy_profile(root);
                let held = saved_approval(reopened.path(), first);
                assert_eq!(held.next_at, now + minutes * 60);
                assert_eq!(held.last_check.as_ref().unwrap()["failures"], failures);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                let row = listed_approval(&list(root, goal, now, true).unwrap(), first);
                assert_eq!(row["status"], "held");
                assert_eq!(row["holdReason"], reason);
                let early = select_ready(root, held.next_at - 1, |m| m.id == first, |_| true);
                assert!(matches!(early.unwrap(), Next::Idle));
                now = held.next_at;
            }
            // The other approval is served meanwhile.
            let sent = synthetic();
            turns(root, &sent, at + 10).await;
            assert!(recipients(&sent) == [other]);
            // Another reason starts counting again.
            fail_a_check(root, first, "unexpected", now).await;
            assert_eq!(saved_approval(root, first).next_at, now + 60);
        }

        {
            // An approval which changed after its selection gets no hold.
            let profile = copy_profile(root);
            let root = profile.path();
            let selected = select_ready(root, at, |mandate| mandate.id == first, |_| true).unwrap();
            record_checks(root, at + 600, |_| true).unwrap();
            let changed = saved_approval(root, first);
            poll_selected(root, selected, || at + 600, async |_, _| Err(unavailable()))
                .await
                .unwrap();
            assert!(saved_approval(root, first) == changed);
        }

        {
            // A locked store of saved vacancies is no fault of the vacancy.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let before = saved_approval(root, first);
            let lock = Connection::open(root.join("goal-vacancies.sqlite3")).unwrap();
            lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
            let selected = select_ready(root, at, |mandate| mandate.id == first, |_| true).unwrap();
            let turn = poll_selected(
                root,
                selected,
                || at,
                async |candidate, _| {
                    run(root, candidate, &sent, || at, |claim| Some(claim())).await
                },
            )
            .await
            .unwrap();
            drop(lock);
            assert_eq!(turn["reason"], "store_unavailable");
            let held = saved_approval(root, first);
            // A file which is only busy is not called damaged.
            assert!(held.last_check.as_ref().unwrap()["damaged"].is_null());
            assert_eq!((held.cursor, held.used), (before.cursor, before.used));
            turns(root, &sent, held.next_at).await;
            assert!(recipients(&sent).contains(&"cv@first.example.invalid".to_owned()));
        }

        {
            // A damaged page of another vacancy's search result passes nothing by.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let before = saved_approval(root, first);
            let file = root.join("campaigns.sqlite3");
            let db = Connection::open(&file).unwrap();
            db.execute_batch(
                "INSERT INTO attempts SELECT 'elsewhere',campaign,revision,due+3,started,status,
                   json_object('postings',json_array(),'filler',printf('%.*c',40000,'#'))
                   FROM attempts WHERE status='completed' LIMIT 1;",
            )
            .unwrap();
            drop(db);
            damage_filler_page(&file);
            let mut now = at;
            for _ in 0..VACANCY_TRIES {
                let outcome = check_once(root, first, &sent, now).await;
                assert_eq!(outcome["reason"], "store_unavailable");
                let held = saved_approval(root, first);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                // The person is told that it is damage.
                assert_eq!(held.last_check.as_ref().unwrap()["damaged"], true);
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        {
            // A damaged page of the index which finds a search result passes nothing by.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let before = saved_approval(root, first);
            damage_table_page(
                &root.join("campaigns.sqlite3"),
                "sqlite_autoindex_attempts_1",
            );
            let mut now = at;
            for _ in 0..=VACANCY_TRIES {
                let outcome = check_once(root, first, &sent, now).await;
                assert_eq!(outcome["reason"], "store_unavailable");
                let held = saved_approval(root, first);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        for index in ["sqlite_autoindex_attempts_1", "sqlite_autoindex_requests_1"] {
            // A record which its damaged index makes look absent passes nothing by.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let Next::Ready(ready) =
                select_ready(root, at, |mandate| mandate.id == first, |_| true).unwrap()
            else {
                panic!("the approval has no vacancy");
            };
            let file = root.join("campaigns.sqlite3");
            let mut id = ready.assessment_id.to_string();
            if index == "sqlite_autoindex_attempts_1" {
                id = Connection::open(&file)
                    .unwrap()
                    .query_row(
                        "SELECT json_extract(receipt,'$.assessment.binding.operationId')
                         FROM requests WHERE id=?1",
                        [&id],
                        |row| row.get(0),
                    )
                    .unwrap();
            }
            hide_from_index(&file, index, &id);
            let before = saved_approval(root, first);
            let mut now = at;
            for _ in 0..=VACANCY_TRIES {
                let outcome = check_once(root, first, &sent, now).await;
                assert_eq!(outcome["reason"], "store_unavailable");
                let held = saved_approval(root, first);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        {
            // A record of this vacancy which does not decode counts for nothing while
            // another part of the file is damaged.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let Next::Ready(ready) =
                select_ready(root, at, |mandate| mandate.id == first, |_| true).unwrap()
            else {
                panic!("the approval has no vacancy");
            };
            let file = root.join("campaigns.sqlite3");
            damage(
                root,
                "campaigns.sqlite3",
                "UPDATE requests SET receipt=json_set(receipt,'$.unread',1) WHERE id=?1",
                &ready.assessment_id.to_string(),
            );
            Connection::open(&file)
                .unwrap()
                .execute_batch(
                    "INSERT INTO attempts SELECT 'elsewhere',campaign,revision,due+3,started,
                       status,json_object('postings',json_array(),'filler',
                       printf('%.*c',40000,'#'))
                       FROM attempts WHERE status='completed' LIMIT 1;",
                )
                .unwrap();
            damage_filler_page(&file);
            let before = saved_approval(root, first);
            let mut now = at;
            for _ in 0..=VACANCY_TRIES {
                let outcome = check_once(root, first, &sent, now).await;
                assert_eq!(outcome["reason"], "store_unavailable");
                let held = saved_approval(root, first);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        {
            // Profile facts which cannot be read are never blamed on the vacancy.
            let profile = copy_profile(root);
            let root = profile.path();
            let before = saved_approval(root, first);
            std::fs::write(root.join("career-profile.sqlite3"), "not a database").unwrap();
            let sent = synthetic();
            let mut now = at;
            for _ in 0..VACANCY_TRIES {
                let selected =
                    select_ready(root, now, |mandate| mandate.id == first, |_| true).unwrap();
                let turn = poll_selected(
                    root,
                    selected,
                    || now,
                    async |candidate, _| {
                        run(root, candidate, &sent, || now, |claim| Some(claim())).await
                    },
                )
                .await
                .unwrap();
                assert_eq!(turn["reason"], "store_unavailable");
                let held = saved_approval(root, first);
                assert_eq!((held.cursor, held.used), (before.cursor, before.used));
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        {
            // A saved assessment whose identifier is damaged names no vacancy.
            let profile = copy_profile(root);
            let root = profile.path();
            let ready = next_ready(root, at).unwrap().unwrap();
            assert_eq!(ready.mandate.id, first);
            damage(
                root,
                "campaigns.sqlite3",
                "UPDATE requests SET id=CAST(x'ff' AS TEXT) WHERE id=?1",
                &ready.assessment_id.to_string(),
            );
            let sent = synthetic();
            turns(root, &sent, at).await;
            // The ones after it still qualify.
            assert!(recipients(&sent) == ["cv@first.example.invalid", other]);
            let listed = list(root, goal, at, true).unwrap();
            assert_eq!(listed["unreadableSearchRecords"], 1);
        }

        {
            // A hold from a search which failed ends when none finds a vacancy waiting.
            let profile = copy_profile(root);
            let root = profile.path();
            damage(
                root,
                "goal-agent.sqlite3",
                "UPDATE gmail_mandates SET record=json_set(record,'$.cursor',1000000) WHERE id=?1",
                first,
            );
            let saved = saved_approval(root, first);
            hold_failed(root, &saved, None, "store_unavailable", at).unwrap();
            let sent = synthetic();
            turns(root, &sent, at + 120).await;
            assert!(recipients(&sent) == [other]);
            let later = saved_approval(root, first).last_check.unwrap();
            assert_eq!(later["status"], "idle");
            let listed = list(root, goal, at + 120, true).unwrap();
            assert_ne!(listed_approval(&listed, first)["status"], "held");
        }

        {
            // A check which fails after its claim holds nothing and gives nothing back.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            fail_after_claim(root, first, &sent, at).await;
            let saved = saved_approval(root, first);
            assert_eq!(saved.used, 1);
            assert_eq!(saved.next_at, at + 30 * 60);
            assert_eq!(saved.last_check.unwrap()["status"], "uncertain");
            assert!(recipients(&sent) == ["cv@first.example.invalid"]);
        }

        for (file, sql, by_search) in [
            (
                "campaigns.sqlite3",
                "UPDATE requests SET receipt=json_set(receipt,'$.unread',CAST(x'ff' AS TEXT))
                 WHERE id=?1",
                false,
            ),
            (
                "campaigns.sqlite3",
                "UPDATE requests SET receipt=json_set(receipt,'$.unread',1) WHERE id=?1",
                false,
            ),
            (
                "campaigns.sqlite3",
                "UPDATE attempts SET evidence=json_set(evidence,'$.unread',1) WHERE id=?1",
                true,
            ),
            // The search result decodes, but no longer agrees with itself.
            (
                "campaigns.sqlite3",
                "UPDATE attempts SET evidence=json_set(evidence,
                   '$.postings[0].observation.title','Synthetic other title') WHERE id=?1",
                true,
            ),
        ] {
            let profile = copy_profile(root);
            let root = profile.path();
            let ready = next_ready(root, at).unwrap().unwrap();
            assert_eq!(ready.mandate.id, first);
            let mut id = ready.assessment_id.to_string();
            if by_search {
                let db = Connection::open(root.join("campaigns.sqlite3")).unwrap();
                id = db
                    .query_row(
                        "SELECT json_extract(receipt,'$.assessment.binding.operationId')
                         FROM requests WHERE id=?1",
                        [&id],
                        |row| row.get(0),
                    )
                    .unwrap();
            }
            damage(root, file, sql, &id);
            let sent = synthetic();
            let mut now = at;
            for turn in 1..=VACANCY_TRIES {
                let selected =
                    select_ready(root, now, |mandate| mandate.id == first, |_| true).unwrap();
                let outcome = poll_selected(
                    root,
                    selected,
                    || now,
                    async |candidate, _| {
                        run(root, candidate, &sent, || now, |claim| Some(claim())).await
                    },
                )
                .await
                .unwrap();
                assert_eq!(outcome["reason"], VACANCY_UNREADABLE);
                let held = saved_approval(root, first);
                let passed = turn == VACANCY_TRIES;
                assert_eq!(held.cursor == ready.cursor, passed);
                assert_eq!(held.used, 0);
                now = held.next_at;
            }
            let row = listed_approval(&list(root, goal, now, true).unwrap(), first);
            assert_eq!(row["lastCheck"]["passedUnreadable"], 1);
            assert!(recipients(&sent).is_empty());
            if !by_search {
                // The count stays with the approval through its later checks.
                turns(root, &sent, now).await;
                let later = saved_approval(root, first).last_check.unwrap();
                assert_eq!(later["passedUnreadable"], 1);
            }
        }

        for damaged in ["'{}'", "'not a record'", "CAST(x'ff' AS TEXT)"] {
            // A saved job which cannot be read while its store reads.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            reach_own_vacancy(root, first, &sent, at).await;
            let Next::Ready(ready) =
                select_ready(root, at, |mandate| mandate.id == first, |_| true).unwrap()
            else {
                panic!("the approval has no vacancy");
            };
            let vacancy = matching::adopt_for_packet(
                root,
                ready.mandate.review.class.campaign_id,
                ready.assessment_id,
            )
            .unwrap()
            .selection
            .vacancy_id;
            damage(
                root,
                "goal-vacancies.sqlite3",
                &format!("UPDATE vacancies SET record={damaged} WHERE vacancy_id=?1"),
                &vacancy,
            );
            let mut now = at;
            for turn in 1..=VACANCY_TRIES {
                let outcome = check_once(root, first, &sent, now).await;
                assert_eq!(outcome["reason"], VACANCY_UNREADABLE);
                let held = saved_approval(root, first);
                assert_eq!(held.cursor == ready.cursor, turn == VACANCY_TRIES);
                assert_eq!(held.used, 0);
                now = held.next_at;
            }
            assert!(recipients(&sent).is_empty());
        }

        {
            // An identifier which cannot be read leaves the page open.
            for (sql, examples_kept) in [
                (
                    "UPDATE requests SET receipt=json_set(receipt,
                       '$.assessment.binding.campaignId',7) WHERE id=?1",
                    true,
                ),
                (
                    "UPDATE requests SET receipt=json_set(receipt,
                       '$.assessment.binding.campaignId',CAST(x'ff' AS TEXT)) WHERE id=?1",
                    true,
                ),
                (
                    "INSERT INTO campaigns SELECT CAST(x'ff' AS TEXT),revision,plan,next_due,used
                    FROM campaigns LIMIT 1",
                    false,
                ),
            ] {
                let profile = copy_profile(root);
                let root = profile.path();
                let db = Connection::open(root.join("campaigns.sqlite3")).unwrap();
                if examples_kept {
                    let ready = next_ready(root, at).unwrap().unwrap();
                    assert_eq!(
                        db.execute(sql, [ready.assessment_id.to_string()]).unwrap(),
                        1
                    );
                } else {
                    db.execute_batch(sql).unwrap();
                }
                drop(db);
                let listed = list(root, goal, at, true).unwrap();
                assert_eq!(listed["mandates"].as_array().unwrap().len(), 2);
                assert_eq!(listed["campaigns"].as_array().unwrap().len(), 1);
            }
        }

        {
            // A damaged page inside a history which opens is not an unreadable history.
            let profile = copy_profile(root);
            let root = profile.path();
            damage_table_page(&root.join("goal-agent.sqlite3"), "gmail_mandates");
            assert_ne!(
                list(root, goal, at, true).unwrap_err().code,
                "history_unreadable"
            );
        }

        for cut in crate::stopped_save::tests::Cut::BOTH {
            let profile = copy_profile(root);
            let root = profile.path();
            crate::goal_agent::tests::leave_a_stopped_save(root, cut);
            let turn = || poll_ready(root, |_| panic!("no claim without a connection"));
            assert_eq!(turn().await.unwrap()["reason"], "history_unreadable");
            assert_eq!(
                list(root, goal, at, true).unwrap_err().code,
                "history_unreadable"
            );
            // The second turn in a row repairs the stopped save.
            assert_eq!(turn().await.unwrap()["reason"], "history_unreadable");
            assert_eq!(turn().await.unwrap()["status"], "idle");
            list(root, goal, at, true).unwrap();
        }
    }

    /// An approval for new employers waits beside one which cannot be read.
    async fn an_unread_approval_keeps_new_employers_waiting(
        root: &Path,
        goal: Uuid,
        [narrow, broad]: [&str; 2],
        mail: &SyntheticMail,
        at: i64,
    ) {
        let original = root;
        let profile = copy_profile(original);
        let root = profile.path();
        damage(
            root,
            "goal-agent.sqlite3",
            "UPDATE gmail_mandates SET record=json_set(record,'$.unread',1) WHERE id=?1",
            narrow,
        );
        let row = listed_approval(&list(root, goal, at, true).unwrap(), broad);
        assert_eq!(row["status"], "held");
        assert_eq!(row["holdReason"], APPROVAL_UNREADABLE);
        let sent = SyntheticMail {
            id: mail.id.clone(),
            generation: mail.generation.clone(),
            messages: Mutex::default(),
        };
        let turn = poll_using(root, at, async |candidate, _| {
            run(root, candidate, &sent, || at, |claim| Some(claim())).await
        })
        .await
        .unwrap();
        assert_eq!(turn["reason"], APPROVAL_UNREADABLE);
        assert!(sent.messages.lock().unwrap().is_empty());
        assert_eq!(saved_approval(root, broad).used, 0);
        let refused = execute(
            root,
            serde_json::from_value(json!({"version":1,"action":"control","goalId":goal,
                "requestId":new_id(),"mandateId":broad,"expectedRevision":1,"change":"pause"}))
            .unwrap(),
            &sent,
            at,
        );
        assert_eq!(refused.unwrap()["mandate"]["status"], "paused");

        // The employer of an earlier approval stays held beside one which cannot be read.
        let profile = copy_profile(original);
        let root = profile.path();
        damage(
            root,
            "goal-agent.sqlite3",
            "UPDATE gmail_mandates SET record=json_set(record,'$.unread',1) WHERE id=?1",
            broad,
        );
        let control = |revision: u64, change: &str| {
            execute(
                root,
                serde_json::from_value(json!({"version":1,"action":"control","goalId":goal,
                    "requestId":new_id(),"mandateId":narrow,"expectedRevision":revision,
                    "change":change}))
                .unwrap(),
                &sent,
                at,
            )
        };
        let mut ended = saved_approval(root, narrow);
        if ended.state != State::Revoked {
            control(ended.revision, "revoke").unwrap();
            ended = saved_approval(root, narrow);
        }
        assert_eq!(
            control(ended.revision, "include_employer")
                .unwrap_err()
                .code,
            "employer_approval_unreadable"
        );
        assert!(!saved_approval(root, narrow).employer_released);
    }

    /// The official source's answer about one of the two qualifying postings of
    /// the journey for new employers.
    fn posting_answer(board: &str, posting: &str, hours: &str, mailbox: &str) -> Reread {
        use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
        let observation = PostingObservation {
            source_url: format!("https://boards.greenhouse.io/{board}/jobs/{posting}"),
            api_url: format!("https://boards-api.greenhouse.io/v1/boards/{board}/jobs/{posting}"),
            tenant: board.into(),
            posting_id: posting.into(),
            title: "Synthetic bakery vacancy".into(),
            company_name: Some(format!("Synthetic {board}")),
            location: None,
            content: format!(
                "<h2>Schedule</h2><p>Weekly hours: {hours}</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2><p>To apply, email your CV to {mailbox}.</p>"
            ),
            response_sha256: "e".repeat(64),
            contact_hints: Vec::new(),
            reported_posting_url: None,
        };
        Reread::Answered(Box::new(campaign::RouteOutcome::Greenhouse(
            VerifyOutcome::Verified(Box::new(observation)),
        )))
    }

    fn unchanged() -> Reread {
        posting_answer(
            "first-new-bakery",
            "57",
            "20 hours",
            "cv@first.example.invalid",
        )
    }

    fn changed() -> Reread {
        posting_answer(
            "first-new-bakery",
            "57",
            "30 hours",
            "cv@first.example.invalid",
        )
    }

    fn unreachable_source() -> Reread {
        Reread::Answered(Box::new(campaign::RouteOutcome::Greenhouse(
            provider_connections::greenhouse::VerifyOutcome::Unavailable,
        )))
    }

    /// One turn for the vacancy which is next, with the answer the source gives
    /// if the posting is read. Returns the turn and how often it was read.
    async fn turn_reading(
        root: &Path,
        mail: &SyntheticMail,
        at: i64,
        answer: impl Fn() -> Reread,
    ) -> (Value, usize) {
        let reads = std::cell::Cell::new(0);
        let turn = poll_using(root, at, async |ready, _| {
            let read = |request| {
                reads.set(reads.get() + 1);
                assert!(matches!(request, RouteRequest::Greenhouse(_)));
                std::future::ready(answer())
            };
            run_reading(root, ready, mail, read, || at, |claim| Some(claim())).await
        })
        .await
        .unwrap();
        (turn, reads.get())
    }

    /// Save a check of the first qualifying posting, made at the time given.
    fn checked(root: &Path, at: i64, found: campaign::source_check::Found) {
        let identity = OfficialIdentity {
            authority: "greenhouse".into(),
            tenant: "first-new-bakery".into(),
            posting_id: "57".into(),
        };
        campaign::source_check::save_answer(root, &identity, at, found);
    }

    /// The same saved result once more under its own identifier, as a repeated
    /// search saves a posting which it finds again.
    fn save_again(root: &Path, assessment: Uuid) -> Uuid {
        let again = Uuid::new_v4();
        rusqlite::Connection::open(root.join("campaigns.sqlite3"))
            .unwrap()
            .execute_batch(&format!(
                "CREATE TEMP TABLE found AS SELECT * FROM requests WHERE id='{assessment}';
                 UPDATE found SET id='{again}',receipt=replace(receipt,'{assessment}','{again}');
                 INSERT INTO requests SELECT * FROM found;"
            ))
            .unwrap();
        again
    }

    /// One turn for a saved result of a posting, and how often it was read.
    async fn turn_for(
        root: &Path,
        approval: &str,
        assessment_id: Uuid,
        mail: &SyntheticMail,
        at: i64,
        answer: impl Fn() -> Reread,
    ) -> (Value, usize) {
        let ready = Ready {
            mandate: saved_approval(root, approval),
            cursor: 1_000_000,
            assessment_id,
        };
        let reads = std::cell::Cell::new(0);
        let read = |_| {
            reads.set(reads.get() + 1);
            std::future::ready(answer())
        };
        let turn = run_reading(root, &ready, mail, read, || at, |claim| Some(claim()))
            .await
            .unwrap();
        (turn, reads.get())
    }

    /// A posting which the imported history lists is named as an entry to
    /// review, also when a check found it changed or closed since.
    async fn an_imported_entry_is_named_for_review(
        root: &Path,
        goal: Uuid,
        approval: &str,
        (first, mail): (Uuid, &SyntheticMail),
        at: i64,
    ) {
        use campaign::source_check::Found;
        for found in [Found::Unchanged, Found::Changed, Found::Closed] {
            let profile = copy_profile(root);
            let root = profile.path();
            checked(root, at, found);
            let posting = history::posting_key("greenhouse:first-new-bakery", "57").unwrap();
            Store::new(root)
                .write_history(|tx| {
                    tx.execute(
                        "INSERT INTO history_rows VALUES ('synthetic','1','review_required',?1,NULL)",
                        [posting],
                    )?;
                    Ok(())
                })
                .unwrap();
            let sent = SyntheticMail {
                id: mail.id.clone(),
                generation: mail.generation.clone(),
                messages: Mutex::default(),
            };
            let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
            let case = format!("{found:?}");
            assert_eq!(
                turn["reason"], "application_history_requires_review",
                "{case}: {turn}"
            );
            assert_eq!(reads, 0, "{case}");
            assert!(sent.messages.lock().unwrap().is_empty(), "{case}");
            let listed = listed_approval(&list(root, goal, at, true).unwrap(), approval);
            assert_eq!(listed["used"], 0, "{case}");
            let passed = &listed["lastCheck"][SET_ASIDE];
            assert!(passed.as_array().is_none_or(Vec::is_empty), "{case}");
            assert_ne!(next_ready(root, at).unwrap().unwrap().assessment_id, first);
        }
    }

    /// The approval whose journey reaches an old read, and what each case of it needs.
    struct OldRead<'a> {
        root: &'a Path,
        goal: Uuid,
        approval: &'a str,
        vacancies: [Uuid; 2],
        mail: &'a SyntheticMail,
        at: i64,
    }

    impl OldRead<'_> {
        fn synthetic(&self) -> SyntheticMail {
            SyntheticMail {
                id: self.mail.id.clone(),
                generation: self.mail.generation.clone(),
                messages: Mutex::default(),
            }
        }

        fn old_profile(&self) -> tempfile::TempDir {
            let profile = copy_profile(self.root);
            checked(
                profile.path(),
                self.at - DAY - 60,
                campaign::source_check::Found::Unchanged,
            );
            profile
        }

        fn row(&self, root: &Path) -> Value {
            listed_approval(
                &list(root, self.goal, self.at, true).unwrap(),
                self.approval,
            )
        }
    }

    fn sent_to(mail: &SyntheticMail) -> Vec<String> {
        mail.messages
            .lock()
            .unwrap()
            .iter()
            .map(|message| message.recipient.clone())
            .collect()
    }

    const DAY: i64 = 86_400;

    async fn an_old_read_is_made_again_before_sending(
        root: &Path,
        goal: Uuid,
        approval: &str,
        [first, second]: [Uuid; 2],
        mail: &SyntheticMail,
        at: i64,
    ) {
        let case = OldRead {
            root,
            goal,
            approval,
            vacancies: [first, second],
            mail,
            at,
        };
        // Each case has a function of its own: one frame with all of them does not
        // leave this journey room on the stack of a test thread.
        Box::pin(a_sent_application_is_named_and_its_posting_is_not_read(
            &case,
        ))
        .await;
        Box::pin(an_application_made_since_leaves_the_passed_by_list(&case)).await;
        Box::pin(a_filled_or_reported_form_keeps_the_job(&case)).await;
        Box::pin(a_hold_which_was_not_saved_does_not_read_at_every_turn(
            &case,
        ))
        .await;
        Box::pin(a_vacancy_passed_by_comes_back_when_found_unchanged(&case)).await;
        Box::pin(a_saved_closed_answer_passes_by_without_a_read(&case)).await;
        Box::pin(an_unreachable_source_is_tried_again_after_longer_waits(
            &case,
        ))
        .await;
        Box::pin(an_excluded_employer_is_named_and_not_read(&case)).await;
        Box::pin(a_read_which_stops_being_recent_claims_nothing(&case)).await;
    }

    /// Unchanged: read once, and sent in the same turn.
    async fn a_sent_application_is_named_and_its_posting_is_not_read(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead {
            goal, approval, at, ..
        } = *case;
        let [first, _] = case.vacancies;
        let profile = case.old_profile();
        let root = profile.path();
        let sent = case.synthetic();
        let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
        assert_eq!(turn["status"], "uncertain", "{turn}");
        assert_eq!(reads, 1);
        assert_eq!(sent_to(&sent), ["cv@first.example.invalid"]);
        assert_eq!(case.row(root)["used"], 1);

        // A repeated search finds the posting which may have been sent again:
        // it is neither read nor named as one for which nothing was sent.
        let later = at + 1000;
        let again = save_again(root, first);
        for (saved, answer) in [
            (Found::Unchanged, unreachable_source as fn() -> Reread),
            (Found::Closed, unchanged),
            (Found::Changed, unchanged),
        ] {
            let old = if saved == Found::Unchanged {
                later - DAY - 60
            } else {
                later
            };
            checked(root, old, saved);
            let (turn, reads) = turn_for(root, approval, again, &sent, later, answer).await;
            assert_eq!(turn["reason"], "duplicate_application", "{turn}");
            assert_eq!(reads, 0);
            let listed = case.row(root);
            assert_eq!(listed["used"], 1);
            assert!(
                listed["lastCheck"][SET_ASIDE]
                    .as_array()
                    .is_none_or(Vec::is_empty)
            );
        }
        assert_eq!(sent_to(&sent).len(), 1);
        // Its employer excluded since: the application which is there is still
        // what the person hears of, for a posting unchanged or closed since.
        exclude(root, goal, "First", Some("first.example.invalid"));
        for saved in [Found::Unchanged, Found::Closed] {
            checked(root, later, saved);
            let again = save_again(root, first);
            let (turn, reads) = turn_for(root, approval, again, &sent, later, unchanged).await;
            assert_eq!(turn["reason"], "duplicate_application", "{turn}");
            assert_eq!(reads, 0);
            let listed = case.row(root);
            assert_eq!(listed["used"], 1);
            assert!(listed["passedBy"].as_array().is_none_or(Vec::is_empty));
        }
        assert_eq!(sent_to(&sent).len(), 1);
    }

    /// Passed by first and applied to afterwards: no longer listed as one
    /// for which nothing was sent.
    async fn an_application_made_since_leaves_the_passed_by_list(case: &OldRead<'_>) {
        let OldRead {
            goal, approval, at, ..
        } = *case;
        let profile = case.old_profile();
        let root = profile.path();
        let sent = case.synthetic();
        turn_reading(root, &sent, at, changed).await;
        assert_eq!(
            case.row(root)["lastCheck"][SET_ASIDE][0]["reason"],
            "vacancy_changed"
        );
        let posting = history::posting_key("greenhouse:first-new-bakery", "57").unwrap();
        Store::new(root)
            .write_history(|tx| {
                tx.execute(
                    "INSERT INTO submission_sources VALUES (?1,NULL,?2,?3,'mail',1)",
                    params![posting, new_id(), goal.to_string()],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(case.row(root)["lastCheck"][SET_ASIDE], json!([]));
        assert!(saved_approval(root, approval).last_check.unwrap()[SET_ASIDE][0].is_object());
    }

    /// A filled browser form keeps the job, and so does one which the person
    /// reports as submitted, also after its reservation was given back. The
    /// approval reads nothing and passes the job by, whatever a check found
    /// since and whether or not the employer is excluded.
    async fn a_filled_or_reported_form_keeps_the_job(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead { goal, at, .. } = *case;
        let [first, _] = case.vacancies;
        use crate::goal_agent::delivery_reports::{self, Answer, Route};
        let posting = history::posting_key("greenhouse:first-new-bakery", "57").unwrap();
        let fill = |root: &Path, reserved: bool, answer: Option<Answer>| {
            let attempt = new_id();
            let goal = goal.to_string();
            Store::new(root)
                .write_history(|tx| {
                    if reserved {
                        tx.execute(
                            "INSERT INTO submission_sources VALUES (?1,NULL,?2,?3,'portal',0)",
                            params![posting, attempt, goal],
                        )?;
                    }
                    if let Some(answer) = answer {
                        let job = delivery_reports::Job {
                            posting: posting.clone(),
                            url: None,
                        };
                        let job = Some(job);
                        let route = Route::FilledForm;
                        delivery_reports::add(tx, &goal, &attempt, route, answer, job)?;
                    }
                    Ok(())
                })
                .unwrap();
        };
        for (name, reserved, answer, saved, excluded) in [
            ("filled", true, None, Found::Unchanged, false),
            ("filled, closed", true, None, Found::Closed, false),
            ("filled, excluded", true, None, Found::Unchanged, true),
            (
                "submitted",
                true,
                Some(Answer::Submitted),
                Found::Unchanged,
                false,
            ),
            (
                "submitted alone",
                false,
                Some(Answer::Submitted),
                Found::Unchanged,
                false,
            ),
            (
                "not sure alone",
                false,
                Some(Answer::NotSure),
                Found::Changed,
                false,
            ),
        ] {
            let profile = case.old_profile();
            let root = profile.path();
            if saved != Found::Unchanged {
                checked(root, at, saved);
            }
            if excluded {
                exclude(root, goal, "First", Some("first.example.invalid"));
            }
            fill(root, reserved, answer);
            let sent = case.synthetic();
            let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
            assert_eq!(turn["reason"], "duplicate_application", "{name}: {turn}");
            assert_eq!(reads, 0, "{name}");
            assert!(sent_to(&sent).is_empty(), "{name}");
            let listed = case.row(root);
            assert_eq!(listed["used"], 0, "{name}");
            assert!(
                listed["passedBy"].as_array().is_none_or(Vec::is_empty),
                "{name}"
            );
            let passed = &listed["lastCheck"][SET_ASIDE];
            assert!(passed.as_array().is_none_or(Vec::is_empty), "{name}");
            assert_ne!(next_ready(root, at).unwrap().unwrap().assessment_id, first);
        }
        // A form which the person stopped records nothing.
        let profile = case.old_profile();
        let root = profile.path();
        fill(root, false, Some(Answer::NotSubmitted));
        let sent = case.synthetic();
        let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
        assert_eq!(turn["status"], "uncertain", "{turn}");
        assert_eq!(reads, 1);
        assert_eq!(sent_to(&sent), ["cv@first.example.invalid"]);
    }

    /// A hold which was not saved does not have the posting read at every turn.
    async fn a_hold_which_was_not_saved_does_not_read_at_every_turn(case: &OldRead<'_>) {
        let OldRead { at, .. } = *case;
        let profile = case.old_profile();
        let root = profile.path();
        let ready = next_ready(root, at).unwrap().unwrap();
        let reads = std::cell::Cell::new(0);
        for (after, count) in [(0, 1), (30, 1), (60, 2)] {
            let read = |_| {
                reads.set(reads.get() + 1);
                std::future::ready(unreachable_source())
            };
            let failed = ready
                .read_again_if_old(root, &|| at + after, read)
                .await
                .unwrap_err();
            assert_eq!(failed.code, VACANCY_UNREACHABLE);
            assert_eq!(reads.get(), count);
        }
    }

    async fn a_vacancy_passed_by_comes_back_when_found_unchanged(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead { at, .. } = *case;
        let [first, second] = case.vacancies;
        for (answer, reason) in [
            (changed as fn() -> Reread, "vacancy_changed"),
            (|| Reread::Gone, "vacancy_closed"),
        ] {
            let profile = case.old_profile();
            let root = profile.path();
            let sent = case.synthetic();
            let (turn, reads) = turn_reading(root, &sent, at, answer).await;
            assert_eq!(turn["reason"], reason, "{turn}");
            assert_eq!(reads, 1);
            assert!(sent_to(&sent).is_empty());
            let listed = case.row(root);
            assert_eq!(listed["used"], 0);
            assert_eq!(listed["attempts"], json!([]));
            let passed = &listed["lastCheck"][SET_ASIDE];
            assert_eq!(passed.as_array().unwrap().len(), 1);
            assert_eq!(passed[0]["reason"], reason);
            assert_eq!(passed[0]["assessmentId"], json!(first));
            assert!(!passed[0]["title"].as_str().unwrap().is_empty());
            assert!(!passed[0]["employer"].as_str().unwrap().is_empty());
            // The next vacancy is served, and the one passed by is not read again.
            let ready = next_ready(root, at).unwrap().unwrap();
            assert_eq!(ready.assessment_id, second);
            let (turn, reads) = turn_reading(root, &sent, at, unreachable_source).await;
            assert_eq!(turn["status"], "uncertain", "{turn}");
            assert_eq!(reads, 0);
            // The list survives the later check, and the one on it is not served
            // while its posting stays as the check found it.
            assert_eq!(case.row(root)["lastCheck"][SET_ASIDE][0]["reason"], reason);
            let later = at + 1000;
            assert_ne!(
                next_ready(root, later).unwrap().unwrap().assessment_id,
                first
            );
            // A later check finds it unchanged: it comes back and is sent once.
            checked(root, later, Found::Unchanged);
            assert_eq!(
                next_ready(root, later).unwrap().unwrap().assessment_id,
                first
            );
            let (turn, reads) = turn_reading(root, &sent, later, unreachable_source).await;
            assert_eq!(turn["status"], "connector_accepted", "{turn}");
            assert_eq!(reads, 0);
            assert_eq!(
                sent_to(&sent),
                ["hire@second.example.invalid", "cv@first.example.invalid"]
            );
            let listed = case.row(root);
            assert_eq!(listed["used"], 2);
            assert_eq!(listed["lastCheck"][SET_ASIDE], json!([]));
        }
    }

    /// The person's own check found it closed: passed by without a read.
    async fn a_saved_closed_answer_passes_by_without_a_read(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead { at, .. } = *case;
        let profile = copy_profile(case.root);
        let root = profile.path();
        checked(root, at, Found::Closed);
        let sent = case.synthetic();
        let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
        assert_eq!(turn["reason"], "vacancy_closed", "{turn}");
        assert_eq!(reads, 0);
        assert!(sent_to(&sent).is_empty());
        assert_eq!(
            case.row(root)["lastCheck"][SET_ASIDE][0]["reason"],
            "vacancy_closed"
        );
    }

    /// Unreachable: the vacancy, the count and the messages stay, and each
    /// try waits longer.
    async fn an_unreachable_source_is_tried_again_after_longer_waits(case: &OldRead<'_>) {
        let OldRead { approval, at, .. } = *case;
        let profile = case.old_profile();
        let root = profile.path();
        let sent = case.synthetic();
        let before = saved_approval(root, approval).cursor;
        let (turn, reads) = turn_reading(root, &sent, at, unreachable_source).await;
        assert_eq!(turn["reason"], VACANCY_UNREACHABLE, "{turn}");
        assert_eq!(reads, 1);
        let held = saved_approval(root, approval);
        assert_eq!((held.cursor, held.used, held.next_at), (before, 0, at + 60));
        let listed = case.row(root);
        assert_eq!(listed["status"], "held");
        assert_eq!(listed["holdReason"], VACANCY_UNREACHABLE);
        assert_eq!(listed["lastCheck"]["title"], "Synthetic bakery vacancy");
        let (turn, reads) = turn_reading(root, &sent, at + 30, unreachable_source).await;
        assert_eq!((turn["status"].as_str(), reads), (Some("idle"), 0));
        let (_, reads) = turn_reading(root, &sent, at + 60, unreachable_source).await;
        assert_eq!(reads, 1);
        let held = saved_approval(root, approval);
        assert_eq!(
            (held.cursor, held.used, held.next_at),
            (before, 0, at + 180)
        );
        assert!(sent_to(&sent).is_empty());
        let (turn, reads) = turn_reading(root, &sent, at + 180, unchanged).await;
        assert_eq!(turn["status"], "uncertain", "{turn}");
        assert_eq!(reads, 1);
        assert_eq!(sent_to(&sent), ["cv@first.example.invalid"]);
    }

    async fn an_excluded_employer_is_named_and_not_read(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead { goal, at, .. } = *case;
        for closed in [false, true] {
            // An excluded employer is the reason named, and is not read.
            let profile = case.old_profile();
            let root = profile.path();
            if closed {
                checked(root, at, Found::Closed);
            }
            exclude(root, goal, "First", Some("first.example.invalid"));
            let sent = case.synthetic();
            let (turn, reads) = turn_reading(root, &sent, at, unchanged).await;
            assert_eq!(turn["reason"], "employer_excluded", "{turn}");
            assert_eq!(reads, 0);
            assert!(sent_to(&sent).is_empty());
            let listed = case.row(root);
            assert_eq!(listed["passedBy"][0]["reason"], "employer_excluded");
            assert_eq!(listed["passedBy"][0]["exclusion"], "First");
            assert!(listed["lastCheck"][SET_ASIDE].is_null());
        }
    }

    /// The read stops being recent between the answer and the claim.
    async fn a_read_which_stops_being_recent_claims_nothing(case: &OldRead<'_>) {
        use campaign::source_check::Found;
        let OldRead { at, .. } = *case;
        let profile = case.old_profile();
        let root = profile.path();
        let sent = case.synthetic();
        let ready = next_ready(root, at).unwrap().unwrap();
        let read = |_| std::future::ready(unchanged());
        let refusal = run_reading(
            root,
            &ready,
            &sent,
            read,
            || at,
            |claim| {
                checked(root, at - DAY - 60, Found::Unchanged);
                Some(claim())
            },
        )
        .await
        .unwrap_err();
        assert_eq!(refusal.code, CHECK_NEEDED);
        assert!(sent_to(&sent).is_empty());
        assert_eq!(case.row(root)["used"], 0);
        assert_eq!(document_counts(root, &sent).1, 0);
        assert_eq!(document_counts(root, &sent).2, 0);
    }

    pub(crate) async fn exercise_future_employers<F: Future<Output = Vec<Uuid>>>(
        root: &Path,
        goal: Uuid,
        campaign: Uuid,
        at: i64,
        retain_candidates: impl FnOnce() -> F,
    ) {
        let mail = SyntheticMail {
            id: new_id(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        let original = career_documents::inspect(
            "synthetic-cv.pdf",
            b"%PDF-1.7\nSynthetic bakery CV".to_vec(),
        )
        .unwrap();
        let original = DocumentStore::new(root)
            .import(
                &original,
                &original.metadata().token,
                &original.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap();
        let invoke =
            |value: Value| execute(root, serde_json::from_value(value).unwrap(), &mail, at);
        let review = |draft: Value| {
            invoke(json!({"version":1,"action":"review","goalId":goal,
            "requestId":new_id(),"draft":draft}))
            .unwrap()
        };
        let authorize = |review: &Value, id: &str| {
            invoke(json!({
                "version":1,"action":"authorize","goalId":goal,"requestId":id,
                "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"],
            }))
        };
        let draft = json!({
            "campaignId":campaign,"campaignRevision":1,"accountId":mail.id,"accountGeneration":mail.generation,
            "tenant":"excluded-bakery","mailbox":"cv@first.example.invalid","subject":"Bakery CV",
            "body":"Please find my CV attached.","document":{"fileVersionId":original.file_version_id,
                "filename":original.filename,"contentDigest":original.content_digest},
            "intervalMinutes":15,"maxAttempts":2,"expiresAt":at+3500,
        });
        let narrow_id = new_id();
        let old = review(draft.clone());
        assert!(old["review"]["draft"].get("futureEmployers").is_none());
        authorize(&old, &narrow_id).unwrap();
        invoke(
            json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
            "mandateId":narrow_id,"expectedRevision":1,"change":"revoke"}),
        )
        .unwrap();
        let mut future = draft;
        future["tenant"] = json!("");
        future["mailbox"] = json!("");
        future["futureEmployers"] =
            json!({"domains":["first.example.invalid","second.example.invalid"]});
        let staged = review(future.clone());
        assert!(next_ready(root, at).unwrap().is_none());
        check_readable_changed_original(root, goal, at, &mail, &staged);
        let id = new_id();
        let original_authorization = authorize(&staged, &id).unwrap();
        let status = |when| {
            list(root, goal, when, false).unwrap()["mandates"][0]["status"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        // Approved, but no worker has looked at it yet.
        assert_eq!(original_authorization["mandate"]["status"], "not_running");
        assert_eq!(status(at), "not_running");
        let idle = poll_ready(root, |claim| Some(claim())).await.unwrap();
        assert_eq!(idle["status"], "idle");
        let checked = time_now();
        assert_eq!(status(checked), "active");
        assert_eq!(status(checked + CHECK_HOLDS_SECONDS + 60), "not_running");
        assert_eq!(
            authorize(&review(future), &new_id()).unwrap_err().code,
            "mandate_already_configured"
        );
        // The account is read from a real connections file, before a vacancy
        // qualifies and after. Nothing here reaches a network or a password store.
        a_disconnected_account_holds_its_approvals(root, goal, &mail).await;
        let ids = retain_candidates().await;
        let now = || at + 10;
        a_disconnected_account_holds_its_approvals(root, goal, &mail).await;
        let legacy = Store::new(root)
            .read_history(|db| load(db, &narrow_id))
            .unwrap()
            .unwrap();
        let legacy_candidate = Ready {
            mandate: legacy,
            cursor: 1,
            assessment_id: ids[8],
        };
        assert_eq!(
            legacy_candidate.source(root, now()).unwrap_err().code,
            "candidate_outside_class"
        );
        let class = &legacy_candidate.mandate.review.class;
        assert!(
            gmail_candidates::check_future_employer(root, class, ids[2], &[], at, now()).is_ok()
        );
        assert!(
            gmail_candidates::check_future_employer(root, class, ids[8], &[], at + 2, now())
                .is_err()
        );
        {
            // Including the employer changes what the worker does with its vacancy.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = SyntheticMail {
                id: mail.id.clone(),
                generation: mail.generation.clone(),
                messages: Mutex::default(),
            };
            execute(
                root,
                serde_json::from_value(json!({"version":1,"action":"control","goalId":goal,
                    "requestId":new_id(),"mandateId":narrow_id,"expectedRevision":2,
                    "change":"include_employer"}))
                .unwrap(),
                &sent,
                at,
            )
            .unwrap();
            let ready = next_ready(root, now()).unwrap().unwrap();
            assert_eq!(ready.assessment_id, ids[0]);
            let turn = run(root, &ready, &sent, now, |claim| Some(claim()))
                .await
                .unwrap();
            assert_eq!(turn["reason"], Value::Null, "{turn}");
            assert_eq!(sent.messages.lock().unwrap().len(), 1);
        }
        for (assessment_id, reason) in ids.iter().zip([
            "employer_has_specific_approval",
            "candidate_outside_class",
            "candidate_outside_class",
            "candidate_outside_class",
            "candidate_outside_class",
            "candidate_outside_class",
            "candidate_outside_class",
            "candidate_outside_class",
        ]) {
            let ready = next_ready(root, now()).unwrap().unwrap();
            assert_eq!(ready.assessment_id, *assessment_id);
            let held = run(root, &ready, &mail, now, |claim| Some(claim()))
                .await
                .unwrap();
            assert_eq!(held["reason"], reason);
        }
        assert!(mail.messages.lock().unwrap().is_empty());
        assert_eq!(
            list(root, goal, now(), true).unwrap()["mandates"][0]["attempts"],
            json!([])
        );
        let first = next_ready(root, now()).unwrap().unwrap();
        assert_eq!(first.assessment_id, ids[8]);
        // On the heap: this journey is long. New cases belong in functions of their own.
        Box::pin(an_old_read_is_made_again_before_sending(
            root,
            goal,
            &id,
            [ids[8], ids[9]],
            &mail,
            now(),
        ))
        .await;
        Box::pin(an_imported_entry_is_named_for_review(
            root,
            goal,
            &id,
            (ids[8], &mail),
            now(),
        ))
        .await;
        a_trouble_at_gmail_holds_the_approval(root, goal, now()).await;
        an_unread_approval_keeps_new_employers_waiting(root, goal, [&narrow_id, &id], &mail, now())
            .await;
        let synthetic = || SyntheticMail {
            id: mail.id.clone(),
            generation: mail.generation.clone(),
            messages: Mutex::default(),
        };
        for refused in [false, true] {
            // Another process is saving when Gmail answers.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            let busy = AnswersDuringAnotherSave {
                inner: &sent,
                root,
                refused,
            };
            let ready = next_ready(root, now()).unwrap().unwrap();
            let turn = run(root, &ready, &busy, now, |claim| Some(claim()))
                .await
                .unwrap();
            let expected = if refused {
                "not_sent"
            } else {
                "connector_accepted"
            };
            assert_eq!(turn["status"], expected);
            assert_eq!(sent.messages.lock().unwrap().len(), 1);
            no_second_message(root, [&sent, &synthetic()], at + 20, 1).await;
        }
        for cut in crate::stopped_save::tests::Cut::BOTH {
            // Another process dies in the middle of its save as Gmail answers.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            let beside = AnswersBesideAStoppedSave {
                inner: &sent,
                root,
                cut,
            };
            let ready = next_ready(root, now()).unwrap().unwrap();
            let turn = run(root, &ready, &beside, now, |claim| Some(claim()))
                .await
                .unwrap();
            assert_eq!(turn["status"], "connector_accepted");
            assert_eq!(sent.messages.lock().unwrap().len(), 1);
            no_second_message(root, [&sent, &synthetic()], at + 20, 1).await;
        }
        {
            // The claim is saved, its save is reported as unknown and the history
            // stays unreadable for the whole minute: nothing is handed over and
            // the attempt stays unconfirmed with its use.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            let barrier = root.join("application-history-recovery");
            let ready = next_ready(root, now()).unwrap().unwrap();
            let refusal = run(root, &ready, &sent, now, |claim| {
                assert!(claim().is_ok());
                std::fs::create_dir(&barrier).unwrap();
                Some(Err(AgentError::new("write_outcome_unknown")))
            })
            .await
            .unwrap_err();
            assert_eq!(refusal.code, "write_outcome_unknown");
            assert!(sent.messages.lock().unwrap().is_empty());
            std::fs::remove_dir(&barrier).unwrap();
            let listed = list(root, goal, now(), true).unwrap();
            assert_eq!(listed["mandates"][0]["used"], 1);
            assert_eq!(listed["mandates"][0]["attempts"][0]["status"], "uncertain");
            no_second_message(root, [&sent, &synthetic()], at + 20, 0).await;
        }
        {
            // The claim is saved and its save is reported as unknown: the
            // message is never handed over.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            let ready = next_ready(root, now()).unwrap().unwrap();
            let turn = run(root, &ready, &sent, now, |claim| {
                assert!(claim().is_ok());
                Some(Err(AgentError::new("write_outcome_unknown")))
            })
            .await
            .unwrap();
            assert_eq!(turn["status"], "not_sent");
            assert!(sent.messages.lock().unwrap().is_empty());
            let listed = list(root, goal, now(), true).unwrap();
            assert_eq!(listed["mandates"][0]["used"], 1);
            assert_eq!(listed["mandates"][0]["attempts"][0]["status"], "not_sent");
            assert_eq!(document_counts(root, &sent).2, 0);
            // An attempt which was not sent is no application.
            let applications = crate::goal_agent::sent_applications::read(root).unwrap();
            assert!(applications.applications.is_empty());
            no_second_message(root, [&sent, &synthetic()], at + 20, 0).await;
        }
        {
            // The worker stops while Gmail has not answered.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = synthetic();
            let silent = NeverAnswers { inner: &sent };
            let ready = next_ready(root, now()).unwrap().unwrap();
            let turn = run(root, &ready, &silent, now, |claim| Some(claim()));
            assert!(
                tokio::time::timeout(std::time::Duration::from_secs(3), turn)
                    .await
                    .is_err()
            );
            assert_eq!(sent.messages.lock().unwrap().len(), 1);
            no_second_message(root, [&sent, &synthetic()], at + 20, 1).await;
            let listed = list(root, goal, now(), true).unwrap();
            let attempts = listed["mandates"][0]["attempts"].as_array().unwrap();
            assert!(attempts.iter().any(|row| row["status"] == "uncertain"));
        }
        {
            // The employer's name is read with the vacancy. The excluded one is
            // passed by and the next employer receives exactly one message.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = SyntheticMail {
                id: mail.id.clone(),
                generation: mail.generation.clone(),
                messages: Mutex::default(),
            };
            exclude(root, goal, "Synthetic first-new-bakery", None);
            let ready = next_ready(root, now()).unwrap().unwrap();
            let before = document_counts(root, &sent);
            let held = run(root, &ready, &sent, now, |claim| Some(claim()))
                .await
                .unwrap();
            assert_eq!(held["reason"], "employer_match_needs_answer");
            assert_eq!(document_counts(root, &sent), before);
            let listed = list(root, goal, now(), true).unwrap();
            assert_eq!(listed["mandates"][0]["used"], 0);
            // The approval says which vacancy was passed by.
            let passed = &listed["mandates"][0]["passedBy"];
            assert_eq!(passed.as_array().unwrap().len(), 1);
            assert_eq!(passed[0]["reason"], "employer_match_needs_answer");
            assert_eq!(passed[0]["exclusion"], "Synthetic first-new-bakery");
            assert!(!passed[0]["title"].as_str().unwrap().is_empty());
            assert!(!passed[0]["employer"].as_str().unwrap().is_empty());
            let ready = next_ready(root, now()).unwrap().unwrap();
            assert_eq!(ready.assessment_id, ids[9]);
            run(root, &ready, &sent, now, |claim| Some(claim()))
                .await
                .unwrap();
            let messages = sent.messages.lock().unwrap();
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].recipient, "hire@second.example.invalid");
        }
        {
            // An approval for any domain waits, and keeps its place.
            let profile = copy_profile(root);
            let root = profile.path();
            let invoke =
                |value: Value| execute(root, serde_json::from_value(value).unwrap(), &mail, at);
            invoke(
                json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":id,"expectedRevision":1,"change":"revoke"}),
            )
            .unwrap();
            let mut any = staged["review"]["draft"].clone();
            any["futureEmployers"] = json!({"domains":[]});
            let review = invoke(json!({"version":1,"action":"review","goalId":goal,
                "requestId":new_id(),"draft":any}))
            .unwrap();
            invoke(
                json!({"version":1,"action":"authorize","goalId":goal,"requestId":new_id(),
                "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            )
            .unwrap();
            exclude(root, goal, "Nobody we know", None);
            let hold = |expected: &str| {
                let listed = list(root, goal, now(), true).unwrap();
                let row = listed["mandates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["status"] != "revoked")
                    .unwrap();
                assert_eq!(row["status"], "held");
                assert_eq!(row["holdReason"], expected);
                assert_eq!(row["used"], 0);
            };
            hold("employer_exclusions_need_domains");
            let mut waiting = None;
            for _ in 0..ids.len() {
                let ready = next_ready(root, now()).unwrap().unwrap();
                let held = run(root, &ready, &mail, now, |claim| Some(claim()))
                    .await
                    .unwrap();
                if held["reason"] == "employer_exclusions_need_domains" {
                    waiting = Some(ready.assessment_id);
                    break;
                }
            }
            let waiting = waiting.expect("the worker reached a vacancy it would send for");
            let again = next_ready(root, at + 100).unwrap().unwrap();
            assert_eq!(again.assessment_id, waiting);
            // A list which cannot be read holds in the same place.
            Connection::open(root.join("goal-agent.sqlite3"))
                .unwrap()
                .execute("UPDATE employer_exclusions SET record='{}'", [])
                .unwrap();
            let held = run(root, &again, &mail, || at + 100, |claim| Some(claim()))
                .await
                .unwrap();
            assert_eq!(held["reason"], "employer_exclusions_unavailable");
            assert!(mail.messages.lock().unwrap().is_empty());
        }
        check_original_at_claim(root, &first, &mail, now()).await;
        let control = |change: &str, revision: u64| {
            invoke(json!({
                "version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":id,"expectedRevision":revision,"change":change,
            }))
            .unwrap()
        };
        control("pause", 1);
        assert_eq!(
            run(root, &first, &mail, now, |claim| Some(claim()))
                .await
                .unwrap()["status"],
            "mandate_changed"
        );
        assert!(next_ready(root, now()).unwrap().is_none());
        control("resume", 2);
        let first = next_ready(root, now()).unwrap().unwrap();
        let (one, other) = tokio::join!(
            run(root, &first, &mail, now, |claim| Some(claim())),
            run(root, &first, &mail, now, |claim| Some(claim())),
        );
        let results = [one.unwrap(), other.unwrap()];
        let mut statuses = results
            .each_ref()
            .map(|result| result["status"].as_str().unwrap());
        statuses.sort_unstable();
        assert_eq!(statuses, ["mandate_changed", "uncertain"]);
        assert_eq!(mail.messages.lock().unwrap().len(), 1);
        assert!(next_ready(root, at + 900).unwrap().is_none());
        control("pause", 3);
        assert!(next_ready(root, at + 910).unwrap().is_none());
        assert_eq!(
            list(root, goal, now(), true).unwrap()["mandates"][0]["attempts"][0]["status"],
            "uncertain"
        );
        control("resume", 4);
        let second = next_ready(root, at + 910).unwrap().unwrap();
        assert_eq!(second.assessment_id, ids[9]);
        let accepted = run(
            root,
            &second,
            &mail,
            || at + 910,
            |claim| {
                let admitted = claim().unwrap();
                let committed = &admitted.delivery.as_ref().unwrap().0;
                let saved = list(root, goal, at + 910, true).unwrap();
                assert_eq!(
                    saved["mandates"][0]["attempts"][0]["attemptId"],
                    committed.attempt_id
                );
                assert_eq!(saved["mandates"][0]["attempts"][0]["status"], "uncertain");
                control("pause", 5);
                Some(Ok(admitted))
            },
        )
        .await
        .unwrap();
        assert_eq!(accepted["status"], "connector_accepted");
        assert!(next_ready(root, at + 1900).unwrap().is_none());
        let admitted = Store::new(root)
            .read_history(|db| load(db, &id))
            .unwrap()
            .unwrap();
        assert!(
            gmail_candidates::next(root, &admitted.review.class, admitted.cursor)
                .unwrap()
                .is_some()
        );
        {
            let messages = mail.messages.lock().unwrap();
            assert_eq!(
                messages
                    .iter()
                    .map(|message| message.recipient.as_str())
                    .collect::<Vec<_>>(),
                ["cv@first.example.invalid", "hire@second.example.invalid"]
            );
            assert!(messages.iter().all(|message| message.attachments.len() == 1
                && message.attachments[0].bytes.as_slice() == b"%PDF-1.7\nSynthetic bakery CV"));
        }
        control("revoke", 6);
        let baseline = document_counts(root, &mail);
        assert_eq!(
            run(root, &second, &mail, || at + 910, |claim| Some(claim()))
                .await
                .unwrap()["status"],
            "mandate_changed"
        );
        assert_eq!(document_counts(root, &mail), baseline);
        let approval = list(root, goal, now(), true).unwrap()["mandates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap()
            .clone();
        remove_retained_original(root, &approval["review"]["draft"]["document"]);
        assert_eq!(authorize(&staged, &id).unwrap(), original_authorization);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "goal_agent::gmail_mandate::worker::tests::future_employers_cold_child",
            ])
            .env("KAREERO_SYNTHETIC_GMAIL_FUTURE_ROOT", root)
            .env("KAREERO_SYNTHETIC_GMAIL_FUTURE_GOAL", goal.to_string())
            .env("KAREERO_SYNTHETIC_GMAIL_FUTURE_MANDATE", &id)
            .env(
                "KAREERO_SYNTHETIC_GMAIL_FUTURE_APPROVAL",
                approval.to_string(),
            )
            .output()
            .unwrap();
        let output = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && output.contains("1 passed; 0 failed"),
            "{output}"
        );
        assert_eq!(document_counts(root, &mail), baseline);
        review_replacement_after_original_is_unavailable(root, goal, at + 2000, &mail, &approval);
    }

    #[test]
    fn future_employers_cold_child() {
        let Some(root) = std::env::var_os("KAREERO_SYNTHETIC_GMAIL_FUTURE_ROOT") else {
            return;
        };
        let goal = Uuid::parse_str(&std::env::var("KAREERO_SYNTHETIC_GMAIL_FUTURE_GOAL").unwrap())
            .unwrap();
        let id = std::env::var("KAREERO_SYNTHETIC_GMAIL_FUTURE_MANDATE").unwrap();
        let saved = list(Path::new(&root), goal, time_now(), true).unwrap();
        let row = saved["mandates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        let expected: Value = serde_json::from_str(
            &std::env::var("KAREERO_SYNTHETIC_GMAIL_FUTURE_APPROVAL").unwrap(),
        )
        .unwrap();
        assert_eq!(row, &expected);
        assert_eq!(row["used"], 2);
        assert_eq!(row["status"], "revoked");
        let attempts = row["attempts"].as_array().unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(
            attempts[0]["snapshot"]["recipient"],
            "hire@second.example.invalid"
        );
        assert_eq!(attempts[0]["status"], "connector_accepted");
        assert_eq!(
            attempts[1]["snapshot"]["recipient"],
            "cv@first.example.invalid"
        );
        assert_eq!(attempts[1]["status"], "uncertain");
        for (index, tenant, posting) in [
            (0, "second-new-bakery", "58"),
            (1, "first-new-bakery", "57"),
        ] {
            let snapshot = &attempts[index]["snapshot"];
            assert_eq!(
                snapshot["officialIdentity"],
                json!({"authority":"greenhouse","tenant":tenant,"postingId":posting})
            );
            assert_eq!(snapshot["document"], row["review"]["draft"]["document"]);
            assert_eq!(
                attempts[index]["documentBytes"],
                row["review"]["documentBytes"]
            );
            assert_eq!(attempts[index]["documentOrigin"], "provided");
        }
        assert_eq!(attempts[0]["providerReference"], "synthetic-gmail-receipt");
        assert!(attempts[1]["providerReference"].is_null());
    }

    #[test]
    fn attempt_reads_pre_snapshot_and_intermediate_destinations() {
        let mut data = json!({
            "attemptId":new_id(),"assessmentId":Uuid::new_v4(),"claimedAt":100,"status":"uncertain",
            "selection":{"goalId":new_id(),"vacancyId":"vacancy","postingIndex":null,"revision":"revision"},
            "packetDigest":"packet","destinationDigest":"destination","disclosureDigest":"disclosure",
            "verificationId":Uuid::new_v4(),"providerReference":null,
        });
        let old: Attempt = serde_json::from_value(data.clone()).unwrap();
        assert!(old.snapshot.is_none() && old.employer_destination.is_none());
        assert!(old.document_origin.is_none() && old.document_bytes.is_none());
        data["employerDestination"] = json!({
            "board":"test-board","postingId":"101","publicationUrl":"https://boards.greenhouse.io/test-board/jobs/101",
            "recipient":"cv@example.invalid",
        });
        let intermediate: Attempt = serde_json::from_value(data).unwrap();
        assert!(intermediate.snapshot.is_none());
        assert_eq!(
            intermediate.employer_destination.unwrap().recipient,
            "cv@example.invalid"
        );
        assert_eq!(intermediate.status, "uncertain");
    }

    pub(crate) async fn exercise_distinct_employers<F: Future<Output = Uuid>>(
        root: &Path,
        goal: Uuid,
        campaign: Uuid,
        at: i64,
        retain_candidates: impl FnOnce() -> F,
    ) {
        let mail = SyntheticMail {
            id: new_id(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        let inspected = career_documents::inspect(
            "synthetic-cv.pdf",
            b"%PDF-1.7\nSynthetic bakery CV".to_vec(),
        )
        .unwrap();
        let original = DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap();
        let now = || at + 10;
        let invoke =
            |value: Value| execute(root, serde_json::from_value(value).unwrap(), &mail, at);
        let review = |board: &str, mailbox: &str, interval: u16, cap: u8, subject: &str| {
            invoke(json!({"version":1,"action":"review","goalId":goal,"requestId":new_id(),"draft":{
                "campaignId":campaign,"campaignRevision":1,"accountId":mail.id,"accountGeneration":mail.generation,
                "tenant":board,"mailbox":mailbox,"subject":subject,"body":"Please find my CV attached.",
                "document":{"fileVersionId":original.file_version_id,"filename":original.filename,
                            "contentDigest":original.content_digest},
                "intervalMinutes":interval,"maxAttempts":cap,"expiresAt":at+3500
            }})).unwrap()
        };
        let authorize = |review: &Value, id: &str| {
            invoke(
                json!({"version":1,"action":"authorize","goalId":goal,"requestId":id,
                "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            )
        };
        let control = |change: &str, id: &str, rev: u64| {
            invoke(
                json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":id,"expectedRevision":rev,"change":change}),
            )
            .unwrap()
        };
        let first = new_id();
        let second = new_id();
        let a = review(
            "first-bakery",
            "cv@first.example.invalid",
            30,
            2,
            "First bakery CV",
        );
        let b = review(
            "second-bakery",
            "hire@second.example.invalid",
            45,
            1,
            "Second bakery CV",
        );
        let original_grant = authorize(&a, &first).unwrap();
        assert_eq!(authorize(&a, &first).unwrap(), original_grant);
        assert_eq!(
            authorize(&a, &new_id()).unwrap_err().code,
            "mandate_already_configured"
        );
        authorize(&b, &second).unwrap();
        // The installed sender cannot serve an approval which names one employer.
        let owner = goal.to_string();
        let installed = |input: Value| {
            execute(
                root,
                serde_json::from_value(input).unwrap(),
                &Connections::new(root, &owner),
                at,
            )
        };
        let listed = installed(json!({"version":1,"action":"list","goalId":goal})).unwrap();
        assert_eq!(listed["oneEmployer"], false);
        for row in listed["mandates"].as_array().unwrap() {
            assert_eq!(row["status"], "cannot_send");
        }
        assert_eq!(
            installed(
                json!({"version":1,"action":"review","goalId":goal,"requestId":new_id(),
                "draft":a["review"]["draft"]})
            )
            .unwrap_err()
            .code,
            "one_employer_cannot_send"
        );
        assert_eq!(
            installed(
                json!({"version":1,"action":"authorize","goalId":goal,"requestId":new_id(),
                "reviewId":a["review"]["id"],"reviewDigest":a["reviewDigest"]})
            )
            .unwrap_err()
            .code,
            "one_employer_cannot_send"
        );
        // A kept approval can be paused or revoked, never resumed.
        control("pause", &second, 1);
        assert_eq!(
            installed(
                json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":second,"expectedRevision":2,"change":"resume"})
            )
            .unwrap_err()
            .code,
            "one_employer_cannot_send"
        );
        control("resume", &second, 2);
        let overlapping = review(
            "first-bakery",
            "CV@first.example.invalid",
            60,
            3,
            "Changed template",
        );
        let reject_overlap = || {
            assert_eq!(
                authorize(&overlapping, &new_id()).unwrap_err().code,
                "mandate_already_configured"
            );
        };
        reject_overlap();
        control("pause", &first, 1);
        reject_overlap();
        control("resume", &first, 2);
        let new_employer = retain_candidates().await;
        a_failed_check_holds_only_its_approval(root, goal, &first, &mail, now()).await;
        {
            // An approval whose account cannot be used is passed over, and the
            // approval of another account sends.
            let profile = copy_profile(root);
            let root = profile.path();
            let other = SyntheticMail {
                id: new_id(),
                generation: new_id(),
                messages: Mutex::default(),
            };
            let invoke = |value: Value| {
                execute(root, serde_json::from_value(value).unwrap(), &other, at).unwrap()
            };
            invoke(
                json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":second,"expectedRevision":3,"change":"revoke"}),
            );
            let mut draft = b["review"]["draft"].clone();
            draft["accountId"] = json!(other.id);
            draft["accountGeneration"] = json!(other.generation);
            let staged = invoke(json!({"version":1,"action":"review","goalId":goal,
                "requestId":new_id(),"draft":draft}));
            let third = new_id();
            invoke(
                json!({"version":1,"action":"authorize","goalId":goal,"requestId":third,
                "reviewId":staged["review"]["id"],"reviewDigest":staged["reviewDigest"]}),
            );
            assert_eq!(next_ready(root, now()).unwrap().unwrap().mandate.id, first);
            let connected = |mandate: &Mandate| account_hold(&other, &mandate.review).is_none();
            // It passes by the vacancies of other employers, then sends to its own.
            for _ in 0..12 {
                let Next::Ready(ready) = select_ready(root, now(), connected, |_| true).unwrap()
                else {
                    break;
                };
                assert_eq!(ready.mandate.id, third);
                let turn = run(root, &ready, &other, now, |claim| Some(claim()))
                    .await
                    .unwrap();
                if turn["status"] == "connector_accepted" {
                    break;
                }
            }
            assert_eq!(other.messages.lock().unwrap().len(), 1);
        }
        {
            // One excluded employer holds its own approval. The worker goes on
            // to the other approval, which sends exactly once.
            let profile = copy_profile(root);
            let root = profile.path();
            let sent = SyntheticMail {
                id: mail.id.clone(),
                generation: mail.generation.clone(),
                messages: Mutex::default(),
            };
            // An account which is no longer connected as approved never reads Active.
            let signed_in_again = SyntheticMail {
                id: mail.id.clone(),
                generation: new_id(),
                messages: Mutex::default(),
            };
            let listed = execute(
                root,
                serde_json::from_value(json!({"version":1,"action":"list","goalId":goal})).unwrap(),
                &signed_in_again,
                now(),
            )
            .unwrap();
            for row in listed["mandates"].as_array().unwrap() {
                if row["id"] == first {
                    assert_eq!(row["status"], "held");
                    assert_eq!(row["holdReason"], "account_disconnected");
                }
            }
            exclude(root, goal, "First", Some("first.example.invalid"));
            let profile_before = copy_profile(root);
            let listed = list(root, goal, now(), true).unwrap();
            let row = listed["mandates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == first)
                .unwrap();
            assert_eq!(row["status"], "held");
            assert_eq!(row["holdReason"], "employer_excluded");
            let mut reasons = Vec::new();
            // Neither publication names its employer, so the worker also waits
            // for the other one until the person says it is not the excluded one.
            while let Some(ready) = next_ready(root, now()).unwrap() {
                if ready.mandate.id == second && reasons.contains(&Some("employer_unknown".into()))
                {
                    break;
                }
                let turn = run(root, &ready, &sent, now, |claim| Some(claim()))
                    .await
                    .unwrap();
                reasons.push(turn["reason"].as_str().map(str::to_owned));
                assert!(reasons.len() < 12, "{reasons:?}");
            }
            assert!(
                reasons.contains(&Some("employer_excluded".into())),
                "{reasons:?}"
            );
            assert!(
                reasons.contains(&Some("employer_unknown".into())),
                "{reasons:?}"
            );
            assert!(sent.messages.lock().unwrap().is_empty());
            // A second copy of the profile before any turn passed anything by.
            let answered = copy_profile(profile_before.path());
            let root = answered.path();
            for _ in 0..12 {
                let Some(ready) = next_ready(root, now()).unwrap() else {
                    break;
                };
                if ready.mandate.id == second {
                    let vacancy = matching::adopt_for_packet(root, campaign, ready.assessment_id)
                        .unwrap()
                        .selection
                        .vacancy_id;
                    employer_exclusions::execute(
                        root,
                        employer_exclusions::Input::AllowJob {
                            goal_id: goal.to_string(),
                            vacancy_id: vacancy,
                        },
                    )
                    .unwrap();
                }
                run(root, &ready, &sent, now, |claim| Some(claim()))
                    .await
                    .unwrap();
                if !sent.messages.lock().unwrap().is_empty() {
                    break;
                }
            }
            let messages = sent.messages.lock().unwrap();
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].recipient, "hire@second.example.invalid");
            // The counts below read the same messages.
            drop(messages);
            assert_eq!(document_counts(root, &sent).1, 1);
        }
        // A qualifying publication of the first employer, to ask about it later.
        let mut probe = None;
        for (mandate, expected) in [
            (&first, "held"),
            (&second, "held"),
            (&first, "uncertain"),
            (&second, "held"),
            (&second, "connector_accepted"),
        ] {
            let ready = next_ready(root, now()).unwrap().unwrap();
            assert_eq!(&ready.mandate.id, mandate);
            let source = ready.source(root, now()).ok().map(|(_, source)| source);
            assert_eq!(
                run(root, &ready, &mail, now, |claim| Some(claim()))
                    .await
                    .unwrap()["status"],
                expected
            );
            if let Some(source) = source.filter(|s| s.identity.tenant == "first-bakery") {
                probe = Some((ready, source));
            }
        }
        let probe = probe.expect("a qualifying publication of the first employer");
        let grants = list(root, goal, now(), true).unwrap();
        for (id, delta, status) in [(&first, 1800, "active"), (&second, 2700, "cap_reached")] {
            let row = grants["mandates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == *id)
                .unwrap();
            assert_eq!(row["used"], 1);
            assert_eq!(row["nextAt"], now() + delta);
            assert_eq!(row["status"], status);
        }
        assert!(next_ready(root, now()).unwrap().is_none());
        {
            let saved = |id: &str| {
                Store::new(root)
                    .read_history(|db| load(db, id))
                    .unwrap()
                    .unwrap()
            };
            // An approval which reached its cap is not written to again.
            let capped = saved(&second);
            record_checks(root, now() + 600, |_| true).unwrap();
            assert_eq!(saved(&second), capped);
            let mut corrected = saved(&first);
            assert_eq!(
                corrected.last_check.as_ref().unwrap()["checkedAt"],
                now() + 600
            );
            // A turn recorded while the clock was ahead does not outweigh the
            // later check made after the clock was corrected.
            corrected.last_check = Some(json!({"at":now() + 3000,"checkedAt":now()}));
            assert_eq!(
                standing(root, None, &corrected, now(), true),
                ("active", None)
            );
            // A campaign which cannot be read is not reported as changed.
            let profile = copy_profile(root);
            std::fs::write(profile.path().join("campaigns.sqlite3"), b"not a database").unwrap();
            assert_eq!(
                standing(profile.path(), None, &corrected, now(), true),
                ("held", Some(json!("campaign_unreadable")))
            );
        }
        control("revoke", &first, 3);
        // The question the worker asks before it sends for a new employer.
        let held = || {
            Store::new(root)
                .read_history(|db| probe.0.has_specific_approval(db, &probe.1))
                .unwrap()
                .unwrap()
        };
        assert!(held());
        let include = |mandate: &str, revision: u64, request: &str| {
            invoke(
                json!({"version":1,"action":"control","goalId":goal,"requestId":request,
                "mandateId":mandate,"expectedRevision":revision,"change":"include_employer"}),
            )
        };
        let replacement = new_id();
        authorize(&overlapping, &replacement).unwrap();
        assert_eq!(
            include(&first, 4, &new_id()).unwrap_err().code,
            "employer_approval_still_open"
        );
        assert_eq!(
            include(&replacement, 1, &new_id()).unwrap_err().code,
            "mandate_unavailable"
        );
        control("revoke", &replacement, 1);
        assert!(held());
        let before = document_counts(root, &mail);
        let request = new_id();
        let included = include(&first, 4, &request).unwrap();
        assert_eq!(included["mandate"]["status"], "revoked");
        assert_eq!(included["mandate"]["employerReleased"], true);
        assert_eq!(include(&first, 4, &request).unwrap(), included);
        assert_eq!(
            include(&first, 5, &new_id()).unwrap_err().code,
            "mandate_unavailable"
        );
        assert!(!held());
        assert_eq!(document_counts(root, &mail), before);
        let fresh = review(
            "first-bakery",
            "cv@first.example.invalid",
            60,
            3,
            "Fresh template",
        );
        authorize(&fresh, &new_id()).unwrap();

        // A new employer stays in the ordinary packet and individual Gmail-review path.
        let adopted = matching::adopt_for_packet(root, campaign, new_employer).unwrap();
        let reviews = campaign_document_packet::Reviews::default();
        let packet = reviews
            .review(
                root,
                campaign,
                new_employer,
                &adopted.selection,
                &[Member {
                    role: Role::Cv,
                    file_version_id: original.file_version_id,
                    filename: original.filename,
                    content_digest: original.content_digest,
                }],
            )
            .unwrap();
        let packet = reviews.save(root, &packet.operation).unwrap();
        let email = crate::goal_agent::types::CampaignMailPacket {
            campaign_id: campaign,
            assessment_id: new_employer,
            operation: packet.operation,
        };
        let mut session = crate::goal_agent::types::Session::empty(&goal.to_string());
        delivery::review(
            root,
            &mut session,
            &mail,
            delivery::MailDraft {
                account_id: &mail.id,
                account_generation: &mail.generation,
                recipient: "jobs@new.example.invalid",
                subject: "Individual bakery application",
                body: "Please review my CV.",
                campaign_packet: Some(&email),
                panta_packet: None,
            },
        )
        .unwrap();
        assert_eq!(
            session.applications[0].status,
            crate::goal_agent::types::DeliveryStatus::Review
        );
        let messages = mail.messages.lock().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].recipient, "cv@first.example.invalid");
        assert_eq!(messages[0].subject, "First bakery CV");
        assert_eq!(messages[1].recipient, "hire@second.example.invalid");
        assert_eq!(messages[1].subject, "Second bakery CV");
    }

    #[test]
    fn reads_attempts_in_fresh_process() {
        let Some(root) = std::env::var_os("KAREERO_GMAIL_ATTEMPTS_TEST_ROOT") else {
            return;
        };
        let goal = std::env::var("KAREERO_GMAIL_ATTEMPTS_TEST_GOAL")
            .unwrap()
            .parse()
            .unwrap();
        let at = std::env::var("KAREERO_GMAIL_ATTEMPTS_TEST_AT")
            .unwrap()
            .parse()
            .unwrap();
        let expected: Value =
            serde_json::from_str(&std::env::var("KAREERO_GMAIL_ATTEMPTS_TEST_EXPECTED").unwrap())
                .unwrap();
        let reopened = list(Path::new(&root), goal, at, true).unwrap();
        assert_eq!(reopened["mandates"][0], expected);
    }

    pub(crate) async fn exercise<F: Future<Output = ()>, G: Future<Output = Uuid>>(
        root: &Path,
        goal: Uuid,
        campaign: Uuid,
        at: i64,
        instruction: Option<&ObservedInstruction>,
        retain_candidates: impl FnOnce() -> F,
        retain_replacement_candidate: impl FnOnce() -> G,
    ) {
        let mail = SyntheticMail {
            id: new_id(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        let bytes = b"%PDF-1.7\nSynthetic bakery CV".to_vec();
        let inspected = career_documents::inspect("synthetic-cv.pdf", bytes.clone()).unwrap();
        let original = DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap();
        let invoke =
            |value: Value, when| execute(root, serde_json::from_value(value).unwrap(), &mail, when);
        assert!(next_ready(root, at).unwrap().is_none());
        let review_id = new_id();
        let mut input = json!({"version":1,"action":"review","goalId":goal,"requestId":review_id,"draft":{
            "campaignId":campaign,"campaignRevision":1,"accountId":mail.id,"accountGeneration":mail.generation,
            "tenant":"synthetic","mailbox":"applications@example.invalid","subject":"Bakery application",
            "body":"Please find my CV attached.","document":{"fileVersionId":original.file_version_id,
                "filename":original.filename,"contentDigest":original.content_digest},
            "intervalMinutes":15,"maxAttempts":2,"expiresAt":at+3500
        }});
        if let Some(selected) = instruction {
            let list = invoke(json!({"version":1,"action":"list","goalId":goal}), at).unwrap();
            assert!(
                list["instructions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e == &json!(selected))
            );
            input["draft"]["instructionAssessmentId"] = json!(selected.assessment_id);
            let mut wrong = input.clone();
            wrong["requestId"] = json!(new_id());
            wrong["draft"]["mailbox"] = json!("other@example.invalid");
            assert_eq!(invoke(wrong, at).unwrap_err().code, "instruction_changed");
        }
        let mut review = invoke(input, at).unwrap();
        if instruction.is_some() {
            // Keep the original request hash and give these profiles a pre-origin review receipt.
            let mut legacy: ClassReview = serde_json::from_value(review["review"].clone()).unwrap();
            legacy.document_origin = None;
            review["reviewDigest"] = json!(digest(&legacy).unwrap());
            review["review"] = json!(legacy);
            Store::new(root)
                .write_history(|tx| {
                    tx.execute(
                        "UPDATE gmail_mandate_requests SET receipt=?2 WHERE id=?1",
                        params![review_id, encode(&review)?],
                    )?;
                    Ok(())
                })
                .unwrap();
        }
        if let Some(selected) = instruction {
            assert_eq!(review["review"]["instruction"], json!(selected));
        }
        assert!(next_ready(root, at).unwrap().is_none());
        if instruction.is_none() {
            check_readable_changed_original(root, goal, at, &mail, &review);
        }
        let id = new_id();
        let authorization = json!({"version":1,"action":"authorize","goalId":goal,"requestId":id,
            "reviewId":review_id,"reviewDigest":review["reviewDigest"]});
        let authorized = invoke(authorization.clone(), at).unwrap();
        assert_eq!(invoke(authorization.clone(), at).unwrap(), authorized);
        assert_eq!(mail.messages.lock().unwrap().len(), 0);
        retain_candidates().await;
        let clock = || at + 10;
        if instruction.is_some() {
            let previous = next_ready(root, clock()).unwrap().unwrap();
            assert_eq!(
                run(root, &previous, &mail, clock, |claim| Some(claim()))
                    .await
                    .unwrap()["reason"],
                "candidate_outside_class"
            );
        }
        let first = next_ready(root, clock()).unwrap().unwrap();
        let held = run(root, &first, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(held["reason"], "candidate_outside_class");
        let second = next_ready(root, clock()).unwrap().unwrap();
        if instruction.is_none() {
            check_original_at_claim(root, &second, &mail, clock()).await;
        }
        let control = |change, revision| {
            json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
            "mandateId":id,"expectedRevision":revision,"change":change})
        };
        invoke(control("pause", 1), clock()).unwrap();
        let raced = run(root, &second, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(raced["status"], "mandate_changed");
        assert!(next_ready(root, clock()).unwrap().is_none());
        invoke(control("resume", 2), clock()).unwrap();
        let second = next_ready(root, clock()).unwrap().unwrap();
        let changed_account = SyntheticMail {
            id: mail.id.clone(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        assert_eq!(
            run(
                root,
                &second,
                &changed_account,
                clock,
                |claim| Some(claim())
            )
            .await
            .unwrap_err()
            .code,
            "account_changed"
        );
        let idle = run(root, &second, &mail, clock, |_| None).await.unwrap();
        assert_eq!(idle["status"], "idle");
        assert!(mail.messages.lock().unwrap().is_empty());
        let unknown = run(root, &second, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(unknown["status"], "uncertain");
        assert!(listed_under_approvals(root, goal, "42", &[false]));
        assert!(next_ready(root, at + 900).unwrap().is_none());
        assert!(
            run(root, &second, &mail, clock, |claim| Some(claim()))
                .await
                .unwrap()["status"]
                == "mandate_changed"
        );
        assert_eq!(mail.messages.lock().unwrap().len(), 1);
        let third = next_ready(root, at + 910).unwrap().unwrap();
        let accepted = run(root, &third, &mail, || at + 910, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(accepted["status"], "connector_accepted");
        assert!(listed_under_approvals(root, goal, "43", &[true, false]));
        assert!(next_ready(root, at + 2000).unwrap().is_none());
        let capped = Store::new(root)
            .read_history(|conn| load(conn, &id))
            .unwrap()
            .unwrap();
        assert!(
            gmail_candidates::next(root, &capped.review.class, capped.cursor)
                .unwrap()
                .is_some()
        );
        {
            let sent = mail.messages.lock().unwrap();
            assert_eq!(sent.len(), 2);
            for envelope in &*sent {
                assert_eq!(envelope.subject, "Bakery application");
                assert_eq!(envelope.body, "Please find my CV attached.");
                assert_eq!(envelope.recipient, "applications@example.invalid");
                assert_eq!(envelope.attachments[0].bytes, bytes);
                assert_eq!(envelope.attachments.len(), 1);
            }
        }
        let recovered = list(root, goal, at + 2000, true).unwrap();
        assert_eq!(recovered["mandates"][0]["used"], 2);
        assert_eq!(recovered["mandates"][0]["status"], "cap_reached");
        let expected = json!([accepted["attempt"], unknown["attempt"]]);
        assert_eq!(recovered["mandates"][0]["attempts"], expected);
        for (index, posting, organization) in
            [(0, "43", json!("Synthetic Bakery")), (1, "42", Value::Null)]
        {
            assert_eq!(
                expected[index]["snapshot"],
                json!({
                    "title":"Synthetic bakery posting",
                    "officialIdentity":{"authority":"greenhouse","tenant":"synthetic","postingId":posting},
                    "organization":organization,
                    "recipient":"applications@example.invalid",
                    "document":review["review"]["draft"]["document"],
                })
            );
            assert_eq!(
                expected[index]["documentBytes"],
                review["review"]["documentBytes"]
            );
            assert_eq!(expected[index]["documentOrigin"], "provided");
        }
        if instruction.is_some() {
            import_cv(root, b"%PDF-1.7\nSynthetic same-name replacement");
        }
        remove_retained_original(root, &review["review"]["draft"]["document"]);
        let baseline = document_counts(root, &mail);
        assert_eq!(invoke(authorization, at).unwrap(), authorized);
        let cold_read = |expected: &Value| {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(module_path!(), "::reads_attempts_in_fresh_process")
                        .split_once("::")
                        .unwrap()
                        .1,
                ])
                .env("KAREERO_GMAIL_ATTEMPTS_TEST_ROOT", root)
                .env("KAREERO_GMAIL_ATTEMPTS_TEST_GOAL", goal.to_string())
                .env("KAREERO_GMAIL_ATTEMPTS_TEST_AT", (at + 2000).to_string())
                .env("KAREERO_GMAIL_ATTEMPTS_TEST_EXPECTED", expected.to_string())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && stdout.contains("1 passed"),
                "{stdout}\n{}",
                String::from_utf8_lossy(&child.stderr)
            );
        };
        cold_read(&recovered["mandates"][0]);
        let mut legacy = expected[0].clone();
        let old_fields = legacy.as_object_mut().unwrap();
        for field in ["snapshot", "documentBytes", "documentOrigin"] {
            old_fields.remove(field);
        }
        Store::new(root)
            .write_history(|tx| {
                tx.execute(
                    "UPDATE gmail_mandate_attempts SET record=?2 WHERE id=?1",
                    params![legacy["attemptId"].as_str().unwrap(), legacy.to_string()],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            list(root, goal, at + 2000, true).unwrap()["mandates"][0]["attempts"][0],
            legacy
        );
        let mut legacy_readback = recovered["mandates"][0].clone();
        legacy_readback["attempts"][0] = legacy;
        cold_read(&legacy_readback);
        assert_eq!(document_counts(root, &mail), baseline);
        let selection = serde_json::from_value::<crate::vacancy_assessment::Selection>(
            unknown["attempt"]["selection"].clone(),
        )
        .unwrap();
        let source = crate::assessment_store::choices(
            root,
            crate::vacancies::GetInput {
                goal_id: selection.goal_id,
                vacancy_id: selection.vacancy_id,
            },
        )
        .unwrap()
        .remove(0)
        .source;
        let mut other_goal = source;
        other_goal.goal_id = new_id();
        assert_eq!(
            history::claim_portal(root, &other_goal, &new_id())
                .unwrap_err()
                .code,
            "duplicate_application"
        );
        invoke(control("revoke", 3), at + 2001).unwrap();
        let revoked = &list(root, goal, at + 2002, true).unwrap()["mandates"][0];
        assert_eq!(revoked["status"], "revoked");
        if instruction.is_none() {
            let replacement = review_replacement_after_original_is_unavailable(
                root,
                goal,
                at + 2002,
                &mail,
                revoked,
            );
            let new_assessment = retain_replacement_candidate().await;
            let clock = || at + 2004;
            let baseline = document_counts(root, &mail);
            let ready = loop {
                let ready = next_ready(root, clock()).unwrap().unwrap();
                assert_eq!(ready.mandate.id, replacement);
                if ready.assessment_id == new_assessment {
                    break ready;
                }
                assert_eq!(
                    run(root, &ready, &mail, clock, |claim| Some(claim()))
                        .await
                        .unwrap()["reason"],
                    "candidate_outside_class"
                );
            };
            assert_eq!(document_counts(root, &mail), baseline);
            let refused = run(root, &ready, &mail, clock, |claim| {
                let mut admitted = claim().unwrap();
                let (_, envelope) = admitted.delivery.as_mut().unwrap();
                let reserved = document_counts(root, &mail);
                assert_eq!(
                    reserved,
                    (baseline.0, baseline.1 + 1, baseline.2 + 1, baseline.3)
                );
                assert_eq!(
                    envelope.attachments[0].bytes,
                    b"%PDF-1.7\nSynthetic same-name replacement"
                );
                // Simulate expiry at the transport boundary after the claim commits.
                envelope.expires_at = Some(OffsetDateTime::UNIX_EPOCH);
                Some(Ok(admitted))
            })
            .await
            .unwrap();
            assert_eq!(refused["status"], "not_sent");
            assert_eq!(
                document_counts(root, &mail),
                (baseline.0, baseline.1 + 1, baseline.2, baseline.3)
            );
            let listed = list(root, goal, clock(), true).unwrap();
            assert_eq!(listed["mandates"][0]["used"], 1);
            assert_eq!(listed["mandates"][0]["attempts"][0], refused["attempt"]);
            assert_eq!(&listed["mandates"][1], revoked);
        }
    }
}
