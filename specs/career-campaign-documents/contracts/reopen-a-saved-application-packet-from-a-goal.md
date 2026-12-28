# Reopen a saved application packet from a goal

A vacancy may expire before an applicant needs to check which files they saved. Someone who has since changed the draft or selected another listing must still be able to identify the original set.

## Entry and return

- Keep **Document review history** under **Work on this goal** and mention saved packets in its supporting text. In that history, put **Saved application packets** after the existing controls for both Direct and Agent. Offer it even when individual reviews are empty or unavailable. Opening history alone never reads packets.
- Open a dedicated single-column view for that goal. Name the view, explain that these are local records, and keep a way back available during reads. Focus its heading on entry. Return to the same history control and reading position with the earlier review, lookup text and selection intact. Preserve the existing route back to the goal. Do not lose or silently abandon an unsettled history operation.
- Keep the goal, selected vacancy, search, assessment and draft unchanged. Opening a recorded set requires no active run, current eligibility or current application target. Saved documents are no proof of submission. No proposal, adoption, delivery, profile access, copy, edit or generation action belongs here.

## Finding a set

- On deliberate entry read the first local page with `list_campaign_document_packets` for exactly the selected goal and a null `before`. Only **Show older packets** or an explicit retry can request another page. Preserve earlier rows and their order. Announce loading, the result, empty pages and failures succinctly. A page containing reviews alone is different from the end of the list.
- Follow the native newest-first order. Validate each complete page before appending anything. Require the exact page and receipt shapes, valid goal-bound Campaign or Panta receipts, immutable source and ordered member evidence, and no repeated version on this or an earlier accepted page. Include reviewed records in validation, cursor handling and duplicate checks. Display only saved records.
- Accept up to 50 records. A non-null cursor requires a full page and the final record's packet version. Refuse a repeated cursor, a malformed or mismatched record or a broken continuation. Refusal leaves prior records and the requested boundary available for a deliberate retry. Never auto-scan further pages to find a saved record.
- Each saved row identifies the original vacancy title, Campaign or Panta, official authority, tenant and posting, and unambiguous packet version. Make the same distinctions available to keyboard and screen reader users at **View packet**. Keep long identifiers readable and selectable. Never invent a date or applicant, or identify a packet by a current profile, filename or abbreviated identifier.

## Reading the original

- Snapshot each accepted receipt independently of the response object. On deliberate **View packet**, use only `check_campaign_document_packet` with that operation's packet version and review digest. Require an observed saved receipt equal to the full snapshot, including goal, source revision, scope, ordered members, versions and hashes. Refuse missing, changed or malformed replies without exposing a partial set. Leave an explicit route to try that same row again.
- Show a named detail view with the row's identity, full packet version and review digest and each original document's role, filename, version and content digest in saved order. Distinguish files of the same name. When returning, restore the exact row button and reading position. A later selection or version cannot take over an earlier result.
- For Campaign CV members, reuse the existing original CV reader with the unmodified receipt and original member index. Allow only the reader's separate read and compare operations. No automatic CV read, comparison with a working draft, file copy, inspection or other action. Preserve explicit unsupported and unavailable states. Panta and other documents retain their version information without a fabricated viewer.
- Bound waiting and allow a safe return. A delayed, rejected, timed-out, repeated or out-of-visit result must never open the wrong view, overwrite another visit or steal focus from ongoing reading or selection. Suppress duplicate activation. On disposal retire all callbacks and reader ownership. Keep native button behavior, visible keyboard focus and clear polite announcements. Render text as text.

## Acceptance

1. Save two revisions for the same title, change the working draft and leave that search. After a cold reopen, recover the earlier version from the goal. Confirm original order and version identities, then the Campaign CV where supported. Return through the original row, history and goal. Check both Direct and Agent.
2. Check a review-only first page followed by saved work, an empty goal, duplicate titles, a Panta set, invalid and repeated continuations, inconsistent or unavailable evidence, and late results after back, retry and departure. Assert the exact allowed command sequence and absence of mutation.
3. Compare the earlier and current running windows. Inspect compact 600 by 480 layouts, enlarged text, supported appearances, pointer and keyboard entry and return, focus visibility, scroll and selection, status announcements and long unbroken references. Keep mounted, running and installed coverage distinct.

## Keep the first newly loaded packet within reach

At doubled text size, **Show older packets** can sit at the bottom of a review-only page. The shorter loading message can reduce the document height and clamp the scroll position during that same keyboard action. After the loading state is in place, record who owns the request and its current scroll position before starting the asynchronous read. If the person remains there, focus the first newly added View packet action with its version context. Preserve the existing empty, last-page and failed-page behavior.

Do not restore an old scroll position over a subsequent wheel, scroll, selection or focus change. A late reply must never reclaim a departed view. Keep the saved goal, order, cursor and document checks unchanged. Exercise a long review-only message that shrinks synchronously, a queued scroll notification at that same offset, an intervening user scroll and a departure. Require the exact keyboard return in compact and doubled running windows. The earlier failed owner check does not by itself establish the cause.
