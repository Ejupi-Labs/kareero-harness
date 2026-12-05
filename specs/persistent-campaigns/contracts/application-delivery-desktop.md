# Review and deliver a saved application in Kareero

## Scope

From an adopted eligible publication, a saved campaign packet opens the application delivery view. It shows the verified posting identity, exact packet version and the reviewed member names and roles. The goal can reopen the same saved packet after restart. Windows Chrome pairing is reachable from Settings and from the browser channel. The renderer uses registered native commands. It handles neither filesystem access nor browser extension installation.

## Observable behavior

- Gmail opens the existing individual review for the saved packet. Show selected account, published recipient provenance, subject, body, original attachments, separate approval and send, and reload the native record from the goal after restart. A missing account or verified email route is an actionable state. Keep optional campaign send mandates separate.
- Browser starts with a passive lookup of the channel and any durable attempt for the exact goal, campaign, assessment and saved packet. Display the verified origin and publication, required controls and supported file types as observed by the native paired session. The renderer sends identifiers and explicit field choices only. It never supplies selectors, POST or completion URLs, file paths or bytes.
- Show a placement preview with actual answer text and exact selected file versions. An explicit placement action may send those data to the reviewed page. Review the resulting placements separately before the final approve-and-submit action. A stale packet, form or authority requires the native flow to withhold the effect.
- A lost effect response blocks another effect. Recover with a passive read for the same packet and attempt. On cold start, always read the native ledger before presenting an effect control. Confirmed delivery requires a correlated native provider receipt. Uncertain and awaiting the person remain visible and distinct.
- Chrome setup reports the verified Companion extension identity, whether the local host is paired, missing, conflicting or unavailable, and whether a Chrome site permission or the extension still needs attention where natively known. Local pairing and removal require explicit actions. Existing conflicting registration is preserved. Show the normal manual Chrome step only when required. Never imply that host registration proves the extension is loaded.
- Controls have accessible labels, visible focus, predictable keyboard order, fixed error copy and explicit Back navigation. Render external labels and values as inert text.

## Implementation and verification

1. Reuse the shortlist picker, review and saved-packet entry points. Keep the current Gmail account and mandate APIs. Mount delivery from an exact saved packet and add the Chrome setup entry.
2. Connect passive reads, placement and final authorization to the native reviewed application session contract. Use its durable status for lost responses and process-cold recovery. Use the same native pairing ownership as the installed host.
3. Exercise the normal app with a controlled browser and mail receiver, including changed identity/form, missing answers, explicit placement and approval, one permitted effect, loss of response and restart. Compare attachment digests to the reviewed originals. Exercise pairing, conflict and removal with a synthetic installation. Unit tests cover the renderer and never imply installed or provider acceptance.
