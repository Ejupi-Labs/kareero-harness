# Goal agent session implementation

## Native runtime

Add a local SQLite store with a versioned schema and atomic request, session and attempt records. Bind to the existing goal ID and retain external references to the original goal, vacancy, assessment and packet stores. Use native typed steps, explicit review and outcome states, and a durable claim before a connector is invoked. Derive the plan from persisted evidence, decisions and receipts. Perform local storage work off the renderer event loop. Guard concurrent mutations with transactions and compare the expected revision inside the write.

Reuse vacancy discovery, assessment evidence, the reviewed packet and confirmed profile facts. Keep transport credential handling in the connector implementation. Pass values to a connector only after their approved operation has been joined to the current session and exact account. Represent outcomes with closed statuses. Record no credentials, token content or raw transport error in the session.

## Ordered work

1. Version the specification and command contracts. Align the renderer and native connector interfaces before registering commands.
2. Build the per-goal store, native read model, revision checks and replay handling. Exercise reload, cross-goal isolation and concurrent mutation.
3. Implement local search, assessment and packet progress. Bind external research to its reviewed request and receipts. Revalidate posting, packet and confirmed fact revisions at the send boundary.
4. Implement exact review and mandate, durable dispatch claim, cross-session duplicate detection and reconciliation. Integrate the connector with synthetic mail verification and explicit follow-up. Add single-gesture execution and its bounded expiring batch to the same claim path.
5. Add persistent conversational turns with bounded typed tool proposals and results, a native dispatch allowlist, stop/resume and connection-bound model calls. Test synthetic provider failures, refusal and checkpoint recovery.
6. Bind the commands to the bundled main renderer, integrate the normal UI and connector paths, and verify combined acceptance on an identifiable build. Review the outgoing history and payloads before opening the pull request.
7. Replay a synthetic local response at the native loopback boundary, constrain the model reply with the tool schema, and verify that the native parser refuses conflicting or malformed proposals. Expose a distinct persisted response failure. Exercise a real tool round and reopen the same turn on an identifiable desktop build.
8. Reserve the remaining final round for a reply grounded in recorded tool outcomes when the model repeats completed work or reaches its last call. Test the permitted final answer and refusal of further tool proposals, then use an independent desktop run to measure final completion and recovery.
9. Add a reviewed saved-vacancy search to the ordinary turn command and renderer. Commit one scoped local search and its result before reply-only generation on the reviewed model. Verify known and empty matches, refusal without a model call, replay, and cold recovery. Keep free conversation and offline search available through their existing entries.
