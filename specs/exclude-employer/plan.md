# Implementation Plan — Exclude an employer

**Branch** `specify-employer-exclusion` · **Date** 2026-12-12 · **Specification** [Exclude an employer](spec.md)

## Summary

Add one native owner for a person's scoped employer exclusions, independently editable private experiences and original operation outcomes. Use the existing goal workspace and the same current exclusion decision for active discovery and the delivery owner's final eligibility. Keep search evidence, employer identity, enrollment and application attempts with their existing owners.

## Technical Context

| Area | Approach |
| --- | --- |
| Project | Existing Rust/Tauri 2 native application, TypeScript desktop renderer, local SQLite conventions and existing campaign/worker hosts. Use the repository's locked dependencies and platform tooling. |
| Persistence | Additive, applicant-bound feature state under verified native custody. Keep company, enrollment, goal, source and History references to their original owners. Store the exclusion, closure and exact outcome atomically at the feature boundary. Own no send attempts. |
| Context and transport | Reuse #59 current applicant and #62 saved-goal authority, #66 verified identity, #67 History and #51 final eligibility. Make passive reads local and offline where owning proof is readable. Keep private note content within the owning local UI and native storage. |
| Scope and performance | Two exact scope kinds. Compare current applicable decisions before search limits and at the consequential handoff. Use bounded exact lookup under existing search and delivery limits. Release write coordination before waiting for a provider response. |
| Verification | Native controlled concurrency, original admission accounting and cold recovery. Observe actual sender entry and independent receiver arrival separately. Verify qualified namesake cues, keyboard focus after withdrawal, cold History and later focus and selection. Qualify exact installed journeys and equivalent routes. [Acceptance matrix](acceptance-matrix.md) · [Verification sequence](quickstart.md) |
| Target platforms | Existing supported ordinary desktop targets on Linux, Windows and macOS where their native custody and action proofs are supported. Platform, package and exercised route claims require measurement on the combined candidate. |

## Constitution Check

| Principle | Design and acceptance obligation |
| --- | --- |
| Deliver one verified behavior | One explicit employer decision and exact reversal, exercised through active discovery and the final eligibility boundary. Approve the written scope before code and update it before changing intended behavior. |
| Local ownership and explicit authority | Native ownership, attributable original outcomes and passive Check govern the local write. A completed note, absence of evidence and a clear exclusion check each confer zero delivery authority. |
| Evidence-bound platform claims | Bind coverage, locked build inputs and receiver evidence to the exact candidate and measured platform. Controlled results and ordinary installed results have distinct claims. |
| Independent acceptance | Both implementation leads review the combined change. Architecture adjudicates compatibility and recovery. Product Design reviews the ordinary interaction. Independent QA and applicable security review adjudicate the exact candidate before advancement. [Gates](quickstart.md#independent-gates) |
| Purposeful naming | Use employer exclusion, exact scope, original operation and handoff terminology in integration, test and artifact names. |

## Project Structure

### Documentation (this feature)

- [Specification](spec.md), [feasibility and coverage research](research.md) and [implementation tasks](tasks.md).
- [Data model](data-model.md) and [employer exclusion contract](contracts/employer-exclusion.md).
- [Acceptance matrix](acceptance-matrix.md), [verification sequence and gates](quickstart.md) and [requirements checklist](checklists/requirements.md).

### Source Code (repository root)

- `src-tauri/src/` — add a feature owner with narrow typed entry points. Register only for authorized native callers and the appropriate main-window capability. Join existing goal and applicant authority. Keep background use inside native admission.
- `src/` — mount **Excluded employers** within the selected goal's Opportunities and reuse that workspace's navigation and async focus ownership. Route qualifying company/posting actions through the same review. Show the committed date and current note for the verified owner on cold reopen and link to the exact earlier application in the existing History surface. Keep note editing and decision confirmation separately actionable.
- `src-tauri/src/goal_agent/`, `src-tauri/src/campaign/` and `src-tauri/src/vacancy_commands.rs` — apply native filtering on current active release and promotion, retaining original source records. Extend to equivalent paths identified in the [coverage inventory](research.md#equivalent-routes-to-disposition-before-exposure).
- `src-tauri/src/goal_agent/delivery.rs`, the Gmail worker, portal and Companion boundaries — coordinate with delivery owners so exclusion, any durable claim and actual handoff have an observable order. Preserve existing posting-bound routes and qualify their scope. Treat the employer-level spontaneous proposal as a separate path with bounded controlled evidence until ordinary integration qualifies. Use History for original outcomes.
- `src-tauri/tests/`, native module tests and `src/*.test.ts` — use existing permission, controlled receiver, cold-process and mounted UI patterns. Add bounded scenarios for this specific behavior.

### Sequence

1. Review the written package and reconcile the native contracts with the owning changes before implementation. Establish a route inventory and dispositions for ordinary paths.
2. Deliver local decision, note and exact recovery with current authority. Prove simultaneous writes and cold, scoped readback. Bind the desktop interaction to the same authority.
3. Filter active person-operated and delegated discovery. Integrate the final cut and preserve original History. Exercise exclusion before claim, exclusion between claim and handoff where the route separates them, and actual entry before exclusion and receiver arrival. Keep the receiver-arrived/reply-held and lost-reply checks distinct. Exercise fresh proposals after reinstatement.
4. Verify candidate compatibility, equivalent routes and held cases. Enable an ordinary claim only once its actual integrated authority, interaction and effect boundaries qualify.

## Complexity Tracking

Reuse the existing native owners and services. The cross-process order between the exclusion commit, durable claim and actual handoff needs an explicit design from the native decision and delivery owners. The design review must establish the ordered boundary and compatibility with existing claims, accounting, storage and recovery, including progress or bounded unavailability under contention. Require observable proof before enabling an ordinary send route. [Contract](contracts/employer-exclusion.md)
