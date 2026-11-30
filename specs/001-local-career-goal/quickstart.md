# Acceptance Quickstart — Local career goal

## Bind the candidate

Record the public candidate commit, build output SHA-256, OS and CPU architecture, local webview and toolchain, commands, working paths and whether prerequisites were already installed. Use an authorized disposable OS profile or isolated test environment with synthetic values. Do not mutate a real user’s database to simulate errors. Build from committed lockfiles and launch a normal compiled desktop entry with its bundled frontend, without a Vite server or project credentials in the app. Show offline status using local evidence from the test environment.

Expected working commands after bootstrap include `npm ci`, the checked-in `npm run check`, `npm test`, `npm run build`, `cargo fmt --manifest-path src-tauri/Cargo.toml --all --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml --locked` and `npm run tauri -- build`. Record actual commands, test runner flags, versions, diagnostics and output hashes when implemented. Running `tauri dev` is a development check only.

The [hosted Windows ARM64 verification method](hosted-desktop-verification.md) defines optional disposable-runner evidence for A3 and A6 with one normal release build. Each result remains artifact-bound.

The [hosted Linux WebKitGTK method](linux-webkit-verification.md) records Linux build, offline boundary and acceptance evidence separately.

## Run acceptance

| ID | Action and observable evidence |
| --- | --- |
| A1 — Normal entry and validation | Launch fresh and confirm loading then empty. With keyboard reach “Create a goal” and verify input focus. Send a blank/whitespace title. Require the linked title error, no write and retained aim. Escape or Back behavior follows the visible route and restores focus. |
| A2 — Explicit save and optional aim | Save a synthetic title-only goal. Capture the persisted ID and null aim from a sanctioned read-only view of the same disposable store, or through independent native evidence tied to the actual artifact. Separately save a title with a multiline aim and compare its ID, content and one-row result. Capture native-confirmed success only. |
| A3 — Restart offline | Before closing, capture the named recent goal and original stored IDs. Exit completely and positively observe the owned instance has stopped. Reopen the same artifact offline. Open the latest from Today, confirm its fields and correlate the same ID from the same store. Verify the title-only record remains, and run the normal reopen for title-only as the newest when testing that first save. |
| A4 — Real failure and retry | While a disposable editor is open, use a scoped reversible write fault such as a second SQLite connection holding a writer reservation on that exact test database past the app timeout. Prove the first request cannot write and there is no new row. Verify exact draft and focused retry. Release the owned reservation and retry from the unchanged form. Require exactly one stored record for that save and preserve existing records. Retain the measured failure or the precise reason normal-artifact fault evidence was unavailable. |
| A5 — Lost acknowledgment | Run the native integration case with a real commit and an injected loss after it, then exact replay through the same boundary. Require the original UUID and timestamp and only one row. Independently inspect the adapter test for pinned payload, sticky uncertainty and usable reconciliation. Identify which evidence uses a seam. |
| A6 — Keyboard, scale and entrance | Use visible keyboard focus through normal, validation and retry routes. At 600 × 480 and 200% text or narrower supported equivalent, verify reachable focus, wrapping and no horizontal scroll. In one normal run, activate the foreground action during the actual entrance. Exercise reduced-motion startup and a change during playback, when the supported platform exposes the preference. Check exact static/normal fallback where applicable. |
| A7 — Boundaries and gates | Confirm local data path, no remote action or frontend persistent copy of the draft, three app commands and packaged asset pins. Link actual coverage, CodeQL runs/scope/findings, Sonar CE and analysis ID, gate/imports/findings and QA/lead reviews. Separate each unsupported platform or analyzer condition from measured results. |

Repeat changed checks on the exact final PR candidate. Keep paths carrying test profiles, raw diagnostics, database contents and any nonpublic evidence in the authorized private review location. Share synthetic summaries and ordinary public CI results as appropriate.
