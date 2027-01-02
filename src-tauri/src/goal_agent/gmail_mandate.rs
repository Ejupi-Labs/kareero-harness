use super::{
    delivery::{self, Account, Mail},
    employer_exclusions, history,
    providers::Connections,
    store::{self, Store},
    types::{AgentError, Result, new_id, text, unavailable, uuid},
};
use crate::{
    campaign::{
        self,
        gmail_candidates::{self, Class, InstructionPolicy, ObservedInstruction},
    },
    career_documents::{DocumentMember, DocumentOrigin, DocumentStore, VerifiedMember},
    goal_store::GoalStore,
    profile_facts::ProfileFact,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use tauri::Manager;
use time::OffsetDateTime;
use uuid::Uuid;

mod worker;
pub(super) use worker::EmployerMailClaim;
pub(crate) use worker::poll_ready;
#[cfg(test)]
pub(crate) use worker::tests as worker_tests;

pub(super) const SCHEMA: [(&str, &str); 3] = [
    (
        "gmail_mandates",
        "CREATE TABLE gmail_mandates (id TEXT PRIMARY KEY,goal TEXT NOT NULL,campaign TEXT NOT NULL,review TEXT NOT NULL UNIQUE,record TEXT NOT NULL) STRICT",
    ),
    (
        "gmail_mandate_requests",
        "CREATE TABLE gmail_mandate_requests (id TEXT PRIMARY KEY,digest TEXT NOT NULL,receipt TEXT NOT NULL) STRICT",
    ),
    (
        "gmail_mandate_attempts",
        "CREATE TABLE gmail_mandate_attempts (id TEXT PRIMARY KEY,mandate TEXT NOT NULL REFERENCES gmail_mandates(id),assessment TEXT NOT NULL,record TEXT NOT NULL,UNIQUE(mandate,assessment)) STRICT",
    ),
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Original {
    file_version_id: String,
    filename: String,
    content_digest: String,
}

impl Original {
    fn member(&self) -> DocumentMember {
        DocumentMember {
            file_version_id: self.file_version_id.clone(),
            filename: self.filename.clone(),
            content_digest: self.content_digest.clone(),
        }
    }

    fn read(&self, root: &Path) -> Result<VerifiedMember> {
        DocumentStore::new(root)
            .read_verified_members(&[self.member()])
            .map_err(|_| AgentError::new("stale_packet"))?
            .pop()
            .ok_or_else(|| AgentError::new("stale_packet"))
    }

    fn content_type(&self) -> Result<&'static str> {
        original_content_type(&self.filename)
    }
}

pub(crate) fn original_content_type(filename: &str) -> Result<&'static str> {
    match filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("pdf") => Ok("application/pdf"),
        Some("docx") => {
            Ok("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        }
        _ => Err(AgentError::new("unsupported_mail_attachments")),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum OriginalOrigin {
    Provided,
}

fn require_original(
    file: &VerifiedMember,
    expected_bytes: Option<usize>,
) -> Result<OriginalOrigin> {
    if file.origin != DocumentOrigin::Provided {
        return Err(AgentError::new("original_required"));
    }
    if expected_bytes.is_some_and(|length| length != file.bytes.len()) {
        return Err(AgentError::new("stale_packet"));
    }
    Ok(OriginalOrigin::Provided)
}

fn verify_original(root: &Path, document: &Original, byte_length: usize) -> Result<Value> {
    let file = document.read(root)?;
    let origin = require_original(&file, Some(byte_length))?;
    Ok(json!({
        "version":1,"status":"original_verified","document":{
            "fileVersionId":file.member.file_version_id,"filename":file.member.filename,
            "contentDigest":file.member.content_digest,"byteLength":file.bytes.len(),"origin":origin,
        },
    }))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FutureEmployers {
    domains: Vec<String>,
}

impl FutureEmployers {
    fn valid(&self) -> bool {
        self.domains.len() <= 20
            && self.domains.iter().enumerate().all(|(index, domain)| {
                let address = format!("cv@{domain}");
                delivery::address(&address).is_ok_and(|normalized| normalized == address)
                    && !self.domains[..index].contains(domain)
            })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Draft {
    campaign_id: Uuid,
    campaign_revision: i64,
    account_id: String,
    account_generation: String,
    tenant: String,
    mailbox: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instruction_assessment_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    future_employers: Option<FutureEmployers>,
    subject: String,
    body: String,
    document: Original,
    interval_minutes: u16,
    max_attempts: u8,
    expires_at: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClassReview {
    id: String,
    draft: Draft,
    class: Class,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instruction: Option<ObservedInstruction>,
    account_label: String,
    sender_key: String,
    document_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    document_origin: Option<OriginalOrigin>,
    confirmed_facts: Vec<ProfileFact>,
    confirm_until: i64,
}

impl ClassReview {
    fn instruction_policy(&self) -> InstructionPolicy<'_> {
        InstructionPolicy {
            tenant: &self.draft.tenant,
            mailbox: &self.draft.mailbox,
            observed: self.instruction.as_ref(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Active,
    Paused,
    Revoked,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mandate {
    id: String,
    revision: u64,
    state: State,
    review: ClassReview,
    review_digest: String,
    authorized_at: i64,
    used: u8,
    next_at: i64,
    cursor: i64,
    last_check: Option<Value>,
    /// The person let new verified employers include this approval's board again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    employer_released: bool,
    /// Vacancies which the excluded employers made automatic sending pass by,
    /// the latest last. Written only once a history holds exclusions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    passed_by: Vec<PassedBy>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PassedBy {
    title: String,
    employer: String,
    reason: String,
    /// The name of the exclusion which covers or resembles the employer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exclusion: Option<String>,
    at: i64,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Control {
    Pause,
    Resume,
    Revoke,
    IncludeEmployer,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Input {
    List {
        version: u8,
        goal_id: Uuid,
    },
    VerifyOriginal {
        version: u8,
        goal_id: Uuid,
        document: Original,
        byte_length: usize,
    },
    Review {
        version: u8,
        goal_id: Uuid,
        request_id: String,
        draft: Box<Draft>,
    },
    Authorize {
        version: u8,
        goal_id: Uuid,
        request_id: String,
        review_id: String,
        review_digest: String,
    },
    Control {
        version: u8,
        goal_id: Uuid,
        request_id: String,
        mandate_id: String,
        expected_revision: u64,
        change: Control,
    },
}

impl Input {
    fn scope(&self) -> (u8, Uuid, Option<&str>) {
        match self {
            Self::List { version, goal_id }
            | Self::VerifyOriginal {
                version, goal_id, ..
            } => (*version, *goal_id, None),
            Self::Review {
                version,
                goal_id,
                request_id,
                ..
            }
            | Self::Authorize {
                version,
                goal_id,
                request_id,
                ..
            }
            | Self::Control {
                version,
                goal_id,
                request_id,
                ..
            } => (*version, *goal_id, Some(request_id)),
        }
    }
}

fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| unavailable())
}

fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(|_| unavailable())
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(store::sha_hex(encode(value)?.as_bytes()))
}

fn time_now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn reviewed_account(review: &ClassReview) -> Account {
    Account {
        id: review.draft.account_id.clone(),
        generation: review.draft.account_generation.clone(),
        label: review.account_label.clone(),
        sender_key: review.sender_key.clone(),
    }
}

fn bound_account(review: &ClassReview, mail: &impl Mail) -> Result<Account> {
    let account = mail.account(&review.draft.account_id, &review.draft.account_generation)?;
    if account != reviewed_account(review) {
        return Err(AgentError::new("account_changed"));
    }
    Ok(account)
}

/// The worker serves an approval which names one employer only while it can guard
/// the sending record up to the moment of sending.
fn kind_can_send(draft: &Draft, expiring_ready: impl FnOnce() -> bool) -> bool {
    draft.future_employers.is_some() || expiring_ready()
}

fn resolve(
    root: &Path,
    goal: Uuid,
    id: &str,
    draft: Draft,
    mail: &impl Mail,
    one_employer_sends: bool,
    at: i64,
) -> Result<ClassReview> {
    uuid(&draft.account_id)?;
    uuid(&draft.account_generation)?;
    let valid_destination = match &draft.future_employers {
        Some(policy) => {
            draft.tenant.is_empty()
                && draft.mailbox.is_empty()
                && draft.instruction_assessment_id.is_none()
                && policy.valid()
        }
        None => {
            !draft.tenant.is_empty()
                && draft.tenant.len() <= 80
                && draft.tenant.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
                && delivery::address(&draft.mailbox)? == draft.mailbox
        }
    };
    if !valid_destination
        || text(&draft.subject, 180, false, false)? != draft.subject
        || text(&draft.body, 4000, false, true)? != draft.body
        || !(15..=1440).contains(&draft.interval_minutes)
        || !(1..=20).contains(&draft.max_attempts)
        || !(at + 1..=at + 31 * 86400).contains(&draft.expires_at)
    {
        return Err(AgentError::new("invalid_mandate"));
    }
    if !kind_can_send(&draft, || one_employer_sends) {
        return Err(AgentError::new("one_employer_cannot_send"));
    }
    let class = gmail_candidates::class(root, goal, draft.campaign_id, draft.campaign_revision)
        .map_err(|_| AgentError::new("campaign_changed"))?;
    if draft.expires_at > class.expires_at {
        return Err(AgentError::new("mandate_outlasts_campaign"));
    }
    let instruction = draft
        .instruction_assessment_id
        .map(|id| {
            let example = gmail_candidates::example(root, &class, id, at)
                .map_err(|_| AgentError::new("instruction_changed"))?;
            if example.tenant != draft.tenant || example.mailbox != draft.mailbox {
                return Err(AgentError::new("instruction_changed"));
            }
            Ok(example)
        })
        .transpose()?;
    let facts = crate::profile_fact_store::ProfileFactStore::new(root)
        .list()
        .map_err(|_| unavailable())?;
    let confirmed_facts = class
        .matching
        .selected_facts
        .iter()
        .map(|selected| {
            facts
                .iter()
                .find(|fact| fact.id == selected.id && fact.revision == selected.revision)
                .cloned()
                .ok_or_else(|| AgentError::new("profile_facts_changed"))
        })
        .collect::<Result<Vec<_>>>()?;
    let account = mail.account(&draft.account_id, &draft.account_generation)?;
    if account.id != draft.account_id || account.generation != draft.account_generation {
        return Err(AgentError::new("account_changed"));
    }
    let file = draft.document.read(root)?;
    let document_origin = require_original(&file, None)?;
    let document_bytes = file.bytes.len();
    if !provider_connections::gmail::supports_attachments(
        draft.body.len(),
        std::iter::once((
            draft.document.filename.as_str(),
            draft.document.content_type()?,
            document_bytes,
        )),
    ) {
        return Err(AgentError::new("unsupported_mail_attachments"));
    }
    let confirm_until = draft.expires_at.min(at + 15 * 60);
    Ok(ClassReview {
        id: id.into(),
        draft,
        class,
        instruction,
        account_label: account.label,
        sender_key: account.sender_key,
        document_bytes,
        document_origin: Some(document_origin),
        confirmed_facts,
        confirm_until,
    })
}

/// The refusal and hold of an approval beside one which cannot be read.
const APPROVAL_UNREADABLE: &str = "approval_unreadable";

/// A stored name, also when damage left it something other than text. A name read
/// like this finds no record, so its row is listed as unreadable and fails nothing.
fn saved_text(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<String> {
    Ok(String::from_utf8_lossy(row.get_ref(column)?.as_bytes().unwrap_or_default()).into_owned())
}

/// The approvals which can be read, in the order they were saved. They are chosen
/// from here rather than in a query, so that one which cannot be read fails nothing.
fn readable_approvals(conn: &Connection) -> Result<Vec<Mandate>> {
    let ids = conn
        .prepare("SELECT id FROM gmail_mandates ORDER BY rowid")?
        .query_map([], |row| saved_text(row, 0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(ids.iter().filter_map(|id| load(conn, id).ok()).collect())
}

impl Mandate {
    fn belongs_to(&self, class: &Class) -> bool {
        self.review.class.goal_id == class.goal_id
            && self.review.class.campaign_id == class.campaign_id
    }

    /// Whether this approval names one employer, on this board.
    fn names_board(&self, tenant: &str) -> bool {
        self.review.draft.future_employers.is_none()
            && self.review.draft.tenant.eq_ignore_ascii_case(tenant)
    }
}

/// The approvals of a goal which cannot be read, each with its campaign. They are
/// listed and left as saved, and nothing is sent for them.
fn unreadable_approvals(conn: &Connection, goal: Uuid) -> Result<Vec<(String, String)>> {
    let mut query =
        conn.prepare("SELECT id,campaign FROM gmail_mandates WHERE goal=?1 ORDER BY rowid DESC")?;
    let rows = query
        .query_map([goal.to_string()], |row| {
            Ok((saved_text(row, 0)?, saved_text(row, 1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter(|(id, _)| !load(conn, id).is_ok_and(|mandate| mandate.review.class.goal_id == goal))
        .collect())
}

fn campaign_has_unreadable(conn: &Connection, class: &Class) -> Result<bool> {
    let campaign = class.campaign_id.to_string();
    Ok(unreadable_approvals(conn, class.goal_id)?
        .iter()
        .any(|(_, other)| *other == campaign))
}

fn load(conn: &Connection, id: &str) -> Result<Mandate> {
    let row: Option<String> = conn
        .query_row("SELECT record FROM gmail_mandates WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let saved: Mandate = decode(&row.ok_or_else(|| AgentError::new("mandate_unavailable"))?)?;
    if saved.id != id || digest(&saved.review)? != saved.review_digest {
        return Err(unavailable());
    }
    Ok(saved)
}

fn save(tx: &Transaction<'_>, mandate: &Mandate) -> Result<()> {
    if tx.execute(
        "UPDATE gmail_mandates SET record=?2 WHERE id=?1",
        params![mandate.id, encode(mandate)?],
    )? != 1
    {
        return Err(unavailable());
    }
    Ok(())
}

/// How long a recorded worker check shows that something is running.
const CHECK_HOLDS_SECONDS: i64 = 5 * 60;

/// The recorded check nearest to now: a time written while the clock was wrong
/// must not hide a later, correct one.
fn checked_at(mandate: &Mandate, now: i64) -> Option<i64> {
    let check = mandate.last_check.as_ref()?;
    [&check["checkedAt"], &check["at"]]
        .iter()
        .filter_map(|time| time.as_i64())
        .min_by_key(|time| now.abs_diff(*time))
}

/// The troubles which leave an approval waiting at its vacancy and which only
/// the next turn of the worker can find to be over. Receipts saved before a check
/// said that it waits are read by these.
const WAITS: [&str; 10] = [
    "account_unavailable",
    "account_changed",
    "connection_changed",
    "connection_unavailable",
    "connection_unsupported",
    "sign_in_refused",
    "vault_unavailable",
    "stale_packet",
    "original_required",
    "unsupported_mail_attachments",
];

fn waiting_at_vacancy(mandate: &Mandate) -> Option<&str> {
    let check = mandate.last_check.as_ref()?;
    check["reason"].as_str().filter(|reason| {
        check["status"] == "held" && (check["waiting"] == true || WAITS.contains(reason))
    })
}

/// Why the Gmail account of an approval cannot be used, as its saved
/// connection reads. The page and the worker both ask this.
fn account_hold(mail: &impl Mail, review: &ClassReview) -> Option<&'static str> {
    match mail.saved_account(&reviewed_account(review)) {
        Ok(()) => None,
        Err(error) if error.code == "connection_unavailable" => Some("account_unreadable"),
        Err(_) => Some("account_disconnected"),
    }
}

/// What a person reads about an approval, from the checks the worker applies.
fn standing(
    root: &Path,
    open: Option<&Connection>,
    mandate: &Mandate,
    at: i64,
    one_employer_sends: bool,
) -> (&'static str, Option<Value>) {
    let status = match mandate.state {
        State::Revoked => "revoked",
        _ if mandate.review.draft.expires_at <= at => "expired",
        _ if !kind_can_send(&mandate.review.draft, || one_employer_sends) => "cannot_send",
        State::Paused => "paused",
        _ if mandate.used >= mandate.review.draft.max_attempts => "cap_reached",
        _ => {
            // A campaign which cannot be read is never shown as able to send.
            let Ok(hold) = gmail_candidates::hold(root, &mandate.review.class, at) else {
                return ("held", Some(json!("campaign_unreadable")));
            };
            if let Some(hold) = hold {
                return ("held", Some(json!(hold)));
            }
            if let Some(hold) = excluded_hold(root, open, &mandate.review) {
                return ("held", Some(json!(hold)));
            }
            if mandate.review.draft.future_employers.is_some()
                && beside_unreadable(root, open, &mandate.review.class)
            {
                return ("held", Some(json!(APPROVAL_UNREADABLE)));
            }
            if checked_at(mandate, at)
                .is_none_or(|checked| at.abs_diff(checked) > CHECK_HOLDS_SECONDS as u64)
            {
                "not_running"
            } else if let Some(reason) = waiting_at_vacancy(mandate) {
                return ("held", Some(json!(reason)));
            } else {
                "active"
            }
        }
    };
    (status, None)
}

/// An approval whose Gmail account is no longer connected as approved is never
/// shown as able to send.
fn hold_without_account(item: &mut Value, mail: &impl Mail) {
    // The account comes before every reason which the worker can get over.
    if !matches!(
        item["status"].as_str(),
        Some("active" | "not_running" | "held")
    ) {
        return;
    }
    let hold = ClassReview::deserialize(&item["review"])
        .map_or(Some("account_disconnected"), |review| {
            account_hold(mail, &review)
        });
    if let Some(hold) = hold {
        item["status"] = json!("held");
        item["holdReason"] = json!(hold);
    }
}

/// An approval for new employers waits while one of its campaign cannot be read.
fn beside_unreadable(root: &Path, open: Option<&Connection>, class: &Class) -> bool {
    match open {
        Some(db) => campaign_has_unreadable(db, class).unwrap_or(true),
        None => Store::new(root)
            .read_history(|db| campaign_has_unreadable(db, class))
            .map_or(true, |found| found == Some(true)),
    }
}

/// Why the excluded employers would stop every vacancy of an approval. A save
/// reads them in its own transaction.
fn excluded_hold(
    root: &Path,
    open: Option<&Connection>,
    review: &ClassReview,
) -> Option<&'static str> {
    let draft = &review.draft;
    let held = |db: &Connection| {
        employer_exclusions::approval_hold(
            db,
            &review.class.goal_id.to_string(),
            Some(draft.tenant.as_str()).filter(|value| !value.is_empty()),
            Some(draft.mailbox.as_str()).filter(|value| !value.is_empty()),
            draft
                .future_employers
                .as_ref()
                .map(|policy| policy.domains.as_slice()),
        )
    };
    match open {
        Some(db) => held(db),
        None => Store::new(root)
            .read_history(|db| Ok(held(db)))
            .map_or(Some(employer_exclusions::UNREADABLE), Option::flatten),
    }
}

/// Leave out of a check, as a person reads it, each vacancy passed by for its
/// posting to which an application is recorded since, and each whose result a
/// newer search of the campaign replaced. One which a newer search of another
/// campaign replaced stays, and is marked so that no check is named for it.
pub(crate) fn drop_superseded(
    root: &Path,
    open: Option<&Connection>,
    class: &Class,
    check: &mut Value,
    at: i64,
) {
    let Some(entries) = check.get_mut("setAside").and_then(Value::as_array_mut) else {
        return;
    };
    entries.retain_mut(|entry| {
        let Some(id) = entry["assessmentId"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
        else {
            return true;
        };
        match gmail_candidates::replaced_by(root, class, id, at) {
            Some(campaign) if campaign == class.campaign_id => return false,
            Some(_) => entry["replacedElsewhere"] = json!(true),
            None => (),
        }
        // What cannot be read stays listed.
        let Ok(Some(posting)) = gmail_candidates::assessed_posting(root, class, id) else {
            return true;
        };
        let applied = |db: &Connection| history::already_applied(root, db, &posting);
        !match open {
            Some(db) => matches!(applied(db), Ok(Some(_))),
            None => matches!(Store::new(root).read_history(applied), Ok(Some(Some(_)))),
        }
    });
}

fn shown_check(
    root: &Path,
    open: Option<&Connection>,
    mandate: &Mandate,
    at: i64,
) -> Option<Value> {
    let mut check = mandate.last_check.clone()?;
    drop_superseded(root, open, &mandate.review.class, &mut check, at);
    Some(check)
}

fn view(
    root: &Path,
    open: Option<&Connection>,
    mandate: &Mandate,
    at: i64,
    one_employer_sends: bool,
) -> Value {
    let (status, hold) = standing(root, open, mandate, at, one_employer_sends);
    json!({
        "id": mandate.id, "revision": mandate.revision, "status": status, "review": mandate.review,
        "authorizedAt": mandate.authorized_at, "used": mandate.used, "nextAt": mandate.next_at,
        "lastCheck": shown_check(root, open, mandate, at), "holdReason": hold,
        "employerReleased": mandate.employer_released,
        "passedBy": mandate.passed_by,
    })
}

/// Stop an earlier approval from keeping its board out of new verified employers.
/// It only removes that exclusion: every released approval stays revoked.
fn include_employer(tx: &Transaction<'_>, chosen: &Mandate, at: i64) -> Result<()> {
    let ended = |mandate: &Mandate| {
        mandate.state == State::Revoked || mandate.review.draft.expires_at <= at
    };
    if chosen.review.draft.future_employers.is_some() || chosen.employer_released || !ended(chosen)
    {
        return Err(AgentError::new("mandate_unavailable"));
    }
    if campaign_has_unreadable(tx, &chosen.review.class)? {
        return Err(AgentError::new("employer_approval_unreadable"));
    }
    let approvals: Vec<_> = readable_approvals(tx)?
        .into_iter()
        .filter(|mandate| {
            mandate.belongs_to(&chosen.review.class)
                && mandate.names_board(&chosen.review.draft.tenant)
        })
        .collect();
    if !approvals.iter().all(ended) {
        return Err(AgentError::new("employer_approval_still_open"));
    }
    for mut mandate in approvals {
        if mandate.employer_released {
            continue;
        }
        mandate.state = State::Revoked;
        mandate.employer_released = true;
        mandate.revision = mandate.revision.checked_add(1).ok_or_else(unavailable)?;
        save(tx, &mandate)?;
    }
    Ok(())
}

fn list(root: &Path, goal: Uuid, at: i64, one_employer_sends: bool) -> Result<Value> {
    let classes = gmail_candidates::options(root, goal).map_err(|_| unavailable())?;
    // Only a history which does not open stops every approval. What fails inside it
    // is no reason to say that nothing can be sent.
    let mut opened = false;
    let (rows, unread) = Store::new(root)
        .read_history(|conn| {
            opened = true;
            if conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 2 {
                return Ok((Vec::new(), Vec::new()));
            }
            let unread = unreadable_approvals(conn, goal)?;
            let mut mine: Vec<_> = readable_approvals(conn)?
                .into_iter()
                .filter(|mandate| {
                    mandate.review.class.goal_id == goal
                        && !unread.iter().any(|(other, _)| *other == mandate.id)
                })
                .collect();
            // The open ones first, each group from the latest.
            mine.reverse();
            mine.sort_by_key(|mandate| mandate.state == State::Revoked);
            let mut revoked = 0;
            mine.retain(|mandate| {
                if mandate.state != State::Revoked {
                    return true;
                }
                revoked += 1;
                // A board which is still held stays listed, however old.
                revoked <= 20
                    || (mandate.review.draft.future_employers.is_none()
                        && !mandate.employer_released)
            });
            let mut out = Vec::new();
            for mandate in mine {
                let attempts = worker::attempts(conn, &mandate.id)?;
                out.push((mandate, attempts));
            }
            Ok((out, unread))
        })
        .map_err(|error| {
            if opened {
                error
            } else {
                AgentError::new("history_unreadable")
            }
        })?
        .unwrap_or_default();
    let rows = rows
        .into_iter()
        .map(|(mandate, attempts)| {
            let mut item = view(root, None, &mandate, at, one_employer_sends);
            item["attempts"] = json!(attempts);
            item
        })
        .collect::<Vec<_>>();
    let instructions =
        gmail_candidates::examples(root, goal, &classes, at).map_err(|_| unavailable())?;
    Ok(
        json!({"version":1,"status":"listed","campaigns":classes,"instructions":instructions,"mandates":rows,
            "unreadable":unread.into_iter().map(|(id, campaign)| json!({"id":id,"campaignId":campaign})).collect::<Vec<_>>(),
            "unreadableSearchRecords":gmail_candidates::unreadable_records(root).unwrap_or(0),
            "oneEmployer":one_employer_sends,"workerCommand":campaign::terminal_worker_command()}),
    )
}

fn mutate(
    root: &Path,
    tx: &Transaction<'_>,
    input: Input,
    goal: Uuid,
    mail: &impl Mail,
    one_employer_sends: bool,
    at: i64,
) -> Result<Value> {
    match input {
        Input::Review {
            request_id, draft, ..
        } => {
            let reviewed = resolve(
                root,
                goal,
                &request_id,
                *draft,
                mail,
                one_employer_sends,
                at,
            )?;
            Ok(
                json!({"version":1,"status":"review","reviewDigest":digest(&reviewed)?,"review":reviewed}),
            )
        }
        Input::Authorize {
            request_id,
            review_id,
            review_digest,
            ..
        } => {
            uuid(&review_id)?;
            let row: Option<String> = tx.query_row("SELECT receipt FROM gmail_mandate_requests WHERE id=?1 AND json_extract(receipt,'$.status')='review'", [&review_id], |r| r.get(0)).optional()?;
            let prior: Value = decode(&row.ok_or_else(|| AgentError::new("review_unavailable"))?)?;
            let reviewed: ClassReview =
                serde_json::from_value(prior["review"].clone()).map_err(|_| unavailable())?;
            if reviewed.id != review_id
                || reviewed.class.goal_id != goal
                || reviewed.confirm_until <= at
                || digest(&reviewed)? != review_digest
                || prior["reviewDigest"] != review_digest
            {
                return Err(AgentError::new("review_unavailable"));
            }
            let mut current = resolve(
                root,
                goal,
                &review_id,
                reviewed.draft.clone(),
                mail,
                one_employer_sends,
                at,
            )?;
            current.confirm_until = reviewed.confirm_until;
            // Legacy digests omit origin. Resolve still requires the live provided member.
            if reviewed.document_origin.is_none() {
                current.document_origin = None;
            }
            if current != reviewed {
                return Err(AgentError::new(
                    if current.document_bytes != reviewed.document_bytes {
                        "stale_packet"
                    } else {
                        "review_changed"
                    },
                ));
            }
            let used: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM gmail_mandates WHERE review=?1)",
                [&review_id],
                |r| r.get(0),
            )?;
            // One which cannot be read cannot be revoked either, so it is no overlap.
            let overlapping = readable_approvals(tx)?.into_iter().any(|other| {
                other.review.class.goal_id == goal
                    && other.belongs_to(&reviewed.class)
                    && other.state != State::Revoked
                    && if reviewed.draft.future_employers.is_some() {
                        other.review.draft.future_employers.is_some()
                    } else {
                        other.names_board(&reviewed.draft.tenant)
                            && other
                                .review
                                .draft
                                .mailbox
                                .eq_ignore_ascii_case(&reviewed.draft.mailbox)
                    }
            });
            if used || overlapping {
                return Err(AgentError::new("mandate_already_configured"));
            }
            let mandate = Mandate {
                id: request_id,
                revision: 1,
                state: State::Active,
                review: reviewed,
                review_digest,
                authorized_at: at,
                used: 0,
                next_at: at,
                cursor: 0,
                last_check: None,
                employer_released: false,
                passed_by: Vec::new(),
            };
            tx.execute(
                "INSERT INTO gmail_mandates VALUES(?1,?2,?3,?4,?5)",
                params![
                    mandate.id,
                    goal.to_string(),
                    mandate.review.class.campaign_id.to_string(),
                    review_id,
                    encode(&mandate)?
                ],
            )?;
            let mut mandate = view(root, Some(tx), &mandate, at, one_employer_sends);
            hold_without_account(&mut mandate, mail);
            Ok(json!({"version":1,"status":"authorized","mandate":mandate}))
        }
        Input::Control {
            mandate_id,
            expected_revision,
            change,
            ..
        } => {
            uuid(&mandate_id)?;
            let mut mandate = load(tx, &mandate_id)?;
            if mandate.review.class.goal_id != goal {
                return Err(AgentError::new("mandate_unavailable"));
            }
            if mandate.revision != expected_revision {
                return Err(AgentError::stale(mandate.revision));
            }
            if matches!(change, Control::IncludeEmployer) {
                include_employer(tx, &mandate, at)?;
                mandate = load(tx, &mandate_id)?;
            } else {
                mandate.state = match (mandate.state, change) {
                    (State::Active, Control::Pause) => State::Paused,
                    (State::Paused, Control::Resume) if mandate.review.draft.expires_at > at => {
                        if !kind_can_send(&mandate.review.draft, || one_employer_sends) {
                            return Err(AgentError::new("one_employer_cannot_send"));
                        }
                        State::Active
                    }
                    (State::Active | State::Paused, Control::Revoke) => State::Revoked,
                    _ => return Err(AgentError::new("mandate_unavailable")),
                };
                mandate.revision = mandate.revision.checked_add(1).ok_or_else(unavailable)?;
                save(tx, &mandate)?;
            }
            let mut mandate = view(root, Some(tx), &mandate, at, one_employer_sends);
            hold_without_account(&mut mandate, mail);
            Ok(json!({"version":1,"status":"controlled","mandate":mandate}))
        }
        Input::List { .. } | Input::VerifyOriginal { .. } => Err(unavailable()),
    }
}

fn execute(root: &Path, input: Input, mail: &impl Mail, at: i64) -> Result<Value> {
    let (version, goal, request) = input.scope();
    if version != 1 {
        return Err(AgentError::new("validation"));
    }
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map_err(|_| AgentError::new("goal_not_found"))?;
    if let Input::VerifyOriginal {
        document,
        byte_length,
        ..
    } = &input
    {
        return verify_original(root, document, *byte_length);
    }
    // Asked before any history transaction opens: the answer needs the stores itself.
    let one_employer_sends = mail.expiring_ready();
    let Some(request) = request.map(str::to_owned) else {
        let mut listed = list(root, goal, at, one_employer_sends)?;
        for item in listed["mandates"].as_array_mut().into_iter().flatten() {
            hold_without_account(item, mail);
        }
        return Ok(listed);
    };
    uuid(&request)?;
    let hash = digest(&input)?;
    Store::new(root).write_history(|tx| {
        store::ensure_mandates(tx)?;
        let prior: Option<(String, String)> = tx
            .query_row(
                "SELECT digest,receipt FROM gmail_mandate_requests WHERE id=?1",
                [&request],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((saved, receipt)) = prior {
            return if saved == hash {
                decode(&receipt)
            } else {
                Err(AgentError::new("request_conflict"))
            };
        }
        let receipt = mutate(root, tx, input, goal, mail, one_employer_sends, at)?;
        tx.execute(
            "INSERT INTO gmail_mandate_requests VALUES(?1,?2,?3)",
            params![request, hash, encode(&receipt)?],
        )?;
        Ok(receipt)
    })
}

#[tauri::command]
pub(crate) async fn manage_goal_gmail_mandate(
    app: tauri::AppHandle,
    input: Input,
) -> Result<Value> {
    let root = app.path().app_local_data_dir().map_err(|_| unavailable())?;
    let goal = input.scope().1.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        execute(&root, input, &Connections::new(&root, &goal), time_now())
    })
    .await
    .map_err(|_| unavailable())?
}
