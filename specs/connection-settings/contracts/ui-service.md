# Connection settings UI service

This is the UI's provisional injected interface, not a native command contract. The native connection owner must agree an adapter and its recovery semantics before the application shell exposes this screen.

`createConnectionSettings({ service, onBack, announce, deadlineMs? })` returns `mount(root)`, `unmount()` and `dispose()`. Mount performs a read-only status request. `onBack` belongs to the shell. `announce` writes to the shell's existing live region. A single controller instance retains an in-flight action when unmounted.

`service.read()` returns the closed `ConnectionSnapshot` in `src/connection-settings.ts`: one public status and capability entry for each connection kind, and bounded requested/granted Gmail scope identifiers. Unknown, contradictory or extra fields are rejected. The backend must report only capabilities actually available for the current platform and account. A Gmail connect action requires a nonempty, accurately disclosed requested-scope list.

`service.act({ kind, operation })` accepts only a connection kind and explicit connect/disconnect choice. It must own native credential entry, provider authorization and any remote revocation. No secret, authorization URL or native error text is returned to the UI. `completed`, `cancelled` and `unavailable` are permitted only when that action has definitively settled; every ambiguous result is `unconfirmed`.

An unresolved action remains fenced while this controller exists. Refreshing a snapshot alone never clears that fence. The eventual native integration must provide a correlated, authoritative resolution or retain its own fence across application restarts. This provisional interface does not yet expose a resolution command, account/model selection, a native credential-entry operation or a provider-specific revocation result. Those are integration requirements, not implemented features.
