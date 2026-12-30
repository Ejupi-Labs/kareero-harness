# Read the original Campaign email for this posting

Proposal for [AC-003c](../acceptance-matrix.md). A person returning to a saved Campaign posting needs to know whether Kareero tried to email this application before they decide what to do next. An uncertain attempt cannot establish delivery or failure.

## One local read

On Linux, open **Application history** from the Direct saved goal's Campaign shortlist. In the [personal report view](prior-application-history.md#record-an-application-sent-outside-kareero), show **Campaign email** as a separate named section for the same posting. Read once on entry. Keep **Reported by you**, Record, Save, Check, correction, withdrawal, previous receipts and Back usable independently. Preserve the existing complete History path when available.

The main window calls `read_prior_campaign_email` with exactly `{"input":{"entry":"<current History child>"}}`. Accept only the native child handle. Reject additional fields and other routes. Resolve the posting and applicant natively. Allow exactly two successful JSON object shapes.

| Status | Fields and meaning | Visible result |
| --- | --- | --- |
| `uncertain` | `status`, `posting`, `reference` (original attempt UUID), `preview` (exact reviewed vacancy title), `receipt` (explicit JSON null) | **Delivery uncertain**. Show the reference, reviewed title and **No confirmed delivery receipt**. |
| `proved_empty` | `status`, `posting` only. The existing recognized Campaign mail population proves no match. | **No Campaign email attempt recorded for this posting.** |

Use the unchanged `PostingReference` fields `goalTitle`, `title`, `organization` (string or null) and `sourceUrl`. Check the exact reference against the selected row. Require the [original canonical UUID](../data-model.md#campaign-email-shown-in-personal-history) and the identical nonempty title within the existing 400-character mail bound, without control characters. Never return the message, recipient, internal binding or report data. Reject unsupported states, additional keys, a missing or non-null receipt on an uncertain attempt, and any inconsistent combination.

Missing authority or disputed evidence rejects the call with the existing `Unavailable` failure. An unsupported, failed, malformed or timed-out read shows **Campaign email history unavailable** while the posting remains authorized. Always state that other application channels are unavailable in this view. No state answers whether the person applied elsewhere. Never offer Send, Retry or mailbox access.

Keep one accessible result, with wrapping reference and selectable text. Replace only this section. Preserve the existing focus, reading position, unsaved values and selected text. Delay presentation across an affected selection and re-read under the same current child before releasing it. Discard superseded and departed results. A lost owner or changed posting withdraws access to the private view. A mail failure alone cannot clear the applicant's reports or authorize a new report.

## Original evidence through release

1. Reuse `with_original_history_authority` for the current enrolled applicant, profile, goal, Direct child, Campaign and still-selected assessment. Lend `WritingAccess::Read` and `report_store::with_existing_scoped` under that selection. Require the original report pair or its positive unused witness. Keep the existing [report admission and receipt requirements](prior-application-history.md#native-boundaries). Never reacquire outer locks or reenter SQLite from pager custody checks.
2. Within that loan, use `with_saved_campaign_mail` and the [saved official selection](prior-application-history.md#resolve-a-direct-campaign-vacancy-during-a-history-read). Hold the vacancy snapshot, then original mail History, then try the packet lock without waiting for the single matching operation. Keep [all packet checks](prior-application-history.md#original-campaign-packet-during-a-history-read), including the exact original selection, complete source, pending reservation, claim and reviewed digest. Proven absence skips packet access. Missing adoption, absent mail storage, other outcomes, ambiguity or contention withhold the result. Expired preparation alone does not erase evidence.
3. Share the existing History page's guarded read and serialization boundary. Check the report snapshot under both live original checks and serialize only the channel result inside the callback. Discard staged bytes on any later disagreement through verified close and final owner release. Issue no continuation. Preserve the combined page's wire format and all-channel admission. Never install this subset as its attempt reader.
4. No initialization, migration, repair, adoption, delivery, approval, permit, debit, contact, network or file presentation. No new evidence from names, URLs, current files or the latest packet. Personal report changes cannot settle or revise an email attempt.
