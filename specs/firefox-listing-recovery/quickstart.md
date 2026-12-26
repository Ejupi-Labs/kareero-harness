# Verify Firefox delivery and cold goal recovery

Use this guide after independent approval of the exact specification and authorization to run
it. Keep synthetic evidence and all runtime state in the disposable scope. The expected source
and archive identities are in the [plan](plan.md#technical-context).

## Preflight the exact pair

1. Verify the Harness archive hash, source manifest and executable hashes. Recover the exact
   paired Firefox XPI or build it from the pinned Extension checkout using the standard
   [paired package command](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/README.md#build-and-load-the-chromium-and-firefox-test-packages).
   Use `pwsh -NoProfile -File tools/package.ps1 -FirefoxDelivery` with `-OutputDirectory` set to
   a new absolute scratch directory. Hash the resulting `kareero-firefox-paired.xpi`, verify the
   paired ID, and record the ordinary Firefox version, build and architecture actually used.
2. Preflight a disposable non-root home, separate XDG app data, display, session bus and private
   loopback network. Check that the installer, Firefox, Harness and the native host will use the
   same ordinary UID and stable absolute home and app-data mapping. Check the effective Firefox
   user and system fallback slots for `com.ejupilabs.kareero.listing`. Stop on an existing foreign
   registration, unknown mapping, unsupported ordinary sandbox or unavailable private network.
3. Serve only approved synthetic content on the private `127.0.0.1:18669` endpoint. Check the
   fixed [listing route and markup](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing.mjs#L31-L58)
   and the response SHA-256 from the same scope before opening Firefox. Use the exact route
   `/jobs/kareero-fixture-synthetic-research-associate-1`, `Odoo` generator, matching canonical URL
   and visible heading/title metadata for **Kareero Fixture — Synthetic Research Associate**.
   Use one visible JobPosting and the approved excerpt, plus a separate unsupported or changed
   document control. Establish zero external destinations or connections during the test.
4. Keep one live supervisor for each case. Run the fixture, Firefox and every normally
   started Harness process in the same private home, network, display and session bus for that
   case. Starting a new disposable runner for each Harness reopen loses that continuity.
   Preflight the existing [ordinary-user observer](contracts/paired-witness.md#ordinary-user-observation)
   and establish its coverage before pairing and the toolbar actions. Record limits before
   using any launch or attempt count. If the stock observer is unavailable, retain only the
   supported observations and mark the affected native claims incomplete.
5. Install the standard Linux package under that user. Pair with
   `kareero-distribution pair --browser firefox`. Read back the managed manifest and executable
   identity. In regular Firefox with a fresh profile, open **about:debugging → This Firefox →
   Load Temporary Add-on**, choose the verified paired XPI and open the fixture tab. Keep this
   Firefox process through popup closure and both post-send Harness restarts. Manifest readback
   proves setup. Witness real Firefox discovery and receiver launch on the first authorized Send.

## Observe one browser listing through both desktop restarts

1. In the first desktop lifetime, save two distinct synthetic goals. Create the first through
   **Today → Create a goal** with title only and record the saved goal ID and blank aim.
   Save and explicitly link a manual listing with the fixture’s exact title and literal URL to
   the first goal through the ordinary desktop flow. Record its distinct identity and entry time.
   Quit normally and
   confirm process exit before browser transfer. Start a second normal desktop process using
   the same app data. Start with no seeded Browser item.
2. Open **Kareero Listing Inbox** from the actual Firefox toolbar on the fixture tab. Verify
   opening leaves the preview unread. Use **Read this listing** and inspect the six fields in
   [User Story 1](spec.md#user-story-1--recover-a-firefox-listing-under-the-goal-i-chose-p1).
   Activate **Allow local delivery** and record the native Firefox permission outcome for native
   messaging, browsing activity and website content. If the prompt dismisses the popup or
   invalidates the capture, reopen, verify the grant and read again. Record zero trusted Send
   activations and separately account for native attempts with the observer. Expect focus to
   move to visible Send, or to Read if Send is hidden, when the popup remains open and **Allow
   local delivery** still owns focus when consent settles and the button becomes hidden.
   Otherwise record the actual focus or closure. [Permission button behavior](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/firefox-transfer-permission.mjs#L48-L61)
3. Keep the reviewed tab and popup current and use **Send to Kareero** exactly once. Observe the
   browser launching the exact managed native host and the matching committed receipt. Bind
   the Firefox attempt and launch to the operation, committed exchange, receipt, canonical
   payload digest and original source, URL and time. After Send settles, record actual focus,
   visible status and the reachability of the remaining status or recovery action. Close the
   popup. Do not copy or seed the resulting Inbox data.
4. In Harness, open **Today → Saved work → Browser inbox**. Observe the heading focus and one
   unassigned item. Confirm the Browser result is absent from both goal searches. Choose
   **Review later**, verify focus returns to the inbox entry, quit normally and confirm process
   exit. Reopen in a distinct desktop process with the same app data and verify the same pending
   receipt and original observation.
5. Choose **Choose a goal**, select the first **Saved goal** and choose **Link to selected goal**
   once. Observe the linking and linked states. Check goal-picker and Back focus when the
   initiating control still owns focus. Record a representative prior supported selection or
   assessment when available. If there is no suitable existing selection, use the linked
   Browser record’s normal **Use [title]** action when eligible and record its selected ID.
   Capture any existing assessment, packet and delivery state. Quit normally for the second
   post-send restart and confirm the fourth desktop process opens the same app data.
6. In the first goal, verify **Listings from your browser** and **Opportunities → Search saved
   vacancies** expose the same Browser item exactly once. Check its **Browser / Observed** label,
   receipt-backed identity and original read time. Confirm a separate **Entered manually /
   Entered in Kareero** item whose literal title and URL match. Use retained detail for the URL
   comparison. Verify **View saved listing** has a computed name identifying its result and
   provenance, focuses its heading, and **Back to saved results** returns to the originating
   action, or to the results heading if the originating row is unavailable. Before inspection,
   recover the prior work from the same saved-goal session and match its recorded identity and
   state. Compare it again after Back. If no eligible supported selection or assessment was
   available, record the baseline and leave that preservation observation incomplete. Verify
   the second goal excludes the two items.
7. Use Tab, Shift+Tab, Enter and Space where the controls support them. Record visible focus,
   computed names, status roles and observable messages at the normal popup width and measured
   desktop size. At Send or Check settlement, record where focus goes if the focused control
   disappears. The [popup renderer](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/popup.mjs#L318-L328)
   tries the first visible delivery control, then nonempty delivery status, then Read. If
   delivery is hidden, it tries Read directly. Record if Firefox closes the popup or the action is
   unreachable. Compare the main journey and negative controls for zero model, application or
   external delivery effects. The recorded accessibility scope is keyboard and UI observation.

## Distinguish refusal and uncertain recovery

1. In a separate disposable permission-denial case, decline **Allow local delivery** on the
   supported page. Verify that Read and its preview remain available and delivery is disabled.
   If Firefox closes the popup, reopen it to check disabled delivery and use a fresh Read to
   verify preview availability. Record the denial, observable focus and status, and attempt
   coverage for zero SUBMIT.
2. In a distinct disposable stale-capture case, positively verify the grants for native
   messaging, browsing activity and website content, and the readiness of the owned receiver.
   Use **Read this listing** on the supported document and record a current preview with
   **Send to Kareero** available. Then change or navigate the document or tab with ordinary
   Firefox controls. Confirm that the grants remain intact and record the actual change. An
   in-place change must alter a reviewed field in the canonical preview.
   If the original capture still has an enabled, reachable Send, activate that control once
   using trusted input before any fresh Read. Witness the explicit stale-preview refusal and
   account for zero attempted SUBMITs from that activation through settlement. Retain the
   refusal message and count evidence. If the old capture or Send becomes unavailable first,
   record the last reachable UI stage, including what reopening shows if Firefox closes the
   popup. Leave dispatch-time refusal unobserved in that branch and account for zero attempts
   only within the covered interval. If either the grant or the observer coverage is uncertain,
   keep the affected claim incomplete. Verify a fresh Read is required before an eligible
   document can offer Send again. End the control after that check. [Broker revalidation](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing-delivery-background.mjs#L260-L285)
3. In a fresh recovery scope, capture one trusted Send. A lost-reply witness requires an
   independently observed native commit and the same operation still visibly unconfirmed before
   Check. After closing and reopening the popup within the same Firefox session, use
   **Check review status**. Correlate the observed STATUS attempt, its launch and new exchange
   with the original operation and digest.
   Match the original receipt, committed exchange and time, and record whether a listing was
   waiting separately. Record settled focus and status as in the positive case. Account for
   zero further SUBMIT attempts through settlement of the original request and Check, zero
   retry gestures and no duplicate listing. A STATUS metadata write is compatible with this
   result.
4. If the receipt is already confirmed when the popup reopens, record ordinary readback. If
   there was no proved commit or pending response, record installed reply loss incomplete. Cite
   or exercise an independently authorized, clearly labeled diagnostic separately. Preserve the
   stock sender, receiver, manifest and permissions for the positive witness.

## Close and review the evidence

From the same disposable scope, use `kareero-distribution unpair --browser firefox`, remove the
temporary add-on or end Firefox, stop the fixture and verify the exit of owned receiver and test
processes and the disposition of private staging. Hold and record discrepancies if ownership
or removal cannot be established. Retain the four existing
returning-applicant receipts and separate scoped evidence as described in the
[witness boundary](contracts/paired-witness.md#desktop-evidence-and-receipt-reuse). Use the
[published runbook command](../../tests/release-qualification/runbook.md#prepare-a-private-matrix)
for the receipt checker. Set matrix `assembly.revision`, `assembly.tree` and the `--checkout`
argument to the exact clean Harness runtime source in the plan. Match the title-only saved goal
ID to the linked goal. If blank aim or the pre-transfer normal quit was unwitnessed, retain
`save-goal` as incomplete and scope each remaining receipt to its own evidence. Check the
[observation dispositions](data-model.md#witness-stage) in the supplemental witness alongside
the four receipt outcomes. Verify the reason and evidence for each inapplicable field. Keep
each missing applicable observation explicit and leave its affected claim incomplete. Review
each criterion in [the spec](spec.md#success-criteria). Give reviewers the revision-bound
result and sanitized evidence. Keep raw profile data, captures and identifiers inside the
authorized scope.

## Compare status outcomes locally

Run `cargo test --locked --manifest-path src-tauri/crates/listing-inbox/Cargo.toml --test handoff` using the supported development environment. Check the three fresh stores individually.

1. Submit a first synthetic listing. While it occupies the inbox, attempt a second distinct listing. Assign the first to its goal. Check the second and retain its exact empty-status retry exchange.
2. In the first history leave that exchange unused. Reopen and check the same operation. Confirm fresh authority, refusal of the earlier choice and absence of a second receipt.
3. In the second history submit the authorized retry and ignore the immediate return value. Reopen and check the exact operation. Require its original committed exchange, one distinct receipt, a matching pending listing and no retry permission.
4. In the third history place another distinct listing in the empty slot before submitting the retry. Check the second operation after reopening. Require the separate occupant to remain untouched and the second operation to have no receipt or live retry choice. Verify the consumed exchange cannot be reused after the slot clears.

Compare the first assignment before and after each history and account for all recorded submission and status exchanges. None of these scenarios demonstrates a browser timeout or a spoken result. Record real browser evidence separately.

## Save the listing for an earlier goal from real Firefox

Run only in a disposable local account with the reviewed installed package and
paired Firefox XPI. Follow the [comparison contract](contracts/choose-the-earlier-goal.md).
Create an earlier research goal and a newer support goal. Quit and reopen.
Read the synthetic Research Associate listing in Firefox. Check the displayed
source and excerpt. Allow the local transfer, then choose Send to Kareero once.
Follow the Browser inbox instruction. Choose Review later and close the app.
Reopen the waiting entry, choose the research goal, check its destination and
link once. Quit and reopen. Check both goals. A receipt belongs to the research
goal alone. Stop on uncertainty and keep the result unconfirmed.
