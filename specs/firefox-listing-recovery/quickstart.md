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
4. Install and launch the standard Linux package under that user. Pair with
   `kareero-distribution pair --browser firefox`. Read back the managed manifest and executable
   identity. In regular Firefox with a fresh profile, open **about:debugging → This Firefox →
   Load Temporary Add-on**, choose the verified paired XPI and open the fixture tab. Keep this
   Firefox process through popup closure and both Harness restarts. Manifest readback proves
   setup. The first authorized Send must establish real Firefox discovery and receiver launch.

## Observe one browser listing through both desktop restarts

1. Launch the normal desktop and save two distinct synthetic goals. Save and explicitly link a
   manual listing with the fixture’s exact title and literal URL to the first goal through the
   ordinary desktop flow. Record its distinct identity, entry time and prior session state.
   Start with no seeded Browser item.
2. Open **Kareero Listing Inbox** from the actual Firefox toolbar on the fixture tab. Verify
   opening leaves the preview unread. Use **Read this listing** and inspect the six fields in
   [User Story 1](spec.md#user-story-1--recover-a-firefox-listing-under-the-goal-i-chose-p1).
   Activate **Allow local delivery** and record the native Firefox permission outcome for native
   messaging, browsing activity and website content. If the prompt dismisses the popup or
   invalidates the capture, reopen, verify the grant and read again. Count zero sends to this
   point. If the popup remains open, record whether focus moves to the visible Send or Read.
3. Keep the reviewed tab and popup current and use **Send to Kareero** exactly once. Observe the
   browser launching the exact managed native host and the matching committed receipt. Record
   the operation, committed exchange, receipt, canonical payload digest and original source,
   URL and time. Close the popup. Do not copy or seed the resulting Inbox data.
4. In Harness, open **Today → Saved work → Browser inbox**. Observe the heading focus and one
   unassigned item. Confirm the Browser result is absent from both goal searches. Choose
   **Review later**, verify focus returns to the inbox entry, quit normally and confirm process
   exit. Reopen in a distinct desktop process with the same app data and verify the same pending
   receipt and original observation.
5. Choose **Choose a goal**, select the first **Saved goal** and choose **Link to selected goal**
   once. Observe the linking and linked states. Check goal-picker and Back focus when the
   initiating control still owns focus. Quit normally a second time and confirm a third distinct
   desktop process opens the same app data.
6. In the first goal, verify **Listings from your browser** and **Opportunities → Search saved
   vacancies** expose the same Browser item exactly once. Check its **Browser / Observed** label,
   receipt-backed identity and original read time. Confirm a separate **Entered manually /
   Entered in Kareero** item whose literal title and URL match. Use retained detail for the URL
   comparison. Verify **View saved listing** has a computed name identifying its result and
   provenance, focuses its heading, and **Back to saved results** returns to the originating
   action, or to the results heading if the originating row is unavailable. Verify that opening
   and returning leaves selected vacancy, assessment, packet and delivery state unchanged.
   Verify the second goal excludes the two items.
7. Use Tab, Shift+Tab, Enter and Space where the controls support them. Record visible focus,
   computed names, status roles and observable messages at the normal popup width and measured
   desktop size. Compare the main journey and negative controls for zero model, application or
   external delivery effects. The recorded accessibility scope is keyboard and UI observation.

## Distinguish refusal and uncertain recovery

1. In a separate disposable case, decline **Allow local delivery**. Read still works, delivery
   is unavailable and zero submits occur. Use a changed or unsupported document control and
   verify the previous capture cannot send. Retain the last state seen and the relevant counts.
2. In a different fresh scope, capture one trusted Send. A lost-reply witness requires an
   independently observed native commit and the same operation still visibly unconfirmed before
   Check. After closing and reopening the popup within the same Firefox session, use
   **Check review status**. Correlate a new STATUS exchange with the original operation and digest.
   Match the original receipt, committed exchange and time, and record whether a listing was
   waiting separately. Verify no second submit, retry or duplicate listing. A STATUS metadata
   write is compatible with this result.
3. If the receipt is already confirmed when the popup reopens, record ordinary readback. If
   there was no proved commit or pending response, record installed reply loss incomplete. Cite
   or exercise an independently authorized, clearly labeled diagnostic separately. Preserve the
   stock sender, receiver, manifest and permissions for the positive witness.

## Close and review the evidence

From the same disposable scope, use `kareero-distribution unpair --browser firefox`, remove the
temporary add-on or end Firefox, stop the fixture and verify cleanup of owned resources. Hold
and record discrepancies if ownership or removal cannot be established. Retain the four existing
returning-applicant receipts and separate scoped evidence as described in the
[witness boundary](contracts/paired-witness.md#desktop-evidence-and-receipt-reuse). Use the
[published runbook command](../../tests/release-qualification/runbook.md#prepare-a-private-matrix)
for the receipt checker. Review each criterion in [the spec](spec.md#success-criteria), including
any incomplete stage. Give reviewers the revision-bound result and sanitized evidence. Keep raw
profile data, captures and identifiers inside the authorized scope.
