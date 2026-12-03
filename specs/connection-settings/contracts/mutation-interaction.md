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
generic status refresh is not proof of its settlement. A supported explicit check
uses the original identity and accepts only its authoritative native result. A
late, malformed, mismatched or unavailable result never enables another write.
The native owner is responsible for a durable or process-owned fence appropriate
to the final lifecycle contract, including restart behavior.

When a confirmation, pending status or result replaces its initiating control,
focus moves to a meaningful stable control or heading only while the same screen
owns focus. Status updates use the existing shell live region; no raw native
error, secret, token, authorization URL or private identity is rendered or
announced. Successful changes are displayed only after authoritative settlement
and a fresh validated snapshot. Failed and cancelled operations retain the last
independently confirmed data and state their actual limits.

Synthetic tests must cover separate local disconnect and Google revoke, exact
connection/generation and operation correlation, consent and cancellation,
focus ownership, duplicate activation, unknown and delayed results, navigation,
restart recovery, malformed responses, unsupported capabilities and secret-free
DOM, storage and announcements. Normal-app verification follows once the native
contract and the permitted synthetic fixture are available.
