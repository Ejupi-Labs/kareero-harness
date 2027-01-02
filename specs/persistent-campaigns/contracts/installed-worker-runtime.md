# Installed worker runtime handoff

The Windows installer and launcher source are paired with the campaign loop by two native interfaces.

- CLI and Tauri decode the versioned command with `campaign_launcher::Command` and delegate to `campaign_launcher::execute`. Both surfaces use the existing application-local profile and obtain `InstalledWorker` from the distribution library using the running versioned CLI or desktop executable. Status validates the active release without opening a provider connection.
- The packaged desktop binary handles `--campaign-sign-in-worker` before UI startup. Resolve the same installed release and profile, then call `campaign_launcher::enter` with the Windows scheduler and the current time. Use the resulting cadence for the [one worker turn](#one-worker-turn), which calls `ManagedWorker::with_admission` around each synchronous step using `worker_still_active` as the installation witness. On a closed gate, drain and release the lease. Once admitted, settle through the existing connector path outside the device gate. Record a fixed execution outcome with `record_execution` and release with `drained` on normal stop. Both records are notes for display: a failure to save one changes nothing else and does not end the worker.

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

## One worker turn

The terminal worker and the installed Windows worker run the same turn. Only the gate which admits each step differs: a terminal worker is always admitted, the installed worker through `with_admission`. A busy device lock skips the turn.

A turn does this in order:

1. Open the shared stores: the saved searches, the goals, the profile facts and, on Windows, the device files. When one cannot be read, here or [after an error](#a-record-or-a-store), do nothing else, hold no record, note the store and count the turn. A store which does not exist yet is not unreadable.
2. Do one step for found jobs. A job set which is held or cannot be read is passed over and the next one is tried in the same turn.
3. When there was no such step, or it failed, run one due search. A plan which is held, damaged or behind a damaged earlier run is passed over and the next due plan is claimed.
4. Do one mail turn. The mail turn returns no error to the worker.

A claim of a search which fails as a whole while every store is sound holds the plan which it had chosen, so that the next due plan is claimed in the same turn.

No error of one record ends the worker. A row which is not JSON is passed over by every query of the worker and by **Run settings**. A search which has been claimed is made in the same turn, before anything else can end the turn; what was passed over on the way to it is held afterwards.

### A record or a store

After any error, of one record or of a whole query, a record is at fault only when all of this succeeds:

- the shared stores open again;
- every saved record of the searches can be read, and the pages of that store are sound, which is the check made before [a vacancy is passed by](delegated-gmail-mandate.md#the-hold);
- a write to the saved searches, which changes nothing they hold, is committed.

Otherwise nothing is held. Searches which do not read whole count as unreadable searches. Searches which read and cannot be saved, by a full disk, a folder which cannot be written or another program which keeps the file, are noted as searches which cannot be saved. Each such turn is counted like an unreadable one. The first check of a turn opens the stores only, so that a turn without an error reads no more than it needs.

The test write changes one page, and a real save changes more. A disk with only a few pages left can take the one and refuse the other. The failure is then held on the record which met it, and it is tried again after its delay. Nothing is lost or sent.

A posting whose model question is too long for a check is held for that one job as an assessment which is unavailable, and the turn goes on. The answer of a search which was claimed and cannot be saved is saved again up to three times within a few seconds, each time after reading the claim again. It is never searched again.

### Holds of searches and found jobs

A hold names the campaign, the revision of its plan, the revision of its run settings and, for found jobs, the search which found them. The delay is 1, 2, 4, 8, 16, 32 and then 60 minutes, the same count as for [a mail check](delegated-gmail-mandate.md#the-hold). A hold ends after its delay, after one success or when the plan or its run settings change. One success sets the count back to zero. A restart keeps the count and the delay. A time before the hold was recorded means that the clock was corrected, and the hold is over. At most 64 holds are kept, and the one which ends first is dropped. Whatever the file says, no hold lasts longer than 60 minutes from its own start. A hold never permits a send, and losing one only makes the worker try sooner.

A search which may have reached the provider, and whose answer cannot be confirmed as saved, is noted in the hold of its plan as that, also when a store cannot be read just then. It is counted as a run and is not made again.

### When the worker ends

- **Asked to stop.** The terminal worker is stopped by its person. The installed worker stops when its gate closes: paused, removed, or no longer the installed release.
- **A shared store stays unreadable, or the searches cannot be saved.** After eight such turns in a row, with waits of 1, 2, 4 and then 5 minutes, about half an hour. Turns are counted and not the time, so a suspended computer is not a failure. A turn which ends well starts the count again. The terminal command then answers `store_unavailable` and exits as before.
- **The request to stop cannot be heard.** The worker ends, because it could no longer be stopped.

During a long wait the gate is checked at every ordinary interval, so a **Start** after a **Pause** does not find the earlier process still waiting. An unreadable application history only makes mail wait, as the [mail contract](delegated-gmail-mandate.md#what-cannot-be-read) states.

### What the worker writes down

`campaign-worker-report.json` in the data folder holds the start of the worker, why it ended, a shared store which it cannot read, mail which waits and the holds. It is written by a temporary file and a rename, only when something changes. It contains no query, address, name or stored text. Earlier versions of Kareero ignore it, and this one leaves every other file in the format they read. A file which is missing, damaged, larger than 64 KiB or of another version reads as empty. It is not read by any check which permits a search or a send.

On Linux and macOS each terminal worker also keeps a shared lock on `campaign-worker.lock` in the data folder for as long as it runs, and notes in the report that it does. The system releases the lock when the process ends, however it ends. The lock permits and refuses nothing.

### What Run settings shows

**Run settings** reads the report through the campaign controls. Under **Worker on this device** it shows:

- for each hold of the campaign, that its search or the check of the jobs it found could not be done, when, when the worker tries again and that pausing and resuming the campaign tries at once. A time which has passed is never given as the next try;
- for a search whose answer could not be confirmed as saved, that it may have reached the provider, that it counts as a run and is not made again. It does not offer to try it sooner;
- a shared store which the worker cannot read, or searches which it cannot save: it searches and sends nothing while this lasts, and what to check;
- mail which waits, and for an unreadable application history that no approval sends and what to do. Where Kareero sees that no worker runs, these two are told as what happened before it ended. Where it cannot see that, no sentence says that a worker is still trying;
- the number of saved search plans and of saved records of searches which cannot be read, and that nothing is searched or sent from them;
- why the worker stopped and when. After an unreadable store it says that this worker sent nothing after that, to close and open Kareero and to start the worker again. On Windows, a worker which is not running and saved no reason is said to have ended without a recorded reason. On Linux and macOS the same is said, and what it met is told as past, when the report notes the lock, holds no reason and no worker holds the lock. When the report does not note it, or the lock cannot be asked about, nothing is claimed about whether a worker still runs. A reason which this version does not know is said to be unknown to it.

A new start of the worker removes the earlier reason. The Gmail approvals page adds the reason for a stopped worker to the background state of a campaign.

### Verification

Two goals share one process. The first holds, one case at a time, a plan which is not JSON, a plan with an unknown field, a damaged search result, a changed search result, a damaged earlier run and a saved record which is not JSON. The second goal gets its page read, assessment and search and its mail turn, through the terminal worker and through a Windows gate which is stopped, busy or unreadable. A held record is not tried before its delay, also after a restart, and a success or a change of the run settings releases it. With a damaged goals file or facts file no record is held and the store is named. Seven unreadable turns do not end the worker, the eighth does, with its reason. A damaged part of the saved requests or of the saved runs holds no record and stops the searches. Searches which cannot be saved hold no record, are named, and work again at once when saving does. A busy device lock is not counted. A page read which fails holds its found jobs with a growing delay, also after a restart. A store which stops reading during a step holds nothing. A claimed search is made when a store fails right after the claim. A claim which fails as a whole holds its plan and the later one is searched; beside searches which cannot be saved it holds nothing. An answer which cannot be saved beside such searches counts the turn, and a turn which ends well starts the count again. A worker which ended with no saved reason is told apart from one which still runs. An answer is saved beside a damaged earlier run. A search whose answer cannot be saved at once is saved at a later try and claimed once. The renderer shows each hold, the waiting mail and each reason for the end.

This contract does not change what happens to a search, a page read or a message which is under way when the terminal worker is asked to stop, and it does not restart a worker which ended.
