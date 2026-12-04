# Guided search interface preflight

The target is the ordinary desktop on Ubuntu 26.04 x86-64. The app commit and tree are fixed in the [specification](../../specs/linux-webdriver-guided-desktop/spec.md).

Prepare the installed Linux program with the Unix release packager from that product checkout. Build the fixture executable from a separate checkout at the same commit using [the existing native fixture staging entry point](../linux-native-model/stage.py) and Cargo's locked release build of `kareero-native-guided-qualification`. Use the existing [Linux WebDriver build contract](../linux-desktop/build.py) for the official tauri-driver 2.2.0 crate and the matching Ubuntu WebKit driver and library. Record the program, fixture, driver and library SHA-256 values before runtime. The ARM64 native-driver control uses the same UI steps and reports its own architecture and transport.

The previously qualified x86-64 runner used the Ubuntu 26.04 amd64v3 packages at version `2.52.6-0ubuntu0.26.04.2`. Its native driver SHA-256 was `8f7770ae306427eacb4b677199758ac6333ee73117630d6c1e72c29dfee7743a` and its mapped library SHA-256 was `1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb`. Confirm the actual bytes. The base amd64 build of the same version has different digests.

Run in an ordinary-user scope with a fresh HOME, XDG data/config/cache/runtime directories, a private PID/IPC/mount/network namespace and only loopback up. Record the outer network namespace inode before entering the scope. Mount a private X11 socket directory and use a fresh display. The installed app belongs in a separate release directory under the private XDG data directory. Leave `com.ejupilabs.kareero` absent before seeding. Use short paths for WebKit's Unix sockets.

From the verifier checkout, in the prepared scope:

```bash
export DISPLAY=:79
export PYTHONPATH="$PWD/tests/linux-guided-model"
bash tests/linux-webdriver-guided-desktop/display.sh \
  /usr/bin/python3 -B tests/linux-webdriver-guided-desktop/preflight.py \
  --outer "$OUTER_NET_INODE" --app "$APP_ELF" --app-sha "$APP_SHA" \
  --seed "$FIXTURE_ELF" --seed-sha "$FIXTURE_SHA" \
  --driver "$TAURI_DRIVER" --driver-sha "$TAURI_DRIVER_SHA" \
  --native /usr/bin/WebKitWebDriver --native-sha "$NATIVE_DRIVER_SHA" \
  --webkit-sha "$WEBKIT_LIBRARY_SHA" --accessibility
```

A complete record requires the interface PASS with zero model POSTs and the subsequent display handback. Only the closed receipt and artifact identities are suitable for publication. The store, surrounding logs and any private debugging trace stay with the operator. This procedure uses no model and selects no hosted job.

The separate hosted carrier builds that package once. It first runs the interface procedure in its own scope. Only an exact admitted receipt enables the pinned model download and the live run, in a fresh scope with the same installed ELF and a new fixture identity. The live phase uses the ordinary model controls and the existing request, durable result and release-checker contract. A local controlled transport is solely a driver calibration. The workflow retains no uploaded artifacts.
