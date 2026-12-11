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

**Independent test.** Use at least three distinguishable fact groups, one multiline, so two writers can submit different changed orders from the same parent. Synchronize their writes with a controlled barrier. Confirm one successor, then explicitly reapply a valid pending order against that successor. Withhold another successful acknowledgement after commit, close the app and recover the original operation and receipt in a new process. Prove a matching replay returns the same receipt and a changed request under the same ID returns the distinct refusal. Exercise a passive check when the outcome is unavailable or unobserved, with the original pending order intact.

1. A competing write shows **Current saved order** and **Your unsaved order**. The second order stays available and any reapply uses a new explicit save against the current revision.
2. An unconfirmed write offers **Check this save** for the original request, including after cold return. An unresolved check leaves the pending order available and produces zero writes. A late reply stays attached to its originating draft and request.
3. Given a changed fact or publication source, a new mutation requires current review. Historical review and document reads remain available from their existing bindings. The check of a committed earlier operation still returns its original outcome.

### User Story 3 — Preserve earlier documents through upgrade and isolation (P3)

A person can open their earlier campaign material history after upgrading, then explicitly choose a review to start an editable draft if its scope and evidence still qualify. They can keep separate drafts for same-title postings and another goal.

**Independent test.** Start from a database with legacy reviewed, saved and pending material records. Record payload and byte digests, exercise interrupted upgrade and successful retry, then reopen the same records. Start drafts for two same-title vacancies in one goal and a vacancy in another goal. Attempt wrong-scope reads, writes and check requests. Exercise the documented compatible recovery route with the upgraded data intact.

### Edge Cases

- A single source section has both directions unavailable. A section made from a multiline fact moves as one group. The title and optional narrative stay in place.
- A reordered export becomes stale before its explicit file Save. The current-draft Save refuses that revision before starting new custody work. An already observed historical receipt remains available through the exact operation.
- A fact is changed or removed, a selected narrative no longer verifies, or the current eligibility, publication or selection changes. Preserve historical reads and require current evidence for a new mutation.
- An absent operation, unavailable store and a recorded refusal yield distinguishable states. App exit, a late reply or a stale response from another scope must preserve the newer active view.

## Requirements

### Functional Requirements

- **FR-001 — Shared draft.** Both person-operated entry routes resolve one active editable sequence for the exact saved goal and campaign or retained Panta context, eligible assessment, official publication observation and selected revision. An explicit selected retained CV review establishes the draft root after native eligibility and source checks. Recover the exact active revision independently of review history order. Show goal, opportunity, author, revision, saved time and source bindings.
- **FR-002 — Order and keyboard.** Move one intact fact section across one neighbor, preserving all confirmed wording, paragraph order within the section and fact ID and revision. Keep the title and optional narrative positions and the separate letter. Provide named direction controls, expose unavailable directions, keep the focus destination and politely announce the new position. Support local **Undo move** with focus restoration and clear the dirty state when the saved order is restored.
- **FR-003 — Atomic revision save.** Revalidate eligibility, current selection, facts and any narrative. Compare the expected parent material operation and review digest, then atomically append a successor review, retained DOCX bytes, order and receipt. Use a request UUID and payload digest. Exact replay returns the original receipt before the stale-parent check. Payload mismatch and stale parent have distinct outcomes. A save of the unchanged order adds no revision. Preserve prior records. **Restore previous order** makes a new successor subject to the same current checks.
- **FR-004 — Conflict and recovery.** Keep both conflict orders for comparison and allow explicit reapplication against the current parent after source validation. Persist the original request identity and pending order before attempting the revision append. A recorded admission is recoverable after interruption. **Check this save** passively reads that exact request within the retained scope and reports pending, committed, unobserved, unavailable or refused outcomes. Keep unresolved state and preserve the original draft binding for late responses.
- **FR-005 — Explicit file custody.** Native review bytes belong to the exact successor. The existing explicit file Save with current-draft intent checks that revision at its durable Save claim and imports the verified retained bytes through native document custody. Bind draft revision, review operation and digest, resulting file-version ID, byte count and SHA-256. Keep historical versions, letter, packet and approval identities readable through their original bindings.
- **FR-006 — Transactional upgrade and recovery.** Upgrade existing materials data on a native write within a transaction. Preserve old reviewed, pending and saved rows, payloads, digests and readback behavior. A passive read leaves the existing schema unchanged. A caught pre-commit failure rolls back to the readable pre-upgrade data. An interruption that blocks normal opening preserves the store and recovery files for compatible recovery. Preserve the upgraded store when using a compatible build. The prior executable's strict schema validation refuses the upgraded schema. A legacy review becomes a root only after explicit selection and revalidation.
- **FR-007 — Authority and scope.** Native operations enforce the complete goal and opportunity scope before disclosure or mutation. Draft edits, order saves, checks and cold reopen produce zero model calls, packet or approval changes, and external sends. The existing explicit file-save authority applies only to the scoped exact reviewed document.

### Key Entities

- **Draft scope** — Saved goal, campaign or retained Panta context, assessment, exact official publication observation and selection revision.
- **Draft revision** — Opaque draft identity, retained root and parent review, ordered sourced fact groups, revision number, local author and saved time.
- **Save operation** — Original request ID, exact expected parent, requested order digest, scoped recovery data and recorded outcome.
- **Retained CV export** — Exact material review and DOCX bytes, with a separate native file version and receipt after an explicit file save.

## Success Criteria

### Measurable Outcomes

- **SC-001** Both entry routes reach the same native draft. From each, the installed keyboard scenario moves both directions, exercises list ends and undo, saves and cold-reopens the expected revision from the other route. Record action names, focus, polite updates and intact multiline attribution.
- **SC-002** In a two-writer race, exactly one successor is appended from the shared parent. A mismatched replay and a stale parent are distinct. A lost acknowledgement and cold Check recover the same receipt with zero duplicate writes. Stale source, fact and wrong-scope controls disclose or change no other draft.
- **SC-003** Compare the prior and successor review and document digests. The exact newly saved DOCX has the approved paragraph order. Prior CV, letter, packet and consent identities and bytes are preserved. The controlled run observes zero model calls and external sends.
- **SC-004** A transactional upgrade and an interrupted upgrade control preserve earlier native rows and their digests. Prove compatible recovery and explicit legacy root selection. The old executable refuses the upgraded store without altering it.

## Assumptions

The bounded edit changes fact-section order. Existing verified eligibility and native campaign material custody are prerequisites. Scored page rendering, pagination and clipping belong to [retained CV rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37). Autonomous editing and controlled application delivery have their own acceptance. See the [implementation plan](plan.md) and [verification scenarios](quickstart.md).
