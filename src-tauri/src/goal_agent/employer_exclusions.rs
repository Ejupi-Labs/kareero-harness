//! Employers the person never applies to, and the one check which every route
//! that sends an application or fills in an employer's form passes through.

use super::{
    store::{self, Store},
    types::{AgentError, Result, new_id, unavailable, uuid},
};
use crate::{
    manual_listings::ListingStore, vacancy_assessment::EvidenceSource, vacancy_store::VacancyStore,
};
use icu_normalizer::ComposingNormalizerBorrowed;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path};
use tauri::Manager;
use time::OffsetDateTime;

pub(super) const SCHEMA: [(&str, &str); 2] = [
    (
        "employer_exclusions",
        "CREATE TABLE employer_exclusions (id TEXT PRIMARY KEY NOT NULL, goal TEXT, record TEXT NOT NULL) STRICT",
    ),
    (
        "employer_exclusion_answers",
        "CREATE TABLE employer_exclusion_answers (goal TEXT NOT NULL, vacancy TEXT NOT NULL, exclusion TEXT NOT NULL, PRIMARY KEY(goal,vacancy,exclusion)) STRICT",
    ),
];

pub(super) const EXCLUDED: &str = "employer_excluded";
pub(super) const NEEDS_ANSWER: &str = "employer_match_needs_answer";
pub(super) const UNKNOWN: &str = "employer_unknown";
pub(super) const NEEDS_DOMAINS: &str = "employer_exclusions_need_domains";
pub(super) const UNREADABLE: &str = "employer_exclusions_unavailable";

/// The version of the history which can hold exclusions.
const VERSION: i64 = 5;
const MAX_EXCLUSIONS: i64 = 500;

/// Sites which host many employers, and public mail providers. Neither can say
/// who an employer is. A tenant's own subdomain, such as a hosted careers site,
/// does name one, so only these exact hosts are refused.
const SHARED_HOSTS: &[&str] = &[
    "greenhouse.io",
    "boards.greenhouse.io",
    "job-boards.greenhouse.io",
    "job-boards.eu.greenhouse.io",
    "lever.co",
    "jobs.lever.co",
    "jobs.eu.lever.co",
    "ashbyhq.com",
    "jobs.ashbyhq.com",
    "workable.com",
    "apply.workable.com",
    "jobs.workable.com",
    "smartrecruiters.com",
    "jobs.smartrecruiters.com",
    "careers.smartrecruiters.com",
    "myworkdayjobs.com",
    "recruitee.com",
    "teamtailor.com",
    "personio.com",
    "personio.de",
    "bamboohr.com",
    "icims.com",
    "taleo.net",
    "successfactors.com",
    "successfactors.eu",
    "jobvite.com",
    "breezy.hr",
    "linkedin.com",
    "indeed.com",
    "glassdoor.com",
    "monster.com",
    "ziprecruiter.com",
    "seek.com",
    "naukri.com",
    "stepstone.de",
    "xing.com",
    "jobs.ch",
    "welcometothejungle.com",
    "wellfound.com",
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "proton.me",
    "protonmail.com",
    "aol.com",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "gmx.ch",
    "web.de",
    "mail.com",
    "mail.ru",
    "yandex.com",
    "yandex.ru",
    "qq.com",
    "163.com",
    "126.com",
    "naver.com",
    "daum.net",
    "rediffmail.com",
    "zoho.com",
    "orange.fr",
    "free.fr",
    "libero.it",
    "uol.com.br",
    "bluewin.ch",
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Board {
    pub authority: String,
    pub tenant: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Exclusion {
    pub id: String,
    /// Absent when the exclusion applies to every goal.
    pub goal_id: Option<String>,
    pub name: String,
    pub domain: Option<String>,
    pub board: Option<Board>,
    /// The job the person excluded the employer from: its goal and vacancy.
    pub job: Option<(String, String)>,
    pub created_at: i64,
}

/// How an application is about to leave.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    /// The person reads this application before it leaves.
    Reviewed,
    /// Nobody reads it. `any_domain` says the approval accepts every mail domain.
    Automatic { any_domain: bool },
}

/// Where an application is about to go.
#[derive(Clone, Copy, Debug)]
pub(super) struct Contact<'a> {
    pub recipient: Option<&'a str>,
    pub mode: Mode,
}

