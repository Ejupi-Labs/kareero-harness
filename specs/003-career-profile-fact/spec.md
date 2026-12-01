# Feature Specification: Save a Career Profile Fact with Its Source

**Feature Branch**: `003-career-profile-fact`
**Created**: 2026-12-01
**Status**: Draft
**Input**: KAR-22, Save a career profile fact with its source. Give someone without a target role a local way to save and revisit real career evidence.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Save a project before choosing a role (Priority: P1)

Inez has coursework she can describe and no target role. Offline, she opens Career profile from Today, adds a project fact, and enters where it came from. She reviews the exact fact and source and chooses to confirm and save. After a normal quit and restart, she finds the same confirmed record in Career profile.

**Why this priority**: One reusable fact gives Inez a useful first step before she decides on a role.

**Independent Test**: Launch the normal desktop app offline in a fresh local profile. Save one synthetic project fact and source through the visible UI, end the app process, and reopen offline in the same profile.

**Acceptance Scenarios**:

1. **Given** a fresh offline app with no role or goal, **When** Inez opens Career profile from Today, **Then** she can start a Project fact without supplying either and sees how to add a source.
2. **Given** the fact “Built a map of campus recycling sites for a team assignment” and the source “Environmental science course · team project report,” **When** she reviews them, **Then** the app shows the entered type, fact and source before she chooses to save.
3. **Given** the review matches what Inez intends, **When** she chooses **Confirm and save** and local storage confirms the write, **Then** she sees the fact and source together, the state **Confirmed by you**, and that it was saved on this device.
4. **Given** that confirmed record, **When** she quits completely, restarts offline in the same local profile, and opens Career profile, **Then** she can find the same project, source and confirmation, with no role or goal created by this flow.

### User Story 2 - Review, edit and decline an employment fact (Priority: P2)

Sam wants to keep an employment fact and its source. He corrects a detail during review. Later he can start another edit, review the result, decide whether to confirm it, or decline the change and return to what he previously saved.

**Why this priority**: The same evidence behavior supports a career changer and keeps an edited statement distinct from one already confirmed.

**Independent Test**: On a separate local profile, save a synthetic Employment fact with a source, verify it, and exercise declined and confirmed edits. Restart and inspect the resulting record and an existing goal.

**Acceptance Scenarios**:

1. **Given** an Employment draft “Trained new colleagues on help-desk triage” and source “Support team onboarding notes,” **When** Sam chooses **Edit** from review, **Then** his entries return in the editor and no career fact has been saved by reviewing or editing.
2. **Given** an unsaved review, **When** Sam chooses **Decline to save**, **Then** he returns to Career profile, and the declined candidate remains absent after reopening.
3. **Given** a previously confirmed employment record, **When** Sam edits its fact or source and chooses **Decline changes** at review, **Then** the existing confirmed text and source remain available without alteration.
4. **Given** an edit to that same record, **When** Sam reviews the exact revised entry, confirms it, and the write succeeds, **Then** the same record reflects the revision with his confirmation and appears once after restarting. Saved goals remain usable.
5. **Given** a confirmed Project in one profile, **When** the person chooses **Add a fact**, confirms a separate Employment fact, and edits or declines an edit of one, **Then** both facts retain their own IDs, sources and confirmation state. Only the fact deliberately reconfirmed can change. Both appear after a normal offline restart.

### User Story 3 - Review a proposed fact with clear provenance (Priority: P3)

A reviewer supplies a synthetic project proposal through the same review path used for manually entered facts. The person can tell that the proposal came from a test fixture and can separately read the source reference that supports the proposed contribution. They can correct it or decline it before any confirmation.

**Why this priority**: Seeing where a proposal came from helps a person decide what they can personally confirm.

**Independent Test**: Supply one test-only, synthetic proposal to the shared review path twice, once against an empty profile and once with a confirmed fact. Use the same review for a new proposal or a proposed revision to the selected fact as appropriate. A synthetic proposal exercises the review and consent behavior. A live suggestion generator is outside this increment.

**Acceptance Scenarios**:

