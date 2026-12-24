# Tasks — Record a prior application

**Inputs** — [Specification](spec.md), [plan](plan.md), [data model](data-model.md), [contract](contracts/prior-application-history.md), [walkthrough](quickstart.md) and [acceptance matrix](acceptance-matrix.md).

**Gate** — All items are planned work. Freeze the exact written candidate and obtain Architecture, Product Design and independent QA approval before changing application code. File names for new feature components below describe intended responsibility. Shared command registration and the ordinary issuer require the existing owner's agreement.

## Phase 1 — Setup

- [ ] T001 Confirm the exact approved written package and record base, toolchain, shared typed entry/issuer owners and existing follow-up/attempt baselines from `src-tauri/src/application_followup_commands.rs`, `src-tauri/src/goal_store.rs` and `src/campaign-shortlist.ts`. Preserve the unchanged prior stores and any qualification gaps. Covers FR-001, FR-002, FR-004, FR-009.
- [ ] T002 Prepare the exact synthetic fixture and effect controls in `src-tauri/src/prior_application_history/tests.rs` and `tests/application-delivery/verify_prior_application_history.py`. Give two applicant workspaces legitimate separate occurrences, A two namesakes and one real same-posting uncertain attempt. Independently record attempt, preview, receipt, effect counters and a calibrated receiver. Covers FR-002, FR-004, FR-009, SC-003, SC-005 and AC-003, AC-007, AC-011.

## Phase 2 — Foundational authority and compatibility

- [ ] T003 Resolve the approved current applicant and held profile, typed goal entry and exact selected saved occurrence in `src-tauri/src/prior_application_history/commands.rs`. Retain the shared owner's registry and keep ordinary ingress held while unavailable. Cite [OwnedPosting.ownerScope](data-model.md#owned-posting), [OwnedPosting.officialIdentity](data-model.md#owned-posting), [OwnedPosting.occurrence](data-model.md#owned-posting) and [OwnedPosting.publicReference](data-model.md#owned-posting). Covers FR-002, FR-009 and AC-005, AC-007, AC-012.
- [ ] T004 Define the additive production storage version, existing-only read and local write custody in `src-tauri/src/prior_application_history.rs`. Keep the actual attempt/follow-up and imported History paths unchanged. Compare empty, unavailable and unsupported-store behavior and the unchanged previously uncertain attempt in `src-tauri/src/prior_application_history/tests.rs`. Covers FR-004, FR-006, FR-009 and AC-003, AC-011, AC-012.

## Phase 3 — User Story 1 (P1) · Record a prior application on the saved posting

**Independent test** — From one of A's two same-title, same-employer postings, save one attributed record and revisit both. A different eligible fixture proves unknown fields and recorded history for a no-longer-actionable posting.

