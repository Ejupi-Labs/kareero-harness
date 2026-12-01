# Kareero Harness Constitution

## Core Principles

### I. Deliver One Verified Behavior

Specify each independently verifiable behavior in English before application code. Include an implementation plan, ordered tasks and observable acceptance criteria. Supporting architecture serves the current behavior. New services and future workflows require a current, approved need.

### II. Local Ownership and Explicit Authority

Make data location and user-authorized writes clear. Preserve offline use where the behavior promises it. Treat the native boundary as authoritative for storage, filesystem access and recovery. Distinguish a saved result, a failed operation and an unresolved outcome. Never publish private masters, real local data, credentials or private evidence in a public repository.

### III. Keep Platform Claims Evidence-Bound

State target operating systems separately from measured builds and normal runtime results. Use supported stable platforms and sanctioned tooling. Lock build dependencies, disclose artifact prerequisites and tie all reported evidence to exact source and build identities. Name scanner scope and any supplementary check precisely.

### IV. Independent Acceptance

Both implementation leads review the combined change. Independent QA verifies the acceptance criteria against an identifiable candidate and retains necessary evidence. Resolve material findings and rerun affected gates. Product release and its Plane record belong to the project owner and PM.

### V. Name Executable Work by Purpose

Name executable source, workflows, tests, and verification outputs for their behavior or responsibility. Keep issue, specification, and task IDs in planning and traceability prose. When changing a name, update its callers and receipt readers together. Preserve historical evidence and retain an old spelling only where an existing external interface requires compatibility.

## Governance

Record approved changes to these principles in this document and describe material impact on active specifications. Treat an explicit owner decision as authoritative for scope. Review safe migration and rollback as part of any future data-boundary change.

**Version** 1.1.0 | **Ratified by delivery lead** 2026-11-29 | **Last amended** 2026-12-01
