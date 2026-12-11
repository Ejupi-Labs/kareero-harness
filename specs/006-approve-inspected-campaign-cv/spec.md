# Feature Specification · Approve one inspected campaign CV

**Feature branch** approve-inspected-campaign-cv

**Created** 2026-12-11

**Status** Draft for review

**Scope source** [Approve one inspected campaign CV for a controlled email application](https://github.com/Ejupi-Labs/kareero-harness/issues/49)

## User Scenarios & Testing

### User Story 1 · Review the exact CV for one vacancy (P1)

From a selected, adopted vacancy in the Campaign shortlist or Agent session, a person opens the exact saved CV through its confirmed receipt or exact entry in Document review history. With full, currently applicable inspection evidence, **Use this CV** selects that immutable version for one application. A person preparing the packet directly and a person receiving a packet prepared for their confirmation reach the same review. Keep **Draft**, **Saved file**, **Pages inspected** and **Authorized to send** independently readable. Review shows the goal, employer, posting, complete verified CV-by-email instruction and mailbox, sender and connected account, literal subject and message, and the sole attachment. The filename, full version, inspection result, actual reviewed page count, reviewer and time identify what was inspected. **Open export** opens that exact retained version and its associated page evidence.

**Independent test.** Use an eligible synthetic Greenhouse campaign and an unchanged saved, inspected, plain DOCX. Open through both normal routes, including one prepared packet awaiting confirmation. Compare the selected inspection, packet and disclosure to native custody. Use the keyboard to open and return from the same export after a newer version exists. A same-title opportunity in a second goal cannot access the scoped selection. Compare the separately retained letter before and after the journey.

1. With exact complete applicable inspection evidence, **Use this CV** selects one CV. The person can verify the exact recipient and message before approval. The separate letter stays in their workspace, and the application message receives no text from it.
2. With absent, incomplete, unconfirmed, failed, stale, or foreign evidence, the application stays held. Show what could be verified, the reason and an available recovery action. A positively identified historical export remains readable.
3. Opening the application review or exact export focuses its heading. Returning from the export restores the exact initiating control or an actionable heading while that view still owns focus. Delayed responses respect later focus and navigation.

### User Story 2 · Decide whether this application may proceed (P2)

A person uses **Review application → Approve this application → Send approved application**. They can choose **Review later**, **Decline this application**, or revoke an unused approval. The approval is for the reviewed message, account, destination, inspected file and packet for this opportunity. If one of those changes or the opportunity authority expires before claim, the old review remains readable and the person sees what must be verified or reviewed again.

**Independent test.** Run each hold against a fresh otherwise eligible synthetic application. Independently change the file or version, inspection, material/facts, adopted publication/selection, account generation or sender, verified destination, literal message or packet. Verify zero new shared application claims, attempts and submission requests. Hold a pending Send before the protected claim and exercise expiry and both commit orders for revocation. Include a same-name or byte-identical new export and a complete generated file without a qualifying inspection.

1. **Review later** retains the unapproved review for deliberate return. **Decline this application** records the decision and leaves the disclosure readable. A later choice to proceed starts fresh review. Neither creates authority.
2. **Revoke approval** offers **Keep approval** and **Confirm revocation**. Confirmation that commits first prevents the original Send. If claim commits first, its attempt retains the original authorization and can settle under the existing transport rules. The person can read the durable result in either order.
3. A change to the application disclosure requires fresh review and approval. A change that breaks the saved-version or inspection binding requires a currently valid inspection for the exact version and context before that fresh review. An expired or revoked approval never regains authority on refresh.

### User Story 3 · Recover one application after restart (P3)

After sending, a person can cold-open the exact attempt and see its original review, packet, file and inspection references. A connector acceptance is visible on the original attempt. If the reply was lost after receiver custody, the application continues to say it is uncertain until valid correlated settlement already exists. **Check this attempt** reads that attempt, and an equivalent action cannot send again.

**Independent test.** In separate profiles, freeze the expected one-file envelope independently before Send. A loopback-only receiver records the same sender, recipient, literal subject/body, attempt-derived Message-ID and exact decoded DOCX once per case. Return acceptance in one and drop the response after durable MIME receipt in the other. Cold-open the same profile and compare the exact attempt and earlier records. Check, repeat the original Send and attempt an equivalent fresh request. Expect zero additional claims, attempts or submission requests.

1. An accepted response retains the provider reference and original attempt. An independently observed MIME after a lost response does not itself settle the application's uncertain state.
2. Cold recovery works when the current account, source, inspection evidence or file is unavailable. The old disclosure remains readable with the known limits. If the original export cannot be opened, show the recorded identity and reason and keep the return operable.
3. Passive Check stays on the exact attempt. Another goal, eligible review or later file cannot replace its disclosure or retry its submission.

### Edge Cases

- A byte-identical replacement version, newer draft, renamed file, incomplete inspection, same-title posting, and a publication with a form, extra attachment, other answers or ambiguous mailbox each exercise a separate boundary.
- A prepared review with no explicit approval, inspection, open, passive read or deferred decision cannot advance an application to claim.
- A source unavailable for current action and a prior fully retained historical receipt can coexist. An unavailable original, file or provider outcome is displayed as the measured state.
- A confirmed local refusal before transport after a durable claim yields zero submission requests and retains that attempt. An uncertain claim cannot be turned into permission to retry.

## Requirements

### Functional Requirements

- **FR-001 · Scope and entry.** Support one person-operated application for one saved, adopted and currently eligible Greenhouse campaign opportunity, including permitted campaign assessment-only adoption. Reuse the shortlist and Agent routes and a prepared packet awaiting the person's decision. Use the exact confirmed material receipt or exact retained history anchor, with the typed opportunity and selected version resolved natively.
- **FR-002 · Exact file and inspection.** For the scoped generated CV, require one native Generated, plain DOCX CV member with the photo off and an exact supported Save-time lineage and complete, currently applicable inspection. Bind native version, filename, byte count and SHA-256, material operation and review digest, draft and fact revisions, generation and renderer policies, actual page and ordered text results, and the explicit inspection decision. At packet admission and present/save, individual review, approval and protected claim, verify the scope, full binding and actual retained file. An older packet, omitted inspection reference or direct native command cannot confer this authority.
- **FR-003 · Literal disclosure.** Verify that the exact current Greenhouse publication contains a complete, unambiguous English CV-only email instruction using native evidence. Review the exact employer, posting, instruction and sole mailbox, the verified sender and account generation, literal subject/body, a single CV version and its inspection. Present an exact **Open export** from review and history. Apply native Gmail attachment limits and keep the separately saved letter and its wording out of the envelope.
- **FR-004 · Person-operated decisions.** Keep review, approval and Send separate. Persist defer, decline and confirmed revocation without transport and without freeing any committed claim. Bind approval to the exact review and to the captured campaign or retained adoption authority expiry, shown to the person. Check expiry and revocation when approval or claim would commit. A newer active authority cannot extend the prior approval. Verify the currently authorized scope, account, destination, disclosure and file at each applicable action.
- **FR-005 · One claim and one exact envelope.** Use existing cross-goal and channel claim arbitration. Serialize approved, unexpired and unrevoked authority with the local claim and consume it once. Preserve versioned packet, inspection and exact application references on the committed attempt before external I/O. Submit only the already verified attachment bytes with the reviewed sender, recipient, literal message and attempt-derived Message-ID. An exact replay and a fresh equivalent request cannot repeat the claim or transport.
- **FR-006 · Passive history and accessible recovery.** Keep the exact original review, packet and attempt readable after restart, change or source loss. Preserve existing receipts, digests and absent legacy fields. Provide actionable case-specific holds and keyboard-operable recovery with a meaningful focus target and polite status. Passive Check reads the exact local attempt without creating authority, writes, model/provider calls or submissions. A retained successful inspection by itself cannot authorize application action.
- **FR-007 · Separate authorities and evidence.** Leave fixed imported-original mandates bound to their exact native Provided version and leave unrelated reviewed packet paths under their current contracts. This workflow excludes batch, future generated-file authority, generated-letter delivery, mailbox lookup for uncertainty and real recipient qualification. Measure accepted and receiver-read-then-dropped acknowledgement in separate synthetic loopback cases with independently frozen expectations.

### Key Entities

- **Inspected CV binding** identifies the exact native file, reviewed material, Save-time lineage, scoped source, attributable inspection result and responsible decision.
- **Individual reviewed packet and application** retain the one member, exact account and disclosure, and explicit decision history. A review or inspection is independently readable without authorizing transport.
- **Application attempt** records the consumed authority, shared claim, frozen references, deterministic Message-ID and current observed settlement of exactly one attempt.

## Success Criteria

### Measurable Outcomes

- **SC-001** Both normal routes and a prepared confirmation expose the same exact one-file review and bound pages. Verify disclosed values, keyboard focus, readable status, separate letter custody and a foreign same-title control.
- **SC-002** All fresh authority and material hold controls yield zero new shared claims, attempts and submission requests before claim. Confirm explicit defer, decline, revoked-before-claim, expired-at-claim and both revocation race orders. Verify stale focus and no fallback to another review.
- **SC-003** The two controlled receiver cases each observe one new durable claim before one submission and independently verify the complete MIME and exact attachment against a pre-transport native copy. Record one accepted result and one uncertain result after real receiver custody, with sender identity lookups counted separately.
- **SC-004** Cold readback correlates exact reviews, packets, attempts, file and inspection across current source/account loss. Check, restart, exact repeat and fresh equivalent action add zero claims, attempts and submissions. Earlier accepted and uncertain receipts and fixed-original controls retain their original bindings.
- **SC-005** Qualify the exact candidate through mounted, native and applicable installed tests. Report archive, process and platform identity, observed keyboard and option semantics, exact byte measurements, separate receiver counters and unavailable platform evidence. A native or synthetic receiver pass alone cannot close an installed requirement.

## Assumptions

The [saved CV inspection decision](https://github.com/Ejupi-Labs/kareero-harness/blob/729cb61352747b606a08e8a1310160ac4576fd03/specs/inspect-saved-campaign-cv/contracts/saved-cv-inspection.md) and [fixed imported-original boundary](https://github.com/Ejupi-Labs/kareero-harness/blob/262dbacf7fc1298085e49f72bfeb9f10eba07068/specs/persistent-campaigns/contracts/delegated-gmail-mandate.md) are reviewed written inputs. Native implementation of the inspection boundary is an integration dependency. Use a positively proven unchanged retained export to verify this contract before an edited export is available. The [wider controlled delivery issue](https://github.com/Ejupi-Labs/kareero-harness/issues/34) owns broader occupations, markets, profile count and future delegation.
