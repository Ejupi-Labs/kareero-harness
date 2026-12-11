# Tasks for keeping the approved CV original

Use the [specification](spec.md#keep-the-original-in-delegated-gmail-approvals), [delegated Gmail contract](contracts/delegated-gmail-mandate.md) and [implementation plan](plan.md). The tasks are ordered for the future implementation and qualification assignment.

## Phase 1 — Review prerequisites

- [ ] T001 Version the specification package and record independent QA's approval of the exact specification and contract before code. Resolve findings from the requirements checklist and retain the approved identities for implementation and verification. [Review and handoff](plan.md#review-and-handoff), [requirements checklist](checklists/requirements.md).

## Phase 2 — Shared verification inputs

- [ ] T002 Prepare isolated synthetic controls with attested exact tuples and current facts, including the individually valid generated CV, a valid original, a same-name version, a legacy provided record, and separate missing, changed and unverified members. Establish the baseline attempt, shared reservation and submission counters. [Verification matrix](plan.md#verification), [campaign fixtures](../../src-tauri/src/campaign/tests.rs), [document custody cases](../../src-tauri/src/career_documents.rs#L935).

## Phase 3 — Choose and bind one original

A person can select and confirm one imported version for either approved employer scope. Verify by direct native entry and the mounted selector with identical names and distinct versions.

- [ ] T003 [US1] Add native regression cases for the exact provenance and tuple at review, authorization and final pre-claim in each employer scope. Exercise a direct generated draft and compatible legacy records with valid generated provenance at the later gates. Isolate each negative from other refusals and measure zero new claim and submission deltas. [Campaign cases](../../src-tauri/src/campaign/tests.rs), [worker cases](../../src-tauri/src/goal_agent/gmail_mandate/worker.rs#L542).
- [ ] T004 [US1] Enforce native `DocumentOrigin::Provided` and the exact reviewed member in the existing review, authorization and worker check sequence. Preserve the shared binder and material authority for individual review, request replay and both employer checks. [Review and authorization](../../src-tauri/src/goal_agent/gmail_mandate.rs), [worker claim](../../src-tauri/src/goal_agent/gmail_mandate/worker.rs), [shared packet binder](../../src-tauri/src/campaign_document_packet.rs#L331).
- [ ] T005 [US1] Add renderer cases for paginated eligible choices, exact tuple and native review matching, same-name accessible options, scope changes, empty and unavailable status, and keyboard focus during setup, review, refusal and return. [Gmail renderer cases](../../src/campaign-gmail-mandate.test.ts), [execution cases](../../src/campaign-gmail-execution.test.ts).
- [ ] T006 [US1] Project native eligibility and metadata into the Gmail picker and review. Keep the selected version and details through scope changes and show available recovery with accessible names, feedback and focus. [Native list](../../src-tauri/src/career_document_commands.rs#L83), [document custody](../../src-tauri/src/career_documents.rs), [approval renderer](../../src/campaign-gmail-mandate.ts).

## Phase 4 — Recover a held approval and inspect prior attempts

A person can read earlier choices and receipts and explicitly review a replacement for new work. Verify through status and cold return with a blocked file and a prior accepted or uncertain attempt.

- [ ] T007 [US2] Exercise compatible prior approvals, held saved choices and exact replays. Verify pre-claim control fences, preserved settlement after claim, no fallback, stale or absent file recovery by fresh explicit review, stable cap/history and accepted, uncertain and legacy readback from a fresh process. [Worker regression cases](../../src-tauri/src/goal_agent/gmail_mandate/worker.rs#L542), [native cold reader](../../src-tauri/src/campaign/network_journey.rs#L309).
- [ ] T008 [US2] Present the native hold and recovery action while keeping recorded file and attempt details readable. Preserve existing approval state and background readiness distinctions and restore focus through Run settings and the normal session entry. [Approval renderer](../../src/campaign-gmail-mandate.ts), [execution status](../../src/campaign-gmail-execution.ts), [execution tests](../../src/campaign-gmail-execution.test.ts), [session entry tests](../../src/agent-session.test.ts).

## Phase 5 — Qualify and review the combined candidate

- [ ] T009 Run the native campaign, shared custody and renderer regressions and the approved controlled receiver journeys for individual, fixed-employer and future-employer delivery with acknowledgement and loss. Corroborate exact tuples and bytes, claim and transport counts, and cold receipts independently using the candidate binary. [Verification](plan.md#verification), [approved receiver driver](../../tests/application-delivery/run_campaign_network.py).
- [ ] T010 Exercise the installed synthetic selection, refusal and recovery flow. Record the observed names, statuses, focus, exact file and approval binding, and independently counted effects. Obtain Product Design's installed-interaction review against the identified artifact. [Verification](plan.md#verification), [execution status contract](contracts/delegated-gmail-mandate.md#execution-status-in-gmail-approvals).
- [ ] T011 Tie both implementation leads' reviews, Architecture's compatibility and recovery assessment, Product Design's review and independent QA's combined verdict to the exact assembled candidate and evidence. Resolve findings and recheck live candidate identities at merge. [Review and handoff](plan.md#review-and-handoff), [constitution](../../.specify/memory/constitution.md#iv-independent-acceptance).

## Dependencies

T001 gates all implementation and test work. After T002, add the native checks before the renderer adopts their projection. Use the resulting approved binding in the recovery cases, then qualify the complete change after T008. Complete the independent receiver and installed checks before the final combined verdict. The picker, both employer scopes and readback ship together as one original-file correction.
