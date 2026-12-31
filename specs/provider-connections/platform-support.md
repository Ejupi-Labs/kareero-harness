# Connection platform support

Connection status is not a guarantee of provider entitlement or billing.
No connection is made merely by opening Settings.

| Route | Product boundary | Verification |
| --- | --- | --- |
| Local server | An explicitly configured loopback port. Structured output is required; unsupported schemas fail closed. | Synthetic loopback requests and output validation; an integrated real local-model turn is a separate check. |
| OpenAI API key | Windows uses its protected credential window. Linux is intended to use a Kareero window, and macOS the terminal helper; the terminal setup uses hidden input and the system vault. Linux and macOS vault integration needs platform-specific validation before support is claimed. | Windows ARM64 terminal and vault exercised with a synthetic key; no personal key or paid request. |
| GitHub Copilot subscription | Official CLI 1.0.120 and protocol 4 with the pinned executable hash; enabled on Windows ARM64, Linux ARM64 and Linux x86-64. Other platform/architecture combinations return unsupported. Use the user-managed GitHub CLI login as described in the release guide; environment-token authentication is refused. Copilot CLI login alone is not the documented route because the SDK's empty mode uses a private home and disables its keychain integration. | Signed-out official runtime checks on Windows ARM64, Linux ARM64 and [Linux x86-64](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47216013852), and synthetic SDK-peer checks. The x86-64 check exercised the public verification entry with the proposed platform gate applied in a temporary source copy. The official ARM64 CLI was also observed invoking a synthetic `gh auth token` in two fresh offline runtime homes; an invalid synthetic token remained signed out. An authenticated subscription, credential-store contents and billing remain unmeasured. |
| Gmail send | Explicit Google OAuth with identity and `gmail.send`, system vault, and a separately reviewed send. Reading mail is not included. A client secret is entered in the Windows credential window. Linux is intended to use a Kareero window and macOS the terminal helper; neither has been observed in a built package. | Synthetic authorization, identity, and dispatch-boundary tests; no personal Google account or external message. |

The provider catalog reports its requested and stored public facts. It does not
persist a separately reviewable record of the scopes Google returned at the
original authorization; do not present those scopes as currently verified.
On an uncertain Settings action, review the current inventory and acknowledge
the corresponding marker before making a fresh explicit request. A marker
acknowledgment is not a determination that an unknown remote effect occurred.

The Linux window is described as intended until a built package has been observed
with a disposable password store, on X11 and on Wayland. Nothing about Windows or
macOS is claimed beyond what has run there.

Known limits of secret entry: the window system and the password library keep some
short-lived copies which Kareero cannot wipe; a crash dump taken while a secret is
held can contain it, and Kareero changes no process-wide crash setting; a pasted
secret stays in the clipboard and in any clipboard history until the person clears
it.
