# Qualify retained CV rendering

This contributor procedure covers native Windows ARM64 evidence for the three synthetic, photo-free CVs in the [ordered expectations](expectations.md). Use it on the authorized exact implementation candidate. Review the [qualification plan](../../specs/qualify-retained-cv-rendering/plan.md) and [candidate acceptance checklist](../../specs/qualify-retained-cv-rendering/acceptance.md).

## Prepare the runner and candidate

1. Use the existing `windows-11-arm` runner and a disposable interactive standard user. Record its SID and session in restricted evidence. Start Kareero using the approved installed launcher in that session and leave its visible payload open. Have an independent witness verify the launcher-to-payload relationship, launcher and payload identities, native architecture, user/session and medium non-elevated token. Record the payload PID and UTC Win32 FILETIME start identity. In PowerShell, `(Get-Process -Id $desktopPid).StartTime.ToFileTimeUtc()` reads the latter. Follow the [installed desktop process procedure](../application-delivery/installed-mail.md#hosted-original-document-import).
2. Supply the verified standard ARM64 package ZIP, its separate `release.json` and the `hosted-windows-package-v1` package receipt. The driver's `packageVersion` for the installed launcher and payload comes from the digest-bound manifest's `productVersion`. The installed Rust launcher can lack a PE version resource. Its ARM64 machine, byte count and SHA-256 must match the packaged setup executable pinned by the receipt, and the payload is checked against its own manifest pin. Identify the exact source SHA and checkout tree. Retain the specification acceptance, both implementation leads' reviews and the Architecture assessment for the exact combined change. Record Windows image label and version from its runner inventory with an independent witness. Read the OS build and update revision from the same runner. The driver remeasures the checkout, package, running desktop and build.
3. Build the locked native library tests from that checkout. Use the native test executable from the Cargo JSON artifact with `profile.test` true. Record its digest and original build provenance separately from the installed desktop. Keep the executable, build output and all descriptor and evidence directories outside the checkout.
4. Supply an approved working Writer 26.8.3 ARM64 installation or stage accessible to the ordinary user, its official MSI and an attributable preparation receipt. Record the real `soffice.com` and rendering images, normally including `soffice.bin`. Close existing Writer instances normally before qualification. The conversion job holds and measures the launcher and renderer processes and will withhold disposition when live identities or owned-tree cleanup cannot be observed. [Writer official checksum](https://download.documentfoundation.org/libreoffice/stable/26.8.3/win/aarch64/LibreOffice_26.8.3_Win_aarch64.msi.mirrorlist)
5. Use native ARM64 Python 3.11 or later with `-B`. Verify the official pypdfium2 5.15.2 ARM64 wheel against the pinned checksum in the plan. Unpack its `pypdfium2` and `pypdfium2_raw` directories exactly into a dedicated user-readable stage. Keep the wheel available and the stage free of cache files or package additions. The driver compares the staged members with the wheel and measures the loaded DLL separately. [pypdfium2 files](https://pypi.org/project/pypdfium2/5.15.2/#files)
6. Record the enabled regular and bold files for the intended profile and any expected fallback files. Supply each file SHA-256, zero-based face index and PostScript face name. The driver compares embedded TrueType outlines and horizontal metrics against the local same-user inventory, binds actual embedded fonts to the text runs and checks the configured faces against the enabled font styles. A configuration with unresolved or ambiguous face attribution stays incomplete. An explicitly approved substitution uses its own reference and full scored matrix. [Configuration requirements](../../specs/qualify-retained-cv-rendering/plan.md#technical-context)

```powershell
cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib --no-run --message-format=json
```

## Local input records

Write UTF-8 JSON files with absolute local paths. Keep them restricted. Use the exact evidence recorded by the authorized operators and reviewers. The driver measures data again and holds any missing or conflicting observation. Roles refer to actual independent people, and their external evidence records must be retained for handoff.

| Record | Fields |
| --- | --- |
| Candidate | `specification` with the approved specification SHA, `revision` and `tree` with the candidate Git identities, `package`, `manifest`, `packageReceipt`, `installedRoot`, `implementationAuthor`, `image` with `label`, `version`, integer `build` and integer `ubr`, `ordinary` with `sid` and integer `session`, `desktop` with integer `pid` and integer `started`, and `decisions` as described below. |
| Toolchain | `msi`, `soffice`, `renderers` as an array of the other actual rendering executable paths, `wheel`, `decoderRoot`, `fontRoles` keyed by `regular`, `bold` and any `fallback-…` role. Each face pin has `sha256`, integer `faceIndex` and `postscript`. Include the `preparation` decision with role `writer-preparer` and the independently approved `substitution` decision when applicable. |
| Decision | `role`, `witness` identifying the actual reviewer in restricted evidence, `at` as UTC `YYYY-MM-DDTHH:MM:SSZ`, `subject` as the exact revision or digest below, `outcome` as `met`, `failed` or `unobserved`, `evidenceSha256` for the retained external record, `checks` as an object keyed by the required check names, and `findings` as an array. A positive disposition has all checks `met` and no unresolved findings. A failed or unobserved decision names its gap. |

The initial candidate decision keys are `specification`, `lead-one`, `lead-two`, `architecture`, `runner` and `desktop`. Their roles are respectively `independent-qa`, `lead-one`, `lead-two`, `architecture`, `runner-observer` and `desktop-observer`. Initial candidate and tool decisions use an empty `checks` object. The project keeps the detailed review and observation in the digest-bound external records.

| Decision | Exact subject |
| --- | --- |
| Specification | The accepted Git revision `38e62fb0cd179f3e83aabd4d2c87f437fa3b0f98`. |
| Both leads and Architecture | Canonical JSON digest of `{specification, revision, tree, package, manifest, productVersion, fixture}`. The package and manifest values are `{bytes, sha256}`. The fixture value is `{source, tree, executable}`, where `source` is the candidate SHA and `executable` is `{bytes, sha256}`. |
| Runner | Canonical digest of `{candidate, image, ordinary}`. Here `candidate` is the leads' subject digest. Use the candidate's exact `image` and `ordinary` objects. |
| Desktop | Canonical digest of `{candidate, desktop, launcher, payload, ordinary}`. Here `candidate` is the leads' subject digest, `desktop` and `ordinary` are the corresponding candidate objects, and `launcher` and `payload` are the actual executable SHA-256 values. |
| Writer preparation | Canonical digest of `{msi, images}`. The MSI value is `{bytes, sha256}`. The images object is keyed by lowercase basename and each value contains `{bytes, sha256, machine, versions}`. Machine is `ARM64`. Versions contains two integer arrays ordered as file and product version, each with major, minor, build and revision. |
| Font substitution | Canonical digest of `{candidate, enabledFonts, fontConfiguration}` with role `independent-qa`. Use the digest of the complete public candidate identity, the measured face records keyed by role, and `substitution` as the configuration name. The face records include `bytes`, `sha256`, `family`, `style`, `version`, `postscript` and `faceIndex`. |

For a record subject, save the described object to a local JSON file and run the canonicalization below from the repository root. For a review of an existing `result.json`, hash its exact bytes with `Get-FileHash -Algorithm SHA256` and lowercase the digest.

```powershell
& $pythonArm64 -B -c "import json,sys; from pathlib import Path; sys.path.insert(0,'tests/retained-cv'); import qualify_retained_cv as q; print(q.key(json.loads(Path(sys.argv[1]).read_bytes())))" $subjectRecord
```

## Capture, freeze, score and review

Use a fresh external evidence directory for each command. Initialize the first cases descriptor to the empty JSON object `{}`.

```powershell
$driver = 'tests/retained-cv/qualify_retained_cv.py'
& $pythonArm64 -B $driver --phase reference --candidate $candidateRecord --toolchain $stagedToolchain --fixture-executable $nativeTestExecutable --cases $referenceCases --evidence $referenceEvidence
& $pythonArm64 -B $driver --phase propose --cases $regionCases --evidence $referenceProposal
& $pythonArm64 -B $driver --phase freeze --cases $freezeCases --evidence $frozenReference
& $pythonArm64 -B $driver --phase score --candidate $candidateRecord --toolchain $stagedToolchain --fixture-executable $nativeTestExecutable --cases $scoreCases --evidence $scoredEvidence
& $pythonArm64 -B $driver --phase review --cases $reviewCases --evidence $finalEvidence
```

1. **Capture.** The driver creates a new native store scoped to the synthetic campaign. It calls the existing native test to review and explicitly save the three generated CVs. Each read starts a new native test process and reconciles the native goal, review operation, file version, filename, byte count and hash. The evidence includes the exact retained DOCX bytes. Preserve the reference run and its restricted native store for scoring.
2. **Propose.** For `$regionCases` supply `referenceRun`, `referenceRunSha256` of its `result.json` and `regions` keyed by each specimen, then string page number, then landmark. A landmark contains the exact `text` locator and `rect` as four top-left MediaBox point coordinates `[left, top, right, bottom]`. Use the full images, per-page run rectangles and exact ordered text to locate the independently checked regions. [Synthetic expectations](expectations.md)

   | Specimen and page | Landmark keys |
   | --- | --- |
   | `short` 1 | `title`, `label`, `accent`, `final`, `clip-interior` |
   | `flowing` 1 | `title`, `label`, `label-content`, `page-one-end` |
   | `flowing` 2 | `page-two-start`, `preceding`, `final` |
   | `replacement` 1 | `title`, `label`, `accent`, `final` |

   For example, the `page-one-end` locator is the entire line `I logged the last batch for the morning shift.`. Set the rectangle from the measured clean raster after reconciling the exact saved source. For `clip-interior`, use the locator `café` and a rectangle at most 8 × 10 pt, strictly inside the accent-line rectangle and over interior strokes of the named word.
3. **Freeze.** Independent QA reconciles the reviewed source, page text, geometry, tool identities and every rectangle. Product Design inspects full pages at page-fit and native raster size and confirms the readable ordered text alternative. The proposal's `result.json` supplies the exact subject SHA and the `requiredQa` and `requiredProductDesign` check lists. For `$freezeCases` supply `referenceRun`, `proposal`, `proposalSha256` and `decisions` keyed by `independent-qa` and `product-design`. The two independent decisions cover that same proposal after its creation. When placement or legibility differs from the accepted expectations, retain the result and obtain review of any required fixture adjustment before scoring.
4. **Score.** For `$scoreCases` supply `referenceRun`, `frozen` and `frozenSha256`. The paths identify the original capture and the freeze directories. The driver remeasures the configuration, reopens the original native store and verifies the freeze and exact evidence before running the scored matrix. It refuses replacement bytes under the original tuple, scores the replacement with its own freeze, and retries the original after the replacement. Compare the paired normalized text, boundary lines, dimensions, frame, landmark masks and canonical RGB hashes. Keep each PDF's own SHA and record a container-only difference when the page measures remain equal.
5. **Review.** For `$reviewCases` supply `scoredRun`, `scoredRunSha256` and `decisions` keyed by `independent-qa` and `product-design`. Use the scored result's `reviewChecks` keys. QA checks the exact candidate, all repeat and control receipts, applicable UX, test and security evidence, and any discrepancies. Product Design compares every positive full page and the full clip page with their exact clean counterparts. For a defect, give the page number, landmark, point rectangle, expected appearance, observed difference and disposition in the attributed evidence record. Check the same page text alternative and note where it preserves information in the clip. Review both clean and changed artifact hashes and use the explicit stage and missing prerequisite when a page is unavailable. [Candidate acceptance checklist](../../specs/qualify-retained-cv-rendering/acceptance.md)

## Read and retain evidence

A capture, proposal or freeze has its own readiness disposition. Scoring produces `review-ready` only after all automated checks, both clean attempts per version and every named control have the expected outcome. An expected control detection carries a failed or withheld inspection. `qualified` requires the paired independent candidate decisions. A substitute qualification leaves Times New Roman open.

`failed` and `incomplete` exit with status 2. Check `result.json` for the stopped stage, last completed checkpoint, unobserved stages and unqualified scope. The numbered journal retains cases interrupted before a final receipt can be written. Keep the original root if a process or review is interrupted and make a fresh root for a new authorized attempt. An uncertain conversion cleanup blocks further attempts in that session. For an unexpected repeat difference, retain both cases and obtain a newly reviewed qualification.

The append-only journals and result files use bundle-relative references and exact digests. The restricted directories hold native stores and byte readbacks, raw process and filesystem identities, approval receipts, writable Writer profiles, conversion output and diagnostics. Keep them private. Reconcile all artifact references and check the sanitized manifest before the authorized handoff. The stored DOCX tuple remains the document identity for any later selection. The inspection PDF, images and review records are qualification evidence.

## Repeat portable checks

```sh
python -B -m unittest discover -s tests/retained-cv -v
```

With Poppler's `pdftotext` and `pdftoppm` available, the tests generate synthetic PDFs, run the real control transformations, extract ordered text and rasterize every page to exercise the driver comparisons. Portable tests also exercise PDFium text and font grouping with standard-library ctypes pointers, fresh and stale output, failure, timeout, interruption, source replacement, repeat evidence and fail-closed platform checks. Native process, library and effective-font observations require the authorized Windows ARM64 run.

Run the exact `campaign::tests::same_name_retained_cvs_survive_the_writer_exit` library test for the native synthetic save, cold read and retry regression. Preserve the two-occupation generated-letter and `generated_material_is_found_after_the_writer_process_exits` coverage.
