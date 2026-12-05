# Native connections contract, version 1

The contract describes values across the native boundary. Command names and registration belong to the desktop integration owner. All serialized property names are camelCase. Credentials, OAuth codes and raw provider errors never appear in a status response.

## Connection status

`ConnectionStatus` has `id`, `kind`, `state`, `model`, `endpoint`, `credentialPresent` and `generation`. The last four fields may be null where inapplicable. `kind` is `officialCli`, `apiKey`, `localServer` or `gmailSend`. `state` is `notConfigured`, `ready`, `authorizationRequired`, `unavailable`, `vaultLocked`, `unsupported`, or `revocationUnconfirmed`. `generation` is an opaque connection revision, changed on replacement or disconnect. A stored setting is not proof that the provider or account is currently reachable. Gmail account selection additionally exposes an opaque account ID and a verified display label; Google `sub`, not a mutable email string, identifies an account.

`ProviderModel` has `id`, `label` and `source` (`reported` or `userEntered`). Catalogs may be empty when discovery is unavailable. The UI must not invent a model or treat an unpriced route as free.

## Native operations

- The bundled main webview calls `list_provider_connections` without arguments and receives `ConnectionStatus[]` or the fixed error `connection_status_unavailable`. The command reads the same local catalog as goal agent choices, including configured entries that are currently unusable. An absent catalog returns an empty list without creating the catalog or its directory. Reading Settings does not open the vault or contact providers. Credential presence may be unknown until an explicit test.
- Native catalog inspection can report `legacyReconnectionRequired` for the unpublished v1 test format. Explicit recovery retains the old records and vault entries, disables the previous connections and enables fresh setup with new IDs and revisions. Earlier approvals remain invalid. Recovery makes no Google revocation request. It is transactional and preserves malformed data if validation fails.
- `configureProvider(input) -> ConnectionStatus` validates the route and model and binds a separately acquired native vault credential reference. Secrets do not cross the renderer boundary. A protected native entry operation, if supported by the platform, writes directly to the system vault; otherwise the operation reports unavailable. Destination and credential are bound together. Connection tests are explicit.
- `disconnectConnection(id) -> ConnectionStatus` disables the connection and removes its owned secret. CLI sign-in and its credentials remain under the user's control. Google revocation is a separate explicit action, because Google documents that it can revoke all scopes granted to the same project. Its result distinguishes confirmed and unconfirmed remote revocation.
- `generate(turn) -> GenerationResult` accepts an instruction, bounded explicitly selected session context, connection ID and revision. It returns only a bounded typed proposal or a closed failure, not direct tool authority. Messages and model response belong to the agent session; the settings interface never receives credentials. Results are `completed`, `refused`, `cancelled`, `timeout` or `unavailable`.
- `beginGmailAuthorization(clientId, clientSecretRef) -> AuthorizationAttempt` initiates system-browser OAuth with `gmail.send`, OpenID identity, PKCE and state; a client secret, if required by the registered desktop client, comes from the vault. `AuthorizationAttempt` exposes an opaque ID and `pending`, `connected`, `denied`, `expired` or `unavailable`, never a code or token.
- The agent session owner performs `review_application`, one-use `approve_application`, durable claim, and duplicate protection. The connector does not expose a generic renderer send command. Its native boundary resolves a configured account, then accepts the same account and revision plus the already claimed immutable attempt, RFC Message-ID, recipient, subject, body and named attachment bytes. Its result is `Sent` with Google's message ID, `NotSent` only with affirmative evidence of failure before possible submission, or `Uncertain`. A successful response proves API acceptance, not recipient delivery.
- Reconciliation uses the original account and attempt without a send. With the initial send-only scope, no mailbox lookup is authorized and the answer remains `Uncertain`; a later independently consented read capability may provide an authoritative positive match. An empty lookup never proves non-delivery or grants a retry.

## Settings commands

The bundled main window calls these commands with an `{ input }` envelope. Each mutation includes a caller-generated version-four UUID `requestId`. An invalid envelope returns the fixed error `invalid_input`.

