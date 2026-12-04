# Run the installed Chrome vector from an existing package

Use a fresh GitHub-hosted Windows ARM64 user with Node 24.18.1, the standard Kareero app ID and an unused Chrome profile. The reviewed QA adapter and the native test seeder are separate inputs to this run. Keep both out of the four-file product artifact. Obtain the reviewed inputs before scheduling the job.

## Input staging

| Input under the runner temporary directory | Check before use |
|---|---|
| Downloaded product artifact | Four files from the successful package run. Match the exact public product revision, inner ZIP SHA-256, and identical internal and external `release.json`. |
| `chrome-win64/chrome.exe` and its distribution files | Chrome for Testing 151.0.7922.47 win64. The official ZIP SHA-256 is `fc77bb98b550b7da23b14edfa282b59a022e7fdb075ac7625d2a5152ceb22396`. The PE is x64. Report the browser version and platform measured by the adapter. |
| `puppeteer` | Install the reviewed lockfile with `npm ci --ignore-scripts`. Its pinned `puppeteer-core` 25.4.0 exposes the Chrome extension APIs used by the adapter. |
| `companion.zip` | Reviewed public Companion revision `773b16cfe8128c2d4133d0a33ef9aa014706514f`, exact SHA-256 `59d5d4f60933a11faeb9bc10cf812968753bd1ec5c1a9fe913e1f29e2bc6677f`. Build it with that revision's approved listing reader packager. The driver validates the popup declared by the verified archive. |
| `fixture-cert.pem` and `fixture-key.pem` | Certificate and matching leaf key for `workshop.example`. The disposable runner user already trusts the QA test issuer. Keep the key inside that run. Use the QA listener on loopback HTTPS port 443. |
| `kareero_lib.exe` | ARM64 libtest binary compiled from the public product revision plus the reviewed test-only exporter. Record the composition commit and exact binary SHA-256. |

[Puppeteer browser compatibility](https://pptr.dev/supported-browsers) · [Chrome for Testing distribution](https://github.com/GoogleChromeLabs/chrome-for-testing#supported-platforms)

## Build just the test seeder

Use the isolated QA composition on the same product source recorded in the package manifest. Install the locked frontend dependencies and build their assets for Tauri's test compilation. From that checkout use:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib --no-run --message-format=json
```

Select the one compiler artifact whose `target.name` is `kareero_lib`, `profile.test` is true and `executable` is present. Stage those executable bytes as `kareero_lib.exe` and record their SHA-256. The adapter runs only the exact ignored fixture test and validates its single successful marker. The release ZIP remains intact.

## Install and exercise that archive

1. Recompute the inner ZIP digest and compare it with `archive.sha256` and `package-receipt.json`. Compare the external `release.json` byte for byte with the embedded entry. Confirm the same product revision in the manifest and receipt. Confirm the Setup, desktop and CLI pins.
2. With the verified inputs under the runner temporary directory, run `tests/hosted-desktop/prepare-installed-chrome-config.ps1 -InputRoot $inputs -SeederSha256 $seedSha`. Assign the returned config path to `KAREERO_QA_CHROME_CONFIG`. Resolve missing inputs before scheduling the browser run.
3. Extract the original ZIP while preserving its files. Install with ordinary Setup using `install --root` and a new direct child of LocalAppData named `KareeroPackageTest-` followed by a GUID in `N` format. Compare Setup's installed revision and app-data identity to the manifest and verify the installed desktop and CLI payload hashes in `releases/<revision>`.
4. Invoke `tests/hosted-desktop/installed-chrome-reader.ps1 -InstalledRoot $installedRoot -SourceRevision $sourceRevision -ArchiveSha256 $archiveSha`. The adapter uses live Companion identity and the two pinned HTML fixtures, then reports its nine outcomes and cleanup separately. Keep the product package and browser outcome as independently recoverable records.

Allow only the synthetic origin in Chrome. An unavailable prompt or focus is an incomplete browser measurement. Keep the test issuer and owned files scoped to the disposable runner.
