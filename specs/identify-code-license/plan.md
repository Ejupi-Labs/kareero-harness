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

## Current x86_64 Linux package verification

Add a separate, bounded current-package job on native Ubuntu 26.04 x86_64 alongside the existing current-linux-release job. Preserve the existing job name, budget, source guard, exact checkout and current-desktop-build-v1 receipt; historical Linux qualification, other workflows, event set, same-repository pull request guard and permissions remain intact. Reuse its pinned checkout and Node setup, Rust toolchain and native build dependencies. The new job checks the exact admitted head or dispatch commit and tree, checkout cleanliness, runner architecture and Rust host. It builds the default archive once through the existing package_unix.py entry point into a fresh private runner-temporary directory outside the checkout. Compare the source before and after the package build. Keep the existing locked build, ELF, package-identity and D-Bus checks.

Add a bounded single-archive installed smoke verifier in tests/desktop-distribution. Reuse the existing safe unpack helper, then independently compare actual format-3 membership/modes/bytes, declared Git inputs, notice composition, source identity and all installed members in a disposable ordinary-user installation. Remove the extracted copy before checking the active selection and installed program identities. Verify real CLI help/version and both installed package-identity replies. Add isolated negative controls and a separate machine-readable job receipt as specified in quickstart. Preserve the existing two-distinct-revision installed verifier. No archive or profile transfer, new trigger, secret, additional credential or publication. A successful smoke job leaves actual ordinary window, receiver, compatibility/recovery, ARM64 variants and publication/rights as separately verified criteria.

## Check the menu through its own observation

Keep the existing isolated Xvfb, session bus and window-manager observer in [the installed check](../../tests/desktop-distribution/linux_installed.py). Separate the bounded result from combined desktop output and keep process-group cleanup on every path. Keep file or pipe ownership in the private test scope. Do not recover a result by scanning logs for a JSON fragment or accept a stale result. Preserve the independent installation result and distinguish a missing launch measurement.
