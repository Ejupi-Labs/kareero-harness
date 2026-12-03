# Native connection actions v1

The runtime owner registers the following commands. Mutations use
`invoke(command, { input })` and a fresh UUID v4 `requestId` for correlation.
Only non-secret configuration is accepted from the renderer. The native service
owns protected key entry, official runtime selection and OAuth authorization.

- `configure_provider_connection`: `{requestId, route}`, where `route` is
  `{kind:'api_key',model}`, `{kind:'local_server',port,model}`, or
  `{kind:'copilot_subscription',model}`.
- `connect_gmail_account`: `{requestId,clientId,useNativeClientSecret}`.
- `disconnect_provider_connection`: `{requestId,id,generation,kind}` where
  `kind` is `provider` or `gmail`.
- `revoke_google_grant`: `{requestId,id,generation}`. Revocation is distinct
  from local disconnection and also disables the local Gmail connection.
- `list_provider_models`: `{input:{kind:'local_server',port}}` or
  `{input:{kind:'copilot_subscription'}}`, returning a closed result with
  `outcome` (`available`, `refused`, `unsupported`, `unavailable`) and reported
  model `{id,label,source:'reported'}` entries.

A mutation result is `{requestId,outcome,connection}`. Its outcome is one of
`configured`, `connected`, `disconnected`, `revoked`,
`revocation_unconfirmed`, `cancelled`, `expired`, `refused`, `unsupported`,
`unavailable`, `connection_changed` or `busy`; `connection` is either one
validated `ConnectionStatus` or null. Invalid input fails with a fixed
`invalid_input`. Unknown fields, uncorrelated results and malformed projections
are rejected. Provider output, credential values and authorization URLs are not
part of these responses.

A Gmail client ID must use ASCII letters, digits, dot and hyphen, fit within
256 characters and end in `.apps.googleusercontent.com`; reject invalid input
before IPC. A successful configuration must return a connection for the
requested kind and model, and a local-server result must match the requested
loopback port. A successful Gmail connection must return a Gmail connection.

`read_provider_connection_action({input:{requestId}})` returns
`{requestId,state,result}` with state `pending`, `settled` or `unknown` and a
non-null original action result only for `settled`. The native process ledger
deduplicates request IDs while the process lives. After restart `unknown` is not
permission to replay the prior action; the user may review the refreshed
inventory and deliberately start a new action. After the UI has declared a
timeout or lost response, even a later original response requires the person's
explicit correlated check. The renderer never retries a write automatically. A
fresh status alone does not settle a lost reply.

Ports are integers from 1 through 65535. Model identifiers use ASCII letters,
digits, underscore, dot, colon, slash and hyphen, up to 128 characters, and do
not begin with a hyphen. Copilot identifiers additionally exclude slash, colon,
`auto` and `fusion`. Reported model labels are bounded to 128 characters with
no controls. Unsupported platforms return a native `unsupported` result.

The requested Gmail scopes are OpenID identity, email identity and Gmail send.
The UI describes these before the person starts authorization and separately
warns about the effects of revocation. No account is contacted by opening the
screen.
