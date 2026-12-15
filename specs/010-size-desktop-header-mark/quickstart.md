# Verify the desktop header mark and stock behavior

Use the ordinary installed baseline and candidate on the same supported desktop route, with isolated disposable local profiles. Record exact revisions, build artifacts and running executable digests, operating system, WebView engine, and verified window and process identities. Keep those runs and each controlled renderer run attributable separately.

Confirm the shell image loads and decodes as the original 64 × 64 PNG. Verify SHA-256 `7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633` from source and the candidate resource used for the header. For an inline resource, decode and hash the bytes backing the image URL. Check that the [artwork notice](../../src/assets/NOTICE.md), entrance assets and system icon inputs retain their identities. The installed Linux ARM64 baseline on the starting revision measured a 40 × 40 CSS px square with a painted extent of 40 × 40 device pixels at 1× and 80 × 80 at 2×.

## Identify the product in the actual header

With AT-SPI active before an ordinary launch, bind the native window and executable to the same process, then read the exposed document and its first header landmark. Locate the Workspace navigation and its Today and Settings actions within that landmark. Count the preceding product text in the header subtree, excluding application, frame and document titles and any content outside the banner. A single visible text object can expose the same text through both its name and text interfaces. Count that object once. Check that the mark contributes no named image, action or focus stop.

At each display density, traverse both controls with Tab and reverse Tab. Compare the returned roles, names, focused states, native client captures and ordinary close. Pair the integrated baseline’s missing text with the corrected header. Keep any WebDriver geometry measurements separate from the ordinary process. Add a mounted regression for the text and decorative mark beside the sizing regression and show that the original markup fails it. A mounted test alone cannot prove text exposure in the installed application.

## Header matrix

At default page zoom and text scale, pair the baseline and candidate at the same native size in each row. Use both the 960 × 700 wide client and the 600 × 480 minimum logical client on the measured Linux route. For another platform, record its actual supported minimum. The candidate must meet the following sizing targets.

| Display density | CSS square | Calibrated painted span per axis |
| --- | --- | --- |
| 1× | 32 × 32 CSS px | Exactly 32 device px, hard cap 32 |
| 2× | 32 × 32 CSS px | Exactly 64 device px, hard cap 64 |

