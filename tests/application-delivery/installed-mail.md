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

After the packet is saved, the controller verifies both imported file versions and their roles, then writes the filenames in the saved packet’s order to the resolved case for the mail comparator. The launch case retains the order of import.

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

## Installed Linux synthetic calibration receipts

The explicit installed calibration uses the pinned stock executable inside a private ordinary-user Linux namespace. Each producer receipt carries bounded per-operation stage times from `CLOCK_MONOTONIC`. The independent receiver records the same clock basis after kernel time namespace alignment, the drained warm or cold interval, and its categorized HTTP arrivals or pre-HTTP TCP aborts. The case and producer scopes join the two records. An opaque attempt tag joins the native claim, the applicable live held readback and the matched send arrival or abort. Terminal and cold durable reads record their sample bounds and original attempt after the respective interval closes.

A Send arrival time records when the receiver finishes reading the complete request body. Handler entry and successful MIME validation carry separate timestamps. Qualify Send timing only when body completion precedes the matching native outcome. In both acknowledged cases, body completion, successful MIME validation, and completion of the receiver acknowledgement write must be strictly ordered before native acceptance. A tied or missing boundary leaves acknowledgment timing unproved and preserves the arrival and native outcome. The lost-reply case keeps its arrival and uncertain outcome. A closed receiver interval can retain an attributed pre-HTTP abort and zero complete Send requests while abort causation remains unproved. The controlled causal result requires the observed socket close to precede the matching native failure. Missing, mismatched, unclosed or unaligned evidence leaves the interval incomplete and withholds its qualified receiver totals.

A live held readback confirms the unsettled reservation before the first matching native timeout, outcome, Send handoff or final guard. The identity reply has separate attempted and written observations. Qualified reply timing requires the matching warm interval, common monotonic clock and original held attempt. Preserve the observed reply times when the comparison is unavailable. The original captured expiry and the attempted post-cutoff identity reply use `CLOCK_REALTIME` and retain that separate clock label. Only a native final-expiry marker and matching original `not_sent` readback with release qualify that individual guard. An outer dispatch timeout retains its own disposition. Ordinary passive observations and delegated debit require their separate witnesses.

A pre-authorization refusal identifies the executable-binding, seal, kernel, release or write boundary. A binding that reaches the shared monotonic deadline stops at the binding stage before the seal drain. Supply `--manifest-sha256` and `--package-source-revision` from the separately approved package receipt. Use the package's source revision, which may differ from the verifier checkout. The operator verifies the manifest and desktop bytes independently, then requires an exact match to the expected source revision before checking the ordinary launcher or arming the case. A missing, malformed or different package revision leaves package identity unverified while retaining any separately proven manifest and desktop facts. A later ordinary launcher refusal keeps that verified package evidence and marks the launch path unverified. Keep the separately verified verifier revision with that receipt. The producer refusal records its observer scope, the bound process lifetime when proved, and the seal checkpoints, observer input and child exit observations before cleanup. These facts can coexist. After kernel proof, the operator drains the scoped observer again and checks the original process start, held process handle, child exit and shared deadline at the final release decision. A passing decision issues one nonblocking authorization packet. An unproved write, including an interruption at the authorization call, leaves delivery and qualified request and receiver totals unavailable and keeps the interruption, release decision and cleanup facts in the original exclusive receipt. Such an interruption permits at most the one original authorization attempt and requires normal cleanup and no retry. A scoped partial receiver snapshot can preserve a classified arrival without proving authorization delivery or linking it to a native request.

An incomplete cold receiver start withholds the cold launch. A later authorization, execution, receiver drain or durable readback failure retains the qualified warm counts, closed warm receiver interval and original terminal readback. Preserve any cold authorization, native outcome, receiver interval or durable readback already observed at its own scope. After an authorized execution refusal, freeze positively attributed native records before child cleanup. At the first nonzero poll, read one bounded nonblocking batch if the original channel and held producer and exit still match. Record whether that read was observed, unavailable or withheld. A failed held-exit probe and an observed unsignaled handle both withhold the final batch and retain distinct evidence. Keep late or non-attributable records outside the observed occurrence set. The final batch establishes neither the final watermark nor a qualified count. Copy any separately available categorical facts from the exact receiver interval without waiting for drain. A snapshot attempted with a busy, unmatched or unavailable interval is reported separately from an intentionally unobserved partial snapshot. The two partial receipts preserve their scope, clock evidence and observation bounds without qualifying an interval or inferring an unobserved request. Report cold and whole-case counts as unavailable when their coverage is incomplete, and keep child and case cleanup observations distinct from the original failure. A complete cold phase still needs a fresh attributable process, a closed independent receiver interval and the exact original durable operation. Each failure leaves the original operator observation available for independent review before any new release.
