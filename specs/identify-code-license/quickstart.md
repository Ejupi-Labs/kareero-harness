# Verify desktop code terms

Use an independent clean checkout of the exact candidate with Node, npm, Rust and required native dependencies installed. Record the candidate SHA and environment. These are instructions for a candidate review, not evidence that it passed. Run from the repository root:

```sh
set -eu
umask 077
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
test -f LICENSE
git status --short
git rev-parse HEAD
git archive HEAD LICENSE README.md > "$work/source.tar"
tar -xOf "$work/source.tar" LICENSE > "$work/archive-license"
tar -xOf "$work/source.tar" README.md > "$work/archive-readme"
cmp LICENSE "$work/archive-license"
cmp README.md "$work/archive-readme"
curl -fsSL https://www.gnu.org/licenses/agpl-3.0.txt -o "$work/gnu-agpl.txt"
test "$(wc -c < "$work/gnu-agpl.txt")" -eq 34523
printf '%s  %s\n' '0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0' "$work/gnu-agpl.txt" | sha256sum -c -
cmp "$work/gnu-agpl.txt" "$work/archive-license"
npm ci
npm run check
npm test
npm run build
cargo metadata --locked --format-version 1 --manifest-path src-tauri/Cargo.toml > "$work/workspace.json"
cargo metadata --locked --format-version 1 --manifest-path src-tauri/crates/panta-source/Cargo.toml > "$work/panta.json"
cargo metadata --locked --format-version 1 --manifest-path src-tauri/crates/private-sqlite/Cargo.toml > "$work/private-sqlite.json"
cargo test --locked --workspace --manifest-path src-tauri/Cargo.toml
cargo test --locked --all-features --manifest-path src-tauri/crates/panta-source/Cargo.toml
# Inspect and retain the metadata results before this shell exits.
```

Require a clean checkout, the digest and byte comparisons above, and the root README and license links to resolve. Inspect `package.json`, `package-lock.json`, every `src-tauri/crates/*/Cargo.toml` including both excluded crates, and each metadata result for consistent first-party SPDX identifiers; compare locks to the base for dependency changes. Compare all unrelated notices and vendored manifests to the base. Inspect tracked icons, artwork, native and vendored build inputs and link each to its notice, origin and distribution disposition. Distinguish the first-party Kareero additions in the vendor subtree from upstream material and SQLite's existing terms. Record unknowns by component and distinguish source, build-only, installed system and bundled material. Run any additional applicable native/package workflow for the candidate and record unavailable platforms and artifact-specific inventories as incomplete, not passed. Retain source revision, commands, results and independent review with each criterion; reconcile README links again on the assembled tree.

## Verify the Linux release format 3

Use an independent clean candidate, disposable installation roots and the existing Linux package and installed comparison tools. Retain the candidate commit and tree, actual native target and build variant, build inputs, exact archive SHA-256, member digests and sizes, installed release receipt and before/after profile and receiver identities. Record pass, fail or incomplete against FR-006–FR-008 and SC-005–SC-006. Distinguish mocked source/ELF controls from actual locked builds and installed evidence.

1. **Stock controls.** Independently verify the established incoming format 2 and retained format 1/2 member maps and existing archive instructions. Compare unchanged historical fixture and qualification expectations, including original helper transition. Use a genuine format-2 archive identity for mixed-format testing, separate from a constructed format control.
2. **Offline source and package.** Build or assemble from an isolated genuine clean Git candidate, observing full commit/tree and all declared tracked raw input digests before and after the operation. Compare independent Git blob reads with packaged source identities, root `LICENSE` with the pinned exact bytes, file set (eleven archive members including `release.json`), exact modes and manifest values with separately enumerated actual archive bytes. Compare `INSTALL.txt` against its tracked instructions and exact notice composition for each variant. Confirm deterministic identical SOURCE bytes with the same declared inputs, fixed public links independently of a synthetic nonpublic local remote, correct architecture/version/variant, optional upstream pin and no private paths, unexpected fields or timestamps. Observe refusals for dirty, staged or untracked inputs, unsafe tracked shape, changed or absent LICENSE, wrong SHA/tree or product/packager identity, mismatched actual ELF/feature and a concurrent changed source or build output. Capture exact outcomes and zero publication of bad artifacts. If substitution is needed for an isolated test, report its scope and use genuine source and executable observations separately for qualification.
3. **Isolated installer checks.** Compare a fresh format-3 install, every metadata file beside the canonical programs, exact installed modes, `status` and source/license link discovery after deleting an extracted disposable copy. In separate negative cases with a known working installation, corrupt or remove each new member, change file length/hash, use a rehashed wrong LICENSE, wrong SOURCE schema, duplicate keys, bad field types, extra keys, unbounded or unsafe names, private path, wrong repository/link, conflicting revision, architecture, version, variant, upstream identities or missing/mismatched notices. Include altered rehashed records and changed copied input identities. Verify refusal of unsupported format, wrong host/ELF architecture, unsafe symlink/permission shape, missing/extra format-3 members, changed retained manifest/metadata and retained manager. Check previous active release, files, profile bytes and pairing before and after every refusal, including initial and partial staging failures. Do not equate structure validation with source authenticity.
4. **Real package qualification.** Use native Linux `aarch64` and `x86_64`, with the existing locked product builder and runtime checks. Independently run default on each and the optional `local-letter-counter` ARM64 build with verified llama.cpp revision/tree, using a distinct installation root. Record actual complete member inventory, license, source record, raw ELF architecture, existing desktop/CLI package revision and variant, GNU readelf/D-Bus results, exact composed notice bytes and installed status. Confirm the default lacks counter support and counter carries the existing feature and notice; do not extend architecture support beyond observed cells. Check ordinary launch and CLI status/help/version, applicable pairing/unpair/removal, no unexpected permissions or source retrieval, and retained profile/receiver identity. A mocked build or prior stock receipt cannot satisfy these checks.
5. **Compatibility and recovery.** Verify the new manager’s format-2 incoming verifier and staging against an independently verified earlier package, without adding a public import action. Use the original format-2 archive for an ordinary fresh install, then perform format 2→3 and format 3→3 updates with distinct actual revisions. Verify older retained format 1 rollback where supported and format 2 rollback, plus alternate-variant same-revision collision. After rollback, use the actual older active manager to attempt the unsupported forward switch, require rejection with unchanged working selection, then use an independently checksum-verified freshly extracted format-3 archive's `./linux_install.py rollback` to recover the retained correct release. Compare its exact metadata and earlier immutable released bytes. Separately corrupt the retained target manager or each metadata member and verify refusal without execution or selecting it. Check profile, helper and independently paired receiver before and after successful and refused transitions. Record actual native outcomes separately from historical helper transition and reconstructed fixtures.
6. **Independent disposition.** Recheck both implementation reviews, architecture compatibility and recovery, UX discoverability, exact source/build/archive/installed evidence and any changed material inputs. Check the source link syntax against the observed revision and tree. Establish actual public availability and completeness of corresponding source and build material separately before distribution, together with full third-party notices, artwork rights, and separate platform and browser distribution reviews. The local package's metadata alone cannot close those gates. No publication is performed by this verification.
