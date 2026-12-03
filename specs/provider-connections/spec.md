# Provider connections and reviewed Gmail delivery

**Status:** implementation specification
**Scope:** native connection and transport modules; settings presentation and shared command registration are integrated separately.

## User outcomes

1. A person selects an AI route for an agent session: an independently installed and authenticated official provider CLI, an API-key-backed provider, or a local model server. Kareero generates a real response using the selected route. It does not purchase a subscription, collect a CLI account password, or make a paid request merely to inspect settings.
2. A person connects Gmail through Google's desktop OAuth consent. The only Gmail access scope in the initial authorization is `https://www.googleapis.com/auth/gmail.send`. OpenID identity scopes may be requested solely to bind the connection to the selected Google account and display its verified label. They can disconnect locally and separately request remote token revocation. Google revocation can remove all scopes granted to the same project, including other clients, so the UI must state that effect before that distinct action. A later feature that reads replies requires separate consent and scopes.
3. Before any email leaves the device, the person reviews the exact recipient, subject and body and gives a separate, one-use approval. The connector sends at most once for that approval and reports a provider acknowledgement, a known refusal, or an unresolved outcome. An unresolved outcome is never silently retried.

## Acceptance criteria

- Connection inspection returns non-secret configuration and a bounded state; it neither returns credentials nor performs model generation or email submission. A missing executable, locked vault, expired authorization or unsupported platform is visible and does not become a false connected state.
- A configured generation request reaches the selected transport with its intended model and the explicitly supplied session messages. A response, refusal, timeout, cancellation and unavailable connection remain distinct. Response size, execution time and inputs are bounded; tools, local documents and network use are not silently enabled by Kareero.
- A provider key or Google refresh token is held in the platform's system credential facility, not in settings, logs, command arguments, a repository, or plaintext fallback. Secret input is obtained through a native protected entry or a user-managed system credential facility, not returned to or entered through the webview. If protected entry is unavailable, the UI must say so. Changing a destination never silently reuses a key bound to a different destination. Removing a connection prevents later use even after restart.
- Gmail consent uses the system browser, a loopback redirect, state and PKCE S256. Tokens and OAuth codes never enter the webview or public diagnostic output. Consent denial, cancellation, timeout, identity mismatch and revocation failure remain distinguishable without exposing raw responses.
- A send approval binds a fresh operation ID to immutable account-connection generation, recipient, subject, body, named attachment bytes and digest. A changed message, revoked connection, used approval or competing dispatch is refused. The session owner commits the durable claim before the sole connector request to Gmail; process interruption or a lost response leaves the operation unresolved. An unresolved operation cannot be submitted again under the same or a new approval without an explicit resolution workflow.
- Gmail's successful response identifies an accepted API submission; it is not proof of recipient delivery or a reply. No reply is read without a separate authorization. No automatic resend follows a timeout, network failure or ambiguous server response.
- Synthetic tests use controlled in-process or loopback endpoints, fake secrets and fake executables. They prove configuration, vault boundaries, generation, consent validation and the send state machine without personal accounts, external messages or billable model calls. Real account, platform and provider results are reported separately and only when observed.

## Boundaries

The provider CLI remains owned and authenticated by its user; Kareero neither extracts nor reuses its OAuth tokens. Provider and subscription terms must support the chosen integration. The local model endpoint is loopback-only unless a separately reviewed feature changes that boundary. Gmail message content is transmitted only after the explicit approval described above. Native code owns approval, secret custody, dispatch and recovery; a compromised or stale UI cannot create authority by sending an arbitrary boolean.

The settings interface and agent-session owner consume the versioned native contract. Existing local goal/model behavior remains available. No Gmail reply reader, automatic outreach, mailbox search, account creation, subscription purchase, model installation or checkout is included.

## Sources

- [Google OAuth 2.0 for desktop apps](https://developers.google.com/identity/protocols/oauth2/native-app)
- [Gmail messages.send](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/send)
- [Gmail authorization scopes](https://developers.google.com/workspace/gmail/api/auth/scopes)
- [Codex integration choices](https://developers.openai.com/blog/codex-as-a-platform)
- [Claude Code authentication and product use](https://code.claude.com/docs/en/legal-and-compliance)
