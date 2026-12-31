# Connection changes and recovery

This document defines interaction requirements; the native command names and wire
envelopes remain owned by the connection backend. A production action is offered
only when its exact native operation and settlement contract are available.

Each saved connection is acted on by its exact native identity and generation.
Configuration presents only backend-supported providers and fields. API keys are
entered through the native protected surface and never returned to the webview.
Local model names and the permitted loopback destination are non-secret choices.
An account subscription is usable only through an explicitly supported native
provider flow; it does not imply access through another API.

Gmail connection must show the precise requested permission and its purpose
before authorization. Local disconnection and Google revocation are separate
choices with separate confirmations and results. The revocation confirmation must
warn that Google may revoke authorization shared by other clients of the same
OAuth project. Cancel closes the confirmation without an operation.

Each deliberate action has a fresh correlation identity. A waiting or unknown
operation blocks duplicate or conflicting actions across view navigation; a
generic status refresh is not proof of its settlement. The reply to the original
request settles that request whenever it arrives, also after the wait has passed.
A supported explicit check uses the original identity and accepts only its
authoritative native result. A reply for another request, a malformed or
mismatched result, or an unavailable one never enables another write.
The native owner is responsible for a durable or process-owned fence appropriate
to the final lifecycle contract, including restart behavior.

When a confirmation, pending status or result replaces its initiating control,
focus moves to a meaningful stable control or heading only while the same screen
owns focus. Status updates use the existing shell live region; no raw native
error, secret, token, authorization URL or private identity is rendered or
announced. Successful changes are displayed only after authoritative settlement
and a fresh validated snapshot. Failed and cancelled operations retain the last
independently confirmed data and state their actual limits.

## Actions that wait for a person

The Gmail sign-in and the entry of a key in the native protected window wait for
the person. The page waits for them at least as long as the native side can take
after it sends the person to Google: the time allowed for consent, then the two
requests to Google that complete the sign-in. That limit is one named value in
the interface, and a test compares it with the native limits. Every other action
keeps the short limit. A person typing in a protected window has no time limit,
so the reply that follows the wait still settles the request.

While the page waits it says what to do: in the browser, sign in, allow the
permission or cancel there; or enter the key in the window Kareero opened. A
cancelled, refused, expired or failed sign-in says that Gmail was not connected
and what to do next. When the person chose to enter the client secret in the
protected window, a refusal names both possible causes: the secret was not usable,
or Google did not give the permission. A failure which the native side cannot tell
apart names the network, the web browser which should open, the computer's password
store and the Google client ID and secret. When no reply arrives within the limit, the page offers the explicit check.

A known result stays known. When the connection list cannot be read after it,
refreshing the status or checking the previous action shows that result again and
never calls it unconfirmed. A check which cannot read the list says so aloud.
Checking the previous action while a review is being saved, and leaving and
returning during the check which follows a busy reply, both end in a page which
accepts the next action.

Leaving the page during the wait neither cancels nor repeats the action. On
return the page shows that it is still waiting, or the outcome with a fresh
inventory. An outcome that arrived while the page was closed is acknowledged
only after it has been shown.

A saved connection that the native side has not tested is shown as set up, with
its availability not checked. It is not called unconfirmed or unavailable. This
holds only while the saved connections are in the current format. Connections in
an older format cannot be used and keep **Not confirmed** and **Unavailable**.

Synthetic tests must cover separate local disconnect and Google revoke, exact
connection/generation and operation correlation, consent and cancellation,
focus ownership, duplicate activation, unknown and delayed results, navigation,
restart recovery, malformed responses, unsupported capabilities and secret-free
DOM, storage and announcements. Normal-app verification follows once the native
contract and the permitted synthetic fixture are available.
