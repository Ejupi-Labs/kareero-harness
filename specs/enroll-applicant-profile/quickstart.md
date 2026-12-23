# Verify local applicant enrollment

Use the reviewed exact candidate and synthetic profiles in disposable workspaces. Record the source, platform, desktop and companion identities, ordinary effective principal proof and held filesystem behavior privately. Expose opaque aliases and minimum outcome, count and digest evidence in the shared report.

## First delivery on ordinary Linux

1. Open a synthetic saved item through its existing route and record its version and bytes. Open **Career profile**, choose **Set up writing for this workspace**, enter a display name and review. Check zero enrollment writes. At the supported narrow size, use Tab to focus **Confirm this applicant** and inspect the programmatic applicant and workspace descriptions. In a separate attempt leave before admission and compare zero effects.
2. On eligible Confirm, verify the original physical control and registry pair, newly isolated empty writing child, single binding, single selection transition and original receipt against independent evidence. For an interrupted or lost response, use **Check enrollment** on the exact attributable live request. Compare the receipt and generations and show no additional file or selection effects. Exercise Back during submission and warm recovery from Career profile with the original owner. Observe held status and later focus independently.
3. Exit the original process normally. Reopen the ordinary desktop without returning-owner proof and observe **This workspace’s applicant could not be verified**. Use **Continue without writing preferences** and reopen the saved item, confirming its original version and bytes. Use the [first-delivery acceptance cases](acceptance-matrix.md#first-delivery--named-confirmation-and-warm-recovery) for separate fault, eligibility and permission comparisons.

## Linux amendment · Reopen by keyboard

1. Use the exact stock installed candidate in a fresh supported ordinary Linux account workspace. Start with a synthetic saved goal, confirmed facts, Provided document and saved review or History with recorded versions and bytes. Independently inventory the enrollment/account-control paths and proof before consent. Launch and Review must leave enrollment unchanged.
2. In Career profile use **Set up writing for this workspace** and deliberately Confirm the one named applicant. Independently compare the original named intent, verified main and journal, control and writing child witnesses, one binding, one active selection, one original receipt, both original generations and the completed settlement evidence. Retain the verified post-Confirm state as the baseline for passive activity.
3. Close normally, verify exit and observe a distinct fresh process of the same installed build via the normal launcher. At 600 × 480 and independently at 960 × 700, enter Career profile. **Check a previous enrollment** is neutral. Deliberately enter it and inspect only the native recognition cues needed to identify the original. Focus **Check enrollment** via the keyboard, check its cue associations and full outline, then invoke it. Observe **Enrollment confirmed. This applicant is still selected.** with the exact original profile and workspace cues. Repeat Check and Back. Confirm focus returns to the connected invoker or Career profile heading. Reopen original saved materials through their existing routes.
4. Compare the disposable store independently before launch, after eligibility and entry, after Check, after repeat/Back and after reopening materials. Compare the complete relevant file and directory inventory, bytes and versions, native physical originals, exact original receipt, enrollment and selection generations, all enrollment row and sidecar counts, and material identities and bytes. Require zero enrollment effects for both held and successful Checks. Use a read-only independent observation or a disposable comparison copy if diagnostic recovery is needed. The product never repairs or changes its originals through Check.
5. In a separate controlled run, withhold the genuine successful reply only after verified close, complete durable publication and exact readback. Observe fresh process recovery of the original before any repeated Confirm and compare zero new effects. Separately test each earlier cut, a verified warm result with unavailable restart proof, and a genuinely delayed reply after departure or a later deliberate interaction. Exercise the exact recorded order of withdrawal and every new publication effect.
6. Use the [Linux return comparisons](acceptance-matrix.md#linux-amendment--passive-return-of-the-exact-first-applicant) for each predecessor and refusal, interrupted publication, physical loss and restoration, unsupported evidence and a same-display controlled sibling. An unproved cold entry remains held. If proof is lost after entry the owning view clears stale cues and offers **Continue without writing preferences**. In the controlled later-selection case verify **Enrollment confirmed. Your current applicant has not changed.** while B is active or after a newer A selection. Compare the exact historical receipt and zero selection change. An identical request through B's own scope reveals no A detail.

## Commands and gates for the Linux amendment

Before source changes, run the installed [Spec Kit](../../.specify/integration.json) check from the Harness repository root with the existing feature selected. Resolve `spec-template`, `plan-template`, `tasks-template` and `checklist-template` with `.specify/scripts/powershell/resolve-template.ps1`. Review the amended English requirements, plan, tasks, checklist and coverage against the constitution and issue. Obtain Architecture, Product Design and independent QA approval of the exact written revision and explicit approval to start implementation.

```bash
SPECIFY_FEATURE_DIRECTORY=specs/enroll-applicant-profile SPECIFY_FEATURE_NO_PERSIST=1 \
  pwsh -NoProfile -File .specify/scripts/powershell/check-prerequisites.ps1 \
  -Json -RequireSpec -RequireTasks -IncludeTasks
git diff --check
```

For the implemented candidate, use the toolchain and dependencies in the [repository instructions](../../README.md#run-from-source). Run focused native and renderer checks and the repository baseline.

```bash
npm ci
npm test -- src/career-profile.test.ts src/native-applicant-review.test.ts
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero applicant_enrollment
cargo test --manifest-path src-tauri/crates/private-sqlite/Cargo.toml --locked prepared_pair
npm run check
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path src-tauri/Cargo.toml --workspace --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked
```

Ordinary account-native cases using the existing fixture require fresh synthetic XDG roots under the real ordinary user's home and the explicit fixture marker. Run each exact case in its own fixture. This example runs the existing regression for loss of the live owner from the unchanged first-delivery behavior. Record the exact new return and cut case names from the implementation and execute them with their required fixtures in addition to this regression.

```bash
applicant_case="$(mktemp -d "$HOME/kareero-account-review-XXXXXX")"
install -d -m 700 "$applicant_case/data" "$applicant_case/config" \
  "$applicant_case/data/com.ejupilabs.kareero"
printf '%s' 'synthetic existing saved item' > "$applicant_case/data/com.ejupilabs.kareero/old-saved-item"
touch "$applicant_case/owned-test-case"
KAREERO_ACCOUNT_REVIEW_CASE="$applicant_case" \
  XDG_DATA_HOME="$applicant_case/data" XDG_CONFIG_HOME="$applicant_case/config" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero \
  applicant_enrollment_review::owner::consent::tests::named_first_use_replays_the_owned_receipt_after_back_and_holds_a_fresh_owner \
  -- --exact --test-threads=1
```

For the stock installed run, build the tracked Linux package from the clean pinned candidate. Record the packager's revision and archive SHA-256, installed paths and revision, executable identity and observed process identities. Install from the verified archive in the disposable account and start it through the ordinary **Kareero** desktop entry. Follow the [distribution installer instructions](../../tools/distribution/linux-install.txt), including `./linux_install.py install` and `kareero-distribution status` in the user's local bin directory.

```bash
kareero_package_output="$(mktemp -d)"
python3 tools/distribution/package_unix.py --product . --output "$kareero_package_output"
```

Keep stock, controlled native and instrumented installed results independently attributable. A test skipped for unavailable filesystem or fixture, or a zero-match test filter, supplies no positive evidence. The exact combined candidate needs both implementation-lead reviews, independent Architecture, Product Design and QA acceptance, and the applicable repository checks before advancement. Keep wider platform, selection, consumer and release claims gated by their own evidence.

## Ordinary keyboard flow

1. Start from the regular desktop under ordinary permissions. For a legacy positive, open the exact existing saved item first, freeze the original goal and saved review or History operation, confirmed fact revisions, Provided document version and digest, actual saved bytes and protected store counts. Confirm no enrollment write or preference disclosure.
2. In **Career profile**, or from the first **Writing preferences** action that needs the binding, activate **Set up writing for this workspace**. The named heading receives focus. Read the native applicant, recognizable workspace or creation cue and **Writing preferences for this applicant in this workspace** before Tab reaches **Confirm this applicant**. Verify association of the cue with the focused action, its complete outline, accessible labels and status at the supported narrow viewport.
3. Use **Continue without writing preferences** once and confirm it returns to the originating route with zero enrollment changes and normal access to saved materials. Enter again to review a verified new separate scope. Confirm once and observe one verified enrollment for A and one original result. Focus and live status identify pending and confirmed outcomes beside the action. Back before approval makes zero writes. In a separate lost-reply case, use Back after native admission and **Check enrollment** through the later owning view. Observe the same committed result without repeat writes or a focus change in a later view.
4. Close normally and observe the original process exit. Reopen through the regular desktop entry and read the same active applicant, root and generation. Repeat the original successful request after its own selection advance and compare the identical original receipt. Use passive Check without another confirmation.
5. With A active, use **Add another applicant** by keyboard. Enter the same display name for B and observe a distinct native workspace or creation cue, displayed A context and the effect that confirmation creates and selects separate B. Pair **Keep current applicant** or Back and a separate ambiguous case with zero enrollment/selection/writing changes. Ambiguity shows **This workspace’s applicant could not be verified** and withholds confirmation. On the eligible path observe the actual focused **Confirm this applicant** with B's native applicant and workspace cues programmatically associated to it at the supported narrow viewport, then confirm exactly one B. Normally close and cold-reopen B on the same workspace and observed ordinary principal. Choose A by its distinct native cue and review its scope. On actual focused **Use this applicant**, independently verify the programmatic association with A's applicant and workspace cues at the same viewport, then deliberately return. Check both separate storage identities and only the corresponding writing marker using byte-identical saved inputs. Confirming an already-current choice leaves selection generation unchanged.
6. Reopen the legacy saved item again. Compare the original goal/operation, version and actual bytes. No file or fact reassignment, extra applicant creation or preference write belongs to these reads.

## Delayed operations and original receipt recovery

- Hold one native A read immediately before disclosure. Switch to B, move focus deliberately and release the old reply. Separately repeat after A → B → A with its new selection generation and a later focus target. Record both withheld disclosures, zero stale protected effects and kept context. A mounted focus control is separate from the native disclosure observation.
- In a distinct mounted or ordinary bridge control, positively complete the native A read while A is active and retain that exact successful writing payload before delivery to the view. Deliver it once with B active and separately after deliberately returning to A with a new selection generation. Check zero stale visible or programmatic writing, no focus takeover and unchanged later scope and protected state in each case.
- With a separate protected A mutation paused at actual native commit, let B win and release while B is active. Repeat with a deliberate return to A before release. Independently exercise the shared admission fence using a synthetic preparation operation. In both switch orders observe positive zero stale writes/admissions. In the converse order let A commit first, withhold its reply and then select B. After later deliberate return to A, Check recovers the one exact A effect and receipt without another write or generation advance.
- Withhold the reply to an actual A selection, use Back and deliberately select B. Start in the ordinary **Career profile** with B active and no A recovery view open. Use the keyboard to reach **Check a previous enrollment**. Independently prove the native path retrieves the retained owning relation created at A's original admitted operation before offering **Check enrollment**. Use that exact A-owned action while B remains selected. In a separate B-scoped Check submit the identical A reference. Observe only the bounded original A receipt on the first path and no A detail on the second, with both preserving selection, generations, writing and later focus. Also Check after the winner's own selection advanced and after deliberately returning to A. Try substituted root/registry, then restore genuine custody and recover the same original receipt.

## Recovery and native controls

Use the [acceptance matrix](acceptance-matrix.md) for proof kept fixed, fault injection, expected effects and coverage. Cold-open a truly never-enrolled readable legacy workspace and a separately known prior enrollment whose registry, receipts and writing leaves were all withheld. Preserve the old material bytes in both. Both indistinguishable old scopes stay held. Create a distinct empty identity only through authorized exclusive native allocation with no inherited writing. If namespace creation is separate from registry settlement, interrupt after creation and take cold read-only proof of the already recorded provisional intent, once with retained physical custody and once before that custody was recorded. Keep a competing request and stale scope unable to adopt the pending namespace. A read-only Check creates and deletes nothing.

Use separate synthetic cases for a proved principal mismatch, substituted workspace, writing root or registry, stale enrollment or selected context, and unavailable identity. For substitution at open, restore the original before the outer check and establish the actual opened connection or verified exclusion. For the distinct after-open write case, first prove the genuine main file opened. Then try replacing the applicable storage path, and separately the actual transaction sidecar if used, before consequential use. Restore the original before the outer recheck. Independently compare both physical objects' transaction files and authoritative commits at this boundary. Record proved exclusion or refusal before the first protected effect. Preserve both original bindings, material and writing counts in the adverse cases and recover the same intact binding after restoration.

On an independently proved principal or storage mismatch, offer the relevant original workspace or device account route and a path to normally accessible materials. On temporary inability to verify, offer **Check enrollment** on an attributable original request or return. Present a fresh deliberate confirmation only after positive absence and fresh verified scope. Announce linked outcome once and preserve any later deliberate focus and context.

Native ordinary platform proof and a controlled substitute-principal or fault seam have separate results. On Windows, the actual installed witness needs the current process token's user SID, independent owner/private access and held root and store identity. On Unix, witness actual effective UID and held native root/file identity. A portable pure unit test cannot supply either ordinary platform result. Independent reviewers verify source and evidence binding, readback/counts and interaction. Keep the last attributable stage when any proof is unavailable.

## Compare the completed original before and after restart

On a disposable Linux first-use profile, confirm a single original, record its completed settlement, eight preparation frames, filing identities and exact verification outcome. Verify the untouched original in the same process and separately after return. Compare a controlled re-encoding of one original payload that retains the same decoded fields, valid individual frame checks and frame count, while changing the independently committed prefix. Reproduce the earlier false confirmation before the correction. Observe warm Check, passive return and eligibility to read verified openings separately. The company view remains unavailable. Do not infer the result of one reader from another.

Require the affirmative completed check to be withheld on contradiction, including during delayed release. Verify the intact unextended prefix alongside a refused unsupported extension. Compare missing or interrupted settlement publication, changed original controls and restoration of exact originals using fresh eligibility where an older operation retired. Preserve the contracted warm result without restart verification when publication failed. Compare file inventories, lifecycle and actual effects before and after each read. Keep fixture preparation and the stock desktop observation distinct.

## Check that the selected applicant still owns the original reply

Under the isolated Linux account fixture, pause a cold result, a first active visit and a pending opening reply separately. Exercise each conflicting name [through release](contracts/applicant-enrollment.md#keep-the-same-original-through-a-delayed-return), first leaving it present and then creating and removing it within the pause. Refuse each interrupted result. A fresh visit with the exact original restored must succeed. Verify unrelated sibling activity, a concurrent writer during the unlocked wait, unchanged registry and posting data, and absence of additional side effects. Record that every fixture branch executed.
