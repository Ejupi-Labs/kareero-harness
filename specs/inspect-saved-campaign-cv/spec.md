# Feature Specification — Inspect a saved campaign CV

**Feature branch** `inspect-saved-campaign-cv` | **Created** 2026-12-11 | **Status** Draft for independent review

**Input** [Inspect a saved campaign CV](https://github.com/Ejupi-Labs/kareero-harness/issues/44) for [tailored application materials](https://github.com/Ejupi-Labs/kareero-harness/issues/33).

## Scope and Outcome

A person can inspect the complete rendered pages and ordered readable text of one confirmed saved, generated, plain, photo-free DOCX CV. From its receipt or exact entry in **Document review history**, they can record their own decision and reopen the same version, attempt, evidence, last viewed page and last confirmed progress after a restart. The exact retained review supplies the expected content for that file.

The feature ends at the person's decision for that saved file. Editing and saving a correction follow the existing editor and Save contracts. Letter and photo handling, inspecting imported originals, packet selection and changes, sending, automatic review, delegated repair and application authority are outside this scope. [Generated material custody](../career-campaign-documents/contracts/generated-campaign-materials.md#native-review-and-custody)

## User Scenarios & Testing

### User Story 1 — Resolve the exact saved version (P1)

A person opens **Inspect exported CV** from a confirmed file receipt, including the immediate receipt the draft editor shows after file Save or Check, or from the exact saved CV entry in goal history. They can identify the file even when a newer export has the same name or the old opportunity has lost eligibility.

**Why this priority.** The source and file must agree before the app can compare or present evidence for them.

**Independent test.** Compare the receipt and history routes with the native saved receipt and retained bytes before and after draft supersession. Change eligibility and test wrong-scope, unreadable, malformed and legacy entries. Use [exact binding and passive open](acceptance.md#exact-binding-and-passive-open).

- Given a matching saved generated CV, either route shows the same filename, version, Save-time lineage or confirmed legacy absence, and inspection status. With no inspection record it shows **Uninspected**. Opening or reopening only reads.
- Given a pending save or missing, unreadable or conflicting required binding, inspection stays **Unconfirmed**. A readable old receipt remains available. A newer review or duplicate filename cannot supply missing evidence.

### User Story 2 — Compare content and review every actual page (P1)

A person starts an inspection explicitly, checks the rendered pages against the retained review and records either a completed review or an incomplete review with a reason. Text comparison and page availability are visible before a human decision.

**Why this priority.** Readable extraction can survive a defect in the visible page.

**Independent test.** Use separately authored short and unseen naturally flowing multipage CVs from ordinary review and Save. Compare the DOCX and every preview page to independent expectations and use the distinct clip control. Use [content and page fidelity](acceptance.md#content-and-page-fidelity) and [keyboard and human decision](acceptance.md#keyboard-and-human-decision).

- Given complete matching content and attributed pages, the person can traverse every page by keyboard, inspect uncertain lines and complete each visual check. **Mark this version reviewed** is available only with all evidence and checks complete and no unresolved blocker.
- Given a visible defect with intact extracted text, access its finding by keyboard or screen reader, visit its verified page and compare ordered page text with the full expected passage. Keep the review incomplete or explicitly return to the editor for the original opportunity. Reaching the final page or seeing both evidence messages leaves the human decision open.

### User Story 3 — Return after interruption or retry (P1)

A person reopens the original version after a restart, checks an interrupted Start, Retry or decision by its own operation and can explicitly inspect the original bytes again when retry is available.

**Why this priority.** Progress, defects and decisions must remain attributable through a restart, late response or replacement.

**Independent test.** Interrupt evidence and decision writes, restart normally, check the exact operation, retry and save a replacement. Use [interruption, retry and cold return](acceptance.md#interruption-retry-and-cold-return).

- Given confirmed prior progress, a cold read recovers it at its original identity and focuses the inspection heading with the last viewed page restored. Visits confer zero check credit. If the page or evidence cannot be confirmed, announce an operable fallback, retain earlier progress as historical and hold completion.
- Given an active attempt, unknown outcome or uncertain cleanup for the same saved version, a fresh Start from another or stale view resolves to the original attempt or is refused. The original Start stays recoverable and Check remains passive.
- Given a retry or replacement, the person sees its separate status. The original findings and decision remain available through their original identity even when both files or outputs have equal bytes.

### Edge Cases

- Blank or extra pages, missing or reordered content, missing final text, uncertain ordering, ambiguous source mapping, unattributed output, and incomplete or unavailable evidence prevent completion. An observed defect and a missing observation are distinct outcomes.
- Where a required source is unknown, explain what remains unconfirmed and how to recover. Where approved required content is proven missing or defective, correction and a separately saved version are needed.
- A failed, interrupted or unsupported render leaves the last confirmed stage and its reason. Preserve validated text evidence when layout evidence is incomplete. Output from an ended attempt cannot advance that stage, even when it arrives for the same attempt.

## Requirements

### Functional Requirements

- **FR-001 — Exact saved binding.** Native code MUST resolve the exact goal, typed campaign opportunity or retained Panta context, saved assessment, official observation and selection revision, material operation and review digest, generated origin and file version, filename, format, byte count and SHA-256. Use a shared passive adapter under current v1 and upgraded editor guards for the confirmed receipts, including immediate draft file Save or Check, and exact history. Resolve frozen Save-time draft lineage before and after supersession. Only positive historical proof of absence permits the legacy route. Later draft takeover cannot supply lineage for an earlier Save. Match the retained document to the retained review and its original bytes. History MUST resolve superseded versions from retained ownership independently of current eligibility. An unreadable or malformed exact claim stays unconfirmed even with a readable receipt. [Saved version binding](contracts/saved-cv-inspection.md#saved-version-binding)
- **FR-002 — Passive authority and compatibility.** Opening from a receipt or history, reopening evidence, reading a page and checking an inspection operation MUST be passive. Retain inspection attempts, page evidence and decisions in separate versioned app-owned state. Preserve guarded material and document data, prior receipts and source state without backfill. Confirmed absence of an inspection record for a valid saved version means **Uninspected**. An existing unreadable record or a lookup whose outcome cannot be established means **Unconfirmed**. [Local boundary](contracts/saved-cv-inspection.md#local-boundary)
- **FR-003 — Independent ordered content and required coverage.** Before conversion the system MUST compare ordered DOCX paragraphs and their retained provenance against this review. Reconcile all independently decoded page text with the full ordered review, including repeated groups, accents, punctuation and the final passage. Only documented, unambiguous canonical composition and natural wrap or page break equivalences are allowed. The system MUST prove the approved name, contact information and essential sections with identifiable bound source roles or explicit confirmation tied to that review, then show that they survive in the file and pages. An omission requires correction. Unknown coverage or unresolved mapping blocks completion. [Content and coverage](contracts/saved-cv-inspection.md#content-and-coverage)
- **FR-004 — Attributable render and page evidence.** Every attempt MUST bind exact input, the approved actual local Writer and independent decoder, verified effective fonts, fresh output, ordered page identities, comparison and last confirmed stage. Refuse absent, substituted or unverified components or fonts. Use isolated, owned execution with a deadline. Accept output only after freshly resolving the exact native scope, rechecking native provenance and rehashing the actual retained original separately from the staged copy. An unavailable or inconsistent native source holds completion and preserves prior evidence, even with intact staged bytes and pages. Distinguish **Extracted text matches this saved version**, **Pages ready for review** and **Layout review incomplete**. [Attempt and page evidence](contracts/saved-cv-inspection.md#attempt-and-page-evidence)
- **FR-005 — Accessible page inspection.** The view MUST show filename and version, **Page N of M**, whole-page fit, zoom, pan, named keyboard-operable controls and ordered selectable page text. Expose each finding to keyboard and screen-reader users with check state, reason, verified page or section when known, and recovery. Provide keyboard navigation from a verified finding to its actual page with the full expected passage and ordered page text. Announce unknown locations as unverified. Restore the last viewed page for matching attempt and evidence without crediting its checks. Announce an operable fallback for a missing or mismatched page. Focus the inspection heading on entry and restore focus when leaving. [Page review and decision](contracts/saved-cv-inspection.md#page-review-and-decision)
- **FR-006 — Explicit human decision.** The system MUST require all visual checks for every actual page, continuity across pages and resolved blockers before **Mark this version reviewed**. Revalidate exact checks, blockers and evidence at durable settlement. A same-attempt change that wins blocks stale completion. A winning decision retains its exact evidence. At confirmation and cold readback show the exact version, all N actual pages reviewed, reviewer and time. Support recording a defect with reason and recovery. Explicit **Return to editor** resolves the originally inspected typed opportunity through the guarded route or reports it unavailable. No implicit switching or adoption occurs. [Page review and decision](contracts/saved-cv-inspection.md#page-review-and-decision)
- **FR-007 — Durable recovery and isolation.** Start and Retry MUST have recoverable operation identities and native idempotent admission. At the native boundary for the exact saved version, a competing fresh Start ID from another or stale view MUST resolve to the existing attempt or be refused while the attempt is active or unresolved or applicable cleanup is uncertain. Preserve the original operation and admit no second attempt or conversion for the fresh ID. Check or exact replay of either original action cannot create a second attempt or conversion after a lost reply. Check and reopen start zero renders. Retry is explicit, uses the verified original bytes and preserves prior attempts. Fence evidence when an attempt ends and establish known exit or positive containment before retry. A late render result for an ended attempt cannot advance its last confirmed stage. Check the original decision by its own operation before another decision, and preserve its committed outcome when the reply arrives late. Checks and decisions stay bound to the exact attempt and evidence, including across equal-byte replacements. [Recovery and compatibility](contracts/saved-cv-inspection.md#recovery-and-compatibility)
- **FR-008 — Zero model, provider or application effects.** Inspection MUST preserve drafts, letters, facts, document versions, packets, approvals, grants and existing receipts. Require and count zero local model, remote model and provider calls separately at both desktop and native boundaries, independently of outbound network requests, grants, application claims and sends. Apply the same rule to pre-conversion comparison, role confirmation, page inspection and all passive, retry and recovery paths. Inspection confers zero Save presentation, file custody or application authority. [Local boundary](contracts/saved-cv-inspection.md#local-boundary)

### Key Entities

- **Saved version binding** — the exact retained review, its typed opportunity, native origin, file tuple and draft lineage when present.
- **Inspection attempt and page evidence** — the stages, file and configuration identities, ordered content comparison and exact page artifacts for one explicitly started attempt.
- **Last viewed page, progress, concerns and decision** — a navigation position separate from credited checks, the person's confirmed checks and concerns, and their explicit decision operation for the attempt's exact evidence.

## Success Criteria

### Measurable Outcomes

- **SC-001** On the combined candidate receipt and history resolve the same exact saved version under v1 and upgraded guards and retain legacy absence through takeover. Verify the immediate draft file receipt after Save and after Check against exact history before and after draft supersession. Wrong bindings, pending saves, unreadable or malformed exact claims and unreadable inspection records withhold confirmation. An ineligible original cannot route to a different eligible opportunity. Verify with [exact binding and passive open](acceptance.md#exact-binding-and-passive-open).
- **SC-002** Every DOCX paragraph and decoded page reconciles with the independently frozen ordered review for both positive synthetic cases. The proven required content survives. The text-preserving clip, changed order, missing content, ambiguous coverage and partial evidence controls stay incomplete. Intact staged bytes and pages cannot bypass a failed post-conversion native file or provenance check. Verify configuration refusals and custody with [content and page fidelity](acceptance.md#content-and-page-fidelity).
- **SC-003** Keyboard and screen-reader review exposes each finding and check, verified location navigation and unverified location wording. Cold return restores an unchecked page with heading focus and zero credit from its visit, or announces an operable fallback. The confirmed decision and cold readback show all N actual pages of this exact version reviewed, with reviewer and time. Verify with [keyboard and human decision](acceptance.md#keyboard-and-human-decision).
- **SC-004** Lost Start and Retry replies recover the original action with one attempt and at most one conversion each, including loss before launch. With the original conversion launched, compete with a fresh Start ID in each direction between the immediate editor receipt and history after a lost Start reply and separately after unknown cleanup. Cold and stale-view readback preserve the original operation, with one admitted attempt, one conversion and passive Check. Check and reopen start no render. Both orders of a completion race preserve the winning change or decision, and a late committed reply leaves the original decision Check intact. Same-attempt late output after timeout or interruption never advances the confirmed stage. Replacements retain separate identities and all required effect counts stay zero. Verify with [interruption, retry and cold return](acceptance.md#interruption-retry-and-cold-return) and [authority and custody measurements](acceptance.md#authority-and-custody-measurements).

## Assumptions and Dependencies

The native material and file contracts own Save and custody. [Campaign CV editing](https://github.com/Ejupi-Labs/kareero-harness/issues/38) supplies the written draft-lineage contract where applicable. [Rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37) and [ordinary Windows launch](https://github.com/Ejupi-Labs/kareero-harness/issues/40) are prerequisites for installed Windows ARM64 evidence. Portable verification can exercise the feature contracts independently. A qualification result cannot approve a person's individual file. [Implementation plan](plan.md#dependencies-and-source-basis) · [Acceptance and evidence methods](acceptance.md)

Fresh written project owner and independent QA approval of this exact revised package, Architecture review and Product Design review, and a subsequent separate implementation assignment are prerequisites for code. [Constitution Check](plan.md#constitution-check)
