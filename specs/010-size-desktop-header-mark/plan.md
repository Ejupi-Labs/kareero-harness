# Plan · Display the desktop header mark at its intended size

**Starting source** `f3d398eed54caf92e1146893743696077ea8c55e`
**Specification** [Desktop header mark sizing](spec.md)

## Summary

The shell image declared in [`src/main.ts`](../../src/main.ts#L141) occupies 40 × 40 CSS px at the starting revision. The installed Linux ARM64 baseline painted 40 × 40 device pixels at 1× and 80 × 80 at 2×. The approved 64 × 64 raster fits a 32 CSS px square at 2×. Size the existing shell image to 32 × 32 CSS px across the tested layouts and retain the header’s semantics and behavior.

## Technical context and constitution check

The desktop header uses the existing TypeScript renderer and CSS. Keep its [header layout](../../src/styles.css#L31) and the existing Workspace navigation markup. The visible name, navigation and entrance already have separate elements. Keep the change local to the mark and adjacent product name. Use native paragraph semantics for that visible name and reset paragraph margins locally. Keep a single text source, the existing decorative raster and an unchanged keyboard path. The current installed comparison starts at [the integrated baseline](https://github.com/Ejupi-Labs/kareero-harness/commit/7063caf14e5f53ecb0f8c12d863a3afb84afa40e). Add a descriptive sizing regression at the mounted header rule in the [shell tests](../../src/main.test.ts) or the existing renderer test path that can resolve that rule. Prove it discriminates against the original 40 CSS px declaration. Use the [entrance tests](../../src/entrance.test.ts) for motion behavior. The [native window minimum](../../src-tauri/src/lib.rs#L283) is 600 × 480. Keep that minimum and the existing platform controls and capabilities. The measured stock WebKitGTK route holds focus at the native minimum and cannot reach the CSS wrap threshold through the tested ordinary controls. Use the existing supported zoom route where one reaches the threshold, or exercise the mounted shell and shipped styles in a layout-capable renderer after confirming the paired stock limit.

Keep the existing header minimum heights. Reserve space above and below the controls for the outline and its offset. The header may grow when the text needs more room. Leave the existing wrap breakpoint and navigation markup in place.

The change introduces no data, IPC, dependency or new release decision. Verify the reused source and artifact identities against the tested revision. Use the [verification procedure](quickstart.md) to pair stock captures with the same WebView viewport and measure unrounded edge coordinates against the image box. Keep installed paint, ordinary navigation, native focus and actual accessibility-tree evidence tied to the exact executable. Compare page zoom and text scaling separately through existing controls. The controlled renderer reports layout, keyboard focus and label evidence at confirmed stock limits. Unobserved capabilities and platforms remain open. Brand, Product Design, Architecture and independent QA review their applicable written criteria before implementation. The combined candidate requires its own revision-bound review under the [constitution](../../.specify/memory/constitution.md).

## Project structure

| Path | Role |
| --- | --- |
| [`src/main.ts`](../../src/main.ts) and [`src/styles.css`](../../src/styles.css) | Existing shell image dimensions, header layout and navigation |
| [`src/assets/kareero-mark.png`](../../src/assets/kareero-mark.png) | Existing raster, SHA-256 `7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633` |
| [`src/entrance.ts`](../../src/entrance.ts) and [`src/entrance.test.ts`](../../src/entrance.test.ts) | Existing decorative entrance implementation and tests |
| [`tasks.md`](tasks.md), [`quickstart.md`](quickstart.md) and [requirements checklist](checklists/requirements.md) | Work sequence, acceptance measurements and written review |