impl Contact<'_> {
    /// A browser form or a portal, which a person approves for one job.
    pub const FORM: Contact<'static> = Contact {
        recipient: None,
        mode: Mode::Reviewed,
    };
}

/// What Kareero knows about the employer behind one job.
#[derive(Debug, Default)]
struct Job {
    names: Vec<String>,
    boards: Vec<Board>,
    hosts: Vec<String>,
}

/// The words of a name, without case, spacing or punctuation.
fn words(name: &str) -> Vec<String> {
    ComposingNormalizerBorrowed::new_nfkc()
        .normalize(name)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn same_name(a: &str, b: &str) -> bool {
    let a = words(a).concat();
    !a.is_empty() && a == words(b).concat()
}

/// One name holds the other: as whole words, or as a run long enough to mean
/// something in a script which writes a company's form against its name.
fn similar_name(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    let (short, long) = if a.concat().len() <= b.concat().len() {
        (a, b)
    } else {
        (b, a)
    };
    let joined = short.concat();
    if joined.is_empty() {
        return false;
    }
    let enough = if joined.is_ascii() { 4 } else { 2 };
    long.windows(short.len()).any(|run| run == short)
        || (joined.chars().count() >= enough && long.concat().contains(&joined))
}

/// The host of a web address, mail address or bare domain, in one spelling.
fn host(value: &str) -> Option<String> {
    let value = value.trim();
    let address = if value.contains("://") {
        value.to_owned()
    } else {
        format!("https://{}", value.rsplit('@').next()?)
    };
    let url = reqwest::Url::parse(&address).ok()?;
    let host = url.domain()?.trim_end_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    host.contains('.').then(|| host.to_owned())
}

fn shared(host: &str) -> bool {
    SHARED_HOSTS.contains(&host)
}

/// The job board account a publication address belongs to.
fn board_of(address: &str) -> Option<Board> {
    if let Some((tenant, _)) = provider_connections::greenhouse::publication_identity(address) {
        return Some(Board {
            authority: "greenhouse".into(),
            tenant,
        });
    }
    let url = reqwest::Url::parse(address).ok()?;
    if !matches!(url.domain()?, "jobs.lever.co" | "jobs.eu.lever.co") {
        return None;
    }
    let tenant = url
        .path_segments()?
        .next()
        .filter(|site| !site.is_empty())?;
    Some(Board {
        authority: "lever".into(),
        tenant: tenant.to_ascii_lowercase(),
    })
}

fn same_board(a: &Board, b: &Board) -> bool {
    a.authority == b.authority && a.tenant.eq_ignore_ascii_case(&b.tenant)
}

fn within(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|sub| sub.ends_with('.'))
}

/// Read the employer of a job from the stores which hold it.
fn job(root: &Path, goal: &str, vacancy: &str, source: Option<&EvidenceSource>) -> Result<Job> {
    let mut found = Job::default();
    let mut names = Vec::new();
    let mut addresses = Vec::new();
    if let Some(saved) = VacancyStore::new(root)
        .get(goal, vacancy)
        .map_err(|_| unavailable())?
    {
        names.push(saved.lead.employer);
        addresses.extend(saved.lead.job_url);
        addresses.extend(saved.lead.sources.into_iter().filter_map(|s| s.source_url));
        if let Some(official) = saved.official_source {
            found.boards.push(Board {
                authority: official.authority,
                tenant: official.tenant,
            });
        }
    }
    let browser = source.and_then(|s| s.browser_observation.as_ref());
    if let Some(saved) = browser {
        names.push(saved.payload.employer.clone());
        addresses.push(saved.payload.source.original_url.clone());
    } else if vacancy.starts_with("browser:") {
        for saved in listing_inbox::Inbox::new(root)
            .for_goal(goal)
            .map_err(|_| unavailable())?
        {
            let id = format!(
                "browser:{}:{}:{}",
                saved.commit_receipt_id, saved.operation_id, saved.payload_sha256
            );
            if id == vacancy {
                names.push(saved.payload.employer);
                addresses.push(saved.payload.source.original_url);
            }
        }
    }
    if let Some(entered) = source.and_then(|s| s.manual_observation.as_ref()) {
        names.push(entered.employer.clone());
        addresses.push(entered.url.clone());
    } else if vacancy.starts_with("manual:") {
        ListingStore::new(root)
            .visit_goal_listings(goal, |entered| {
                if format!("manual:{}", entered.listing_id) == vacancy {
                    names.push(entered.employer);
                    addresses.push(entered.url);
                }
                Ok(())
            })
            .map_err(|_| unavailable())?;
    }
    if let Some(source) = source {
        if let Some(official) = &source.official_source {
            found.boards.push(Board {
                authority: official.authority.clone(),
                tenant: official.tenant.clone(),
            });
        }
        addresses.extend(source.source.as_ref().and_then(|s| s.source_url.clone()));
    }
    found.names = names
        .into_iter()
        .flatten()
        .filter(|name| !words(name).is_empty())
        .collect();
    found
        .boards
        .extend(addresses.iter().filter_map(|a| board_of(a)));
    found.hosts = addresses.iter().filter_map(|a| host(a)).collect();
    Ok(found)
}

