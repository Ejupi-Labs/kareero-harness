# Check the last writing change from Settings or the open letter

This is the application boundary for [reopening the original direction](writing-preference-reopen.md). Use one instrumented application caller with a separately initialized synthetic applicant. Keep ordinary registration and released permissions unavailable until installed acceptance. Use the isolated candidate below to verify the real entry before promotion.

## What the applicant sees

After a lost reply, leave the editor and reopen it from either entry. A saved direction is still current. Show **Check last change** beside the current or withdrawn state when a settled or conflicting operation can be checked. The action reads the recorded request. A confirmed answer identifies the change the person checked, even if a different direction has since become current. A conflict lets them compare their wording to the latest direction before a new decision. Never offer a second Save in place of a check.

If only the first intent survived, show **Change unconfirmed** and **Check this change** even when no current direction exists. Do not initialize a new preference, make the pending text effective, or let a second submission take its place. Check again, close or reopen without another write. A disputed history must not look like the first visit.

The active applicant, exact wording including line breaks, selected languages, source and previous versions stay available within the same visit. **Add a writing preference** after withdrawal starts a new direction against the withdrawn version. Previous letters and previous versions remain as recorded. Leaving restores the original Settings action or the original letter language, document choice, fact selection and review. A person already reading elsewhere keeps their position. No letter is generated or sent.

## One writing command

The application caller passes one strict version 1 input to `manage_writing_preference`. Each call carries a fresh correlation ID, independent of the operation ID used to settle a change. The target is a tagged action with only the fields needed for that action. Reject unexpected fields, wrong versions, invalid or nil IDs and malformed or unsupported text, references and language lists before opening storage. The native caller checks the main window and obtains the two application roots and current document from the existing owner. The renderer cannot supply identity, location, a receipt or a new enrollment. A recognized request receives a matching version, correlation ID and action. Check the returned document, attempt and visit wherever applicable. An unrecognized or mismatched answer grants no access or success.

| Action | Required input in addition to the request identity | Observable effect |
| --- | --- | --- |
| `document` | None | Read the existing native document identity. No store access. |
| `open` | Document and fresh attempt identity | Acquire the current applicant, issue an opaque visit only after release checks and return the applicant label and one snapshot. |
| `current` | Document and visit | Read the same applicant’s current snapshot. |
| `source` | Document, visit and exact revision reference | Return only that revision with its own wording, scope, state and date. |
| `commit` | Document, visit and exact reviewed change | Submit once against the original base. Resolve an exact replay passively. |
| `check` | Document, visit and exact original change | Look up that intent, distinguish conflict and pending, or return the original receipt together with the current snapshot. |
| `retire_attempt` | Document and attempt | Cancel a pending or admitted opening. Revoke a late success for that attempt. Never revoke a newer visit. |
| `retire_visit` | Document and visit | End only that pane’s authority. Ignore a repeated or older retirement. |

The operation ID is stable across a lost response and any subsequent Check. A request ID identifies just one exchange. A revision reference is an opaque string that unambiguously encodes the exact native direction UUID and positive revision without converting a 64-bit revision into a JavaScript number. Resolve it against this applicant’s immutable history. The only language lists are `["it"]`, `["fr-CH"]` and `["it", "fr-CH"]`. Preserve the native instant in UTC. Never synthesize a receipt from the current revision or a renderer clock.

Use the existing view contract for current, previous, pending, source and outcome fields. Add a nullable recent change for discovery. A native snapshot must explicitly represent each field. At most one of pending and recent change can be present. Neither is the effective direction. The adapter rejects malformed or contradictory results without replacing a known exact pending request. A failed reply to an issued mutation does not imply failure of its durable effect. A new review must not be inferred from a missing response.

At genesis create has no base. A revision targets the exact confirmed base. When the editor starts from an exact withdrawn base, its new wording maps to a native Save with the withdrawn base and a new identity, including after conflict comparison. A withdrawal validates the exact predecessor text and languages. Reconstruct the withdrawal with its own operation, direction, revision, state and date and the predecessor’s wording and languages. Match each historical receipt against its own immutable predecessor before returning it.

## Admission and retirement

Use the existing protected use and release functions for a fresh single operation under each pane visit. Compare the original enrollment and active selection again on every call and before delivery. A second applicant with the same label, reselection of the original applicant, or a replaced document cannot receive the old result. A newer opening supersedes the older one. Start a synchronously cancellable attempt before waiting for a document or Open. A delayed request, a delayed response, an earlier retirement and a second open must not resurrect stale access. Never retain a filesystem lock while the person reads or chooses. Keep slow work off the UI thread.