1. **Given** a synthetic proposal marked as suggested by the test fixture, **When** the review opens, **Then** the proposal origin is distinct from its displayed source reference and status remains unconfirmed.
2. **Given** a proposed contribution and source, **When** the person chooses **Edit** and changes either value, **Then** the amended candidate remains unconfirmed and no write occurs until a deliberate, verified confirmation. A prior confirmed record remains intact meanwhile.
3. **Given** the proposed fact on either an empty or previously confirmed profile, **When** the person chooses to decline it, **Then** no fact is created, replaced, or newly confirmed.

### User Story 4 - Recover without guessing whether a fact was saved (Priority: P4)

A person wants to keep a prepared fact when the local save is blocked or cannot be confirmed. They can tell which result they have and decide how to proceed without creating a duplicate or replacing work they did not choose to change.

**Why this priority**: A local error must not turn a draft into apparent evidence or prompt a repeat save that creates a second record.

**Independent Test**: Use synthetic records and an isolated store to verify known no-write, unresolved result, exact reconciliation, and unavailable reads independently of the happy path.

**Acceptance Scenarios**:

1. **Given** a draft with a missing fact or source, **When** the person tries to review it, **Then** the app identifies the missing field, retains their entries and gives them a direct way to correct it.
2. **Given** a confirmed no-write result, **When** the app returns to review, **Then** it keeps the fact and source, describes the failed save, and offers a deliberate retry.
3. **Given** an unresolved save result, **When** the person checks the save, **Then** the app confirms only a durable match that establishes the same confirmation attempt, intended record, payload and revision. The check also binds the agreed base revision for an edit. An identical record from an uncorrelated attempt does not confirm this save. If this attempt is proven committed and a newer revision of that fact exists, the app reports the confirmed operation and identifies the newer current record. Changes to other facts do not alter this assessment. The person may retry the same attempt only after the app positively establishes that the earlier attempt settled without a commit and the proposed new identity is still unused or the selected fact still has the expected base. An unavailable, conflicting, or uncorrelated check protects the current stored work.
4. **Given** two separate attempts to edit the same fact from the same base with identical inputs, **When** only one operation commits and the other checks its uncertain outcome, **Then** the losing attempt does not inherit the winner’s confirmation.
5. **Given** an operation whose acknowledgment was lost after commit, **When** the person checks it after a later edit has committed, **Then** the app confirms that operation from its durable evidence and exposes the latest confirmed record as current.
6. **Given** an unavailable career profile read, **When** the person opens Career profile, **Then** the app shows a retryable problem and does not describe the profile as empty. Saved goal access retains its existing behavior.

### Edge Cases

- Project and Employment share the same explicit review and confirmation flow. Empty or whitespace-only facts and sources require correction.
- A declared source may be an ordinary name or reference. The person can enter it without opening a website or supplying a document.
- A competing revision of the selected fact during an edit must leave the stored record intact and give the person a way to reopen the current entry.
- Returning from an editor or review keeps the destination and focus legible. If an unsaved draft is retained during the open session, the app must distinguish it from saved facts and avoid promising it after quit.
- A locked, unsupported, or damaged local fact store is unavailable. Checking or recovering from that state must preserve existing store data and saved goals.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Today MUST offer a keyboard-accessible Career profile entry on first use and on return. A person MUST be able to open it and add a fact offline without an account, target role, CV, or saved goal.
- **FR-002**: The person MUST be able to enter a Project or Employment fact describing their own contribution, with one source reference. The editor MUST clearly identify both required fields and preserve valid input when another field needs attention.
- **FR-003**: Before writing a career fact, the app MUST show the proposed fact for review with the exact type, contribution, and source, with actions to edit, decline, or explicitly **Confirm and save**. Review, edit, decline, and navigation alone MUST NOT write a career fact.
- **FR-004**: A successful result MUST identify the same record as **Confirmed by you** and saved on this device only after the local save, or a readback durably tied to the same operation, fact identity, agreed base for an edit, exact contribution and source, and confirmed result revision, is verified. A newer saved revision remains the current entry. That confirmation expresses the person's choice. The app does not independently verify the source.
- **FR-005**: Career profile MUST list confirmed facts with their source and user-confirmation state and keep **Add a fact** available after a save. A Project and an Employment fact MUST coexist with distinct stable identities, sources and revisions and be available after a normal cold restart in the same profile while offline.
- **FR-006**: Editing a saved record MUST start from the current saved entry, preserve its confirmed version until an explicitly reconfirmed successful edit, and retain the same record identity after that edit. Declining a new fact or an edit MUST leave prior saved records intact. Editing or declining one fact MUST preserve unrelated facts and their confirmations.
- **FR-007**: Known no-write, unresolved save, and conflicting or unavailable reads MUST have distinct feedback. The app MUST retain the person's in-session input and protect existing records. Repeated actions or retries MUST NOT create duplicates, silently overwrite a different revision, or claim success without authoritative evidence. The same confirmation intent has at most one durable effect. A verified settled no-write may enable one deliberate retry of that intent while its new fact identity is unused or the selected fact still has the expected base. Updates to a different fact do not conflict with this attempt.
- **FR-008**: The interaction MUST support keyboard-only entry, correction, review, confirmation, decline, and return. Labels, focus, and outcome feedback MUST remain available at ordinary and minimum supported desktop size and in the supported color schemes without horizontal scrolling.
- **FR-009**: Career facts MUST stay local and independent of goal records. The existing Today and saved-goal journeys MUST remain usable with older data and after a career fact save, decline, or store failure.
- **FR-010**: This slice MUST accept the person's own source as text and keep it visible as part of the fact. The save requires no file transfer, network request, model, browser partner, or external action. Preserve the approved design reference and source artifacts.
- **FR-011**: The shared review MUST distinguish how the candidate reached it from the evidence source reference. An injectable synthetic suggestion MUST exercise the same edit, decline and confirmation boundaries in tests. It MUST NOT create, replace or confirm a fact by entering or leaving the review. The delivered production path starts with the person’s own entry.

