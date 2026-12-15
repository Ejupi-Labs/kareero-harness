# Verify desktop code terms

Use an independent clean checkout of the exact candidate with Node, npm, Rust and required native dependencies installed. Record the candidate SHA and environment. These checks are instructions for a future implementation, not evidence that it passed.

```sh
git status --short
git rev-parse HEAD
git archive HEAD | tar -tf - | sort
curl -fsSL https://www.gnu.org/licenses/agpl-3.0.txt -o /tmp/kareero-agpl-reference.txt
wc -c /tmp/kareero-agpl-reference.txt
sha256sum /tmp/kareero-agpl-reference.txt LICENSE
cmp /tmp/kareero-agpl-reference.txt LICENSE
npm ci
npm run check
npm test
npm run build
cargo metadata --locked --format-version 1 --manifest-path src-tauri/Cargo.toml > /tmp/kareero-cargo-metadata.json
cargo test --locked --workspace --manifest-path src-tauri/Cargo.toml
```

Require the reference size and digest in SC-001 and `cmp` success. Check root README and license links in the clean tree. Inspect `package.json`, `package-lock.json`, every `src-tauri/crates/*/Cargo.toml` including excluded crates, and Cargo metadata for consistent first-party SPDX identifiers; compare locks to the base for dependency changes. Compare all unrelated notices and vendored manifests to the base. Inspect tracked icons, artwork, native and vendored build inputs and link each to its notice, origin and distribution disposition. Record unknowns by component and distinguish source, build-only, installed system and bundled material. Run any additional applicable native/package workflow for the candidate and record unavailable platforms and artifact-specific inventories as incomplete, not passed. Retain source revision, commands, results and independent review with each criterion; reconcile README links again on the assembled tree.
