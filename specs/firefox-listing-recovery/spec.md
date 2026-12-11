# Feature Specification for Firefox Listing Delivery and Cold Goal Recovery

**Feature branch** `verify-firefox-goal-recovery`

**Created** 2026-12-11

**Status** Proposed for independent specification review

**Input** [Verify Firefox listing delivery and cold goal recovery on Linux ARM64](https://github.com/Ejupi-Labs/kareero-harness/issues/41)

## User Scenarios & Testing

### User Story 1 — Recover a Firefox listing under the goal I chose (P1)

A person reviews a synthetic job in ordinary Firefox, explicitly sends it to the installed
Harness, defers review, and later links it to one of two saved goals. The exact Browser item is
available after two normal Harness restarts alongside a separately saved manual look-alike.

**Why this priority** The existing browser delivery and installed saved-search checks each prove a
portion of the route. One continuous installed journey establishes custody across the products.

**Independent test** In a fresh approved Linux ARM64 environment, use the actual toolbar and
installed desktop. Compare the observed listing and native receipt across the process changes.

1. Given the pinned paired add-on, normal receiver and owned fixture, opening **Kareero Listing
   Inbox** leaves the preview unread. **Read this listing** displays the title, employer or its
   fallback, source and posting ID, literal URL, original UTC observation time and excerpt.
2. Given a reviewed current preview and the person’s Firefox local delivery grant, one **Send to
   Kareero** activation uses Firefox native-host discovery, produces one durable receipt and
   leaves one unassigned Inbox item. Both goals’ saved searches exclude that item.
3. Given that item, **Review later** followed by a normal quit and a distinct desktop process
   preserves the same unassigned receipt. Explicitly linking it once to the first goal, then
   quitting and reopening again, preserves its receipt, source, URL and original observation time.
4. Given a separately saved manual listing with the same title and literal URL linked to the
   first goal, its saved search shows exactly one result of each source, with distinct identities
   and source/time labels. The other goal excludes both records. Inspect retained evidence to
   compare the URLs. Opening and returning from the manual detail leaves prior work intact.

### User Story 2 — Stay in control of permission and what gets sent (P1)

A person can read without granting local delivery. They can identify what choice is pending and
recover from a closed popup or unsupported page before choosing to send.

**Independent test** Exercise denial, grant and an unsupported or changed document using normal
browser controls and compare observable focus, status and submission counts.

1. In a separate permission control, declining the Firefox request keeps Read and the preview
   available and keeps delivery disabled. Pairing, opening, reading and granting alone produce
   zero submissions. After granting, observe focus on a visible Send or Read if the popup stays
   open. If it closes or the capture becomes stale, reopen, confirm the grant and read again.
2. An unsupported or changed document cannot dispatch the previous preview. The original tab
   remains usable. A fresh capture is required before another eligible send.
3. Keyboard navigation reaches the live controls. Search, inspection and Back preserve meaningful
   focus. Read, delivery, deferral, goal choice and link outcomes remain distinguishable in the
   actual interfaces. Capture visible focus, accessible names and polite status in their measured
   scope.

### User Story 3 — Check a committed send whose reply was lost (P1)

In a separate fresh scope, a person closes and reopens the popup and checks the original attempt
when the receiver committed the listing and the popup still has an unresolved reply.

**Independent test** Establish the commit and the still-unconfirmed popup operation independently
before Check. Reconcile one original attempt through the actual toolbar with no additional send.

1. Given one trusted Send, an independent observation shows its native commit, while the originating
   operation remains unconfirmed in the popup. Record the operation, digest, original committed
   exchange, receipt and observation time.
2. After popup closure and reopening within the same Firefox session, **Check review status**
   queries that operation and digest, recovers the original receipt and distinguishes that receipt
   from whether the Inbox item was waiting at the time of the check. The case retains one Send,
   one original committed operation and one listing. Check causes no additional submit or listing.
3. If confirmation already arrived, record ordinary receipt readback. A refused, unavailable or
   never-dispatched send also leaves the post-commit reply-loss criterion open. A diagnostic may
   cover withheld-reply logic under its own label. Installed reply loss remains open until the
   required browser and receiver observations agree.

### Edge Cases

- An unavailable artifact, conflicting registration, unverified isolation, unavailable normal
  sandbox or native discovery, or an unexpected fixture response stops the affected stage. Record
  the last observed stage and clean up owned resources.
- A stale capture, newly unsupported page or denied permission cannot cause a v1 submission.
  A changed or unknown candidate invalidates affected evidence until it is rebound and retested.
- A STATUS exchange can add metadata while retaining the same operation and listing. Committed
  recovery never uses **Retry send**. Existing retry eligibility requires a safe Check and the
  original capture in the same live popup.

## Requirements

### Functional Requirements

- **FR-001** Bind each witness to both exact source revisions, the installed Linux ARM64 Harness
  archive and executables, the regular Firefox build, paired XPI and served fixture identity.
  Capture normal process identities and record material environment and package changes before
  relying on earlier results.
- **FR-002** Verify a fresh disposable ordinary-user scope with shared private home and app data,
  private loopback and display, and clean effective native-registration slots. Use the normal
  installed registration, preserve Firefox and OS security settings, and establish actual
  browser discovery and launch of the intended packaged receiver on the authorized toolbar send.
- **FR-003** Use an owned static Odoo-shaped listing at the supported loopback route. Verify the
  response digest and the extractor’s visible evidence before the journey. Provide a disjoint
  unsupported or changed-document control. Use synthetic data with no external destinations.
- **FR-004** Require separate trusted actions for Read, native local-delivery consent, Send and
  Link. Observe all six preview fields, the actual permission grant or denial and zero submits
  from opening or reading the popup, pairing, granting, denial or stale/unsupported controls.
- **FR-005** Observe one real Send and correlate the original operation, committed exchange,
  receipt, canonical payload digest, source, URL and time. Preserve the same pending item across
  deferral and a normal restart, then its single explicit goal link across a second normal restart
  in the same app data. Keep Firefox and the temporary add-on session alive through these stages.
- **FR-006** Use the Browser shelf and saved search to verify one Browser identity and one distinct
  manual identity for a matching title and URL in the chosen goal. Exclude both from the other
  goal. Verify the literal URL and details in retained evidence, source/time attribution, and
  unchanged selected vacancy, assessment, packet and delivery state after manual inspection.
- **FR-007** Verify keyboard reachability, computed names, visible focus, and outcome or polite
  status behavior in the normal popup and desktop. Confirm the inbox heading on open, return to
  the inbox entry on defer, and goal-choice and Back focus when the originating action still owns
  focus. Confirm manual detail heading and return focus. Record the observed accessibility scope.
- **FR-008** In a fresh recovery scope, require a genuinely committed send, a visibly unconfirmed
  original operation before Check, and ordinary popup close/reopen and Check. Match a new STATUS
  exchange to the original operation and digest and recover the same receipt and committed
  exchange. Prove no additional SUBMIT or listing and distinguish receipt from current occupancy.
  Record insufficient evidence as incomplete. Any new deterministic diagnostic needs independent
  review and separately recorded method and outcome.
- **FR-009** Clean up owned registration, add-on, fixture and disposable processes. Keep raw
  profile data, identifiers and logs in the test scope. Retain sanitized counts, hashes, stage
  results, evidence limits and cleanup disposition. The verification scope preserves the existing
  v1 interface and product behavior and authorizes zero model, outreach or application effects.

### Key Entities

- **Run identity** identifies the exact software, fixture and isolated environment for the case.
- **Listing custody** correlates one original observation and native receipt with assignment and
  cold readback. The manual look-alike has its own identity and entry time.
- **Recovery observation** describes the state before Check, the subsequent status exchange and
  the original delivery, independent of the positive journey.
- **Witness stage** records a method, evidence scope and observed or incomplete outcome.

## Success Criteria

- **SC-001** A conflict-free, pinned installed pair acknowledges one real toolbar send and stores
  exactly one original unassigned observation backed by the verified receiver. Denial and stale or
  unsupported controls yield zero submits.
- **SC-002** The original receipt, item and goal assignment survive two normal desktop restarts in
  the same app data. The chosen goal returns distinct Browser and manual records and the control
  goal excludes both. Inspection preserves previously recorded work.
- **SC-003** A keyboard user can complete the covered journey with the expected names, visible
  focus and state announcements at the normal popup width and desktop interaction size used.
- **SC-004** A separate witness shows the committed yet unconfirmed operation before Check,
  restores the exact receipt through Check after popup closure, and accounts for zero new
  submissions or duplicate listings. Ordinary readback and controlled diagnostics retain their
  own method and cannot satisfy this criterion on their own.
- **SC-005** Authorized test evidence and the cleanup record let independent QA reproduce the
  attribution and determine which stages passed, failed or stayed incomplete. The shareable
  summary contains only the approved evidence scope, hashes and counts.

## Assumptions

The approved starting scope is a disposable ordinary-user Linux ARM64 runner with regular
Firefox, the existing paired XPI, the installed Harness and a loopback-only synthetic fixture.
Ordinary Firefox launch and native discovery in this environment still need observation. Other
browsers, spoken screen-reader status, live recruiting websites and application delivery have
separate qualification. Verification and any new diagnostic require separate execution approval.
