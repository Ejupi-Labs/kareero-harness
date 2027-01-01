//! Exact main-window commands for deliberate company decisions and passive reads.
use super::FollowedCompanyShelfError as Failure;
use super::FollowedCompanyShelfError::StaleParent;
use super::*;
use tauri::ipc::{InvokeBody, Request};

pub(super) fn opaque<'de, D: serde::Deserializer<'de>>(data: D) -> Result<Uuid, D::Error> {
    let raw = String::deserialize(data)?;
    let id = Uuid::parse_str(&raw).map_err(|_| serde::de::Error::custom("invalid handle"))?;
    if id.is_nil() || id.hyphenated().to_string() != raw {
        return Err(serde::de::Error::custom("invalid handle"));
    }
    Ok(id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lookup {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    pub(super) url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) review: Uuid,
    pub(super) reason: String,
    #[serde(default, deserialize_with = "present_retry")]
    pub(super) retry: Option<Uuid>,
}

fn present_retry<'de, D: serde::Deserializer<'de>>(data: D) -> Result<Option<Uuid>, D::Error> {
    opaque(data).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewHandle {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) review: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selected {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) company: Uuid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EvidenceKey {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) company: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) evidence: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HistoryPage {
    #[serde(deserialize_with = "opaque")]
    pub(super) entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) company: Uuid,
    #[serde(deserialize_with = "opaque")]
    pub(super) after: Uuid,
}

pub(super) fn decode<T: serde::de::DeserializeOwned>(
    window: &str,
    body: &InvokeBody,
) -> Result<T, Failure> {
    super::super::company_shelf::company_envelope(window, body)
}

fn failure<R: tauri::Runtime>(window: &WebviewWindow<R>, state: &Entries, entry: Uuid) -> Failure {
    if Caller::from_window(window)
        .and_then(|caller| state.current_company_child(&caller, entry))
        .is_ok()
    {
        Failure::Unavailable
    } else {
        StaleParent
    }
}

#[tauri::command]
pub(crate) async fn review_company_source<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<CompanyReviewPreview, Failure> {
    let Lookup { entry, url } = decode(window.label(), request.body())?;
    if url.is_empty() || url.len() > 2048 {
        return Err(Failure::Unavailable);
    }
    state
        .review_company_source(&window, entry, url)
        .await
        .map_err(|_| failure(&window, &state, entry))
}

#[tauri::command]
pub(crate) async fn retire_company_review<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<(), Failure> {
    let ReviewHandle { entry, review } = decode(window.label(), request.body())?;
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        entries
            .retire_company_review(&caller, entry, review)
            .map_err(|_| failure(&window, &entries, entry))
    })
    .await
    .map_err(|_| Failure::Unavailable)?
}

async fn decision<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    entries: Arc<Entries>,
    entry: Uuid,
    review: Uuid,
    operation: impl FnOnce(
        &Entries,
        &WebviewWindow<R>,
    ) -> Result<super::super::company_follow::FollowCheck, Unavailable>
    + Send
    + 'static,
) -> Result<Decision, Failure> {
    let turn = entries.company_turn().await.map_err(|_| Failure::Busy)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        let result = operation(&entries, &window).and_then(|checked| match checked {
            super::super::company_follow::FollowCheck::Receipt(receipt) => {
                entries.publish_company_decision(&window, entry, review, receipt)
            }
            super::super::company_follow::FollowCheck::NotSaved(retry) => {
                Ok(Decision::NotSaved { retry })
            }
        });
        match result {
            Ok(decision) => Ok(decision),
            Err(_) if failure(&window, &entries, entry) == StaleParent => Err(StaleParent),
            Err(_) => Ok(Decision::Unconfirmed),
        }
    })
    .await
    .unwrap_or(Ok(Decision::Unconfirmed))
}

