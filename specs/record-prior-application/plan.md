# Implementation plan — Record a prior application

**Branch**: `approved-prior-application-history` | **Date**: 2026-12-12 | **Spec**: [Record a prior application](spec.md)

## Summary

Add a local, applicant-reported History row for one saved official posting. The Campaign shortlist supplies the exact current posting. An additive native store records a bounded typed intent and its original receipt together. A passive original Check and posting history read join the same ownership and an exact result. Corrections and withdrawal append attributable revisions. Actual attempt and imported History stores retain their existing formats and semantics.

## Technical Context

- **Language and runtime** — repository Rust 2024 desktop commands and SQLite, TypeScript/Vite renderer and Tauri IPC. Use the existing locked project toolchain and dependencies.
- **Storage** — separate applicant-report records under the held native local profile. Keep the report, revision and original request receipt under one qualified transaction. Reuse existing ownership and physical-store verification facilities wherever they meet [the contract](contracts/prior-application-history.md). Before implementation, agree the ordinary transaction, version and recovery policy. An unsupported or unidentifiable present store holds without repair.
- **Testing** — existing Rust controlled fixture conventions, Vitest shortlist tests and release qualification on the actual registered desktop entry. Instrument synthetic connector/host invocation, connection attempts and a live-calibrated receiver separately. Preserve exact attempt and receipt before/after observations.
- **Target** — the Harness desktop. Qualification applies to each exact platform and artifact exercised. The written package provides no runtime platform verdict.
- **Scope** — local user-entered channel and calendar date for an exact saved official posting. No new external dependency or network capability. Bounded History and exact original request lookup should avoid unrelated applicant and goal data.

## Constitution Check

- **I — One verified behavior.** One local report and its original recovery, correction and withdrawal form the single first outcome. The wider employer-reply and duplicate-policy path remains on the [parent issue](https://github.com/Ejupi-Labs/kareero-harness/issues/67).
- **II — Local ownership.** Native scope evidence precedes disclosure or write. Explicit Save, Correct and Withdraw provide the only report mutation authority. Passive reads are existing-only. A missing or unresolved original remains distinguishable from a saved or positively absent one.
- **III — Evidence-bound platform claims.** Separate controlled store, mounted keyboard, actual registered desktop and independent receiver evidence. Bind observed binaries, fixtures and source to their exact revisions.
- **IV — Independent acceptance.** Gate application code on exact written Architecture, Product Design and independent QA review. Bind applicable product verification and both implementation-lead verdicts to the reviewed candidate before merge and publication.
- **V — Naming.** Name native operations, files, tests and receipts for the applicant-report behavior. Feature/task numbers belong in planning and traceability.

Pre-research and post-design author checks agree on these boundaries. Independent reviews remain open.

## Project Structure

### Documentation

- [Behavior and scope](spec.md)
- [Research and baseline](research.md)
- [Data model and revision rules](data-model.md)
- [Native and renderer contract](contracts/prior-application-history.md)
- [Qualification walkthrough](quickstart.md) and [acceptance matrix](acceptance-matrix.md)
- [Ordered tasks](tasks.md) and [independent requirements checklist](checklists/requirements.md)

### Existing integration points

| Path | Use in this slice |
| --- | --- |
| [src/main.ts](../../src/main.ts) and [src/campaign-shortlist.ts](../../src/campaign-shortlist.ts) | Reuse the saved-goal shortlist and exact row action context. Add its local report History and form under the accepted native entry. |
| [src/campaign-shortlist.test.ts](../../src/campaign-shortlist.test.ts) | Reuse mounted shortlist turns for namesakes, keyboard, loading, late responses and return. |
| [src-tauri/src/goal_store.rs](../../src-tauri/src/goal_store.rs), [src-tauri/src/campaign.rs](../../src-tauri/src/campaign.rs) and [src-tauri/src/vacancy_store.rs](../../src-tauri/src/vacancy_store.rs) | Trace existing native goal and saved occurrence and official source lineage. Use only a positive authorized joining result, including where the stored occurrence is currently inactive. |
| [src-tauri/src/application_followup_commands.rs](../../src-tauri/src/application_followup_commands.rs) and [src-tauri/src/application_followup.rs](../../src-tauri/src/application_followup.rs) | Preserve the actual attempt+preview store and adapter. Use their exact behavior as a preservation control. |
| [src-tauri/src/goal_agent/history.rs](../../src-tauri/src/goal_agent/history.rs) and [tests/application-delivery](../../tests/application-delivery) | Preserve existing imported-history, reservation and submission behavior. Reuse controlled process/receiver patterns for independent zero-effect verification. |

## Interface and sequencing dependencies

1. Review the written package before code. The main-window report feature consumes the [native applicant enrollment](https://github.com/Ejupi-Labs/kareero-harness/issues/59) outcome and the shared native saved-goal/feature-entry custody owned through [retained search](https://github.com/Ejupi-Labs/kareero-harness/issues/64). Use [verified opening](https://github.com/Ejupi-Labs/kareero-harness/issues/63) evidence where its exact source and occurrence proof apply. The report owner retains its own feature data, receipt and transaction. Coordinate the child issuer/registry with the common owner, including exact selected posting proof and read-release ordering. A renderer ID or a legacy goal read alone supplies no authority.
2. Controlled fixture entry may use a positively attributed synthetic issuer. Ordinary History, Save, Check and changes hold where the real issuer or matching custody remains unavailable. Keep registration and ACL changes with the shared owner and qualify any new report ingress before a product claim.
3. Implement exact local report+receipt admission and original passive recovery before wiring mounted application History. Extend the same guarded report ownership to correction and withdrawal. Then compare ordinary cold data and the independent effect ledger.

## Risks and compatibility

- Same-title, same-employer or URL aliases can cross openings. Validate canonical official identity and the exact native saved occurrence/version before effect; rejoin the current route at read release.
- A lost response can race with a different Save or correction. Use the existing serialized scope and an exact durable request receipt, compare immutable intent, and return unresolved whenever original absence cannot be positively shown.
- A previously closed or inactive posting can still be valid history. Its currently actionable state cannot substitute for authorization or for the original saved identity.
- Existing follow-up data stays readable with no migration for this first report. A newly additive report store needs an explicit version and a recoverable initial creation path. Unavailable or newer versions hold before mutation; the no-file baseline depends on positive scope and authority, not a generic missing-file error.
