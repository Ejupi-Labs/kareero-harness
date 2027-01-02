//! Employers the person never applies to, and the one check which every route
//! that sends an application or fills in an employer's form passes through.

use super::{
    store::{self, Store},
    types::{AgentError, Result, new_id, unavailable, uuid},
};
use crate::{
    manual_listings::ListingStore,
    vacancy_assessment::{EvidenceSource, official_observation::OfficialObservation},
    vacancy_store::VacancyStore,
};
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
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
const MAX_EXCLUSIONS: usize = 500;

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
    "yandex.kz",
    "mail.ua",
    "tiscali.it",
    "alice.it",
    "sfr.fr",
    "bigpond.com",
    "rogers.com",
    "github.io",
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
    "virgilio.it",
    "t-online.de",
    "laposte.net",
    "wanadoo.fr",
    "wp.pl",
    "seznam.cz",
    "sapo.pt",
    "btinternet.com",
    "comcast.net",
    "uol.com.br",
    "bluewin.ch",
];

/// Providers which use one name under the endings of many countries.
const MAIL_FAMILIES: &[&str] = &["gmx", "hotmail", "live", "outlook", "yahoo"];
const JOB_SITE_FAMILIES: &[&str] = &["glassdoor", "indeed", "linkedin", "monster"];

/// Second levels under which a country's many organisations register, as in
/// `co.uk` or `com.au`.
const SECOND_LEVELS: &[&str] = &[
    "ac", "co", "com", "edu", "go", "gob", "gouv", "gov", "ltd", "me", "ne", "net", "or", "org",
    "plc",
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

/// Marks which are often left out in typing: the accents of Latin, Greek and
/// Cyrillic letters, and the Hebrew and Arabic points. Marks which another
/// script needs to tell words apart are kept.
fn optional_mark(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{591}'..='\u{5bd}'
            | '\u{5bf}'..='\u{5c7}'
            | '\u{640}'
            | '\u{64b}'..='\u{65f}'
            | '\u{670}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
    )
}

/// One letter of a name, and whether it was written with the two dots over a,
/// o or u. Such a letter reads as the plain letter or with an `e` after it,
/// whatever the other letters read as.
type Letter = (char, bool);
type Word = Vec<Letter>;

/// Marks a dotted letter while the text is put together again.
const DOTTED: char = '\u{e000}';

/// The words of a name, without case, spacing, punctuation or accents. A letter
/// written without dots is never read as one which has them.
fn words(name: &str) -> Vec<Word> {
    let mut plain = String::new();
    for c in DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(name)
        .to_lowercase()
        .chars()
    {
        match c {
            // The two dots over a, o or u.
            '\u{308}' if plain.ends_with(['a', 'o', 'u']) => plain.push(DOTTED),
            c if optional_mark(c) || c == DOTTED => {}
            'ß' => plain.push_str("ss"),
            'æ' => plain.push_str("ae"),
            'œ' => plain.push_str("oe"),
            'þ' => plain.push_str("th"),
            'ø' => plain.push('o'),
            'ł' => plain.push('l'),
            'đ' | 'ð' => plain.push('d'),
            'ħ' => plain.push('h'),
            'ı' => plain.push('i'),
            c => plain.push(c),
        }
    }
    ComposingNormalizerBorrowed::new_nfkc()
        .normalize(&plain)
        .split(|c: char| !c.is_alphanumeric() && c != DOTTED)
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = Word::new();
            for c in word.chars() {
                match (c, letters.last_mut()) {
                    (DOTTED, Some(letter)) => letter.1 = true,
                    (DOTTED, None) => {}
                    (c, _) => letters.push((c, false)),
                }
            }
            letters
        })
        .collect()
}

