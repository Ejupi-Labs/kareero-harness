# Tasks · Approve one inspected campaign CV

Use the [specification](spec.md), [plan](plan.md), [contract](contracts/inspected-cv-application.md), [data model](data-model.md) and [verification guide](quickstart.md).

## Phase 1 · Integration prerequisites

- [ ] T001 Confirm the inspection owner's current proof reader, lineage, inspection version and commit-time applicability interface against its reviewed integrated implementation. Use `src-tauri/src/campaign_materials.rs` and `src-tauri/src/career_documents.rs` as native custody entry points. Confirm lock order with the inspection owner before using it. FR-002, FR-005.
- [ ] T002 Seed the unchanged retained plain DOCX with positive native Save-time lineage and complete inspection, an approved assessment-only adoption, and the earlier fixed-original and application controls through `src-tauri/src/campaign_document_packet.rs` and `src-tauri/src/goal_agent/network_mail_journey.rs`. FR-001, FR-002, FR-007.

## Phase 2 · Native record foundation

- [ ] T003 Add the versioned inspected file and packet binding in `src-tauri/src/campaign_document_packet.rs` and application references in `src-tauri/src/goal_agent/store.rs`. Reuse exact stable field encoding and add old-store round-trip, mixed origin and cross-goal containment checks. InspectedApplication.scope, InspectedApplication.file, InspectedApplication.inspection, InspectedApplication.packet, InspectedApplication.disclosure, InspectedApplication.authority, InspectedApplication.claim, InspectedApplication.settlement, InspectedApplication.readback. FR-002, FR-006, FR-007.
- [ ] T004 Implement the native origin, complete CV-only instruction and inspection checks at scoped packet Review, Present and Save in `src-tauri/src/campaign_document_packet.rs`. Reuse the evidence policy in `src-tauri/src/campaign/gmail_candidates.rs`. Test direct entry, unproven lineage, same-name and equal-byte different versions, wrong inspection generation, scope and origin, and any extra requested action. FR-001, FR-002, FR-003.

## Phase 3 · Review the exact CV for one vacancy

- [ ] T005 [US1] Wire **Use this CV**, prepared confirmation and exact **Open export** from the campaign packet and Agent application routes in `src/native-campaign-document-packet.ts`, `src/campaign-packet-row.ts` and `src/agent-session.ts`. Present recorded version, bound pages, inspection details and complete disclosure. FR-001, FR-002, FR-003, FR-006.
- [ ] T006 [US1] Cover ordinary and prepared routes, keyboard entry and return, delayed focus ownership, foreign same-title results, separate letter custody, exact historical version and held states in `src/native-campaign-document-packet.test.ts`, `src/campaign-packet-row.test.ts` and `src/agent-session.test.ts`. SC-001.

## Phase 4 · Decide whether the application may proceed

- [ ] T007 [US2] Revalidate exact scope, account generation, sender, invitation text, packet, disclosure, retained file, lineage and inspection in `src-tauri/src/goal_agent/delivery.rs` at individual review and approval. Persist defer, decline, deliberate approval and confirmed revocation, with the captured applicable authority expiry. Verify exact historical action replay and zero grants from stale or expired proof. FR-002, FR-003, FR-004.
- [ ] T008 [US2] Bind deliberate Send, final native eligibility and shared claim in `src-tauri/src/goal_agent/delivery.rs`, `src-tauri/src/goal_agent/material_claim.rs` and `src-tauri/src/goal_agent/store.rs`. Protect final current authority, consume the exact unused approval with claim, freeze attachment bytes and commit before transport in `src-tauri/src/goal_agent/providers.rs`. Preserve the existing account preflight and local proved-no-send and uncertain paths. FR-004, FR-005.
- [ ] T009 [US2] Mount decision, confirmation, expiry, passive review and changed disclosure flows with deliberate focus and no duplicate authority in `src/agent-session.ts` and `src/agent-session.test.ts`. FR-004, FR-006, SC-002.
- [ ] T010 [US2] Cover native permit and held cases at review, approve and final claim using `src-tauri/src/goal_agent/delivery.rs` and existing goal-agent test modules. Hold revoke/claim in both commit orders and pause after account preflight for source, account, inspection and expiry changes. Measure zero newly created claim, attempt and POST for each preclaim failure. SC-002.

## Phase 5 · Recover exactly one attempt

- [ ] T011 [US3] Wire passive exact local readback in `src-tauri/src/goal_agent/delivery.rs`, `src-tauri/src/goal_agent/store.rs` and `src/agent-session.ts`. Preserve original application, packet, inspection and file identities, actionable unavailable results and focus on cold restart after current authority or file loss. No provider lookup, writes or latest-attempt fallback. FR-005, FR-006.
- [ ] T012 [US3] Extend `src-tauri/src/goal_agent/network_mail_journey.rs` and `tests/application-delivery/run_campaign_network.py` with separate accepted and response-dropped cases. Freeze the expected exact retained file and disclosure independently. Verify complete MIME and claim-before-POST, preserve earlier receipts, and exercise proved refusal, Check, cold restart, exact repeat and fresh equivalent action across goal/channel. SC-003, SC-004.
- [ ] T013 [US3] Test historical recovery, inaccessible exact export, preserved confirmed reference, focus and a newer response during Check in `src/agent-session.test.ts` and the existing goal-agent native test modules. Assert exact correlation and no fallback. SC-004.

## Phase 6 · Compatibility and installed verification

- [ ] T014 Verify old packet and attempt reads, known accepted and uncertain receipts, round-trip digest and missing fields, fixed imported-original exclusions and unaffected nonmail history. Use the existing goal-agent and controlled original-file cases under `src-tauri/src/goal_agent/` and `tests/application-delivery/`. FR-007, SC-004.
- [ ] T015 Follow [installed evidence requirements](quickstart.md) for exact combined archive and applicable ordinary installation, including distinct profile, actual inspection and person-operated keyboard flow. Record native, mounted, receiver and installed outcomes with complete revision, artifact and platform identity. SC-005.

## Dependencies and review boundaries

T001–T004 establish common integration, custody and compatibility. Review the disclosure under T005–T006 independently of sending. T007–T010 require the verified packet binding and authorize a distinct Send. T011–T013 rely on committed attempt identity and can exercise retained controls independently of live authority. T014–T015 verify the entire exact combined candidate. Submit the written package for independent approval before implementation. Stop on an unresolved custody, authority, replay or installed dependency and preserve the exact available evidence.
