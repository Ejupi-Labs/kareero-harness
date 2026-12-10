---
description: "Tasks for amending release authority and evidence requirements"
---

# Tasks for Release Authority and Evidence

**Input** [Specification](spec.md), [plan](plan.md) and [reviewer checklist](checklists/release-governance.md)

## Phase 1 — Independent approval

- [ ] T001 Obtain independent approval that names the exact commit containing
  `specs/004-record-release-authority/spec.md` and its package. Link the approval in the
  amendment PR. Stop before any amendment or guidance edit until this gate passes.

## Phase 2 — Amendment impact

- [ ] T002 Recheck release governance across `AGENTS.md`, `.specify/templates/`, `specs/`,
  `docs/` and `tests/release-qualification/runbook.md`. Classify conflicts, compatible guidance
  and historical evidence, and record the impact in the amendment PR.

## Phase 3 — User Story 1 (P1)

**Goal** Make and verify a release decision for one qualified candidate without Plane.

**Independent test** Follow the synthetic qualification, decision and confirmation in [the plan](plan.md#verification).

- [ ] T003 [US1] Follow `.agents/skills/speckit-constitution/SKILL.md` to amend Principle IV in
  `.specify/memory/constitution.md`. Preserve ratification, date the actual amendment and
  justify the version bump. Remove the temporary Sync Impact Report before commit.
- [ ] T004 [US1] Add the approval and confirmation handoff to `tests/release-qualification/runbook.md`
  and align any active release guidance identified by T002. Preserve historical records and
  existing qualification checks.
- [ ] T005 [US1] Exercise the amended `tests/release-qualification/runbook.md` on a host with
  synthetic records, including stale head, base, companion, artifact and other material inputs,
  missing authority, and missing or mismatched simulated publication evidence. Retain results
  and compare them with `specs/004-record-release-authority/plan.md`.

## Phase 4 — Combined acceptance

- [ ] T006 Obtain both implementation leads' reviews of the combined change, Architecture's
  compatibility and recovery assessment, and independent QA's verdict against the approved
  criteria on the exact merge candidate for `.specify/memory/constitution.md` and its guidance.
  Resolve material findings and recheck affected gates after changes.
- [ ] T007 Review the combined diff against `specs/004-record-release-authority/spec.md`.
  Repeat the active-policy search, check ratification, date and version, and link the approved
  package revision, amendment PR, reviews, QA verdict and final-candidate verification.

## Dependencies & Execution Order

T001 gates all amendment work. Complete T002 before T003 and T004. Exercise the combined
procedure in T005 before completing T006, then record final traceability in T007.
