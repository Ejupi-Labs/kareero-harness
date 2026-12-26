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
- Compare the expected revision under the writer lock. A different current revision is a conflict. An exact replay of the most recent request with the same base and payload can return the unchanged receipt. A different payload cannot reuse it. Reject removing an empty set. Read after an uncertain change and compare the latest request and values. Do not repeat a change to find out what happened. Distinguish validation, stale state, unavailable and unknown outcome without exposing private data or paths. Accept a reply only for the current goal, live entry, requested operation and exact verified values.
- Keep this separate from provider and goal databases. Use a bounded versioned record, the original private directory, a generated goal-specific name, exclusive cross-process change ordering and atomic durable publication. Bind to the original goal including its creation identity. Reject linked, unexpected, oversized, malformed or unsupported storage. A failed or ambiguous access never becomes a new empty set. Passive reads must not create data. Refuse before replacement on conflicting identity or contents. Never report success before persistence and verification. Record the limitations of operating system support. Keep the existing ordinary search in place on other profiles.

## Interaction and lifetime

Open the comparison on demand. Preserve the actual editable controls while reading, saving or reporting any conflict. Compare live values again at confirmation and after an asynchronous check. A changed form invalidates a prepared replacement. Cancellation, disposal, leaving the form or transferring the entry retires outstanding UI work. Prevent duplicate writes, delayed insertion, surprise focus changes and repeated announcements. Give an explicit way to check the latest state after an interruption. Return to the initiating control on Cancel when still appropriate. After filling, make the first editable field and its label easy to find.

Do not prepare a provider review just to validate, preview or store criteria. Only the separate ordinary Review search action can prepare a new search, with a new brief and the existing explicit confirmation and budget. Keep the exact transmitted and locally evaluated fields visible. No automatic request, retry, ongoing source activation or resumption of a prior page.
