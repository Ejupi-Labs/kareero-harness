# Native connections contract, version 1

The contract describes values across the native boundary. Command names and registration belong to the desktop integration owner. All serialized property names are camelCase. Credentials, OAuth codes and raw provider errors never appear in a status response.

## Connection status

`ConnectionStatus` has `id`, `kind`, `state`, `model`, `endpoint`, `credentialPresent` and `generation`. The last four fields may be null where inapplicable. `kind` is `officialCli`, `apiKey`, `localServer` or `gmailSend`. `state` is `notConfigured`, `ready`, `authorizationRequired`, `unavailable`, `vaultLocked`, `unsupported`, or `revocationUnconfirmed`. `generation` is an opaque connection revision, changed on replacement or disconnect. A stored setting is not proof that the provider or account is currently reachable. Gmail account selection additionally exposes an opaque account ID and a verified display label; Google `sub`, not a mutable email string, identifies an account.

`ProviderModel` has `id`, `label` and `source` (`reported` or `userEntered`). Catalogs may be empty when discovery is unavailable. The UI must not invent a model or treat an unpriced route as free.

## Native operations

- `listConnections() -> ConnectionStatus[]` reads local configuration and credential presence only.
- `configureProvider(input) -> ConnectionStatus` validates the route and model and binds a separately acquired native vault credential reference. Secrets do not cross the renderer boundary. A protected native entry operation, if supported by the platform, writes directly to the system vault; otherwise the operation reports unavailable. Destination and credential are bound together. Connection tests are explicit.
- `disconnectConnection(id) -> ConnectionStatus` disables the connection and removes its owned secret. CLI sign-in and its credentials remain under the user's control. Google revocation is a separate explicit action, because Google documents that it can revoke all scopes granted to the same project. Its result distinguishes confirmed and unconfirmed remote revocation.
- `generate(turn) -> GenerationResult` accepts an instruction, bounded explicitly selected session context, connection ID and revision. It returns only a bounded typed proposal or a closed failure, not direct tool authority. Messages and model response belong to the agent session; the settings interface never receives credentials. Results are `completed`, `refused`, `cancelled`, `timeout` or `unavailable`.
- `beginGmailAuthorization(clientId, clientSecretRef) -> AuthorizationAttempt` initiates system-browser OAuth with `gmail.send`, OpenID identity, PKCE and state; a client secret, if required by the registered desktop client, comes from the vault. `AuthorizationAttempt` exposes an opaque ID and `pending`, `connected`, `denied`, `expired` or `unavailable`, never a code or token.
- The agent session owner performs `review_application`, one-use `approve_application`, durable claim, and duplicate protection. The connector does not expose a generic renderer send command. Its native boundary resolves a configured account, then accepts the same account and revision plus the already claimed immutable attempt, RFC Message-ID, recipient, subject, body and named attachment bytes. Its result is `Sent` with Google's message ID, `NotSent` only with affirmative evidence of failure before possible submission, or `Uncertain`. A successful response proves API acceptance, not recipient delivery.
- Reconciliation uses the original account and attempt without a send. With the initial send-only scope, no mailbox lookup is authorized and the answer remains `Uncertain`; a later independently consented read capability may provide an authoritative positive match. An empty lookup never proves non-delivery or grants a retry.

## Compatibility and failure rules

Unknown fields and enum values are rejected. Unavailable capabilities fail closed; no local plaintext credential fallback or silent switch to another provider is permitted. Connection edits cannot retarget in-flight work, and revocation invalidates unclaimed approvals. UI input remains untrusted: the native owner verifies exact draft, connection, revision and one-use authority again at dispatch.
