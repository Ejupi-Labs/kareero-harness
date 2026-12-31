# Connect OpenAI or Gmail from a terminal

On Linux and Windows, start in the app: **Settings → Connections**. Kareero asks for an OpenAI key or a Google client secret in a window of its own. The Linux window has not yet been checked in a built package. On macOS the app has no such window, so the terminal helper takes both secrets. The helper is also in the Linux package for those who prefer a terminal. The Windows package does not include it.

Use the helper as the same user who runs Kareero, after you have opened Kareero at least once. It writes connection metadata to the app's local catalog and places secrets in the system credential store. Use a desktop session with a Secret Service on Linux or an accessible Keychain on macOS.

On Linux:

```sh
helper="$HOME/.local/bin/kareero-connection-secret"
```

On macOS, use the actual installed app path. This example uses the user's Applications folder.

```sh
helper="$HOME/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret"
```

The helper finds the app's catalog, `provider-connections.sqlite3` in the app's data folder. On Linux that folder follows `XDG_DATA_HOME`: if you start Kareero with another value, set the same one for the helper. Add `--store /full/path/provider-connections.sqlite3` only for a catalog elsewhere. A folder which does not exist and another file name are refused.

In the Apple Silicon package check, the installed app opened normally and rollback succeeded. The installed helper
created a synthetic Keychain entry, and disconnection removed that entry. A separate Keychain value reader timed out.
The verifier restored the original Keychain preferences. Removal of the temporary Keychain file could not be
confirmed. The check leaves the app's own use of the stored key for a model request unverified.

## OpenAI

Choose a model identifier and enter the key only when the hidden prompt appears.

```sh
"$helper" add-openai --model MODEL_ID
```

## Gmail

Get a client ID first. In a Google Cloud project, [enable the Gmail API](https://console.developers.google.com/apis/library), then [create a client](https://console.developers.google.com/auth/clients) of the type **Desktop app**. Google shows the client secret in full only when the client is created, so keep it then.

```sh
"$helper" connect-gmail --client-id CLIENT_ID
```

At the hidden prompt, paste the client secret alone, or press Enter if you have none. If you paste two lines, the second one goes to your shell. The helper then opens Google in your browser and waits for 5 minutes. Press Ctrl+C to stop the sign-in; closing the terminal stops it too. If your terminal no longer shows what you type after you press Ctrl+C at a hidden prompt, run `reset`.

If your Google project is External and in Testing, Google ends the permission after 7 days, and you then connect Gmail again.

## Results, disconnection and recovery

Each command prints its result as JSON on standard output and a sentence on standard error. Settings lists a new connection after **Refresh status**. After a failure the sentence says what to do. Where Kareero cannot tell what happened, it prints the exact `acknowledge` command: review the current connections before you run it.

To remove a local connection and its stored secrets, use its ID and current generation from the setup result. This works for OpenAI and Gmail. It does not revoke the key at OpenAI or the permission in your Google Account.

```sh
"$helper" disconnect --id CONNECTION_ID --generation GENERATION
```

On Linux, Kareero first asks the password store to unlock. If it stays locked, nothing is removed and the connection stays saved.

After an interrupted operation, use `"$helper" status`. Inspect the current connections before acknowledging an unresolved request with `"$helper" acknowledge --request-id REQUEST_ID`. Start another change only after reviewing the outcome.

## Known limits

A pasted secret stays in the clipboard, and in its history if you keep one, until you clear it. Clear it after pasting. The system and the password library keep short-lived copies in memory which Kareero cannot wipe, and a crash dump taken at that moment can contain a secret. Kareero does not change your system's crash settings.

On Linux, if you roll back to an older Kareero without the terminal helper, verify the newer archive against its published SHA-256 again. Extract a fresh copy and run `./linux_install.py rollback` from the extracted directory to select the retained release with the helper. Your catalog and existing credential stay with your profile across both switches.

## Windows Chrome browser session

The Windows package reuses its verified installed CLI launcher as the registered Native Messaging host. Install **Kareero Companion** and pair once using the expected extension ID shown in Chrome. Run these commands from the installed program directory.

```powershell
.\kareero-cli.exe browser-session status
.\kareero-cli.exe browser-session pair EXTENSION_ID
.\kareero-cli.exe browser-session goals
.\kareero-cli.exe browser-session read GOAL_ID https://jobs.example
.\kareero-cli.exe browser-session read GOAL_ID https://jobs.example https://jobs.example/jobs/one
.\kareero-cli.exe browser-session receipt OPERATION_ID
.\kareero-cli.exe browser-session unpair EXTENSION_ID
```

Read either the current listing page or an exact visible destination on the same origin. After reviewing the printed goal and site, confirm in the CLI and choose **Attach this tab** in the extension popup. A verified result is stored locally against the goal and its observation ID. It can be read after closing Chrome. The receipt is separate from the ordinary listing inbox and campaign adoption. Unpair removes an unchanged registration for this host and leaves saved observations available.

The CLI supports same-origin navigation and bounded visible listing observations. This path does not invoke a model or move application data. A Chrome profile without an approved installed pairing cannot attach. [Native session specification](../../specs/browser-session-host/spec.md)
