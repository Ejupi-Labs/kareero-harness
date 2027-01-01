# Paired Firefox witness boundaries

## Browser and native host

The existing [paired Firefox manifest](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/manifest.firefox-paired.json)
identifies `listing-inbox@kareero.org`. The browser must discover the current scoped
`com.ejupilabs.kareero.listing` manifest and start the exact installed host. Use the existing
[managed registration](../../../tools/pair_listing_browser.py) and
[Mozilla launch checks](../../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs).
Record the actual Firefox grant, real toolbar entry and trusted input. The toolbar action
supplies the transfer. Keep the fixture, Firefox, app data and all desktop processes in one
continuous ordinary-user runner for each case. Use separate disposable cases for stock success,
permission denial, a granted stale capture and uncertain recovery.

The existing [delivery protocol](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing-delivery-protocol.mjs)
uses `SUBMIT` and `STATUS`. A successful commit binds operation, committed exchange, receipt
and payload digest. A later STATUS for the same operation and digest has its own exchange
identity. It can add metadata while reporting the original receipt and the current slot separately.
Use the [native exchange ledger](../../../src-tauri/crates/listing-inbox/src/store.rs) for custody
readback. Count trusted UI activations, Firefox native-bound frame attempts by kind, receiver
launches, distinct admitted exchanges, committed operations and durable listings independently.
An identical replay can reuse an admitted exchange. Record all occurrences in the attempted
message count, even when the exchange ID repeats.

### Ordinary-user observation

After separate execution authorization, preflight an existing, read-only process and pipe
observer scoped to the owned synthetic pair in the same disposable runner. It must work at the
ordinary UID with the normal Firefox launch path and sandbox. Process and pipe tracing is
eligible only if the existing runner permissions allow it, it can establish coverage, and stock
behavior is preserved. Record the observer identity, method, any effect on the run and its
coverage limits. Use the actual Firefox, XPI, manifest and packaged receiver, with ordinary
permission and registration. The stock case excludes a shim, launch wrapper around the receiver,
registration redirection, new instrumentation and sandbox or security-setting changes.

Start observation with the Firefox process tree and before setup actions that could trigger
delivery. For each case record the interval covering the relevant pairing, popup, Read, consent,
document changes, Send or Check actions through terminal state and known browser and receiver
settlement. Follow the subprocess that actually requests the host launch. Bind a successful
launch to the Firefox lineage, the mapped UID, verified executable identity and the manifest path
and add-on ID arguments. Track failed launches separately. Observe the Firefox write side of
the bound native-message pipe and correlate it with the receiver input. Reassemble lengths and
messages using the [existing one-frame native contract](../../../src-tauri/crates/listing-inbox/src/host.rs).
Record only the direction, version, kind, operation ID, exchange ID, payload digest and failure
or partial-frame disposition needed to identify each occurrence. Compare that tuple with the
trusted control interval and read-only ledger. Keep private values and any temporary observation
data within the runner.

An attempted frame is a complete or failed frame write that the observer can classify at the
Firefox native-message boundary, including every repeated frame. An API request that fails
before a pipe opens is a different observation. Record it separately when observable. A
receiver-side read alone establishes delivery of a frame. A visual status or timeout alone
cannot establish that asynchronous work settled. If a browser path such as a portal prevents
binding the launch, a write cannot be classified, an unobserved callback could still run, or
ordinary-user observation is unavailable, mark the affected discovery, count or zero claim
incomplete and state the last observed stage. Use the same rule for pre-pipe failures when
claiming a zero native dispatch. Preserve independently supported UI and custody results.

For the granted stale-capture control, bind one trusted original Send to the explicit
stale-preview refusal when the control stays reachable with all grants intact. The refusal
may carry the prior operation identity. Use the covered native interval for the zero SUBMIT
claim. If invalidation or popup closure prevents activation, record the actual UI boundary
and leave dispatch-time refusal unobserved.

## Desktop evidence and receipt reuse

