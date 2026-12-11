# Feature Specification — Inspect a saved campaign CV

**Feature branch** `inspect-saved-campaign-cv` | **Created** 2026-12-11 | **Status** Draft for independent review

**Input** [Inspect a saved campaign CV](https://github.com/Ejupi-Labs/kareero-harness/issues/44) for [tailored application materials](https://github.com/Ejupi-Labs/kareero-harness/issues/33).

## Scope and Outcome

A person can inspect the complete rendered pages and ordered readable text of one confirmed saved, generated, plain, photo-free DOCX CV. From its receipt or exact entry in **Document review history**, they can record their own decision and reopen the same version, attempt, evidence and last confirmed progress after a restart. The exact retained review supplies the expected content for that file.

The feature ends at the person's decision for that saved file. Editing and saving a correction follow the existing editor and Save contracts. Letter and photo handling, inspecting imported originals, packet selection and changes, sending, automatic review, delegated repair and application authority are outside this scope. [Generated material custody](../career-campaign-documents/contracts/generated-campaign-materials.md#native-review-and-custody)

## User Scenarios & Testing

### User Story 1 — Resolve the exact saved version (P1)

A person opens **Inspect exported CV** from a confirmed Save receipt or the exact saved CV entry in goal history. They can identify the file even when a newer export has the same name or the old opportunity has lost eligibility.

**Why this priority.** The source and file must agree before the app can compare or present evidence for them.

**Independent test.** Compare both routes with the native saved receipt and retained bytes. Open the superseded version after changing eligibility and test wrong-scope, unreadable and legacy entries. Use [exact binding and passive open](acceptance.md#exact-binding-and-passive-open).

- Given a matching saved generated CV, either route shows the same filename, version and inspection status. With no inspection record it shows **Uninspected**. Opening or reopening only reads.
- Given a pending save or missing, unreadable or conflicting required binding, inspection stays **Unconfirmed**. A readable old receipt remains available. A newer review or duplicate filename cannot supply missing evidence.

### User Story 2 — Compare content and review every actual page (P1)

A person starts an inspection explicitly, checks the rendered pages against the retained review and records either a completed review or an incomplete review with a reason. Text comparison and page availability are visible before a human decision.

**Why this priority.** Readable extraction can survive a defect in the visible page.

**Independent test.** Use separately authored short and unseen naturally flowing multipage CVs from ordinary review and Save. Compare the DOCX and every preview page to independent expectations and use the distinct clip control. Use [content and page fidelity](acceptance.md#content-and-page-fidelity) and [keyboard and human decision](acceptance.md#keyboard-and-human-decision).

- Given complete matching content and attributed pages, the person can traverse every page by keyboard, inspect uncertain lines and complete each visual check. **Mark this version reviewed** is available only with all evidence and checks complete and no unresolved blocker.
- Given a visible defect with intact extracted text, record the affected page or section and keep the review incomplete or return to the editor. Reaching the final page or seeing both evidence messages leaves the human decision open.

### User Story 3 — Return after interruption or retry (P1)

A person reopens the original version after a restart, checks an interrupted confirmation by its own operation and can explicitly inspect the original bytes again when retry is available.

**Why this priority.** Progress, defects and decisions must remain attributable through a restart, late response or replacement.

**Independent test.** Interrupt evidence and decision writes, restart normally, check the exact operation, retry and save a replacement. Use [interruption, retry and cold return](acceptance.md#interruption-retry-and-cold-return).

- Given a confirmed prior stage, page check or decision, a cold read recovers it at its original identity. If the current evidence cannot be confirmed, the last confirmed state is still identified as historical and review cannot advance.
- Given a retry or replacement, the person sees its separate status. The original findings and decision remain available through their original identity even when both files or outputs have equal bytes.

### Edge Cases

- Blank or extra pages, missing or reordered content, missing final text, uncertain ordering, ambiguous source mapping, unattributed output, and incomplete or unavailable evidence prevent completion. An observed defect and a missing observation are distinct outcomes.
- Where a required source is unknown, explain what remains unconfirmed and how to recover. Where approved required content is proven missing or defective, correction and a separately saved version are needed.
- A failed, interrupted or unsupported render leaves the last confirmed stage and its reason. Preserve validated text evidence when layout evidence is incomplete.

## Requirements

### Functional Requirements

- **FR-001 — Exact saved binding.** Native code MUST resolve the exact goal, typed campaign opportunity or retained Panta context, saved assessment, official observation and selection revision, material operation and review digest, generated origin and file version, filename, format, byte count and SHA-256. Include retained draft revision and lineage when present. Match the retained document to the retained review and its original bytes. History MUST resolve superseded versions from retained ownership independently of current eligibility. [Saved version binding](contracts/saved-cv-inspection.md#saved-version-binding)
- **FR-002 — Passive authority and compatibility.** Opening from a receipt or history, reopening evidence and checking a pending decision MUST be passive. Retain inspection attempts, page evidence and decisions in separate versioned app-owned state. Preserve guarded material and document data, prior receipts and source state without backfill. Confirmed absence of an inspection record for a valid saved version means **Uninspected**. An existing unreadable record or a lookup whose outcome cannot be established means **Unconfirmed**. [Local boundary](contracts/saved-cv-inspection.md#local-boundary)
- **FR-003 — Independent ordered content and required coverage.** Before conversion the system MUST compare ordered DOCX paragraphs and their retained provenance against this review. Reconcile all independently decoded page text with the full ordered review, including repeated groups, accents, punctuation and the final passage. Only documented, unambiguous canonical composition and natural wrap or page break equivalences are allowed. The system MUST prove the approved name, contact information and essential sections with identifiable bound source roles or explicit confirmation tied to that review, then show that they survive in the file and pages. An omission requires correction. Unknown coverage or unresolved mapping blocks completion. [Content and coverage](contracts/saved-cv-inspection.md#content-and-coverage)
- **FR-004 — Attributable render and page evidence.** Every attempt MUST bind exact input, renderer, independent decoder, effective fonts, fresh output, ordered page identities, comparison and last confirmed stage. Use the actual page set with no prescribed page count or golden personal image. Distinguish **Extracted text matches this saved version**, **Pages ready for review** and **Layout review incomplete**. Unsupported configuration, missing or partial pages and absent evidence cannot support completion. [Attempt and page evidence](contracts/saved-cv-inspection.md#attempt-and-page-evidence)
- **FR-005 — Accessible page inspection.** The view MUST show filename and version, **Page N of M**, whole-page fit, zoom, pan and named page controls, usable by keyboard. Provide ordered selectable page text. For an ambiguous line present the real page, the full expected passage and the selectable text for comparison. Describe any unverified location honestly. Use a focusable inspection heading, polite loading and result status, and restore focus on return. [Page review and decision](contracts/saved-cv-inspection.md#page-review-and-decision)
- **FR-006 — Explicit human decision.** The system MUST require a person to finish the visual checks for every actual page and continuity across pages, with all blockers resolved, before **Mark this version reviewed**. Record reviewer and time against the exact attempt and evidence. Support recording a page or section defect, then offering **Return to editor** or keeping **Review incomplete** with reason and recovery. No navigation or automated comparison completes review. [Page review and decision](contracts/saved-cv-inspection.md#page-review-and-decision)
- **FR-007 — Durable recovery and isolation.** The system MUST retain prior attempts, concerns and last confirmed progress. Check an interrupted decision by its own operation before another decision. Retry inspection only on explicit request with the original bytes and a new attempt. Preserve visual progress only within the original attempt on matching exact page evidence. New or unverified output requires a fresh visual decision with verified evidence. Never transfer a decision to a retry or replacement, including equal bytes. Late results belong only to their original identity. [Recovery and compatibility](contracts/saved-cv-inspection.md#recovery-and-compatibility)
- **FR-008 — Zero external or application effects.** Inspection MUST leave drafts, letters, facts, document versions, packets, approvals, grants and existing receipts unchanged. History, open, decision, refusal, retry and cold return confer zero Save presentation, file custody or application authority. No external requests, application claims or sends occur. [Local boundary](contracts/saved-cv-inspection.md#local-boundary)

### Key Entities

- **Saved version binding** — the exact retained review, its typed opportunity, native origin, file tuple and draft lineage when present.
- **Inspection attempt and page evidence** — the stages, file and configuration identities, ordered content comparison and exact page artifacts for one explicitly started attempt.
- **Page progress, concerns and decision** — the person's confirmed checks and concerns and their explicit decision operation for that attempt's exact evidence.

## Success Criteria

### Measurable Outcomes

- **SC-001** Both entry routes resolve the same exact saved version and preserve access to a superseded receipt. Wrong bindings, pending saves and unreadable inspection records withhold confirmation. Verify native identity and compatibility in [exact binding and passive open](acceptance.md#exact-binding-and-passive-open).
- **SC-002** Every DOCX paragraph and decoded page reconciles with the independently frozen ordered review for both positive synthetic cases. The proven required content survives, and the text-preserving clip, changed order, missing content, ambiguous coverage and partial evidence controls stay incomplete. Verify with [content and page fidelity](acceptance.md#content-and-page-fidelity).
- **SC-003** Keyboard-only review covers every actual page and check, with focus return, status announcements and an honest ambiguous-line view. The complete decision contains its reviewer, time and evidence binding. The installed and portable procedures distinguish automated results from the person's decision. Verify with [keyboard and human decision](acceptance.md#keyboard-and-human-decision).
- **SC-004** Cold return restores confirmed evidence and progress, including a recorded defect and a completed decision. Interrupted decision Check, retry, late result and same-name or equal-byte replacement preserve original identities and keep protected data unchanged. The effect counts remain zero as defined in [interruption, retry and cold return](acceptance.md#interruption-retry-and-cold-return) and [authority and custody measurements](acceptance.md#authority-and-custody-measurements).

## Assumptions and Dependencies

The native material and file contracts own Save and custody. [Campaign CV editing](https://github.com/Ejupi-Labs/kareero-harness/issues/38) supplies the written draft-lineage contract where applicable. [Rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37) and [ordinary Windows launch](https://github.com/Ejupi-Labs/kareero-harness/issues/40) are prerequisites for installed Windows ARM64 evidence. Portable verification can exercise the feature contracts independently. A qualification result cannot approve a person's individual file. [Implementation plan](plan.md#dependencies-and-source-basis) · [Acceptance and evidence methods](acceptance.md)
