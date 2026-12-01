# Native career profile facts

Draft for joint KAR-22 review · 1 December 2026

This contract covers the local Rust and Tauri interface for a project or employment fact at desktop baseline `f4d3c51f708a3d3e06d8ad1e12f5b0c1f497a9ff`. It follows the [feature spec](../spec.md) and [existing local persistence conventions](../../001-local-career-goal/data-model.md).

## Saved fact and confirmation

A local profile can hold multiple confirmed facts, including both Project and Employment. Add remains available after a save. Each deliberate create has a distinct fact ID. An explicit edit keeps the selected fact ID and advances only its revision after deliberate reconfirmation.

| Field | Saved meaning |
| --- | --- |
| `id` | Stable canonical UUIDv4 for the fact. |
| `kind` | `project` or `employment`. |
| `contribution` | What the person did, in their reviewed words. |
| `source` | One reviewed reference in the person's own words. |
| `revision` | The canonical UUIDv4 of the confirmation operation that produced the saved version. |
| `confirmedAt` | Native UTC confirmation time in the existing fixed millisecond format. |

The editor, review candidate and proposed revision stay in memory. A provided test suggestion is an unconfirmed candidate. Open, review, edit, decline and navigation do not write career data. Declining preserves all previously confirmed facts and their sources. Only **Confirm and save** invokes a write. The source is literal text, and confirmation expresses the person's choice. The interface requires no goal, target role, CV, account, model, browser partner, source lookup or external action.

## Owned storage

Use a separate `career-profile.sqlite3` in the same Tauri app-local-data directory and OS profile as the existing `com.ejupilabs.kareero` app. Reuse bundled rusqlite and the existing owner permissions, bounded busy handling, checked schema and durable transaction conventions. The [v1 goal store](../../../src-tauri/src/goal_store.rs) validates its exact one-object schema. The separate file gives KAR-22 an additive path and preserves goal rows and latest-goal selection for both the current app and a return to the older build.

Verified absence reads as empty without creating a database. A present file must satisfy integrity checks and the exact supported profile schema or the existing strict pristine-file criteria for authorized first initialization. Unknown versions, unknown schemas, malformed rows, corruption and inaccessible paths report storage unavailable, with the files preserved. Initialize profile schema version 1 only as part of a valid deliberate confirmation in a bounded immediate transaction. Normal SQLite journal recovery may restore the last committed state.

The profile schema contains a current row keyed by stable fact ID and a separate immutable confirmation receipt keyed by request ID. A confirmation writes the selected fact and its receipt in the same transaction. Each receipt binds the request ID, fact ID, expected base revision or create marker, result revision, native confirmation time and SHA-256 of the canonical kind, contribution and source. Encode the digest input in Rust with a fixed version and unambiguous length-framed UTF-8 fields. The locked dependency graph already contains `sha2` 0.10.9. Only each fact's current row stores plaintext. Older receipts retain fixed-size correlation evidence and store no prior plaintext or source file. The store checks that each current row agrees with its own immutable receipt. Goal storage needs no migration.

## Tauri interface

Expose only the named profile commands to the bundled main window through its explicit local permission. Run SQLite work off the UI thread. Rust owns validation, confirmation and recovery decisions. The renderer owns draft and view state.

The Tauri argument envelope follows the existing goal commands. Call `invoke("list_profile_facts")` without arguments. Call `invoke("get_profile_fact", { input: { factId } })` for exactly one ID. Both `confirm_profile_fact` and `check_profile_confirmation` use `{ input: pinnedRequest }`.

| Command | Request | Result |
| --- | --- | --- |
| `list_profile_facts` | None | Authoritative confirmed facts, ordered by confirmation time descending and ID ascending, or a verified empty list. |
| `get_profile_fact` | `factId` | Current confirmed row for that exact ID or verified absence. |
| `confirm_profile_fact` | `requestId`, `factId`, `expectedRevision`, `kind`, `contribution`, `source` | Matched committed operation receipt and the current confirmed row for the same fact ID, or a typed failure. |
| `check_profile_confirmation` | The same pinned confirmation request | Read-only check of the matching receipt and the selected fact's current row from one consistent store snapshot, or a typed unresolved, conflict or unavailable observation. |

List returns `{ facts }`. Get returns `{ fact }` with null only when an authoritative read establishes that the requested ID is absent. Both confirmation commands return `{ outcome: "committed", receipt, currentFact }` on a durable match. The receipt exposes `requestId`, `factId`, `baseRevision`, `resultRevision` and `confirmedAt`. The digest is internal to Rust. The renderer accepts a success only when receipt identities match its pinned intent. It joins `currentFact` to that same fact ID and uses the returned row for the current display, even when the matched receipt identifies an earlier revision. Other list entries keep their own identity and state.

A check with no exact receipt and no request ID collision returns `{ outcome: "no_receipt", baseMatches, currentFact }`. This is a read observation. For create, `baseMatches` means the request's proposed fact ID is unused. For edit, it means the addressed fact still has the expected revision. A false base match or a receipt with conflicting inputs cannot authorize a retry.

