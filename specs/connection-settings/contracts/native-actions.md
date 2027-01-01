# Native connection actions v1

The runtime owner registers the following commands. Mutations use
`invoke(command, { input })` and a fresh UUID v4 `requestId` for correlation.
Only non-secret configuration is accepted from the renderer. The native service
owns protected key entry, official runtime selection and OAuth authorization.

- `configure_provider_connection`: `{requestId, route}`, where `route` is
  `{kind:'api_key',model}`, `{kind:'local_server',port,model}`, or
  `{kind:'copilot_subscription',model}`.
- `connect_gmail_account`: `{requestId,clientId,useNativeClientSecret}`.
- `stop_gmail_sign_in`: `{input:{requestId}}`, returning `{requestId,stopped}`.
  It ends a wait for Google, as the [native contract](../../provider-connections/contracts/native-connections.md#signing-in-to-google)
  describes. It is not a mutation with its own request ID.
- `get_secret_entry` has no arguments and returns `{nativeEntry,terminalEntry}`,
  both booleans, as the portal password list does. It is a read-only check.
- `disconnect_provider_connection`: `{requestId,id,generation,kind}` where
  `kind` is `provider` or `gmail`.
- `revoke_google_grant`: `{requestId,id,generation}`. Revocation is distinct
  from local disconnection and also disables the local Gmail connection.
- `list_provider_models`: `{input:{kind:'local_server',port}}` or
  `{input:{kind:'copilot_subscription'}}`, returning a closed result with
  `outcome` (`available`, `refused`, `unsupported`, `unavailable`) and reported
  model `{id,label,source:'reported'}` entries.
- `get_provider_catalog_state` has no arguments and returns `currentOrAbsent`
  or `legacyReconnectionRequired`. It is a read-only check.
- `prepare_provider_legacy_reconnection` takes `{input:{requestId}}`, uses the
  same action ledger and returns outcome `prepared` with null connection when
  successful. The person must first review and confirm that older records and
  vault entries are preserved while old connections are disabled and require
  new setup. This action neither reuses credentials nor revokes provider access.

A mutation result is `{requestId,outcome,connection}`. Its outcome is one of
`configured`, `connected`, `disconnected`, `revoked`,
`revocation_unconfirmed`, `revoked_left_in_store`,
`revocation_unconfirmed_left_in_store`, `cancelled`, `expired`, `refused`, `unsupported`,
`unavailable`, `connection_changed`, `busy`, `store_missing`, `store_locked`,
`store_timeout`, `not_stored`, `secret_unusable`, `entry_unavailable`, `not_started`,
`no_browser`, `client_refused`, `google_unreachable` or `left_in_store`; `connection` is either one
validated `ConnectionStatus` or null. `no_browser`, `client_refused` and
`google_unreachable` belong to a Gmail connection only. `not_stored`,
`secret_unusable` and `entry_unavailable` belong to a Gmail or API-key
connection. The three `store_` outcomes also answer a disconnection or a
revocation, and `left_in_store` also a disconnection. The two outcomes ending in
`_left_in_store` answer a revocation only. `not_started` answers every
action: Kareero could not use its own record of changes and made none.
`expired` does not answer an
API-key setup. An outcome which answers another action is a mismatched result. Invalid input fails with a fixed
`invalid_input`. Unknown fields, uncorrelated results and malformed projections
are rejected. Provider output, credential values and authorization URLs are not
part of these responses.

A Gmail client ID must use ASCII letters, digits, dot and hyphen, fit within
256 characters and end in `.apps.googleusercontent.com`; reject invalid input
before IPC. A successful configuration must return a connection for the
requested kind and model, and a local-server result must match the requested
loopback port. A successful Gmail connection must return a Gmail connection.

`read_provider_connection_action({input:{requestId}})` accepts a UUID or null
for the latest durable marker and returns `{requestId,state,result}`. State is
`none` with null ID/result when no marker exists, or `pending`, `waiting`,
`settled` or `unknown` with an ID. `waiting` means that a Google sign-in waits for
Google's answer, so it can be stopped. Only `settled` carries the original action result.
`acknowledge_provider_connection_action({input:{requestId}})` returns the same
shape; `none` is the positive removal of the exact marker after the worker has
stopped. Native history continues to prohibit reuse of the old request ID.

Before enabling changes the UI reads both the marker and a fresh inventory. A
correlated current result already displayed alongside the refreshed inventory
can be acknowledged automatically, including the reply to the original request
when it arrives after the wait. A lost response, a restart or a result learned
through an explicit check requires explicit review of the inventory and
recognition of the same marker; neither an unknown result nor a generic refresh settles the original action.
Only a positive acknowledgement permits a separately reviewed new action with a
fresh ID. The renderer never retries a write automatically. Missing, malformed,
mismatched or unavailable marker/ack results keep changes fenced.

Ports are integers from 1 through 65535. Model identifiers use ASCII letters,
digits, underscore, dot, colon, slash and hyphen, up to 128 characters, and do
not begin with a hyphen. Copilot identifiers additionally exclude slash, colon,
`auto` and `fusion`. Reported model labels are bounded to 128 characters with
no controls. Unsupported platforms return a native `unsupported` result.

The requested Gmail scopes are OpenID identity, email identity and Gmail send.
The UI describes these before the person starts authorization and separately
warns about the effects of revocation. No account is contacted by opening the
screen.
