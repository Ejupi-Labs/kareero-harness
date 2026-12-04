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
The verifier restored the original Keychain preferences and kept the temporary Keychain file because its identity
could not be confirmed. The check leaves the app's own use of the stored key for a model request unverified.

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