| Command | Input fields in addition to `requestId` |
| --- | --- |
| `configure_provider_connection` | `route` with `kind: api_key` and `model`, `kind: local_server` with `port` and `model`, or `kind: copilot_subscription` and `model`. The native layer chooses the official subscription runtime. |
| `connect_gmail_account` | `clientId`, `useNativeClientSecret`. When requested, the native credential dialog acquires the client secret. The system browser handles Google's consent. |
| `disconnect_provider_connection` | `id`, `generation`, `kind` equal to `provider` or `gmail`. This disables the exact saved connection locally. |
| `revoke_google_grant` | `id`, `generation` of the Gmail connection. The person separately reviews the effect on the Google project's grant. |
| `prepare_provider_legacy_reconnection` | No further fields. After explicit review of a legacy catalog, disable its old connections and prepare for fresh setup. |

A mutation returns `{ requestId, outcome, connection }`. `connection` is a `ConnectionStatus` or `null`. The outcome is `configured`, `connected`, `disconnected`, `revoked`, `revocation_unconfirmed`, `prepared`, `cancelled`, `expired`, `refused`, `unsupported`, `unavailable`, `connection_changed` or `busy`. Catalog recovery returns `prepared` with a null connection. Disconnection and revocation require the current stored revision. The renderer never receives or provides a credential, runtime pathname, authorization URI, callback output or provider error.

`get_provider_catalog_state` takes no arguments and returns `currentOrAbsent` or `legacyReconnectionRequired`. This read does not create, migrate or disable any catalog record. Settings offers recovery only for the legacy state and checks the updated catalog before acknowledging the operation. Terminal setup shares the native Settings admission ledger and the recovery boundary.

`read_provider_connection_action({ input: { requestId } })` returns `{ requestId, state, result }`. Pass the original UUID to check a specific action. Pass `null` to read the last unresolved marker on Settings open. `state` is `none` with `requestId: null`, `pending`, `settled` with the original mutation result, or `unknown` with no result. A repeated or conflicting request ID cannot start another operation. The native worker records only the admitted request identity before a side effect and keeps outcome details in process. After a lost response, use the correlated read and refresh the separate inventory when settled. After a restart, the unresolved identity remains available with state `unknown`. Neither status read starts a mutation or retries the original request.

`acknowledge_provider_connection_action({ input: { requestId } })` uses the same result shape and clears only the matching marker when no action is running. A confirmed settlement can be acknowledged when its outcome is shown and the inventory has refreshed. An unknown outcome requires the person's explicit acknowledgement after inspecting the current inventory. Acknowledgement does not retry the operation or make the original UUID reusable. A new action requires a fresh review and request ID.

`list_provider_models({ input })` is a separate, explicit discovery operation with `input` equal to `{ kind: local_server, port }` or `{ kind: copilot_subscription }`. The port is an integer in `1..65535`. It returns `{ outcome, models }` with `outcome` equal to `available`, `refused`, `unsupported` or `unavailable`. Models contain `id`, `label` and `source: reported`. Model IDs accept up to 128 ASCII letters, digits or `_.:/-` and cannot start with a hyphen. Copilot also rejects `/`, `:`, `auto` and `fusion`. Labels contain up to 128 characters without control characters. Connection discovery does not generate a message or invoke a model. API-key configuration takes the model identifier entered by the person. The renderer does not invent an available model when discovery is unavailable.

## Compatibility and failure rules

Unknown fields and enum values are rejected. Unavailable capabilities fail closed; no local plaintext credential fallback or silent switch to another provider is permitted. Connection edits cannot retarget in-flight work, and revocation invalidates unclaimed approvals. UI input remains untrusted: the native owner verifies exact draft, connection, revision and one-use authority again at dispatch.

## Subscription adapter candidate

GitHub Copilot's official SDK documents an `empty` client mode that excludes ambient operating-system tools, skills and plugins unless explicitly enabled. A Copilot adapter must use that mode, register no tools, use a user-selected official runtime and verify its version and actual authentication method. It must not infer the effective billing route from the selected label. Environment tokens or BYOK credentials must not silently override the account. Per-call output limits, cancellation, bounded structured output and native session ownership remain mandatory; if the official SDK cannot enforce them for the chosen account/model, the route stays unavailable. No personal account or paid inference is needed for synthetic protocol tests. The evidence and limits are [GitHub's multi-tenancy guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/setup/multi-tenancy) and [authentication guide](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate).

Catalog readback takes the reported recovery state from the same verified
read-only snapshot used to inspect the catalog records. An absent catalog
continues to report current or absent. Invalid files or disallowed sidecars
leave the read unavailable without creating or changing files. Verify missing,
current and legacy catalogs and the existing refusal case for a WAL sidecar.
