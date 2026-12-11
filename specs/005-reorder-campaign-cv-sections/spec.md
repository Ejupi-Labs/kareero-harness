# Feature Specification — Reorder and resume a campaign CV draft

**Branch** `reorder-campaign-cv-sections` | **Created** 2026-12-11 | **Status** Draft for independent review
**Scope** [Campaign CV ordering issue](https://github.com/Ejupi-Labs/kareero-harness/issues/38) · [Application materials parent](https://github.com/Ejupi-Labs/kareero-harness/issues/33)

A person can take over an existing reviewed campaign CV, change the order of its sourced sections, save a revision and reopen that same draft from either campaign document entry point. The order and its confirmed sources stay attached to the exact opportunity and retained DOCX.

## User Scenarios & Testing

### User Story 1 — Reorder and reopen the same draft (P1)

From **Campaign shortlist → Prepare application** or **Agent session → Review campaign documents**, a person chooses a retained CV review and selects **Take over editing**. They move complete sourced sections with the keyboard, save the order and return through the other route after restarting Kareero.

**Independent test.** Prepare one eligible synthetic adopted vacancy with two distinct confirmed fact sections, one multiline, an optional retained narrative, and a separate saved letter. Move a section in each direction and save a changed order. Use the existing explicit file-save action for the current export. Close normally and relaunch in the same profile. From the other route use **Open saved CV draft**. Match the displayed revision, author, saved time, scope and source revisions to the retained review and compare the saved DOCX's ordered paragraphs, version ID, byte count and SHA-256. Repeat with the routes reversed.

1. Given a valid retained CV review, opening through either route displays the exact goal, opportunity, author, revision, saved time and each section's confirmed source and revision.
2. Given a movable section, **Move up** and **Move down** operate through the keyboard, identify the section in their accessible names and report the new position. Focus remains on the same direction control when it is still usable, or moves to the heading of that section at a boundary.
3. Given an unsaved move, **Undo move** restores its previous position and focus. Returning to the saved order clears the pending change. Given a confirmed save, **Restore previous order** appends a successor under the current revision and evidence checks.
4. Given a changed order, save reports **Saving** and then **Saved revision N** after acknowledgement. The original CV version, letter, packet and approvals retain their exact prior bindings. Opening or editing the draft grants no authority for model use, packet changes or delivery.

### User Story 2 — Resolve a competing or uncertain save (P2)

Two editors start from the same revision. Each submits a different valid order. One wins the append. The other can compare its pending order with the current saved order and decide whether to reapply it. A person who loses the save reply can check the original operation after a restart.

**Independent test.** Use at least three distinguishable fact groups, one multiline, so two processes can admit different changed orders from the same parent. Hold one writer at a live materials rollback journal. Passive Check stays unavailable until the writer settles. After commit, observe the losing request's stale-parent comparison and explicitly reapply against the winner. In the rollback control, the originally admitted request can continue with the same identity when Check confirms it is still eligible. Separately withhold the reply after admission and before append, restart from the other editor route, Check and use the keyboard to **Continue this save**. Repeat in reverse. For both lost stage and lost commit replies, change the publication or selection and recover the original order or receipt from the exact retained review in goal history. Exercise unchanged settlement, matching replay and changed-payload refusal after restart.

1. A competing write shows **Current saved order** and **Your unsaved order**. The second order stays available and any reapply uses a new explicit save against the current revision.
2. An unconfirmed write offers **Check this save** for the original request, including after cold return. Check leaves focus on its trigger and makes zero writes. In an eligible editor, a positively observed pending request offers **Continue this save** as a separate keyboard action. Pressing it continues the original request once. An unavailable or unobserved Check offers Check again, retains the intended order and exposes no continuation. A late reply stays attached to its originating draft and request.
3. If current evidence becomes ineligible, **Document review history → Recover CV save** on the exact retained root or revision still reaches the original pending order or receipt. The history view offers passive Check. A changed fact or publication source requires current review before mutation. Historical review and file reads retain their exact prior bindings.
4. An admitted current request with the already saved order settles as **Order unchanged**. Check and an exact replay recover that original result after restart, even after a later revision. A fresh request with a stale parent receives the conflict before unchanged-order handling.

### User Story 3 — Preserve earlier documents through upgrade and isolation (P3)

A person can open their earlier campaign material history after upgrading, then explicitly choose a review to start an editable draft if its scope and evidence still qualify. They can keep separate drafts for same-title postings and another goal.

**Independent test.** Start from a database with legacy reviewed, saved and pending material records. Record payload and byte digests, exercise interrupted upgrade and successful retry, then reopen the same records. Start drafts for two same-title vacancies in one goal and a vacancy in another goal. Attempt wrong-scope reads, writes and check requests. Exercise the documented compatible recovery route with the upgraded data intact.

### Edge Cases

- A single source section has both directions unavailable. A section made from a multiline fact moves as one group. The title and optional narrative stay in place.
- A reordered export becomes stale before its explicit file Save, or takeover links a previously presented legacy CV as the root. The durable file claim rereads draft membership and current revision. If the file claim commits first, its frozen import or receipt stays historical. If reorder or takeover commits first, the obsolete or unbound claim refuses without starting new custody work. A restored order uses a fresh material operation even when its bytes match an earlier version.
- A newer adopted selection or official publication wins after initial validation. A new append or file claim refuses against stale evidence. A valid file claim that has already committed can settle through its original binding.
- A fact is changed or removed, a selected narrative no longer verifies, or the current eligibility, publication or selection changes. Preserve historical reads and require current evidence for a new mutation.
- An absent operation, unavailable store and a recorded refusal yield distinguishable states. App exit, a late reply or a stale response from another scope must preserve the newer active view.

## Requirements

### Functional Requirements

- **FR-001 — Shared draft.** Both person-operated entry routes resolve one active editable sequence for the exact saved goal and campaign or retained Panta context, eligible assessment, official publication observation and selected revision. An explicit selected retained CV review establishes the draft root after native eligibility and source checks. Recover the exact active revision independently of review history order. Show goal, opportunity, author, revision, saved time and source bindings.
- **FR-002 — Order and keyboard.** Move one intact fact section across one neighbor, preserving all confirmed wording, paragraph order within the section and fact ID and revision. Keep the title and optional narrative positions and the separate letter. Provide named direction controls, expose unavailable directions, keep the focus destination and politely announce the new position. Support local **Undo move** with focus restoration and clear the dirty state when the saved order is restored.
- **FR-003 — Atomic revision save.** Hold the exact current eligible scope, adopted selection and publication through the native append, with facts and any narrative revalidated. Validate the admitted request UUID and payload digest. Exact settled replay returns its original result before current-evidence and stale-parent checks. A different payload under the same ID is refused. For a fresh request, compare the parent material operation and digest before considering unchanged order. An admitted current unchanged order durably records an unchanged result with the exact existing revision and no new review, revision or file. A changed order atomically appends the successor, exact DOCX bytes, order, head and receipt. A confirmed **Restore previous order** appends a fresh material operation and obeys the same rules.
- **FR-004 — Conflict and recovery.** Keep current and intended orders for comparison and require an explicit reapply against a newer parent. Persist the exact request and pending order before attempting the append. Both editor routes reopen a recorded admission. After eligibility loss, **Recover CV save** from the exact retained root or revision in goal history reaches the same operation through retained ownership. **Check this save** only reads the exact request and returns pending, committed, unchanged, unobserved, unavailable or refused. Offer keyboard-accessible **Continue this save** separately, only for a positively observed pending request still eligible against its expected parent. Use the same ID and order once per activation and run the native current checks again. Preserve focus and announce progress and results. An unavailable or unobserved Check keeps the intended order and offers Check again. Keep late responses in their original scope.
- **FR-005 — Explicit file custody.** Bind current-draft presentation and file Save to exact retained scope, draft, revision and material operation and digest. At the durable marker, hold current selection and publication and reread membership and revision in the same transaction. If takeover binds a previously presented legacy review before its generic claim, refuse that unbound claim. An earlier valid legacy or draft claim retains its historical frozen bytes and exact receipt. A stale claim writes no marker or file. File custody verifies the claimed review operation and digest, native file version, byte count and SHA-256, including when a restored order creates bytes identical to an ancestor. Preserve prior versions, letters, packet and approval identities.
- **FR-006 — Transactional upgrade and recovery.** Upgrade existing materials data on a native write within a transaction. Preserve old reviewed, pending and saved rows, payloads, digests and readback behavior. A passive read leaves the existing schema unchanged. A caught pre-commit failure rolls back to the readable pre-upgrade data. An interruption that blocks normal opening preserves the store and recovery files for compatible recovery. Preserve the upgraded store when using a compatible build. The prior executable's strict schema validation refuses the upgraded schema. A legacy review becomes a root only after explicit selection and revalidation.
- **FR-007 — Authority and scope.** Native operations enforce exact retained goal, opportunity, draft and request scope before exposing the current head, pending order or order receipt. Existing history list and exact legacy replay and Check retain authorized immutable material reviews and correlated historical file receipts. These paths expose no live draft or pending state. Draft edits, order saves, checks and cold reopen produce zero model calls, packet or approval changes, and external sends. Explicit file-save authority applies only to the exact bound reviewed document.

### Key Entities

- **Draft scope** — Saved goal, campaign or retained Panta context, assessment, exact official publication observation and selection revision.
- **Draft revision** — Opaque draft identity, retained root and parent review, ordered sourced fact groups, revision number, local author and saved time.
- **Save operation** — Original request ID, exact expected parent, requested order digest, scoped recovery data and recorded outcome.
- **Retained CV export** — Exact material review and DOCX bytes, with a separate native file version and receipt after an explicit file save.

## Success Criteria

### Measurable Outcomes

- **SC-001** Both entry routes reach the same native draft. From each, the installed keyboard scenario moves both directions, exercises list ends and undo, saves and cold-reopens the expected revision from the other route. Record action names, focus, polite updates and intact multiline attribution.
- **SC-002** In a two-process writer race, demonstrate temporary unavailability with a live journal, one successor, exact-request recovery and a distinct stale comparison. Across both cold editor routes, demonstrate zero-write Check, keyboard focus and status for Continue on eligible pending admission, one original-ID continuation and no Continue for unavailable or unobserved results. Recover pending and settled receipts from scoped history after eligibility loss. Verify unchanged settlement and exact replay with no new review, revision or file, and distinct request mismatch.
- **SC-003** Compare exact DOCX paragraph order, digest and origin. Exercise the reorder and takeover file-claim races and both write boundaries with competing adopted selection. Preserve prior CV, letter, packet and consent identities. Confirm exact legacy historical reads and no cross-opportunity draft disclosure. The controlled run observes zero model calls and external sends.
- **SC-004** A transactional upgrade and an interrupted-upgrade control preserve earlier rows, payloads, exact bytes and receipts. Verify SQLite rollback on an owned, verified offline copy of the database and journal or record the recovery hold at the last proven stage. Verify explicit legacy root selection and nondestructive refusal by the old executable.

## Assumptions

The bounded edit changes fact-section order. Existing verified eligibility and native campaign material custody are prerequisites. Scored page rendering, pagination and clipping belong to [retained CV rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37). Autonomous editing and controlled application delivery have their own acceptance. See the [implementation plan](plan.md) and [verification scenarios](quickstart.md).
