# Implementation Plan — Save a local career goal

**Branch** `001-local-career-goal` | **Date** 2026-11-29 | **Spec** [Feature specification](spec.md)

## Summary

KAR-13 ships a first complete Today → create → local save → reopen flow in Tauri 2. KAR-12 defines its thin web/native boundary. Use a bundled HTML/CSS and TypeScript renderer built with Vite and a native Rust store using bundled SQLite via rusqlite. Keep explicit UI state, three app commands, a single local table and published stable dependencies locked after bootstrap. Exact behavior is in the [native contract](contracts/local-goals.md).

## Technical Context

| Area | Decision and evidence to retain |
| --- | --- |
| Native and frontend | Tauri 2, stable Rust, TS over HTML/CSS, Vite and official Tauri TypeScript IPC. No framework is needed for three views. Lock exact dependency resolutions with `Cargo.lock` and `package-lock.json`. Use supported stable releases and official registries. Record the resolved versions, source and compiler/target in the PR. |
| Local ownership | Rust resolves Tauri’s app-local-data directory for a stable identifier `com.ejupilabs.kareero`, then owns `goals.sqlite3` and SQLite sidecars. Bundled SQLite reduces dependency on an OS SQLite version. Separate UI state from storage and retain no application goal data in web storage. |
| Durability and recovery | SQLite schema version 1, transactions, rollback journal with synchronous EXTRA verified on readback, bounded busy timeout and PK replay. No success until the transaction commits. Goal lookup/order and retry failure semantics are contract-bound. No data-directory override in a distributed build. |
| Runtime | Self-contained bundled frontend resources, native store and standard platform webview. The runtime flow works offline after the platform prerequisites are present. Windows WebView2 Runtime provisioning is separate from an offline application run. No telemetry, remote assets, updater service, HTTP or shell plugin for this slice. |
| Evidence baseline | The authoring PC reported native Windows ARM64, Rust/cargo 1.96.0, Clippy and rustfmt present, Node 24.18.1/npm 11.16.0, and CodeQL CLI 2.27.5 resolving Rust and JavaScript extractors. These are inventory, with no native compiler/linker probe, WebView2 verification, build or scan performed by this plan. Recheck sanctioned path and exact resolved version at bootstrap. |
| Platform targets | Start on the available Windows ARM64 device with its existing supported toolchain and webview. Validate VS C++ ARM64 build tools/SDK and WebView2 before declaring local readiness. macOS uses its system webview and Linux a supported GTK/WebKitGTK distro with documented dependencies. Use existing authorized CI for builds where available. Report build-only and normal app execution separately per OS and architecture. |
| Scope | Three native commands, one local repository, one principal app window and one frontend adapter. Defer plugin infrastructure, generic bus, generalized runtime test controls, future opportunity layout and speculative installer/update automation. |

## Constitution Check

- English spec, plan, tasks and contract precede application code. UI and independent QA disposition the same immutable revision before delivery release.
- Local data ownership and explicit save are represented in user-visible evidence. GitHub receives reviewed product/approved runtime assets only.
- Native authority, a fail-closed write model and clear offline acceptance are in the boundary and test plan.
- Both leads review implementation. QA independently ties fresh offline and retry results to a candidate. CodeQL and SonarQube coverage and limitations are evidenced per language. PM owns Plane and the release decision.
- Existing GitHub, official registries and sanctioned local tooling cover planned work. No additional commercial service is needed.

## Project Structure

```text
specs/001-local-career-goal/
  spec.md  plan.md  tasks.md  research.md  data-model.md  quickstart.md
  checklists/requirements.md
  contracts/local-goals.md
src-tauri/              # Integration engineer: Rust, lockfile, Tauri config and native tests
src/                    # UI engineer: Today/editor/detail, adapter, tests, assets and notice
index.html              # UI engineer
package.json            # UI engineer, including @tauri-apps/cli and root scripts
package-lock.json       # UI engineer
tsconfig.json           # UI engineer
vite.config.ts          # UI engineer
.gitignore              # Integration engineer; product outputs and local data exclusions
.github/workflows/      # Integration engineer: agreed build/test and CodeQL checks
```

The UI engineer owns the frontend toolchain and the `tauri` npm script. The Integration engineer owns Tauri config pointing to the agreed frontend scripts and `../dist`. No official project generator should overwrite the other engineer's files or the Spec Kit setup. Leads author or amend the contract and review; the two engineers write implementation. Engineers use the same branch from one reviewed revision and stage/commit only their pathsets. Send changes to a cross-owned path through its owner. Coordinate build and dependency writes on the shared workstation.

## Bootstrap and Build

