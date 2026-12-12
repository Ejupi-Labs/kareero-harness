# Tasks for the Linux desktop runtime

[Specification](spec.md) · [Plan](plan.md) · [Qualification](quickstart.md)

## Setup and foundation

- [ ] T001 Record the exact stock and candidate inputs, locked graph from `src-tauri/Cargo.lock`, archive and installed executable identities. Keep failed stock controls and type each observation by evidence source.
- [ ] T002 Add regression checks under `tests/desktop-distribution/` for the actual desktop byte inspection, including missing library, competing exports, missing tool, unreadable and truncated reports, ordinary imports and preservation of the macOS path. Establish failing cases before correction.

## US1 · Stable assisted and unassisted startup

- [ ] T003 [US1] Correct `src-tauri/crates/provider-connections/Cargo.toml` and only required `src-tauri/Cargo.lock` dependency edges. Verify no private D-Bus link, no credential backend change and unchanged bundled SQLite. Cover FR-01 and FR-04.
- [ ] T004 [US1] Provision current Linux builds in `.github/workflows/check.yml` and applicable active package jobs. Enforce FR-05 on the desktop bytes in `tools/distribution/package_unix.py` before archive creation. Check the rejection cases and the actual stock and new packages.
- [ ] T005 [US1] Run the [installed comparison](quickstart.md#installed-comparison) in all three modes. Record mapped library, native and web controls, installed accessible tree, keyboard journey, speech and normal close at both visits. Verify FR-02 and SC-01.

## US2 · Find saved listings by ear

- [ ] T006 [US2] Exercise the saved search in `src/agent-session.ts` through the installed desktop using the [same-title fixture](quickstart.md#installed-comparison). Verify FR-03 and SC-02 with separate spoken and visible records including failure, retry, selection and Back. Keep UI changes outside this correction.
- [ ] T007 [US2] Reconcile original receipts, observation times, scoped records and operation counts after restart and rollback. Check for zero unintended transfers and external calls under FR-04 and SC-04.

## US3 · Reproducible installation and release evidence

- [ ] T008 [P] [US3] Document prerequisites and failure handling in `README.md` and `tools/distribution/linux-install.txt`. Verify clean setup and a missing development dependency.
- [ ] T009 [US3] Run the [build checks](quickstart.md#build-and-package), provider and distribution suites, affected platform checks and independent review on the final assembly. Verify SC-03, list remaining platform limitations and keep unmet outcomes open.

T001 precedes correction. T002 precedes T004. T003 and T004 precede installed comparisons. T005 establishes the reader controls for T006. T007 uses the same test records. Documentation can proceed beside the first build and must be in the final assembly for T009. Keep the packaging verdict distinct from the complete accessibility issue.
