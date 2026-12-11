# Paired Firefox witness boundaries

## Browser and native host

The existing [paired Firefox manifest](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/manifest.firefox-paired.json)
identifies `listing-inbox@kareero.org`. The browser must discover the current scoped
`com.ejupilabs.kareero.listing` manifest and start the exact installed host. Use the existing
[managed registration](../../../tools/pair_listing_browser.py) and
[Mozilla launch checks](../../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs).
Record the actual Firefox grant, real toolbar entry and trusted input. An observer may inspect the
bound run, and the toolbar action supplies the transfer.

The existing [delivery protocol](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing-delivery-protocol.mjs)
uses `SUBMIT` and `STATUS`. A successful commit binds operation, committed exchange, receipt
and payload digest. A later STATUS for the same operation and digest has its own exchange
identity. It can add metadata while reporting the original receipt and the current slot separately.
Use the [native exchange ledger](../../../src-tauri/crates/listing-inbox/src/store.rs) for custody
readback. Retain the observed UI activation and separately attribute any protocol counter.
Counting durable exchange identities establishes distinct admitted exchanges. An identical replay
can reuse an existing exchange, so it does not establish the number of attempted sends.

## Desktop evidence and receipt reuse

Use `save-goal`, `browser-send`, `defer-cold` and `link-cold` from the existing
[release runbook](../../../tests/release-qualification/runbook.md#run-the-journeys) and
[checker](../../../tests/release-qualification/check.py). Bind `browser-send` as `paired-browser`
with the XPI digest. The other three use `desktop`. Keep the same Harness archive, app-data
identity and observation through all three process lifetimes. Distinct scopes are required for
separate recovery and refusal cases. Keep registration, keyboard/status observations, goal
isolation, manual identity and cleanup in the supplemental [witness records](../data-model.md).
The release checker still reports unrelated journeys at their measured or incomplete states.

The saved-search summary carries `browser:<receipt>:<operation>:<digest>` and a separate
`manual:<listing-id>` in the chosen goal. Compare the original URL in retained evidence. The
existing [saved-search checks](../../goal-agent-session/quickstart.md#installed-desktop-check)
cover detail semantics and normal desktop focus. In this witness the Browser item originates
from the real toolbar and the manual item originates from the ordinary Harness save and link.

## Fault evidence

An ordinary positive Check and an installed post-commit uncertain-reply witness have distinct
preconditions. An installed loss claim requires the actual receiver commit while the original
operation remains visibly unconfirmed before Check. Keep the original operation and receipt
through the readback. If the stock run cannot establish those conditions, mark this criterion
incomplete. The existing broker timeout test can be cited as separately attributed diagnostic
coverage. Any new deterministic diagnostic requires a reviewed test-only scope and its own
artifact and method record. Keep the real stock manifest, host and add-on for the positive witness.
