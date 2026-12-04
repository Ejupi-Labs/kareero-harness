# Terminal setup in Linux and macOS distributions

## Scope

Include the existing `kareero-connection-secret` executable in the native Linux and Apple Silicon macOS packages. On Linux, the per-user installer exposes it in `~/.local/bin` through the active release. On macOS, the installed app includes it at `Kareero.app/Contents/MacOS/kareero-connection-secret`. The helper belongs to the same locked source build as the desktop. On macOS it receives an ad hoc signature before the enclosing bundle is signed and verified.

The terminal command uses the same local provider catalog and action ledger as Settings. It obtains an OpenAI API key through its existing hidden terminal prompt and stores it in the current user's system credential store. The guide identifies the catalog path, the required Secret Service session or Keychain, and the recorded connection ID and generation needed to disconnect. Terminal entry grants no model request and preserves the existing connection recovery behavior. This distribution change leaves platform prompts, native command semantics, provider transport and Windows packaging as they are.

## Implementation plan

1. Build the helper with the Unix release build. Add it to the Linux package manifest and validate its ELF architecture and bytes. Copy it into the signed macOS bundle from the same release output and validate the native Mach-O architecture.
2. Introduce a new Linux manifest format requiring the helper. Read the earlier closed manifest format when validating retained releases so an upgrade or rollback can reuse the existing installation. Check collisions before switching the active release. Resolve the helper through the same active-release link as the existing programs, so a rollback to a package without it exposes no stale helper executable. Keep connection data outside the installation.
3. Keep the newer archive and its published digest when updating. After a clean return to format 1, use the installer extracted from that verified format 2 archive to return to the newer release. The archive is the independent source of the manager for that operation. The manager checks the pinned retained manifest and payload before activation.
4. Document terminal setup, removal and the recovery command. Exercise package construction, installation and the hidden-input lifecycle using synthetic data and a disposable credential store context.

## Acceptance

- The Linux archive has the native helper and its exact digest. Missing, changed or wrong-architecture helpers fail validation. A normal per-user install makes the executable discoverable. Upgrade and rollback across both package formats preserve the active program set and existing app data. An unrelated executable at the intended entry point is preserved and blocks installation before activation.
- After a clean upgrade from format 1 to 2, the installed manager can roll back to the older release and the installer from the verified format 2 archive can restore the retained format 2 release. The helper resolves only while format 2 is active. The catalog and the synthetic credential survive both program switches, and explicit disconnection removes the credential. An altered retained manager is refused before activation without being executed.
- The Apple Silicon archive contains the expected helper bytes before signing. The helper is signed before the enclosing app, and the installed bundle passes signature verification. The terminal command can be found next to the executable from the installed app path.
- In a disposable account or credential-store session, run the installed helper on a synthetic key without echo, confirm the matching connection and vault item, then disconnect it. The item is absent afterward and neither the terminal output nor the catalog files disclose the key. Test the actual Linux Secret Service and macOS Keychain independently. Only a platform with an observed runtime result is marked as verified.
- Describe the tested macOS installed scope in the README and terminal guide. Report opening the installed app and rollback, the installed ARM64 helper's entry and disconnection, and the limit of Keychain evidence separately. The independent value read timed out and the app's own key read and request path remain unqualified by that test. Review both documents against the fixed results without inferring an error in the app.
