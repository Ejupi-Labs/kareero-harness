# Implementation Plan for Firefox Listing Delivery and Cold Goal Recovery

**Branch** `verify-firefox-goal-recovery`

**Date** 2026-12-11

**Spec** [Firefox delivery and cold goal recovery](spec.md)

## Summary

Qualify the existing Firefox Listing Inbox route against the landed Harness search. Reuse the
existing native registration, desktop distribution, v1 delivery contract and release receipt
checker. Prepare test-only inputs and a scoped witness after independent approval. Keep the
stock positive case, denied permission, granted stale capture, ordinary receipt readback and
post-commit reply loss attributable.

## Technical Context

| Input | Starting point |
| --- | --- |
| Harness | Linux ARM64 archive from `f3d398eed54caf92e1146893743696077ea8c55e`, tree `94a0bfe3bdeb6c1f72a0a30865c644031ca1ca6d`. Expected archive SHA-256 `034cfe293416455bc86312706744676e84bf646d46a512cd771311ef79ec6a47`, installed desktop `56d058408529228efb7cc60b876871e0e173b89fc3bc74750a9f85cd2a8bb029`, packaged receiver `edb31162b918ad446cd5dc1ce6aa3538a3c76461dfd0e1121e4aadf4b9a41e04`. Verify each as used. |
| Browser and add-on | Regular Linux ARM64 Firefox. Fedora 45 ARM64 with Firefox 162.0 is the target environment. Use the standard paired XPI built from Extension `e778cfeacf513788a2226c3affb77c18e9811363`, ID `listing-inbox@kareero.org`. Record actual Firefox build and XPI SHA-256. Temporary installation lasts for the Firefox session. |
| Registration | Stock `com.ejupilabs.kareero.listing`. Firefox’s user manifest lives under the ordinary user’s home and is shared across that home’s profiles. Inspect the effective system fallback as well. Harness uses the native app-data root and verifies the exact manifest, add-on principal and executable. |
| Fixture | One pinned static synthetic document at the supported loopback route plus a stale or unsupported control. Serve it in the same private network as Firefox. Use the existing extractor contract and independently compare the response digest. |
| Verification | Actual trusted browser input, one live isolated runner per case, normal desktop lifecycles, and read-only native launch, message and custody evidence within existing ordinary-user scope. Use separate cases for stock success, denial, granted stale capture and uncertain recovery. |