For a create, `factId` and `expectedRevision` are null. The canonical request UUID supplies the new fact ID and initial revision. Other existing facts do not affect that create's base. For an edit, both fields are required. The request names the exact current fact and base revision on which the person reviewed the edit. The request UUID is also the proposed result revision. Generate it once for a deliberate confirmation and keep the exact request pinned during recovery.

Rust rejects unknown fields, unsupported kinds, noncanonical UUIDs and mismatched create or edit fields. Contribution allows 1–2,000 Unicode scalar values after normalizing line endings to LF and trimming surrounding whitespace. Source allows 1–200 Unicode scalar values after trimming, on one line. Both reject NUL. The source also rejects embedded CR, LF and Unicode line separators. Show the same canonical text on the review screen and render it literally after a successful read. Preserve the person's in-session entries on validation or storage failures.

## Confirmation and recovery

Inside one bounded immediate transaction, check for the immutable request receipt before comparing the current base. An exact operation, fact identity, base, result revision and canonical payload match returns the prior receipt and the same fact ID's current row without another write. A request ID reused with different inputs conflicts. An unclaimed request can create at its unused fact ID or edit only the addressed fact and matching base. Confirming or declining a change to one fact leaves the others intact. Concurrent identical edits to the same fact with different request IDs compete on that fact's base. At most one commits, and the losing request cannot inherit the winner's receipt. Concurrent writes to different facts have independent revision checks.

| Observation | Meaning and response |
| --- | --- |
| Acknowledged commit or exact durable operation match | This confirmation committed. Use its receipt to settle the pinned intent. If a later revision is current, identify it accurately as current while reporting the settled earlier operation. |
| Definite no-write | Keep the draft and existing record. A deliberate write requires a valid current base. Preserve the request ID and payload when retrying the same intent. |
| No matching receipt while the original invocation is unsettled | Keep the result unresolved and retain the pinned draft. An available read and an unchanged base cannot alone establish that an outstanding write finished. |
| No matching receipt after positive settlement, with the base still valid | A new attempt is eligible. A deliberate retry of the same intent sends the exact same request. |
| Uncorrelated match, conflicting base or unavailable lookup | Preserve the current record and in-session draft. Identical text or source committed by another operation does not establish this save. Reopen or compare a conflicting current record before any new edit. |

A frontend deadline only changes the UI's waiting state. Retain the original invocation in session and use its eventual authoritative native completion, or an exact durable receipt, to settle the attempt. A negative check enables a retry only after positive evidence that the original invocation and any tracked duplicate dispatch have finished, with the proposed create ID still unused or the addressed fact's base revision still current. A transport failure or disappearing response carries no such evidence. Even with that evidence, recheck the expected base within the write transaction.

Typed command errors use the JSON shape `{ code, field?, settledRequestId? }`. The fixed `code` values are `validation`, `store_unavailable`, `save_not_written`, `save_outcome_unknown` and `request_conflict`. Only `validation` may include `field`, one of `requestId`, `factId`, `expectedRevision`, `kind`, `contribution` or `source`.

Only a typed native `confirm_profile_fact` error issued after its worker has completed may carry `settledRequestId`. Its value is the exact canonical request UUID from that invocation. Omit the field for pre-worker errors, uncertain worker completion, reads, and adapter-generated errors. A frontend deadline or catch fallback cannot manufacture it. Match the field to the pinned request on the original tracked invocation. Duplicate calls sharing one request ID each have their own completion. This attests settlement for that invocation. Before one deliberate retry, every tracked invocation must have finished, a definitive no-commit or authoritative negative receipt check must support non-commit, and the base must still be valid. An edited payload becomes a new intent and requires another review and a valid current base. No raw database errors, paths, fact content or source text enter logs. Closing the app discards unconfirmed in-memory entries. Cold return reads the confirmed list and each selected fact from the same OS profile.

## Verification

- Save one synthetic Project fact and source on a fresh offline OS profile through the normal desktop window without a goal or account. Quit fully and reopen offline. Verify exact fact ID, revision, content, source and confirmation.
- Add a distinct synthetic Employment fact to the profile that already holds the Project fact. Edit and reconfirm one, and review and decline an edit to either. Verify each preserves the other. Quit fully and cold-reopen offline, then verify both original IDs and their exact sources, current revisions and confirmation states. Separately verify declining a new proposal leaves both facts intact.
- Exercise two writers editing the same fact with the same base and identical content under different operation IDs. Match only the committed operation. Inject lost acknowledgment after commit, recover that exact receipt, and repeat after a subsequent edit of the same fact so its newer row is presented accurately. Duplicate dispatch must have one durable effect. Exercise concurrent independent creates with distinct operation IDs and concurrent edits to distinct facts. Both creates retain their own IDs, and each edit uses its own base. A change to another fact does not invalidate the selected fact's valid base or settle its pending operation.
- Exercise known no-write, unsettled negative lookup, settled non-commit with a valid base, stale base and unavailable storage. Check required fields, normalization limits, concurrent first initialization and rollback. Preserve corrupt and unknown profile files and distinguish unavailable from verified empty.
- Verify a real v1 goal store with at least two goal rows and their exact fields plus latest-goal navigation before and after the profile journeys. Verify access while the profile store is unavailable. Attach independent runtime and analyzer evidence to the exact reviewed candidate and built artifact.

