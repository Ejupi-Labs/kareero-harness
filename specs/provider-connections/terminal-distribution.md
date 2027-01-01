# Terminal setup in Linux and macOS distributions

## Scope

Include the existing `kareero-connection-secret` executable in the native Linux and Apple Silicon macOS packages. On Linux, the per-user installer exposes it in `~/.local/bin` through the active release. On macOS, the installed app includes it at `Kareero.app/Contents/MacOS/kareero-connection-secret`. The helper belongs to the same locked source build as the desktop. On macOS it receives an ad hoc signature before the enclosing bundle is signed and verified.

The terminal command uses the same local provider catalog and action ledger as Settings. It obtains an OpenAI API key through its existing hidden terminal prompt and stores it in the current user's system credential store. The guide identifies the catalog path, the required Secret Service session or Keychain, and the recorded connection ID and generation needed to disconnect. Terminal entry grants no model request and preserves the existing connection recovery behavior. This distribution change leaves platform prompts, native command semantics, provider transport and Windows packaging as they are. [Connecting from the terminal](#connecting-from-the-terminal) describes the later change to what the helper does.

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

## Connecting from the terminal

The helper connects and disconnects both OpenAI and Gmail, through the same native
steps and [outcomes](contracts/native-connections.md#outcomes-of-a-new-connection)
as Settings.

- `add-openai --model ID` and `connect-gmail --client-id ID`. At the Google prompt,
  Enter alone means there is no client secret.
- `disconnect` accepts OpenAI and Gmail connections and reads the kind from the
  saved list.
- `--store` is optional. The default is `provider-connections.sqlite3` in the data
  folder the app uses. A path whose folder does not exist, or whose file has
  another name, is refused before any prompt, with nothing created.
- One order: is another change open, can the password store save, prompt, start.
  A busy helper and a missing store never prompt.
- The secret is read before the operation is recorded, so ending the program at
  the prompt leaves no marker. Once `add-openai` or `connect-gmail` has what it
  asked for, Ctrl+C, and on Linux and macOS the hang-up and terminate signals, no
  longer end the program. `add-openai` finishes its save. A Gmail sign-in is
  stopped as soon as it waits for Google, and the marker is cleared. Nothing is
  saved before consent. Before the prompt is answered, these signals end the
  program as before.
- On Linux and macOS the browser is started outside the helper's process group, so
  Ctrl+C or closing the terminal does not reach it.
- A result which cannot be written to standard output is still checked against the
  saved list and its marker cleared, and the sentence says so.
- The machine-readable JSON stays on standard output as it is. Sentences go to
  standard error.
- After a clear failure the helper prints its sentence and clears its own marker.
  After `unavailable` or `connection_changed` it prints the `acknowledge` command
  with its own ID while that ID is still marked, and after `busy` with the ID
  that `status` reports. While another change is still in progress it prints no
  command. The command names the program as it was run, and the store when one was
  given or when the data folder came from `XDG_DATA_HOME`.
- `disconnect` with an ID which is not in the saved list changes nothing.
- A model name or a client ID which cannot be used is refused before any prompt.

| Case | Sentence |
| --- | --- |
| OpenAI prompt | OpenAI API key (input hidden): |
| Google prompt | Google client secret (input hidden, press Enter if you have none): |
| Connected | Connected. In Kareero, open Settings, then Connections, and choose Refresh status. |
| Disconnected | Disconnected. In Kareero, open Settings, then Connections, and choose Refresh status. |
| Data folder missing | Kareero has no data folder at PATH. Open Kareero once as this user, then run this command again. If Kareero is started with another XDG_DATA_HOME, set the same value here. Nothing was saved. Only Linux shows the XDG_DATA_HOME part. |
| Wrong file name or a relative path | The store must be the file provider-connections.sqlite3 in Kareero's data folder, given as a full path. Leave out --store to use the usual place. Nothing was saved. |
| Unusable model name | That model name cannot be used. Copy the model's identifier and run the command again. Nothing was saved. |
| Unusable client ID | That is not a Google client ID. A client ID ends in .apps.googleusercontent.com. Copy it again and run the command again. Nothing was saved. |
| Unusable ID or generation | That is not an ID Kareero uses. Copy it again. Nothing was changed. |
| No data folder can be named | Kareero could not find your data folder. Give its catalog with --store. Nothing was saved. |
| Saved connections cannot be read | Kareero could not read its saved connections, so nothing was changed. Open Kareero and check Settings, Connections. |
| Change state cannot be read | Kareero could not check for other connection changes in its data folder, so it did nothing. Open Kareero and check Settings, Connections. |
| `acknowledge` did not clear | Kareero did not clear that request. Finish any open change, then run status to see the marked ID. |
| Unknown connection | Kareero has no saved connection with that ID. Nothing was changed. |
| `cancelled` | The sign-in was stopped. Nothing was connected. Run the command again when you are ready. |
| `secret_unusable`, OpenAI | The key was empty, too long, or had a space or a character that cannot be used. Nothing was connected. Run the command again. |
| `secret_unusable`, Gmail | The client secret was too long, was the client ID, or had a space or a character that cannot be used. Nothing was connected. Run the command again. |
| `entry_unavailable` | Kareero could not read from this terminal, so nothing was connected. Run the command in a terminal window. |
| `store_missing` | Kareero found no password store it can use, so it asked for nothing. On Linux this means your desktop's password store is not running or has no default keyring. Set that up, then run the command again. |
| `store_locked` | Your computer's password store stayed locked or refused Kareero, so it asked for nothing. Unlock the store, then run the command again. |
| `store_timeout` | Your computer's password store did not answer in time, so Kareero asked for nothing. Run the command again. |
| `not_stored`, OpenAI | Kareero could not confirm that your computer's password store saved the key, so OpenAI was not connected. Check that the store is unlocked, then run the command again. |
| Connected, but the JSON could not be written | Connected. The result could not be written to standard output. In Kareero, open Settings, then Connections, and choose Refresh status. |
| Disconnected, but the JSON could not be written | Disconnected. The result could not be written to standard output. In Kareero, open Settings, then Connections, and choose Refresh status. |
| The change was made, but the saved list does not confirm it | The change was made, but Kareero could not confirm it against the saved list. |
| `store_locked`, disconnect | Your computer's password store is locked or refused Kareero, so nothing was removed and the connection is still saved. Unlock the store, then run the command again. |
| `store_timeout`, disconnect | Your computer's password store did not answer in time, so nothing was removed and the connection is still saved. Run the command again. |
| `store_missing`, disconnect | Kareero found no password store it can use, so nothing was removed and the connection is still saved. Start your password store, then run the command again. |
| `left_in_store`, OpenAI | Kareero could not confirm that OpenAI was connected. It could not remove what it had just saved, or it kept it on purpose. If Kareero shows the connections without a new OpenAI connection, an unused entry with your key may remain in your computer's password store, under a name containing com.ejupilabs.kareero.connections. Your other connections use similar names, so keep their entries. Unlock the store and delete it there, then run the command again. |
| `left_in_store`, Gmail | Kareero could not confirm that Gmail was connected. It could not remove what it had just saved, or it kept it on purpose. If Kareero shows the connections without a new Gmail connection, an unused entry with your client secret or Google's permission may remain in your computer's password store, under a name containing com.ejupilabs.kareero.connections. Your other connections use similar names, so keep their entries. Unlock the store and delete it there. A permission you already gave may also remain in your Google Account. |
| `left_in_store`, disconnect | Kareero could not remove everything this connection keeps in your computer's password store, so the connection is still saved. Unlock the store, then run the command again. |
| `not_stored`, Gmail | Kareero could not confirm that your computer's password store saved what Gmail needs, so Gmail was not connected. A permission you already gave may remain in your Google Account. Check that the store is unlocked, then run the command again. |
| `no_browser` | Kareero could not open your web browser, so Gmail was not connected. Choose a default browser, then run the command again. |
| `expired` | The sign-in was not finished within 5 minutes. Gmail was not connected. If Google showed an error, follow what its page says. Then run the command again. |
| `refused`, OpenAI | Kareero refused this setup, so OpenAI was not connected. Run the command again. |
| `refused`, Gmail | Google did not give Kareero the permission, so Gmail was not connected. Run the command again. |
| `client_refused` | Google refused to finish the sign-in, so Gmail was not connected. Check that the client is a Desktop app, that the client ID is complete, and that you entered its client secret. If you no longer have the secret, add a new one on the client's page at Google. Then run the command again. |
| `google_unreachable` | Google could not be reached or could not finish the sign-in just now. Gmail was not connected. Check your internet connection, then run the command again. |
| `not_started`, any change | Kareero could not use its own record of connection changes, so it did not make this change. Check that this computer's disk has free space and can be written to, then run the command again. |
| `unsupported` | Kareero cannot make this connection on this computer. |
| `busy`, while another change is in progress | Another connection change is still in progress, for example a sign-in to Google which is still waiting. Finish or stop that one first, then run this command again. |
| `busy`, with a marked ID | Another connection change is open or waits for your review. Finish it in Kareero under Settings, Connections. If none is open, review the connections, then run: COMMAND |
| `busy`, with no marked ID | Another connection change is open. Finish it, then run this command again. |
| `connection_changed` | The connection changed since you read its ID and generation. Review the connections in Settings, Connections, then run: COMMAND |
| `unavailable`, marked | Kareero could not find out why this failed. Review the connections in Settings, Connections, then run: COMMAND |
| `unavailable`, unmarked | Kareero could not find out why this failed. Nothing was saved. Run the command again. |

Acceptance, with synthetic values, a fake or disposable store and loopback
addresses: without `--store` the helper uses the folder of the app identifier; a
missing folder or another file name is refused before the prompt; a clear failure
is followed by a second attempt which is not busy; after `unavailable` or `busy`
the printed command carries the ID that `status` reports; ending the program at
the prompt leaves no marker; an interrupt during the browser wait leaves no
secret and no marker; `disconnect` removes a synthetic Gmail connection. The
installed check runs the refused store path, an unusable key, a retry after it
and the normal round trip.
