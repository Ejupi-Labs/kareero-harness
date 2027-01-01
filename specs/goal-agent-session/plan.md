# Goal agent session implementation

## Native runtime

Add a local SQLite store with a versioned schema and atomic request, session and attempt records. Bind to the existing goal ID and retain external references to the original goal, vacancy, assessment and packet stores. Use native typed steps, explicit review and outcome states, and a durable claim before a connector is invoked. Derive the plan from persisted evidence, decisions and receipts. Perform local storage work off the renderer event loop. Guard concurrent mutations with transactions and compare the expected revision inside the write.

Reuse vacancy discovery, assessment evidence, the reviewed packet and confirmed profile facts. Keep transport credential handling in the connector implementation. Pass values to a connector only after their approved operation has been joined to the current session and exact account. Represent outcomes with closed statuses. Record no credentials, token content or raw transport error in the session.

## Ordered work

1. Version the specification and command contracts. Align the renderer and native connector interfaces before registering commands.
2. Build the per-goal store, native read model, revision checks and replay handling. Exercise reload, cross-goal isolation and concurrent mutation.
3. Implement local search, assessment and packet progress. Bind external research to its reviewed request and receipts. Revalidate posting, packet and confirmed fact revisions at the send boundary.
4. Implement exact review and mandate, durable dispatch claim, cross-session duplicate detection and reconciliation. Integrate the connector with synthetic mail verification and explicit follow-up. Add single-gesture execution and its bounded expiring batch to the same claim path.
5. Add persistent conversational turns with bounded typed tool proposals and results, a native dispatch allowlist, stop/resume and connection-bound model calls. Test synthetic provider failures, refusal and checkpoint recovery.
6. Bind the commands to the bundled main renderer, integrate the normal UI and connector paths, and verify combined acceptance on an identifiable build. Review the outgoing history and payloads before opening the pull request.
7. Replay a synthetic local response at the native loopback boundary, constrain the model reply with the tool schema, and verify that the native parser refuses conflicting or malformed proposals. Expose a distinct persisted response failure. Exercise a real tool round and reopen the same turn on an identifiable desktop build.
8. Reserve the remaining final round for a reply grounded in recorded tool outcomes when the model repeats completed work or reaches its last call. Test the permitted final answer and refusal of further tool proposals, then use an independent desktop run to measure final completion and recovery.
9. Add a reviewed saved-vacancy search to the ordinary turn command and renderer. Commit one scoped local search and its result before reply-only generation on the reviewed model. Verify known and empty matches, refusal without a model call, replay, and cold recovery. Keep free conversation and offline search available through their existing entries.

## Plan for finding and inspecting manually entered listings

This follow-up extends the current Tauri 2 desktop and Rust native runtime, backed by the existing local SQLite stores and TypeScript renderer. Use project lockfiles and the Node and Rust versions in [Checks](../../.github/workflows/check.yml). The installed Harness run needs a supported interactive desktop and a disposable profile. The existing browser receipt can be used as input without changing the Extension.

### Constitution check

| Principle | Application |
| --- | --- |
| One verified behavior | Add discovery and read-only inspection to the current goal workspace. Map the slice to observable scenarios and ordered tasks. |
| Local ownership and explicit authority | Native code enforces the goal link. Inspection is offline, has no external effect, and does not change application authority. |
| Evidence-bound platform claims | Record the source revision, installed artifact identity and measured platform. Keep renderer, native, installed and paired-browser evidence attributable to the tests that produced it. |
| Independent acceptance | Review the exact spec before implementation. Apply combined-change review and independent QA to the identifiable delivery candidate. Product Design verifies the installed interaction. |
| Purposeful naming | Use names that identify the manual listing, scoped read, result action and observable behavior. Keep tracking IDs in specification and issue prose. |

### Design and sequence

1. Extend the existing shared search in `src-tauri/src/goal_agent/tools.rs`. Read the goal's linked records through `src-tauri/src/manual_listings.rs`, with the existing file checks and read-only storage access. Merge manual summaries with provider and Browser Inbox summaries before applying the existing predicate, ordering and bound. Use the same path for the native desktop action and both agent searches. Preserve old records, summary fields and v1 Browser receipts without migration. This work covers FR-001, FR-002 and the search branches of FR-004 and FR-006.
2. Register the scoped native manual detail read and permission beside existing manual commands. Keep the bare-ID read for intake recovery. Separate plan discovery from readiness for assessment and materials. Use the existing native function boundaries to refuse manual selection, assessment or preparation and keep packet and delivery checks in force. This work covers FR-004, FR-005 and FR-006.
3. Use the existing agent session result list and manual evidence presentation. Preserve result identity, query, selected vacancy and packet. Keep the manual result separate from the selected eligible vacancy, and keep the result count independent of any selected vacancy displayed outside the current matches. Scope detail responses to the active goal and requested row. Add the user-visible focus and recovery states before candidate verification. This work covers FR-003, FR-005, FR-007 and FR-008.
4. Run the linked [candidate verification](quickstart.md) and check every success criterion. Use the existing goal-agent, manual-listing and listing-review native suites and the ordinary mounted renderer. Observe real process restart and the installed interaction with accessibility features enabled. A clean build or an old desktop replay does not substitute for the installed candidate run. This work covers SC-001 through SC-004.

### Design artifacts

