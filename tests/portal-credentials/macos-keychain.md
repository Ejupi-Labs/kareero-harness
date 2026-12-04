# Portal passwords on macOS

## Custody and inputs

Run on an Apple Silicon test host under a disposable local user with a logged-in Keychain session. Use a user dedicated to this run while the temporary Keychain is active. Start from the approved full source pin in a clean checkout. Use a private, external Cargo target directory and keep test receipts there or in the private evidence inventory.

The verifier builds the normal CLI with a fresh qualification identifier for both its app profile and its OS-store service. It snapshots the user's Keychain preferences, creates and unlocks a temporary file Keychain, and verifies that the temporary file is the only user search entry and the default. The temporary password stays inside the verifier process through the native file-Keychain API. The verifier generates portal passwords in memory and sends them only after the PTY disables echo. [Apple file Keychain API](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)

## Verify the pinned source build

From the exact checkout, set `source_pin` to the approved full Git commit and `portal_target` to the private target directory. Use the same user for these commands.

```sh
npm ci
npm run build
python3 tests/portal-credentials/qualified_unix_terminal.py \
  --expected-commit "$source_pin" \
  --target-dir "$portal_target" \
  --disposable-macos-session
```

The test adds and reads a synthetic account, disables and re-enables it, replaces its password and checks that the retired slot was removed. It verifies removal cancellation, confirmed removal, empty inventory, and refusal of redirected input. The product checks exact slot absence against the OS store. The verifier retains only the status of the terminal exercise and whether the synthetic passwords appeared in captured output.

After the exercise, verify that the original default and ordered search list returned and that the owned temporary file was deleted. The verifier keeps the temporary file if it cannot verify restoration or file identity. If the run is interrupted before cleanup, retain its incomplete receipt and hand the disposable session to the test owner for cleanup. Keep preferences, paths, transcripts and the temporary Keychain outside the shared report. Record the source commit, CLI SHA-256, macOS version, architecture, lifecycle status and cleanup status separately.

## Installed route

The packaged command is `Kareero.app/Contents/MacOS/kareero-cli portal-passwords` followed by one of the supported verbs. A source build with the qualification identifier establishes the local CLI and real Keychain behavior. Installed qualification requires a separate run of the exact packaged CLI in a disposable user and temporary Keychain, tied to the package and CLI digests.
