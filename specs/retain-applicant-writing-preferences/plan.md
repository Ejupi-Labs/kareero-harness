# Implementation plan — Retain applicant writing preferences

**Status** Written proposal for independent review
**Baseline** `8395d16f326e7d223cb11c0d36bd8a2b66127c72`
**Feature** [Specification](spec.md)

## Approach

Keep profile-local preference state and person decisions native. Expose bounded view/save/check and scoped source inspection through the ordinary frontend, with an explicit read-only preparation snapshot at the later letter entry. Add fixture-only and ordinary installed evidence in stages. Reuse typed document and fact custody, exact prepare and recovery bindings and application-owned command boundaries. Obtain a later explicit implementation decision before connecting this feature to an accepted authored-letter implementation or an actual language-generation path.

## Baseline and source seams

| Existing seam | Planned relationship |
| --- | --- |
| [Cover letter preparation](../../src/campaign-reviewed-material.ts) and [native command adapter](../../src/native-campaign-reviewed-material.ts) | Source of normal language, input selection and visible draft patterns. Add an applicant-controlled entry to the same personal preference settings. Use a typed letter preparation boundary with exact effective snapshot, separate from vacancy-local edits. |
| [Native materials](../../src-tauri/src/campaign_materials.rs) and [command entry](../../src-tauri/src/campaign_materials_commands.rs) | Preserve current deterministic no-model path and exact original review/DOCX digests. Plan backward-compatible settled snapshot readback. Add only bounded local commands and narrow compiled permissions following [app registration](../../src-tauri/src/lib.rs). |
| [Profile fact store](../../src-tauri/src/profile_fact_store.rs) and [Career profile](../../src/career-profile.ts) | Preserve exact fact revisions and explicit confirm. A discovered fact correction uses the existing owned route. |
| [Native documents](../../src-tauri/src/career_documents.rs) and [goal History](../../src/goal-material-history.ts) | Preserve exact immutable literal source and previous version reads. Show original applied revisions without regenerating or reading current preference state as historical authority. |
| [Approved vacancy-letter specification](https://github.com/Ejupi-Labs/kareero-harness/blob/ab05d8ac5a25e416d1e5d6993b661408432530ab/specs/009-revise-vacancy-letter/spec.md) | #48 provides the later explicit person-authored comparison and guarded Save-time identity. Its vacancy-local semantics and dependency on the accepted #38 editor and Save lineage remain. |

## Constitution and evidence gates

The profile owner keeps the right to inspect, withdraw and classify reusable source, with current-language scope visible before a deliberate action. Retained bytes, explicit authority and native typed commands take precedence over inferred authorship or side effects. Keep new scope purpose-named, and run exact native, mounted, full standard checks and independent installed tests before assigning product acceptance. Deterministic evidence proves custody and controlled applicability. Validate actual language output and factual equivalence on the claimed producer; if no approved producer exists, hold that result explicitly. A provider route requires prior separate review of disclosures, permitted fields, local profile and authorized provider. No contact or transport authority enters this package.

[Research](research.md) · [Data model](data-model.md) · [Contract](contracts/writing-preference-custody.md) · [Tasks](tasks.md) · [Verification guide](quickstart.md)

## Verify the original applicant before adding the preference store

The first implementation increment uses the [existing-only Linux return](../../src-tauri/src/applicant_enrollment_bootstrap/linux/anchor/returning.rs) and [active selection](../../src-tauri/src/applicant_enrollment_bootstrap/linux/registry/selection.rs) as integrated at [the desktop baseline](https://github.com/Ejupi-Labs/kareero-harness/tree/b3999bad9fbe04b68b94415e41b6da6472db0590). The earlier proposal's baseline records the initial planning context. Compare the entire original and active receipts inside the native read. Release a positive result only after the final check of the actual objects. Keep the existing enrollment, historical review, data-directory and saved-goal behavior unchanged.

Use one private, writing-specific Settings lifetime for the main document. Recheck it before opening the native read, after the blocking work returns and before displaying the result. A new visit replaces the old one. Unmounting the pane, starting another page load or destroying the main window retires its outstanding work. A late leave for an older visit must not close a newer one. A blur by itself does not identify a new visit. No filesystem lock crosses a user interaction.

Prove the native check and its suspension behavior first with isolated test callers. Review the narrow permission, main-window lifecycle and mounted Settings adapter together before enabling a public entry. Keep the adapter internal until Settings can present a useful, independently reviewed preference experience. Do not expose a link to unfinished work. A successful eligibility check reports a past observation. Reading or changing personal writing will need fresh native ownership held through the protected operation and a coordinated selection barrier. Neither a model request nor a letter operation belongs to this increment.

## General direction interaction

Use one mounted view with a purpose-specific adapter and an explicit return destination. Keep the form, review, pending, source and outcome transitions local to the current visit. Use native buttons, labels and a language group, readable lines, one main action in each state and plain explanations of the scope. Present the exact review as visible text associated with the confirming action. Permit normal page reading for longer entries. Keep the next action and its short result visible together. Announce transitions once, restore the actual caller on return and honor intervening navigation or selection.

Prove the view with synthetic calls in both parent contexts while the existing applicant and protected storage work proceeds. It must not import a test adapter into production, persist personal content in browser storage, install a fallback writer or expose a navigation link on this evidence. Opening from a real parent requires a separately reviewed main-window permission, fresh native ownership through the action and current release, and actual passive recovery. Connecting a later preparation remains a separately verified step.

## Protect a saved direction before connecting letter preparation

Advance the isolated native ownership, initialization and direction history tests before finishing the paired language experiment. T002 remains required for claims of actual language use, examples and matched letter acceptance. The storage step uses independently controlled synthetic applicants and operations. It introduces no ordinary permission, model access, application action or language claim. Keep the mounted review and the native owner independently testable. Connect the two only after both pass acceptance.

1. Reuse the native enrollment verification shared by verified openings and followed companies. Factor a private writing-directory callback that requires no goal. Reacquire the original account, enrollment and active selection for each protected operation. Release in the same visit only. The existing enrollment review and saved goal permissions remain unchanged.
2. Prove a fixed, separate direction store with the existing private SQLite prepared pair. Reservation and completed initialization each require exclusive native custody. Keep a versioned owner record independent of the database to distinguish a verified first use from missing or replaced data. Ordinary opening and Check only read. Do not initialize unqualified upgrades or alter the registry schema, company controls, other receipts or their established interpretation.
3. Prove exact request recording, one conditional successor and recovery through genuine close and reopen. Preserve withdrawal history and an earlier confirmation. Test active and historical lookups separately. Admission for letter preparation must later share the withdrawal boundary.

## Connect the original parents

Keep a single shared preference view. First exercise it in the actual Settings and document preparation components with an explicit injected adapter. Pass the capability using existing application composition. Its absence must keep the original routes unchanged and expose no unusable control. Preserve the identity of the preparation and its state through local Back. Suspend interaction with the original content while reading preferences. Do not copy the preparation into profile preferences or reconstruct a draft by repeating service requests.

Parent disposal closes any active child exactly once. Allow only the current child to restore an opener. Leaving for Today, another goal or Career profile must use existing navigation and unsaved work safeguards. Earlier callbacks cannot change a different view. Use the existing unavailable experience for an unconfirmed applicant. Opening a real production visit and using a direction during generation still require their own native and admission reviews.

## Keep the outcome in view

Use the existing response ownership check. On a confirmed change that still owns focus, reveal the existing live status together with the existing result destination after the new content has been placed. Preserve the normal heading focus, keyboard order and natural scrolling. When both cannot fit, keep the focus destination in view and the status reachable immediately above it. Avoid delayed movement, duplicate announcements, changes to other reply types or document side effects. Keep the document type as a native control and scope its theme treatment to material preparation. This change grants no storage, generation or delivery capability.

## Verify application recovery with an initialized applicant

Use [the application handoff](contracts/check-the-last-writing-change.md) after native history qualification. Keep the test-bound command in the applicant enrollment boundary and the single adapter with the two existing writing views. First verify real protected storage and command release. Then verify strict projections in the renderer, exchange measured native examples and review the combined caller. This sequence introduces no change to default bootstrap, command registration, enrollment initialization, preparation, packet or transport behavior.

## Bring the existing preference editor to the active profile

Build on the verified first-applicant selection used for personal opening assessments. Keep the original account, enrollment and registry reader common to these two consumers. Give writing its own shared or exclusive hold, original owner history and release check. Port only the existing writing store, permission checks, command protocol, adapter, view and relevant parent changes. Keep the verified-opening behavior intact.

First qualify the existing synthetic command against the real protected owner. Then test fresh named enrollment and one-use initialization. Use a separate unmerged Linux candidate for the dedicated permission, desktop registration, startup and both actual parent routes. Inspect the built capability and invoke boundary. Distribute or enable neither entry in main until the independent authorization, isolated process and installed acceptance steps pass. An isolated candidate uses the production callers without a new runtime bypass, fixture endpoint or automatic fallback.

Keep enrollment and preference creation distinct in recovery. A one-use authorization never survives process exit. Reopening an existing, positively identified store is passive. An older account lacking proof remains unavailable for writing until a separate upgrade is specified and verified. Keep personal decisions, company access, other providers and letter generation outside this change.

## Exercise the same native command after a full exit

Use the [dedicated Linux account check](../reuse-verified-vacancy-across-goals/plan.md#dedicated-first-applicant-linux-check) on the same revision. Preserve its three assessment controls, existing runner permissions, boundaries, cleanup and evidence rules. Extend only the isolated driver and the native test fixtures. Each exact active parent needs a new empty case, positive entry and a distinct successful completion signal after all assertions. Do not copy fixture credentials or persist its files.

Verify both setup orders, cancellation, failure, replay, the existing two-goal decisions, company refusal and directory capacity. Run every existing marked command parent, including late reply, locking, retirement and selection changes. Exercise at least one full production owner and command journey without a fixture initialization permission. Have the writer and fresh reader build separate application owners. The test broker may supply window authority and isolated locations only. Require new process entry and confirmed writer exit. Observe the actual saved source and receipt through the same command boundary. Reject changed evidence and avoid emitting applicant data or entered words.

## Connect the packaged main window

In a separate candidate after the [isolated command proof](#exercise-the-same-native-command-after-a-full-exit), register the existing command on Linux. Use a single local capability for the main window on that platform and one permission allowing just that command. Check the effective configuration, compiled capability, registration and actual request boundary together. Preserve every existing grant and its test. Keep remote content and all other windows and platforms outside the new grant.

Advertise availability with a versioned, constant value supplied by the Linux main-window host before application startup. It carries no applicant information or authority. Require the exact value and the desktop runtime before supplying the ordinary invoke adapter. Derive nothing from the browser, form, query string or a trial invocation. The command still checks its main document, current visit, protected owner and release. Keep all other startup paths unchanged. Do not initialize a previously enrolled account or add any repair command.

Verify the packaged route independently before integrating it. Keep the existing default distribution and supported platforms unchanged while evaluating this candidate.

Qualify the [installed applicant walkthrough](installed-applicant-walkthrough.md) with the exact packaged source in a disposable ordinary Linux account. Review the verifier and carrier before selecting the run. Observe the blank first launch before the independent existing-fact journey and bind actual GUI controls, process restart and original protected-store readback to the same artifact. Keep the native command and letter qualifications independently attributable.

## Show a checked direction alongside an editable letter

Use the existing Campaign editor and its original request language. Supply the existing personal writing adapter only for an active, editable Campaign letter with the same parent eligibility as the preparation entry. No extra storage, grant or native method. Keep the guidance separate from the editable values, source inputs, document and draft history.

On request start a fresh visit. Check the current revision, its original source and the latest snapshot on this same visit before presenting the words. Require an exact revision, words, language list, confirmation time and matching applicant visit without a pending change. The supported document languages are exactly `it` and `fr-CH`. Do not guess equivalence. If a direction changes in flight, clear the reference and invite a fresh check. Hide the previous result immediately on refresh. Bound the text to a reading, with no background polling. Dismissal, parent replacement and exit retire the read. Abort outstanding work and ignore late answers. A subsequent visit must not inherit the previous text or let late retirement cancel it.

Keep the reference adjacent in the normal scroll flow. Keep its controls reachable on narrow screens with visible focus. Use one status for a result, keep private prose out of that announcement and never move attention on a late answer. Preserve the existing writing fields, selection, Undo sequence, footer, original source, pending save and interrupted save recovery.

## Use the local letter writer in Campaign preparation

Extend the existing material review and its native admission. Keep one writer for the review transaction and the current saved-file lineage. Use protected applicant reads and the stable Campaign draft-source owner through the commit. Hold no locks while a person reviews the form. Keep this optional capability limited to the supported local main window and an eligible Campaign letter. Retain the prior source-only path on all platforms. No new provider, transport or permission.

Implement and review in order. First freeze independent language controls and compare a pure, versioned local writer against the confirmed sources. Then connect a protected expected-state read, the actual review operation and recovery with a paired versioned proof. Check serialization and compatibility before exposing the new option. Finally carry generated paragraphs and their source through original and edited Word output, and connect the regular form, review and historical source view. Do not expose a path that loses generated paragraphs or cannot recover the original evidence.

The [local contract](contracts/local-letter-preparation.md) applies alongside the [writing store rules](contracts/writing-preference-custody.md). Keep a passive consultation of the current direction in the editor distinct from the version used to prepare a historical letter.