Use `save-goal`, `browser-send`, `defer-cold` and `link-cold` from the existing
[release runbook](../../../tests/release-qualification/runbook.md#run-the-journeys) and
[checker](../../../tests/release-qualification/check.py). Keep the same Harness archive and
app-data identity across four distinct desktop lifetimes. The first records the title-only
save, blank aim and normal pre-transfer quit. The second covers Send and review. Two normal
post-send restarts then verify the deferred item and the durable link in that order. Keep one
Firefox session and the same original browser observation from Send through both restarts.

Bind `browser-send` as `paired-browser` with the verified XPI digest. The other three use
`desktop` and a null companion digest. Use the same chosen goal ID in `save-goal` and
`link-cold`, and the same receipt and observation digest in all three browser custody steps.
Match the matrix `assembly.revision` and `assembly.tree` to the clean measured runtime checkout
in the [plan](../plan.md#technical-context). Pass that checkout to `check.py --checkout`.
Each receipt requires its witnessed facts. An unobserved blank aim or pre-transfer normal
quit leaves `save-goal` incomplete. The checker validates receipt structure, hashes and
continuity. Keep launch and attempt coverage, keyboard and status observations, goal isolation,
manual identity and cleanup in the supplemental [witness records](../data-model.md).
Check each scoped receipt alongside the supplemental observation dispositions. Review the
evidence for each inapplicable field and identify each applicable fact that remains
unobserved. Keep the existing receipt status and fact schema. An inapplicable supplemental
field supplies no measured value for a required receipt fact. A missing required fact leaves
the affected receipt incomplete. Review each supported receipt separately from the result for
the full assembly matrix.

The saved-search summary carries `browser:<receipt>:<operation>:<digest>` and a separate
`manual:<listing-id>` in the chosen goal. Compare the original URL in retained evidence. The
existing [saved-search checks](../../goal-agent-session/quickstart.md#installed-desktop-check)
cover detail semantics and normal desktop focus. In this witness the Browser item originates
from the real toolbar and the manual item originates from the ordinary Harness save and link.
Record an exact prior supported selection when available and recover it from the same
saved-goal session after normal reopen. Compare it and any existing assessment, packet and
delivery state before and after the manual inspection and Back.

## Fault evidence

Ordinary receipt readback and an installed post-commit uncertain-reply witness have distinct
preconditions. An installed loss claim requires the actual receiver commit while the original
operation remains visibly unconfirmed before Check. Keep the original operation and receipt
through the readback and bind the actual Check interval to a STATUS attempt, its distinct
exchange and zero additional SUBMIT attempts with the observation above. Record focus and
status reachability after Send and Check settle. If the stock run cannot establish the required
conditions, mark the affected criterion incomplete. The existing broker timeout test provides
separately attributed diagnostic coverage. Any new deterministic diagnostic requires its own
approved test-only scope, artifact and method record.

## Installed file identity

The directories which lead to an installed file may be writable by a group only under [A folder only I can change](../../career-campaign-documents/contracts/save-a-word-copy-for-the-employer-website.md#a-folder-only-i-can-change). The registration tool, the Mozilla launch checks and the current-user installer apply that rule. A shared directory is refused; the tool names it. For a directory which my account owns it gives the command which stops sharing it. For any other it says that an administrator has to change it or that a place which is not below it works. Kareero's own data directory must still be writable by its owner alone, which Kareero restores when it starts.

This applies to every browser the [managed registration](../../../tools/pair_listing_browser.py) pairs on Linux. The installation record keeps, for the host executable, the pairing file and the manifest, the device, inode and SHA-256 written at installation. A restart can change the device number of an unchanged file, so both the registration tool and the [Mozilla launch checks](../../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs) ignore the recorded device and inode. A file is the installed one when its exact path, owner, mode and SHA-256 match, under the existing ancestor, link and size checks. The record format is unchanged.

So a file replaced by identical bytes with the same owner and mode at the same path counts as the installed file, and unpairing removes it. A link, another path, owner, mode or content stays refused and is left untouched.

Acceptance: after only the recorded device numbers change, delivery, unpairing and pairing again work. Changed content, mode or a linked file stays refused. Verify with the listing host's registration tests and `tests/browser-pairing`, which also cover a private folder below a shared one, Kareero's own data directory while a private group can write to it, and the refusal of a directory owned by the system.