/// The refusal for one job, or nothing when it may be applied to.
fn decide(
    list: &[Exclusion],
    answered: &HashSet<String>,
    job: &Job,
    goal: &str,
    vacancy: &str,
    contact: Contact<'_>,
) -> Option<&'static str> {
    if list.is_empty() {
        return None;
    }
    let recipient = contact.recipient.and_then(host);
    let excluded = list.iter().any(|excluded| {
        excluded
            .job
            .as_ref()
            .is_some_and(|(g, v)| g == goal && v == vacancy)
            || excluded
                .board
                .as_ref()
                .is_some_and(|board| job.boards.iter().any(|other| same_board(board, other)))
            || excluded.domain.as_ref().is_some_and(|domain| {
                job.hosts
                    .iter()
                    .chain(&recipient)
                    .any(|host| within(host, domain))
            })
    });
    if excluded {
        return Some(EXCLUDED);
    }
    if contact.mode == (Mode::Automatic { any_domain: true }) {
        return Some(NEEDS_DOMAINS);
    }
    let open = || list.iter().filter(|item| !answered.contains(&item.id));
    let named = |alike: fn(&str, &str) -> bool| {
        open().any(|item| job.names.iter().any(|name| alike(&item.name, name)))
    };
    if named(same_name) || (contact.mode != Mode::Reviewed && named(similar_name)) {
        return Some(NEEDS_ANSWER);
    }
    (job.names.is_empty() && open().next().is_some()).then_some(UNKNOWN)
}

fn holds_exclusions(db: &Connection) -> Result<bool> {
    Ok(db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? >= VERSION)
}

/// The exclusions which apply to a goal.
fn applicable(db: &Connection, goal: &str) -> Result<Vec<Exclusion>> {
    if !holds_exclusions(db)? {
        return Ok(Vec::new());
    }
    let mut query = db.prepare(
        "SELECT id,goal,record FROM employer_exclusions WHERE goal IS NULL OR goal=?1
         ORDER BY rowid",
    )?;
    let rows = query.query_map([goal], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (id, scope, record) = row?;
        let item: Exclusion = serde_json::from_str(&record).map_err(|_| unavailable())?;
        if item.id != id || item.goal_id != scope {
            return Err(unavailable());
        }
        Ok(item)
    })
    .collect()
}

