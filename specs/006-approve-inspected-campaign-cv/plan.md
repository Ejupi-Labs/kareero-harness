# Implementation Plan · Approve one inspected campaign CV

**Branch** approve-inspected-campaign-cv

**Date** 2026-12-11

**Specification** [Feature specification](spec.md)

## Summary

Extend the existing saved campaign packet and person-operated Gmail review with one native classified inspected-CV application. Reuse material custody, explicit person approval and the shared claim and settlement model. Add a versioned inspection reference and isolated held and receiver verification. Keep normal saved history readable on the original records.

## Technical Context

**Language and runtime** Rust native Tauri in a local desktop app, TypeScript renderer and SQLite profile stores with the existing Gmail provider boundary.

**Primary dependencies** The approved [inspection contract](https://github.com/Ejupi-Labs/kareero-harness/blob/729cb61352747b606a08e8a1310160ac4576fd03/specs/inspect-saved-campaign-cv/contracts/saved-cv-inspection.md), [fixed-original contract](https://github.com/Ejupi-Labs/kareero-harness/blob/262dbacf7fc1298085e49f72bfeb9f10eba07068/specs/persistent-campaigns/contracts/delegated-gmail-mandate.md) and [current individual Gmail contract](../persistent-campaigns/contracts/reviewed-campaign-gmail.md).

**Storage** Existing native reviewed material, document, campaign, packet and goal application stores, plus the inspection records supplied by the approved inspection scope. Evidence references are bounded and versioned.

**Testing** Native source and claim fixtures, mounted TypeScript, isolated installation and controlled local receiver with independent expected bytes.

**Target** The pinned #44 ordinary Windows ARM64 qualification, with observed #37 renderer configuration and #40 launch evidence before the exact installed application witness. Qualify any alternate environment independently through #44.

**Scale and constraints** One bounded document, one exact opportunity, one account, one application and at most one claim for that action. No model or render work in the approval or claim path. Only an explicit, current Send may reach the transport.

## Constitution Check

Specify behavior and its evidence before code. The native boundary resolves exact custody and authority. Existing local history retains original serialized values. Scope and validate supported platforms independently from synthetic and portable checks. Implementation, combined review and release have separate approvals. Use synthetic profiles and the existing controlled loopback verification path.

## Project Structure

### Documentation

- [Contract](contracts/inspected-cv-application.md)
- [Data model](data-model.md)
- [Decisions and integration dependencies](research.md)
- [Verification guide](quickstart.md)
- [Ordered tasks](tasks.md)
- [Requirements checklist](checklists/requirements.md)

### Source code

- [Adopted campaign packet and native member verification](../../src-tauri/src/campaign_document_packet.rs), [material custody](../../src-tauri/src/campaign_materials.rs) and [document custody](../../src-tauri/src/career_documents.rs)
- [Published application instruction](../../src-tauri/src/vacancy_assessment/official_observation/application_email.rs) and [existing complete-instruction checks](../../src-tauri/src/campaign/gmail_candidates.rs)
- [Goal-agent review and delivery](../../src-tauri/src/goal_agent/delivery.rs), [final facts fence](../../src-tauri/src/goal_agent/material_claim.rs), [native storage](../../src-tauri/src/goal_agent/store.rs) and [provider adapter](../../src-tauri/src/goal_agent/providers.rs)
- [Campaign packet preparation](../../src/native-campaign-document-packet.ts) and [individual Agent application actions](../../src/agent-session.ts)
- [Native loopback journey](../../src-tauri/src/goal_agent/network_mail_journey.rs), [independent receiver](../../tests/application-delivery/run_campaign_network.py) and [controlled Gmail procedure](../desktop-agent-session/controlled-gmail-verification.md)

## Implementation order

1. Require exact written approval and a separate implementation dispatch. Confirm the reviewed and integrated #44 native reader, current-proof fence and positive Save-time lineage for the first unchanged retained export. A shared Save marker can contribute to proof. Independently identify which route saved the exact file. Include #38 receipt integration when the edited route is exercised.
2. Add versioned scope, inspection and exact file references to the packet and individual application data path. Reuse canonical native fingerprints. Compatibility decoding preserves earlier serialized fields and digests, including already committed attempts. Validate any migration on disposable old stores.
3. Reuse the individual review, approval, revoke and submission flow. The saved campaign packet opens the normal form for explicit eligible account selection and literal subject and body before persisting the exact unapproved prepared review. Agent Applications retains the exact handoff through navigation and cold recovery. Implement explicit defer, decline and original disclosure and separate letter readback.
4. Hold positive scope, publication, authority, exact file, material/facts, inspection and local account generation and sender through approval and claim commit. Resolve any external account preflight before those fences. Validate lock order and store binding with the inspection and account owners. Sample native time after all potentially blocking work and final local checks. Require the exact unused approval for claim and atomically bind the original goal, application, Send operation and payload to the attempt before submission. Keep the class's canonical posting reservation after any settled outcome. Keep external requests outside the transaction and use the exact buffer bound to the claim.
5. Resolve exact settled approval and any committed Send by operation and payload first, including before provider settlement. Use a durable original Send reference on the review to recover before the attempt ID is known. Expose exact passive request and attempt readback and authorized export return, without generic refresh or a pending handoff. Preserve Send hold while the original outcome is ambiguous. Refuse the legacy mutating Reconcile for this class ahead of request and provider effects. Keep accessible progress, focus, meaningful next actions and separate availability of file and inspection.
6. Verify prep and direct entry, lost native reply warm and cold, interruption after claim before submission, late invalidations and both race orders, and independently compare the exact controlled envelope and receiver custody in two fresh profiles. Test duplicate arbitration under live evidence and fixed-original compatibility in both modes. Obtain independent combined review and recheck exact identity before merge. Rebind the #37 tool and #40 ordinary launch prerequisites to the actual applicable #44 installation. Check the exact file inspection and application on that setup.

## Complexity Tracking

Use existing authority and custody records with a closed versioned inspected reference. Provider I/O stays outside local commit. The scoped durable attempt and reservation bridge that boundary. Existing real receiver or installed-environment approval must be handled under its separate qualification.
