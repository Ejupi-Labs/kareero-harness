# Hosted Windows qualification carriers

## Scope

Consolidate the reviewed Windows qualification carriers on the desktop product delivered by PR #29. Keep the two existing Windows PR jobs and the standard installer entry point. The additional jobs are manual, run on fresh GitHub-hosted Windows ARM64 runners, and accept only synthetic workloads and official package artifacts. Each archive replay installs the exact ZIP and makes no second release build.

## Operations

| Operation | Observable result |
| --- | --- |
| Standard with no package revision | Existing historical baseline and current-source Windows verification |
| Standard with a reviewed package revision | Exact public checkout, Windows integration checks, original Setup smoke, ZIP and three verification files |
| Installed documents | Native chooser cancel, PDF and DOCX import, exact bytes after two normal process lifetimes |
| Scheduled worker | Default Setup, reviewed logon task, a single explicit start, process and lease observation, stop and cleanup. The quiet mode starts sampling after the bootstrap grace period |
| Limited worker readback | Same-SID, same-session, medium-integrity readback with no production Start |
| Manual worker console | Launch the installed CLI in a dedicated console, witness two intervals and observe one normal interrupt sequence |
| Chrome pairing, host channel, or reader | Preserve the separate registration, pre-navigation host and two synthetic HTTPS read checkpoints. Independently validate the reviewed extension and ZIP. The full read is subject to the synthetic trust precondition |
| GUI to controlled MIME | Use the reviewed test image and controlled receiver. Publish only closed progress and result fields. Keep native UIA and test-only DOM control options |

## Provenance and implementation

1. Preserve the package workflow path and restore the exact-source installer job. Accept legacy package receipts and future packages built by the official workflow on the stable branch. Bind the run, artifact, carrier, two SHA-256 digests, four outer archive entries and the manifest before Setup.
2. Combine the latest stock document controller with the scheduled, quiet, limited and manual worker operations. Keep separate terminal evidence for those operations. Retain the saved-order comparisons already delivered by PR #29.
3. Preserve the reviewed Chrome #10 and #11 source and input contracts, and the controlled GUI fixture, by exact reviewed revision and tree. The fixture checkouts stay isolated from the product and its packaging checkout. The Chrome cases select their reviewed package and Companion generation, while the GUI fixture compiles its own instrumented test image. Historical evidence remains attributed to its original product and fixture.
4. Keep all ordinary application, release packager and installer files identical to the #29 product. Do not retain local paths, account names, test logs, private inputs or real credentials.

## Verification

- Check source graph, file scope and exact historical tree identities. Confirm that the retained fixture commits remain reachable after retiring their branch names.
- Lint the workflow and parse PowerShell scripts. Run the existing synthetic Python, PowerShell and Node regressions for the changed carriers and inputs, including operation selection, exact document comparison and safe cleanup.
- Report source verification separately from Windows runtime qualification. This consolidation makes no new hosted dispatch and claims no new installation, sign-in, read, delivery or provider result.