### Key Entities *(include if feature involves data)*

- **Career profile fact**: A reusable statement chosen by the person. It has a type, one source reference, an enduring identity, and a user confirmation associated with its saved revision. It can stand on its own without a goal.
- **Source reference**: Text supplied by the person describing where the fact came from. It travels with the record and remains visible on review and return.
- **Draft or proposed revision**: In-session text awaiting review and a decision. The review shows whether the candidate was entered by the person or supplied by the test fixture, separately from its source reference. A declined candidate creates no saved fact. A declined revision leaves the earlier confirmed entry intact.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From a fresh offline Today screen, an evaluator can reach a blank Career profile fact editor in at most two intentional activations and complete the project journey without entering a role or goal.
- **SC-002**: After a confirmed project save, one normal quit and one offline relaunch expose the same saved project fact, source and confirmation under Career profile.
- **SC-003**: The separate employment walkthrough demonstrates a verified create and edit, one decline of a new fact and one decline of an edit. Each decline preserves the prior saved state after a cold return. A paired Project and Employment walkthrough demonstrates coexistence, isolated change or decline, and both exact IDs, sources and confirmation states after an offline restart.
- **SC-004**: All defined no-write, exact and superseded committed attempt, competing identical edit, settled no-write retry, conflict, unavailable-read and duplicate-dispatch acceptance cases report the matching outcome and retain existing data. Verify an older goal store with at least two distinct goals and demonstrate one goal open and return through Today.
- **SC-005**: One full keyboard-only scenario succeeds at ordinary and minimum supported desktop size with usable focus and feedback. Platform results identify their actual artifact and environment separately.
- **SC-006**: Synthetic suggestion tests exercise two starting states, distinguish proposal origin from evidence source, and show that editing or declining causes zero writes and retains any earlier confirmation.

## Assumptions

- The first implementation stays inside the incumbent desktop shell. Career profile draws on the reviewed CareerOS Local Vault's editable evidence and explicit local saving, and the approved KAR-9/R2 suggestion for a voluntary route before choosing a goal. Those references guide the design.
- A profile can hold multiple confirmed Project and Employment facts. Each has one manually entered source reference and an Edit action with review and reconfirmation. The same Add route remains available as the list grows. The manual review uses the person’s own words. A test-only suggestion fixture covers proposal provenance and consent. The product has no suggestion generator. URL text is shown as text. Source categories, retrieving or attaching documents, and independently verified claims belong to later work.
- **Confirm and save** establishes user confirmation for the saved revision. Unconfirmed input stays in the current app session. A later source or fact edit requires a new review and confirmation.
- Existing product artwork and goal behavior retain their separate acceptance history. Product and platform verification belongs to the identifiable KAR-22 candidate.
