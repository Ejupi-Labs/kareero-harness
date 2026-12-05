# Run the installed Chrome vector from an existing package

Use a fresh GitHub-hosted Windows ARM64 user with Node 24.18.1, the standard Kareero app ID and an unused Chrome profile. The reviewed QA adapter and the native test seeder are separate inputs to this run. Keep both out of the four-file product artifact. Obtain the reviewed inputs before scheduling the job.

## Input staging

| Input under the runner temporary directory | Check before use |
|---|---|
| Downloaded product artifact | Four files from the successful package run. Match the exact public product revision, inner ZIP SHA-256, and identical internal and external `release.json`. |
| `chrome-win64/chrome.exe` and its distribution files | Chrome for Testing 151.0.7922.47 win64. The official ZIP SHA-256 is `fc77bb98b550b7da23b14edfa282b59a022e7fdb075ac7625d2a5152ceb22396`. The PE is x64. Report the browser version and platform measured by the adapter. |
| `puppeteer` | Install the reviewed lockfile with `npm ci --ignore-scripts`. Its pinned `puppeteer-core` 25.4.0 exposes the Chrome extension APIs used by the adapter. |
| `companion.zip` | Reviewed public Companion revision `1f69c785ff1e90c9923e1319f5a1bf1b32303d28`, exact SHA-256 `b98de439ed17074dbdcb068a382ee31d288379d8fa82d76a0cc1511dde7ee93f`. Build it with that revision's approved listing reader packager. The driver validates the popup declared by the verified archive. |
| Fixture TLS | The detached runner action creates a new QA issuer and a leaf for `workshop.example`. It trusts only the fresh issuer in the current runner user, verifies a normal loopback TLS handshake for that name, and keeps PEM files solely in runner temporary storage. |
| Seeder | The detached runner action compiles only the ARM64 libtest target from the public product revision plus the reviewed test-only exporter. It identifies the Cargo executable artifact and records its SHA-256. |

