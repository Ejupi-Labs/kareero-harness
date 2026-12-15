# Tasks · Display the desktop header mark at its intended size

Use the [specification](spec.md), [plan](plan.md) and [verification procedure](quickstart.md).

## Approval and baseline

- [ ] T001 Obtain exact written review and an implementation assignment for `spec.md` and `plan.md`. Agree a technically supported path for paired stock observations, calibrated native paint at 1× and 2×, live keyboard resize and actual installed accessibility-tree capture. For each magnification feature and wrap threshold, agree either a genuine existing route or a paired stock absence check and controlled-renderer route.
- [ ] T002 Record the baseline image bytes and shell markup. Retain the measured 40 CSS px baseline, painted at 40 device px at 1× and 80 at 2×, and the observed native minimum and ordinary control outcomes. Read the [shell image declaration](../../src/main.ts#L141) and `src/entrance.ts` to establish the keyboard and entrance controls for comparison. Record the raster identity from `src/assets/kareero-mark.png`. FR-001–FR-003.

## User Story 1 · Recognize Kareero and use the desktop header (P1)

- [ ] T003 [US1] Size the existing desktop header image in `src/main.ts` or its scoped style in `src/styles.css`. Keep the image exactly 32 × 32 CSS px in the tested layouts. Give the adjacent name ordinary paragraph semantics with no extra margin, label or stop. Keep the navigation markup. FR-001, FR-002.
- [ ] T003a [US1] Keep the full keyboard outline in view when labels grow. Compare the [controlled doubled-text case](quickstart.md#controlled-renderer-when-a-stock-case-is-unavailable) with the clipped original. Verify the default header heights remain unchanged. FR-002, SC-002.
- [ ] T004 [US1] Add a descriptive regression at the mounted sizing rule in `src/main.test.ts` or the existing renderer test path that can resolve it. Record the test failing against the original 40 CSS px treatment and passing at 32 CSS px. Run the focused shell and entrance tests, TypeScript checking and the renderer build. Verify exact raster, entrance and configuration identity. FR-001–FR-003, SC-004.

## Candidate verification

- [ ] T004a [US1] Reproduce the missing header text on the integrated baseline. Pair the mounted test with [an installed tree comparison](quickstart.md#identify-the-product-in-the-actual-header) at both densities and verify the single brand text independently of the titles. FR-002, SC-002.
- [ ] T005 Use `quickstart.md` to verify the paired 1×/2× default stock matrix, independent width and height triggers, live resize, actual accessibility tree and entrance behavior. Pair effective magnification and reachable wrap observations where supported. Preserve observed limits on both builds and use the real component in the controlled renderer for corresponding unavailable stock cases. Bind installed and renderer evidence to their respective exact candidates and entry points. FR-001–FR-004, SC-001–SC-003.
- [ ] T006 Obtain independent combined review for the candidate and reconcile any unmeasured or failed `quickstart.md` cases before advancing. Record the platform coverage and any evidence carried forward from an exact earlier revision.

T001 precedes implementation. T002 establishes the regression control. T004 and T005 verify T003 and can proceed independently once the candidate is built. T006 requires both sets of results.