Use the [normal Linux installer and pairing procedure](../../tools/distribution/linux-install.txt),
[pinned Extension instructions](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/README.md#local-delivery)
and [Harness’s current Firefox admission checks](../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs).

## Constitution Check

- **I** One behavior with scoped evidence and acceptance in English. Existing product entry
  points define the flow. Any tracked fixture or witness change follows the approved tasks.
- **II** Consent, authority, original receipt and incomplete outcomes stay explicit. Access only
  synthetic local data. Keep raw evidence out of outgoing materials.
- **III** Pin source, artifacts, platform and method. Record observations only for the measured
  pair. Rebind evidence if a material input changes.
- **IV** Independent QA approves the exact spec before execution. Implementation leads,
  Architecture, Product Design and independent QA verify the applicable final evidence. Resolve
  material findings and recheck candidate identity before advancing.
- **V** Name a future fixture or witness for its behavior. Reuse [the existing qualification
  checker](../../tests/release-qualification/check.py), existing receipt names and v1 wire.

## Project Structure

This standalone specification package supplies the [requirements](spec.md),
[verification guide](quickstart.md), [evidence model](data-model.md), [research](research.md),
[existing boundary references](contracts/paired-witness.md), [tasks](tasks.md) and review
checklists. The [release qualification guide](../release-qualification-guide/spec.md) already
owns unrelated release journeys. The [landed saved-search spec](../goal-agent-session/spec.md#find-and-inspect-manually-entered-listings)
continues to own search and manual inspection behavior.

If the accepted follow-up needs a tracked fixture or witness helper, use a descriptively named
test-only directory under `tests/`. The smallest package is a pinned synthetic page with a
negative control, an isolated launch procedure, a positive receipt witness and a recovery witness.
Reuse existing tools where they can witness the required event. Carry forward the approved
source boundary and use read-only observations to correlate digest, time and identities. Leave
application code, browser package modes, publication workflows, persisted schema and current
release receipt checker outside the verification changes.

### Verification order and coverage

| Criteria | Verification approach |
| --- | --- |
| FR-001, FR-002, FR-003 / SC-001, SC-005 | Verify artifacts, sandbox, shared UID and paths, loopback-only fixture and clean effective native slots before pairing. Attribute the exact Firefox-launched receiver and native frame attempts on the owned pair in the same continuous isolated runner, within the coverage of the [stock observation](contracts/paired-witness.md#ordinary-user-observation). A manifest inspection is preflight evidence. |
| FR-004, FR-007 / SC-001, SC-003 | Use independent denial and positively granted stale-capture controls. After changing the document, require a trusted activation and explicit stale refusal when the original Send stays reachable with all grants intact. If the UI blocks activation first, record the boundary and leave dispatch-time refusal unobserved. Account for native attempts separately. Check computed names, actual focus and status at consent, Send and Check settlement. |
| FR-005, FR-006 / SC-002 | Reuse `save-goal`, `browser-send`, `defer-cold` and `link-cold`. Record the title-only save with blank aim and the normal quit before transfer. Observe four desktop lifetimes, including both post-send restarts, in the same profile and Firefox session. Tie the same saved goal to the link. Verify goal isolation, distinct manual identity and recovery of a representative prior supported selection or assessment when available. |
| FR-008 / SC-004 | Use a separate fresh scope. Require native commit plus unresolved popup evidence before Check. Join the new STATUS attempt, launch and exchange to the original operation and digest. Account for zero additional SUBMIT attempts through settlement. Mark unsupported launch or count claims incomplete. |
| FR-009 / SC-005 | Verify owned cleanup and sanitized evidence. Validate the four scoped receipts against the exact clean runtime commit and tree above. Review evidence-backed inapplicability and applicable unobserved fields alongside each receipt and obtain an exact independent verdict. |

### Evidence and dependency disposition

The earlier stock Firefox and Chrome runs on historical pairs, framed receiver replay, and
installed Harness with seeded Browser data each support their recorded boundaries. The normal
positive witness requires one continuous toolbar-to-goal run on this pair. Complete launch and
attempt attribution still depends on compatible existing ordinary-user observation. The existing
popup test covers the mocked timeout state, and the separate broker tests exercise a withheld
reply. A repeatable installed post-commit reply interruption remains a
measurement dependency. A new diagnostic must receive independent test-scope approval with
its effects bounded before use. Compare an already-confirmed receipt checked after popup
closure as ordinary readback. Keep the stock installed claim tied to unmodified artifacts.

Browser Extension owns the fixture and stock browser witness. Harness owns installed custody
and cold readback. Architecture verifies isolation and compatibility, Product Design verifies
the interaction, and independent QA reviews this specification and final evidence. Execution
waits for the exact approval and separate dispatch. The release checker may mark overall release
coverage incomplete when only this scoped journey is supplied. Inspect the four scoped step
results and keep the additional observations distinct. Re-evaluating the Constitution after the
verification design leaves no additional product interface or publication dependency.

## Isolate three native outcomes after Retry

Use the listing inbox integration tests, the production request decoder, a paired Firefox test origin, distinct synthetic listings and a fresh temporary database per history. Extend the existing status rotation coverage with complete assignment and receipt checks. Preserve the first listing's assigned goal while a second operation is unsettled. Exercise a later status with no intervening retry, a committed retry whose original reply was not observed by the caller, and an admitted retry while a third listing occupies the slot. Keep durable request types and current occupancy distinguishable.

Exercise the real local store without browser dispatch or transport interception. Observe closed records through read-only queries after ordinary calls. Never write fixtures into application tables to simulate success. Do not modify the shipping protocol, database, migrations or authorization rules. A native test may discard the return value of an actual operation to model a missing reply. It cannot establish what the popup heard or how many messages a real browser attempted.

## Prove the ordinary path from Firefox to the earlier goal

Extend the existing installed Linux package job for one explicit manual
comparison. Keep the two current Browser journeys and entered listing intact.
Reuse their package, ordinary isolated account model, private display, window
reader, recipient verification and read-only cold observations. Use a fresh
account for this case. Run real native Firefox with the reviewed paired XPI,
its repository's loopback fixture and the installed Firefox registration.
The desktop is the only writer of goals and assignments. The host started
by Firefox is the only writer of the new observation. No protocol, database,
production control, permission or distribution changes.

Apply the [comparison contract](contracts/choose-the-earlier-goal.md).
Record environmental refusals separately from a missing product result.
The independent verifier must be able to distinguish a direct receiver test
from a Firefox toolbar action. Keep the earlier paired witness unchanged.