If retirement wins the admission race, the operation must not touch storage. If an admitted change has already reached its effect, complete required cleanup while withholding the response. A fresh eligible visit discovers the actual result through the existing history. Treat unknown, withdrawn or unsupported authority as unavailable. Do not fall back to another profile. Test calls must exercise the same typed parser, owner and response mapping destined for the application.

## Evidence before ordinary access

1. Reproduce the missing command and discovery path. Verify the strict request and reply shapes with matching examples in Rust and TypeScript. Include unknown fields, wrong owner, swapped IDs, noncanonical revision strings, a changed operation, misleading withdrawal content and a same-label replacement. Verify rejection without a store effect.
2. With isolated native accounts prove genesis, interrupted first Save, lost settled reply, comparison, withdrawal, Add, historical Check and source. Compare storage before and after repeated passive calls. Exercise the two release orders and exact routing of a delayed outcome. Check unsupported ownership and both shared and exclusive operation modes.
3. Exercise the shared adapter from both existing parents with a strict injected receiver, including responses emitted by the actual Rust boundary. Repeat the delayed and interrupted cases. Inspect one announcement, checks after reopen, focus and later reading. Verify that CV-only preparation, ordinary startup, release manifests and permission lists stay unchanged.
4. Review the combined boundary independently. Actual command registration, availability for newly enrolled and existing applicants, installed restart, language effects and authored examples retain their own acceptance.

## Open a writing direction in the ordinary application

The preceding synthetic command checks remain prerequisites for promotion. In a separate unmerged installation candidate, connect this exact protocol to the current applicant. The following rules govern that candidate and later ordinary availability.

- Before confirming a new named applicant show the empty-storage disclosure in the [enrollment contract](../../enroll-applicant-profile/contracts/applicant-enrollment.md#prepare-one-empty-writing-store-for-the-newly-confirmed-person). Issue no permission to the renderer. The native owner may record one fresh completion during this specific confirmation. After success, require the same restart-verified settlement receipt, completed original preparation, first selection and uninterrupted account authority. Consume that permit once during a fresh exclusive hold. An unconfirmed initialization never triggers a replacement attempt from an ordinary caller. A confirmed enrollment survives a separate writing failure.
- Preserve the original storage and history rules, directory witnesses, exact missing-name monitoring and active-person validation through publication and reply. A disputed owner, missing pair, substituted root, rollback or inconsistent history is unavailable. The absence of a witness does not authorize an empty state. A proven intact store may be read even after loss of the original response.
- Register only **manage_writing_preference** for the bundled Linux main window. Scope a dedicated permission to this operation and test the actual capability. Refuse remote content, other windows, unsupported builds and missing live applicant state. Keep the current versioned request and response allowlist. No writing IPC may create a store, select an applicant, supply a path, create a job, change a career fact, publish a letter or contact a model.
- Bind one shared adapter at startup. Each pane opens a fresh attempt. Retire that attempt synchronously on navigation or replacement and retire any late issued visit. Keep account checks and durable effects on the native worker. Return confirmation only to the same current visit and applicant. A lost result can be checked under a fresh authorized visit using the exact original operation. A pending operation prevents another mutation.
- In Settings and the existing Campaign letter, return to the original opener without losing the underlying document, language, proposal, scroll or selection. Respect later edits and reading position. Keep a safe path to Career profile when enrollment is unavailable. Do not replace an unfinished letter or use a profile change as an implicit retry.

## Set up missing storage

`set_up` carries `document` and `attempt`, the same correlation as `open`, and takes write custody. It is the only command that can create storage, under the rules of the [setup section](../spec.md#set-up-writing-storage-for-a-confirmed-applicant). Success returns the `available` fields of `open`. `refused` means existing storage was found and left unchanged. `unavailable` means setup was not confirmed and the same action may be repeated.

`open` adds three answers that release no visit and change nothing: `not_set_up` when setup can create the store, `interrupted` when a stopped save can be finished, and `refused` when the storage cannot be used. None carries applicant data.

## Finish a stopped save

`finish_save` carries `document` and `attempt`, the same correlation as `open`, and takes write custody. It follows the rules of the [finishing section](../spec.md#finish-a-save-that-stopped) and accepts no change or wording. Success returns the `available` fields of `open`. `refused` means the storage cannot be used and was left unchanged. `unavailable` means finishing was not confirmed and the same action may be repeated. A save that never stopped opens unchanged.
