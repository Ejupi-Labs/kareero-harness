# Qualification decisions

## One continuous installed witness

**Decision** Use the exact landed Harness archive with the paired Firefox test package from the
pinned Extension. Reuse earlier receiver and desktop observations within their measured scope.

**Rationale** The historical Firefox inbox delivery and Chrome defer/link run used earlier
assemblies. The current saved-search witness used a seeded Browser receipt. This issue closes
the boundary from actual toolbar input and native discovery to a cold goal result on one pair.
See the [earlier browser verification](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/README.md#local-delivery)
and [existing release scope](../../docs/release-support.md#career-journeys-and-controlled-applications).

## Private ordinary-user scope

**Decision** Keep the same disposable home, app-data path and Firefox session through the
positive witness. Keep the fixture, Firefox and all desktop processes in one live supervisor or
equivalent continuous isolated scope. Preflight both effective native manifest locations and use
the standard pair command. Use distinct disposable scopes for denial, granted stale capture
and uncertain recovery.

**Rationale** A different Firefox profile under the same home still shares the user manifest.
Harness admission verifies file ownership, exact paths, fixed add-on ID and installed executable.
An override, incompatible portal configuration or conflicting manifest leaves the preflight or
native-discovery stage incomplete. See the [normal installation procedure](../../tools/distribution/linux-install.txt)
and [registration check](../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs).

## Discovery and attempt coverage

**Decision** Use an eligible existing ordinary-user process and pipe observer for the owned
synthetic pair, with the original Firefox launch and sandbox. Review its coverage before
relying on a claim. Record an unobserved discovery, dispatch or attempted count as incomplete.
See the [observation boundary](contracts/paired-witness.md#ordinary-user-observation).

**Rationale** The
[pinned sender](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing-delivery-background.mjs#L386-L394)
uses a native message for each request. The
[receiver](../../src-tauri/crates/listing-inbox/src/host.rs#L19-L42) serves one frame per
invocation, and the [ledger](../../src-tauri/crates/listing-inbox/src/store.rs#L324) can reuse an
admitted exchange. That makes a live launch and repeated frame writes distinct from the user
gesture and durable count. The outcome of a timeout does not establish native settlement.

## Synthetic loopback fixture

**Decision** Use a pinned static Odoo-shaped response and a controlled unsupported or changed
page. Confirm the observed response against the current extractor before authorizing a test.

**Rationale** One visible posting with matching metadata exercises the checked fixture contract
without a live site. The earlier stock Odoo carrier establishes a precedent for the shape. This
run measures the approved synthetic fixture. See the [pinned extractor](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing.mjs#L31-L58).

## Post-commit uncertainty

**Decision** Run separately. Require a commit and an unconfirmed popup state before Check.
Keep the existing test evidence at its own scope. Review the method and its effects
independently before preparing a new diagnostic.

**Rationale** An explicit Check after an already-confirmed send establishes receipt readback.
Popup closure can also happen before dispatch or after acknowledgement. Neither condition
qualifies installed reply loss. The [popup test](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/tests/popup.test.mjs#L233-L241)
uses a mocked timeout to verify UI state. The [broker test](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/tests/listing-delivery.test.mjs#L151-L168)
withholds the original reply and recovers its receipt through STATUS. Capture any installed
observation separately under the [witness boundary](contracts/paired-witness.md#fault-evidence).
