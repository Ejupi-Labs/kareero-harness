# Implementation plan for a shared Linux desktop D-Bus runtime

[Specification](spec.md) · [Dependency findings](research.md) · [Qualification](quickstart.md) · [Tasks](tasks.md)

## Summary

Remove the desktop’s private D-Bus implementation at its dependency source and check the Linux package before archiving. Compare actual reader behavior and clean exit on matched installations. Keep build verification and spoken acceptance separate.

## Technical context

- Tauri, GTK3 and WebKitGTK 4.1, the locked Rust workspace and the Python 3 distribution builder. Linux ARM64 is the observed failure platform. Keep x86-64 Linux builds, macOS and Windows working.
- Drop the `vendored` feature from the pinned keyring dependency in [provider connections](../../src-tauri/crates/provider-connections/Cargo.toml). Retain the platform backends, synchronous Secret Service and Rust cryptography. Limit any lockfile change to edges actually removed by dependency resolution. Do not change the bundled SQLite choice.
- The normal build resolves `dbus-1` through pkg-config. Provision its development files explicitly for current Linux builds. Use GNU readelf from binutils to check the desktop bytes entering the Linux archive. Require a direct dependency on `libdbus-1.so.3` and reject defined `dbus_*` or `_dbus_*` dynamic symbols. Imported symbols are permitted. Require readable reports with an actual dynamic symbol table. Reject an unavailable tool, failed inspection or conflicting result. Keep existing ELF architecture checks.
- Inspect the locked release features and the installed process separately. A dynamic dependency alone cannot prove the absence of a second implementation. Record the actual mapped library identity. No changes to application data, launcher variables, screen reader settings, renderer semantics, browser protocol or public commands.

## Constitution check

The change addresses a reproducible packaged desktop compatibility risk with independently observable outcomes. Local records remain native-owned. No data migration, model connection, credential transfer or new privileges are required. Reinstall or roll back with normal tools in a disposable profile. Preserve the previous archive, failed control evidence and exact revisions. Require both implementation leads, architecture, design and independent QA against the final assembly, applicable tests and CI. Platform and release claims remain limited to measured results.

## Project structure and verification order

First retain stock observations and a package rejection test. Correct the dependency and provision current build environments. Enforce the byte check in [the packaging path](../../tools/distribution/package_unix.py), with isolated controls in [distribution tests](../../tests/desktop-distribution/). Check both Linux architectures where available, the provider suite, platform graphs and the ordinary launcher. Use the same controlled records for keyboard and spoken comparisons. Changes to historical build inputs require separate review. No persistent schema or external interface is introduced.