/// Whether `text`, read from `start`, begins with what `pattern` reads as, and
/// stops at a place `stop` accepts. Gives the length of the longest such
/// reading. A letter and the `e`s which follow it are compared together, so
/// each dotted letter is decided on its own and no spelling is tried twice.
fn reads(
    pattern: &[Letter],
    text: &[Letter],
    start: usize,
    stop: impl Fn(usize) -> bool,
) -> Option<usize> {
    let run = |letters: &[Letter], most: usize| {
        let es = letters.iter().take_while(|(c, _)| *c == 'e');
        es.take(most).count()
    };
    // The longest count of `e`s which both sides can be read with.
    let common = |a: usize, a_dotted: bool, b: usize, b_dotted: bool| {
        let most = (a + usize::from(a_dotted)).min(b + usize::from(b_dotted));
        (a.max(b) <= most).then_some(most)
    };
    let (mut i, mut j, mut length) = (0, start, 0);
    while i < pattern.len() {
        let (letter, mut dotted) = pattern[i];
        let text_dotted;
        if letter == 'e' {
            // A name which begins with `e` may begin inside a dotted letter.
            // Further into the `e`s after it, an earlier start reads the same.
            dotted = false;
            text_dotted = j > 0 && text[j - 1].1;
        } else {
            let &(other, other_dotted) = text.get(j)?;
            if other != letter {
                return None;
            }
            text_dotted = other_dotted;
            (i, j, length) = (i + 1, j + 1, length + 1);
        }
        let mine = run(&pattern[i..], usize::MAX);
        // No more `e`s of the text than this can matter, however long its run.
        let theirs = run(&text[j..], mine + 2);
        i += mine;
        if i == pattern.len() {
            // The reading may end among the `e`s of the text.
            return (0..=theirs)
                .filter(|&taken| stop(j + taken))
                // The `e` of a dotted letter comes before the ones written out.
                .filter_map(|taken| common(mine, dotted, taken, text_dotted))
                .max()
                .map(|es| length + es);
        }
        length += common(mine, dotted, theirs, text_dotted)?;
        j += theirs;
    }
    None
}

fn same_word(a: &[Letter], b: &[Letter]) -> bool {
    reads(a, b, 0, |end| end == b.len()).is_some()
}

fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (words(a).concat(), words(b).concat());
    !a.is_empty() && !b.is_empty() && same_word(&a, &b)
}

/// The fewest letters of a shortened name which mean something.
fn enough(joined: &[Letter]) -> usize {
    if joined.iter().all(|(c, _)| c.is_ascii()) {
        4
    } else {
        2
    }
}

/// One whole name is the first words of the other, as with a legal form written
/// after it. Either may be typed without its spaces.
fn leading_name(a: &str, b: &str) -> bool {
    fn leads(whole: &[Word], longer: &[Word]) -> bool {
        let ends: Vec<usize> = longer
            .iter()
            .scan(0, |end, word| {
                *end += word.len();
                Some(*end)
            })
            .collect();
        let whole = whole.concat();
        !whole.is_empty()
            && reads(&whole, &longer.concat(), 0, |end| {
                ends.binary_search(&end).is_ok()
            })
            .is_some()
    }
    let (a, b) = (words(a), words(b));
    leads(&a, &b) || leads(&b, &a)
}

/// One name holds the other: as whole words, or as a run long enough to mean
/// something in a script which writes a company's form against its name.
fn similar_name(a: &str, b: &str) -> bool {
    // An excluded name has at most 200 characters and one of the two sides is
    // it, so the work grows with the length of the other.
    fn holds(long: &[Word], short: &[Word]) -> bool {
        let joined = short.concat();
        if joined.is_empty() {
            return false;
        }
        let text = long.concat();
        long.windows(short.len())
            .any(|run| run.iter().zip(short).all(|(a, b)| same_word(a, b)))
            || (0..text.len()).any(|start| {
                reads(&joined, &text, start, |_| true)
                    .is_some_and(|length| length >= enough(&joined))
            })
    }
    let (a, b) = (words(a), words(b));
    holds(&a, &b) || holds(&b, &a)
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

/// Whether many unrelated organisations register under this ending.
fn shared_ending(host: &str) -> bool {
    host.split_once('.')
        .is_some_and(|(second, country)| country.len() == 2 && SECOND_LEVELS.contains(&second))
}

/// Whether a host is a provider's name under a country's or a general ending.
fn of_family(host: &str, families: &[&str]) -> bool {
    host.split_once('.').is_some_and(|(name, ending)| {
        families.contains(&name) && (!ending.contains('.') || shared_ending(ending))
    })
}

/// A host which cannot say who an employer is.
fn shared(host: &str) -> bool {
    SHARED_HOSTS.contains(&host)
        || shared_ending(host)
        || of_family(host, MAIL_FAMILIES)
        || of_family(host, JOB_SITE_FAMILIES)
        // A job site's address for one country, such as `uk.linkedin.com`.
        || host.split_once('.').is_some_and(|(country, site)| {
            country.len() == 2 && of_family(site, JOB_SITE_FAMILIES)
        })
}

/// The job board account a publication address belongs to.
fn board_of(address: &str) -> Option<Board> {
    if let Some((tenant, _)) = provider_connections::greenhouse::publication_identity(address) {
        return Some(Board {
            authority: "greenhouse".into(),
            tenant,
        });
    }
    // Official checks name the account so; a list or an application page of
    // the same account is read the same way.
    if let Some(target) = provider_connections::ats_posting::target(address) {
        return Some(Board {
            authority: target.authority,
            tenant: target.tenant.to_ascii_lowercase(),
        });
    }
    let url = reqwest::Url::parse(address).ok()?;
    let authority = match url.domain()? {
        "jobs.lever.co" => "lever",
        "jobs.eu.lever.co" => "lever_eu",
        "jobs.smartrecruiters.com" => "smartrecruiters",
        _ => return None,
    };
    let segments: Vec<_> = url.path_segments()?.collect();
    let tenant = segments.first().copied().filter(|site| !site.is_empty())?;
    // Only a company page or a posting says which account a SmartRecruiters
    // address belongs to. Other forms begin with a word of the site itself.
    if authority == "smartrecruiters" && !smartrecruiters_account(&segments[1..]) {
        return None;
    }
    Some(Board {
        authority: authority.into(),
        tenant: tenant.to_ascii_lowercase(),
    })
}

/// What may follow the account in a SmartRecruiters address: nothing, or one
/// posting, which begins with its number.
fn smartrecruiters_account(rest: &[&str]) -> bool {
    match rest {
        [] | [""] => true,
        [posting] | [posting, ""] => posting
            .split('-')
            .next()
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit())),
        _ => false,
    }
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

