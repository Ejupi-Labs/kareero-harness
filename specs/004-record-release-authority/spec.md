# Feature Specification for Release Authority and Evidence

**Feature branch** `clarify-release-authority`

**Created** 2026-12-10

**Status** Proposed. Independent review pending.

**Input** [Record release authority and evidence in the Harness constitution](https://github.com/Ejupi-Labs/kareero-harness/issues/32)

## User Scenarios & Testing

### User Story 1 — Approve and confirm an evidenced product release (P1)

A release approver can make and record a product release decision for the exact candidate that both
implementation leads and independent QA reviewed. A contributor can follow the active procedure
without Plane before the next affected release and tell which artifacts were approved and which
were actually published.

**Why this priority** The next affected release needs an auditable decision and a usable procedure.

**Independent test** Walk through the amended procedure with a synthetic candidate and compare
the evidence, approval and simulated publication record.

**Acceptance scenarios**

1. Given both leads' reviews of the combined change, independent QA's passing verdict on the
   approved criteria, Architecture's compatibility and recovery assessment, and resolved material
   findings, an authorized approver can record approval for the exact candidate before publication.
2. Given a change to the head, base, companion pin, artifact or other material input, qualification
   identifies the change, reopens the affected checks and holds publication until the replacement
   candidate is qualified and approved.
3. Given approval for one artifact set, publication confirmation records the actual artifact
   identities and outcome. Missing or different artifacts leave confirmation open and trigger the
   recorded recovery disposition.

### Edge Cases

- A missing review, incomplete evidence, unresolved material finding or unproven delegation
  blocks publication.
- A matching filename or version cannot establish that an artifact is the same. A positive
  confirmation requires checking the actual published identity against the approved identity.

## Requirements

### Functional Requirements

- **FR-001** Both implementation leads must review the combined change. Independent QA must verify
  the approved acceptance criteria against the exact merge or release candidate and retain its
  verdict and evidence tied to the reviewed revisions and artifacts. Architecture must check
  compatibility and recovery. Applicable design, test and security evidence must identify the
  reviewed candidate. Resolve material findings before advancing.
- **FR-002** Qualification must compare the current candidate with the reviewed inputs at the
  applicable merge or publication gate. Track head and base, the assembled revision, companion
  pin, artifact identities and other material inputs such as packaging, platform scope or evidence.
  Record what changed, invalidate affected approvals and rerun the affected checks on the new
  candidate. Carry forward evidence only with a documented basis for its continued applicability.
- **FR-003** Before publication, the project owner and product manager acting together, or their
  authorized release delegate, must approve the product release and retain the decision, approver
  authority (including delegation when used), candidate revisions, artifact names and digests or
  equivalent immutable identities, qualified platforms, verification evidence and recovery
  disposition. The approval must apply to the final candidate. The active procedure must work
  without Plane access or a Plane record.
- **FR-004** After publication, the release authority must confirm the published artifact identities
  and outcome against the approval record. Record discrepancies or unknowns and the recovery
  action or hold. Retain the prepublication decision and its original evidence.
- **FR-005** The maintainer must obtain independent approval of this exact specification package
  revision before amending the constitution or aligning guidance. Use the tracked amendment
  workflow to amend Principle IV, preserve the original ratification date and record the actual
  amendment date. Apply the repository's version rules. The proposed change from 1.1.0 to 2.0.0
  is major because it replaces a previously mandatory release-record dependency.
- **FR-006** Audit active specifications, templates and contributor instructions, record the
  amendment impact and align affected release-governance guidance. Limit the amendment to
  release governance and preserve product behavior and unrelated historical records.

### Key Entities

- **Candidate** — The exact assembled source, component revisions and artifact identities under
  qualification, with the claimed platform scope.
- **Release record** — The retained prepublication decision and its linked evidence, with a
  dated postpublication confirmation of the artifacts and outcome.

## Success Criteria

### Measurable Outcomes

- **SC-001** The combined diff and synthetic qualification show both lead reviews, independent QA
  and Architecture evidence tied to the same candidate. Each simulated material input change
  reopens the designated checks and prevents reuse of stale approval.
- **SC-002** The synthetic walk-through completes every prepublication record field without Plane,
  then records the simulated published identities and outcome. A mismatch or missing observation
  cannot produce a confirmed outcome.
- **SC-003** The combined diff and impact review show independent approval of the exact
  specification revision, a scoped Principle IV amendment, the original ratification date, the
  actual amendment date and the justified version. Active guidance has no mandatory Plane step
  and historical evidence retains its original scope and pins.

## Assumptions

An existing project-controlled record can retain the decision and link to evidence available to
authorized reviewers. Public traceability uses shareable references. Private receipts stay in
restricted evidence storage.