#[tauri::command]
pub(crate) async fn submit_company_follow<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Decision, Failure> {
    let Confirm {
        entry,
        review,
        reason,
        retry,
    } = decode(window.label(), request.body())?;
    decision(
        window,
        Arc::clone(&state),
        entry,
        review,
        move |entries, window| {
            let caller = Caller::from_window(window)?;
            let submitted = entries.submit_company_follow(window, entry, review, reason, retry);
            entries.company_follow_submission(&caller, entry, review, submitted)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn check_company_follow<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Decision, Failure> {
    let ReviewHandle { entry, review } = decode(window.label(), request.body())?;
    decision(
        window,
        Arc::clone(&state),
        entry,
        review,
        move |entries, window| entries.check_company_follow(window, entry, review),
    )
    .await
}

async fn passive<T: Send + 'static, R: tauri::Runtime>(
    turn: super::super::super::company_turn::Turn,
    window: WebviewWindow<R>,
    entries: Arc<Entries>,
    entry: Uuid,
    company: Uuid,
    read: impl FnOnce(&Entries, &WebviewWindow<R>) -> Result<T, Unavailable> + Send + 'static,
) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
        entries
            .with_company_records(&caller, entry, |rows| {
                rows.selected(entry, company).map(|_| ())
            })
            .map_err(|_| StaleParent)?;
        read(&entries, &window).map_err(|_| failure(&window, &entries, entry))
    })
    .await
    .map_err(|_| Failure::Unavailable)?
}

#[tauri::command]
pub(crate) async fn check_saved_company_follow<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Decision, Failure> {
    let input = decode::<Selected>(window.label(), request.body())?;
    let turn = state.company_turn().await.map_err(|_| Failure::Busy)?;
    passive(
        turn,
        window,
        Arc::clone(&state),
        input.entry,
        input.company,
        move |entries, window| entries.verify_saved_company(window, input),
    )
    .await
}

#[tauri::command]
pub(crate) async fn read_followed_company<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<CompanyEvidence, Failure> {
    let input = decode::<Selected>(window.label(), request.body())?;
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    // A selection made while another command runs would withdraw what that
    // command works on.
    let turn = state.company_turn().await.map_err(|_| Failure::Busy)?;
    if Caller::from_window(&window).map_err(|_| StaleParent)? != caller {
        return Err(StaleParent);
    }
    // Reserve the selection before scheduling database work. The previous
    // worker must never publish over a later selection of the same employer.
    let key = state
        .select_company_detail(&caller, input)
        .map_err(|_| StaleParent)?;
    passive(
        turn,
        window,
        Arc::clone(&state),
        key.entry,
        key.company,
        move |entries, window| entries.read_current_company(window, key),
    )
    .await
}

#[tauri::command]
pub(crate) async fn read_followed_company_history<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<EarlierObservations, Failure> {
    let input = decode::<HistoryPage>(window.label(), request.body())?;
    let turn = state.company_turn().await.map_err(|_| Failure::Busy)?;
    passive(
        turn,
        window,
        Arc::clone(&state),
        input.entry,
        input.company,
        move |entries, window| entries.read_earlier_company_pages(window, input),
    )
    .await
}

#[tauri::command]
pub(crate) async fn check_company_official_source<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<SourceDecision, Failure> {
    let key = decode::<EvidenceKey>(window.label(), request.body())?;
    match state.check_official_source(&window, key).await {
        Ok(status) => Ok(status),
        Err(_) if failure(&window, &state, key.entry) == StaleParent => Err(StaleParent),
        Err(_) => Ok(SourceDecision::unconfirmed()),
    }
}

#[tauri::command]
pub(crate) async fn open_company_source_website<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<WebsiteDecision, Failure> {
    let key = decode::<EvidenceKey>(window.label(), request.body())?;
    let turn = state.company_turn().await.map_err(|_| Failure::Busy)?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        match entries.open_official_page_with(&window, key, webbrowser::open) {
            Ok(reply) => Ok(reply),
            Err(_) if failure(&window, &entries, key.entry) == StaleParent => Err(StaleParent),
            Err(_) => Ok(WebsiteDecision::UNCONFIRMED),
        }
    })
    .await
    .unwrap_or(Ok(WebsiteDecision::UNCONFIRMED))
}

#[tauri::command]
pub(crate) async fn retire_company_evidence<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<(), Failure> {
    let key = decode::<EvidenceKey>(window.label(), request.body())?;
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    state
        .retire_official_page(&caller, key)
        .map_err(|_| StaleParent)
}
