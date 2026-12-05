# Installed worker after desktop exit

Run this checkpoint in the same disposable Windows ARM64 hosted job immediately after a passing stock document-import journey. Supply its installed-documents.json, the known release revision, the verified installation root, and the SID of that runner user. A separate evidence file records the result. The earlier journey must have observed two distinct foreground payloads close normally. The standard installed CLI must reopen the one synthetic goal and show zero campaigns. The exact scheduler name and the installed desktop process must both be absent before review.

Use the stable installed CLI for review, enable, explicit start, status, stop and disable. Check the reviewed release and revision. Observe the registered task independently through read-only scheduler APIs. Check principal, interactive token, least privilege, exact released action, its argument, working directory, single logon trigger for this user, enabled state, repetition and multiple-instance policy. Keep its ownership marker through removal. On explicit start, require the lease and exactly one newly started process of the released desktop, in the same session and SID, with the expected hash, worker argument and zero visible windows. Sample while the lease is held. Stop must drain it, record a normal stop after the start, and leave the process gone. Disable must remove the same registration. Verify zero campaigns and no recorded execution before and after the cycle. On failure, limit cleanup to the registration owned by this invocation and report the last completed checks separately.

The explicit start measures operation after both desktop windows close. Record the configured logon trigger and the unexercised actual sign-in separately. Run without model, mail or provider setup. A synthetic command/scheduler seam checks the acceptance logic locally. Real installed support requires observations from the hosted checkpoint.

Run the following command after the first-run controller exits successfully. Use a new evidence file in the existing job's evidence directory. Keep both receipts if either step reports an incomplete result.

```powershell
python tests/application-delivery/run_installed_worker.py --installed-root $InstalledRoot --source-revision $Revision --disposable-sid $RunnerSid --first-run-receipt (Join-Path $Evidence 'installed-documents.json') --evidence (Join-Path $Evidence 'installed-worker.json')
```

## Independent check after default Setup

A fresh disposable hosted Windows ARM64 user may exercise the same worker immediately after the ordinary stock installer. Supply the stock archive adapter's receipt after it verified the official archive and completed default Setup, along with the independently selected ZIP SHA-256. Require the exact current-user default installation, including the installed Setup image, both stable launchers and both versioned payloads. Reopen the installed Setup status from that root and verify its active release, entry points and data path. Before any campaign operation, require that default profile path to be absent. Read campaign status with zero goals, zero campaigns and zero connections, and observe no desktop process or task. Use the same reviewed scheduler and lease sequence. Record this as a process started without a desktop window; no window close or actual logon is exercised.

The worker creates durable activity under that user's profile. Keep the existing fresh-profile document and close journey in its own user or runner. An isolated worker-only job can reuse the same package and ordinary Setup with no compilation. Its cleanup verifies the worker has drained and the exact registration has been removed. The runner disposes of its synthetic profile after the job.

Run the existing `qualify-stock-windows-archive.ps1` with its ordinary hosted inputs plus `-SetupOnly`. Its `archive-qualification.json` must report `defaultInstallation=PASS`, `stage=setup_complete` and `documentImport=NOT_RUN`. Invoke the next command in that same job using a fresh evidence filename.

```powershell
python tests/application-delivery/run_installed_worker.py --installed-root $InstalledRoot --source-revision $Revision --disposable-sid $RunnerSid --setup-receipt (Join-Path $Evidence 'archive-qualification.json') --archive-sha256 $ExpectedZipSha256 --evidence (Join-Path $Evidence 'installed-worker.json')
```

### Diagnosing an incomplete registration

Report the primary failure phase and cleanup phase separately. For a CLI error retain its exit code and recognized versioned launcher status. Keep timeout, invalid JSON, a validated state rejected by the controller and an unsuccessful process distinct. After a primary failure, before cleanup, make independent passive observations of the native state and the exact named scheduler registration. For a present task compare the principal and trigger both literally and by SID, then compare the marker in the device state, action, working directory, logon type and settings. The projection includes only predefined labels, booleans and bounded integers. An unreadable observation remains unknown. Preserve the existing strict product and test ownership decisions; diagnostics confer no authority to remove a task, retry registration, elevate privileges or launch another process as a different user.

## Scheduler identity observation

For an explicit start, sample the owned task before the command and throughout the existing bounded observation. Record elapsed time, task state and last result, whether the scheduler advanced its last-run time, counts of matching processes and native lease/last-start/last-stop observations. Keep the start acknowledgement separate from those measurements. On incomplete start, read the Task Scheduler Operational log for the exact task name and the current attempt's time window if it is available. Export only event IDs and numerical results. These observations use the same installed archive, desktop argument and user, and make no second launch or registration change.

Read principal, trigger and action from one task definition. Compare both identities to the current token SID. Accept the SID directly, an account that Windows resolves to the same SID, or the UserId from the matching task definition XML. The XML witness must bind one execution principal, one Exec action and one logon trigger. If the action supplies a Context it must select the sole principal. Reject an explicitly different SID or an ambiguous witness. Check the marker, executable, arguments, working directory and task settings independently. Report identity evidence as booleans. Keep account names, SIDs, XML and paths out of uploaded evidence. [Registered task XML](https://learn.microsoft.com/en-us/windows/win32/taskschd/registeredtask-xml) · [Task Scheduler schema](https://learn.microsoft.com/en-us/windows/desktop/taskschd/task-scheduler-schema)
