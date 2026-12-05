# Campaign authority adapter for the portal credential broker

Use the native broker seam in [First native Chrome credential flow](native-credential-broker.md). The campaign runtime owns the durable authority decision and the browser host owns the authenticated attachment. The local Settings permission does not reach either interface.

## Admission

Persist a reviewed person-directed decision or delegated mandate before any broker action. Bind the mode, exact authority and revision, goal or campaign, attempt, identity scope, credential revision when applicable, operation, attachment generation, form witness, sequence, and expiry. A current runtime decision can authorize one narrowly scoped effect. The bounds for generate, retain, fill, registration activation, upload and submission stay distinct. A credential operation cannot claim an application submission.

The implementation of Broker Authority checks the exact native scope and commits an operation claim and budget debit before invoking the broker callback. It holds the authority fence through this bounded callback. Stop and revoke durably close admission before waiting for already acquired claims to settle. Use the same fence after restart and across native processes. No SQLite write transaction remains open during browser I/O. Acquire the runtime fence before the broker takes the vault lease. If the callback can have performed a disclosure or activation, an absent result is uncertain and cannot be replayed.

## Host handback

The host adapter binds its authenticated Companion session to the admitted attachment, form witness, origin, purpose, sequence and deadline. It only uses the dedicated credential frame. Outcomes carry no password. Only a separate positive observation of account creation for the original intent can reconcile registration. A newer session, an identity mismatch, missing credential capability or a lost transport leaves a closed result or a person checkpoint. Generic host reads and the inbox remain available independently.

Review the combined source with the browser and vault owners. Verify concurrent claims, pause and revoke before admission, and reconnection with stale witnesses. Use an owned HTTPS portal and a disposable profile for one registration, acknowledgement loss, cold reconciliation and sign-in under a separate grant. Add negative controls for changed recipient, expired authority and an attempt to reuse a registration claim for submission. Report installed paired results separately from prior vault and host qualification.
