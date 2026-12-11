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

**Target** Existing supported Harness desktop environments. Record only the platform and runtime actually observed.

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

1. Confirm the inspection reader, Save-time lineage and original-file guarantees against their exact reviewed and integrated revisions. Build the first fixture with one unchanged retained export with positive historical Save-time proof. Add explicit inspected-CV classification and the bounded current proof shared by native packet, review, approval and claim boundaries.
2. Add versioned scope, inspection and exact file references to the packet and individual application data path. Reuse canonical native fingerprints. Compatibility decoding preserves earlier serialized fields and digests, including already committed attempts. Validate any migration on disposable old stores.
3. Reuse the individual review, approval, revoke and submission flow. Implement deliberate defer and decline. At native approval and claim compare the exact current reviewed scope, account, source, packet, document and inspection. At claim use existing campaign reservation and shared goal/application transaction, keep final material/fact and inspection proofs effective through commit, and keep network or renderer work outside those fences. Validate the lock order with the inspection owner before implementation. Apply the same preclaim discipline to exact and equivalent repeat attempts.
4. Expose one passive operation-bound attempt readback and authorized exact export return. Present positive and held results with correlated status and focus. Reuse controls and passages already shown by the individual application review.
5. Exercise the positive guarded claim, invalidations, and claimed/resumed attempt boundaries in native and mounted tests. Independently verify the controlled receiver and installed journeys on the actual combined candidate with the exact source, package, account mode, inspection configuration and prior receipt baseline.

## Complexity Tracking

Use existing authority and custody records with a closed versioned inspected reference rather than a new storage or delivery service. Provider I/O cannot be part of the local transaction. Use committed attempts and exact receipt replay to bridge that boundary. Existing real receiver or installed-environment approval must be handled under its separate qualification.
