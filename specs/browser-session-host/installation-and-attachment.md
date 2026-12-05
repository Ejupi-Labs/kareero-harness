# Attach the paired Companion to a reviewed browser task

Windows registers one exact Chrome extension origin for the paired Companion. The person pairs once for that installation. For each newly reviewed scope they can attach the selected tab without copying a challenge. The registration is independent from listing inbox delivery. Native Messaging accepts the caller only for the paired origin, and the worker independently verifies the selected browser page against the current reviewed HTTPS origin.

The reviewed worker creates a single pending named pipe for the exact local app data path and canonical origin. Its access descriptor is limited to the current user. Client and server positively match the installed executable as before. The pipe name is a routing key, not an authorization secret. The worker opens it only after local review, closes it on timeout or use, and never opens two concurrent instances for the same scope. The one live Native Messaging channel continues to bind the tab, window and document. A missing, different-origin or expired worker gives no action. Pairing alone confers no site, goal, data release or external write permission.

Implementation and acceptance order

1. Change both ends of the attachment message and the shared vectors. The Chrome popup sends the witnessed canonical URL and origin. Remove the displayed challenge.
2. Exercise an actual Windows local pipe with no scope, two different origins and simultaneous clients. Verify exact executable checks and the bounded single-session result before qualification through an installed Chrome.
3. Run the first owned HTTPS portal with one login and separately reviewed registration, attachment and submission as appropriate. Resolve the vault's scoped credential intent and release in the native worker. For writes, persist the exact attempt and claim before browser dispatch, then bind the receiver confirmation to that attempt. On ambiguous return, use a passive receipt check. No operation replay or release based on discovery alone.

The initial worker continues to review each browser task. Later mandates require their own persisted goal, site, channel, allowed capabilities, expiry and usage bound with an explicit revocation path.

The installed retained-reader relay and its I/O are compiled with the Windows
host. Keep the retained-reader wire frames and binding validation available to
cross-platform CLI tests. The non-Windows all-targets lint checks and Windows
host checks cover the respective compilation boundaries.
