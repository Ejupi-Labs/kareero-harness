# Connection platform support

Connection status is not a guarantee of provider entitlement or billing.
No connection is made merely by opening Settings.

| Route | Product boundary | Verification |
| --- | --- | --- |
| Local server | An explicitly configured loopback port. Structured output is required; unsupported schemas fail closed. | Synthetic loopback requests and output validation; an integrated real local-model turn is a separate check. |
| OpenAI API key | Windows has a protected native prompt. The terminal setup uses hidden input and the system vault; Linux and macOS vault integration needs platform-specific validation before support is claimed. | Windows ARM64 terminal and vault exercised with a synthetic key; no personal key or paid request. |
| GitHub Copilot subscription | Official CLI 1.0.120 and protocol 4 with the pinned executable hash; enabled on Windows ARM64, Linux ARM64 and Linux x86-64. Other platform/architecture combinations return unsupported. Only a verified user or GitHub CLI login is accepted; environment-token authentication is refused. | Signed-out official runtime checks on Windows ARM64, Linux ARM64 and [Linux x86-64](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47216013852), and synthetic SDK-peer checks. The x86-64 check exercised the public verification entry with the proposed platform gate applied in a temporary source copy. An authenticated subscription and its billing remain unmeasured. |
| Gmail send | Explicit Google OAuth with identity and `gmail.send`, system vault, and a separately reviewed send. Reading mail is not included. Native client-secret prompting is currently Windows only. | Synthetic authorization, identity, and dispatch-boundary tests; no personal Google account or external message. |

The provider catalog reports its requested and stored public facts. It does not
persist a separately reviewable record of the scopes Google returned at the
original authorization; do not present those scopes as currently verified.
On an uncertain Settings action, review the current inventory and acknowledge
the corresponding marker before making a fresh explicit request. A marker
acknowledgment is not a determination that an unknown remote effect occurred.
