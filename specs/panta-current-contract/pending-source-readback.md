# Explicitly keep a source to verify

## Problem

The current reviewed Panta response and its unresolved source rows exist only in the running session. After closing the app, the local request ledger can establish that an attempt occurred, but it cannot reconstruct the rows, the source links, or the continuation cursor. Do not recover, infer, or replay an earlier response.

## User action and local record

While a decodable unresolved row is still available, the person may explicitly choose **Keep source to verify**. This action is separate from saving a matching vacancy. It copies a bounded snapshot of the exact goal, read identity, listing identity, observed source metadata, valid inert HTTPS links, closed unresolved reasons and observation time to private local storage. It does not open a browser, call a provider, mark a source verified, evaluate suitability, create an application or authorize sending. A missing or unusable link remains labeled as such. A row with no safe identity is not eligible for this action.

On reopening the same goal, a separate **Sources to verify** list displays the stored snapshot and its observation time. An explicit open action resolves the selected source from that saved record and validates the link again; the renderer cannot replace its URL. The label must communicate that the provider reported the reference and the source has not been verified. A person may remove a saved source. A removed record cannot be opened through a stale identifier. No source becomes a saved vacancy, application target, or authorized contact merely because it was retained.

Use a private bounded store, with atomic write, readback validation, goal isolation and idempotent retry for a lost save response. Reject malformed, substituted, stale, cross-goal, over-limit, or corrupted records. No link, title, source identifier, or goal data goes to logs. Existing matched-vacancy records and assessments retain their behavior. Tests use synthetic data only.

Each retained snapshot has a separate SHA-256 digest of its exact serialized bytes. Readback checks this digest and validates all displayed source URLs against their corresponding keys before exposing the snapshot. This detects accidental corruption or alteration of the record alone; it does not authenticate a database when both record and digest can be changed. Limit record bytes at the SQLite boundary before materializing them, and validate rows one at a time before adding them to a bounded list.

Each explicit Keep uses a fresh operation ID and yields a distinct pending ID bound to the goal, exact source read, listing and operation. An operation ID cannot be rebound to another tuple. Removal replaces the snapshot and digest with a durable tombstone; it never exposes or restores the removed snapshot. A replay of that same operation is refused even after a restart. A new deliberate Keep of a still-available row uses a new operation ID and creates a new pending ID without a provider read; tombstones count towards the finite per-goal limit and are not silently purged. If a keep response was lost but the snapshot remains present, the same exact operation may read back its committed outcome after session eviction or restart; it must not create anything without the original recent read, and a tombstone always wins over a delayed keep.

At most one record for the same goal/read/listing is active. A concurrent new operation while that tuple is already active settles as already kept and is durably fenced: replaying that rejected operation cannot become a keep after removal. A further deliberate Keep after confirmed removal must use a different operation ID. Count these settled operation markers against the same finite limit.

Concurrent first Keeps against an absent store must also reach this same durable arbitration. A read encountering the brief interval between file creation and schema initialization may wait within a bounded local limit, but must not initialize a store on its own or treat an uninitialized, invalid, or unsupported database as a verified empty store. An interrupted or stalled initialization remains a storage failure; no snapshot or rejection is invented. Preserve the existing schema, private-file checks and SQLite transaction boundaries.

If the person replays a removed operation, show that it was removed; do not describe the local refusal as a provider failure or initiate another read. The renderer retains the operation ID while the outcome is uncertain; a new ID follows a separate deliberate Keep after confirmed removal.

## Acceptance

* A row can be kept and reopened by the same goal in a fresh process without network I/O; no ordinary saved vacancy appears.
* Two goal IDs, altered source keys, deleted rows, unsafe URLs and malformed stored data cannot open a different source.
* An interrupted or repeated identical keep cannot create duplicates; a storage failure is reported rather than silently claiming persistence.
* Cold replay reads back a committed keep and never revives a removed one, including an overlapping keep; a valid-looking changed snapshot or inconsistent source link/key is rejected. Oversized records are refused before allocation.
* Keeping and reopening never make a row eligible, and do not call the provider, send email, or create a delivery.
* Prior searches whose rows were not retained stay unavailable; the current session-only path continues to work independently.

Verification proceeds in order: synthetic snapshot and link/key alteration; oversized input before owned allocation and bounded per-row iteration; keep/remove/replay including a delayed keep; cold-process readback of a committed keep and refusal of a tombstone; renderer copy and closed error; then ordinary integration and packaging checks. No test calls the provider or reads the operative profile.

For concurrent first use, first reproduce competing requests against an absent database and record their closed outcomes. Exercise a reader while a creator has made the file but not initialized its schema, then release the creator and verify exactly one saved operation and one durable rejection, including cold replay. Separately verify that a stalled empty file and a nonempty invalid or unsupported store fail closed without being rewritten. Run the existing store and service regressions after the fix.
