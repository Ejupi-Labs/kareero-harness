# Lever posting observation and paired delivery

This extension of the listing protocol keeps the original Odoo version 1 bytes, native host name, pairing, existing permission checks and native messaging frame limits. Both implementations must pass the same examples. Version numbers for the envelope, observation and inbox are independent.

## Compatibility before sending

Only after a person requests an eligible Lever Send or explicit Retry with working local permission, ask the paired host about support. Use a fresh lower-case RFC 4122 version 4 exchange ID distinct from the pending action's operation and exchange IDs. This exchange has no page content, digest, operation, grant or applicant data. Request and response each have exactly these fields and types.

```json
{"version":1,"kind":"LISTING_SUPPORT","exchangeId":"b53c03cc-03b9-4243-978f-99416d5d7799"}
```

```json
{"version":1,"kind":"LISTING_SUPPORT_RESULT","exchangeId":"b53c03cc-03b9-4243-978f-99416d5d7799","schemaVersion":2,"sourceKind":"lever-posting"}
```

Check the version, kind, exact ID and source support. A valid answer identifies this receiver's capability only. The receiver checks the caller and pairing as usual, then answers without opening the inbox, reserving a slot or issuing a receipt. A missing, old, slow, malformed or mismatched answer means no submission. Keep the existing recovery record. Explain how to update or check the installed pairing. Recheck the page, controls and permissions across the wait. Do not query compatibility on opening, Read, permission changes, Odoo delivery or Check.

## Observation

Use a closed object in the same canonical field order as the first version. This is the complete synthetic positive vector, in UTF-8 without a line ending. Its SHA-256 digest is `a3c5a45b90dd31379afe92b2d99553819cb9e5965fcef23638c7f30b6d6708a0`.

```json
{"employer":null,"excerpt":null,"observedAt":"2026-04-20T08:30:45.123Z","schemaVersion":2,"source":{"kind":"lever-posting","listingId":"46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d","origin":"https://jobs.lever.co","originalUrl":"https://jobs.lever.co/linden-lab/46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d"},"title":"Technicienne de laboratoire – Genève"}
```

- Require integer `schemaVersion` 2, both nulls explicitly present, `kind` exactly `lever-posting`, and `origin` exactly `https://jobs.lever.co`. Only the visible job title and its identifiers are attested. Never infer the employer or use form data.
- The complete address must equal the origin followed by a slash, the actual case-sensitive site segment, a slash and the exact `listingId`. The site starts with one ASCII alphanumeric and contains only ASCII alphanumerics, hyphen or underscore, 1–80 characters total. The posting ID is a lower-case, hyphenated UUID in 8-4-4-4-12 hexadecimal form, excluding the nil UUID. Validate the posting ID independently of operation IDs. Reject any other authority, credentials, port, encoding, query, fragment, extra slash, suffix or application path. Do not repair supplied addresses.
- Require an actual UTC instant in the 24-character `YYYY-MM-DDTHH:mm:ss.sssZ` form with a four-digit year from 0001 to 9999, no leap second. Require 1–200 UTF-16 code units of title. Preserve Unicode scalars and case. Whitespace is a single internal ASCII space. Reject controls, unpaired surrogates, BOM and directional formatting characters U+061C, U+200E–U+200F, U+202A–U+202E and U+2066–U+2069. Enforce the existing 16 KiB bound. Require exact members and types including the nested source. Never reinterpret one observation version as the other.
- Negative vectors change one input at a time. Include duplicate or unexpected fields on the wire, missing null, substituted source, uppercase UUID, second job with the first ID, different site in the URL with the original digest, disguised authority, application path, title line break, malformed date and a different digest. Distinct equal-title postings have distinct original addresses and digests.

## Receipt and compatibility

Use version 1 SUBMIT and STATUS envelopes and the existing response rules. Keep one waiting item across sources. A support reply is never an acknowledgement. Loss of the actual reply leaves an uncertain attempt. Only Check for the same operation and digest can recover that receipt or the existing explicit retry path, or record that the send was not saved. [Settle a send which left no trace](settle-an-unconfirmed-send.md) states the answer for each state. A retry also requires the same reviewed page. Reading may never submit.

A SUBMIT of a recorded attempt which is refused for its age, because its first record is 24 hours old or more or is dated after the present time, writes nothing. The message still gets the unavailable answer. The retry exchange which it carried is not used up, no exchange is recorded, and the waiting listing, the assigned listings and new submissions stay available. This holds for both observation versions.

The first accepted version 2 posting advances the existing private inbox to database version 2 in the same transaction as its receipt. Before Send the browser explains that earlier desktop versions cannot open this upgraded inbox. Honor old observations and receipts without rewriting them. Refusal, failure, read, compatibility and status must never advance the database version or change existing observations and receipts. A status may create an inbox at the first version and record an attempt as not saved, or start the 24 hours of an unsaved record again. Retain the original recording of exchanges, occupied operations and STATUS retry-grant issuance or revocation. A compatibility probe never opens storage. Do not downgrade. Recover access using a compatible installed desktop and paired host. Keep all existing Odoo operations available with the new receiver.
