# Identify the desktop code license

**Status:** Draft · **Tracking:** [Desktop code terms](https://github.com/Ejupi-Labs/kareero-harness/issues/83) · [Distribution review](https://github.com/Ejupi-Labs/kareero-harness/issues/82)

## User scenarios and testing

### Find the terms (P1)

A contributor opens an independent clean checkout and finds the project code license at its root, including the complete authoritative text and a clear version-only declaration. **Independent test:** compare the root license byte-for-byte with the official GNU text, then follow the README link and inspect the stated scope.

1. Given the candidate checkout, when the contributor reads the root statement, then first-party project code is identified as AGPL-3.0-only and the license text is reachable.
2. Given the GNU text includes its own application example, when compared to the official text, then the example remains unchanged and is not mistaken for the project's actual choice.

### Understand boundaries (P1)

A distributor can distinguish first-party code from artwork and third-party material, and see what still needs artifact-specific review. **Independent test:** trace the existing asset notice, icons, native build inputs and vendored sources to their source and notices, and record unresolved obligations by component without claiming distribution approval.

## Requirements

- **FR-001:** Place the unmodified official GNU Affero General Public License version 3 text at the root and state the explicit `AGPL-3.0-only` choice for first-party code in a discoverable root location. Do not infer a rightsholder or change the GNU example.
- **FR-002:** Align first-party application and workspace package metadata, including checked-in root lock metadata where present, to that identifier. Preserve dependency selection, package visibility and vendored manifests and notices. Inventory excluded local crates as well as workspace members and account for their first-party status.
- **FR-003:** Explain the actual scope of existing artwork and third-party notices, including runtime icons, artwork, vendored libraries and native build inputs. Preserve their terms and attribution; do not broaden brand rights or relicense third-party material. Identify missing artifact-specific decisions.
- **FR-004:** Preserve existing package, transport, permission and user-data behavior. This change confers no release approval or new user action. Contribution setup, service licensing, publication and artistic-rights changes are outside scope.
- **FR-005:** Verify from an independent clean source tree the exact license bytes, local links, first-party metadata and locked dependency state, applicable build/tests and unchanged unrelated notices. Bind evidence to the exact candidate; joint artifact and distribution decisions remain with the [parent review](https://github.com/Ejupi-Labs/kareero-harness/issues/82).

## Success criteria

- **SC-001:** The candidate's root text matches all 34,523 bytes of the official text and SHA-256 `0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0`; project scope and version-only declaration are discoverable from the root.
- **SC-002:** Every first-party application and local crate metadata entry is accounted for, including excluded crates and root lock metadata; no dependency or unrelated notice changes occur.
- **SC-003:** Each examined asset, vendored component and native build input has an origin, applicable notice and disposition or a named unresolved gap; source-tree inventory is not represented as a completed artifact inventory.
- **SC-004:** Independent review records candidate identity, command outcomes and pass/fail/incomplete for each criterion. Missing platform or artifact evidence remains incomplete and blocks the corresponding distribution claim.