/// What of a job one exclusion refuses outright, whatever the name or answer.
fn refusing_match(
    excluded: &Exclusion,
    job: &Job,
    goal: &str,
    vacancy: &str,
    recipient: Option<&str>,
) -> Option<&'static str> {
    if excluded
        .job
        .as_ref()
        .is_some_and(|(g, v)| g == goal && v == vacancy)
    {
        Some("job")
    } else if excluded
        .board
        .as_ref()
        .is_some_and(|board| job.boards.iter().any(|other| same_board(board, other)))
    {
        Some("board")
    } else {
        excluded
            .domain
            .as_ref()
            .is_some_and(|domain| {
                job.hosts
                    .iter()
                    .map(String::as_str)
                    .chain(recipient)
                    .any(|host| within(host, domain))
            })
            .then_some("domain")
    }
}

fn asks_name(a: &str, b: &str) -> bool {
    same_name(a, b) || leading_name(a, b)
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
    if list
        .iter()
        .any(|item| refusing_match(item, job, goal, vacancy, recipient.as_deref()).is_some())
    {
        return Some(EXCLUDED);
    }
    if contact.mode == (Mode::Automatic { any_domain: true }) {
        return Some(NEEDS_DOMAINS);
    }
    let open = || list.iter().filter(|item| !answered.contains(&item.id));
    let named = |alike: fn(&str, &str) -> bool| {
        open().any(|item| job.names.iter().any(|name| alike(&item.name, name)))
    };
    if named(asks_name) || (contact.mode != Mode::Reviewed && named(similar_name)) {
        return Some(NEEDS_ANSWER);
    }
    (job.names.is_empty() && open().next().is_some()).then_some(UNKNOWN)
}

fn holds_exclusions(db: &Connection) -> Result<bool> {
    Ok(db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? >= VERSION)
}

/// One saved exclusion: its identity, its scope and its record, which is
/// absent when it cannot be read.
type Row = (String, Option<String>, Option<Exclusion>);

/// The record in one column, or nothing when its stored text cannot be read.
fn record(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<Exclusion>> {
    let stored = row.get_ref(column)?.as_bytes().ok();
    Ok(stored.and_then(|bytes| serde_json::from_slice(bytes).ok()))
}

fn rows(db: &Connection, goal: &str) -> Result<Vec<Row>> {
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
            record(row, 2)?,
        ))
    })?;
    rows.map(|row| {
        let (id, scope, item) = row?;
        let item = item.filter(|item| item.id == id && item.goal_id == scope);
        Ok((id, scope, item))
    })
    .collect()
}

/// The exclusions which apply to a goal. One which cannot be read refuses all.
fn applicable(db: &Connection, goal: &str) -> Result<Vec<Exclusion>> {
    rows(db, goal)?
        .into_iter()
        .map(|(_, _, item)| item.ok_or_else(unavailable))
        .collect()
}

