# Installed worker runtime handoff

The Windows installer and launcher source are paired with the campaign loop by two native interfaces.

- CLI and Tauri decode the versioned command with `campaign_launcher::Command` and delegate to `campaign_launcher::execute`. Both surfaces use the existing application-local profile and obtain `InstalledWorker` from the distribution library using the running versioned CLI or desktop executable. Status validates the active release without opening a provider connection.
- The packaged desktop binary handles `--campaign-sign-in-worker` before UI startup. Resolve the same installed release and profile, then call `campaign_launcher::enter` with the Windows scheduler and the current time. Use the resulting cadence for the existing worker. Call `ManagedWorker::with_admission` around the synchronous existing campaign claim using `worker_still_active` as the installation witness. On a closed gate, drain and release the lease. Once admitted, settle through the existing connector path outside the device gate. Record a fixed execution outcome with `record_execution` and release with `drained` on normal stop.

`kareero-cli campaign launcher` reads the common command input from standard input with the existing campaign input bound. The desktop invokes `manage_installed_campaign_worker` with `{input: command}` from the main window capability. Both entry points return the launcher receipt and closed errors without exposing program paths, scheduler output or connector data. Other platforms return `platform_unsupported`.

| Action | Fields in addition to `version: 1` and `action` | Result |
| --- | --- | --- |
| `status` | None | Reads intent, actual task registration, installed release binding, process lease and last execution. |
| `review` | `pollSeconds` | Returns the reviewed digest and current launcher revision. |
| `enable` | `pollSeconds`, `expectedRevision`, `reviewDigest` | Registers the reviewed current-user launcher. |
| `stop` | `expectedRevision` | Pauses new managed admissions and lets an admitted occurrence settle. |
| `start` | `expectedRevision` | Starts the enabled or paused owned task after the previous instance drains. |
| `disable` | `expectedRevision` | Fences managed admissions and removes the exact owned task. |

Use the read-only status route in the panel for device launch. Keep per-campaign pause and background authority on the existing campaign controls. A process that holds the worker lease can be draining while device intent is paused. Launcher stop and disable preserve the original campaign claim settlement rules.

Start commits the enabled intent before asking Task Scheduler to run the task. Release the control lock before that request so the new process can acquire its lease even if it starts before Task Scheduler responds. A concurrent Stop or Disable changes the durable intent that the process checks on entry and at admission. A successful request reports the scheduler acknowledgement. Running remains an independently observed lease.

Qualify sign-in, a window-closed occurrence and cleanup in a disposable Windows account before publishing installed support. Use a fixture connector and retain the exact build identity and scheduler definition in local evidence.

The headless worker reports an unsuccessful launch in Task Scheduler's LastTaskResult. The high byte is 0x4B, the next byte identifies the failed operation, and the low 16 bits give elapsed milliseconds since entering the worker argument (saturated at 65535). Codes 20–24 cover LocalAppData, executable, installed release, control lock and state read. Codes 25–32 cover the scheduler request, PowerShell launch, input, wait, timeout, child failure, invalid reply and unavailable service. Codes 33–35 mean missing, foreign, or disabled registration, 36–38 cover the lease and activity read/write, 39 denotes a failure after admission and 40 denotes access denied reported by Scheduler. Ordinary stop, busy and stale work still exit zero. The result contains no paths or account data and requires no writes before admission. CLI status and registration authority retain their existing contract.

The existing launcher status command also returns optional `lastWorkerFailure` with `stage` and `elapsedMs`, using the result from the same observation of an owned registration. Ordinary Windows status values and prior releases' unclassified results have no failure detail.

Run settings and the background execution section of a selected Gmail campaign show the same recovery message for a failed start. Show it only for a current, enabled sign-in task when the worker is stopped and the campaign is still authorized. Describe the affected operation and an available next step. A running or paused worker, a revoked campaign, and older or unrecognized receipts keep the ordinary status text. Reading the message performs no worker or application action.

Windows Task Scheduler may return an account name for a registered SID. Resolve both the execution principal and the single logon trigger to the current token's SID independently before recognizing the registration. If COM omits the principal UserId, read the UserId of the single execution principal in the registered Task Scheduler XML. Any action context must identify that principal. Missing, ambiguous, group or unresolved identities keep the registration foreign. The stored marker, interactive logon, limited run level, installed action and trigger checks still apply to discovery, start and removal. A previously interrupted enable can use its existing marker and the ordinary fresh review to recover a positively identified registration.

## Cold verification at worker entry

The worker reads its enabled registration, releases the device control lock, and verifies that registration once with Task Scheduler. The read-only startup check has a 30-second budget. Other scheduler commands retain their eight-second limit. The embedded helper reads one newline-terminated JSON request. If the startup read times out, the worker reports its elapsed time and the last observed phase of the check through the existing failure receipt. The phases identify shell input, account and service initialization, task lookup or ownership verification. The receipt contains no account names, paths or scheduler output.

The existing timeout code 29 also covers a helper that has yet to report a phase. Codes 41–45 respectively identify a timeout during input, account initialization, service connection, task lookup or ownership verification. Status reads the scheduler's last result on demand. A worker checking its own task at startup only needs the registration state.

Immediately before taking the process lease, the worker reacquires the device control lock and checks the same registration, revision, enabled intent and installed worker. A Stop or Disable during the scheduler read takes effect immediately and prevents admission. A stale or concurrent worker leaves the lease and activity history untouched.
