# Why share the Linux D-Bus implementation?

The stock ARM64 desktop at `ff4febfde1b317bfef4c4fb49151dbb6748500d6` exported 534 D-Bus symbols from the program. A preceding failure on `f3d398eed54caf92e1146893743696077ea8c55e` included embedded D-Bus dispatch, the ATK bridge, AT-SPI and a system D-Bus allocation in one stack. The newer desktop also exited on signal 11 in a paired observation. Its exact failing stack was unavailable. The older result motivates a controlled comparison and cannot establish the cause of every exit.

The locked graph includes keyring 3.6.3 → dbus-secret-service 4.2.0 → dbus 0.9.12 → libdbus-sys 0.2.7. The vendored feature selects a static implementation. Without that feature the locked binding asks pkg-config for the distribution library. The GTK stack uses that library already. Preserve Secret Service, the existing encryption choice and Apple and Windows native services. No replacement credential store is needed.

Disabling accessibility excludes the affected user. A preload override changes the invocation being tested. Hiding exported names still leaves two implementations in the process. A single distribution implementation has a direct package check and can be observed at runtime with the normal launcher. The [verification guide](quickstart.md) also requires the end-user check.
