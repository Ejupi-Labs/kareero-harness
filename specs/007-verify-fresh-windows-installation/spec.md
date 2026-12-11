# Feature Specification · Fresh Windows Setup and first use

**Status** Draft for independent review
**Scope** Ordinary-user Windows ARM64 fresh installation at the current user's default location
**Issue** [Verify fresh Windows Setup and first use](https://github.com/Ejupi-Labs/kareero-harness/issues/52)

## User scenarios and testing

### User story 1 · Install a fresh copy under my account (P1)

From the extracted stock package, I choose the explicit fresh-install action. Setup verifies the package and establishes the default installation for my Windows account. I can distinguish **Kareero is ready to open** from a refusal or an interrupted installation.

**Independent test.** Exercise the ordinary stock entry under a non-elevated user, with an absent default destination and a staged marker pointing elsewhere. Observe native identity before admission, through first activation and at readback. The marker has no effect on this action. The verified release is selected once, positively enrolled first use is pending, and the application-data leaf is still absent. Repeat with an occupied root, an indirection or competing creation. Keep each foreign destination and existing profile unchanged.

1. With an absent leaf and confirmed current-user Programs parent, the exact Setup obtains and publishes one fresh installation without replacement and records first use pending. A missing Programs parent can be established and verified under that account.
2. With a present, replaced, indirect, inaccessible or unproved destination, the fresh action stops with a specific result. Known prior profile data withholds fresh readiness and offers the separate existing ordinary route. A deliberate rerun can continue the same positively attributed operation after an interrupted commit. Any unresolved ownership or committed outcome remains held.

### User story 2 · Open my new installation and keep my first goal (P1)

I use the normal installed launcher. First use sets up the default application data for my account. I reach **Today**, create a synthetic goal, close normally and reopen the same saved goal from the same installation.

**Independent test.** Observe the originating Setup operation, selected release and actual desktop child. Confirm that the child exclusively claims the absent app-data leaf before the framework starts and that the application and WebView2 use the bound root. Separate Setup, launcher spawn, effective fresh data use, first usable window, close and cold readback. Check that the normal launcher supports the same ordinary open after first use completes.

1. A valid exact continuation and native fresh claim allow the earliest scheduler, profile, application store and WebView2 initialization only with the verified root. Reopen preserves the saved goal and its original profile.
2. Competing startup, changed release or root, existing data, unavailable proof or a missing or forged continuation produces a usable pre-window result. The guarded fresh operation neither changes unrelated data nor falls through to established launch. If positively owned initialization was interrupted, recovery follows the exact stage and preserves its data.

### User story 3 · Understand a refusal and keep established behavior (P2)

If Setup or first use cannot proceed, I can read and dismiss a result with the keyboard and take a safe ordinary next action. My existing installation, CLI workflows and profile remain usable through their established routes.

**Independent test.** Use keyboard **Check Setup or first use** in the verified current package’s native Setup after the originating process exits, including when an older installed Setup remains. Observe the persistent refusal or exact readback before any web view without starting work. Use separate deliberate **Open Kareero** from verified ready to invoke one ordinary no-argument launcher. Verify keyboard focus and status independently from speech. Exercise an established installation, an existing or CLI-created profile, alternate root, repeat installation, update and program-only rollback using the [existing installation procedure](../../tools/windows-installation.txt).

## Functional requirements

- **FR-001 · Default-only entry.** A distinct stock Setup action decides its fresh route before any staged marker lookup. It accepts no destination override. Resolve the real ordinary user's native LocalAppData and exact non-reparse Programs parent. The existing Setup paths keep their documented behavior.
- **FR-002 · Bound Setup acquisition.** Validate the exact stock Setup, manifest and payload. Exclusively establish and use the fresh default Programs/Kareero leaf through activation. Where required, establish and prove the absent parent first. Use a same-volume no-replace publication or equivalent exclusive creation and guarded use. Never adopt a present or ambiguous leaf.
- **FR-003 · Durable enrollment and Setup result.** Retain exact operation, verified release and positively owned progress. Establish verifiable guarded installation identity available to both native entries before the unchanged format-1 selector becomes selectable. Publish a coherent enrolled root and separate pending receipt without replacement. Hold missing, unreadable or substituted enrollment and unavailable pending evidence without legacy fallback, including at the actual new child when reached outside the guard. Require positive installation-bound proof for genuine legacy or a deliberate new ordinary installation. Known existing profile data withholds fresh ready. Setup has zero app-data creation or spawn effects. After interruption, read back exact state before deliberate continuation of attributed work.
- **FR-004 · Actual child and use-time claim.** The normal no-argument installed launcher validates the selected release and hands the actual desktop child a narrow, keyed native continuation bound to the same account, root, release and operation. The child exclusively claims its native default application-data leaf before Tauri, scheduler, user/profile stores or WebView2. Require independent proof that the same root is effective through use, including actual WebView2 profile storage.
- **FR-005 · First-use recovery and compatibility.** Distinguish pending, exclusive claim, positively owned partial initialization, durable completion and unresolved states. After verified prior exit and safe release, a deliberate ordinary Open may give a new exact child authority to continue the same bound operation, release and data leaf without another claim. Missing proof stays held, including competing initialization before claim. Preserve existing legacy selector, older stable launcher with new payload, CLI, worker and alternate paths, and established upgrade, status, repeat install and program-only rollback with the exact original profile. Legacy classification requires positive installation-bound proof. The guarded current writer holds pending or partial operations. Frozen older writers can create conflicting selectors, which guarded opening must hold. Support deliberate restoration only for an intact verified retained release, exact root and proved preserved operation and profile.
- **FR-006 · Usable native results.** Expose path-free, keyboard-discoverable **Check Setup or first use** from reopened native Setup before the web view, with exact passive readback after exit. Check has zero write, cleanup, continuation or spawn effects. Show an independently attributable focusable result at Setup refusal, guarded launcher refusal before spawn and child refusal before Tauri. Give each a keyboard dismissal. Show reached stage, measured reason and safe next action. A separate deliberate Open from verified ready invokes the exact normal launcher once. Keep native refusal and dismissal available, deliberate same-entry continuation under proved ownership and a support reference on unresolved proof.
- **FR-007 · Exact evidence.** Qualify a new exact stock package on ordinary Windows ARM64 with an independent use-time witness. Bind source and combined tree, archive and Setup before invocation, manifest and actual executable through use, launcher and child account/session, native parent, leaf and effective WebView2 configuration before startup and first actual storage uses, durable outcome and normal close. Keep the existing ordinary launch observer and its fixed package in their own evidence scope.

## Success criteria

- **SC-001** Prove one positive exclusive fresh Program installation and a separate pending first use with absent app data. Verify zero disputed-root effects for competing, present, redirected, inaccessible and interrupted controls, except positively attributed work committed before a measured interruption.
- **SC-002** Prove the exact ordinary child and supported app-data and WebView2 configuration before startup effects. Independently observe actual startup storage use by the bound process family as it occurs, then durable completion, Today, one synthetic saved goal and cold return with normal close. Held first-use controls produce zero unapproved scheduler, store, profile or web-view effects.
- **SC-003** Verify path-free keyboard recovery and preserve established, old-launcher, CLI, update and rollback behavior with exact package, selector and profile comparisons. Attribute programmatic feedback and spoken feedback to their observed tiers.
- **SC-004** Independent portable and ordinary installed evidence agree on both authorities and exact artifacts. A path string, launcher exit, portable double, or package integrity alone earns no installed first-use result.

## Assumptions and boundaries

Use the extracted package on supported Windows ARM64 under the existing ordinary-user permission model. A new approved stock build and a compatible independent observation method are prerequisites to qualification. The existing [Windows ARM64 release carrier](../release-qualification-guide/windows-arm64-package-carrier.md) and [ordinary launch issue](https://github.com/Ejupi-Labs/kareero-harness/issues/40) stay distinct. This feature changes no provider, account or browser pairing authority.
