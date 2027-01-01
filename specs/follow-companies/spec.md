# Feature Specification — Follow a company before it has an open vacancy

The [first Follow and cold return](contracts/follow-the-first-company-from-a-saved-goal.md) connects the original Direct entry, applicant ownership, official review, saved reason and passive reopening for both earlier and newly confirmed Linux applicants.

**Feature branch** `approved-followed-companies` · **Created** 2026-12-12 · **Status** Approved

A person can keep track of a promising employer for a specific job-search goal before a suitable vacancy exists. They can come back to the exact company, remember their reason and see what the company published about unsolicited applications. [Feature issue](https://github.com/Ejupi-Labs/kareero-harness/issues/66)

## User Scenarios & Testing

### User story 1 — Follow the right employer for this goal (P1)

From a saved goal, the person opens **Followed companies** beside **Opportunities**. The empty shelf offers **Follow a company** by keyboard. They enter an official page, deliberately choose **Look up official source**, and review the company, official domain, distinguishing detail, selected goal and **Why you follow** before choosing **Follow company**. The confirmation identifies the company by name and official domain or a distinguishing qualifier for a shared domain. Employers without a linked vacancy display **No vacancy linked**.

**Independent test.** Using only the keyboard, follow two employers both named Alder Works, with distinct official domains and reasons, under one saved goal. Repeat one Follow with a different entered reason. Verify both rows and their accessible names distinguish the employers and the repeat recovers the first association with its original reason.

1. **Given** an attributable official source and selected goal, **when** the person confirms Follow with a nonblank reason, **then** the exact company, reason and reviewed observation are available under that goal.
2. **Given** separate employer evidence, **when** the person follows two namesakes, **then** each keeps an independent identity and supporting source. Candidates whose equivalence remains uncertain stay distinct and the review shows each distinguishable choice when available. If a chosen source cannot establish the company, the form retains the URL and reason, describes the hold and allows correction or Back.
3. **Given** an existing association, **when** an identical or concurrent Follow for that company and goal occurs, **then** the person gets **Already followed for this goal** and the existing record. Evidence changes go through the separate source Check.

### User story 2 — Recover the exact reason and dated instructions (P1)

After ordinary restart, the person returns to the saved goal directly or selects **Back to goal** from its Agent session. Focus returns to **Open agent session**. The person can proceed by keyboard to the same followed-company row in the newly opened goal entry. They use the full company label to open its row, then read **Why you follow** separately from **Official source**. They can inspect any saved application instructions in place or deliberately choose **Open source website**.

**Independent test.** In an ordinary app process use a disposable workspace and two saved goals. Follow both namesakes in the first goal and independently follow one of them in the second with a different reason. Close the process and start a fresh one with the source unavailable. Reopen both goal shelves and the earlier observations by keyboard. Confirm one company has an explicit instruction, while the other has only generic or vacancy-specific contact and displays **Application channel unknown**.

1. **Given** a saved row in the authorized goal, **when** opened after restart, **then** it shows the exact company, goal, private reason, publisher, observed date, source page and excerpt. Include the publisher's date when available.
2. **Given** a dated observation with an explicit unsolicited application channel, **when** **View saved application instructions** opens, **then** the original channel, scope and supporting excerpt are visible. A generic inbox, contact page or one-vacancy instruction leaves the company-level channel unknown.
3. **Given** a different goal, profile or applicant, **when** its shelf opens or the original saved identity is requested there, **then** it exposes only evidence and reasons admitted for the current association. Namesake rows and earlier revisions stay scoped to the exact selected record.
4. **Given** a Follow result that is unconfirmed, **when** the person chooses **Check this follow**, **then** the original saved result, positively absent outcome or continued uncertainty is reported locally. In the same eligible form, the entered URL and reason remain available on held and retry paths. With Check still focused, a held result leaves **Check this follow** usable. If settlement removes that control, focus moves to the named same-company result or, after positive absence with current eligibility, the deliberate **Retry follow** control. If the person has moved focus or selection, settlement preserves it.

### User story 3 — Check a changed or unavailable source (P2)

The person chooses **Check official source** from a saved company. The last dated observation stays readable while checking. The outcome shows the new observation, the retained evidence and any current uncertainty.

**Independent test.** Start from a saved company with an explicit channel. Replace its controlled page with changed attributable content removing the channel, then simulate an unreadable page and a different publisher. Review the current result and earlier observations after each Check and after restart.

1. **Given** positively attributed changed content, **when** the person checks the source, **then** a new dated observation identifies the changed evidence, including any change in channel disposition. Earlier observations retain their original dates and wording. Removal of an established channel shows **Application channel unknown** for the current observation, with the older instruction visible under its earlier date.
2. **Given** unchanged, inaccessible or differently attributed content, **when** the Check settles, **then** the original observation is preserved. Unchanged has a positive status. Inaccessible shows **Couldn’t check the source** and keeps the last successful observation as earlier evidence. A differently attributed page holds the update and offers a return or deliberate correction route.
3. **Given** the person has moved focus, changed company, left the goal or changed profile while an action settles, **when** the result arrives, **then** the later focus and position remain. Any eligible completed effect stays with the original scope. The new view receives no stale feedback or disclosure.

### Edge cases

- Different organizations may share a domain or display name. Exact company evidence and a useful qualifier are required to choose an organization. Shared text may be used for discovery or display.
- Lookup failure, invalid attribution, missing reason, an unavailable goal or uncertain ownership keeps Follow held. If storage cannot prove whether Follow committed, the person has an exact local Check before any retry.
- Offline reopen, history, saved instructions, Back and exact Follow recovery keep their local behavior. Deliberate external actions are visibly distinct.
- Earlier evidence may lack a publisher date. Its observation date remains available and does not stand in for the publisher date.
- A clean older workspace and genuinely qualified fresh storage may first show an empty shelf after positive feature-specific unused proof. Unreadable, unattested or ambiguous storage shows an unavailable state and preserves the existing data.

## Requirements

### Functional requirements

- **FR-001** The saved goal MUST expose a person-operated **Followed companies** shelf, including the empty and unavailable states, keyboard **Follow a company** on the empty shelf, exact row detail and the same workspace when returning from Agent. The ordinary **Back to goal** action MUST return owned focus to **Open agent session** and allow reopening the same company under the fresh goal entry. The selected goal MUST stay identifiable throughout.
- **FR-002** Attribution MUST use evidence of an exact organization and named source authority. Preserve the stated company, jurisdiction and corroborated organization identifier where established. Domain, employer name and posting or job-board identity alone are insufficient. Uncertain equivalence MUST preserve distinct identities, and uncertain attribution MUST hold Follow or update.
- **FR-003** Lookup and Follow MUST be separate deliberate actions. Follow MUST show the reviewed company, evidence, goal and reason. A matching company and goal within the verified applicant scope MUST recover a single association and keep its reason and evidence unchanged on repeat.
- **FR-004** A follow reason MUST stay in its applicant and goal scope, separate from dated official observations. An observation MUST retain its attributable publisher, URL, observed time, optional publisher date, exact supporting excerpt and provenance. Association, company and revision MUST stay identifiable when reopening.
- **FR-005** A current observation MAY display an application channel only when the exact saved official evidence explicitly invites unsolicited applications and establishes the channel and its scope. Unknown, changed, unavailable and earlier evidence MUST be visibly distinguishable. Use of these records confers zero application, outreach, message, submission, packet, approval or delegation authority.
- **FR-006** Listing, detail, history, Back, saved instructions and exact Follow Check MUST reopen locally, including from a fresh process. **Open source website**, **Look up official source** and **Check official source** MUST be separately deliberate. Source lookup and Check MUST keep the applicant, goal and private reason off the request.
- **FR-007** A deliberate source Check MUST preserve existing observations and company identity through changes, failures and wrong-publisher results. A newly corroborated observation may advance only the initiating association's current evidence. Earlier observations MUST stay accessible, including an old channel after its removal.
- **FR-008** Before allowing a feature read or write, Kareero MUST prove the native local profile, applicable applicant, selected saved goal and exact record or operation. Withhold on an ambiguous or unavailable scope. Revalidate admission before durable effect or late disclosure. Existing goal, vacancy and application records MUST remain compatible. Multi-applicant enrollment and generation depend on [local applicant enrollment](https://github.com/Ejupi-Labs/kareero-harness/issues/59).
- **FR-009** An interrupted or unconfirmed Follow MUST support exact passive Check. A committed result recovers the same association. A later save for the same company and goal cannot establish the original result. Only positive absence with current entry and review eligibility offers a deliberate retry. Unreadable, conflicting or foreign evidence discloses no outcome and leaves the operation held. Where it is certain that nothing was written, including a review older than five minutes, the form MUST say so and return the typed address and reason [to the person](contracts/retry-the-original-follow-after-a-local-check.md#return-the-form-when-nothing-can-be-retried).
- **FR-009a** A typed **Why you follow** reason or official company page address which no follow has recorded MUST NOT be cleared by leaving the form, **Go back to the list**, the goal's Back, Today or Settings without a question. **Go back to the list** MUST stay available while a Follow is running or unconfirmed. **Keep writing** returns to the reason with its text, or to the address when only an address is typed. **Discard reason**, named **Discard address** when only an address is typed, closes the form and clears it. An open question MUST name what would be cleared now, the reason, the address or both, also when either is typed or removed while it is open, and it closes once neither is typed. A question which is open when the follow settles MUST stay true: it closes once this follow has recorded what was typed, and once it is certain that nothing was saved, also when a retry is offered, it says only what will be cleared. A company which is already followed for this goal keeps its first reason, so the reason typed since is not recorded: the question stays and the exits above still ask. Opening the saved company, which shows the kept reason, is not one of those exits. Keyboard focus then stays on something which is on the screen. Verified by the followed-companies entry test for each of those exits and settlements.
- **FR-009b** While the official source is changed, unreadable or from an unconfirmed publisher, the company's private note is not opened. The page MUST say so where the note would be, and that a saved note is kept. Verified by the followed-companies entry test for each of those states.
- **FR-010** All offered actions MUST be keyboard reachable with context-bearing accessible names. The Follow confirmation and the focused detail heading identify the company by name and official domain or shared-domain qualifier. Back returns to the invoking row or shelf heading. Exact Follow Check preserves a usable focused Check while held, or moves still-owned focus to the named same-company result or eligible **Retry follow** if Check disappears. Status is visible and programmatic once per settled action. Preserve later focus, selection and position, and keep identity, state and controls legible before long evidence at supported constrained sizes.
- **FR-011** Company following MUST leave vacancy identity, shortlist and application behavior intact. Acquisition is limited to the exact attributable public source within the deliberate action. Passive and refused actions MUST perform no source requests, create no company-follow writes and confer no further authority.

### Key entities

- **Company identity** identifies a particular organization from evidenced source authority and company proof. A stable local identity can retain uncertainty about relationship to other companies with similar names.
- **Goal follow** ties the company to the applicable applicant and saved goal, with the person's reason and the evidence they reviewed.
- **Official observation** is an immutable record of an attributable source at a specific time. A channel and its exact supporting text belong to this observation.
- **Follow outcome** identifies the result of one original save intent, including whether it succeeded, was positively absent or remains unconfirmed. A passive Check cannot create a follow.

## Success Criteria

- **SC-001** With two Alder Works employers and two saved goals, follow both companies for the first goal and one for the second. Repeated and competing same-company saves produce exactly three associations, with each original reason and evidence intact. Unattributable identity creates zero records.
- **SC-002** After ordinary process restart, keyboard reopen recovers the exact company, goal, reason, publisher, URL, observation date, optional publisher date, excerpt and channel disposition. After both goals follow the same company, either authorized goal recovers its own dated evidence and private reason while an exact request for the other goal's association, observation or save result remains held. Offline readback, Check and Back produce zero source requests and zero company-follow writes.
- **SC-003** One attributable changed source retains the prior evidence and adds one distinct dated revision. An unchanged, unreadable or wrong-publisher Check creates zero replacement observations. If two eligible results compete for the same earlier state, one advances it and the loser leaves that winner's evidence and status unchanged. Only the explicit invitation displays a current application channel. No scenario creates an application, a packet, an approval, a message, a submission or a new mandate.
- **SC-004** Exact Follow Check distinguishes an attributable committed or originally duplicate outcome, positively absent original and continued uncertainty. A later same-key winner retains its own reason and evidence without being reported as the original result. After restart the owning goal can read committed records. An eligible retry produces at most one association for the exact company and goal.
- **SC-005** Ordinary keyboard traversal reaches all offered controls, including current status and earlier observations. Namesake controls have distinct spoken names. Back, late replies and constrained views preserve actual focus, text and scope as specified. Withdrawal before dispatch or durable admission prevents the affected effect. A commit that wins first is recoverable only in its owning scope, even when its reply is released after leaving and returning to the same goal. Existing saved goals and related vacancy and application records remain readable in their established routes.

## Clarifications

### Session 2026-12-12

- The first journey is a person's saved-goal shelf. Each follow requires a goal, an attributable company and a reason. A workspace-wide shelf, automatic research and Agent tools are separate work.
- A repeat Follow returns the existing association and leaves its reason and evidence intact. The person uses **Check official source** for a new observation. Company identity may be reused across two eligible goal associations without sharing private reasons or changing either goal's reviewed evidence.
- If the page identifies its company but its relationship to another local record remains unknown, keep those records distinct. If the page cannot establish which company it describes, hold the Follow and preserve the form.
- A channel belongs to the dated observation that supports it. A deliberate failed or cross-company Check keeps earlier evidence, while an attributable revision with no explicit invitation reports the current channel as unknown.
- The ordinary first workspace can qualify only with native applicant/profile and goal proof. Existing data alone confers no enrollment or multi-applicant access.

## Assumptions

Only public, attributable organization pages accessible without login are eligible. This slice covers a deliberate exact page lookup and source Check, identity disambiguation, a goal-scoped reason and local recovery. Company discovery, scoring, automatic refresh, reason editing, unfollow, manual identity merge, linked-vacancy adoption, third-party research and application or outreach flows remain outside the slice. The supported platform claim is limited to ordinary desktop configurations with verified scope and storage behavior. The [acceptance matrix](acceptance-matrix.md) defines the evidence needed to make that claim.

## Production Linux ownership foundation (T002–T003)

The approved user journeys above remain the delivery goal. Implement their native prerequisites as separately reviewable increments. The first is a production Direct saved-goal entry and existing-only shelf reader for the independently settled first applicant. It establishes and rechecks the original committed writing directory, exact current selection and original goal. It can distinguish retired entry from unavailable storage and from an intact authorized shelf. It grants no source action or write. The ordinary first binding with no independently proved company-store lifecycle remains unavailable, even when its entry is otherwise valid. An unavailable shelf is not an empty shelf.

The second increment establishes independently durable lifecycle/provisioning custody and the separately approved writer boundary. Existing positively settled version-two enrollments and newly enrolled first applicants have the same explicit migration route; neither is asked to register another applicant or Check a historical enrollment. A genuinely unused namespace can be reported only after positive feature-specific evidence, and creation can occur only under deliberate first Follow admission. In the later qualified integration, an eligible original unextended v2 owner can deliberately open the approved first-company review form without an empty-shelf claim. Missing, disputed or damaged lifecycle/original proof does not qualify for that first-review route. No first-use inference comes from absent files or from eligibility for verified public openings. An incomplete or damaged attempt remains held. A stop during the first follow has one exception, which the person chooses: [finish or set up again](contracts/followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) (not built yet). The actual first usable end-to-end delivery still requires T004–T008 and its independent gates. Ordinary lookup, Follow, local recovery and subsequent source Check remain held until their respective approvals and acceptance checks.

## Reject an unreadable shelf after closing its original snapshot

When a verified company store contains a malformed or incomplete record, the saved-goal reader must withhold every company. If the read reached the original SQLite snapshot, complete its guarded close before interpreting a refusal just as for a valid result. If the original goal or applicant is no longer current, retire the view. A later explicit read of a restored original may succeed for an otherwise current child. Leave saved work and other readers unchanged. This refines FR-008 and FR-011 without adding a command or a write.

## Hear the current goal and the result of opening Followed companies

When a person opens Followed companies, make it clear which goal they are reading and what the desktop could establish. In the first-owner desktop the heading, goal and unavailable explanation were visible but the reader spoke only the heading. The Back button was almost touching the explanation.

1. Keep the **Followed companies** heading, exact saved goal title, one current status and **Back to goal** together in reading order. Make the answer easy to distinguish from the goal label, allow long titles to wrap and separate Back from the explanation. Keep the actual focused outline inside the viewport. Fit the group when possible. If the group is taller than the window, keep the beginning and the next step reachable without nested scrolling or smaller text.
2. On an owned arrival the person must hear the intended goal and the complete current explanation once. A prompt decision must not be lost behind the opening heading. For a delayed decision expose honest progress and an available Back action. Do not speak a provisional conclusion, repeat the completed answer through another channel or act again on keyboard auto-repeat.
3. Preserve the existing difference between **Saved company records are unavailable.** and **Followed companies are unavailable for this goal.** Do not suggest there are no companies. This presentation still withholds ordinary company data and actions awaiting their own approval.
4. Returning to the goal restores the original feature control. Later focus, selection, reading, scroll and navigation take precedence over a delayed answer or queued reveal. An old answer cannot displace another visit or a different goal. These changes do not authorize a new request, migration, Follow, source check or model action.

## Hear the company answer after the goal closes

When opening **Followed companies** from a saved goal, a person using the keyboard needs one uninterrupted move from the chosen action to the complete current answer. Losing the button must not silently place the reader on the heading before that answer can be read. The person must still be able to leave immediately or start reading while a reply is pending.

Keep one heading, goal context, visible result and Back to goal. A focused entry may stay visibly in place as an unavailable current location during transfer. It cannot run again, become Back or open anything from the former goal. Do not retain any other affordance from that visit. On an uninterrupted arrival the final shelf contains no extra button. Later input or navigation belongs to the person. Preserve that input and expose the existing single answer without taking focus back. FR-001, FR-008, FR-011 and NF-01 apply.

## Use Back during the first company answer

A person pressing Back while the company result is pending can release at the same screen position and return once. If they move off the button or cancel, nothing is activated. They can start selecting text in the current view without the first character moving away from the pointer. The arrival must not become the next action. These are parts of the existing later-input and return guarantees.

After a real press on Back ends without returning, the person may still be focused on that same control. If they had the status and Back fully in view, removing the temporary opener or progress footprint must keep the complete status and focused Back outline visible together when they still fit. In a compact doubled window, the earlier layout kept Back fixed while pressed, but the first line of the terminal answer became clipped when release outside the control removed the temporary opener. Correct only this release-induced clipping. The person’s subsequent movement, reading, selection, cancellation or departure keeps priority. The settled answer remains current with the existing single feedback path, and Back remains immediately usable.

## Read the result without disturbing a selection

While I select the goal, the previous message or the artwork notice, I can finish copying exactly what I selected. If my company list finishes loading, the new result remains separate, readable and aligned with the rest of the window. I can still find Back to goal where I left it.

## Find Back after releasing the mouse elsewhere

When I press **Back to goal** and move off the button before releasing, I can see whether Back still has focus. I can continue reading the answer or choose to return.

On this shelf, draw the normal focus outline whenever Back actually has focus, including during a mouse press and after an outside release that leaves focus there. Keep all four edges visible with the status under the existing [passive release conditions](contracts/company-shelf-reader.md#keep-the-visible-back-group-through-passive-release). Remove the outline when Back loses focus. A hover or an earlier press alone must never show it. Keep the existing behavior for keyboard input, unavailable results, later scrolling, text selection and leaving the window. This refines FR-001 and SC-005.

## Retry a Follow that could not start

After an interrupted save I can check the original attempt locally. When Kareero proves that the attempt could not write, I can [retry the same Follow](contracts/retry-the-original-follow-after-a-local-check.md) if my review is still valid and the company remains unfollowed for this goal. If another request won, I can reopen the saved company without changing it. This refines FR-003, FR-008–FR-011 and SC-004–SC-005.

## Open the page shown in the saved observation

As a person returning to a saved employer, I want to open the exact **Page** I can see in **Official source**. [Open the saved official website](contracts/open-the-saved-official-website.md) defines FR-006 and FR-008 for this action. Show the company, date and full address before the decision. A single explicit activation can hand the address to the browser. The saved receipt, observations and application stay unchanged. A publisher mismatch prevents opening. On a stale or uncertain result, explain what happened and allow a local reread. Never open a replacement address automatically.

## Recheck the official page on the selected Direct detail

[Check the saved official source](contracts/check-the-saved-official-source.md) qualifies FR-005 through FR-011 for an existing Linux Direct association. Check only the saved official source on request. Show a newly observed invitation or its removal, unchanged information and uncertainty distinctly, without replacing the private reason, original outcome or any other goal’s evidence. The page check is a separate action from checking the local receipt.
