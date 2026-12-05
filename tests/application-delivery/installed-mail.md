# Verify a campaign application at the recipient

Use the [installed application acceptance procedure](../../specs/persistent-campaigns/contracts/installed-application-acceptance.md) for the UI, package identity and restart checks. This helper reads one native SQLite application and the delivered bytes in a dedicated recipient Maildir. It has no send, revoke, retry, mailbox synchronization or publication operations.

## Prepare the private case

Use a fresh recipient folder dedicated to this case, populated by the recipient's mail service or an independent, complete mailbox sync. Check that the sync is current at each step. If receiving or synchronization is unavailable, the step is incomplete. Put the exact original documents and a UTF-8 `case.json` in a separate private folder. Enter these fields from the controlled case, official posting, shortlist and saved packet records.

| Field | Value |
|---|---|
| `goalId`, `campaignId`, `assessmentId`, `verificationId` | Exact UUIDs for the selected, currently eligible official posting |
| `packetVersionId` | The saved packet operation's version UUID |
| `sourceUrl` | The retained official posting's exact URL |
| `sender`, `recipient` | The authorized sender and a different QA address explicitly published by the posting |
| `subject`, `body` | The unique synthetic subject and exact message, including any line breaks |
| `documents` | Array of original filenames in the order shown in the individual review |

Use a fresh private output directory. Set `$caseFile` to the case JSON, `$database` to the disposable OS user's `goal-agent.sqlite3`, `$maildir` to the dedicated receiving Maildir with `new` and `cur`, and `$evidence` to that output directory. Keep these paths outside the source checkout. Invoke the following command separately at each UI stage, substituting the stage name.

```powershell
python -B tests/application-delivery/installed_mail_acceptance.py review --case $caseFile --database $database --maildir $maildir --evidence $evidence
```

1. **review**. Open the reviewed application before clicking approval. The recipient folder must be empty.
2. **approved**. Click the individual approval, inspect the displayed approved application and capture this stage before sending. The recipient folder must still be empty.
3. **sent**. Send once in the application, observe the provider's acceptance and wait for the real message in the dedicated recipient. Capture the state and the received bytes. If delivery is uncertain, keep that outcome and the previous evidence.
4. **cold**. Quit the app, observe process exit, reopen the same installed executable, open the same goal and observe the saved outcome. Capture the result again. The native attempt, provider reference, review and single received message must match.

Each successful capture creates a new file without overwriting existing evidence. A failed stage exits nonzero and withholds its success file. Preserve the observed UI evidence and the reason the run stopped. The comparator cannot independently attest the Windows process restart, the UI, ownership of the mailbox or completeness of a local sync.

The tooling regression uses isolated temporary data and does not send anything:

```powershell
python -B -m unittest discover -s tests/application-delivery -p test_installed_mail_acceptance.py -v
```

## Installed Windows journey

`installed-ui.ps1` operates the accessible controls of the ordinary Kareero window in an interactive disposable Windows account. Prepare the owner-controlled publication and receiving mailbox first. Run the normal installer and verify the desktop and CLI digests against the approved package. The driver requires a fresh standard Known Folder profile. It stops on the first missing control or evidence and writes the completed stages to the fresh evidence directory.

The case file supplied at launch contains the package revision as `sourceRevision`, expected hashes of both stable launchers as `launcherSha256` and of their release payloads as `desktopSha256` and `cliSha256`, the disposable account's `disposableUserSid`, ownership attestations `controlledPosting` and `controlledRecipient`, synthetic `goalTitle`, `aim`, `query`, discovery `model`, an explicitly required `skill` and a synthetic `skillSource` that will be confirmed through Career profile, and the title and organization prefix the picker shows in `pickerLabel`. Put `sourceUrl`, `sender`, `recipient`, `subject`, `body` and `documents` in the same file. Place the original synthetic PDF and DOCX in that directory in CV and letter order. The read-only helper resolves campaign/assessment/packet IDs from the actual outcome. Exact source, published mailbox and packet checks must pass before the delivery control is used.

```powershell
./tests/application-delivery/installed-ui.ps1 -InstalledRoot $installed -CaseFile $caseFile -Evidence $freshEvidence -Maildir $testMailbox -SendToOwnedReceiver
```

The driver pauses for the dedicated provider credentials and independently refreshed recipient mailbox. It selects the agreed original in the English Windows file chooser owned by the app process. It waits for the first process to exit before starting the same image again. Opening the window and protected credential setup require an interactive desktop. On revisions without a registered document picker the run ends at the original-document import stage. The ordinary installer and developer-only library tests have separate qualifications.

