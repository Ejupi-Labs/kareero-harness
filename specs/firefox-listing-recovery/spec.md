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
2. Given a title-only saved first goal with blank aim and a normal desktop quit before transfer,
   one **Send to Kareero** activation on a current, fully granted preview uses Firefox
   native-host discovery, produces one durable receipt and leaves one unassigned Inbox item.
   Both goals’ saved searches exclude that item.
3. Given that item, **Review later** followed by a normal quit and a distinct desktop process
   preserves the same unassigned receipt. Explicitly linking it once to the first goal, then
   quitting and reopening again, preserves its receipt, source, URL and original observation time.
4. Given a separately saved manual listing with the same title and literal URL linked to the
   first goal, its saved search shows exactly one result of each source, with distinct identities
   and source/time labels. The other goal excludes both records. Inspect retained evidence to
   compare the URLs. Where available, recover a representative prior supported selection or
   assessment from the saved-goal session. Opening and returning from the manual detail
   preserves its identity and any existing packet and delivery state.

### User Story 2 — Stay in control of permission and what gets sent (P1)

A person can read without granting local delivery. They can identify what choice is pending and
recover from a closed popup or unsupported page before choosing to send.

**Independent test** Exercise denial and a positively granted stale-capture control in
separate disposable cases. Use normal browser controls and compare observable focus, status
and attempted message counts.

1. In a separate permission control, declining the Firefox request keeps Read and the preview
   available and keeps delivery disabled. Pairing, opening, reading and granting alone produce
   zero submissions. After granting, expect focus to move to a visible Send or Read when the
   popup stays open and the permission button still owns focus as it becomes hidden. Otherwise
   record the actual focus or closure. Reopen, confirm the grant and read again if needed.
2. In the granted case, first observe a ready owned receiver and a supported current preview
   with Send available. Then change the document or tab. With all grants intact, if the
   original Send remains enabled and reachable, activate it once using trusted input. Observe
   an explicit stale-preview refusal and zero attempted SUBMITs. If the UI first clears the
   capture, disables Send or closes the popup, record the last reachable stage and leave
   dispatch-time refusal unobserved. Verify that an eligible document needs a fresh Read.
3. Keyboard navigation reaches the live controls. Search, inspection and Back preserve meaningful
   focus. Read, delivery, deferral, goal choice and link outcomes remain distinguishable in the
   actual interfaces. After Send or Check settles, record where focus lands and whether the
   remaining status or recovery action is reachable. Capture visible focus, accessible names
   and polite status in their measured scope.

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
   one original committed operation and one listing. Correlate the Check attempt and its native
   launch to the original operation and digest. Check causes zero additional SUBMIT attempts
   and no additional listing.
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
  private loopback and display, and clean effective native-registration slots. Keep the fixture,
  Firefox and all desktop lifetimes within one live isolated runner per case. Use the normal
  installed registration, preserve Firefox and OS security settings, and establish actual
  browser discovery and launch of the intended packaged receiver on the authorized toolbar send
  with an ordinary-user observation of the owned pair. Mark a launch or attribution incomplete
  if it cannot be witnessed under those conditions.
- **FR-003** Use an owned static Odoo-shaped listing at the supported loopback route. Verify the
  response digest and the extractor’s visible evidence before the journey. Observe a current
  preview with Send available in a distinct granted control before changing the document. Use
  synthetic data with no external destinations.
- **FR-004** Require separate trusted actions for Read, native local-delivery consent, Send and
  Link. Observe all six preview fields and all three delivery grants or the denial. Account
  for zero attempted SUBMITs from pairing, opening or reading the popup, granting, denial and
  stale-capture controls. In the granted stale case, distinguish an explicit refusal after one
  reachable original Send from invalidation before activation. Observe native attempt counts
  separately from trusted gestures, launches, admitted exchanges and durable listings. Mark
  applicable claims with missing coverage incomplete.
- **FR-005** Observe one real Send and correlate the original operation, committed exchange,
  receipt, canonical payload digest, source, URL and time. Witness the title-only save with a
  blank aim and a normal desktop quit before transfer. Preserve the same pending item across
  deferral and a normal restart, then its single explicit link to that same goal across a second
  post-send normal restart in the same app data. Keep Firefox and the add-on session alive through
  the Send and cold stages.
- **FR-006** Use the Browser shelf and saved search to verify one Browser identity and one distinct
  manual identity for a matching title and URL in the chosen goal. Exclude both from the other
  goal. Verify the literal URL and details in retained evidence, source/time attribution, and
  preservation of an exact prior supported selection or assessment when available, including
  recovery after a normal reopen and comparison through manual inspection and Back. Record any
  existing packet and delivery state through the same interaction.
