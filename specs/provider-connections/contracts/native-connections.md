# Native connections contract, version 1

The contract describes values across the native boundary. Command names and registration belong to the desktop integration owner. All serialized property names are camelCase. Credentials, OAuth codes and raw provider errors never appear in a status response.

## Connection status

`ConnectionStatus` has `id`, `kind`, `state`, `model`, `endpoint`, `credentialPresent` and `generation`. The last four fields may be null where inapplicable. `kind` is `officialCli`, `apiKey`, `localServer` or `gmailSend`. `state` is `notConfigured`, `ready`, `authorizationRequired`, `unavailable`, `vaultLocked`, `unsupported`, or `revocationUnconfirmed`. `generation` is an opaque connection revision, changed on replacement or disconnect. A stored setting is not proof that the provider or account is currently reachable. Gmail account selection additionally exposes an opaque account ID and a verified display label; Google `sub`, not a mutable email string, identifies an account.

`ProviderModel` has `id`, `label` and `source` (`reported` or `userEntered`). Catalogs may be empty when discovery is unavailable. The UI must not invent a model or treat an unpriced route as free.

## Native operations

- The bundled main webview calls `list_provider_connections` without arguments and receives `ConnectionStatus[]` or the fixed error `connection_status_unavailable`. The command reads the same local catalog as goal agent choices, including configured entries that are currently unusable. An absent catalog returns an empty list without creating the catalog or its directory. Reading Settings does not open the vault or contact providers. Credential presence may be unknown until an explicit test.
- Native catalog inspection can report `legacyReconnectionRequired` for the unpublished v1 test format. Explicit recovery retains the old records and vault entries, disables the previous connections and enables fresh setup with new IDs and revisions. Earlier approvals remain invalid. Recovery makes no Google revocation request. It is transactional and preserves malformed data if validation fails.
- `configureProvider(input) -> ConnectionStatus` validates the route and model and binds a separately acquired native vault credential reference. Secrets do not cross the renderer boundary. A protected native entry operation, if supported by the platform, writes directly to the system vault; otherwise the operation reports unavailable. Destination and credential are bound together. Connection tests are explicit.
- `disconnectConnection(id) -> ConnectionStatus` removes the connection's owned secret, then disables the connection. CLI sign-in and its credentials remain under the user's control. Google revocation is a separate explicit action, because Google documents that it can revoke all scopes granted to the same project. Its result distinguishes confirmed and unconfirmed remote revocation.
- `generate(turn) -> GenerationResult` accepts an instruction, bounded explicitly selected session context, connection ID and revision. It returns only a bounded typed proposal or a closed failure, not direct tool authority. Messages and model response belong to the agent session; the settings interface never receives credentials. Results are `completed`, `refused`, `cancelled`, `timeout` or `unavailable`.
- `beginGmailAuthorization(clientId, clientSecretRef) -> AuthorizationAttempt` initiates system-browser OAuth with `gmail.send`, OpenID identity, PKCE and state; a client secret, if required by the registered desktop client, comes from the vault. `AuthorizationAttempt` exposes an opaque ID and `pending`, `connected`, `denied`, `expired` or `unavailable`, never a code or token.
- The agent session owner performs `review_application`, one-use `approve_application`, durable claim, and duplicate protection. The connector does not expose a generic renderer send command. Its native boundary resolves a configured account, then accepts the same account and revision plus the already claimed immutable attempt, RFC Message-ID, recipient, subject, body and named attachment bytes. Its result is `Sent` with Google's message ID, `NotSent` only with affirmative evidence of failure before possible submission, or `Uncertain`. A successful response proves API acceptance, not recipient delivery.
- Reconciliation uses the original account and attempt without a send. With the initial send-only scope, no mailbox lookup is authorized and the answer remains `Uncertain`; a later independently consented read capability may provide an authoritative positive match. An empty lookup never proves non-delivery or grants a retry.

## Settings commands

The bundled main window calls these commands with an `{ input }` envelope. Each mutation includes a caller-generated version-four UUID `requestId`. An invalid envelope returns the fixed error `invalid_input`.

