# Implementation Plan — Follow a company before it has an open vacancy

Integrate the reviewed existing-only reader with the active personal report and writing owners before the [first Follow and cold return](contracts/follow-the-first-company-from-a-saved-goal.md). Preserve the enrollment prefix and original receipts through the exact additive registry variant. Source retrieval is independently testable with controlled pages. No user-visible positive store outcome precedes the complete native write and fresh verification.

**Branch** `approved-followed-companies` · **Date** 2026-12-12 · **Spec** [Feature specification](spec.md)

## Summary

Add a person-operated **Followed companies** shelf to the saved goal workspace. Use bounded native commands for public source review, atomic Follow, local Check and history. Separate the goal's private association and reason from the company's identity and immutable dated observations. Make access, evidence recovery and zero downstream effects observable.

## Technical Context

Reuse the TypeScript desktop renderer, Tauri IPC and Rust native storage conventions. The repository has an app-local goal store, SQLite, HTTPS source parsing and narrow capabilities. The [baseline investigation](research.md) identifies which precedents supply behavior and which boundaries require a dedicated implementation.

Propose a separate additive SQLite store beneath the independently verified committed applicant writing directory on qualified Linux. The original app-owned profile remains the saved-goal and existing legacy data boundary; it is not the private company storage namespace. Use the existing guarded storage and ordinary platform primitives wherever they establish the required custody. The source operation is a finite read of a public exact page. No browser extension, server, background index, model tool, provider credential, new user permission prompt or schema change to existing goal/vacancy/application stores is needed. Use existing Rust, type-checking, renderer test and packaged desktop entry points. Treat a platform or app installation as supported for this slice only after its ordinary native custody and interactive checks pass.

## Constitution Check

| Principle | Design and gate |
| --- | --- |
| I · One verified behavior | The feature, source permissions, tasks and acceptance are written here. Architecture, Product Design and independent QA review this exact candidate before implementation. |
| II · Local ownership | Native ownership and current saved goal proof precede access. Store private reasons locally and keep passive recovery offline. Distinguish committed, positively absent and unresolved outcomes. |
| III · Platform evidence | Check the exact candidate and build. Attribute controlled, compiled capability and ordinary packaged runtime results separately by platform and version. |
| IV · Independent acceptance | Retain both implementation lead reviews and applicable Architecture, Product Design and independent QA verdicts on the assembled change. Recheck material inputs before merge or release. Preserve the existing release authority and destination readback. |
| V · Descriptive names | Name source, commands, fixtures and tests for the company-following responsibility and observable behavior. Keep task numbers in Spec Kit records. |

## Phase 0 — Research

Use the [baseline findings](research.md) to review native goal scope, vacancy evidence, accessible list identity and recoverable local writes. Confirm that the proposed legacy-workspace proof is genuinely available on each intended platform before enabling its first access. Keep the ordinary shelf held when the applicable applicant and current native goal-entry provenance cannot be shown. Separately authorized isolated tests may exercise their own fixture scopes.

## Phase 1 — Design

