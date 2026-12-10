# Proposed run procedure — Retained CV rendering

This is the contributor interface to implement after independent approval of the exact Spec Kit revision. All commands here are future qualification steps. This package records source inspection and acceptance design.

## Prepare the authorized candidate

1. Obtain the exact approved specification revision and the test authorization for the Windows ARM64 candidate. Identify the reviewed source SHA, checkout tree and exact installed package/manifest. Use the existing [Windows ARM64 installed procedure](../../tests/application-delivery/installed-mail.md#hosted-original-document-import). Start the installed desktop normally in the interactive disposable Windows account and retain its independent session, binary and token witness. Running a test executable against a synthetic store is a separate observation.
2. Supply the approved Writer installation or user-writable staged Writer, official MSI evidence, ARM64 Python, pinned decoder wheel and native DLL evidence. The driver uses staged inputs with no setup network operation. Confirm available enabled faces in the same profile. Resolve local paths from the run's descriptors. Use the [identity requirements](plan.md#technical-context) to withhold any unobserved prerequisite.
3. Build the locked native library tests from the exact candidate using the usual offline test entry point below. In the implemented test-only mode, the driver selects the exact synthetic campaign-material test and separate cold reader by name, creates isolated stores, and exposes verified saved CV copies and receipts after the producing process exits. Keep reviewed text expectations and source bindings in the case manifest. Neither an unbound export nor a previously generated file located by name can supply an input.

```powershell
cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib --no-run --message-format=json
```

## Capture and score evidence

Use the native ARM64 Python executable and the exact native test executable identified in the build output. In the planned driver command, the candidate record carries the installed desktop witness and image facts. The toolchain record identifies staged binaries and package preparation receipts. The case record supplies the independent synthetic text expectation, case selection and, for scored attempts, the frozen reference manifest. The driver remeasures the live tools and input. Provide new local evidence roots for separate invocations and carry forward immutable saved bindings when repeating or scoring. Paths are local operator variables.

```powershell
& $pythonArm64 -B tests/retained-cv/qualify_retained_cv.py --phase reference --candidate $candidateRecord --toolchain $stagedToolchain --fixture-executable $nativeTestExecutable --cases $reviewedCaseManifest --evidence $newReferenceEvidence
& $pythonArm64 -B tests/retained-cv/qualify_retained_cv.py --phase score --candidate $candidateRecord --toolchain $stagedToolchain --fixture-executable $nativeTestExecutable --cases $frozenCaseManifest --evidence $newScoredEvidence
```

Between phases, independent QA reconciles source text and measurements and Product Design inspects full reference pages. Freeze the exact reference with both decisions before scoring. Score both clean attempts per positive version and the entire [control matrix](plan.md#control-matrix). For the replacement and original retry, retain the first native version and first record and use the exact corresponding binding on each invocation.

The run command completes automated checks and records whether the evidence is ready for independent review, contains an unexpected result, or is incomplete. A driver-ready result cannot substitute for authorization to execute the run or final disposition. Independent QA verifies the approved criteria for the exact candidate, including negative controls and stage results. Product Design independently reviews the exact complete pages, the visible clip and the readable text alternative. Bind both reviewers' judgments to the candidate and check all [candidate acceptance items](acceptance.md).

If the run cannot start, retain the exact candidate intended, actually witnessed prerequisites, reason and last completed stage (or no observed stage). If it stops, retain the stage journal, failure or unavailability and the unqualified checks. Do not infer completion from an old output or earlier run. For each eligible future repeat use a fresh attempt and keep the prior record. A manual local observation can inform the record with exact evidence and its owner. Workflow dispatch, real-document use, transfer, submission and release each require separate authority. Give the authorized owners the sanitized evidence and the links for the independently approved specification revision, implementation PR and candidate-specific verification as they become available.