In each case use the [native paint procedure](#native-paint-procedure), record the image and brand-block rectangles separately, and check that the full tile is visible. The mark and Kareero name remain side by side, with the vertical centers of the image and name element within 1 CSS px. Check visible, unobscured **Kareero**, **Today** and **Settings**, with no overlap or horizontal header overflow. Tab and Shift+Tab through the navigation and activate each button. Check visible focus, correct destinations and current-page state. Use an actual installed accessibility-tree observation tied to the candidate window to verify the brand text once, the decorative image without a separate accessible name or tab stop, and distinct **Today** and **Settings** buttons under **Workspace**. Record any speech observation separately. An unavailable installed tree stays open.

At default zoom and one qualified display density, compare 960 × 500 CSS px and 600 × 700 CSS px with the 960 × 700 wide control. Verify that height alone and width alone each trigger the existing compact header and hidden entrance. Verify the same CSS square, calibrated paint, alignment and navigation in both cases.

On both builds at each density, start on **Today** with **Settings** keyboard-focused. Keep the native window active as it resizes from wide to the supported minimum and back. On the measured Linux route, include the ordinary attempt to resize below the minimum, such as a request for 380 × 480 that stops at 600 × 480. Record the actual viewport, same focused button, fully visible focus ring and **Today** still marked as current before each next action. Press Enter on the still-focused button after widening and confirm **Settings** opens and becomes current. The measured Linux stock resize stops above the 400 CSS px wrap threshold.

## Existing page zoom and text-only behavior

For each platform and ordinary route under review, compare the same existing controls and their measured effects in matched baseline and candidate cases at both display densities. At fixed native client size, record the matching CSS viewport, effective scale on each axis, reported device pixel ratio and visual viewport scale where available, and the computed sizes of the name and navigation labels. A display density change supplies its own measurement.

- **Existing page zoom.** Where the stock route can change genuine WebView page zoom, pair default and 200% in the same native client at both tested densities where that setting is available. If an existing control offers a different enlarged setting, record and measure the actual setting on both builds. At 200%, require the measured effective scale on each axis to be twice its default counterpart within one device pixel over the measured viewport span. Check the exact 32 CSS px tile, full calibrated paint, alignment and keyboard navigation. At nominal effective 2× and 4× the painted span is 64 and 128 device pixels respectively. If the stock route reaches wrapping, hold the available page zoom fixed and resize the active client across 400 CSS px and back. Confirm actual wrapping, the same focused **Settings** button and visible ring, and **Today** current until deliberate activation of **Settings**.
- **Existing text-only enlargement.** Where the stock route supports a distinct text-only setting, pair it with default text size on both builds. At 2× in the narrow default-zoom client, keep the native client, viewport scale and page zoom fixed. Use 200% if available and verify twice the computed name and navigation font sizes within 1 CSS px of rounding. Otherwise record the actual supported enlargement and verify its measured effect. Repeat the image, paint, alignment, label clipping and keyboard checks.
- **Observed stock limit.** On the measured Linux WebKitGTK route the ordinary zoom inputs and Settings view showed no effective page magnification. Ctrl+=, Ctrl+plus, Ctrl+keypad-plus, Ctrl+minus, Ctrl+0, Ctrl+Shift+plus and Ctrl+wheel left viewport and scale unchanged. A verified GTK font-name size change from 11 to 22 and back left the header text at 20, 16 and 16 CSS px with unchanged viewport scale. Repeat the respective inputs and read back their effects on the candidate as well as the baseline. Record the tested inputs, the unchanged measurements and the exact scope. Use the controlled renderer below for each confirmed missing operation or unreachable threshold. Unobserved capabilities, interrupted input, and unavailable measurements remain open.

## Controlled renderer when a stock case is unavailable

Use the real mounted desktop header and shipped stylesheet from the exact candidate in an existing layout-capable renderer. Record the renderer, revision, stylesheet, viewport, applied control and actual measurements. Use this evidence for the corresponding component behavior.

- For the unreachable stock wrap case, move a real CSS viewport from above 400 CSS px to at or below 400 CSS px so the header actually wraps, then back. For example, use 480 → 320 → 480 CSS px. Begin with **Settings** keyboard-focused and **Today** current. At each step verify the exact same focused button, visible focus ring, intended image size, readable aligned name, and unobscured navigation labels and controls. Press Enter on the still-focused button and confirm the destination and current page.
- For unavailable stock text enlargement, apply a controlled text-only change at fixed renderer viewport and page scale. Measure the larger computed font sizes and record the visible Kareero name and both **Today** and **Settings** labels. Check the same image size, alignment, clipping, tab order, focus and activation. For a 200% control, use the same measured twofold font-size criterion as the installed route.

Label each result as controlled renderer evidence. Keep the paired evidence of the stock limit, installed mark and focus observations, and actual installed accessibility-tree result with the installed runs.

## Native paint procedure

1. Capture the ordinary composited WebView at original device-pixel resolution. Pair the capture with the image rectangle and CSS viewport from the same frame and scroll position. Record the native origin and dimensions of the WebView content region and its matching CSS viewport, excluding window chrome and reserved scrollbar gutters from both coordinate spaces. Derive separate horizontal and vertical device-pixel scales from those matched extents. Record the reported device pixel ratio as supporting information.
2. Take a crop of the mark with surrounding header background and keep the raw capture. In the native crop, use three adjacent center scan lines on each axis. Find the outer orange band near each straight side independently of the inner glyph and rounded corners. Sample the neighboring backdrop and the opaque orange just inside each side in the captured color space. For partial edge pixels, estimate fractional coverage from their position between those samples in the channel with the largest measured contrast. For fractional coverage `c`, place a leading edge `1 − c` device px from the start of its split pixel and a trailing edge `c` device px from the start of its split pixel. An abrupt full-background to full-orange transition locates the edge at the boundary between the pixels. Use the median edge coordinate across the three traces. Record all four unrounded coordinates and the raw affected-pixel bounds, including any fractional fringe.
3. For each axis, subtract the unrounded start edge from the unrounded end edge for both the observed tile and the calibrated expected image box. Round each resulting span once to the nearest device pixel, with halves rounded upward. Compare the rounded observed and expected spans at each measured zoom level and apply the hard default-zoom caps to the rounded observed spans. Require each unrounded edge to agree with the corresponding calibrated image-box edge within half a device pixel. A partially covered edge may add one pixel per side to the raw affected-pixel bounds. Retain that fringe in the raw observation. A smaller tile inside a correctly sized element fails the full-extent check. Disagreement across traces or unavailable matching viewport calibration leaves the case open.

Check the arithmetic with the 1× vertical reference span `[31.5, 63.5)`. The backdrop blue channel is 234, the opaque tile blue channel is 47, and a half-covered pixel has an ideal blue value of 140.5. For each control below, use the same captured blue value at both ends. The calibrated expected span is `63.5 − 31.5 = 32` device px.

| Captured blue | Estimated start and end (displayed to five decimals) | Observed span before integer rounding | Rounded observed span |
| --- | --- | --- | --- |
| 140 | 31.49733 and 63.50267 | Approximately 32.00535 device px | 32 device px |
| 141 | 31.50267 and 63.49733 | Approximately 31.99465 device px | 32 device px |

These are arithmetic controls for the painted-span rule. Installed observations use the actual native captures and calibrated edges.

## Entrance regression

- Cold-open the wide default-motion Today view with no early input. Observe changing painted frames followed by a stable final pose. After normal close, reopen in a distinct process with the same disposable profile and observe a fresh play.
- In a separate wide open during motion, Tab through **Today**, **Settings** and **Create a goal**. Verify that trusted input stops the animation and that Enter opens the editor with focus in **Goal title**. This synthetic check needs no saved goal.
- With reduced motion on startup, verify the wide static entrance. During a separate playback, enable reduced motion, then restore the setting and verify that the static image remains without restarting motion in that mount. Use the independent width and height cases to verify the hidden entrance while the header and first action work.
- Check normal window close and process exit for the ordinary launches. Keep measured paint, semantics, keyboard interaction, motion and process evidence attributable to the corresponding observation.

## Renderer checks

Add a descriptive automated regression such as **sizes the desktop header mark to a 32 CSS pixel square** at the mounted image sizing boundary. Assert both axes. Exercise the effective rule in the existing renderer test path if CSS supplies either dimension. Run the same assertion against the original 40 CSS px sizing and against the correction, and retain the expected failure and pass. Also run `npm run check`, `npm test -- src/main.test.ts src/entrance.test.ts` and `npm run build` with the locked dependencies. Use the installed procedure for stock geometry, composited pixels, actual magnification effects, keyboard focus and the installed accessibility tree. Use the controlled renderer procedure for the specific cases beyond a confirmed stock limit.
