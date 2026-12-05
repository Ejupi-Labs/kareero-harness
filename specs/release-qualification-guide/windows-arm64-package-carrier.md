# Hosted Windows ARM64 package

## Scope

Produce the normal unsigned Windows ARM64 ZIP and its source and file digests from one reviewed public product commit. Use the existing hosted desktop workflow in manual package mode. Packaging runs as one job on the established Windows ARM64 runner. The existing pull request and ordinary manual desktop verification paths continue to run as before.

The operator supplies the full commit ID and its published same-repository branch. The checkout must match that exact commit before tests and again after packaging. The carrier revision is recorded separately from the product and packager revisions. The carrier accepts only the standard application identifier and uses a fresh GitHub-hosted user for the install smoke test.

## Plan

1. Validate the public source branch, commit syntax, runner architecture, clean checkout and standard app ID.
2. Run the existing Windows renderer and native gates in the selected checkout. Run `tools/package-windows.ps1` from that checkout so the desktop, CLI and Setup share the same source.
3. Check ZIP contents, the packager's reported digest and the embedded release manifest. Install to a fresh temporary program root on the runner. Check Setup's reported revision and application-data path, the installed desktop and CLI payload digests, and the installed CLI's version.
4. Upload that unchanged ZIP, its SHA-256 sidecar, the exact embedded release manifest, and a receipt with source IDs and the Setup and manifest digests. Download the artifact and recompute the inner ZIP digest for the handback.

## Acceptance

- An invalid commit, mismatched branch tip, nonstandard app ID or failed check prevents upload. Pull requests and manual runs without a package revision use the normal hosted desktop checks.
- One successful run yields one downloadable artifact. The inner ZIP, manifest, Setup and installed payload digests are bound to the reviewed checkout. The receipt contains only source IDs, filenames, hashes and test outcomes.
- The smoke establishes installer and CLI behavior on a fresh runner. Opening the desktop window, installing on an owner's device, and selecting a profile with existing data are separate checks.

## Dispatch and handback

After review, use the existing hosted desktop workflow and select the ref that contains the reviewed carrier. Supply `package_revision` and `package_branch`. The latter defaults to `main`. The product branch must point at the reviewed commit at checkout time.

The artifact is named `kareero-windows-arm64-<source-revision>-<run-attempt>`. Download it using the run ID and artifact name, check the ZIP against `archive.sha256`, and compare the receipt and `release.json` against the requested full commit. Keep the original ZIP intact for delivery.

## Replay a verified archive

The `archive-browser` manual mode selects one Windows ARM64 job in the same workflow. Supply the official successful package run ID, its artifact ID, the full product revision and the independently read SHA-256 of the inner product ZIP. Before download, confirm that GitHub associates the named artifact with that successful standard carrier run in the official repository. Download only that artifact ID with read-only Actions permission.

Check the four downloaded files and compare the exact inner ZIP hash with the dispatch digest before preparing the browser. Check out the reviewed public QA and read-only Companion revisions separately. Prepare the pinned Chrome for Testing distribution and locked Puppeteer tree under runner temporary storage. The QA checkout verifies the installer and manifest again, compiles its fixture-only libtest and runs the normal installed browser vector. The application and CLI binaries come from the original verified archive throughout.

The replay preserves the existing package and ordinary desktop modes. It reports its own outcome with the package run ID, artifact ID, product revision and ZIP hash. Browser evidence, temporary TLS trust and seeded data belong to the isolated QA run.

The `archive-browser-pairing` mode uses the same artifact verification, browser inputs and disposable Windows ARM64 runner. It delegates the pairing-only qualification to the pinned QA checkout and publishes its scoped receipt through the same job. This mode exercises installed Setup, live Chrome and Companion identity, exact CLI pairing and cleanup before any TLS work. Listing navigation and consent remain part of the full browser replay.

The `archive-browser-host-channel` mode selects `-HostChannelOnly` in the reviewed QA checkout. It reuses the same official artifact and browser inputs on the disposable runner, with the Rust toolchain for the synthetic seeder. The QA driver opens the Companion popup and exercises Stop before site permission or navigation. The carrier reports that scoped result separately from pairing-only and full reader replay. Verify the three mode selections with synthetic calls, and verify exact QA commit, tree and product ancestry at the configured checkout depth.