/// The list as a person reads it. An entry which cannot be read stays visible,
/// so that it can be removed.
fn entries(db: &Connection, goal: &str) -> Result<Vec<Value>> {
    rows(db, goal)?
        .into_iter()
        .map(|(id, scope, item)| match item {
            Some(item) => serde_json::to_value(item).map_err(|_| unavailable()),
            None => Ok(json!({"id": id, "goalId": scope, "damaged": true})),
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

/// Name an excluded employer before what a vacancy check refused, because a later
/// check does not lift the exclusion. Asked after the refusing save has ended: the
/// history cannot be opened a second time while it runs.
pub(super) fn named_first(
    root: &Path,
    materials: &crate::campaign_document_packet::Operation,
    recipient: Option<&str>,
    refusal: AgentError,
) -> AgentError {
    if !matches!(
        refusal.code,
        "vacancy_check_needed" | "vacancy_changed" | "vacancy_closed"
    ) {
        return refusal;
    }
    let excluded = crate::campaign_document_packet::check(root, materials)
        .ok()
        .flatten()
        .is_some_and(|saved| {
            let contact = Contact {
                recipient,
                mode: Mode::Reviewed,
            };
            Store::new(root)
                .read_history(|db| check(root, db, saved.source(), contact))
                .is_err_and(|error| error.code == EXCLUDED)
        });
    if excluded {
        AgentError::new(EXCLUDED)
    } else {
        refusal
    }
}

/// The name of the exclusion which stopped an application, for the person to read
/// beside a vacancy which automatic sending passed by.
pub(super) fn stopped_by(
    root: &Path,
    db: &Connection,
    source: &EvidenceSource,
    recipient: Option<&str>,
) -> Option<String> {
    let (goal, vacancy) = (source.goal_id.as_str(), source.vacancy_id.as_str());
    let list = applicable(db, goal).ok()?;
    let answered = answered(db, goal, vacancy).ok()?;
    let job = job(root, goal, vacancy, Some(source)).ok()?;
    name_of(&list, &answered, &job, goal, vacancy, recipient)
}

/// What an exclusion says of an official posting which no application was prepared
/// from, with the name of the exclusion. The worker asks before it reads such a
/// posting, and of one which it may no longer apply to.
pub(super) fn stopped_posting(
    root: &Path,
    db: &Connection,
    goal: &str,
    posting: &OfficialObservation,
    contact: Contact<'_>,
) -> Result<Option<(&'static str, Option<String>)>> {
    let unreadable = |_| AgentError::new(UNREADABLE);
    let list = applicable(db, goal).map_err(unreadable)?;
    if list.is_empty() {
        return Ok(None);
    }
    let (saved, _) = VacancyStore::official_projection(goal, posting).map_err(|_| unavailable())?;
    let vacancy = saved.vacancy_id.as_str();
    let answered = answered(db, goal, vacancy).map_err(unreadable)?;
    let mut job = job(root, goal, vacancy, None).map_err(unreadable)?;
    job.names.extend(
        posting
            .organization
            .clone()
            .filter(|name| !words(name).is_empty()),
    );
    job.boards.push(Board {
        authority: posting.identity.authority.clone(),
        tenant: posting.identity.tenant.clone(),
    });
    job.boards.extend(board_of(&posting.source_url));
    job.hosts.extend(host(&posting.source_url));
    Ok(
        decide(&list, &answered, &job, goal, vacancy, contact).map(|code| {
            (
                code,
                name_of(&list, &answered, &job, goal, vacancy, contact.recipient),
            )
        }),
    )
}

/// The name of the exclusion which covers or resembles an employer.
fn name_of(
    list: &[Exclusion],
    answered: &HashSet<String>,
    job: &Job,
    goal: &str,
    vacancy: &str,
    recipient: Option<&str>,
) -> Option<String> {
    let recipient = recipient.and_then(host);
    let open = |item: &&Exclusion| !answered.contains(&item.id);
    let named = |alike: fn(&str, &str) -> bool| {
        list.iter()
            .filter(open)
            .find(|item| job.names.iter().any(|name| alike(&item.name, name)))
    };
    list.iter()
        .find(|item| refusing_match(item, job, goal, vacancy, recipient.as_deref()).is_some())
        .or_else(|| named(asks_name))
        .or_else(|| named(similar_name))
        .map(|item| item.name.clone())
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
    // The email domains an approval for new employers allows; none means any.
    domains: Option<&[String]>,
) -> Option<&'static str> {
    let Ok(list) = applicable(db, goal) else {
        return Some(UNREADABLE);
    };
    let board = board.map(|tenant| Board {
        authority: "greenhouse".into(),
        tenant: tenant.into(),
    });
    let mail = mailbox.and_then(host);
    let excluded_domain = |name: &str| {
        list.iter()
            .filter_map(|item| item.domain.as_deref())
            .any(|domain| within(name, domain))
    };
    let every_domain = domains.is_some_and(|allowed| {
        !allowed.is_empty()
            && allowed
                .iter()
                .all(|name| host(name).is_some_and(|name| excluded_domain(&name)))
    });
    let excluded = every_domain
        || list.iter().any(|item| {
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
        (domains.is_some_and(<[String]>::is_empty) && !list.is_empty()).then_some(NEEDS_DOMAINS)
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
    let mut entries = Store::new(root)
        .read_history(|db| entries(db, goal))
        .map_err(|_| AgentError::new(UNREADABLE))?
        .unwrap_or_default();
    let described = vacancy
        .map(|vacancy| {
            let found = job(root, goal, vacancy, None)?;
            let recipient = recipient.and_then(host);
            for entry in &mut entries {
                let Ok(item) = Exclusion::deserialize(&*entry) else {
                    continue;
                };
                let matched = refusing_match(&item, &found, goal, vacancy, recipient.as_deref())
                    .or_else(|| {
                        found
                            .names
                            .iter()
                            .any(|name| asks_name(&item.name, name))
                            .then_some("name")
                    });
                if let Some(matched) = matched {
                    entry["matches"] = json!(matched);
                }
            }
            Ok::<_, AgentError>(json!({
                "name": found.names.first(),
                // A posting address may be a site which lists many employers,
                // so only the mail recipient is offered as the domain.
                "domain": recipient.filter(|host| !shared(host)),
                "board": found.boards.first(),
            }))
        })
        .transpose()?;
    Ok(json!({"entries": entries, "job": described}))
}

/// Save a change and answer with the list as that same save left it.
fn save(
    root: &Path,
    goal: &str,
    change: impl FnOnce(&Transaction<'_>) -> Result<()>,
) -> Result<Value> {
    let entries = Store::new(root).write_history(|tx| {
        change(tx)?;
        entries(tx, goal)
    })?;
    Ok(json!({"entries": entries, "job": Value::Null}))
}

fn add(tx: &Transaction<'_>, mut item: Exclusion) -> Result<()> {
    store::ensure_exclusions(tx)?;
    let mut saved_count = 0;
    let mut query = tx.prepare("SELECT record FROM employer_exclusions")?;
    for saved in query.query_map([], |row| record(row, 0))? {
        saved_count += 1;
        // An entry which cannot be read does not stop another from being saved.
        let Some(saved) = saved? else {
            continue;
        };
        item.id = saved.id.clone();
        item.created_at = saved.created_at;
        if saved == item {
            return Ok(());
        }
    }
    item.id = new_id();
    item.created_at = OffsetDateTime::now_utc().unix_timestamp();
    if saved_count >= MAX_EXCLUSIONS {
        return Err(AgentError::new("employer_exclusion_limit"));
    }
    insert(tx, &item)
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
            let item = Exclusion {
                id: String::new(),
                goal_id: (!all_goals).then(|| goal_id.clone()),
                name,
                domain,
                board,
                job: vacancy_id.map(|vacancy| (goal_id.clone(), vacancy)),
                created_at: 0,
            };
            save(root, &goal_id, |tx| add(tx, item))
        }
        Input::Remove { goal_id, id } => {
            uuid(&goal_id)?;
            uuid(&id)?;
            save(root, &goal_id, |tx| {
                if !holds_exclusions(tx)? {
                    return Ok(());
                }
                tx.execute("DELETE FROM employer_exclusions WHERE id=?1", [&id])?;
                tx.execute(
                    "DELETE FROM employer_exclusion_answers WHERE exclusion=?1",
                    [&id],
                )?;
                Ok(())
            })
        }
        Input::AllowJob {
            goal_id,
            vacancy_id,
        } => {
            uuid(&goal_id)?;
            vacancy_key(&vacancy_id)?;
            save(root, &goal_id, |tx| {
                for item in applicable(tx, &goal_id)? {
                    tx.execute(
                        "INSERT INTO employer_exclusion_answers VALUES (?1,?2,?3)
                         ON CONFLICT DO NOTHING",
                        params![goal_id, vacancy_id, item.id],
                    )?;
                }
                Ok(())
            })
        }
    }
}

#[tauri::command]
pub(crate) async fn manage_employer_exclusions(
    app: tauri::AppHandle,
    input: Input,
) -> Result<Value> {
    // The folder which every sender reads.
    let root = app.path().app_local_data_dir().map_err(|_| unavailable())?;
    tauri::async_runtime::spawn_blocking(move || execute(&root, input))
        .await
        .map_err(|_| unavailable())?
}

#[cfg(test)]
mod tests;
