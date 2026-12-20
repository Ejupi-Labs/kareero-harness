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

### Find the exact source of my installed Linux release (P1)

A contributor installs Kareero on Linux, discards the original archive and later wants the exact code license, source repository, commit, tree and build variant. The [distribution review](https://github.com/Ejupi-Labs/kareero-harness/issues/82) observed that ordinary format-2 packages included instructions and an artwork notice but lacked standalone license and source metadata, and the installer did not retain the instructions.

Given a verified format-3 installation, follow the existing distribution `status` and documented active release location to read `LICENSE`, `SOURCE.json` and notice-bearing `INSTALL.txt` alongside the installed programs. Given the default or optional local counter build, identify which variant the installed program actually belongs to, which exact source commit and tree were used and its fixed public retrieval reference, even after deleting the archive. Given an earlier release, its original manifest and behavior remain usable without claiming format-3 metadata. A verified newer archive permits safe recovery after rollback across formats. **Independent test:** compare the exact archive, source tree, installed members and variant in the [Linux source contract](contracts/linux-source-record.md) and the [verification](quickstart.md#verify-the-linux-release-format-3).

### Linux package requirements

- **FR-006:** Introduce explicit Linux release format 3. Preserve the old manifest shape and seven format-2 payload entries, add standalone `LICENSE`, deterministic `SOURCE.json` and notice-bearing `INSTALL.txt` as exact managed members. Bind the real clean product commit and tree, target architecture/version, appropriate build variant, source inputs and existing license scope, and check the raw copied bytes and built member identities. Keep repository links fixed and independent of local remotes, and exclude private build information. Use the [Linux contract](contracts/linux-source-record.md#sourcejson-schema-1).
- **FR-007:** Verify format 3 before publishing an archive and before each installation, staged activation, retained status and rollback. Preserve incoming format 2, retained formats 1 and 2, exact earlier membership meaning, existing application profiles, pairing and native behavior. Missing, malformed, incompatible, mismatched or unsafe evidence must leave the working selection intact. Document verified format-3 archive recovery after rollback to an older manager. Do not rewrite older packages to add the new metadata.
- **FR-008:** Confirm both Linux native architectures independently, with ordinary default builds and the existing ARM64 optional counter build as a separate variant. Compare exact source with real package and installed members, checksums, compiled provenance, notices, file modes, compatibility, status and recovery. No change to macOS, Windows, browser extension distribution, legal terms, signing, or publication authorization. Retrieval guidance and an actual accessible complete source publication require separate evidence and review. Require separate current-candidate native x86_64 default archive and installed verification with independently checked source and binary identities; an unpackaged build receipt cannot satisfy this part of FR-008. This bounded smoke result qualifies only the observed archive and fresh local install.

### Linux package success criteria

- **SC-005:** Independent checks bind every format-3 archive member, metadata identity, mode and exact source tree to the real candidate; the installed copy retains the same three metadata files and notices. Deterministic SOURCE bytes agree for repeated assembly with identical declared inputs. Missing and altered source, metadata and source-identity controls fail before activation or archive publication as applicable, including self-consistently rehashed wrong LICENSE and conflicting source records.
- **SC-006:** Exact earlier package and format-3 upgrades, rollback and verified newer-archive recovery preserve working selection, files, profile bytes and receiver ownership. The old manager safely refuses the unsupported forward switch. Record actual installed evidence for default x86_64 and ARM64 and the optional ARM64 counter, separately from synthetic and previous-generation controls. [Verification matrix](quickstart.md#verify-the-linux-release-format-3).
