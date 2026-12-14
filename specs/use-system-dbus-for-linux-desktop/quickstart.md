# Compare Linux desktop accessibility

Use ordinary non-root test accounts or disposable desktop sessions with no personal data. Use the [build prerequisites](../../README.md#run-from-source), a clean exact checkout, distribution D-Bus development files (libdbus-1-dev on Debian/Ubuntu or dbus-devel on Fedora), pkg-config and GNU binutils. Use the same OS, architecture, display server, GTK3, WebKitGTK 4.1, AT-SPI, D-Bus and reader versions for each side. Record all versions and the full stock and candidate revisions. Never reuse an existing browser registration.

## Build and package

Run these commands separately on stock and candidate in clean checkouts. Set `OUT` to a new absolute output directory outside each checkout.

```sh
git rev-parse HEAD
pkg-config --modversion dbus-1
cargo tree --manifest-path src-tauri/Cargo.toml --locked -p kareero -e normal,build,features -i libdbus-sys
python3 -B -m unittest discover -s tests/desktop-distribution -p 'test_*.py' -v
python3 tools/distribution/package_unix.py --product "$PWD" --output "$OUT"
cargo test --manifest-path src-tauri/Cargo.toml --locked --workspace
```

Record the archive hash and verify its manifest. Run `readelf --wide --dynamic` and `readelf --wide --dyn-syms` on the extracted desktop. On the candidate expect one direct system D-Bus dependency, no defined D-Bus implementation exports and no vendored D-Bus edge in the release graph. Confirm that the distribution checker refuses the extracted stock executable, a missing dependency, an extra implementation symbol, absent inspection tools and invalid output. In a separate clean build environment without the D-Bus development package, confirm a clear missing-dependency failure. No failed case may produce a distributable.

## Installed comparison

1. In a disposable desktop with a working audio path, start the reader and focus a known GTK button. Check its name, spoken text and normal close. Repeat with a button in a WebKitGTK 4.1 page. If either control fails, retain the failure and fix the environment before attributing a failed reader test to the app.
2. Use [ordinary Linux installation and recovery](../../tools/distribution/linux-install.txt). Record executable and package hashes and confirm the expected desktop process. Without changing the loader, record the distinct mapped D-Bus library paths and file identities for that process. Confirm one distribution library on the candidate. Keep a separate record for each launch.
3. In separate clean sessions start with the reader active, connect it after Today opens, and start without any assistive subscriber. In each, use the keyboard to reach Today, Settings, Create a goal and Save goal. Use a synthetic title. Close normally, wait for exit, reopen with the same data and verify the saved goal. Record exit and scope on failure. A detached test window or killed process cannot satisfy this check.
4. Follow the [paired listing instructions](https://github.com/Ejupi-Labs/kareero-harness/issues/41) with a unique synthetic browser observation and matching manual listing. Keep both records linked to the intended goal, keep the other goal separate and record the original receipts. Open the Agent session and search saved vacancies locally. Use a title shared by the two records, inspect each result and go Back. Repeat after a clean restart. Search for an absent title, then exercise a recoverable read failure with a controlled unavailable source in an isolated fixture. Reinstate that same unchanged source before retry. Do not repeat a transfer or save to simulate recovery.
5. Match each keyboard action to visible focus, accessible name, status event and actual reader utterance. Confirm the source, count, selection, return, loading, no-result and retry cases in [US2](spec.md#us2--find-the-intended-record-by-ear-p1). Capture lock or unavailable keyring behavior with synthetic tests. No model, live account, application or employer interaction is needed.
6. Verify the previous and replacement installation can reopen the same controlled records. Recheck all original identities, payloads and counts. Remove only the test pairing and finish with the normal close path. Report the actual result separately for each platform and each evidence type. A synthetic event, a speech service request, a headless display or a package check alone cannot certify the ordinary spoken journey.

## Isolated browser receiver check

Run the browser-pairing tests with `KAREERO_TEST_LISTING_HOST` set to the built Linux listing host. The pairing fixture uses that executable as a placeholder for every archive program. Execute the receiver only through its registered browser protocols. Observe both desktop and CLI package checks on the captured files, including their bytes, product, revision and default feature selection, without asking the receiver to answer desktop-only commands. Keep the desktop D-Bus inspection assertion and all registration, transfer, storage and removal checks.

Keep the distribution tests of verifier behavior intact. The ordinary package build must still execute the checks on the actual desktop and CLI. The focused pairing fixture cannot qualify a release.
