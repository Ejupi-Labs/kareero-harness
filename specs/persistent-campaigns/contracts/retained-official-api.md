# Official API read for a retained posting

A person or delegated Kareero operator can review and read a single retained Lever or SmartRecruiters posting through the publisher's documented public posting API. This is a new source read tied to its preceding local verification. An unsuccessful HTML read remains in history. An API read does not run discovery again.

## Delivery and acceptance

1. Resolve the original source URL by goal, campaign, operation and verification IDs in the campaign ledger. For a terminal HTML observation needing more evidence, derive the publisher, tenant, posting ID and exact HTTPS API endpoint locally. Review displays the cited URL, target API URL and the two hosts. Keep the original URL intact, including tracking parameters. Reject unsupported hosts, credentials, ambiguous identity and scope mismatches. Information from a replaced goal or campaign revision must have an independently proven ownership binding.
2. Execute only after the operator accepts that exact review. Reserve a single durable read before the request. Reopening its result or checking after a lost response must not make another GET. Return an explicit unconfirmed/pending result when appropriate. Keep the old URL receipt addressable by its original ID.
3. Accept the response only when it describes the requested posting at the documented endpoint and the provider's returned identity is consistent with the citation. Bind title, location, organization when reported, description, evidence digest and any published application URL to that response. Assembly of structured sections must preserve the order, labels and distinction between a missing section and a stated requirement. Preserve the restrictions of the shared HTTPS transport, including bounded response and no redirects. A source-declared application link is evidence for review.
4. Expose the observation through the normal campaign CLI and cold posting readback. The matching consumer must check the same authority, tenant and posting IDs. Acquisition grants only reading. Independently validate matching, applicant facts, destination, materials and submission.
5. Exercise the normal entry on synthetic stored leads, including the independent review for a new API origin, exact URL with tracking, a different tenant or ID, a stale or unrelated reference, response identity mismatch, missing data, HTTP refusal, single GET and process restart. Use synthetic fixtures for builds; only the designated operator can read an operational lead through Kareero.

## Open the retained citation in the default browser

`kareero-cli campaign open-retained-source` accepts version 1 and a reference containing the goal, campaign, operation and original HTML verification IDs. The operator invokes the command explicitly. Resolve the citation from the completed attempt in the current goal and revision. Require an admissible retained lead, its original `requires_companion` HTML receipt and a supported official Lever or SmartRecruiters posting URL. Inputs with an additional URL are invalid.

Pass the exact stored citation, including its query, once to the same system browser opener used by the vacancy screen. Success returns `open_requested` with the reference. If the opener fails, return `open_unavailable`. The response records only the result of the handoff. The command performs no discovery, API read or page interaction and makes no ledger writes. A later explicit invocation is a new request to open the page.

Use an injected opener and synthetic retained references to verify the exact URL, one call, receipt preservation, and opener failure. A reference for a different goal, a superseded revision, an API child, a wrong HTML state or an unsupported destination must produce zero calls.
