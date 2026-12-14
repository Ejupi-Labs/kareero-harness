# Implementation Plan: Measure Installed Mail Request Attempts

- **Branch** `measure-installed-mail-requests`
- **Input** [Specification](spec.md)
- **Status** Written proposal

## Summary

Add a bounded, opt-in native observation surface and an independent ordinary-user witness for mail request occurrences. First establish package and process identity, startup and shutdown coverage, and the difference between claimed dispatch and actual HTTP handoff. Qualify the exact installed boundary with a reviewed synthetic loopback carrier before using it for quiet and cold fixed-original acceptance. [Research](research.md) · [Observation contract](contracts/mail-request-observation.md)

## Technical Context

| Area | Plan |
| --- | --- |
| Runtime | Existing Rust/Tauri desktop and worker, provider-connections crate and native reqwest client. Read version pins from the repository. |
| Witness | Independent same-user collector and Python verification driver using existing test conventions. Use the existing normal installed launcher and isolated synthetic profiles. |
| Storage | Bounded local verification receipts. Existing product stores and their compatibility are unchanged. |
| Initial target | Ordinary installed Fedora Linux ARM64 desktop. Existing Windows ARM64 controlled tests retain their native test-executable scope. |
| Scope and performance | One bounded verification case at a time under a declared lifecycle. No blocking or traffic effects from event capture, collector failure or overflow. Buffer capacity, drain bounds and safe timeout outcome are verification inputs recorded with the receipt. |

## Constitution Check

- **Deliver one verified behavior.** The new evidence answers whether the installed native client attempted a request during a specific operation. The ordered tasks cover only the reporting boundary, its calibration and application to the fixed-original flow.
- **Local ownership and explicit authority.** Native approval and delivery ownership stay in their existing stores and request paths. The activation and synthetic carrier confer no ordinary delivery authority. Reporter data stays local and excludes payloads and private material.
- **Evidence-bound platforms.** Report source, artifact and actual observation platform. A contained process tree or the native test library cannot establish an installed HTTP count.
- **Independent acceptance.** Architecture and independent Quality & Security review exact written scope before code; a separate implementation assignment is required. Both implementation leads and independent QA review the assembled candidate and the actual evidence. Applicable design review continues to own the installed interaction and accessibility distinctions. Recheck exact identities for merge.
- **Purpose-based names.** Name transport and witness code, tests and receipts for their observed behavior. Keep the public spec sufficient to find the native and verification entry points.

The proposed contracts satisfy these gates at the written-design level. Evidence and compatibility remain implementation acceptance conditions. [Constitution](../../.specify/memory/constitution.md)

## Project Structure

The written package includes [specification](spec.md), [baseline research](research.md), [data model](data-model.md), [contract](contracts/mail-request-observation.md), [acceptance matrix](acceptance-matrix.md), [verification quickstart](quickstart.md), [tasks](tasks.md) and [review checklist](checklists/requirements.md).

Implementation would use these existing ownership boundaries.

| Area | Existing seam |
| --- | --- |
| Provider HTTP dispatch | [Gmail connector](../../src-tauri/crates/provider-connections/src/gmail.rs). Record typed native handoffs only where existing requests execute. Preserve builder policy and the response and expiry decisions. |
| Caller phase and attempt context | [Gmail adapter](../../src-tauri/src/goal_agent/providers.rs) and [delegated worker](../../src-tauri/src/goal_agent/gmail_mandate/worker.rs). Carry enough local phase and operation context to attribute events while preserving the existing preflight, claim and send order. |
| Synthetic receiver and cold comparison | [Controlled receiver](../../tests/application-delivery/run_campaign_network.py) and [existing fixture](../../src-tauri/crates/provider-connections/src/campaign_fixture.rs) supply a reference for retained bytes, durable claim and receiver correlation. The compiled test route remains supported separately. |
| Installed evidence | [Installed campaign verifier](../../tests/application-delivery/installed_campaign_case.py) and [installed application acceptance](../persistent-campaigns/contracts/installed-application-acceptance.md) supply the existing installed lifecycle and evidence pattern. The collector adds the independent occurrence and completeness evidence. |

## Delivery order

1. Recheck the approved exact base and accepted T009 runtime evidence. Freeze the scope of the product branch, installed path, carrier constraints and review criteria. Existing job receipts need no duplicate runtime.
2. Introduce a private and bounded sink at the existing request handoffs, preserving ordinary behavior, plus independent process and observation reconciliation. Verify ordinary routing with reporting disabled and enabled under a controlled synthetic environment, including stale, missing and incomplete inputs.
3. Qualify the separately authorized carrier and renderer-independent same-user collector on the identical installed observation path. Require positive and quiet controls, entered preflight with zero HTTP, one unsuccessful token exchange without identity, preflight without a claim, claim without dispatch, and actual dispatch with the live hold followed by the separate final-expiry settlement observation. Reconcile native handoffs, calibrated receiver arrivals and read-only state for each. If proof fails, leave installed counts incomplete.
4. On the exact later qualifying installed release, exercise passive fixed-original recovery and cold readback. The necessary fixed-original behavior must already be present in that candidate. Independently prove the readable same-length wrong-digest fixture and repeated keyboard refusal separately from unreadability. Attach separate request and protected-state outcomes for the scoped flow.
5. Bind verdicts to the reviewed combined candidate. Preserve the existing chooser speech and UX dependencies and real provider qualification boundaries. Removal or disablement of the diagnostic carrier must leave ordinary profiles and delivery unchanged.

## Verification and release consequences

Use the existing normal [workspace checks](../../.github/workflows/check.yml) for code and regression verification once implementation is assigned. Use the [matrix](acceptance-matrix.md) for ordinary package controls and fault observation. Record which rows ran on a release artifact and which are synthetic or test-executable evidence. A missed or unavailable observer row stays open. Do not infer platform or provider qualification from this specification. Any later knowledge update should record the proven verification capability and scope, separately from fixed-original delivery, real Gmail operation and accessibility claims.
