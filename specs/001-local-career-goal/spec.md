# Feature Specification — Save a local career goal

**Feature branch** `001-local-career-goal`
**Created** 2026-11-29
**Status** Draft for UI and independent QA review
**Scope** KAR-13 is the product behavior. KAR-12 supplies the native/renderer contract in this feature.

## User Scenarios & Testing

### User Story 1 — Save a goal from Today (Priority P1)

A person opens the desktop app normally, sees Today, and makes a career goal with a title and an optional aim. A deliberate save gives a clear local confirmation.

**Independent test** Open a fresh profile offline through the normal desktop entry. Use the keyboard to submit a blank title, then save a valid title with the aim blank. In a separate create flow save a title and a multiline aim.

1. **Given** a fresh store, **when** startup completes, **then** Today offers “Create a goal” and distinguishes an empty store from an unavailable one.
2. **Given** a blank or whitespace-only title, **when** the person selects “Save goal”, **then** title validation is visible and described to assistive technology, focus returns to the title and no save is sent.
3. **Given** a valid title, **when** the person explicitly saves with or without an aim, **then** the confirmation “Goal saved on this device” appears only after local persistence confirms a stable record identifier.

### User Story 2 — Return to the saved goal offline (Priority P1)

After quitting the desktop application completely, the person can launch it again without a connection and reopen the same goal from Today.

**Independent test** Record a synthetic saved goal’s identifier, title and aim, close the app and verify the app process ended. Reopen the same normal artifact offline under the same OS profile. Open the record from Today and compare the identifier and fields.

1. **Given** a saved goal, **when** the person starts the app again after a full offline exit, **then** Today offers “Open goal” for the latest saved goal by name and still offers a reachable create action.
2. **Given** the person opens that goal, **when** the detail loads, **then** its identifier, title and aim agree with the previously stored record. An empty aim stays absent.
3. **Given** the store cannot be read, **when** Today initializes or detail opens, **then** the interface shows an actionable local storage or record error and keeps any previously saved data intact.

### User Story 3 — Recover from an interrupted save (Priority P1)

The person can retry a failed or uncertain save without retyping the draft or creating two records for one deliberate save.

**Independent test** Exercise a definitive write failure and a lost response after commit against a disposable store. Inspect the visible state and native records before and after retry.

1. **Given** a save attempt that definitely did not write, **when** it fails, **then** both exact input values remain, the form says “Couldn’t save this goal. Your entries are still here.”, and focus goes to “Try saving again” or its equivalent. The person may edit the draft and retry.
2. **Given** the result of a save is uncertain, **when** the response is lost or ambiguous, **then** the interface communicates uncertainty and preserves the originally attempted request for reconciliation. The person can retry that same request, and the result is exactly one stored goal for the operation.
3. **Given** two separate deliberate creates, **when** they happen to use the same title, **then** their distinct identities are preserved.

### Edge Cases

- While saving, show “Saving…” and keep a single submission in flight. Rapid clicks and lost acknowledgments cannot create a second record for a single intent.
- A definitive write failure leaves the form as it was entered. While an outcome is uncertain, keep the submitted fields visible and prevent edits to that pending payload until it is reconciled. Do not silently discard it on a route change.
- Unsaved form state is needed throughout the current editing and retry flow. After full process exit, Today restores committed records. Automatic recovery of unsaved text after a crash, forced exit or deliberate discard is outside this behavior. If an acknowledgment was lost at exit, the stored goal appears on Today if it committed.
- Loading, empty, available, unavailable, saving, saved, definitive failure and uncertain outcome have distinct text states. A damaged or inaccessible store is never silently replaced.
- Aim accepts normal multiline input. Enter in Aim inserts a newline. Back restores focus to the opening Today action. Focus follows visible actions and an outcome is announced without relying on color.
- At 600 × 480 where supported, and at 200% text or a narrower equivalent, use a single vertical reading path with no horizontal scrolling and visible, reachable focus.
- The approved one-play 4.5-second entrance is decorative. During playback the next action remains visible and operative from the first usable paint. A pointer/keyboard action can dismiss decoration and carry out the intended action on the same interaction. Reduced motion selects the static end state immediately, including on a preference change to reduce during playback. Failure to decode, missing artwork or a constrained surface falls back to a usable static Today experience.

## Requirements

- **FR-001** A normal desktop launch opens Today, without account, model, internet or browser setup. The active flow needs only Today, the create editor and a saved-goal detail.
- **FR-002** The editor shows “Goal title”, “Aim (optional)”, “Save goal” and “Back to Today”. Opening it focuses title. Invalid title is explained inline and focus returns to the first invalid field.
- **FR-003** A title must be nonblank after documented whitespace normalization. The aim is optional, and a blank aim stores as absent. Provide the same validation semantics in the editor and the native contract.
- **FR-004** Persistence is explicit, local to the current OS account and authoritative. Confirmation means the record is committed with a stable identifier.
- **FR-005** Today reopens the most recently saved goal after full process exit without a connection, with the same ID and fields. This slice treats recency as navigation, with no implicit active-goal change.
- **FR-006** A definitive write error preserves exact draft input and permits editing and a safe retry. An uncertain result keeps the exact pending request and permits safe reconciliation. Each intent stores at most one record.
- **FR-007** Provide keyboard access, visible focus, descriptive fields and accessible status across normal, validation and retry routes. Apply the narrow-layout, entry and reduced-motion requirements above.
- **FR-008** Store and process goal content on the device. The renderer must not use persistent web storage for goal text. Send no goal data or logs containing goal text to external services.
- **FR-009** Keep genuine load/unavailable states visible and retryable where appropriate. Neither read failure nor migration failure may erase data or masquerade as an empty store.

### Key Entities

- **Career goal** Stable identifier, title, optional aim and saved time. A successful create makes one stored record.
- **Editor draft** Exact in-memory input values plus any pending save identity. A draft is distinct from a stored goal.
- **Save outcome** Confirmed stored record, rejected input, definitive no-write, or cannot yet confirm. Each outcome supports only the actions it can justify.

## Success Criteria

- **SC-001** A fresh normal desktop launch can save title-only and title-plus-aim records offline, and rejected blank title causes no mutation.
- **SC-002** Both create results survive a normal full exit and offline relaunch. The actual IDs and saved fields match captured synthetic results.
- **SC-003** Actual controlled write failure preserves both fields and gives one record after retry. Independently exercise post-commit lost acknowledgment and same-request replay with exactly one row. A second deliberated create gets a different ID.
- **SC-004** On a measured platform, keyboard, focus, status, narrow layout and reduced motion behave as specified, including one foreground action before a normally animated entrance completes.
- **SC-005** Independent QA binds evidence to the actual app artifact, commit and OS. Both lead reviews, exact CodeQL and SonarQube dispositions, test outcomes, actual coverage and platform gaps are linked in the PR.

## Scope

Today follows direction A. Opportunity evidence direction B is reserved for opportunity review. This slice has no employer contact, browser transfer, model calls, scheduling, user accounts, remote synchronization or separate goal-management features. Windows, macOS and Linux are targets. An OS receives a verified claim only with evidence from a normal app launch on that OS.
