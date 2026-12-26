//! Passive first-page computation and final release under the native entry owner.
use super::{Caller, Entries, Entry, Unavailable};
use crate::saved_goal_entries::RetainedRowReference;
use crate::vacancies::{Lead, UnresolvedLead, source_time, stamp};
use panta_source::{
    AccessError, ProviderFailure, ReadFailure, RetainedFirstFailure, RetainedFirstOutcome,
    RetainedFirstResult, RetainedFirstWitness, RetainedSearchHeader, RetainedShelfOrigin,
    SearchPage,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::ipc::Response;
use uuid::Uuid;

type FirstSelection = (Uuid, Uuid);

pub(super) struct ComputedFirst {
    owner: Entry,
    request: Uuid,
    handle: Uuid,
    selection: FirstSelection,
    origin: RetainedShelfOrigin,
    witness: RetainedFirstWitness,
    reply: Value,
}

impl Entries {
    #[allow(dead_code, reason = "This native lookup has no registered invocation")]
    pub(super) fn compute_first_result(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: FirstSelection,
    ) -> Result<ComputedFirst, Unavailable> {
        let (owner, request) = self.begin_retained_display(caller, handle, selection)?;
        let current = || self.get(caller, handle).is_ok();
        let (origin, witness, reply) = owner.with_original_retained(current, |active| {
            let origin = active.pin_shelf()?;
            let (witness, reply) = active.with_original_first_selection(
                &origin,
                selection.0,
                selection.1,
                |header, result, witness| Ok((witness, project(header, result)?)),
            )?;
            active.verify_shelf_origin(&origin)?;
            Ok((origin, witness, reply))
        })?;
        self.get(caller, handle)?;
        Ok(ComputedFirst {
            owner,
            request,
            handle,
            selection,
            origin,
            witness,
            reply,
        })
    }

    #[allow(
        dead_code,
        reason = "This native reply boundary has no registered invocation"
    )]
    pub(super) fn release_first_result(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: FirstSelection,
        computed: ComputedFirst,
    ) -> Result<Response, Unavailable> {
        self.release_displayed_first(caller, handle, selection, computed)
            .map(|(response, _)| response)
    }

    pub(super) fn release_displayed_first(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: FirstSelection,
        computed: ComputedFirst,
    ) -> Result<(Response, Uuid), Unavailable> {
        self.release_first_with_actions(caller, handle, selection, computed)
            .map(|(response, display, _)| (response, display))
    }

    pub(super) fn release_first_with_actions(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: FirstSelection,
        computed: ComputedFirst,
    ) -> Result<(Response, Uuid, Vec<RetainedRowReference>), Unavailable> {
        self.release_first_encoded(caller, handle, selection, computed, |reply, _, _, _| {
            serde_json::to_string(&reply)
                .map(Response::new)
                .map_err(|_| AccessError::LocalStateUnavailable)
        })
    }

    pub(super) fn release_first_encoded<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: FirstSelection,
        computed: ComputedFirst,
        encode: impl FnOnce(Value, Uuid, &[RetainedRowReference], bool) -> Result<T, AccessError>,
    ) -> Result<(T, Uuid, Vec<RetainedRowReference>), Unavailable> {
        if &computed.owner.caller != caller
            || computed.handle != handle
            || computed.selection != selection
        {
            return Err(Unavailable);
        }
        self.release_retained_display(
            caller,
            handle,
            computed.request,
            computed.origin,
            computed.witness,
            |entry, origin, expected| {
                if !Arc::ptr_eq(&entry.goal, &computed.owner.goal) {
                    return Err(Unavailable);
                }
                entry.with_original_retained(
                    || true,
                    |active| {
                        let (serialized, brief, actions) = active.with_original_first_selection(
                            origin,
                            selection.0,
                            selection.1,
                            |header, result, witness| {
                                if &witness != expected {
                                    return Err(AccessError::NoCurrentReview);
                                }
                                let brief = header.brief.clone();
                                let actions =
                                    RetainedRowReference::for_page(entry, &header, &result)?;
                                let reply = project(header, result)?;
                                if reply != computed.reply {
                                    return Err(AccessError::NoCurrentReview);
                                }
                                let encoded = encode(
                                    reply,
                                    computed.request,
                                    &actions,
                                    witness.removal_supported(),
                                )?;
                                Ok((encoded, brief, actions))
                            },
                        )?;
                        active.verify_shelf_origin(origin)?;
                        Ok((serialized, brief, actions))
                    },
                )
            },
        )
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Wait {
    None,
    Indefinite,
    Until {
        #[serde(rename = "deadlineMs")]
        deadline_ms: String,
    },
}

fn wait(deadline: Option<i64>) -> Wait {
    match deadline {
        None => Wait::None,
        Some(i64::MAX) => Wait::Indefinite,
        Some(deadline) => Wait::Until {
            deadline_ms: deadline.to_string(),
        },
    }
}

fn provider_reason(reason: ProviderFailure) -> &'static str {
    match reason {
        ProviderFailure::InvalidBrief => "invalidBrief",
        ProviderFailure::AccessRefused => "accessRefused",
        ProviderFailure::MissingDetail => "missingDetail",
        ProviderFailure::RateLimited(_) => "rateLimited",
        ProviderFailure::Unavailable(_) => "providerUnavailable",
        ProviderFailure::UnsupportedEndpoint => "unsupportedEndpoint",
        ProviderFailure::UnexpectedHttpStatus(_) => "unexpectedHttpStatus",
        ProviderFailure::InvalidResponse => "invalidResponse",
        ProviderFailure::NoNextPage => "noNextPage",
    }
}