- [Resolved design decisions](research.md)
- [Data model and ownership](data-model.md)
- [Native command and model contract](contracts/native-session.md#manually-entered-listings)
- [Candidate verification](quickstart.md)

## Test the history a competing application can actually observe

The simultaneous test assumed the second writer had already observed a committed row. On Windows ARM64 it could instead encounter an unavailable store. Ordinary history admission checks for unresolved recovery files before opening SQLite, including a rollback journal created by a real active writer. Both cases must refuse a second reservation, and only a committed, readable record establishes a duplicate.

Keep the production admission rules, public errors and existing recovery-file checks unchanged. Exercise the native paths through the existing history transaction and portal claim. Use synchronization inside the actual write transaction to establish the unresolved window. Observe an active journal and establish absence after settlement. Check the exact winning row, then test the losing request again without contacting a transport. Use deterministic commit and rollback controls in addition to the unforced simultaneous case. Restrict changes to verification under the existing history tests.

## Replies reported by the person

Extend the saved goal's existing **Applications** entry and local session mutation. Preserve the document choices from the email composition workflow and the separate follow-up note. Build a reusable application-scoped response form and history with an explicit request identity. Use the existing revision, request replay and storage admission rules. Keep the new history in a separately verified additive table so routine older session writes cannot discard it. No permissions, account access or background action are needed. The [command and persistence contract](contracts/record-employer-replies.md) defines the migration and the distinction between unconfirmed, unavailable and empty.

Verify the native history, typed renderer boundary and mounted journey independently. Exercise an accepted older application behind a newer draft, a changed session, a lost return and cold reopen. Review the compact and wide desktop at normal and increased text size, including a person using the Agent surface directly. Mail delivery, account authorization, the portal and prior-report history retain their own owners.

## Plan for returning to accepted applications from a saved Browser listing

1. Bind the approved #109 employer reply implementation and reviewed personal Browser search/packet integration before working on this entry. Obtain independent specification approval for the [history return contract](contracts/return-to-accepted-application-from-search.md).
2. Add failing mounted controls using the existing linked Browser and actual accepted application/reply fixtures. Reuse the current validated session and the existing acceptance identity helper to derive the exact matching records. Do not add a native read, storage table or an alternative reporting controller.
3. Add a local labelled history entry to the verified Browser inspection. Use the existing application card and stable acceptance identity to focus its heading, and an in-memory return target scoped to the current inspection. Keep the application and reply controllers in the mounted session and preserve later edits, pending operations and current focus. Use the existing local read, source recheck and safe fallback paths.
4. Exercise the combined [acceptance comparison](quickstart.md#return-to-accepted-applications-from-a-saved-browser-listing), the existing saved search, document continuation, ordinary Applications and native reply/receipt guards. Independently review the exact assembled candidate, mounted and actual installed interaction. Keep platform, visual, speech and controlled-source evidence separate.

## End an interrupted save of the history at start

The admission rule is unchanged: a running Kareero refuses the history while `goal-agent.sqlite3` has a journal, WAL or shared-memory file. One step at process start removes a journal that a stopped save left, for the [start-again requirement](spec.md#start-again-after-an-interrupted-save).

The step runs in the desktop after the data folder is prepared and before the scheduler and the window, in `kareero-cli` before any command, and in the installed campaign worker before its scheduler. It holds the same history admission as every other open, then uses the shared stopped-save check: the journal header is SQLite's synced or never-synced form, the database header carries this application ID in rollback-journal mode, and SQLite rolls back under its own writer lock. A synced journal must also have the store's page size, and where it kept the first page, the store must hold that page's change counter or the next one. A synced journal which records no pages was left by a first save, so the store beside it must have a change counter of one. An empty history beside a journal which records pages is refused, whether that journal was synced or not. This refuses the journal of a later copy of the store. It cannot tell apart two copies whose counters happen to match. A lock held by another process, or any unproved file, leaves everything as it was. A history left empty by a stopped first save receives the version 1 schema, as its next save would give it.

[Finish a stopped first save](../finish-a-stopped-first-save/spec.md) requires that this step be extended to every ordinary store through one function, which keeps this history's own recovery and second commit unchanged, and that the desktop also end leftovers of the protected stores and the Panta request history before the scheduler starts. Neither is built yet: see [tasks](../finish-a-stopped-first-save/tasks.md).

Rolling back must not forget a send. Every delivery path commits its claim before it contacts a provider, but a commit ends by removing the journal, and that removal is not on disk everywhere when the commit returns. `synchronous=EXTRA` syncs the folder on Linux. SQLite ignores the request on Windows, and a plain sync on macOS can stay in the disk's cache. After each ordinary history commit, the same connection therefore makes a second commit which changes nothing. Its journal is synced under the same name before it starts writing, so a power cut can leave only that journal or none, and rolling it back restores the state with the claim. `fullfsync=ON` makes the macOS syncs reach the disk. If the second commit fails, the save reports an unknown outcome and no provider is contacted: the application stays claimed and unconfirmed.

The mail claims which use the guarded Linux writer (a finite list and a finite recurring approval) need no second commit: that writer syncs the folder after removing its journal.

Verify with real killed processes that hold the public save at a chosen SQLite sync, with a transport that records its calls in a file, and with a file layer which puts back every journal removal that no later sync of that journal made durable. The last models the power cut. It was not observed on Windows or macOS hardware.