To check the installed first launch and two-process local goal readback alone, pass `-FirstRunOnly` in a fresh disposable user. The minimal case fields are `disposableUserSid`, `sourceRevision`, `launcherSha256`, `desktopSha256`, `cliSha256`, `goalTitle` and `aim`. This stage requires neither providers nor a receipt mailbox. It records `qualification: first_launch`.

## Hosted original-document import

Install the accepted ordinary ARM64 ZIP using the existing package carrier. Supply its previously verified release manifest and Setup hash to the following independent step. Use a fresh, disposable English Windows user. The desktop must have an accessible foreground window. A working directory, output and both original files belong only to the fixture. The step has a 180-second UI budget and emits its own result even when launcher, dialog or WebView controls cannot be observed. Preserve the step output on failure.

```powershell
python -B tests/application-delivery/run_installed_documents.py --installed-root $installed --release-manifest $verifiedManifest --source-revision $revision --launcher-sha256 $verifiedSetupSha256 --disposable-sid $disposableUserSid --evidence $newEvidenceDirectory
```

The evidence includes the launcher and release payload hashes, PIDs, foreground owners, actual child token measurements, a goal UUID, and both cold file version IDs and byte digests. The GUI path needs no OAuth or ATS. Qualifying search, a live provider account, an employer publication and an actual external application requires its own controlled sender, recipient and permission. The native loopback test below measures synthetic HTTP and MIME independently.

## Development network journey

Build only the native library tests, with the locked dependency graph and the normal host toolchain. Supply the executable Cargo identifies as the `kareero_lib` test artifact, including the .exe suffix on Windows.

```powershell
cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib --no-run --message-format=json
python -B tests/application-delivery/run_campaign_network.py --binary $testExecutable --evidence $newLocalReceipt
```

The Python process creates fresh profiles and original documents, serves only its private IPv4 loopback endpoint, verifies every request and captures the actual MIME POST. Each ordinary native sequence and each cold check runs in a separate process. The negative address is rejected before the individual review, and a response lost after receipt leaves the attempt uncertain. Normal package installs, Google sign-in, a live provider tenant and the installed desktop are outside this development test.

## GUI journey with a controlled receiver

Use a separate fresh Windows hosted runner. Install the same-revision standard package for its real CLI and read-only state checks. Build the production frontend from its lockfile. Build the development-only window from the same commit using the ordinary Tauri commands and bundled pages, enabling the custom protocol so that the test does not use a Vite server.

```powershell
npm ci
npm run build
$env:KAREERO_QA_GUI_SOURCE_REVISION = (git rev-parse HEAD).Trim()
cargo test --locked --manifest-path src-tauri/Cargo.toml --features gui-network-qualification --lib --no-run --message-format=json > $cargoReport
if ($LASTEXITCODE) { throw 'GUI test build failed.' }
python -B tests/application-delivery/stage_gui_image.py --cargo-report $cargoReport --source-revision $revision --out $newGuiStage
if ($LASTEXITCODE) { throw 'GUI image staging failed.' }
$staged = Get-Content -Raw (Join-Path $newGuiStage 'gui-image.json') | ConvertFrom-Json
python -B tests/application-delivery/run_gui_network.py --installed-root $installed --release-manifest $verifiedManifest --source-revision $revision --launcher-sha256 $verifiedSetupSha256 --disposable-sid $disposableUserSid --gui-test-image (Join-Path $newGuiStage 'kareero-gui-libtest.exe') --gui-test-sha256 $staged.stagedSha256 --evidence $newEvidenceDirectory
```

Use PowerShell 7 on the ARM64 runner. The staging tool selects the opt-in `kareero_lib` compiler artifact and hashes it. It embeds the versioned Windows Common Controls v6 manifest into a fresh copy using the installed Windows SDK, extracts resource 1, compares its XML and requires successful enumeration of the GUI test. The receipt carries the input and staged hashes. The ordinary library test suite excludes this GUI test, including when a stock build selects Tauri's custom protocol.

The ignored Windows test opens a real Tauri window and supplies only the fixture API connection, sender credentials and loopback HTTP transports. The driver creates a goal and confirms a synthetic contribution, imports the two original files with the normal chooser, runs the approved search, opens the eligible shortlist row, reviews the packet and source channel, then approves and sends one application. A separate process receives and verifies the MIME POST and records its reference before answering. A fresh UI process must reopen the same receipt. A five-minute deadline bounds the driver. This exercise measures a test image with synthetic services. The stock GUI import and a submission through a live provider have independent receipts.

Run the stock import and the controlled GUI journey in different fresh disposable users or separate ephemeral jobs. Each independently opens the standard user profile for the first time. For a strict same-source measurement, build the test image in a clean checkout at the package revision. The test binary compares its compile-time revision to that package revision at startup. The runner must preserve logs and the last attained checkpoint on an incomplete run.