1. **Establish native scope.** Resolve the actual approved local main window, app-owned physical profile, applicable sole applicant and exact saved-goal entry in native code. Bind changes and late release to that active scope. Do not initialize a store on a passive or held read. Keep multi-applicant enrollment and generation out of this slice until [the dependency](https://github.com/Ejupi-Labs/kareero-harness/issues/59) supplies the accepted native contract.
2. **Review one public observation.** After a deliberate lookup, return an exact, bounded review for the current goal. Validate the public HTTPS destination, each allowed redirect and the actual connection. Attribute exact organization provenance and safely project evidence as text. Bind any channel to the explicit saved invitation. Keep the candidate local and non-durable until Follow. Refuse uncertain attribution and offer a deliberate source correction.
3. **Record and recover Follow.** In an authorized native transaction, resolve identity, uniqueness and the original operation, then atomically save the company, association, initial observation and successful outcome where needed. A competing or repeated Follow returns the existing outcome without rewriting reason or evidence. Offer exact passive Check of uncertain saves with separate Saved, positive absence and held results. Revalidate before any eligible retry. Across process restart, reopen committed associations from the intact scope independently of transient review state.
4. **Read and update a saved record.** Read rows, instructions and historical revisions through the same bounded local native ownership. Check the source only on explicit action. Verify same-company proof and the association's expected observation and Check disposition before admitting a new value. Exercise both admission orders independently. Preserve prior evidence when changed, unchanged, inaccessible or differently attributed. Re-check actual selection at result release and at any commit. Preserve all unrelated records.
5. **Mount a single ordinary shelf.** Put **Followed companies** in the saved-goal workspace and preserve its identity across return from the same Agent session. Use one renderer adapter, real text labels and native association identities. Explicit navigation may move focus to the opened heading. Settlement respects subsequent focus, selection and position.
6. **Verify and recover.** Use counted fixtures and storage effects from the [verification guide](quickstart.md) and [acceptance matrix](acceptance-matrix.md). Separate proof of the actual native connector policy from ordinary packaged behavior if the latter uses transport substitution. Bind package, process, platform and source for ordinary evidence. Exercise legacy/fresh storage, actual journal admission and durable finalization, interrupted transactions and rollback behavior. Prove cold original ownership and hold changed or unproved custody before effect. Require the exact authorized ownership and custody on every enabled platform.

## Project Structure

### Documentation

`spec.md`, `plan.md`, `research.md`, `data-model.md`, `contracts/followed-company.md`, `quickstart.md`, `acceptance-matrix.md`, `tasks.md` and `checklists/`.

### Source code

| Repository path | Implementation intent |
| --- | --- |
| `src-tauri/src/followed_companies.rs` and `src-tauri/src/followed_companies/` | Proposed native command boundary, scope/identity checks, local persistence, evidence projection and focused controls. Use the existing storage and HTML/transport primitives only where their behavior matches the contract. |
| `src-tauri/src/lib.rs`, `src-tauri/src/goals.rs`, `src-tauri/crates/ordinary-store/src/store_file.rs` | Existing native wiring and scope/custody precedents. Preserve existing goal behavior and add a passive exact-goal validation seam if the existing path can initialize or alter a store. |
| `src-tauri/permissions/followed-companies.toml`, `src-tauri/capabilities/main.json` | Proposed narrow local-window grants, with compiled denials for remote, unapproved and wrong-scope callers. Preserve unrelated grants. |
| `src/followed-companies.ts`, `src/native-followed-companies.ts`, `src/main.ts` | Proposed shared shelf and typed adapter in the actual saved goal route. Keep the established Agent return and vacancy mounts. |
| `src/followed-companies.test.ts`, `src-tauri/src/followed_companies/tests.rs` | Proposed renderer, native and controlled-source cases. Assert stable association identity, exact scope and effects, including no passive transport. |

## Design Recheck

The proposal preserves the existing app shape and separates the write transaction from source transport. Existing goal, posting, application and permissions behavior retains its original routes. Native qualification of real workspace ownership remains an implementation proof gate, with no recognition based on renderer state, name, legacy bytes or OS account alone. The written package has independent review gates before code and candidate evidence gates before merge or release. See the [native contract](contracts/followed-company.md) and [implementation tasks](tasks.md).

## Native foundation implementation boundary

- **T002 and T003A — existing-only owner and reader.** Extend the first-settled enrollment verifier with a narrow, purpose-specific company reader visitor. Use the same selection and original navigation/goal fences as their existing owners, while separately lending the independently joined writing-directory descriptor and physical witnesses only to the company operation. Reuse the production Direct feature entry and return. Register only one passive shelf command for this increment, deny the rest, and invoke it under the actual current child in the mounted Direct route. First T002 proves the owner and returns current-store unavailable; T003A uses the exact original qualified store through the prepared-pair reader according to the [canonical reader contract](contracts/company-shelf-reader.md). Verify a real warm and cold first applicant and ordinary unavailable result when no durable company-store proof is present. Use separately attributable controlled physically original fixtures to exercise positive, empty, cross-goal and failed store states on the production reader. Neither that fixture nor an ordinary held shelf establishes ordinary saving, or ordinary positive data/empty behavior. Do not mount new source or Follow controls, provision a store, change accepted renderer wording or alter other readers as part of this increment.
- **T003B — independently anchored lifecycle and deliberate provisioning.** Specify, review and implement the separately versioned feature extension of the native enrollment account control and registry described in the [contract](contracts/followed-company.md#native-linux-ownership-and-store-foundation). Verify migration and initial state for both original version-two and newly confirmed first applicants without re-enrollment, and require explicit independently authorized first Follow before provisioning. Develop a company-specific exclusive write guard and actual prepared SQLite pair transaction controls, with no ordinary Follow grant until those tests pass. An incomplete or damaged migration cannot fall through as new. Preserve the existing version-two settlement and preparation prefix, original enrollment records and public/legacy readers. Explicitly qualify the compatibility and recovery of the new variant before any production writer is enabled.
- **T004–T008 — first usable ordinary delivery.** Join the qualified production source review and exact Follow receipt to the native foundation and the previously approved user journey. Reuse existing mounted Direct/Back behavior. Only this integration enables ordinary source lookup, Follow, local Check and cold reopening. A positively qualified unextended owner can deliberately enter the first review from a separately approved neutral state without claiming empty; damage/incomplete proof stays held. Continue to hold source revisions and source Check races until T009–T012 are separately qualified.

The native lifecycle/readiness interfaces are shared by existing and brand-new first applicants. Ensure T003A admits the later migration owner rather than creating a separate fixture-only route or a second profile identity. Independently review each schema-version transition, original prefix proof, compiled permissions, zero-create controls, rollback and old/new executable compatibility on its exact code/build. Integration acceptance binds T003A, T003B and later grants together and cannot be inherited from public-opening work.

## Preserve the prepared close on damaged company rows

The company projection can fail after reading a valid prefix of an otherwise damaged shelf. Returning this refusal as an adapter error exits the callback path before the shared reader's explicit close checks. In the Ready branch of PendingCompanyRead retain the domain result inside the callback's success value until the existing adapter has finished. Revalidate the held pair before using the inner result. Keep the existing mapping to unavailable and the final current-owner decision. Limit the change to this consumer and test-only observation, without changing ordinary logging, the shared private SQLite adapter or its other borrowers.

## Present one owned company answer

Use the existing saved-goal child, route lifetime, parent return and one passive request. Keep the visible goal and the result independently addressable. On a prompt response establish the complete description before a single focused arrival. Keep text in the document available for later navigation. Avoid simultaneous live and focus announcements of the same final answer. Preserve a genuinely pending state and a usable keyboard path before a delayed response. Prefer the existing workspace focus and reading-position primitives. Keep the preparation local to this view.

Tie any deferred presentation to the original activation, route and current reading position. A later interaction, loss of focus, hidden document, disposed parent, back navigation or superseding view ends the automatic handoff. Completing the text in a still-mounted view must not reclaim a moved focus or scroll, remove a later selection or replace Back. A destroyed view must receive no further presentation. Keep pending input and navigation safe during overlapping keyboard, pointer and shortcut actions.

Give the visible status a distinct text hierarchy below the associated goal, with a clear gap before the action. Reuse shared type, spacing, focus and color choices. Preserve the existing strings, feature eligibility, native command and permission boundaries. Retain the ordinary hold for unqualified, malformed or unsupported states.

## Compare the outgoing and incoming focus order

A prior desktop upgrade recovered the same heading and description in every visit. During the eighth, the reader recovered its caret silently when the original focused opener was removed, then deduplicated the actual new focus. Retain the focused node through the owned transfer in this route only. Keep the heading independent of the temporary wrapper and all native entry, response validation, unavailable states and data handling unchanged.

Reject the experiment if the control looks operable, speaks twice, shifts a later choice, leaves the earlier page usable or loses any pending navigation or unowned selection. Compare the former and current real event order alongside the sound and visible result. Changes to other routes require their own evidence.

## Check the press before the click

During a delayed owned reply, ordinary pointer focus can change before release. Collapsing the original opener at that instant can move Back by more than its height. Keep the geometry of this visit stable for the real gesture. A normal completed keyboard arrival must keep its single outcome and clean final view. No native scope, call or permission change.

## Preserve the visible group after Back release

In the controlled compact doubled case, Back remained stable through the held reply and no activation followed the outside release. Cleanup reduced document height, the viewport scroll position fell from 693 to 565, and the status top moved from about 21 pixels to −27 pixels. The first terminal line was visibly clipped even though the status and complete Back outline fit. The observed geometry and current marker retirement identify the local cleanup boundary for the correction. Keep the existing press and real-selection protections.

Limit the refinement to this shelf's release cleanup. Account for the browser's actual scroll clamp after retiring the temporary layout and require the complete previously visible status and Back outline to remain visible when the current pair fits. A minimum bounded adjustment may be made only while the same Back has passive focus and the eligible release remains current. Preserve native control dispatch, single live publication, later reading, deliberate scroll and selection, ordinary navigation, and the existing native authority and command.

## Preserve the selected shelf and the Back position

In [the arrival handler](../../src/followed-companies-arrival.ts), choose a publication boundary outside the selected material and after the existing Back group. Keep the original connected range, dispatch guards and disposal logic. In [the shared styles](../../src/styles.css), use the existing workspace alignment rules for an answer that must follow the entire shell. Scope the change to this displaced state. No storage, command, focus or wording changes.

## Show the remaining mouse focus on Back

Use the existing shelf and action identifiers in [the workspace stylesheet](../../src/styles.css). Scope the outline to the actual focused button. Match the current theme and the forced colors override without broadening the global keyboard selector. Reuse the existing clearance calculation. Leave the arrival handler, selection and navigation logic unchanged.

Start with a failing pointer comparison. In the previous controlled reader, the original Back node retained focus while its computed outline style was none. Compare the current renderer before and after the change, including the keyboard path and an actual departure from Back. Check the [four edges in the rendered window](quickstart.md#see-where-mouse-focus-remains). Visual evidence, installed storage and spoken feedback each need separate verification.

## Retry a Follow that could not start

For [exact recovery](contracts/retry-the-original-follow-after-a-local-check.md), separate the short in-memory claim in `saved_goal_entries/feature/company_follow.rs` from the existing exclusive writer. Preserve the owner recheck on failure. Extend the passive release in `company_shelf/check.rs` and first-review checks in `company_shelf.rs`. Share the request, identity and winner tests in `company_shelf/follow.rs` with a retry that can only insert a new association. The ordinary save can also record a duplicate, so calling it unconditionally would misattribute a later winner.

Keep the existing Direct command split in `company_records/commands.rs`. Decode the new answer only for the live local Check. Mount Retry in the same form after native and wire controls. Preserve the stock account, receipt, accessibility and installed gates.

## Open the page shown in the saved observation

Follow [Open the saved official website](contracts/open-the-saved-official-website.md). Reuse the current detail selection and local Ready read in the existing Linux Direct child. Resolve the saved page natively and use the vacancy opener's browser handoff. Keep the claim mutually exclusive with Check for this selection. No work on the page requires an external fetch by Kareero. Separate the two narrow permissions and provide retirement whenever a detail can authorize either action. Release each only after the relevant command, concurrency, mounted and independent checks. Use an isolated default browser receiver in installed verification.

## Recheck the official page on the selected Direct detail

[Check the saved official source](contracts/check-the-saved-official-source.md) is the next Direct increment. Reuse original Ready custody, reviewed publisher proof and the bounded connector. Implement and qualify the existing-only writer separately from the child-local detail authorization and appearance. Verify late writers and equal dispositions in isolated processes before relying on physical denial witnesses. Keep the existing schema, stock foreground entry and passive actions. Do not grant the new source action before independent review.
