# AI and Gmail connections

## Purpose

Give a person one accessible Settings surface for managing the AI and Gmail connections made available by the native application. The screen describes the actual connection and permissions. A connection is never represented as ready merely because the person requested it.

## Scope and authority

- The native connection service is authoritative for availability, provider support, model selection, credentials, connection status, permission scopes, revocation and operation results. The screen consumes its reviewed contract; it does not invent provider endpoints or use a live external service directly.
- The screen offers only backend-advertised API-key, supported provider sign-in, local-model and Gmail capabilities. When a capability or operation is unavailable, state that plainly and do not offer a working-looking action. A subscription is not itself proof that an API or provider sign-in is supported.
- A key is entered only through the supported native secure-entry flow. Secret values, access tokens, authorization codes and credential-bearing URLs must not enter the webview DOM, JavaScript state, logs, local/session storage, error text or saved application preferences. The UI can request a native flow and render only a bounded, non-secret result.
- Gmail consent is deliberate. Before connecting, explain the exact scopes the native service will request and their purpose. Display only the verified account label and granted scopes supplied by the backend. Distinguish disconnecting locally from revocation at the provider when the service can establish that difference. No email reading, sending, background access or new scope is implied by opening Settings.
- Provider sign-in uses only the native service's supported authorization flow. Opening or returning to Settings must not start a sign-in, connection, model request, revocation or Gmail authorization.
- The owner of the application shell integrates the feature. This change does not edit the shell entry point or alter Safari.

## Interaction requirements

1. A keyboard or assistive-technology user can identify AI and Gmail sections, their current states, supported actions and results. Focus is visible, headings and controls have meaningful names, and status changes are announced without exposing private data.
2. API-key connection, provider sign-in, local model and Gmail connect/disconnect have an explicit action. Multiple activation while an operation is pending cannot submit it twice. A non-secret pending state remains understandable when the person moves focus or leaves the screen.
3. Before revocation or removal, identify the connection and effect, and require a separate confirmation; cancellation performs no change. Never assert a provider-side revocation, complete disconnection or saved configuration from an unknown outcome.
4. On refusal, missing support, canceled authentication, native error or uncertain completion, preserve independently confirmed information, show a specific safe message and provide an explicit status refresh where supported. Backend error details are not injected into UI or logs.
5. Ignore stale asynchronous results after unmount or a later refresh. Never let a late response from one connection change another connection's controls. The app remains usable when native service calls fail.
6. At supported compact dimensions and text scaling, controls wrap, remain reachable and provide no horizontal page overflow. Do not rely on color alone for status, and honor reduced-motion preferences.

## Acceptance

- Synthetic component tests cover empty, unavailable, connected and error states; genuine button/form activation; keyboard focus and status semantics; cancel/confirm removal; pending and duplicate actions; stale responses and unmount; and scope-specific UI states.
- Tests verify that secret-like values and raw backend errors are not displayed, stored or passed through the UI boundary. Test fixtures are synthetic and contain no real account, key or path.
- UI and backend integration uses the final documented native contract. The shell's normal Settings route, supported authorization interactions, secure entry, state transitions and recovery are verified on a named candidate before claiming end-to-end support. Source-only tests alone do not prove external provider or Gmail access.
