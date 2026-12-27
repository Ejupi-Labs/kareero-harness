# Compare a followed company against this goal’s priorities

**Feature branch** `compare-a-followed-company-against-this-goal` · **Created** 2026-12-27 · **Status** Proposed
**Input** [Compare a followed company against each saved goal’s priorities](https://github.com/Ejupi-Labs/kareero-harness/issues/137)

A company may be a good place to investigate software work while its field-service hours conflict with another goal. Show the person which observations support that conclusion, which point the other way and which questions remain open.

## User Scenarios & Testing

### User story 1 · Define what matters for this goal (P1)

From a followed company, open **Priorities for this goal** beside the official evidence. See the selected goal, the exact company and the absence of a review. Choose **Set priorities** to name criteria, select General or a named team for each and choose how important each is. The review explains that the changes affect all followed companies in this goal. Save only after reviewing the complete changes.

**Why this matters.** A useful comparison requires the person’s priorities, independent of opinions about a particular company.

**Independent test.** Follow Alder Works under two distinct goals and follow an unrelated Alder Works in one of them. Give the first goal Predictable shifts (important) and Remote work (useful). Give the second goal Nearby site (essential to investigate). Reopen both goals and compare their lists.

1. With no criteria, entering and leaving the view creates no assessment. With criteria but no evidence, show the open questions and an unassessed result.
2. A deliberate save creates one revision under only the selected goal. The namesake shares that goal’s criteria, retains its own association and gains no judgment. Other goals keep their own revisions.
3. Editing the importance of a criterion recalculates existing applicable judgments without making a new assertion about a source. Changing its wording or scope asks for new evidence. History keeps the earlier wording, weights and result.

### User story 2 · Explain an assessment and choose where to look next (P1)

Open the company for a goal with priorities. Select a criterion, read the company’s actual saved official passage or record an attributed quotation, and choose **Supports this priority** or **Works against it**. Review the change before saving. Choose a team to see evidence for that team, with company-wide context separate.

**Why this matters.** A single number can hide missing evidence and a disagreement about the same team. A quotation can be useful without granting the speaker official authority.

**Independent test.** Record a dated statement about the Platform team’s shifts, a contradictory report about that team, a company-wide remote policy and a report for another team. Open the two goals, change team and compare the totals and sources after each save.

1. Show an exact quote, attribution, source type, link, date checked, optional publication date, scope and direction for every point. Keep the company’s recorded words distinct from a quotation supplied by the person. Do not fetch a page during assessment.
2. Two agreeing passages for a criterion count its importance once. Opposing directions for the same scope place its weight in **Conflicting** once. Show both passages. Without evidence at that scope, place its weight in **Unknown**. A general report alone leaves an exact team question unanswered. The saved official excerpt currently has no team scope. Use it for General only. A personal account must explicitly record the exact team when assigned to a team criterion.
3. In a team view show exact team criteria, their subtotals and the wider context. Identify an absent team or empty scope explicitly. Returning to all priorities restores the same goal-wide result. Offer a way to compare this goal's followed companies by current evidence, without changing the saved list order or selection on Back.
4. Save nothing when a user backs out of review. Keep an unsaved change during a failed review or save. Never copy a private note, a reason for following or an application introduction into evidence.

### User story 3 · Reopen, correct and check an earlier decision (P1)

After restarting, open the same company and inspect its assessment history. Correct an attribution or withdraw a judgment, check how the explanation changes and reopen the historical revision. Recover a save when its reply is lost. Leave through the same goal in Direct or return there from an Agent session.

**Why this matters.** The earlier decision must remain explainable after evidence, priorities or the application session change.

**Independent test.** Save a comparison, hide its acknowledgement and check the same operation before retrying. Change the official observation in a separate visit. Close and reopen the app, switch goals, then switch applicants. Test the original result, dated prior evidence and the current open questions.

1. A saved outcome, confirmed absence and unresolved result are distinct. A disputed submission or stale review does not give a new write. A saved request cannot acquire a second revision.
2. A changed or unavailable official source retains its previous evidence and no longer supplies an up-to-date judgment. A quotation recorded by the person stays attributed and dated. A correction supersedes the earlier account in the active result and preserves it in the reviewed history.
3. Reopening a comparison, viewing its sources and returning to the list create zero source requests, application records, preferences outside the current goal, exclusions or messages.

### Edge cases

- The person follows two companies with the same name or a shared website. The saved association and evidence, never string similarity, determine the destination.
- A criterion name repeats with a different team. Scope is visible in the selector, review, history and return. A duplicate in the same scope is refused. No normalization can move evidence between two namesakes.
- A report lacks a public date. Show the recorded access date and mark publication date unavailable. A missing author cannot turn the person’s statement into official evidence. A URL is a citation, never automatic navigation or permission to contact someone.
- When the shelf is busy, the source changes, or the user moves to another applicant or goal during a read or a write, keep the original intent bound to its original owner. Withhold an unverified result. Do not shift focus into the new view.
- Older installations, full history, unusable storage or an unreadable record must never look like a new empty review. Keep the last confirmed state and a clear way back. No silent resets.

## Requirements

### Functional requirements

- **FR-001** Reuse the current saved applicant, goal, followed association and original source. Support the ordinary Linux Direct company detail, including a deliberate return from Agent. Keep existing application and note access independent.
- **FR-002** Maintain one immutable, numbered set of up to twelve active priorities per goal. Show its effective date and original goal context. Use weights 1 (Useful), 2 (Important) and 3 (Essential to investigate). This last label denotes attention only. Neither requirement checks nor the mandate can change here.
- **FR-003** Apply weights to one of four mutually exclusive results per criterion. Sum favorable and contrary weights separately. Show conflicting and unknown weights beside them. Explain attention as favorable weight minus contrary weight. Never count multiple passages twice or give negative weight to a missing answer. A company with no relevant active judgment is unassessed, with no numerical rank. A conflict alone displays a zero balance with the conflicting weight and an invitation to compare the accounts. In the optional comparison list, order assessed companies by descending difference, preserve existing order on ties and list unassessed companies separately. State how many companies are included and distinguish incomplete coverage.
- **FR-004** A judgment needs one criterion and its original meaning and scope, an exact company association, an explicit direction and a dated source passage. Use only a saved, verified observation for an official statement. For personal entries require a source description, source type, exact public HTTPS citation without private parameters, a literal quotation and consultation date, with an optional earlier publication date. Show who recorded it. Render all text literally. No access to other notes, model, email or file content.
- **FR-005** A review must identify the goal, employer when applicable, changed criteria or evidence, resulting totals and unresolved items. Only the exact reviewed action can commit. Keep a checkable operation identity before dispatch. A stale revision, duplicate intent with changed content, different applicant, changed employer or changed cited record cannot overwrite the current version.
- **FR-006** Provide chronological assessment and priority history including withdrawals and superseded sources. Only an unchanged criterion identity, literal meaning, scope and evidence can carry forward, including through an importance-only change. Removing and recreating the same wording cannot silently inherit a judgment.
- **FR-007** Keep keyboard order, visible focus, employer and goal context, useful headings, explicit return and deliberate draft handling. Entry focuses the comparison heading. Back restores the correct opener when current. Keep the comparison separate from Private note and Prepare. Passive changes never reclaim focus, selection or scroll.
- **FR-008** Revalidate applicant ownership and the exact pristine or compatible history before rendering, accepting a review, saving, checking or returning. Keep a prior workspace usable on the updated app. Before the first save, disclose that earlier builds cannot open a shelf with saved priorities. Cancelling leaves the original compatible. After saving, the earlier build must refuse the changed shelf without rewriting it. Never use an unrelated or recreated file to infer absence. Never mutate the original shelf on first passive inspection. A separately stored extension head and its history must be present together and match. Missing history, a missing head or a shortened tail blocks Check and Save.
- **FR-009** A score directs attention only. Changed ranking must not grant contact, alter mandatory requirements, change exclusions, trigger preparation or affect a queued submission.

### Key entities

- A **priority revision** is a goal’s ordered set of criterion identities, text, scopes and weights at a deliberate save.
- A **judgment** connects one criterion to a passage for this company and records a direction. Its source is either a selected original observation or an attributed quotation recorded by the person.
- An **assessment** shows the result for a company association at a particular priority revision and evidence revision. A prior assessment is read with the dates and criteria that produced it.

## Success Criteria

- **SC-001** Across two goals and three associations after restart, both criteria histories, all associations and all source passages match their original owners. Zero unrelated disclosures or passive writes.
- **SC-002** With four criteria weighted 3, 2, 1 and 2, demonstrate respectively favorable, contrary, conflicting and unknown outcomes. Show the four totals 3, 2, 1, 2 and attention +1. Increase the second weight to 3. Show attention 0, keep the earlier +1 and preserve the other goal's result. Repeat with a team filter and an unavailable source. Save a weight change while the original is unavailable, confirm the same observation again and reopen. Preserve the three results separately.
- **SC-003** A lost acknowledgement followed by Check on the original operation yields one saved revision. A stale confirmation, absent goal, changed applicant and unsupported history yield no additional revisions or newly disclosed passages.
- **SC-004** Complete the keyboard path at 960 × 700 and 600 × 480 with ordinary and doubled text across both themes. Every control remains reachable. Source quotations and links wrap. Verify the review, outcome and return through the actual accessibility service. Recheck the independent note, drafts, application and source paths.

## Assumptions

An attributed quotation is a local account supplied by the user. It carries no automatic trust or permission. This delivery does not retrieve new sources, run a model or let an Agent save a judgment. Later research connectors and broader scopes must preserve the same attribution and review rules. No production service or real employer is required to exercise this behavior.
