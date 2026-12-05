# Installed worker after desktop exit

Run this checkpoint in the same disposable Windows ARM64 hosted job immediately after a passing stock document-import journey. Supply its installed-documents.json, the known release revision, the verified installation root, and the SID of that runner user. A separate evidence file records the result. The earlier journey must have observed two distinct foreground payloads close normally. The standard installed CLI must reopen the one synthetic goal and show zero campaigns. The exact scheduler name and the installed desktop process must both be absent before review.

Use the stable installed CLI for review, enable, explicit start, status, stop and disable. Check the reviewed release and revision. Observe the registered task independently through read-only scheduler APIs. Check principal, interactive token, least privilege, exact released action, its argument, working directory, single logon trigger for this user, enabled state, repetition and multiple-instance policy. Keep its ownership marker through removal. On explicit start, require the lease and exactly one newly started process of the released desktop, in the same session and SID, with the expected hash, worker argument and zero visible windows. Sample while the lease is held. Stop must drain it, record a normal stop after the start, and leave the process gone. Disable must remove the same registration. Verify zero campaigns and no recorded execution before and after the cycle. On failure, limit cleanup to the registration owned by this invocation and report the last completed checks separately.

The explicit start measures operation after both desktop windows close. Record the configured logon trigger and the unexercised actual sign-in separately. Run without model, mail or provider setup. A synthetic command/scheduler seam checks the acceptance logic locally. Real installed support requires observations from the hosted checkpoint.

Run the following command after the first-run controller exits successfully. Use a new evidence file in the existing job's evidence directory. Keep both receipts if either step reports an incomplete result.

```powershell
python tests/application-delivery/run_installed_worker.py --installed-root $InstalledRoot --source-revision $Revision --disposable-sid $RunnerSid --first-run-receipt (Join-Path $Evidence 'installed-documents.json') --evidence (Join-Path $Evidence 'installed-worker.json')
```