1. Follow [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), [project structure](https://v2.tauri.app/start/project-structure/) and [distribution](https://v2.tauri.app/distribute/). Pin the official stable Tauri/CLI, Rust toolchain and web dependencies actually used. Configure a normal dev entry and a production build with bundled assets. A scaffold in a temporary path may be consulted for exact generated patterns if needed, retaining only the agreed product files.
2. Use npm lockfile installs and Cargo locked builds. Use paths under the intended workspace and standard sanctioned package caches, or isolated external verification outputs. Keep local data, compiled outputs, diagnostic files and credentials out of Git.
3. Restrict app IPC to the three commands on the primary bundled window. Register only these handlers and set explicit app command permissions and a local-window capability. Set production CSP for bundled resources and required local IPC. Exclude remote navigation, arbitrary file paths and generic OS access. Treat optional dev server/hot-reload settings as build-time only. [Calling Rust from the frontend](https://v2.tauri.app/develop/calling-rust/) · [Tauri capabilities](https://v2.tauri.app/security/capabilities/)
4. Use the approved 4,500 ms APNG `src/assets/vortex.png` (SHA-256 `ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d`) and static end state `src/assets/vortex-static.png` (`ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20`). If used, `src/assets/kareero-mark.png` is the approved small mark (`7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633`). The UI engineer adds a brief `src/assets/NOTICE.md` for owner-authorized Kareero artwork. Include only consumed public derivatives. Verify hashes and packaged copies. The approved assets have separate private sourcing and QA references kept outside public history.

## Tests and Analysis

- Integration engineer covers normalization, validation, DB initialization, startup failure, persistence/reopen, timestamps and deterministic recency, two distinct records with the same title, pre-commit rollback, same-ID replay, concurrent replay and post-commit acknowledgment loss. Test with disposable file-backed SQLite and real transaction/reopen semantics.
- UI engineer covers keyboard and editor lifecycle with typed-adapter tests, normalized request vs retained draft, duplicate submission, success/unknown/failure and recovery, and reduced motion/unavailable animation. Use an existing fit-for-purpose stable frontend test runner and one minimal test dependency set where needed.
- Quality commands include locked Cargo check/test and Clippy, rustfmt check, locked npm install, frontend build/typecheck/tests, and one normal compiled app artifact per claimed platform. Independent QA follows [quickstart](quickstart.md). One actual controlled failure in a normal app window and one response-loss native integration test are distinct results. Do not ship a fault switch. Record synthetic test modes and actual fault source if platform limits prevent a normal-artifact failure check.
- **CodeQL:** Use a checked-in GitHub workflow for `rust` and `javascript-typescript` with supported `none` mode on the public repository. Use official actions pinned to verified full commits. Prefer supported hosted Linux x64 for extraction when available, and use the existing sanctioned CLI where useful. Bind actual query suite/version, source SHA, run, languages, extracted source scope and findings. Document generated-code or framework-model gaps. Successful Rust extraction is distinct from a native desktop build. [Supported CodeQL languages](https://docs.github.com/en/code-security/concepts/code-scanning/codeql/codeql-code-scanning) · [CodeQL build modes](https://docs.github.com/en/code-security/how-tos/find-and-fix-code-vulnerabilities/manage-your-configuration/codeql-for-compiled-languages)
- **SonarQube:** Use the sanctioned existing instance and a supported scanner CLI for this repository, with a separately attributable project key after authorized project access. Validate actual instance version, Rust and JS/TS availability and applicable profiles, scanner host/runtime, auth route and installed permissions before issuing or injecting any credential. Set source/test scope over authored Rust and TS, include CSS as supported, exclude generated/vendor/dependency output and private evidence. Point Rust analysis to `src-tauri/Cargo.toml` and verify actual Clippy-linked results if supported. Produce Rust LCOV or Cobertura and TS LCOV from the exact commit with supported tooling. Verify each import and file/line mapping; publish raw artifacts only if reviewed and clearly synthetic. Wait for CE task success, obtain analysis ID, and bind gate, period, findings and coverage to that run. Fix actionable findings and repeat on the exact final candidate. If architecture, credential path, analyzer or reporting format is unavailable, state the exact operational limit and retain a relevant supplementary check, such as locked Clippy with coverage instrumentation or frontend lint/type checking. Supplementary evidence carries its own name and scope. [SonarQube Rust analysis](https://docs.sonarsource.com/sonarqube-server/2026.1/analyzing-source-code/languages/rust) · [Community Build release notes](https://docs.sonarsource.com/sonarqube-community-build/server-update-and-maintenance/release-notes) · [Sonar JS/TS coverage](https://docs.sonarsource.com/sonarqube-community-build/analyzing-source-code/test-coverage/javascript-typescript-test-coverage)
- Report actual tests and coverage denominators by language, scope and command. An analyzer result, coverage number or local CLI inventory is insufficient by itself to assert a passed gate.

## Review, Release and Rollback

1. Get UI and independent QA disposition on one spec-only commit, resolve comments, and give both engineers the same contract and disjoint paths. No application source changes precede that gate.
2. Review the resulting combined branch by both leads. Use a normal PR to `main`, keeping private evidence and original user data outside the public repo. Verification uses immutable candidate and exact command/version receipts. Fix findings, rerun affected checks and rebind evidence after behavior or analyzer input changes.
3. Independent QA verifies the normal artifact and selected target environments. Collect actual analyzer runs, gate/findings and coverage, unresolved critical scope gaps and checks. Never represent planned platforms or unavailable analyzer attribution as measured.
4. Package with documented Tauri platform tooling as appropriate to the verified target. Record artifact SHA-256, architecture, runtime prerequisites and whether install, first launch and offline reopen were exercised. Signing, notarization or clean install are only reported when measured and within this release’s existing authorized channels. On release rejection, retain the previous artifact and the data directory. Treat a future incompatible schema change as its own migration/rollback concern. No remote updater is part of this slice.
5. PM receives the exact spec and candidate/gate milestones and owns the release decision. Start KAR-14 specification after this behavior is independently green and linked.
