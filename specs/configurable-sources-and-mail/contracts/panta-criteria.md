# Saved Panta criteria

One private setting belongs to the currently open local goal. It contains four form values. A copy becomes ordinary editable input and confers no right to make a request. The person can edit the copy even after removing the saved set. Do not retain a query URL, a review, consent, listing, page position, attempt, profile facts, goal title or previous versions of the terms.

## Main-window operations

Only the existing main-window capability may call these commands, each with a single input. Use the actual window, original profile, opaque current entry and its original saved goal. Require its ID to match the supplied goalId. Only Direct and the person's AgentSearch entry qualify. Bind any delayed result and each write to that entry, its unchanged goal and original storage through publication. A switched route, replaced profile, mismatched goal, unsupported platform or missing authority is unavailable. Never fall back to a caller-supplied path, an ordinary goal ID alone or an Agent's own tool invocation.

```text
Criteria = { terms, canton, location, internshipOnly }
Snapshot = { goalId, revision, requestId, criteria }
read_panta_search_criteria({ entry, goalId }) -> Snapshot
change_panta_search_criteria({ entry, goalId, expectedRevision, requestId, criteria }) -> Snapshot
```

- Use canonical local UUIDs. A never-written set has revision "initial", null requestId and null criteria. Each successful mutation has a fresh native revision and the caller's fresh change request ID. A null criteria value requests removal and must be explicitly present. A removal keeps only the revision and minimal correlation and goal binding, with null criteria. A delayed create for the initial state cannot recreate removed values.
- Require all keys, including explicit nulls, and reject unknown fields. Use the existing form's canton code or null, location physical_ch, remote_ch_eligible, multi_country_ch or null, and a boolean internshipOnly. Accept only the reviewed canonical terms. Use the same native ReviewedBrief validation and mapping as a fresh search, including 12 terms and 200 UTF-8 bytes. Reject a field that would be silently changed or dropped. No additions to the provider request.
- Compare the expected revision under the writer lock. A different current revision is a conflict. An exact replay of the most recent request with the same base and payload can return the unchanged receipt. A different payload cannot reuse it. Reject removing an empty set. Read after an uncertain change and compare the latest request and values. Do not repeat a change to find out what happened. Distinguish validation, stale state, unavailable and unknown outcome without exposing private data or paths. Accept a reply only for the current goal, live entry, requested operation and exact verified values. A change is never confirmed by a reply which carries `copiedCriteria`.
- Keep this separate from provider and goal databases. Use a bounded versioned record, the original private directory, a generated goal-specific name, exclusive cross-process change ordering and atomic durable publication. Bind to the original goal including its creation identity. The record names the original profile folder, compared by the [recorded object rule](../../enroll-applicant-profile/contracts/recorded-object-identity.md), so another device number after a restart keeps the criteria usable. Reject linked, unexpected, oversized, malformed or unsupported storage. A failed or ambiguous access never becomes a new empty set. Passive reads must not create data. Refuse before replacement on conflicting identity or contents. Never report success before persistence and verification. Record the limitations of operating system support. Keep the existing ordinary search in place on other profiles.

## A setting which came with a copy

After a backup, a copy or a change of disk the profile folder is a new one. A record which is in order in every other respect and names another profile folder came with such a copy. It is not damage. The record must have version 1, only the known fields, this goal's ID and creation identity, valid identifiers and accepted values, in an ordinary private file. Anything else is judged first and stays refused.

- Reading answers the record's revision and latest request ID with `criteria` null. Where the record holds values, the answer also carries them as `copiedCriteria`. No other answer carries that key, and a removal which came with a copy answers like any removal, keeping its revision.
- The person may read the earlier values. They are the person's own words for this same goal, whose title and aim the copy already shows. The window shows them only as text. They never fill the form, a search, a schedule or an Agent request. Only a new save of the current form, which the person confirms, makes criteria usable again.
- The person can save the current form in their place, or remove them. Both compare the record's revision under the writer lock, take a new request ID and publish one new record which names this folder, in one step. Until that step the copied record stays byte for byte, and a stop leaves the old record or the new one.
- A repetition of the copied record's own request ID is a conflict. That request was made for another folder, so it confirms nothing here.
- The original profile and its record are not opened or changed. Kareero does not accept the copy as the original.

```text
Snapshot = { goalId, revision, requestId, criteria, copiedCriteria? }
```

The window says: the criteria were saved in another folder of Kareero's data, for example before a copy, a restored backup or a change of disk; Kareero does not use them; save the current form in their place or remove them. It offers no Fill form for them. While an earlier change made in this window can still finish, neither saving nor removing is offered, so the words name neither: they ask to check the saved criteria again before replacing or removing them.

