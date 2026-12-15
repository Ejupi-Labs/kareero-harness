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