fn answered(db: &Connection, goal: &str, vacancy: &str) -> Result<HashSet<String>> {
    if !holds_exclusions(db)? {
        return Ok(HashSet::new());
    }
    let mut query = db
        .prepare("SELECT exclusion FROM employer_exclusion_answers WHERE goal=?1 AND vacancy=?2")?;
    let rows = query.query_map([goal, vacancy], |row| row.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Why a list of applications stopped, for the refusals of this module.
pub(super) fn stopped_list(code: &str) -> Option<&'static str> {
    match code {
        EXCLUDED => Some("you excluded this employer."),
        NEEDS_ANSWER => Some("its employer has a name like one you excluded."),
        UNKNOWN => Some("it does not name its employer and you excluded at least one."),
        UNREADABLE => Some("your excluded employers could not be read."),
        _ => None,
    }
}

/// Refuse an application to an excluded employer. A list which cannot be read,
/// or a job which cannot be read while an exclusion applies, refuses too.
pub(super) fn check(
    root: &Path,
    db: &Connection,
    source: &EvidenceSource,
    contact: Contact<'_>,
) -> Result<()> {
    let unreadable = |_| AgentError::new(UNREADABLE);
    let (goal, vacancy) = (source.goal_id.as_str(), source.vacancy_id.as_str());
    let list = applicable(db, goal).map_err(unreadable)?;
    if list.is_empty() {
        return Ok(());
    }
    let answered = answered(db, goal, vacancy).map_err(unreadable)?;
    let job = job(root, goal, vacancy, Some(source)).map_err(unreadable)?;
    decide(&list, &answered, &job, goal, vacancy, contact)
        .map_or(Ok(()), |code| Err(AgentError::new(code)))
}

/// Read the saved history and apply the check, for a step which claims nothing.
pub(crate) fn check_saved(root: &Path, source: &EvidenceSource) -> Result<()> {
    Store::new(root)
        .read_history(|db| check(root, db, source, Contact::FORM))
        .map(|_| ())
}

/// Why the worker would not send for any vacancy of an approval.
pub(super) fn approval_hold(
    db: &Connection,
    goal: &str,
    board: Option<&str>,
    mailbox: Option<&str>,
    any_domain: bool,
) -> Option<&'static str> {
    let Ok(list) = applicable(db, goal) else {
        return Some(UNREADABLE);
    };
    let board = board.map(|tenant| Board {
        authority: "greenhouse".into(),
        tenant: tenant.into(),
    });
    let mail = mailbox.and_then(host);
    let excluded = list.iter().any(|item| {
        item.board
            .as_ref()
            .zip(board.as_ref())
            .is_some_and(|(a, b)| same_board(a, b))
            || item
                .domain
                .as_ref()
                .zip(mail.as_ref())
                .is_some_and(|(domain, host)| within(host, domain))
    });
    if excluded {
        Some(EXCLUDED)
    } else {
        (any_domain && !list.is_empty()).then_some(NEEDS_DOMAINS)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Input {
    /// The exclusions which apply to a goal, and what a job says of its employer.
    List {
        goal_id: String,
        #[serde(default)]
        vacancy_id: Option<String>,
        /// Where the job's application would be mailed.
        #[serde(default)]
        recipient: Option<String>,
    },
    Add {
        goal_id: String,
        name: String,
        #[serde(default)]
        domain: Option<String>,
        all_goals: bool,
        #[serde(default)]
        vacancy_id: Option<String>,
        /// Also exclude the job board account which the job belongs to.
        #[serde(default)]
        include_board: bool,
    },
    Remove {
        goal_id: String,
        id: String,
    },
    /// The person says this job is not from an excluded employer.
    AllowJob {
        goal_id: String,
        vacancy_id: String,
    },
}

fn invalid() -> AgentError {
    AgentError::new("validation")
}

fn vacancy_key(value: &str) -> Result<()> {
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(())
}

fn view(root: &Path, goal: &str, vacancy: Option<&str>, recipient: Option<&str>) -> Result<Value> {
    let entries = Store::new(root)
        .read_history(|db| applicable(db, goal))
        .map_err(|_| AgentError::new(UNREADABLE))?
        .unwrap_or_default();
    let described = vacancy
        .map(|vacancy| {
            let found = job(root, goal, vacancy, None)?;
            Ok::<_, AgentError>(json!({
                "name": found.names.first(),
                // A posting address may be a site which lists many employers,
                // so only the mail recipient is offered as the domain.
                "domain": recipient.and_then(host).filter(|host| !shared(host)),
                "board": found.boards.first(),
            }))
        })
        .transpose()?;
    Ok(json!({"entries": entries, "job": described}))
}

fn add(root: &Path, mut item: Exclusion) -> Result<()> {
    Store::new(root).write_history(|tx| {
        store::ensure_exclusions(tx)?;
        let mut existing: Vec<Exclusion> = Vec::new();
        {
            let mut query = tx.prepare("SELECT record FROM employer_exclusions")?;
            for record in query.query_map([], |row| row.get::<_, String>(0))? {
                existing.push(serde_json::from_str(&record?).map_err(|_| unavailable())?);
            }
        }
        if existing.iter().any(|saved| {
            item.id = saved.id.clone();
            item.created_at = saved.created_at;
            *saved == item
        }) {
            return Ok(());
        }
        item.id = new_id();
        item.created_at = OffsetDateTime::now_utc().unix_timestamp();
        if i64::try_from(existing.len()).map_err(|_| unavailable())? >= MAX_EXCLUSIONS {
            return Err(AgentError::new("employer_exclusion_limit"));
        }
        insert(tx, &item)
    })
}

fn insert(tx: &Transaction<'_>, item: &Exclusion) -> Result<()> {
    let record = serde_json::to_string(item).map_err(|_| unavailable())?;
    tx.execute(
        "INSERT INTO employer_exclusions VALUES (?1,?2,?3)",
        params![item.id, item.goal_id, record],
    )?;
    Ok(())
}

pub(super) fn execute(root: &Path, input: Input) -> Result<Value> {
    match input {
        Input::List {
            goal_id,
            vacancy_id,
            recipient,
        } => {
            uuid(&goal_id)?;
            view(root, &goal_id, vacancy_id.as_deref(), recipient.as_deref())
        }
        Input::Add {
            goal_id,
            name,
            domain,
            all_goals,
            vacancy_id,
            include_board,
        } => {
            uuid(&goal_id)?;
            let name = name.trim().to_owned();
            if name.chars().count() > 200
                || name.chars().any(char::is_control)
                || words(&name).is_empty()
            {
                return Err(invalid());
            }
            let domain = match domain.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                None => None,
                Some(typed) => {
                    let domain = host(typed).ok_or(AgentError::new("employer_domain_invalid"))?;
                    if shared(&domain) {
                        return Err(AgentError::new("employer_domain_shared"));
                    }
                    Some(domain)
                }
            };
            let mut board = None;
            if let Some(vacancy) = &vacancy_id {
                vacancy_key(vacancy)?;
                if include_board {
                    board = job(root, &goal_id, vacancy, None)?
                        .boards
                        .into_iter()
                        .next();
                }
            }
            add(
                root,
                Exclusion {
                    id: String::new(),
                    goal_id: (!all_goals).then(|| goal_id.clone()),
                    name,
                    domain,
                    board,
                    job: vacancy_id.map(|vacancy| (goal_id.clone(), vacancy)),
                    created_at: 0,
                },
            )?;
            view(root, &goal_id, None, None)
        }
        Input::Remove { goal_id, id } => {
            uuid(&goal_id)?;
            uuid(&id)?;
            Store::new(root).write_history(|tx| {
                if !holds_exclusions(tx)? {
                    return Ok(());
                }
                tx.execute("DELETE FROM employer_exclusions WHERE id=?1", [&id])?;
                tx.execute(
                    "DELETE FROM employer_exclusion_answers WHERE exclusion=?1",
                    [&id],
                )?;
                Ok(())
            })?;
            view(root, &goal_id, None, None)
        }
        Input::AllowJob {
            goal_id,
            vacancy_id,
        } => {
            uuid(&goal_id)?;
            vacancy_key(&vacancy_id)?;
            Store::new(root).write_history(|tx| {
                for item in applicable(tx, &goal_id)? {
                    tx.execute(
                        "INSERT INTO employer_exclusion_answers VALUES (?1,?2,?3)
                         ON CONFLICT DO NOTHING",
                        params![goal_id, vacancy_id, item.id],
                    )?;
                }
                Ok(())
            })?;
            view(root, &goal_id, None, None)
        }
    }
}

#[tauri::command]
pub(crate) fn manage_employer_exclusions(app: tauri::AppHandle, input: Input) -> Result<Value> {
    let root = app.path().app_data_dir().map_err(|_| unavailable())?;
    execute(&root, input)
}

#[cfg(test)]
mod tests;
