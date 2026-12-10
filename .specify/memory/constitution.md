# Kareero Harness Constitution

## Core Principles

### I. Deliver One Verified Behavior

Specify each independently verifiable behavior in English before application code. Include an implementation plan, ordered tasks and observable acceptance criteria. Supporting architecture serves the current behavior. New services and future workflows require a current, approved need.

### II. Local Ownership and Explicit Authority

Make data location and user-authorized writes clear. Preserve offline use where the behavior promises it. Treat the native boundary as authoritative for storage, filesystem access and recovery. Distinguish a saved result, a failed operation and an unresolved outcome. Never publish private masters, real local data, credentials or private evidence in a public repository.

### III. Keep Platform Claims Evidence-Bound

State target operating systems separately from measured builds and normal runtime results. Use supported stable platforms and sanctioned tooling. Lock build dependencies, disclose artifact prerequisites and tie all reported evidence to exact source and build identities. Name scanner scope and any supplementary check precisely.

### IV. Independent Acceptance

Both implementation leads review the combined change. Independent QA verifies the approved
acceptance criteria against the exact merge or release candidate and retains its verdict and
evidence tied to the reviewed revisions and artifacts. Architecture assesses compatibility and
recovery. Bind applicable UX, test and security evidence to the candidate. Resolve all material
findings before advancing.

At merge and again before publication, compare the current head, base, assembled revision,
companion pin, artifact identities and other material inputs with the reviewed candidate. Hold the
action when an input changes or its identity is uncertain. Invalidate affected verdicts and
approvals, rerun affected checks and record the basis for any evidence carried forward.

The project owner and product manager jointly approve the final candidate for product release, or
a delegate authorized by both approves it within the recorded delegation. Before publication,
retain the dated decision and authority, exact candidate revisions, artifact names and digests or
equivalent immutable identities, qualified platforms, verification evidence and recovery
disposition in a project-controlled record. Require fresh approval for a replacement candidate.

After publication, the release authority confirms the outcome against the approval using an
independent readback of the actual destination artifacts. Record the observed identities and
outcome. Keep confirmation open on a discrepancy or unavailable evidence, and record and apply
the recovery disposition or hold. Retain the original approval and its evidence.

### V. Name Executable Work by Purpose

Name executable source, workflows, tests, and verification outputs for their behavior or responsibility. Keep issue, specification, and task IDs in planning and traceability prose. When changing a name, update its callers and receipt readers together. Preserve historical evidence and retain an old spelling only where an existing external interface requires compatibility.

## Governance

Record approved changes to these principles in this document and describe material impact on active specifications. Treat an explicit owner decision as authoritative for scope. Review safe migration and rollback as part of any future data-boundary change.

**Version** 2.0.0 | **Ratified by delivery lead** 2026-11-29 | **Last amended** 2026-12-10
