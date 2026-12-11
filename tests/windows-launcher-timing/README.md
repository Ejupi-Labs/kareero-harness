# Reconcile the automatic Windows launcher log

Use the original plain-text log of the `windows-arm64` job in the normal Checks pull-request run. Confirm the run, attempt, job, and actual merged source externally against the job metadata. Supply that exact identity to the offline reconciler.

```sh
python3 tests/windows-launcher-timing/reconcile.py original-job.log \
  --run RUN_ID --attempt ATTEMPT --revision EXACT_CHECKOUT_SHA
```

The report includes the SHA-256 of the supplied log and accounts for all four cases. It reports absent, incomplete, duplicate, malformed and wrong-attempt output. It credits each case only when the log contains its attributable start, runner, required phases and terminal outcome. Keep the original log with the report. When the original log is unavailable, omit its path to record a fully missing inventory. The command exits nonzero whenever the case matrix does not qualify. Review the normal job result and the held diagnostic worker control alongside the report. The reader checks per-case publication order and mutually exclusive terminal and timeout paths. A live image sample must finish at or before the terminal poll at the recorded precision. Independently collected packets can arrive later. Each event carries its exact payload keys. Each case records four phase slots with explicit nulls for absent observations and a valid collector flag. Only the lookup stall records an early lookup observation.

The parent writes the validated input after spawn returns. Each child stopwatch sample must fit the interval from spawn return to the earlier of its matching packet receipt and the observed natural exit when available. A packet received after exit remains valid when its recorded child time fits that interval. The full child delay must also fit the interval bounded by the delay-finish packet and observed natural exit. A readiness packet can arrive before the parent records input close. Windows `Instant` and PowerShell `Stopwatch` use QPC with separate origins. Compare durations only and allow two microseconds for truncation of the reported parent and child offsets.

The timeout evidence distinguishes the stop request, the raw Windows `TerminateProcess` return on the held child, and the later wait with its observed exit code. Forced-stop credit requires raw acceptance and reap with the requested termination status before the scripted natural exit was possible. A refused stop or older wrapper-only capture retains its observed runtime and reap results without forced-stop credit. A stop with unknown provenance, or an accepted stop paired with a conflicting exit status, retains the observed stop and reap facts and leaves the termination cause unavailable.

The launcher fixtures in the native test process share a fixture-only lane so their new cold PowerShell processes do not contend with one another. Each case still spawns a fresh child, applies its original post-input deadline, and publishes independently. Positive fixtures compare the one read line to the exact synthetic request before reporting readiness. This keeps fixture-specific JSON module startup out of the readiness measurement. One case failure allows collection to proceed for the rest of the matrix. The workspace command, production behavior, and unrelated test scheduling do not depend on this lane.

Run the offline reconciler tests with `python3 -m unittest discover -s tests/windows-launcher-timing`.
