# Connect OpenAI from a terminal

Use the terminal helper as the same user who runs Kareero. It writes connection metadata to the app's local catalog and places the key in the system credential store. Open a terminal with an unlocked Secret Service session on Linux or an accessible Keychain on macOS.

On Linux, use the data home selected for the installed app.

```sh
helper="$HOME/.local/bin/kareero-connection-secret"
store="${XDG_DATA_HOME:-$HOME/.local/share}/com.ejupilabs.kareero/provider-connections.sqlite3"
```

On macOS, use the actual installed app path. This example uses the user's Applications folder.

```sh
helper="$HOME/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret"
store="$HOME/Library/Application Support/com.ejupilabs.kareero/provider-connections.sqlite3"
```

In the Apple Silicon package check, the installed app opened normally and rollback succeeded. The installed helper
created a synthetic Keychain entry, and disconnection removed that entry. A separate Keychain value reader timed out.
The verifier restored the original Keychain preferences. Removal of the temporary Keychain file could not be
confirmed. The check leaves the app's own use of the stored key for a model request unverified.

Choose a model identifier and enter the key only when the hidden prompt appears. This saves the connection locally. Settings lists the result after refresh.

```sh
"$helper" add-openai --store "$store" --model MODEL_ID
```

To remove the local connection and its stored key, use its ID and current generation from the setup result or current connection inventory.

```sh
"$helper" disconnect --store "$store" --id CONNECTION_ID --generation GENERATION
```

After an interrupted operation, use `"$helper" status --store "$store"`. Inspect the current connections before acknowledging an unresolved request with `"$helper" acknowledge --store "$store" --request-id REQUEST_ID`. Start another change only after reviewing the outcome.

On Linux, if you roll back to an older Kareero without the terminal helper, verify the newer archive against its published SHA-256 again. Extract a fresh copy and run `./linux_install.py rollback` from the extracted directory to select the retained release with the helper. Your catalog and existing credential stay with your profile across both switches.

## Windows Chrome browser session

The Windows package reuses its verified installed CLI launcher as the registered Native Messaging host. The separately packaged **Kareero Browser Session** extension is required. Pair only the extension ID shown by Chrome in the dedicated test profile. Run these commands from the installed program directory.

```powershell
.\kareero-cli.exe browser-session status
.\kareero-cli.exe browser-session pair EXTENSION_ID
.\kareero-cli.exe browser-session goals
.\kareero-cli.exe browser-session read GOAL_ID https://jobs.example
.\kareero-cli.exe browser-session read GOAL_ID https://jobs.example https://jobs.example/jobs/one
.\kareero-cli.exe browser-session receipt OPERATION_ID
.\kareero-cli.exe browser-session unpair
```

Read either the current listing page or an exact visible destination on the same origin. After reviewing the printed goal and site, confirm in the CLI and enter its session code through **Attach this tab** in the extension popup. A verified result is stored locally against the goal and its observation ID. It can be read after closing Chrome. The receipt is separate from the ordinary listing inbox and campaign adoption. Unpair removes an unchanged registration for this host and leaves saved observations available.

The CLI supports same-origin navigation and bounded visible listing observations. This path does not invoke a model or move application data. A Chrome profile without an approved installed pairing cannot attach. [Native session specification](../../specs/browser-session-host/spec.md)
