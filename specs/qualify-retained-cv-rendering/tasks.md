# Tasks — Qualify retained CV rendering

**Input** [Specification](spec.md), [plan](plan.md), [evidence model](data-model.md), [run procedure](quickstart.md) and [candidate acceptance](acceptance.md).

All tasks below are pending. The first is a gate for any executable change. Windows execution and evidence handoff require their own authorization.

## Phase 1 — Setup and independent specification gate

- [ ] T001 Obtain and record independent approval of the exact written revision using `specs/qualify-retained-cv-rendering/checklists/qualification.md`. Resolve material findings in the specification before implementation. [FR-008]

## Phase 2 — Shared prerequisites

- [ ] T002 Extend `src-tauri/src/campaign/tests.rs` with opt-in `Kind::Cv` review, explicit save and separate-process cold read for short, flowing and same-name fixtures. Reopen using the native verified member contract, emit only the exact synthetic bytes and custody witness, and preserve the ordinary saved-letter and cold material checks. Implement [`Specimen.binding`](data-model.md). [FR-001, FR-007]
- [ ] T003 In `tests/retained-cv/qualify_retained_cv.py`, implement the local candidate/package, Windows, installed desktop, Writer, decoder and same-user enabled font identity verification. Admit only positively witnessed prerequisites and initialize [`Toolchain.key`](data-model.md). [FR-002, FR-008, SC-004]
- [ ] T004 Implement isolated case roots, safe input file identity, reopened native byte checks, stable artifact references and the append-only stage journal in `tests/retained-cv/qualify_retained_cv.py`. Preserve the exact prior version and record partial and missing observations. Implement [`Attempt.key`](data-model.md). [FR-001, FR-007, FR-008, SC-004]

## Phase 3 — US1: Inspect actual saved CV pages

- [ ] T005 [US1] Implement the verified headless conversion in `tests/retained-cv/qualify_retained_cv.py` with fresh profile and output, owned-tree timeout, exact post-attempt source checks, fresh output proof and opaque PDF snapshot verification. [FR-001, FR-002, FR-003]
- [ ] T006 [US1] Implement PDFium page rendering and ordered extraction, page bounds and frame, edge/landmark masks, and comparison to independently reviewed reference artifacts in `tests/retained-cv/qualify_retained_cv.py`. Measure selected font faces to complete [`Toolchain.key`](data-model.md) and bind the full-page output and measurements to [`Evaluation.binding`](data-model.md). [FR-002, FR-003, FR-004, SC-001]
- [ ] T007 [US1] Author synthetic ordered source, positive page and landmark expectations in `tests/retained-cv/expectations.md` and implement reference receipt and freeze validation in `tests/retained-cv/qualify_retained_cv.py`. Use the fixture and layout anchors, and hold scored runs until the exact clean references receive both required reviews. Implement [`Reference.key`](data-model.md). [FR-004, FR-005, SC-001]

**Independent check.** Use the recommended native toolchain and exact short/flowing saved CVs. Read full-page evidence linked to the saved bindings and separately approved references.

## Phase 4 — US2: Refuse misleading page evidence

- [ ] T008 [US2] Implement the text-preserving clip, blank page, extra page, missing tail and reordered tail as labeled test-only PDF derivatives. Verify the predicted page/landmark failures and unchanged required text in `tests/retained-cv/test_qualify_retained_cv.py`, using the actual comparison path in `tests/retained-cv/qualify_retained_cv.py`. [FR-005, FR-006, SC-002]
- [ ] T009 [US2] Implement deterministic unavailable, occupied, nonzero and timeout controls in `tests/retained-cv/test_qualify_retained_cv.py` and the explicitly labeled driver control path in `tests/retained-cv/qualify_retained_cv.py`. Verify last stage, stale digest exclusion and cleanup, including lack of a pass for expected control detection. [FR-003, FR-006, SC-002, SC-004]

**Independent check.** QA verifies the complete matrix and Product Design locates the clip on the entire page with the clean reference. Each control identifies the affected page or failed stage.

## Phase 5 — US3: Keep each result with its native version

- [ ] T010 [US3] Add saved-version selection and original retry comparison to `tests/retained-cv/qualify_retained_cv.py`. Reject bytes under the wrong tuple, score same-name replacement with its own frozen reference and apply paired repeat comparisons to each positive version using its own untouched bytes. Verify immutable earlier outcomes, repeat and binding failures in `tests/retained-cv/test_qualify_retained_cv.py`. [FR-001, FR-007, SC-003]

**Independent check.** Pass the replacement case only after a new inspection and reconcile both native versions and all original attempts.

## Phase 6 — Candidate qualification and handoff

- [ ] T011 Finish the test-only command, review intake and sanitized manifest in `tests/retained-cv/qualify_retained_cv.py` and describe the run and review handoff in `tests/retained-cv/README.md`. Enforce exact independent role decisions, fixture-only scope and incomplete versus failed reports using [`Review.binding`](data-model.md) and [`Qualification.outcome`](data-model.md). [FR-005, FR-008, SC-004]
- [ ] T012 Obtain both implementation leads' review of the combined change and Architecture's compatibility and recovery assessment for the exact candidate. When authorized and available, use `tests/retained-cv/README.md` and `specs/qualify-retained-cv-rendering/acceptance.md` to qualify the exact Windows ARM64 candidate. Retain independent QA's verdict on the approved criteria, including the controls, and Product Design's full-page and clip reviews. Bind applicable UX, test and security evidence to the candidate. Resolve material findings and rerun affected checks. Retain the last observed stage when blocked and hand off sanitized qualification evidence under the [project governance](plan.md#constitution-check). [FR-002, FR-003, FR-004, FR-005, FR-006, FR-007, FR-008, SC-001, SC-002, SC-003, SC-004]

## Dependencies & Execution Order

T001 gates T002–T011. T002–T004 provide the shared basis for the ordinary conversion and page evidence (T005–T007). T008 requires that page path. T009 uses T003–T005. T010 requires the byte custody, reference and output comparison paths from T002–T007. T011 joins the implemented cases, and T012 requires their reviewed candidate and an authorized run. Obtain and freeze exact reference reviews during T012 before executing the scored matrix. The workflow retains incomplete dispositions until prerequisites and reviews are positively observed.

## Implementation Strategy

Start with exact saved-document custody and the short CV through the complete ordinary chain. Then confirm the flowing case, the defect and failure controls, and the same-name and repeat cases. The full qualification uses all stories and independent review. The test driver does not join any production entry point.