- [ ] T005 [US1] Add exact-selection, same-title, no-longer-actionable, known/unknown and existing-attempt preservation controls in `src-tauri/src/prior_application_history/tests.rs` and `src/campaign-shortlist.test.ts`. Covers FR-001, FR-002, FR-003, FR-004, SC-001, SC-005 and AC-001–AC-003.
- [ ] T006 [US1] Implement exact guarded report-and-receipt admission and scoped History projection in `src-tauri/src/prior_application_history.rs` and its `commands.rs`. Bind [ApplicantReport.reportId](data-model.md#applicant-report), [ApplicantReport.origin](data-model.md#applicant-report), [ApplicantReport.reportedChannel](data-model.md#applicant-report), [ApplicantReport.applicationDate](data-model.md#applicant-report), [ApplicantReport.savedAt](data-model.md#applicant-report), [ApplicantReport.currentRevision](data-model.md#applicant-report), [ApplicantReport.disposition](data-model.md#applicant-report), [ReportOperation.requestId](data-model.md#original-report-operation), [ReportOperation.frozenIntent](data-model.md#original-report-operation) and [ReportOperation.receipt](data-model.md#original-report-operation). Covers FR-002, FR-003, FR-004, FR-005 and AC-001–AC-005.
- [ ] T007 [US1] Add the exact posting **Application history** action, report summary and attributed Save form in `src/campaign-shortlist.ts` and `src/prior-application-history.ts`, with mounted control follow-through in `src/campaign-shortlist.test.ts`. Keep the existing next preparation action and access rules. Covers FR-001, FR-003, FR-004, FR-007, SC-001 and AC-001, AC-002, AC-008.

## Phase 4 — User Story 2 (P1) · Recover the exact original report after interruption

**Independent test** — Withhold an original Save acknowledgement after durable admission and recover the same report. In two further lost-response fixtures restart both native and renderer lifetimes before Check. Distinguish the exact unresolved original beside a later equal report from the exact original proved absent and fenced against late commit before deliberate retry. Compare warm, cold, foreign-scope and route/focus behavior.

- [ ] T008 [P] [US2] Stage durable withheld acknowledgement, matching request, changed payload and crossed applicant/goal in `src-tauri/src/prior_application_history/tests.rs`. In separate AC-006 fixtures record fresh native and renderer lifetimes for an unresolved original beside a later equal report and an original positively absent from its own authoritative scope. Observe exact original request/intent recovery or hold, empty History without inference, and a delayed continuation of the earlier invocation that cannot commit once fenced. Include write-before-return authority withdrawal and exact cold readback. Covers FR-002, FR-005, FR-006, SC-002, SC-003 and AC-004–AC-007, AC-012.
- [ ] T009 [US2] Implement original passive cold Check, settled exact absence authority and a fence against late commit by the earlier invocation before allowing any deliberate exact-request retry in `src-tauri/src/prior_application_history.rs` and its `commands.rs`. Project [ReportOperation.readDisposition](data-model.md#original-report-operation) from [ReportOperation.requestId](data-model.md#original-report-operation), [ReportOperation.frozenIntent](data-model.md#original-report-operation) and [ReportOperation.receipt](data-model.md#original-report-operation). Covers FR-005, FR-006, SC-002, SC-003 and AC-004–AC-007, AC-012.
- [ ] T010 [US2] Bind the named **Check this report**, cold recovery of the original request and frozen intent or hold, retained form values, named outcomes and owned result/Back focus in `src/prior-application-history.ts` with mounted stale reply, focus and selection controls in `src/prior-application-history.test.ts`. Hold a replacement Save while the original is unresolved. After restart do not infer an operation or retry automatically. Allow a deliberate same-intent retry only after exact positive absence and the earlier-invocation fence. Covers FR-006, FR-007, SC-004 and AC-004, AC-006, AC-008, AC-012.

## Phase 5 — User Story 3 (P2) · Correct an attributed original

**Independent test** — Change known values on the original posting, challenge a stale correction, withdraw the mistaken posting's report, then create a separately attributable report on the intended posting. Verify the unchanged original attempt and receipt after cold reopen.

- [ ] T011 [P] [US3] Add competing correction, repeated withdrawal and distinct replacement controls in `src-tauri/src/prior_application_history/tests.rs` and mounted unsaved Back/edit controls in `src/prior-application-history.test.ts`. Covers FR-004, FR-005, FR-008, SC-004 and AC-009–AC-011.
- [ ] T012 [US3] Add explicit native correction and withdrawal with expected revision, immutable origin and exact request custody in `src-tauri/src/prior_application_history.rs` and its `commands.rs`. Bind [ReportRevision.change](data-model.md#report-revision), [ReportRevision.attributedAt](data-model.md#report-revision), [ApplicantReport.currentRevision](data-model.md#applicant-report) and [ApplicantReport.disposition](data-model.md#applicant-report). Covers FR-004, FR-005, FR-008, SC-004 and AC-009, AC-010.
- [ ] T013 [US3] Wire **Correct report** and deliberate withdrawal from the exact selected posting in `src/prior-application-history.ts`. Keep the original attribution recoverable, require a separate Save from the intended posting, and preserve the ordinary attempt. Covers FR-007, FR-008 and AC-009–AC-011.

## Phase 6 — Ordinary qualification

- [ ] T014 Execute `tests/application-delivery/verify_prior_application_history.py` through the registered ordinary desktop path after the native issuer is qualified. Bind renderer, native cold reads, preserved attempt/preview/receipt state and independent positive calibration and zero counted effects to the exact candidate. Keep controlled evidence separately attributable. Covers FR-001–FR-009, SC-001–SC-005 and AC-001–AC-012.
- [ ] T015 Apply the [constitution](../../.specify/memory/constitution.md) and [release qualification guide](../release-qualification-guide) to the exact assembled revision and verified artifact. Obtain scoped implementation-lead, Architecture, Design and independent QA acceptance before merge or publication. Record unqualified platform or issuer dependencies in the release evidence. Reconcile landed knowledge through the delivery owner after an authorized merge. Covers the evidence required by SC-001–SC-005.

## Dependencies and execution order

T001 precedes the isolated setup and foundational work. T002 fixture preparation can proceed while the relevant native owners settle T003, provided the fixture cannot be mistaken for an ordinary issuer. T003 and T004 precede ordinary positive use. US1 establishes the local report, US2 establishes safe original recovery, and US3 builds on both. The initial qualifying slice requires US1 and US2 together. T008 can run on a controlled fixture while renderer work proceeds on separate files; T011 can prepare cases independently once its expected revision shape has been agreed. T014 requires all three stories, the actual registered scope and evidence from the independent counter owner. T015 depends on the exact accepted verification and reviewed combined state.

## Proposed verification within T006 · Original Campaign packet

Obtain independent written review before tests or implementation. The [bounded plan](plan.md#proposed-linux-packet-reader) and [AC-003a](acceptance-matrix.md) cover this controlled part of FR-002 and FR-004. Preserve the ordinary T003, T014 and T015 gates.

- [ ] T006a [US1] Record failing tests first. Show where sequential packet Check and the supplied mail witness stop. Exercise genuine serialization under separate controlled applicants and selections, the two namesakes, held readers, contention, late refusal and cold continuity.
- [ ] T006b [US1] Implement the fixed Linux reader and packet supplier in the planned files. Keep the History-first order, independent evidence, existing pending outcome, complete packet, bounded lock and explicit qualified close. Leave all unrelated consumers and ordinary activation unchanged.
- [ ] T006c [US1] Repeat the [original comparison](quickstart.md#read-the-original-packet-with-campaign-mail) and shared-engine regressions. Record exact application and engine inputs, before and after evidence, measured limits and independent verdicts. Hold ordinary publication on any missing authority or applicable channel.

## Resolve a saved official vacancy under T003 and T006

Obtain independent review of the [planned files](plan.md#saved-official-vacancy-for-history) and [AC-003b](acceptance-matrix.md) before executable changes. This is a bounded dependency of FR-002, FR-004 and FR-009. The ordinary entry and independent release checks remain open.

- [ ] T006d [US1] Record failing controls for an independently selected posting, both saved states, missing or crossed evidence and loss during the actual page read. Keep the earlier supplied selection as a separate baseline.
- [ ] T006e [US1] Reuse the official projection. Add the fixed existing-only vacancy reader, derive the choice in the held child and keep its verification live through the original response and successful close.
- [ ] T006f [US1] Run the [offline comparison](quickstart.md#resolve-the-saved-official-vacancy), shared-reader regressions and independent fresh read. Preserve the previous report behavior in a separate joined check. Record the exact source, fixture, engine and measured limits for independent review.

## Campaign email beside personal reports

- [ ] T006g [US1] Review [AC-003c](acceptance-matrix.md) independently. Record failing native and mounted cases for the [ordinary channel result](contracts/read-the-original-campaign-email.md) before implementation. Keep the controlled packet comparisons and prior report controls separately runnable.
- [ ] T006h [US1] Implement the borrowed native projection and independently implement the personal view against the agreed response. Compare the real Linux owner and fresh reader, exact serializer and mounted decisions before granting the command.
- [ ] T006i [US1] Qualify registration and [ordinary cold return](quickstart.md#return-to-campaign-email) on the same candidate. Retain independent effect and usability evidence. Keep T014, T015 and full History qualification separate.

- [ ] T006j [US1] Cover a real two-file acceptance in isolated mail, a fresh reader, malformed and crossed receipts, unavailable originals and the checked four-field result. Preserve all uncertain fixtures. [Accepted Campaign email](contracts/read-the-accepted-campaign-email.md)
- [ ] T006k [US1] Rejoin exact pending or settled reservations in the native borrowed read and render acceptance separately from the personal report. Preserve the earlier uncertainty and guard late responses.
- [ ] T006l [US1] Verify [the accepted result](quickstart.md#return-to-an-accepted-campaign-email) using separate processes and mounted compact keyboard and pointer checks. Review the exact integrated result independently before promotion.

## Responses to applications I reported

- [ ] T006m [US3] Review [the personal response contract](contracts/record-a-response-on-a-reported-application.md) independently, then prove two distinct reports and a cold, exact interview on the second. Cover stale state, changes, interrupted replies and withdrawal.
- [ ] T006n [US3] Bind the four operations to the original owner, verify prior layouts and test registration. Exercise the private form, timeline, retries through Check, keyboard and pointer in the actual History view.
- [ ] T006o [US3] Verify independent visual and functional acceptance in the installed app with no mailbox. Compare untouched originals, adjacent jobs and the separate accepted Campaign email path.
