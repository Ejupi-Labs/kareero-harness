//! The person's own second read of a vacancy which Kareero verified before.
//! It needs no search permission, contacts only the posting's official source
//! and costs nothing.
use super::*;
use crate::campaign::matching;
use crate::vacancy_assessment::official_observation::OfficialIdentity;
use provider_connections::{ats_posting, greenhouse};
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

/// A reviewed send needs an official read younger than this. An official public
/// listing counts as current for one day here too.
pub(crate) const RECENT_CHECK_SECONDS: i64 = 86_400;
/// How far a device clock may have been set back since the read.
const CLOCK_ADJUSTMENT_SECONDS: i64 = 10 * 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Found {
    Unchanged,
    Changed,
    Closed,
}

impl Found {
    pub(crate) fn hold_text(self) -> Option<&'static str> {
        match self {
            Self::Unchanged => None,
            Self::Changed => Some("The posting changed since Kareero read it."),
            Self::Closed => Some("The official source no longer lists this posting."),
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LaterCheck {
    at: i64,
    found: Found,
}

impl LaterCheck {
    pub(super) fn withdrawn(self) -> Option<Found> {
        (self.found != Found::Unchanged).then_some(self.found)
    }
}

/// What the person sees before and after a check.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub checked_at: i64,
    pub recent: bool,
    pub found: Option<Found>,
    /// Absent when Kareero has no reader for this source.
    pub host: Option<String>,
    pub source_url: String,
    /// A newer read of the same posting took this saved result's place, so no
    /// check can make this one usable again.
    pub replaced: bool,
}

/// The answer of one read.
pub(crate) enum Reread {
    Answered(Box<RouteOutcome>),
    Gone,
}

pub(crate) async fn dispatch_again(request: RouteRequest) -> Reread {
    let outcome = match request {
        RouteRequest::Greenhouse(request) => greenhouse::read_again(request)
            .await
            .map(RouteOutcome::Greenhouse),
        RouteRequest::OfficialApi(target) => ats_posting::read_again(target)
            .await
            .map(RouteOutcome::OfficialApi),
        // A page without a verified employer identity is never sent from.
        RouteRequest::JobPosting(_) => Some(RouteOutcome::JobPosting(ReadOutcome::Unavailable)),
    };
    outcome.map_or(Reread::Gone, |outcome| Reread::Answered(Box::new(outcome)))
}

struct Selected {
    binding: AssessmentBinding,
    observed_at: i64,
    source_url: String,
}

fn selected(tx: &Connection, campaign_id: Uuid, assessment_id: Uuid) -> Result<Selected> {
    let decision = matching::read_receipt(tx, campaign_id, assessment_id)?.assessment;
    let observation = decision.observation.ok_or(Error::ReviewUnavailable)?;
    Ok(Selected {
        binding: decision.binding,
        observed_at: observation.observed_at,
        source_url: observation.source_url,
    })
}

fn saved_receipt(tx: &Transaction<'_>, binding: &AssessmentBinding) -> Result<Option<Receipt>> {
    Ok(historical_attempt(
        tx,
        binding.campaign_id,
        binding.operation_id,
        binding.revision,
    )?
    .and_then(|evidence| {
        evidence
            .postings
            .into_iter()
            .find(|row| row.id == binding.verification_id)
    }))
}

/// The reader which first verified this posting, when Kareero has one.
fn reader(receipt: &Receipt) -> Option<(RouteRequest, String)> {
    if receipt.state != State::Verified || receipt.generic_posting.is_some() {
        return None;
    }
    if receipt.official_api.is_some() {
        let target = ats_posting::target(&receipt.source_url)?;
        let host = reqwest::Url::parse(&target.api_url)
            .ok()?
            .host_str()?
            .to_owned();
        return Some((RouteRequest::OfficialApi(target), host));
    }
    greenhouse::publication_identity(&receipt.source_url)?;
    let host = reqwest::Url::parse(&receipt.source_url)
        .ok()?
        .host_str()?
        .to_owned();
    Some((
        RouteRequest::Greenhouse(VerifyRequest {
            source_url: receipt.source_url.clone(),
            allowed_hosts: vec![host, API_HOST.to_owned()],
        }),
        API_HOST.to_owned(),
    ))
}

fn describe(tx: &Transaction<'_>, selected: &Selected, at: i64) -> Result<Status> {
    let receipt = saved_receipt(tx, &selected.binding)?;
    let later = receipt.as_ref().and_then(|row| row.later_check);
    let found = later.map(|check| check.found);
    let checked_at = later.map_or(selected.observed_at, |check| check.at);
    Ok(Status {
        checked_at,
        recent: matches!(found, None | Some(Found::Unchanged))
            && (-CLOCK_ADJUSTMENT_SECONDS..RECENT_CHECK_SECONDS).contains(&(at - checked_at)),
        found,
        host: receipt.as_ref().and_then(reader).map(|(_, host)| host),
        source_url: selected.source_url.clone(),
        replaced: match &receipt {
            Some(receipt) => verify::replaced_by(tx, receipt)?.is_some(),
            None => false,
        },
    })
}

/// The plan whose newer read of the same posting replaced this saved result.
pub(in crate::campaign) fn replaced_by(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<Uuid>> {
    match saved_receipt(tx, binding)? {
        Some(receipt) => verify::replaced_by(tx, &receipt),
        None => Ok(None),
    }
}

pub(in crate::campaign) fn status_in(
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<Status> {
    describe(tx, &selected(tx, campaign_id, assessment_id)?, at)
}

/// The posting as the search which this assessment rests on saved it.
pub(in crate::campaign) fn saved_posting(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<OfficialObservation>> {
    Ok(saved_receipt(tx, binding)?.and_then(|row| row.observation))
}

/// What a later check found against the posting, when it found anything.
pub(in crate::campaign) fn withdrawn(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<Found>> {
    Ok(saved_receipt(tx, binding)?.and_then(|row| row.withdrawn()))
}

pub(crate) fn status(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<Status> {
    ids(1, &[campaign_id, assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    status_in(&tx, campaign_id, assessment_id, at)
}

/// Why a reviewed application for this vacancy may not be sent now.
pub(crate) fn send_hold(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<Option<&'static str>> {
    let status = status(root, campaign_id, assessment_id, at)?;
    Ok(match status.found {
        Some(Found::Changed) => Some("vacancy_changed"),
        Some(Found::Closed) => Some("vacancy_closed"),
        _ if !status.recent => Some("vacancy_check_needed"),
        _ => None,
    })
}

/// Compare what one saved read saw with what the source says now.
/// The response digest is left out: a source may date or reorder its answer
/// without changing the posting.
fn compare(saved: &Receipt, at: i64, outcome: &RouteOutcome) -> Option<Found> {
    let before = saved.observation.as_ref()?;
    let id = saved.id;
    let (now, same_destination) = match outcome {
        RouteOutcome::Greenhouse(VerifyOutcome::Verified(source))
            if saved.official_api.is_none() =>
        {
            (OfficialObservation::from_greenhouse(id, at, source), true)
        }
        RouteOutcome::OfficialApi(ats_posting::Outcome::Verified(source)) => {
            let api = saved.official_api.as_ref()?;
            (
                OfficialObservation::from_ats(id, at, source)?,
                api.apply_url == source.apply_url,
            )
        }
        _ => return None,
    };
    if !now.validate() || now.identity != before.identity {
        return None;
    }
    Some(
        if same_destination
            && now.title == before.title
            && now.organization == before.organization
            && now.location == before.location
            && now.content_sha256 == before.content_sha256
        {
            Found::Unchanged
        } else {
            Found::Changed
        },
    )
}

fn reply(status: Status, result: &str) -> Result<Value> {
    let mut view = serde_json::to_value(status).map_err(|_| Error::StoreUnavailable)?;
    view["result"] = json!(result);
    Ok(view)
}

/// Save the answer on every saved read of the same posting, whichever goal, plan
/// or search saved it, so that none stays sendable after the source withdrew it.
fn save_for_posting(
    tx: &Transaction<'_>,
    posting: &OfficialIdentity,
    at: i64,
    found: impl Fn(&Receipt) -> Option<Found>,
) -> Result<()> {
    let attempts = tx
        .prepare("SELECT id,campaign,revision FROM attempts WHERE status='completed'")
        .map_err(database_error)?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(database_error)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(database_error)?;
    for (operation, campaign, revision) in attempts {
        let (Ok(id), Ok(campaign)) = (Uuid::parse_str(&operation), Uuid::parse_str(&campaign))
        else {
            continue;
        };
        // A record which cannot be read cannot be sent from either.
        let Ok(Some(mut evidence)) = historical_attempt(tx, campaign, id, revision) else {
            continue;
        };
        let mut answered = false;
        for row in &mut evidence.postings {
            if row
                .observation
                .as_ref()
                .is_some_and(|saved| saved.identity == *posting)
                && let Some(found) = found(row)
            {
                row.later_check = Some(LaterCheck { at, found });
                answered = true;
            }
        }
        if answered {
            tx.execute(
                "UPDATE attempts SET evidence=?2 WHERE id=?1",
                params![operation, wire(&evidence)?],
            )
            .map_err(database_error)?;
        }
    }
    Ok(())
}

/// The order in which the sources answered the checks of this process.
static ANSWERS: AtomicU64 = AtomicU64::new(0);
/// The latest answer saved for each posting of each workspace.
static SAVED_ANSWERS: Mutex<BTreeMap<String, (u64, LaterCheck)>> = Mutex::new(BTreeMap::new());

/// Save one answer as a check of the person would, for every saved read.
#[cfg(test)]
pub(crate) fn save_answer(root: &Path, posting: &OfficialIdentity, at: i64, found: Found) {
    let mut db = open(root, false).unwrap().unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    save_for_posting(&tx, posting, at, |_| Some(found)).unwrap();
    tx.commit().unwrap();
}

/// One read of the official posting which the person asked for.
pub(crate) async fn check<F>(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
    clock: impl Fn() -> i64,
    read: impl FnOnce(RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = Reread>,
{
    ids(1, &[campaign_id, assessment_id])?;
    let (selected, request, before) = {
        let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
        let tx = db.transaction().map_err(database_error)?;
        let selected = selected(&tx, campaign_id, assessment_id)?;
        GoalStore::new(root)
            .get_existing_goal(&selected.binding.goal_id.to_string())
            .map_err(|_| Error::GoalUnavailable)?;
        let receipt = saved_receipt(&tx, &selected.binding)?;
        let Some((request, _)) = receipt.as_ref().and_then(reader) else {
            return reply(describe(&tx, &selected, clock())?, "unsupported");
        };
        let before = receipt.and_then(|row| row.later_check);
        (selected, request, before)
    };
    let reread = read(request).await;
    // Taken as soon as the source answered: a save can be overtaken, this cannot.
    let answered = ANSWERS.fetch_add(1, Ordering::SeqCst) + 1;
    let at = clock();
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let pressed = saved_receipt(&tx, &selected.binding)?.ok_or(Error::ReviewUnavailable)?;
    let posting = &pressed
        .observation
        .as_ref()
        .ok_or(Error::ReviewUnavailable)?
        .identity;
    let answer = match reread {
        Reread::Gone => None,
        Reread::Answered(outcome) => Some(outcome.without_reported_page()),
    };
    let against = |saved: &Receipt| match &answer {
        None => Some(Found::Closed),
        Some(outcome) => compare(saved, at, outcome),
    };
    let Some(found) = against(&pressed) else {
        return reply(describe(&tx, &selected, at)?, "unconfirmed");
    };
    let key = digest(&(root, posting))?;
    let mut saved = SAVED_ANSWERS.lock().map_err(|_| Error::StoreUnavailable)?;
    // Another program saved that the posting changed or closed while this read was
    // under way, and which answer the source gave last cannot be told.
    let overtaken = found == Found::Unchanged
        && pressed.later_check != before
        && pressed.withdrawn().is_some()
        && saved.get(&key).map(|(_, check)| *check) != pressed.later_check;
    // An answer which the source gave before the saved one says nothing new.
    if !overtaken && saved.get(&key).is_none_or(|(latest, _)| *latest < answered) {
        save_for_posting(&tx, posting, at, against)?;
        tx.commit().map_err(database_error)?;
        saved.insert(key, (answered, LaterCheck { at, found }));
    } else {
        drop(tx);
    }
    drop(saved);
    let status = status(root, campaign_id, assessment_id, at)?;
    let result =
        serde_json::to_value(status.found.unwrap_or(found)).map_err(|_| Error::StoreUnavailable)?;
    reply(status, result.as_str().ok_or(Error::StoreUnavailable)?)
}

fn local_root(app: &tauri::AppHandle) -> Result<std::path::PathBuf> {
    use tauri::Manager;
    app.path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)
}

#[tauri::command]
pub(crate) fn read_vacancy_check(
    app: tauri::AppHandle,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<Status> {
    status(&local_root(&app)?, campaign_id, assessment_id, now())
}

#[tauri::command]
pub(crate) async fn check_vacancy_again(
    app: tauri::AppHandle,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<Value> {
    check(
        &local_root(&app)?,
        campaign_id,
        assessment_id,
        now,
        dispatch_again,
    )
    .await
}
