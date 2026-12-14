# Implementation plan for local applicant enrollment

**Written gate** Independent acceptance of the exact written package precedes source changes.
**Specification** [Applicant enrollment](spec.md)

## Summary

Add one main-window native enrollment owner and an explicit desktop route for first and second enrollment, selection and receipt recovery. Bind each writing namespace to native principal and actual filesystem/connection proof. Keep historical material routes on their existing independently authorized scope. Keep indistinguishable absence held and allow a deliberate distinct new identity with zero inheritance. Record ordinary desktop outcomes separately from portable or controlled native evidence.

## Technical context

| Area | Approach |
| --- | --- |
| Language and runtime | Existing Rust/Tauri native application, TypeScript renderer and local SQLite store conventions |
| Platform scope | Supported ordinary desktop builds. Prove a native Unix effective UID and controlled root on the measured platform. Prove Windows process token user SID and held filesystem ownership/identity on Windows before claiming that route. Report any other supported platform as unmeasured unless its equivalent is observed. |
| Authority | Native derivation from main-window capability, AppHandle app-local root, operating-system identity and positively bound root/leaf witnesses |
| Storage | One bounded profile registry and its operation receipts in the verified local workspace. Native-owned per-applicant writing namespaces are distinct and independently checked. Use request-bound non-authorizing provisional custody before any separate physical create. Bind both actual open and consequential use, including applicable sidecars, or independently prove replacement exclusion at those boundaries. Use one atomic enrollment/selection and receipt transaction. |
| Tests | Controlled storage and native identity tests, mounted keyboard/focus tests, and an independently adjudicated cold ordinary desktop journey on the exact candidate |
| Constraints | Existing ordinary permissions, offline application paths, conservative absent/unavailable handling and no enrollment through legacy navigation, renderer payloads or external services |

## Constitution check

- **One verified behavior.** One local applicant identity boundary and deliberate selection/recovery. The downstream writing consumer and model/delivery are separate.
- **Local ownership and explicit authority.** Native principal and filesystem witnesses govern every enrollment and use. Existing materials remain readable. Checks are passive and ambiguous outcomes stay unconfirmed.
- **Evidence-bound platforms.** Classify source, native controlled and actual ordinary platform observations separately. Bind results to the exact candidate and identify unmeasured cases.
- **Independent acceptance.** Review the written package before implementation. At the exact combined candidate obtain both implementation leads' reviews and the independent Architecture, QA and applicable Design decisions. Apply the repository's release and merge gates.
- **Purposeful names.** Name interfaces, records, tests and fixture outputs for applicant enrollment, scope isolation and recovery.

## Project structure

### Documentation

| Artifact | Purpose |
| --- | --- |
| [Specification](spec.md) | Outcome, requirements and success criteria |
| [Native contract](contracts/applicant-enrollment.md) and [data model](data-model.md) | Trust, atomicity, profile selection, state and recovery |
| [Research](research.md) | Current source seams and scope decisions |
| [Acceptance matrix](acceptance-matrix.md) and [quickstart](quickstart.md) | Distinguishing controls and practical evidence sequence |
| [Requirements analysis](analysis.md) | Traceability across requirements, authorities, ordered tasks and independent observations |
| [Tasks](tasks.md) and [requirements checklist](checklists/requirements.md) | Ordered implementation and independent written gate |

### Repository integration

- Resolve the root using the existing native pattern in [Campaign Materials commands](../../src-tauri/src/campaign_materials_commands.rs) and restrict registration to the main window through [the application owner](../../src-tauri/src/lib.rs) and its capability manifest.
- Reuse the repository's native [Unix](../../src-tauri/src/store_file_unix.rs) and [Windows](../../src-tauri/src/store_file.rs) proof patterns under the [enrollment contract](contracts/applicant-enrollment.md). Add proof of the connection actually used or positive replacement exclusion. Keep principal and root association verifiable across restarts. On Windows, adapt the ordinary [token query precedent](../../src-tauri/src/bin/browser_session/windows.rs) inside the new native owner and establish the independent owner/private-access proof.
- Place keyboard enrollment, selection and prior-request Check in the existing [Career profile](../../src/career-profile.ts) workflow. Tie each focused confirmation to its native applicant and workspace cues. Use the existing app's native bridge and focused status conventions, with a separate guard against a previously successful response reaching a later context. Keep native state authoritative.
- Add source-bound tests at those native and renderer seams. Keep the existing document, fact and material read contracts and on-disk records in place. A native scoped test fixture may use opaque writing markers to establish isolation before the later preferences UI consumes the interface.

## Complexity tracking

The workspace can hold more than one applicant and needs a current selection fence in addition to each profile's cold-stable enrollment generation. Keep both in the one native owner. That owner holds current selection, orders delayed mutation/admission with selection changes, and separately recovers exact historical receipts on positive owning-scope proof. Filesystem binding and request-bound provisional custody protect proof through commit without adding an account service or migration path.