## Records which stay refused

A setting which cannot be used stays unchanged, and the person can still fill the form and search. The read says which case it is.

| Case | Read and change answer | The window says |
| --- | --- | --- |
| A record written by a later version of Kareero | `later` | A newer version of Kareero wrote them. Update Kareero to use them. |
| A damaged, oversized, linked or not private record, or one of another goal | `unreadable` | The file for them cannot be used. Kareero has left it as it is. |
| The goal, entry, profile folder or lock cannot be checked | `unavailable` | They could not be checked. Check saved criteria again. |

A change answered this way offers no confirmation of its outcome: the window reports it as unconfirmed and the next read says which case applies.

No search, recurring search, Agent tool or command-line command reads this setting. Only the search form does.

## Availability

Saved storage exists only on Linux. The Linux host marks the bundled main window with the frozen display value `__KAREERO_SAVED_PANTA_CRITERIA__`. In the desktop app, show Saved criteria and the sentences that mention it only when that value is exactly 1. On another system the search form, Clear current form and Review search work as before, and the page says only that the current form stays with the goal while Kareero is open. The marker controls display. The native commands keep checking every call and still answer unavailable elsewhere.

Verify the form with the marker, without it and with an unexpected value. Without it, neither the button nor any mention of saved criteria appears, and no criteria command is issued.

Verify a copy with a whole profile copied to a new folder. The read explains it and carries the earlier values only as `copiedCriteria`. A repetition of the original save is refused. Removal and replacement each publish one record for the new folder, which reads back after a restart, while the original profile stays byte for byte. A later version, damage, another goal and an unsafe file are refused in the copy too, without a change.

## Interaction and lifetime

Open the comparison on demand. Preserve the actual editable controls while reading, saving or reporting any conflict. Compare live values again at confirmation and after an asynchronous check. A changed form invalidates a prepared replacement. Cancellation, disposal, leaving the form or transferring the entry retires outstanding UI work. Prevent duplicate writes, delayed insertion, surprise focus changes and repeated announcements. Give an explicit way to check the latest state after an interruption. Return to the initiating control on Cancel when still appropriate. After filling, make the first editable field and its label easy to find.

Do not prepare a provider review just to validate, preview or store criteria. Only the separate ordinary Review search action can prepare a new search, with a new brief and the existing explicit confirmation and budget. Keep the exact transmitted and locally evaluated fields visible. No automatic request, retry, ongoing source activation or resumption of a prior page.

## First provider read from a saved copy

Apply the ordinary first-review storage boundary to a working copy of saved criteria. In a fresh owned profile, create and reopen the saved set for the original goal through the ordinary Direct or person-operated Agent search. Check that the exact provider directory is absent without following links. Require continued absence after filling and editing the copy, opening Review search, dismissing it, attempting to confirm the dismissed review and opening its replacement. Check again immediately before the deliberate confirmation. These operations leave no provider directory, staging entry, ledger or sidecar, no saved vacancy and no transport. A staged directory, link or incomplete ledger is a refusal even if the expected database file is absent. Use the original private criteria storage throughout. Keep the saved row and its identifiers unchanged and verify that the second goal remains independent.

Only confirmation of the current replacement review may initialize the original profile's provider store and make the first read. Verify the exact visible brief, goal, released request fields and local filters against the controlled response. Require one accepted request, the existing result and consent receipt, and one finished ledger debit bound to the reviewed operation. Confirming the same review again is stale and leaves the ledger, visible saved state and request count intact. Keep remains separate from reading. Compare the original saved row and the second goal before any deliberate criteria replacement or removal, and use the existing independent cold visits to verify goal custody, the kept result, the exact criteria change and settled ledger digest. Where an original complete ledger already exists, preserve its binding, history, holds, limits and byte-for-byte checks at each established no-write boundary. Continue to refuse incomplete, replaced or ambiguous stores.

Cover the native cross-process journey and the detached local HTTP comparison. Keep the zero-request proof for the save, dismissal, stale confirmation, replacement preview and cold visits, and exactly one request for the deliberate first read. Prove the existing follow-up counts and settled digests separately, including the cold visit after the first page. In the fresh cases, verify provider-directory and staging absence before the first read. Apply digest and row-count checks once the ledger exists. Preserve the existing local receiver's exact method and target checks, source and transformed-overlay seals, and isolated build and receiver restrictions. Review both sides of any test-source substitution before refreshing its seals. Use only a synthetic response or the isolated local receiver.
