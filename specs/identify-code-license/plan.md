# Plan · Identify the desktop code license

[Specification](spec.md) · [Tasks](tasks.md) · [Verification](quickstart.md)

## Approach

Review the written package before implementation. Establish the official bytes and inspect `README.md`, `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, all local crate manifests, the vendor tree, `src/assets/NOTICE.md` and icon inputs. Make a minimal root license and scope statement and align first-party metadata only. Preserve the existing GNU example, dependency selections, vendored metadata and all separately held rights. Coordinate README integration with the separately owned contributor guide and verify links again on the assembled tree.

## Constitution check

The change states one independently testable source behavior, does not alter local data or authority, and binds platform and distribution claims to evidence. Independent review precedes implementation; both implementation leads and independent QA assess the exact assembled candidate. Any changed material input invalidates affected verdicts. There is no publication authorization in this package. No exception is proposed.

## Verification and boundary

Use [quickstart](quickstart.md) in an independent clean tree. Compare original and candidate metadata, locks and notices; inspect actual build inputs rather than assuming all source files are shipped. Run the existing locked metadata, build and test workflow on the candidate and record unavailable checks. Artifact-specific inventories and cross-repository distribution acceptance belong to the parent; source adoption alone does not establish redistribution rights or release readiness.

## Linux package integration

After written approval of FR-006 through FR-008 and the [schema and release contract](contracts/linux-source-record.md), update the Linux paths of `tools/distribution/package_unix.py`, `tools/distribution/linux_install.py`, and `tools/distribution/linux-install.txt`. Reuse the current clean Git source validator, captured-binary comparison, locked native builds, atomic archive publication, format-specific installed manifest checks and immutable activation state. Establish exact tracked input identities from the chosen tree; build the deterministic source record and compose exact notices before constructing release format 3. Check captured bytes again before the final archive is made available. Keep Linux-specific validation separate from the existing macOS packager path.

Select the format-specific file map for incoming validation and staging, allowing incoming format 2 and retained formats 1 and 2 as before. Add bounded strict format-3 metadata validation and retain the three verified files with the existing ownership conventions. Preserve artifact and state identities on install, status and rollback. Extend the existing contributor instructions with the active release location, source-link semantics and verified newer-archive recovery. Keep the existing secret helper, receiver registration, original instructions and notice scopes.

Extend the existing desktop distribution and pairing comparisons (`tests/desktop-distribution/test_unix_package.py`, `tests/desktop-distribution/linux_installed.py` and `tests/browser-pairing/test_distribution_pairing.py`) using disposable exact source fixtures or explicitly isolated source-identity substitutes. Preserve all prior executable, receiver, helper, D-Bus and failure controls. Separate transition across manifest formats from helper presence; the earlier historical workflow and fixtures remain fixed. Current source qualification checks the actual new archive, not raw ELF alone. Review current Linux job and receipt consumers for hardcoded format or member assumptions before execution and add a current-candidate package/installed smoke qualifier for both native architectures if necessary. Keep existing historical receipts and test semantics; no rewrite of earlier evidence. Verify optional counter as its own build and installation, preserving its upstream source and notices. No platform or publication claim follows from the format change alone.

Fresh written owner and independent QA approval of the exact amended package, with architecture and product design review of discoverability and rollback, precede separate implementation dispatch. Both implementation leads review the assembled candidate before independent qualification. Bind source, build, archive and installed evidence separately, retain material findings and distinguish metadata checks from still-open corresponding-source availability, rights and release decisions in the parent distribution review.
