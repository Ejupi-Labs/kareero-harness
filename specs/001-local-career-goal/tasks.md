# Tasks — Save a local career goal

**Input** [Specification](spec.md), [plan](plan.md), [native contract](contracts/local-goals.md) and [acceptance quickstart](quickstart.md). Start application work after both peer dispositions and one delivery release. [P] tasks may proceed in parallel across the disjoint pathsets in the plan. Engineers keep staging scoped to their paths on the shared branch.

## Phase 1 — Bootstrap

- [ ] T001 [P] Integration engineer verifies Windows ARM64 C++/SDK and WebView2 readiness, and establishes the pinned Tauri/Rust scaffold in `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/build.rs` and `src-tauri/tauri.conf.json`. Own output ignores in `.gitignore`.
- [ ] T002 [P] UI engineer establishes stable TypeScript/Vite, the npm Tauri entry and test scripts in `package.json`, `package-lock.json`, `tsconfig.json`, `vite.config.ts` and `index.html`. Keep startup resources bundled for production.

## Phase 2 — Foundation

- [ ] T003 [P] Integration engineer creates command DTOs and validation in `src-tauri/src/goals.rs`, file-backed SQLite initialization and private path binding in `src-tauri/src/goal_store.rs`, and main-window registration and ACL in `src-tauri/src/lib.rs`, `src-tauri/build.rs` and `src-tauri/capabilities/main.json`. Set production CSP in `src-tauri/tauri.conf.json`.
- [ ] T004 [P] UI engineer builds the contract adapter and common validation vectors in `src/local-goals.ts` and `src/local-goals.test.ts`. Only the adapter invokes native commands. Keep drafts and replay identity in memory.
- [ ] T005 [P] UI engineer establishes Today A, responsive form styles, bundled approved entrance derivatives and notice in `src/main.ts`, `src/styles.css`, `src/entrance.ts` and `src/assets/`. Expose only working routes and verify both preference states.

## Phase 3 — User Story 1: explicit save

- [ ] T006 [P] [US1] Integration engineer implements and tests transactional create, validation, same-title distinct records and exact success response in `src-tauri/src/goal_store.rs` and `src-tauri/tests/local_goals.rs`.
- [ ] T007 [P] [US1] UI engineer implements empty/loading/unavailable Today, labeled editor, native-confirmed success and accessible keyboard status in `src/main.ts`, `src/styles.css` and `src/main.test.ts`.
- [ ] T008 [US1] Both engineers exercise A1–A2 using normal compiled entry after T006–T007 and tie results to `specs/001-local-career-goal/quickstart.md`.

## Phase 4 — User Story 2: offline reopen

- [ ] T009 [P] [US2] Integration engineer implements recent and by-ID reads, deterministic ties, mismatch/unavailable handling and reopen tests in `src-tauri/src/goals.rs`, `src-tauri/src/goal_store.rs` and `src-tauri/tests/local_goals.rs`.
- [ ] T010 [P] [US2] UI engineer implements named recent goal, its detail, fresh read on launch and focus restoration in `src/main.ts` and `src/main.test.ts`.
- [ ] T011 [US2] Both engineers exercise A3 for both aim cases and bind full offline restart evidence to `specs/001-local-career-goal/quickstart.md`.

## Phase 5 — User Story 3: recovery

- [ ] T012 [P] [US3] Integration engineer implements conservative outcome typing, same-ID replay/conflict, rollback and committed response-loss integration tests in `src-tauri/src/goal_store.rs`, `src-tauri/src/goals.rs` and `src-tauri/tests/local_goals.rs`.
- [ ] T013 [P] [US3] UI engineer retains raw fields, focuses retry, preserves exact uncertain payload, prevents parallel submissions, and exercises same-ID retry and malformed responses in `src/main.ts`, `src/main.test.ts`, `src/local-goals.ts` and `src/local-goals.test.ts`.
- [ ] T014 [US3] Both engineers exercise A4–A5 with a private synthetic store and retain exact pass/fail outcomes specified in `specs/001-local-career-goal/quickstart.md`.

## Phase 6 — Cross-cutting acceptance and release

- [ ] T015 [P] Integration engineer configures supported CI checks and two CodeQL languages in `.github/workflows/`. Resolve official runner/action availability and use the agreed query scope.
- [ ] T016 [P] Integration engineer qualifies the existing SonarQube path for Rust and JS/TS using `specs/001-local-career-goal/plan.md`. Keep authentication and private diagnostics out of Git. Retain actual source mapping, imported coverage and server analysis evidence.
- [ ] T017 UI engineer and Integration engineer produce exact source, tool and normal runtime/packaging results, then correct material findings and rerun affected checks against the candidate. Follow `specs/001-local-career-goal/quickstart.md`.
- [ ] T018 Independent QA executes A1–A7 on the exact candidate where supported, including narrow layout, keyboard, reduced motion, and the independent analysis review. Retain private evidence and record actual limitations against `specs/001-local-career-goal/spec.md`.
- [ ] T019 Both leads review the combined PR, evidence, published asset hashes/notice, reported OS and analyzer matrix and open findings. Hand verified disposition to PM using `specs/001-local-career-goal/plan.md`.

## Dependencies & Implementation Strategy

T001–T002 precede native wiring and typed adapter integration. The separately owned tests can be authored against the same contract. Validate each story independently in order and keep all three in the combined acceptance. CodeQL setup can be prepared with bootstrap; run both analyzers after the candidate has functional coverage. QA and lead review bind to the same final revision. Only after KAR-13 is independently green and linked does the next KAR-14 specification begin.
