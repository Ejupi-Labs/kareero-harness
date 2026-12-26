//! Native request shapes for the retained search boundary.
#![allow(dead_code, reason = "The retained commands are not registered for IPC")]
use super::command_bridge::{input, on_worker};
use super::*;
use crate::saved_goal_entries::RetainedReviewFields;
use panta_source::{RetainedDispatchStatus, RetainedFirstWitness};
use panta_source::{ReviewedBrief, SwissLocation};
use serde::Deserialize;
use serde::{
    Deserializer,
    de::{DeserializeOwned, Error as _},
};
use serde_json::Value;
use tauri::ipc::{Request, Response};

pub(super) struct Object<T>(pub(super) T);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        object_value(deserializer).map(Self)
    }
}

fn object_value<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    deserializer: D,
) -> Result<T, D::Error> {
    struct OnlyObject<T>(std::marker::PhantomData<T>);

    impl<'de, T: DeserializeOwned> serde::de::Visitor<'de> for OnlyObject<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a retained request object")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(serde::de::value::MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(OnlyObject(std::marker::PhantomData))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryRequest {
    entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRequest {
    entry: String,
    #[serde(deserialize_with = "object_value")]
    brief: BriefRequest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BriefRequest {
    terms: String,
    #[serde(deserialize_with = "present_nullable")]
    canton: Option<String>,
    #[serde(deserialize_with = "present_location")]
    location: Option<SwissLocation>,
    internship_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentRequest {
    entry: String,
    consent: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenRequest {
    entry: String,
    collection: String,
    original_read: String,
}

#[derive(Serialize)]
struct Field {
    name: String,
    value: String,
}

#[derive(Serialize)]
pub(crate) struct ReviewReply {
    collection: Uuid,
    consent: Uuid,
    brief: ReviewedBrief,
    fields: Vec<Field>,
}

impl ReviewReply {
    fn new(collection: Uuid, consent: Uuid, brief: ReviewedBrief) -> Self {
        let fields = brief
            .first_page_url()
            .query_pairs()
            .map(|(name, value)| Field {
                name: name.into_owned(),
                value: value.into_owned(),
            })
            .collect();
        Self {
            collection,
            consent,
            brief,
            fields,
        }
    }
}

pub(super) fn request_id(raw: &str) -> Result<Uuid, Unavailable> {
    let id = Uuid::parse_str(raw).map_err(|_| Unavailable)?;
    if id.get_version_num() == 4
        && id.get_variant() == uuid::Variant::RFC4122
        && id.to_string() == raw
    {
        Ok(id)
    } else {
        Err(Unavailable)
    }
}

fn present_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

fn present_location<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SwissLocation>, D::Error> {
    match Option::<String>::deserialize(deserializer)?.as_deref() {
        None => Ok(None),
        Some("physical") => Ok(Some(SwissLocation::Physical)),
        Some("remote_eligible") => Ok(Some(SwissLocation::RemoteEligible)),
        Some("multi_country") => Ok(Some(SwissLocation::MultiCountry)),
        Some(_) => Err(D::Error::custom("unknown workplace filter")),
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ConfirmReply {
    Settled,
    Uncertain,
}

impl From<RetainedDispatchStatus> for ConfirmReply {
    fn from(status: RetainedDispatchStatus) -> Self {
        match status {
            RetainedDispatchStatus::Settled => Self::Settled,
            RetainedDispatchStatus::Uncertain => Self::Uncertain,
        }
    }
}

impl ReviewRequest {
    fn review(
        self,
        entries: &Entries,
        caller: &Caller,
        returning_caller: impl FnOnce() -> Result<Caller, Unavailable>,
    ) -> Result<ReviewReply, Unavailable> {
        let handle = request_id(&self.entry)?;
        let brief = self.brief;
        // Refuse malformed input before it can retire a separately reviewed choice.
        ReviewedBrief::new(
            &brief.terms,
            brief.canton.as_deref(),
            brief.location,
            brief.internship_only,
        )
        .map_err(|_| Unavailable)?;
        entries.review_retained_request(
            caller,
            handle,
            RetainedReviewFields {
                terms: &brief.terms,
                canton: brief.canton.as_deref(),
                location: brief.location,
                internship_only: brief.internship_only,
                retain: true,
            },
            |review| {
                if &returning_caller()? != caller {
                    return Err(Unavailable);
                }
                Ok(ReviewReply::new(
                    review.collection,
                    review.consent,
                    review.brief,
                ))
            },
        )
    }
}

impl ConsentRequest {
    fn selection(&self) -> Result<(Uuid, Uuid), Unavailable> {
        Ok((request_id(&self.entry)?, request_id(&self.consent)?))
    }

    fn dismiss(self, entries: &Entries, caller: &Caller) -> Result<(), Unavailable> {
        let (handle, consent) = self.selection()?;
        entries.dismiss_retained_first(caller, handle, consent)
    }
}

struct PassiveOpen {
    original: Entry,
    handle: Uuid,
    selection: (Uuid, Uuid),
    origin: RetainedShelfOrigin,
    witness: RetainedFirstWitness,
    reply: Value,
}

impl OpenRequest {
    fn compute(self, entries: &Entries, caller: &Caller) -> Result<PassiveOpen, Unavailable> {
        let handle = request_id(&self.entry)?;
        let selection = (
            request_id(&self.collection)?,
            request_id(&self.original_read)?,
        );
        if selection.0 == selection.1 {
            return Err(Unavailable);
        }
        let original = entries.get(caller, handle)?;
        let current = || entries.get(caller, handle).is_ok();
        let (origin, witness, reply) = original.with_original_retained(current, |active| {
            let origin = active.pin_shelf()?;
            let (witness, reply) = active.with_original_first_selection(
                &origin,
                selection.0,
                selection.1,
                |header, result, witness| Ok((witness, first_result::project(header, result)?)),
            )?;
            active.verify_shelf_origin(&origin)?;
            Ok((origin, witness, reply))
        })?;
        entries.get(caller, handle)?;
        Ok(PassiveOpen {
            original,
            handle,
            selection,
            origin,
            witness,
            reply,
        })
    }
}

impl PassiveOpen {
    fn release(self, entries: &Entries, caller: &Caller) -> Result<Response, Unavailable> {
        if caller != &self.original.caller {
            return Err(Unavailable);
        }
        entries.with_locked_entry(caller, self.handle, |entry| {
            if !Arc::ptr_eq(&entry.goal, &self.original.goal) {
                return Err(Unavailable);
            }
            entry.with_original_retained(
                || true,
                |active| {
                    let reply = active.with_original_first_selection(
                        &self.origin,
                        self.selection.0,
                        self.selection.1,
                        |header, result, witness| {
                            let reply = first_result::project(header, result)?;
                            if witness != self.witness || reply != self.reply {
                                return Err(AccessError::NoCurrentReview);
                            }
                            serde_json::to_string(&reply)
                                .map(Response::new)
                                .map_err(|_| AccessError::LocalStateUnavailable)
                        },
                    )?;
                    active.verify_shelf_origin(&self.origin)?;
                    Ok(reply)
                },
            )
        })
    }
}

fn release_confirmation(
    entries: &Entries,
    caller: &Caller,
    original: &Entry,
    handle: Uuid,
    status: RetainedDispatchStatus,
) -> Result<ConfirmReply, Unavailable> {
    if caller != &original.caller {
        return Err(Unavailable);
    }
    entries.with_locked_entry(caller, handle, |entry| {
        if !Arc::ptr_eq(&entry.goal, &original.goal) {
            return Err(Unavailable);
        }
        entry.with_original_retained(|| true, |_| Ok(status.into()))
    })
}

#[tauri::command]
pub(crate) async fn probe_retained_panta_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<RetainedEligibility, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, Object(input): Object<EntryRequest>| {
            let handle = request_id(&input.entry)?;
            let pending = entries.compute_retained_eligibility(caller, handle)?;
            entries.release_retained_eligibility(&Caller::from_window(window)?, handle, pending)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn review_retained_panta_first(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<ReviewReply, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, Object(input): Object<ReviewRequest>| {
            input.review(entries, caller, || Caller::from_window(window))
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn dismiss_retained_panta_first(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<(), Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, _, Object(input): Object<ConsentRequest>| input.dismiss(entries, caller),
    )
    .await
}

#[tauri::command]
pub(crate) async fn confirm_retained_panta_first(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<ConfirmReply, Unavailable> {
    let Object(input): Object<ConsentRequest> = input(request.body())?;
    let caller = Caller::from_window(&window)?;
    let (handle, consent) = input.selection()?;
    let runtime = tokio::runtime::Handle::try_current().map_err(|_| Unavailable)?;
    let entries = Arc::clone(&state);
    let worker_caller = caller.clone();
    let (original, wait) = tauri::async_runtime::spawn_blocking(move || {
        let _entered = runtime.enter();
        let original = entries.get(&worker_caller, handle)?;
        let wait = entries.confirm_retained_first(&worker_caller, handle, consent)?;
        Ok::<_, Unavailable>((original, wait))
    })
    .await
    .map_err(|_| Unavailable)??;
    let status = wait.wait().await;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        release_confirmation(
            &entries,
            &Caller::from_window(&window)?,
            &original,
            handle,
            status,
        )
    })
    .await
    .map_err(|_| Unavailable)?
}

#[tauri::command]
pub(crate) async fn open_retained_panta_first(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Response, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, Object(input): Object<OpenRequest>| {
            input
                .compute(entries, caller)?
                .release(entries, &Caller::from_window(window)?)
        },
    )
    .await
}

#[cfg(test)]
mod tests;
