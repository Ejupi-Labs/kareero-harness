# Keep Linux desktop accessibility available across a saved search

[Linux accessibility issue](https://github.com/Ejupi-Labs/kareero-harness/issues/39) · 12 December 2026

A person who relies on spoken feedback needs to use the same installed desktop, local records and keyring as everyone else. An earlier desktop exited while the native accessibility bridge was handling a request. Opening the application must remain safe when a screen reader is already running or connects later.

## User scenarios and testing

### US1 · Open and close the desktop with assistive technology (P1)

Start with an ordinary Linux ARM64 desktop, a disposable profile and no configured provider. Establish that the reader can announce a known native button and an equivalent web control. Start Kareero through its installed launcher. Reach the Today heading, Settings and Create a goal by keyboard. Close through the window manager, then reopen. Repeat without the reader and with a late connection.

**Acceptance.** The person can identify the focused control, activate it and close normally in each case. Saved work remains readable on reopen. A missing control tree or an abnormal exit fails the corresponding case even if the window painted correctly.

### US2 · Find the intended record by ear (P1)

Link a manually entered record and a browser observation with the same title, employer and URL to one goal. Keep a second goal separate. Search the first goal by keyboard, identify each result by source, inspect it, go Back and open the other. Repeat after restart. Include an empty search and a controlled, recoverable local read failure.

**Acceptance.** The reader reports loading while genuinely pending, the result count, source-specific action, detail heading and focus on return. The person can distinguish an empty result from a failed read, retry without a duplicate action, and return to the selected record. Results from the other goal stay separate.

### US3 · Build and install a compatible desktop (P2)

A distributor can reproduce the Linux package with documented dependencies. An incompatible package fails verification before distribution. Installing a replacement does not change how the user authorizes a connection or stores a secret.

### Edge cases

- If a native or web control cannot be read, record that limit and keep application qualification open. An accessibility event alone cannot establish speech.
- A missing development dependency must identify the missing component. A missing or locked keyring must preserve the existing unavailable outcome and stored records.
- A delayed read, focus moved by the person, a failed close or a previously failed observation cannot justify replaying a write or changing a saved selection.

## Requirements

- **FR-01** Keep native accessibility enabled. Use one distribution-provided D-Bus implementation in the installed Linux desktop. Do not require a special launcher, loader override, change in assistive settings or administrator privileges at runtime.
- **FR-02** Keep the desktop available and its named controls reachable at launch, after a reader connects, during local use and through normal close and reopen. Remain usable offline without a configured provider.
- **FR-03** Preserve the keyboard search, source, selection, status, inspection and Back behavior in US2. Record rendered state, accessible events, actual reader speech and process outcomes separately.
- **FR-04** Preserve every goal, listing, receipt, configured connection and authorization boundary. No automatic browser transfer, account access, model call or application. Keep the same encrypted Secret Service integration and the existing Windows and macOS credential backends.
- **FR-05** Document Linux build and runtime dependencies. Reject a conflicting desktop build, missing dependency or unreadable package check before producing a distributable archive. Preserve the existing installer, recovery behavior, manifest format and supported architecture checks.

## Success criteria

| Criterion | Observable evidence |
| --- | --- |
| **SC-01** | All three US1 modes complete launch, keyboard use, normal close and cold return on the same qualified environment. No abnormal exit, forced shutdown or missing named control. |
| **SC-02** | Both same-title records can be distinguished by ear on both visits. One meaningful spoken result per change, an accurate count, unchanged source, original read time and correct return focus for each. Both empty and retryable outcomes are heard and correctly recovered. |
| **SC-03** | A clean package uses one system implementation. The negative build and package controls fail clearly and emit no new distributable. The ordinary launcher and the existing connection and distribution checks pass. |
| **SC-04** | No new duplicate listing, receipt, external request or change of credential backend. Prior and replacement installs recover the same synthetic records. |

## Assumptions and scope

This correction changes the Linux build and its checks. It introduces no new persisted data or visible controls. The [verification guide](quickstart.md) distinguishes the packaging result from ordinary desktop and speech acceptance. Keep any failure open with the exact environment and stage. Changes to product interaction discovered during qualification require their own reviewed scope.
