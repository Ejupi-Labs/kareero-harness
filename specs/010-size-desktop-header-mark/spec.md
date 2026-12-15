# Display the desktop header mark at its intended size

**Status** Draft for independent review
**Issue** [Display the existing desktop mark at its intended size](https://github.com/Ejupi-Labs/kareero-harness/issues/53)

## User scenarios and testing

### User Story 1 · Recognize Kareero and use the desktop header (P1)

When I open Kareero or resize its window, I can see the Kareero name beside the existing square mark. I can reach and use **Today** and **Settings** by keyboard. Magnification controls that my desktop already offers keep their existing behavior.

**Independent test.** Pair the stock baseline and exact installed candidate at matched sizes and display densities. Verify visible identity, decorative image semantics and keyboard navigation. Measure the rendered element and painted artwork independently in the [stock header matrix](quickstart.md#header-matrix). Verify the existing magnification controls and use the [controlled renderer](quickstart.md#controlled-renderer-when-a-stock-case-is-unavailable) for cases beyond a confirmed stock limit.

1. The existing mark fills its 32 × 32 CSS px image square. At default zoom its calibrated painted extent is 32 × 32 device pixels on a 1× display and 64 × 64 on a 2× display, with those dimensions as hard caps after rounding each measured span once.
2. The mark remains 32 × 32 CSS px at the supported minimum and in the tested enlarged and wrapped layouts. The full mark and adjacent name stay visible and aligned. Test genuine page zoom and text-only enlargement on the installed routes that already support each feature. On a route where both builds show that an operation is unavailable, exercise the corresponding layout or text condition on the real component in a controlled renderer and record that scope.
3. Given the header is read through the accessibility tree or traversed by keyboard, the word **Kareero** supplies its visible text once. The image is decorative and the brand block adds no tab stop. The **Workspace** navigation exposes the separate **Today** and **Settings** buttons in the existing order with visible focus and working destinations. A live resize to the native minimum and back preserves the exact focused button, visible focus ring and current page until the person activates a button. Repeat across the wrap threshold wherever it is reachable with existing controls.

### Reading the header on Linux

The [integrated desktop](https://github.com/Ejupi-Labs/kareero-harness/commit/7063caf14e5f53ecb0f8c12d863a3afb84afa40e) exposed the Workspace buttons to AT-SPI. The visible product name was absent from the header subtree. A person reading the banner must encounter the existing name once, followed by the separate Workspace navigation. Preserve the document title, window title, navigation names and decorative image. Reuse the visible text in an ordinary semantic text element. Do not duplicate it in an image name, hidden element, extra accessible label or control.

## Functional requirements

- **FR-001** Use the exact existing [64 × 64 shell raster](../../src/assets/kareero-mark.png) and retain its [artwork notice](../../src/assets/NOTICE.md). Render a 32 × 32 CSS px image square in every tested layout. The complete painted tile fills the image box to the measured raster-edge tolerance and stays aligned with the visible name.
- **FR-002** Expose the single visible **Kareero** text in the header subtree of the installed accessibility tree. Keep the image decorative and the brand block noninteractive. Preserve the **Workspace** navigation, button names, tab order, activation, current-page state and focus behavior. Preserve readable, unobscured labels and controls without horizontal header overflow during resize, page zoom and text-only enlargement. Preserve the existing width and height layout triggers and the focused button across live resize, including a wrap round trip in the applicable evidence route.
At double text size, the entire focus outline on either navigation button must stay within the visible header, clear of the lower divider. Preserve the existing normal and compact heights at default text size.

- **FR-003** Preserve the existing [Today entrance](../../src/entrance.ts) and its assets. In an eligible wide window with ordinary motion, it still plays once and reaches a stable final pose, with a fresh play on a cold open. Trusted input still stops the motion without blocking the intended action. Reduced motion still presents the wide static image, and the constrained layout still hides the entrance.
- **FR-004** Preserve the stock controls, permissions and native window minimum. Verify CSS layout and actual paint independently with predeclared native edge and span-rounding rules. Apply the default-zoom hard caps to the calibrated extent at 1× and 2×. Where genuine magnification is available, compare effective page zoom on both axes at fixed native client size and measure text-only enlargement separately. Where an operation is demonstrably unavailable on both builds, keep the installed observation and controlled-renderer result distinct. A missing measurement remains open.

## Success criteria

- **SC-001** The paired installed cases at 1× and 2× establish the exact CSS square, calibrated full native tile and aligned name at wide and minimum supported sizes. The magnification cases show preserved existing behavior through paired effective measurements or paired observed unavailability with separately scoped controlled-renderer evidence.
- **SC-002** The installed checks find one visible Kareero name, decorative image semantics in the actual accessibility tree, and the existing keyboard path through **Today** and **Settings**. Verify focus retention and successful activation across supported live resize. Verify the wrap round trip on the installed route when reachable or in the controlled renderer when the stock limit is confirmed.
- **SC-003** Entrances in the wide, reduced-motion and constrained checks behave as specified. The assets, desktop icons, package inputs and artwork notice retain their existing identities.
- **SC-004** A descriptive [automated header-sizing regression](quickstart.md#renderer-checks) fails on the original 40 CSS px treatment and passes on the corrected mounted rule.

## Scope and assumptions

The measured Linux ARM64 WebKitGTK route has a 600 × 480 native logical minimum. Its tested stock page-zoom inputs and text-setting route did not change effective page or text scale. Repeat the ordinary observations on the candidate. A genuine change in WebView page zoom, a change in display density, and a controlled CSS viewport or font change supply different measurements. Qualification applies to the actual platform and route observed.

The change is limited to sizing the existing in-app desktop header image, exposing the adjacent visible product name as text and leaving room for the keyboard outline within the same header. Entrance design, system icons, browser surfaces, distribution packaging, and release authorization are separate scopes. Qualification applies to the installed platforms and settings actually observed.