[Puppeteer browser compatibility](https://pptr.dev/supported-browsers) · [Chrome for Testing distribution](https://github.com/GoogleChromeLabs/chrome-for-testing#supported-platforms)

## Build just the test seeder

Use the isolated QA composition on the same product source recorded in the package manifest. Install the locked frontend dependencies and build their assets for Tauri's test compilation. From that checkout use:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib --no-run --message-format=json
```

Select the one compiler artifact whose `target.name` is `kareero_lib`, `profile.test` is true and `executable` is present. Stage those executable bytes as `kareero_lib.exe` and record their SHA-256. The adapter runs only the exact ignored fixture test and validates its single successful marker. The release ZIP remains intact.

## Install and exercise that archive

Stage the downloaded four-file product artifact separately from the browser input directory. Install the pinned Rust toolchain on the fresh runner. From the clean, reviewed QA checkout invoke:

```powershell
./tests/hosted-desktop/run-installed-chrome-from-archive.ps1 `
  -PackageDirectory $packageDirectory -InputRoot $inputs -SourceRevision $sourceRevision
```

The action requires the package receipt's carrier revision to match the reviewed standard workflow. It compares the external manifest with the embedded entry, verifies the archive and program hashes, and installs the original ZIP with ordinary Setup. It verifies the installed revision, profile, desktop and CLI payloads before passing the installed program root to the adapter. The product package remains available independently of browser qualification.

The fixture issuer exists only for this invocation. The action confirms the issuer was removed by exact thumbprint and deletes only its own PEM files in a cleanup block. Only the synthetic HTTPS origin is navigable. A missing prompt or focus is an incomplete browser result. The detached run emits the source and artifact pins, typed checkpoint results and scoped cleanup status. Trust material, test store data and browser logs stay on the runner.

## Replay progress and deadlines

1. Emit fixed progress markers on the PowerShell information stream for seeder selection, Setup, TLS preparation, seeder verification and the Node driver. Process phases identify a successful launch and report completion or timeout. The success stream carries one JSON receipt. Markers carry only phase and state.
2. Limit Setup to 90 seconds, the CurrentUser synthetic issuer addition to 30 seconds, the default TLS handshake to 10 seconds, and the seeder listing to 15 seconds. Run trust changes in a child so the parent can remove the exact issuer even if adding it is interrupted. Allow up to 15 seconds for removal and verify the issuer is absent. Release only this invocation's fixture files. Report the fixture cleanup status independently.
3. Bound Chrome protocol calls and observable UI waits in the driver. If no prompt or focus can be exercised, return `INCOMPLETE` on the active checkpoint and run ordinary cleanup. A 240-second process deadline covers a stalled driver and ends only the process it started and its descendants. A timeout before driver launch leaves all browser checks `NOT_RUN`. No consent or TLS controls may be bypassed.
4. Record each observed driver checkpoint before proceeding, including an assertion failure before entering cleanup. Keep these records and the final driver receipt on the private child output pipe, bound to a fresh invocation ID, the product source and ZIP, and the Companion source, ZIP and extension ID. The wrapper emits one public receipt and consumes only complete, matching records. On a deadline or nonzero driver exit, preserve valid observations and leave unseen checks `NOT_RUN`. Preserve the validated browser, Companion and fixture measurements from an already received final receipt when present. For browser cleanup, report `INCOMPLETE` unless a failure has already been observed. With no usable observation, a deadline yields `INCOMPLETE` without any completed checks. A nonzero driver exit records its code separately and fails the replay regardless of individual checkpoints.
5. Reject duplicate JSON property names before converting a receipt into a dictionary. Before calculating the replay outcome, require exactly the nine checkpoint names and only `NOT_RUN`, `PASS`, `FAIL` or `INCOMPLETE` as values. Read dictionary member information independently of its data keys. Start the first Node executable resolved by the runner's ordinary command search. Report removal of the temporary driver configuration separately, preserving the driver receipt if removal fails. An unconfirmed removal leaves the replay incomplete unless a checkpoint or the driver failed.
6. Require the QA input directory to be a direct child of the trusted runner temporary directory. Reject reparse points for the temporary directory, its QA child and the fixed issuer file before opening the issuer or writing fixture material.

Verify marker and receipt separation, completion, child timeout and parent cleanup with simulated processes. Compare the measured metadata of the same final receipt with and without a stall. Replay checkpoint observations followed by a stall before the final receipt, invalid or foreign output, and a valid observation followed by nonzero exit. Reject duplicate JSON names, shadowed dictionary members, partial checkpoint maps and unknown statuses. Resolve and launch the first executable with two Node entries visible. Simulate failed configuration removal and verify the receipt survives. Exercise the path guard with synthetic directories and reparse points without opening the certificate store. Exercise the existing Node contract tests locally. Real Setup, CurrentUser trust, extension consent and browser checkpoints require a separately reviewed replay on the disposable runner.

## Installed browser pairing

The `archive-browser-pairing` operation verifies and installs the same archive with ordinary Setup on a fresh Windows ARM64 runner. Exercise the shared browser driver with the pinned Chrome, Puppeteer and Companion inputs. Measure the live Chrome version and PE machine, the enabled Companion's exact loaded ID and version, and the installed CLI's unpaired, paired and unpaired-again states for that loaded ID. Confirm cleanup of the owned test browser and app profile.

The pairing configuration has no site, certificate, key or seeder fields. This operation does not build the seeder, open or modify a certificate store, navigate to a listing, or request site permission. Browser hostname resolution is blocked. The receipt reports `qualification: pairing` and leaves attachment, foreground, denied access, permission, the two reads and cold readback `NOT_RUN`. Pairing can pass with those seven checks unmeasured when the live identities, exact CLI pairing and cleanup pass. The full reader operation retains its existing HTTPS and consent gates.

Use synthetic tests to refuse site and TLS inputs in pairing mode and to verify the scoped verdict. On the disposable runner, check the installed archive verification, live browser and Companion measurements, exact CLI pair/unpair readback and cleanup in one receipt bound to the reviewed inputs.

Launch with extension support enabled and measure the live browser version. Install the exact unpacked Companion once with the official Puppeteer API and await its returned ID. Query the extension inventory only after that ID matches the pin. Verify the enabled state and manifest version before CLI pairing. Use the existing bounded protocol calls and distinguish launch, install, returned ID, inventory, enabled state and identity failures in the receipt. Test the order with a delayed install promise and test failures with synthetic API responses.

## Installed Chrome native host before site access

Run the existing archive helper with the optional `-HostChannelOnly` switch on a fresh Windows ARM64 hosted runner. Verify and install the same archive with ordinary Setup. Use the existing pinned Chrome, Companion, installed CLI, and exact ignored libtest seeder. Create the two synthetic retained references in the scoped profile, then review and authorize only QA-101 with one navigation in its grant. Keep pairing-only and full reader mode available through their existing entry points.

Use a neutral focused `about:blank` tab and trigger the verified Companion action popup through Chrome. An ordinary click on Open approved listing must produce the exact status `Kareero requests read access to https://workshop.example.` and a visible permission control. Verify that Chrome reports the origin permission absent before the click and after the offer. Activate Stop in the same popup without activating the permission control. Observe the popup session end, verify the same native reference, read ID and grant ID, and require `navigation.dispatched=false` and no publication. Confirm that Chrome still reports no grant after Stop.

The configuration uses only the pinned synthetic origin and seeder, with no certificate or key. Do not start the HTTPS fixture or access the certificate store. Route the synthetic destination to an owned loopback TCP listener that only counts connections and closes any socket without reading or responding. Block all other hostname resolution. Begin observation before launching Chrome and keep it through Chrome shutdown. Any destination connection prevents a positive Stop checkpoint. The neutral tab does not need a web server.

The receipt reports `qualification: host_channel`. A scoped pass requires pairing, foreground, native attachment, Stop and browser cleanup to pass, plus browser and Companion identity and driver configuration cleanup. The origin permission grant, both publication reads and cold readback stay `NOT_RUN`, fixture trust cleanup stays `NOT_RUN`, and the receipt carries no publication fixture measurements. An unavailable action popup or permission observation leaves the affected checkpoint incomplete. A grant, a dispatched navigation, a mismatched receipt or a destination connection is a failure.

Verify locally using synthetic configuration, offer and Stop receipt inputs, including a changed origin, wrong IDs, permission present, a dispatched navigation, and a destination connection. Exercise the scoped outcome independently of the two existing modes. The actual popup, CLI pipe and browser focus require the separate hosted replay.

### Diagnose the host-channel browser tab

In host-channel mode, distinguish failures in broad page enumeration, owned-tab creation, reading the selected URL, normal activation, and evaluation of focus and visibility. Select only a unique normal page target at `about:blank` in the disposable browser's default context. If that target cannot be obtained from the broad page inventory, use the matching target handle. If no unique candidate exists, open one ordinary blank tab. Keep the matched target handle and check it and its blank URL again before triggering the extension's declared toolbar action. Stop before the action if target identity, visibility or focus cannot be confirmed.

Use the current driver deadline and bounded browser operations. Report only fixed diagnostic reasons and enumerated tab observations, with the existing invocation binding. The public receipt exposes whether page enumeration succeeded, whether the tab was reused or created, whether identity matched, and the measured visibility and focus. A toolbar rejection or missing popup leaves attachment unqualified. An attachment passes only on the current Companion popup's scoped host offer with no site permission. Preserve the existing denial, zero-network and cleanup checks. This case uses no certificate, site grant or submission, and changes no product browser guard.

Test the selection and reporting with synthetic browser objects. Cover failed enumeration with recovery through the known target, acquisition and activation failures, a foreign or replaced target, and absent/false focus or visibility. Test that the watchdog retains only the closed measurement shape. The disposable runner measures actual toolbar action, popup, and host response.

### Diagnose the approved listing attachment

The stock `browser-session read-approved` command opens the approved listing listener. Require its exact listing readiness line while the child is alive. The different line for the form inspection listener does not authorize an attachment. Use the existing popup action and match the actual offer requiring site permission. In host-channel mode, the origin must still lack permission before the click and after the offer. Keep the existing Stop and zero-network checks.

Record bounded, invocation-bound observations for seeder output, the saved references, review, grant, listener, popup and host response. Preserve completed stages and the active stage in the public receipt even when the watchdog interrupts the vector. Use only predetermined stage states and diagnostic values. Exact mismatches identify their predicate without printing raw CLI output, URLs, request IDs, exception text or popup text. A listing listener ready for a browser is a separate observation from a verified offer in the popup.

Use synthetic CLI and popup samples without Chrome to exercise every stage, including the stock listener's two distinct messages, child exit, stale reference/review/grant and a missing or unexpected offer. Verify that only allowed fields survive the watchdog and that measurements from another invocation are discarded. The coordinated replay exercises the host channel only, without TLS, site access or submission.