- **FR-007** Verify keyboard reachability, computed names, visible focus, and outcome or polite
  status behavior in the normal popup and desktop. Confirm the inbox heading on open, return to
  the inbox entry on defer, and goal-choice and Back focus when the originating action still owns
  focus. Confirm manual detail heading and return focus. Record actual focus after Send or Check
  settles, including any fallback when the initiating control disappears, and reachability of the
  remaining status or recovery action. Record the observed accessibility scope.
- **FR-008** In a fresh recovery scope, require a genuinely committed send, a visibly unconfirmed
  original operation before Check, and ordinary popup close/reopen and Check. Match a new STATUS
  attempt and exchange to the original operation and digest and recover the same receipt and
  committed exchange. Prove no additional attempted SUBMIT or listing and distinguish receipt
  from current occupancy.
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
- **Witness stage** records a method, evidence scope, overall result and a disposition for
  each observation, including the reason and evidence for any inapplicable field.

## Success Criteria

- **SC-001** A conflict-free, pinned installed pair acknowledges one real toolbar send and stores
  exactly one original unassigned observation. Witness the Firefox launch of the intended
  receiver and exactly one attributable SUBMIT attempt. Independent denial and granted stale
  controls yield zero attempted SUBMITs in their covered intervals. For the granted stale
  capture, witness explicit refusal after one trusted activation if the original Send remains
  reachable and the grant is intact. If the UI blocks activation first, record that boundary
  and leave dispatch-time refusal unobserved.
- **SC-002** The original receipt, item and goal assignment survive two normal desktop restarts in
  the same app data. The chosen goal returns distinct Browser and manual records and the control
  goal excludes both. Record the saved goal with blank aim and a separate normal pre-transfer
  quit. A representative prior selection or assessment, when available, is recovered and
  preserved through inspection.
- **SC-003** A keyboard user can complete the covered journey with the expected names, visible
  focus and observable status at the normal popup width and desktop interaction size used.
  The settled Send and Check paths account for the remaining focus and status reachability.
- **SC-004** A separate witness shows the committed yet unconfirmed operation before Check,
  restores the exact receipt through Check after popup closure, and accounts for zero new
  SUBMIT attempts or duplicate listings. Ordinary readback and controlled diagnostics retain their
  own method and cannot satisfy this criterion on their own.
- **SC-005** Authorized test evidence and the cleanup record let independent QA reproduce the
  attribution and determine which stages passed, failed or stayed incomplete. The shareable
  summary contains only the approved evidence scope, hashes and counts. Check the scoped
  release receipts against the exact clean runtime source and retain only supported step results.
  Review evidence-backed inapplicability separately from applicable observations that are missing.

## Assumptions

The approved starting scope is a disposable ordinary-user Linux ARM64 runner with regular
Firefox, the existing paired XPI, the installed Harness and a loopback-only synthetic fixture.
Ordinary Firefox launch and native discovery in this environment still need observation. Other
browsers, spoken screen-reader status, live recruiting websites and application delivery have
separate qualification. Verification and any new diagnostic require separate execution approval.

## Status after a retry with no observed reply

When I check a listing again I need the desktop to identify that listing, even if a different listing now occupies the inbox. My check must leave earlier assignments alone. Only a separate, deliberate Retry may send a listing again.

**FR-010** For a known, uncommitted attempt in an empty inbox, a new Firefox status request may provide a fresh retry exchange for that operation. An earlier exchange must no longer authorize submission. A retry already accepted by the desktop must remain attributable to its own operation, digest, committed exchange and receipt. After a retry encounters a different occupant, a check while that occupant remains must neither claim its receipt nor offer a retry.

**SC-006** In three isolated native histories, compare the ordinary responses with the stored operations, exchanges, receipts, pending item and original goal assignment before and after the check. Reopen through a fresh inbox instance. Verify no submission or new listing is caused by status alone. Keep this controlled result separate from the installed Firefox recovery in SC-004.

## Recover a real Firefox transfer in the earlier of two goals

An applicant sees a public opening in Firefox. They review the title, employer,
address and excerpt before choosing to send it to their installed Kareero. They
are not ready to file it yet. When they return tomorrow, they can choose an
earlier goal and find the posting there after another restart.

- **FR-011** For the additional Linux x86-64 comparison, start with the regular
  paired Firefox extension in a fresh ordinary account. Require the actual
  permission decision and one explicit Send from the visible popup. Stop on
  uncertainty. No automated resend, injected observation or alternate receiver.
- **FR-012** Verify the receipt against the waiting item, the reopened item
  after Review later and the one linked record after a second restart. Choose
  the earlier of two goals visibly and verify that the newer one remains empty.
- **SC-007** A person can follow this path with the installed pair using only
  the [ordinary controls](contracts/choose-the-earlier-goal.md). Four desktop
  lifetimes agree with one durable receipt and one assignment. Installation,
  browser interactions, visible outcome and disposal must all be observed.
  Preserve the distinct ARM64, denial, ambiguity, lost reply, keyboard,
  speech and native transport requirements above.
