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

The renderer refreshes the validated status after a settled result. It never
retries a write automatically. A fresh status is not itself a settlement of a
lost or unresolved reply: retain the operation fence until the original result or
a separately specified authoritative correlated check settles it. Restart
recovery and per-platform support must be positively provided by the native
owner rather than inferred from the presence of a command.

The requested Gmail scopes are OpenID identity, email identity and Gmail send.
The UI describes these before the person starts authorization and separately
warns about the effects of revocation. No account is contacted by opening the
screen.
