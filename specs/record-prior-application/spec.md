# Feature Specification — Record a prior application

**Feature Branch**: `approved-prior-application-history`
**Created**: 2026-12-12
**Status**: Approved
**Input**: [Reconcile application history and employer replies](https://github.com/Ejupi-Labs/kareero-harness/issues/67), first outcome

## User Scenarios & Testing *(mandatory)*

### User Story 1 — Record a prior application on the saved posting (Priority: P1)

An applicant who previously applied outside Kareero opens **Application history** beside **Prepare application** on the exact official posting in a saved goal's Campaign shortlist. **Record a prior application** opens a local form. On return to that posting, the applicant can see the report and its provenance before deciding whether to prepare an application.

**Why this priority**: An externally submitted application can be relevant before Kareero has created a preview or an attempt. A separate local report puts that fact at the next decision.

**Independent Test**: Give an applicant two saved postings with the same displayed title and employer and different official identities. Report a prior application on one opening and revisit both. The chosen posting shows one **Reported by you** entry. The sibling has no report from the action.

**Acceptance Scenarios**:

1. **Given** two namesakes in the same goal, **When** the applicant opens a row's uniquely named History action, **Then** the shortlist row, form and confirmation consistently identify the goal, employer, title and original public posting reference or source.
2. **Given** the exact selected occurrence and a known email channel and date, **When** the applicant chooses **Save application report**, **Then** the local record retains those reported details and separately records when it was saved. The named **Application report saved** result takes focus when the originating action still owns focus.
3. **Given** a different eligible posting and unknown channel or date, **When** the applicant deliberately saves the report, **Then** History shows the unknown value and preserves any supplied value exactly. A clearly identified saved posting can hold a report even when today's posting cannot be acted on.
4. **Given** a genuine uncertain Kareero attempt on the selected posting, **When** the applicant records a prior application, **Then** History keeps the attempt's original identity, preview, receipt state and outcome beside the separate applicant report.

---

### User Story 2 — Recover the exact original report after interruption (Priority: P1)

If a Save response is lost, the applicant keeps the entered values and checks the original operation. A later report about the same vacancy cannot answer what happened to that request. The original owner can recover the exact request and frozen intent after returning in fresh native and renderer lifetimes. If original custody cannot be proved, Check holds and preserves the original outcome.

**Why this priority**: Recovering one attributable result prevents duplicate local reports and misleading links to an existing application outcome.

**Independent Test**: Withhold one response after the original Save has committed. Use **Check this report**, repeat the original request, then reopen in a fresh process. Recover the same report ID and exact original intent, with one durable report and zero outbound effects. In two separate lost-response cases, restart both the native application and the renderer before checking the unresolved original beside a later equal report or a positively absent original. Verify the prior invocation cannot commit before a deliberate retry is available.

**Acceptance Scenarios**:

1. **Given** a withheld Save response, **When** the applicant checks the original request, **Then** the UI keeps its entered values pending and distinguishes a confirmed original report, positively established absence and continuing uncertainty.
2. **Given** the response to an unresolved original Save was lost and a later same-posting report has matching details, **When** the applicant returns after both a native and renderer restart and checks, **Then** recover the exact owned request and frozen intent or hold if that custody cannot be proved. The later report does not supply the original outcome or enable retry. A changed posting or fields under the original request leaves it unchanged.
3. **Given** a separate lost-response case with no original report, **When** the applicant returns after both a native and renderer restart, **Then** passively recover the original request and intent or hold. Empty History does not establish absence. Enable deliberate retry of the same request and intent only after positively proving absence, fencing the earlier invocation against late commit and confirming the current exact target. Neither reopen nor Check retries automatically.
4. **Given** the same public posting legitimately saved in another applicant's workspace, **When** that applicant reads History and challenges the first applicant's request/report/selection, **Then** the second applicant can read their own occurrence and cannot see or recover the first applicant's report. A newly authorized return to the original owner's goal recovers the original.
5. **Given** the applicant moves focus, enters other text, changes a selection or leaves the goal while a response is pending, **When** the response arrives, **Then** later focus and selections survive and the departed goal's response does not appear in the current view. An owned Back returns to the original connected action or the named shortlist heading.

---

### User Story 3 — Correct an attributed original (Priority: P2)

The applicant can revise the channel or date of their saved report on the same posting. For a mistaken posting, they deliberately withdraw their report there and create a separate one from the intended posting.

**Why this priority**: The report remains useful after a mistake while the original attribution stays available and any separate Kareero outcome remains intact.

**Independent Test**: Correct a saved date on the first posting, then withdraw that report and issue another from the second. Cold History retains the first report's original attribution and revision/withdrawal, and the second has its own deliberate operation and identity.

**Acceptance Scenarios**:

1. **Given** an unsaved form, **When** the applicant edits it or goes Back, **Then** no report or revision is written.
2. **Given** a saved report and its current revision, **When** the applicant uses **Correct report**, **Then** the same report retains its original posting, owner and provenance, and adds a separately attributable channel/date revision. A stale correction leaves a later revision intact.
3. **Given** a report placed on the wrong posting, **When** the applicant withdraws it and records a report on the intended posting, **Then** the original stays attributable in the first posting's History, the intended posting gets its own report, and neither action changes a Kareero attempt or another applicant's records.

### Edge Cases

- A selected occurrence changes, the workspace switches, or the exact saved posting becomes unavailable between form Review and Save. Hold the old action before a write.
- An official posting is no longer actionable today. Its prior report remains available when the exact original saved posting and the current owner can be proved.
- A History lookup is unavailable, an earlier Save can still complete, or a request resolves to a different authority. Preserve the existing report and any pending origin, and show an attributable hold.
- A keyboard control is removed during response rendering. Restore a useful result or shortlist heading only if the removed control still owned focus.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Present report History from the exact selected official occurrence on the ordinary saved-goal Campaign shortlist before the next preparation decision. Preserve ordinary preparation authority and distinguish namesakes in accessible names and form context.
- **FR-002**: At admission and read release, require the native current applicant, held physical profile, authorized saved goal and exact live selection. Bind stable report ownership to applicant, goal and official posting identity, and preserve the original saved occurrence/version. Title, employer and URL alone cannot establish identity.
- **FR-003**: A deliberate Save atomically retains the typed request, one report, original attribution, reported channel and optional calendar date, and a distinct save time. Support employer website, email, other and unknown. Leave an unknown date absent.
- **FR-004**: Display **Reported by you** in the applicant's History. Preserve an existing Kareero attempt's original identity, preview, outcome and receipt state. Report actions confer no send authority and cause no transport, reply import, placement, file action or duplicate-policy change.
- **FR-005**: An exact replay recovers the original receipt without another report. Bind Check to the original request and frozen intent. Refuse changed fields, altered target or crossed scope. A later matching report cannot resolve the earlier operation.
- **FR-006**: Read the original through existing-only passive Check and cold History. In both unresolved and positively absent lost-response cases, use fresh native and renderer lifetimes to recover the exact owned request and frozen intent, or hold if original custody cannot be proved. Distinguish exact committed, positively absent and unresolved. Only positively verified absence for that original, a fence against late commit by its earlier invocation and current exact target eligibility permit a deliberate retry of the same request and intent. Empty History and a later report supply neither the original result nor proof of absence. Reopen and Check cause no implicit retry or newly inferred operation.
- **FR-007**: Preserve original form fields and a named **Check this report** on an unconfirmed Save. Present named saved, unavailable and held results. Rejoin the current route at response release and preserve later focus, entered values and selection. Back returns to the original connected invoker or the named shortlist heading.
- **FR-008**: Correct saved channel/date on the same report and original posting using the expected revision. Retain the original attribution and distinguish each deliberate revision. Withdraw a mistaken posting's report before separately recording the intended posting. Preserve the original and withdrawn attribution, unrelated reports and actual attempts.
- **FR-009**: First-slice report operations stay local. Keep provider receipts, reply correlation, reconciliation of actual attempts and cross-channel duplicate policy with their existing owners.

### Key Entities

- **Owned saved posting** — native current authorization linked to an exact official source, employer/tenant, posting ID and saved occurrence/version.
- **Applicant report** — persistent identity, owner, posting, explicit provenance, original reported values, save time and attributable revision history.
- **Original report operation** — frozen request and scope with durable result or authoritative read disposition.
- **Kareero attempt** — existing separately owned preview, outcome and receipt identity.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Two same-title, same-employer postings produce distinct accessible History actions. One deliberate Save produces one report for the chosen exact posting, and its sibling remains clear through warm and cold reads.
- **SC-002**: Each positively settled original has exactly one durable report. Both AC-006 lost-response arms pass in demonstrably new native and renderer lifetimes. Each recovers the exact owned request and frozen intent or holds. The matching later report and empty History supply neither the original outcome nor proved absence. The proved-absent arm records zero automatic retries and one deliberate same-request/intent retry only after the earlier invocation has been fenced.
- **SC-003**: The second applicant's legitimate posting is readable in their own goal. The first applicant's report and operation are unavailable in that scope. A fresh authorized return recovers the first applicant's exact report.
- **SC-004**: Keyboard walkthrough verifies identity, known/unknown fields, owned result focus, later focus and selection preservation, exact Back, correction and withdrawal. Authority movement between Review and Save yields zero report writes.
- **SC-005**: A live-calibrated independent observation finds zero connector invocations, connections or receiver arrivals during open, Save, same-request recovery and cold read. An independent store comparison finds zero change to the original uncertain attempt or its preview/receipt state. Only the deliberate local report and its attributable operation records change.

## Assumptions

- The first ordinary entry covers positively identified official saved postings. Adopting other saved source families requires their own native identity agreement.
- Ordinary behavior depends on native current applicant and held profile proof and on a shared typed saved-goal/posting entry. Isolated synthetic controls can exercise the feature boundary without qualifying that ordinary route.
- **Reported by you** denotes applicant provenance. An unknown calendar date remains unknown. More channel choices, provider evidence and duplicate policy remain with the wider history work.

## Clarifications

### Session 2026-12-12

- A report can be saved on an inactive but exactly identifiable official saved posting. Current actionability remains separate.
- After both a native and renderer restart, recover the original owned request and intent or hold. A later matching report and an empty History cannot prove the original Save outcome. Deliberate same-request/intent retry follows positively established absence, a fence against late commit by the earlier invocation and current exact authority.
- A saved correction keeps the same original posting and first attribution. A posting correction withdraws the inaccurate original before a separate deliberate Save on the intended posting.

### Original Campaign mail in a History response · 2026-12-13

Proposed clarification of FR-002, FR-004, FR-009 and SC-005. The earlier approved behavior remains in force pending independent review of this addition.

- An uncertain Campaign mail attempt belongs to its original saved posting. History may show its existing reference, preview, uncertainty and absent receipt only while both the original mail record and its exact saved document packet support the same response. If the person’s current selection changes, a store is busy or either original cannot be verified through completion, withhold the response. Never replace uncertainty with a sent result or a report.
- A different posting with the same title can have no matching Campaign mail. Establish that from its own complete recognized mail population without opening a packet. Missing History leaves the answer unavailable. A verified empty mail population establishes nothing about another channel, a report or the right to retry.
- [AC-003a](acceptance-matrix.md) is a controlled Linux check of this part of History. Use independently selected synthetic applicants and postings. Keep the ordinary entry unavailable until the real enrollment, selected occurrence, report ownership and all applicable channels independently qualify. No new user action, contact or permission follows from this check.

### The saved vacancy behind an original Campaign application · 2026-12-13

Proposed clarification of FR-002, FR-004, FR-009 and SC-005 for [AC-003b](acceptance-matrix.md). Keep [the previous comparison](contracts/prior-application-history.md#original-campaign-packet-during-a-history-read) as a separate control.

- For an official posting saved directly from a Campaign, read the saved version for the selected goal and assessment. The same title, employer or web address cannot choose a posting. The applicant can still recognize an otherwise verified original after the option to prepare an application expires.
- Keep the original uncertain attempt and preview without a confirmed receipt. A namesake requires its own evidence. If a required original is missing, busy, inconsistent or changes during the read, withhold the response. A later successful read must establish the originals again.
- Limit the comparison to existing synthetic records on Linux. Preserve the current report, eligibility, applicant and action boundaries. No new control or authority follows from this work.

### Read a Campaign email attempt beside a personal report · 2026-12-24

Proposed [AC-003c](acceptance-matrix.md) for FR-002, FR-004, FR-007 and FR-009. When I reopen **Application history** on a saved official Campaign posting, I can distinguish **Delivery uncertain** from a report I entered, even after restart. A namesake shows only its own verified evidence. If the email record cannot be verified, I can still work with my authorized reports.

The [Linux read contract](contracts/read-the-original-campaign-email.md) adds only this channel to the real Direct personal view. The earlier controlled comparisons confer no ordinary permission. Complete History still requires all applicable channels. This proposal awaits independent review.
