# Implementation Plan · Fresh Windows Setup and first use

**Status** Draft for independent review
**Inputs** [Specification](spec.md), [native contract](contracts/fresh-setup-and-first-use.md), [verification guide](quickstart.md)

## Summary

Introduce two native boundaries around the current release system. Setup exclusively establishes the verified current-user default installation. The installed actual desktop child independently proves fresh app-data admission and effective usage before the framework starts. Keep pending first use separate from release selection.

## Technical context and integration

| Boundary | Existing entry point and intended change |
| --- | --- |
| Setup and installed dispatch | [Windows distribution entry](../../src-tauri/crates/windows-distribution/src/main.rs) owns early stock-mode routing, verified staging and no-replace activation, pending record and exact child handoff. Keep the existing default, staged, upgrade and alternate-root entries. |
| Release selection and worker | [Distribution library](../../src-tauri/crates/windows-distribution/src/lib.rs) owns the strict selector and installed-worker checks. Add the separate native record and guarded readers without changing format-1 or existing status. |
| Actual desktop | [Native entry](../../src-tauri/src/main.rs) must verify and claim the app-data boundary before ordinary startup. Carry that verified root into [framework setup](../../src-tauri/src/lib.rs) and [scheduler startup](../../src-tauri/src/schedule_commands.rs). The worker entry retains its established semantics. |
| First usable UI | Keep [Today and goal entry](../../src/main.ts). Supply a keyboard-usable native result outside Tauri for refusal before a window. No web view or scheduler is used to report the early refusal. |
| Stock package and evidence | Use [Windows packager](../../tools/package-windows.ps1) and normal [installed entry points](../../tests/windows-distribution/installed-journey.ps1). Separate portable controls and ordinary installed evidence in the new product witness. Revalidate actual use before requesting an installed qualification. |

Reuse native current-user path resolution and verified release members. Resolve one coherent current-user parent through each receipt and recheck identity at every effect boundary. Use exclusive publish or a reviewed equivalent with recovery for interruption. Pass a keyed, native, operation-bound continuation through actual child launch. Use a reviewed guarded stable-launcher identity or equivalent native enrollment available independently of mutable pending state. Stage the complete enrolled root, unchanged selector and pending record before no-replace publication. Both entries classify guarded and genuine legacy from positive installation-bound evidence. Use the reopened ordinary native Setup dialog for passive Check and a separate native child refusal before Tauri. Agree the real ordinary-user observation route before code. A partially published or unreadable guarded state is held. Expose a passive native Check from reopened Setup separately from deliberate ordinary Open. Determine how the exact bound root is carried into framework and WebView2 configuration before allowing either initialization. Demonstrate the production guard independently of the observer.

## Constitution check

- One behavior spans Setup, first use and cold continuity. Each durable outcome has an observable control.
- Durable state stays local under the ordinary account. No requirement for elevation, path overrides, real account contents or external operations.
- Keep portable controls, the installed Windows ARM64 observer, actual release data and speech attributable to their exact scope.
- Require exact written approval and a separate implementation dispatch. Require independent acceptance of the combined source, new stock package and ordinary live witness. The existing #40 decision and stock package stay separate.
- Keep feature and test names descriptive, and preserve established readers and actual attribution on a changed revision.

## Deliverables and order

Use [research](research.md) and [record shapes](data-model.md) for written decisions. Confirm the use-time witness and supported refusal path before enabling the product route. Establish native records and both guarded routes before presenting first-use success. Rehearse exact interruptions and compatibility portably, then independently witness the new stock package under an eligible ordinary session. Track dependency, verification and evidence return in [tasks](tasks.md). No additional service or remote state is introduced.