fn transport_reason(reason: ReadFailure) -> &'static str {
    match reason {
        ReadFailure::Timeout => "timeout",
        ReadFailure::NetworkUnreachable => "networkUnreachable",
        ReadFailure::TransportUnavailable => "transportUnavailable",
        ReadFailure::InvalidRequest => "invalidRequest",
        ReadFailure::Source(reason) => provider_reason(reason),
    }
}

pub(super) fn project(
    header: RetainedSearchHeader,
    result: RetainedFirstResult,
) -> Result<Value, AccessError> {
    let result = match result {
        RetainedFirstResult::InFlight => json!({ "status": "unresolvedDebit" }),
        RetainedFirstResult::Settled { observed, outcome } => {
            let observed = observed.to_string();
            match outcome {
                RetainedFirstOutcome::Failure {
                    failure: RetainedFirstFailure::Withdrawn,
                    ..
                } => json!({ "status": "withdrawn", "observedMs": observed }),
                RetainedFirstOutcome::Failure {
                    failure: RetainedFirstFailure::Dispatched { failure, retry_at },
                    ..
                } => {
                    json!({ "status": "transportFailure", "observedMs": observed, "reason": transport_reason(failure), "wait": wait(retry_at) })
                }
                RetainedFirstOutcome::Failure {
                    failure: RetainedFirstFailure::Response { failure, retry_at },
                    ..
                } => {
                    json!({ "status": "responseFailure", "observedMs": observed, "reason": provider_reason(failure), "wait": wait(retry_at) })
                }
                RetainedFirstOutcome::Page { page, .. } => project_page(&page, observed)?,
            }
        }
    };
    Ok(json!({
        "header": {
            "collection": header.collection.to_string(),
            "originalRead": header.start_consent.to_string(),
            "briefId": header.brief_id.to_string(),
            "brief": header.brief,
            "createdMs": header.created.to_string(),
        },
        "result": result,
    }))
}

fn project_page(page: &SearchPage, observed: String) -> Result<Value, AccessError> {
    use panta_source::PageDisposition;
    let disposition = match page.disposition() {
        PageDisposition::Matches => "matches",
        PageDisposition::Empty => "empty",
        PageDisposition::FilteredOut => "filteredOut",
        PageDisposition::Partial => "partial",
    };
    let received_at = stamp(page.received_at).map_err(|_| AccessError::LocalStateUnavailable)?;
    let leads: Vec<_> = page
        .leads
        .iter()
        .map(|lead| project_lead(&Lead::from(lead)))
        .collect();
    let unresolved: Vec<_> = page
        .unresolved_leads
        .iter()
        .map(|row| {
            let row = UnresolvedLead::from(row);
            json!({ "lead": project_lead(&row.lead), "reasons": row.reasons })
        })
        .collect();
    Ok(json!({
        "status": "page",
        "disposition": disposition,
        "observedMs": observed,
        "receivedAt": received_at,
        "snapshotAt": source_time(page.snapshot_at.as_deref()),
        "echoedQuery": page.echoed_query,
        "interpretedTerms": page.interpreted_terms,
        "queryTruncated": page.query_truncated,
        "interpretationChanged": page.interpretation_changed(),
        "hasMore": page.has_more(),
        "loaded": page.loaded,
        "matched": leads.len(),
        "excluded": page.excluded,
        "unresolved": page.unresolved,
        "duplicates": page.duplicates,
        "leads": leads,
        "unresolvedLeads": unresolved,
    }))
}

/// Reuse vacancy evidence normalization, then explicitly select the fields
/// that carry no independent authority to open a listing or its source.
fn project_lead(lead: &Lead) -> Value {
    let sources: Vec<_> = lead
        .sources
        .iter()
        .map(|source| {
            json!({
                "postingId": source.posting_id,
                "sourceId": source.source_id,
                "sourceName": source.source_name,
                "sourceKind": source.source_kind,
                "sourceUrl": source.source_url,
                "linkStatus": source.link_status,
                "availability": source.availability,
                "freshness": source.freshness,
                "observedOpenAt": source.observed_open_at,
                "verifiedOpenAt": source.verified_open_at,
                "lastSeenAt": source.last_seen_at,
                "publishedAt": source.published_at,
                "active": source.active,
                "sourceEnabled": source.source_enabled,
            })
        })
        .collect();
    json!({
        "listingId": lead.listing_id,
        "title": lead.title,
        "employer": lead.employer,
        "locationClass": lead.location_class,
        "locationText": lead.location_text,
        "employmentType": lead.employment_type,
        "jobUrl": lead.job_url,
        "sources": sources,
        "matchedLocation": lead.matched_location,
    })
}