| Command | Input fields in addition to `requestId` |
| --- | --- |
| `configure_provider_connection` | `route` with `kind: api_key` and `model`, `kind: local_server` with `port` and `model`, or `kind: copilot_subscription` and `model`. The native layer chooses the official subscription runtime. |
| `connect_gmail_account` | `clientId`, `useNativeClientSecret`. When requested, a protected Kareero window acquires the client secret. The system browser handles Google's consent. |
| `disconnect_provider_connection` | `id`, `generation`, `kind` equal to `provider` or `gmail`. This removes the secret of the exact saved connection and disables it locally, as [Removing a secret](#removing-a-secret) describes. |
| `revoke_google_grant` | `id`, `generation` of the Gmail connection. The person separately reviews the effect on the Google project's grant. |
| `prepare_provider_legacy_reconnection` | No further fields. After explicit review of a legacy catalog, disable its old connections and prepare for fresh setup. |

A mutation returns `{ requestId, outcome, connection }`. `connection` is a `ConnectionStatus` or `null`. The outcome is `configured`, `connected`, `disconnected`, `revoked`, `revocation_unconfirmed`, `revoked_left_in_store`, `revocation_unconfirmed_left_in_store`, `prepared`, `not_started`, `cancelled`, `expired`, `refused`, `unsupported`, `unavailable`, `connection_changed`, `busy`, `store_missing`, `store_locked`, `store_timeout`, `not_stored`, `secret_unusable`, `entry_unavailable`, `no_browser`, `client_refused`, `google_unreachable` or `left_in_store`. `not_started` is the answer of any change which Kareero did not make because it could not use its own record of changes, as [A change which could not be recorded](#a-change-which-could-not-be-recorded) describes. [Outcomes of a new connection](#outcomes-of-a-new-connection) gives the cause of each of the others. Catalog recovery returns `prepared` with a null connection. Disconnection and revocation require the current stored revision. The renderer never receives or provides a credential, runtime pathname, authorization URI, callback output or provider error.

`get_provider_catalog_state` takes no arguments and returns `currentOrAbsent` or `legacyReconnectionRequired`. This read does not create, migrate or disable any catalog record. Settings offers recovery only for the legacy state and checks the updated catalog before acknowledging the operation. Terminal setup shares the native Settings admission ledger and the recovery boundary.

`read_provider_connection_action({ input: { requestId } })` returns `{ requestId, state, result }`. Pass the original UUID to check a specific action. Pass `null` to read the last unresolved marker on Settings open. `state` is `none` with `requestId: null`, `pending`, `waiting` while a Google sign-in waits for Google's answer and can be stopped, `settled` with the original mutation result, or `unknown` with no result. A repeated or conflicting request ID cannot start another operation. The native worker records only the admitted request identity before a side effect and keeps outcome details in process. After a lost response, use the correlated read and refresh the separate inventory when settled. After a restart, the unresolved identity remains available with state `unknown`. Neither status read starts a mutation or retries the original request.

`acknowledge_provider_connection_action({ input: { requestId } })` uses the same result shape and clears only the matching marker when no action is running. A confirmed settlement can be acknowledged when its outcome is shown and the inventory has refreshed. An unknown outcome requires the person's explicit acknowledgement after inspecting the current inventory. Acknowledgement does not retry the operation or make the original UUID reusable. A new action requires a fresh review and request ID.

`list_provider_models({ input })` is a separate, explicit discovery operation with `input` equal to `{ kind: local_server, port }` or `{ kind: copilot_subscription }`. The port is an integer in `1..65535`. It returns `{ outcome, models }` with `outcome` equal to `available`, `refused`, `unsupported` or `unavailable`. Models contain `id`, `label` and `source: reported`. Model IDs accept up to 128 ASCII letters, digits or `_.:/-` and cannot start with a hyphen. Copilot also rejects `/`, `:`, `auto` and `fusion`. Labels contain up to 128 characters without control characters. Connection discovery does not generate a message or invoke a model. API-key configuration takes the model identifier entered by the person. The renderer does not invent an available model when discovery is unavailable.

## Entering a secret

The page sends only a model name, or a client ID and a yes or no. A secret is typed only into a protected Kareero window or a hidden terminal prompt, and native code alone receives it.

`get_secret_entry` takes no arguments and returns `{ nativeEntry, terminalEntry }`, the two facts the portal password list already reports. It opens no password store, contacts nobody and belongs to the permission which lets the main window read connection status.

| System | `nativeEntry` | `terminalEntry` | How a secret is entered from Settings |
| --- | --- | --- | --- |
| Windows | true | false | The Windows credential window |
| Linux | true | true | A Kareero window. The terminal helper stays available |
| macOS | false | true | The terminal helper. A window comes later, when one can be looked at on a Mac |
| Any other | false | false | Not offered |

Asking for a secret and storing it are separate native steps. A request runs in this order.

1. Is another connection change open or waiting for review? If so the outcome is `busy` and nothing is asked.
2. Can the password store save? Kareero saves a random test value and removes it, so any unlock window appears before a secret is typed and before Google opens. No store or no default keyring gives `store_missing`. A store which stays locked, whose unlock window is closed or not answered within its limit, or which refuses gives `store_locked`. A store which does not answer in time gives `store_timeout`. The unlock window has a fixed limit of at most two minutes. These three outcomes are returned only by this step.
3. Ask for the secret, outside the asynchronous runtime. While Kareero asks, the request is held in memory: its read answers `pending`, another change answers `busy`, and no durable marker exists. Closing Kareero here leaves nothing behind.
4. Record the durable marker, then do the work. For Gmail a typed client secret stays in memory while the person is at Google. It is saved only together with Google's token, after consent has succeeded: first the secret, then the token. Ending or killing Kareero or the helper while it waits for Google therefore leaves no secret. Ending or killing it while a secret is being saved, and before its connection is in the list, leaves an entry which [the next comparison](#entries-of-a-stopped-save) removes. A save which fails gives `not_stored`, after Kareero has removed what that sign-in or setup had written. When a removal cannot be done or confirmed, the outcome is `left_in_store` and its sentence says what may remain and where.

The marker file is never changed in place: Kareero writes a complete new file beside it and renames it over the old one. An interruption leaves the old file or the new one. An empty marker file records nothing.

## Entries of a stopped save

Before Kareero saves the first secret of a new connection, it writes into the record of changes the names of exactly the password store entries which this change may write: for OpenAI the entry of the key, and for Gmail the entry of Google's permission and, when a client secret was typed, its entry too. A name is a random identifier. Neither the secret nor anything derived from it is in the record. The names are written once the store is known to be unlocked, immediately before the first save: first into the list of saved connections, as the trace of this change, and then into the record of changes. When either cannot be written, nothing is saved and the outcome is `unavailable`.

Only a list which has the trace of a change can say that its entries are unused. A list which is missing, which was moved or lost and begun again, or which is an older copy has no trace, although a connection in the real list may use the entry. A copy of the list which was made while a change was being saved, after the trace and before the connection, cannot be told from the list; Kareero does not guard against this. If Kareero is then stopped after the connection was listed and before its name was forgotten, and that copy is put in the list's place before the next comparison, Kareero removes the entry although the connection in the real list uses it, and that connection has to be set up again.

Kareero compares the recorded names with the list of saved connections:

- after every connection change, before its result is shown;
- when the desktop starts, in the background, and when `kareero-connection-secret` starts.

A comparison holds the lock of changes while it reads the record and the list. Every change holds that lock from before it writes its names until it has ended, so a comparison never judges the names of a change which is still running, in this or another process.

| A recorded name | What Kareero does |
| --- | --- |
| Its change is still running | Nothing. The name and the entry stay |
| The list cannot be read, or is in the older format | Nothing. The name and the entry stay |
| The list is missing, or has neither given this name to a connection nor the trace of its change. This is the case after the list was lost or replaced by an older copy | Nothing. The name and the entry stay, for as long as the list stays so, and the person is not told |
| The list has ever given this name to a connection, also one which is no longer shown | The entry is not touched. The name is forgotten |
| The list has the trace and never gave the name to a connection, and the password store removes the entry or has none | The entry is removed. The name is forgotten |
| The list has the trace and never gave the name to a connection, and the store is locked, missing, does not answer, refuses or would show a window | The name stays and is tried again at the next comparison. Settings says that an entry may remain |

A comparison never asks for an unlock and shows no window of its own. On Linux a removal which the store wants the person to confirm is not made, and no window for it appears. Windows Credential Manager asks for none. On macOS a locked keychain can show a dialog of the system, so the comparison at start reads and forgets names but removes nothing there; the comparison after a connection change removes.

The names are a table of their own beside the marker in the marker's file. Every earlier version which reads that file looks only at the marker and at the request IDs: it treats a stopped change as the unfinished change it treats it as today, keeps the table when it writes the file again, and removes no entry. A record which an earlier version wrote has no names, and such a change is handled as before; an entry which it left stays unnamed.

The trace is a row for each entry in the table of the list which holds used revisions, and it stays there. An earlier version reads from that table only rows of its own kinds, so it passes over these rows: it reads, adds and disconnects connections as before.

A store which is still carrying out a save when the process which asked for it has ended, and which answers a later removal that it has no such entry before it has finished that save, would keep an entry which nothing names. Kareero does not guard against this.

Kareero saves a Google permission only when Google first gives it. A renewed access token is kept in memory and never saved, and no other entry is written when it is renewed.

`has_unused_password_entry` takes no arguments and returns a boolean. It is true when the record names an entry which the list has the trace of and never gave to a connection, and no change is running. It opens no password store, writes nothing and belongs to the permission which lets the main window read connection status. Asking it never makes a change or an acknowledgement of the same application fail as busy or unconfirmed: they wait for each other. Settings asks it on every refresh of the list and, when it is true, says:

> An unused entry may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections. Kareero was stopped, or could not remove it, while it saved a connection. It tries again when you next change a connection, so unlock your password store before you do. Your other connections use similar names, so keep their entries.

## After a stopped save

The list of saved connections and the action marker are ordinary stores, as [Finish a stopped first save](../../finish-a-stopped-first-save/spec.md) defines them.

- A list which a stopped first save left unfinished reads as no connections. The read writes nothing, Settings offers **Set up** and the next setup or sign-in fills the file. A list with another id or an unknown version is refused and left unchanged. So is an empty file or a leftover which is a link, has two names, belongs to another user or can be written by others (modes are not checked on Windows). A complete list or marker which others can write is still opened and changed, as before.
- The desktop and `kareero-connection-secret`, each when it starts and before it reads either file, end a save which a stopped process left beside the list or the marker. A journal which an earlier version left beside the marker is ended only this way. A busy file, or one which Kareero cannot prove to be its own, stays unchanged and is read as before.
- A new list is built complete under a temporary name and is readable only by its owner, and so is every marker which replaces another.
- Both are saved with `synchronous=EXTRA` and `fullfsync=ON`. After the marker is renamed into place its folder is synced on Linux and macOS, and on Windows the rename is written through. Nothing is promised for macOS about interrupted saves.
- The desktop makes its own data folder private when it starts; `kareero-connection-secret` changes no folder. A new list cannot be made in a folder which others on this computer can write to. When such a folder belongs to this user, on Linux and macOS, the tool finds this before it asks for anything and names the folder. For Kareero's own data folder it says that opening Kareero once makes the folder private; for any other folder it says to take away the others' right to write there.

## After a save which reports an error

The folder is synced after the change itself, so a save can report an error although the change is made and stays. An error before the change is committed has changed nothing.

- After a setup or sign-in whose commit of the list reports an error, Kareero reads the list before it removes any secret. When the list names the new connection, the connection is saved and the outcome is `configured` or `connected`. When it does not, the secret is removed as for any failed save. When the list cannot be read, the secret is kept and the outcome is `left_in_store`. A local model or a Copilot setup owns no secret and reads the list in the same way: a listed connection is `configured`, and otherwise, also when the list cannot be read, the outcome is `unavailable`.
- A rename of the marker, or the sync of its folder, which reports an error can leave the new marker in place. The request then ends as not done, and an acknowledgement decides from what the marker file holds: it clears a marker which is there, and answers `none` when the file no longer holds the request. This holds for every kind of change.

## A change which could not be recorded

A setup without a secret, a disconnection, a revocation and the recovery of older connections record their marker before any work; a setup or sign-in which asks for a secret records it afterwards. When Kareero cannot write the marker before any work, or cannot take the lock of changes or read the marker before it starts one, no work runs: nothing reaches Google or the password store and the list is not changed. The request then ends as a settled result with the outcome `not_started`, also for a read of the same request ID, and the ID cannot be used again. Its acknowledgement follows the rule above, so the page clears it without a restart. A setup or sign-in whose marker cannot be written after it has asked for its secret stores nothing and ends as `unavailable`. An error after work has begun is never `not_started`.

Settings says that the change was not made and what to check, also while the list cannot be read, while the record of changes cannot be read either, and beside connections in an older format. While the list cannot be read, it also still says that Google did not confirm a revocation. It keeps what it knows about a change until it has shown the list again, also after **Check previous action** finds no recorded request. It acknowledges such a result by itself, as it does for every other result which leaves nothing to review. The list is compared with such a result only for a change which this page started: when the list then does not agree with it, Settings says that the status does not match the action result, not the result itself. A result which the page found when it opened is shown without that comparison.

A request which asks for a secret and ends at steps 2 or 3 has written no marker. Its result is read as `settled` while the process lives, its ID cannot be used again, and acknowledging it answers `none`.

One shared check serves the window and the helper. It removes spaces at both ends and refuses an empty value, one over 4096 bytes, one with a space or a character outside printable ASCII, and a Google client ID given as the client secret.

The Linux window is modal and attached to the main window. It needs a visible main window, not a focused one. It hides what is typed, keeps its save button inactive while the field is empty, and clears the field after reading it. A value the shared check refuses keeps the window open and says why. Cancel, Escape and closing the window give `cancelled`. A window which cannot be shown gives `entry_unavailable`.

| Window | Title | Text | Field | Buttons |
| --- | --- | --- | --- | --- |
| OpenAI | Connect OpenAI | Paste your OpenAI API key. Kareero keeps it in your computer’s password store. | API key | Cancel, Save key |
| Google | Connect Gmail | Paste the client secret that Google gave you with your client ID. Kareero keeps it in your computer’s password store, then opens Google in your browser. | Client secret | Cancel, Continue |

An unusable value shows **This is empty, too long, or has a space or a character that cannot be used. Copy it again and paste it here.** A client ID given as the secret shows **This is the client ID. Paste the client secret.**

## Signing in to Google

Consent has five minutes. Each connection to the loopback callback gets a few seconds to send its request, so a silent one cannot hold back the real answer. Kareero reads at most ten requests; a connection which sends none is not counted.

`stop_gmail_sign_in({ input: { requestId } })` returns `{ requestId, stopped }`. `stopped` is true when that request was waiting for Google: Kareero ends the wait at once and settles the original request as `cancelled`. Nothing has been saved at that point. It is false for every other request, also one which has not reached Google or has already had Google's answer, and changes nothing. The terminal helper uses the same stop when Ctrl+C arrives, and on Linux and macOS also when the hang-up or terminate signal arrives.

## Outcomes of a new connection

| Outcome | Cause |
| --- | --- |
| `cancelled` | The window was closed or cancelled, or the sign-in was stopped |
| `secret_unusable` | The shared check refused a value which could not be corrected in place |
| `store_missing` | No password store, or no default keyring |
| `store_locked` | The store stayed locked or refused before anything was asked |
| `store_timeout` | The store did not answer in time before anything was asked |
| `not_stored` | A later save could not be confirmed, and nothing of it remains |
| `left_in_store` | A secret was saved, or may have been, for a connection which was not made, and Kareero could not remove it; or a save of the list reported an error and the list could not be read afterwards, so the secret was kept. The words fit both: Kareero could not remove it, or kept it on purpose. While the list cannot be read, Settings still says that an entry may remain in the password store and that nothing there should be deleted yet. After a disconnection the connection stays saved, so it can be tried again |
| `entry_unavailable` | The window could not be shown |
| `no_browser` | No web browser could be started. A browser which starts and then fails is not detected |
| `expired` | Consent was not finished in time |
| `refused` | Google's answer to the callback did not give the permission. For a key, Kareero refused the setup itself |
| `client_refused` | The token request was answered 400, 401 or 403 |
| `google_unreachable` | No answer to the token or identity request, or an answer of 408, 429 or 500 and above |
| `unsupported` | This build cannot make this connection on this system |
| `unavailable` | Any other cause, also an identity which Google has not verified or an address which Kareero cannot read |

Only the status of Google's reply is read for these outcomes. Its text is neither shown nor logged. A failed setup or sign-in leaves the catalog unchanged; only when a save of the list reported an error and the list could not be read afterwards is it not known whether the connection is in it: a setup or sign-in which saved a secret then gives `left_in_store`, and a local model or Copilot setup gives `unavailable`. A failed sign-in leaves no secret behind, except where `left_in_store` says so. Only `unavailable` and `connection_changed` ask the person to review the connections. Model requests, campaigns and portal passwords keep their present errors.

## Removing a secret

A locked password store can answer that it has no such entry. Before Kareero removes a secret on Linux it therefore asks for the unlock, with the same limit as before a save. A store which truly has no such entry counts as removed.

`disconnect_provider_connection` and `revoke_google_grant` ask for the unlock before they change anything. When the store stays locked, does not answer or is missing, the outcome is `store_locked`, `store_timeout` or `store_missing`: the connection stays saved, nothing is removed, Google is not contacted, and the person can try again. A connection which owns no secret asks for no unlock.

A disconnection removes the secrets first and disables the connection only when all are gone. When a removal fails, the outcome is `left_in_store` and the connection stays saved, so the person can disconnect again. Ending Kareero or the helper between the two leaves a saved connection whose secret is gone; disconnecting it again removes it from the list.

A revocation needs Google's token. It reads it before it changes anything: when the store does not give it out, the outcome is `store_locked`, the connection stays saved and Google is not contacted. A token which the store truly does not have is no reason to refuse; the revocation then stays unconfirmed. The connection is disabled before Google is contacted. When the secrets cannot be removed afterwards, the outcome is `revoked_left_in_store` if Google confirmed, and `revocation_unconfirmed_left_in_store` if it did not. A connection whose revocation is unconfirmed stays in the list. It can be disconnected, which removes what is left and takes it off the list; it cannot be revoked again from Kareero.

The same rule about the unlock covers the removal after a failed save and the removal of a saved portal password, whose record stays for a later attempt.

The store check saves its test entry under a fixed name. It removes one left by an earlier attempt, and tries to remove its own also when the answer to the save did not arrive.

## Compatibility and failure rules

Unknown fields and enum values are rejected. Unavailable capabilities fail closed; no local plaintext credential fallback or silent switch to another provider is permitted. Connection edits cannot retarget in-flight work, and revocation invalidates unclaimed approvals. UI input remains untrusted: the native owner verifies exact draft, connection, revision and one-use authority again at dispatch.

## Subscription adapter candidate

GitHub Copilot's official SDK documents an `empty` client mode that excludes ambient operating-system tools, skills and plugins unless explicitly enabled. A Copilot adapter must use that mode, register no tools, use a user-selected official runtime and verify its version and actual authentication method. It must not infer the effective billing route from the selected label. Environment tokens or BYOK credentials must not silently override the account. Per-call output limits, cancellation, bounded structured output and native session ownership remain mandatory; if the official SDK cannot enforce them for the chosen account/model, the route stays unavailable. No personal account or paid inference is needed for synthetic protocol tests. The evidence and limits are [GitHub's multi-tenancy guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/setup/multi-tenancy) and [authentication guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate).

Catalog readback takes the reported recovery state from the same verified
read-only snapshot used to inspect the catalog records. An absent catalog
continues to report current or absent. Invalid files or disallowed sidecars
leave the read unavailable without creating or changing files. Verify missing,
current and legacy catalogs and the existing refusal case for a WAL sidecar.
