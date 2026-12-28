# Check the browser application from a saved packet

Part of [campaign continuity](../spec.md) and [the browser session](../../browser-session-host/spec.md). Covers [the saved receipt task](https://github.com/Ejupi-Labs/kareero-harness/issues/154).

## Person and authority

I reopened my campaign packet after trying to apply. I need to know what the portal last confirmed, which files I selected and whether I can safely choose a channel. I can check the same record or return to my packet. Opening or checking this view never approves another action.

Keep this behavior in Harness. Read the local Companion records already available to this packet. Preserve separate inspection, placement and submission decisions and the verified Gmail path when no attempt prevents it. Leave direct local assessments, independent mail and portal history, native storage, agent grants and the browser extension unchanged.

## Observable requirements

1. **Opening**. While checking a saved campaign packet, block any new disclosure. If the read fails, times out or returns unrelated data, explain that the status could not be checked. Offer Back to packet and Check browser status only. A successful no-attempt read can restore the appropriate channel choices, including Gmail for an unsupported form.
2. **Last reliable evidence**. Keep the last uncertain or confirmed attempt on screen through the next check and after failure. Label it as the last saved status and distinguish it from the check result. Keep the destination when known, exact attempt, selected files and their content identities, and any confirmed provider receipt. An absent destination after archival is not proof of failure. Keep the complete packet file list separate from what was selected for the attempt. Render all values as wrapping, selectable text.
3. **Identity and progression**. Bind to the goal, campaign, assessment, packet version and packet review digest. Treat the browser review digest as a separate identity. Require matching attempt and browser digest on packet and individual readback, or on live review and individual readback. A local request ID alone proves nothing about the portal. Reject missing or switched attempts, changed selected files or provider references, incompatible states and older revisions. Allow the same genuine uncertain submission to become confirmed. Confirmation cannot regress. Only a native stop for the same pre-submission work can end a known pre-submission hold. Do not unlock an unconfirmed live effect on an unrelated read.
4. **Deliberate retry**. Each Check requests local status at most once through the adapter. Never inspect, attach, place, submit, invoke Gmail or acquire permission from a read. Prevent a second concurrent check. Preserve a failed check as a barrier to all effect controls including retained handlers, even if a cached review was actionable. Explicit successful placement still leads to a separate deliberate submission. A disposed view or late reply cannot affect a new selection.
5. **Status and navigation**. Group the current result with Check and the last receipt with its proof. Keep Back available during reads. Use one announcement per status transition, no synthetic success or repeated receipt announcement. Keep keyboard focus on Check during recheck and respect a move elsewhere. Preserve selection within retained evidence when only feedback changes. Make the receipt, status and visible focus readable at regular and compact widths, doubled text and both themes.

## Implementation plan

Use the existing application delivery view, its native adapter and scoped presentation styles. Validate the existing read-only packet and attempt responses before projecting status. Keep the last validated receipt and the read outcome separately in view memory. Compare identity and progression across the two reads and across deliberate checks. Map only valid retained state into the displayed evidence. Keep both receipts and errors free of raw transport details. Maintain stable status, navigation and receipt elements during reads. Admit email only from current evidence, and recheck authority on invocation.

No disk format change, persistence of UI state, additional permission or new command. Reopen through the existing native lookup. Reuse campaign styles and source conventions. Keep this change independent of Applications history and the controlled email sender.

## Ordered tasks and verification

- [ ] Map the packet and attempt responses to the existing native state transitions. Cover requirement 3 with distinct packet and browser digests, same-title packets, missing or malformed proof, later confirmation, pre-submission stop, changed files, stale revision, changed receipt and regression.
- [ ] Exercise requirements 1, 2 and 4 through the mounted view and adapter. Use initial failure, retry, pending or failed refresh after placement and after confirmed or uncertain submission, recovery for that attempt, cold return, double activation, delayed resolution and disposal. Count commands and all email and external effects. Include valid no-form Gmail and deliberate two-step approval as positive controls.
- [ ] Verify requirement 5 with real keyboard movement, text selection, long values, tab order, accessibility feedback and visible focus. Compare original and changed running views with inert peers at 960 × 700 light and 600 × 480 dark with doubled text. Exercise the installed cold read against synthetic saved data and confirm no writes or submissions. Record mounted, visual, installed and spoken evidence separately.
- [ ] Verify the production build, repository checks, applicable analysis and exact-candidate code and UX reviews. Keep integration and release acceptance open until supported by evidence.

## Review checklist

- [x] Each user-visible outcome has a positive path, a refusal boundary and a repeatable check.
- [x] Native authority, explicit approval and the no-attempt fallback remain distinct.
- [x] Opening or checking cannot initiate another application. No real employer or mailbox is required for verification.
- [x] Known failures and true unknowns stay distinguishable throughout recovery.

## Compare a failed status check from Today

Use the isolated manual WebKit comparison at `53f5a4675865bfafe4a73e6876592049266038a7` as the pattern for a separate temporary verifier in `tests/browser-application-window`. Compare the production renderers at `1e1c0283c384a00a813aca289fb4168a376cd324` and `41fe691910b920f26ba883cc2e6b835a36cee052` at 960 × 700 light and 600 × 480 doubled dark. Verify the exact first dispatch, source trees, ancestry and workflow. Require two independent clean inventory builds per source and separately reviewed matching pins before one paired matrix.

1. From Today use the physical keyboard to open the saved goal, **Open agent session**, **Review campaign documents**, the exact eligible Campaign assessment, **Open review** for its saved packet and **Review application channels**. Keep the real entry point, adapters and controls. Answer only the ordered synthetic local commands, including the deliberate candidate adoption and packet reads. Use two saved files with only one selected for the attempt. No real profile, employer, credentials, grant, browser session, network or delivery. Never set UI state, focus, selection or scroll by script.
2. On entry return the same uncertain submission in the packet context and individual status. Bind both reads to the exact packet, attempt, distinct browser digest and selected document. On **Check browser status** return the same context, hold the individual read for the pending observation and then reject it once. Record each original outcome honestly, including any lost evidence or enabled Gmail. Never activate an exposed channel. Stop the original at this failed read. An earlier refusal is incomplete and proves nothing about later states.
3. On the changed renderer require stable Check focus through pending and failure, one live announcement per transition, a distinct failure message and unchanged last saved proof. Only Back and deliberate Check may remain available after failure. Keep Gmail disabled and all new review or disclosure actions unavailable. Recheck once by keyboard and confirm the same attempt at a later revision with its exact provider receipt. Use **Back to packet** and verify the same saved packet and return control after the ordinary list reload.

Retain bounded images and verified command, gesture, ownership and geometry evidence. Check the complete focus ring, readable feedback and wrapping of the attempt, file digest and receipt at separate keyboard reading positions as necessary. Stop on unexpected input, command, identity, timing or geometry with a fixed reason. Exercise these refusals, a crossed reply, lost proof and premature channel access in lightweight inert controls. Preserve the existing deadlines, isolation and independent review. This comparison cannot establish installed storage, actual delivery, text selection or spoken output.

## Prepare the stock frame reader for inventory

In 52242752540 both code analyses completed. Ubuntu preparation in the control job was cancelled at its ten-minute limit. The controls did not start and no inventory was produced. The last confirmed event identified the stock Ubuntu runner. Do not infer a product failure or the specific stalled package operation.

For only the comparison controls and inventory jobs, use the installed Ubuntu system reader if the system package is present and the isolated system Python can decode the required PNG format with it. Otherwise prepare the same distribution package with bounded package-manager calls and verify it before running any controls. Use only a fixed preparation stage label. Reject an unverified reader. Keep the runner image, package source, deadlines, controls, four independent builds, exact source and workflow bindings unchanged. No alternate package, additional authority or change to the physical visit is allowed. After independent review allow one new first-attempt inventory dispatch. The earlier failed run and empty pins remain recorded.

## Separate source inventory from reading images

The first runner for the original version in run 52244784230 stopped during distribution package preparation after 121 seconds, before building or publishing its inventory. The controls and both analyses completed. Preserve this failed run and keep the previous inventories separate.

The four inventory workers only build and hash the same six files. They never open a display or decode images. Import the verified reader when decoding a frame and remove image preparation only from the inventory workers. Prove with an isolated interpreter lacking third-party packages that inventory can start, and that decoding cannot succeed with the reader missing. Keep the independent control job with its real pixel round trip as a prerequisite, both reader checks, four fresh builds, exact source and workflow identities, physical visit and artifact checks. Never combine identities across attempts. No product, dependency, runner, time or authority change. Allow one new first-attempt inventory after independent review.

## Confirm the retained receipt on the integrated workspace

Keep the previous paired comparison in 52247977380 as the reference for the earlier workspace. The current main now handles returning to a saved version through Settings. Verify that choosing and checking a saved browser application still preserves the exact receipt and files in this workspace.

On the existing temporary branch join `e5294f016efeda96adc784c312d9e5ff922af480`, tree `057f007ac982b38c5693b096b67b644cb52982fb`. Use original main `89a8d0e713a95365553cfbf330c43d8ac29a8bdc`, tree `f17882639d37baf1ff246930edad780f8cb619be`, and this joined product as the only two subjects. Preserve the earlier verification commits. Update only the subject bindings and their tests. First leave both renderer inventories empty and run the existing inventory workflow once. Require both independent builds of each product and every source, workflow, lockfile and package check. Stop on any mismatch. After independent review pin exactly those four builds and run one fresh paired visit.

Keep the same keyboard sequence, input boundaries, inert native replies, task assertions, artifact restrictions and light and doubled dark sizes. Check the visible receipt and same-attempt result, file choices, unavailable Gmail action and focus on return. Do not mix frames or hashes with another run. This comparison cannot establish an installed cold read, delivery, spoken output or release acceptance.
