# Implementation Plan for Release Authority and Evidence

**Branch** `clarify-release-authority`

**Date** 2026-12-10

**Spec** [Proposed release authority and evidence specification](spec.md)

## Summary

After independent approval of the exact specification package revision, amend Principle IV and
bring the active release procedure into line with it. Verify the combined documentation change
through a host walk-through using synthetic candidate and publication records.

## Technical Context

The deliverables are English Markdown. Use the tracked Spec Kit PowerShell workflow for the
constitution amendment and existing project-controlled evidence records for qualification and
decision traceability. The host exercise uses synthetic inputs and avoids publishing or touching
a real release.

## Constitution Check

Principles I and IV require a reviewed spec and independent acceptance of the combined amendment.
Record independent approval by exact package commit and link the approval in the amendment PR.
If this package changes, obtain fresh independent approval before proceeding. Both implementation
leads then review the combined amendment and independent QA verifies the approved criteria
against its exact merge candidate. Principles II, III and V require controlled evidence, claims
bounded to exact revisions and artifacts, and preservation of historical evidence.

## Project Structure

The [specification](spec.md), this plan, [reviewer checklist](checklists/release-governance.md)
and [tasks](tasks.md) are the planning package. The future amendment targets the
[constitution](../../.specify/memory/constitution.md) and the human-facing
[qualification runbook](../../tests/release-qualification/runbook.md).

### Existing guidance and amendment impact

| Tracked guidance | Classification and planned treatment |
| --- | --- |
| [Constitution, Principle IV](../../.specify/memory/constitution.md#iv-independent-acceptance) | Direct conflict with the proposed procedure. The earlier product release workflow requires a Plane record through this rule. Replace that requirement with explicit authority, candidate-bound evidence and publication confirmation. |
| [Qualification runbook](../../tests/release-qualification/runbook.md) | Compatible candidate and evidence checks. It has a handoff gap for release approval and confirmation. Add the human release procedure there and retain technical steps and receipt semantics. |
| [Release qualification spec](../release-qualification-guide/spec.md) | Related scope. Its assembly, platform and private-receipt rules support release evidence. Reuse those rules for qualification. |
| [Installation and connections guide](../../docs/release-guide.md) | Compatible user guidance. Its installation and recovery steps inform Architecture's assessment. |
| [Release support](../../docs/release-support.md), [historical desktop replays](../release-qualification-guide/historical-desktop-replays.md) | Existing observations and prior evidence. Preserve the measured scope, original pins and outcomes. |
| [Contributor instructions](../../AGENTS.md), [Spec Kit templates](../../.specify/templates/) | Compatible requirements for specification and verification. Recheck these and other active specs and instructions for direct conflicts. Amend only affected active release guidance as a separate step. |

At the planning baseline, a tracked-text search for Plane found the mandate in Principle IV.
During implementation, repeat a case-insensitive search for Plane and release authority terms in
active policy, specs, templates, instructions and release procedure. Read each hit in context.
Record direct conflicts, compatible references and historical descriptions in the amendment PR.
Update conflicting active instructions and the runbook handoff. Preserve historical specs,
receipts and unrelated records, code, tests, and build and distribution behavior.

### Amendment procedure

Use the unmodified [constitution amendment workflow](../../.agents/skills/speckit-constitution/SKILL.md).
Resolve `constitution-template` via the repository PowerShell resolver and check configured hooks
when carrying out the amendment. Keep the workflow's edits confined to the constitution. Preserve
ratification on 2026-11-29, use the actual amendment date in ISO format and justify the proposed
major bump to 2.0.0 under the workflow's version rules. Prepare the temporary Sync Impact Report,
validate the headings, version, dates and placeholders, then remove the report before committing the
amendment. Include lasting impact and verification references in the amendment PR.

## Verification

The following checks are planned for the future amendment.

| Criteria | Verification and expected result |
| --- | --- |
| FR-001, FR-002 / SC-001 | Both leads review the combined amendment diff and independent QA records a verdict against the exact merge candidate. Architecture records compatibility and recovery. In the host exercise, compare reviewed inputs with live candidate values at the decision gates and inject each stale input below. Record the expired and refreshed evidence and the resulting hold or renewed approval. |
| FR-003, FR-004 / SC-002 | Walk through the amended runbook from qualification to approval and then simulated confirmation with no Plane access or record. Try missing evidence and missing authority. Compare published identities to the approved set, including a mismatch and an unavailable observation. Retain the initial decision, actual outcome and recovery action. |
| FR-005, FR-006 / SC-003 | Inspect the combined diff, dated version line, impact inventory, current procedure and traceability. Confirm an independent approval names the package commit and predates implementation. Review all matching active text and verify historical evidence and product behavior are preserved. |

### Candidate changes to exercise

Compare both head and base, the assembled revision, companion pin, artifact IDs and other material
inputs with the reviewed record immediately before the applicable merge or publication. Hold the
action on a mismatch. Apply each synthetic change separately so its affected checks are observable.

| Changed input | Checks to reopen |
| --- | --- |
| Head H1 to H2 or base B1 to B2 | Both leads review the resulting combined diff and assembly. QA rechecks affected criteria on the new assembly and validates any carried evidence against its new pins. |
| Companion pin C1 to C2 | Both leads recheck the combined integration. Architecture rechecks compatibility and recovery. QA repeats affected companion and integrated platform checks. |
| Artifact digest D1 to D2 or a changed packaging input | Reconcile the rebuilt artifacts with the reviewed source and qualified platforms. QA repeats affected artifact and platform checks. Architecture rechecks any altered installation or recovery path. |
| Other material input, such as a new platform claim or evidence for a different revision | Review the changed scope and evidence with the leads and QA. Reassess compatibility and recovery where affected. Supply or rerun applicable design, test and security evidence against the replacement candidate. |

For every change, refresh any other affected gate and record why any evidence can carry forward.
Require a fresh release decision for the replacement candidate after findings are resolved.

### Synthetic release record

- **Before simulated publication** Candidate A uses synthetic revisions H1, B1 and M1, companion
  pin C1 and artifact `example-desktop.zip` with example digest D1 for Linux x86-64. Attach
  both lead reviews, QA verdict and acceptance evidence, Architecture's compatibility and recovery
  assessment and applicable design, test and security evidence. Record the approving roles or
  delegation, decision, time and recovery disposition.
- **After simulated publication** A simulated manifest exposes `example-desktop.zip` with D1.
  Record the publication reference, observed digest, confirmation time and outcome. Repeat with
  D2 and with the artifact unavailable. Record the mismatch or unresolved outcome and exercise
  the recovery disposition in the simulation. The prepublication approval remains part of the record.

Link the approved specification revision, independent approval, amendment PR, both lead reviews,
Architecture assessment, independent QA verdict and verification for the final candidate.
