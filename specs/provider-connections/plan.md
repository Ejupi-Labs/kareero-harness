# Provider connections implementation plan

1. Freeze this specification and contract before code. Confirm the settings and agent-session owners can consume the native interface without competing edits to shared command registration.
2. Implement bounded, versioned connection records and operating-system credential storage behind a native vault interface. Test unavailable, locked, replace, revoke and restart cases with synthetic secrets.
3. Implement a user-managed official CLI adapter, an API-key adapter and a loopback model-server adapter. Keep provider authentication in its official owner and verify response, failure, cancellation and routing using fake programs and local endpoints.
4. Implement Google desktop OAuth with state, PKCE, a loopback callback, refresh and revocation. Use only a user-provided desktop client configuration and `gmail.send` for the first connection; test with controlled endpoints and no personal account.
5. Implement exact-message review and one-use approval, a durable send ledger, the Gmail submission boundary and ambiguity recovery. Exercise concurrent calls, crashes at each boundary, timeouts, duplicate approval and changed content without sending external email.
6. Publish native API types for the settings and session owners. They integrate presentation and shared registration in their own branches. Run focused tests, format/lint and relevant repository checks, then request independent acceptance on the exact candidate before any merge or live-account claim.

For Settings readback, register the catalog reader under a separate read-only permission for the main webview. Verify that generated capabilities grant only the reader through that permission. Exercise the missing and populated catalog cases before wiring the screen.

Bind the versioned Settings action and model discovery commands after implementing the closed native operations. Grant these commands only to the bundled main window. Exercise synthetic success, refusal, cancellation, stale revision, readback after a lost response and absence of secrets at the command boundary. Keep account consent, subscription inference and application delivery as separately authorized operations.

## Rollback and prerequisites

Disconnection deletes the secret first and disables the connection once it is gone, so a connection whose secret remains stays listed and can be disconnected again. A Google revocation disables the connection before it contacts Google. A separately requested Google revocation may remove grants shared by other clients in the same project; disclose this before that action and report a failed or unknown result. Existing goals and local model settings are not migrated or rewritten. A system credential store and a user-managed official provider installation are prerequisites for their respective routes. Google OAuth requires an appropriately configured desktop client; verification requirements and real account behavior are not inferred from synthetic tests.
