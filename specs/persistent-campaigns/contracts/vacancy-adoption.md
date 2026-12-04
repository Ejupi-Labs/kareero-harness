# Adopt a verified campaign vacancy

The normal saved vacancy store supplies the vacancy ID used by Selection, EvidenceSource and the document packet. A completed campaign assessment alone does not create that ID or authorize an application.

The native entry takes the exact current eligible assessment and its immutable official source observation. Recheck goal, campaign and assessment revision, the selected facts, the original observation, and the eligibility state. Derive a stable source key from the verified authority, tenant and posting ID. A saved record in the same goal can be reused only when native evidence positively establishes the same strong source key or a separately reviewed equivalent identity. A title, employer label, discovery citation or listing page URL cannot establish that join.

When there is no positively joined vacancy, adopt the posting as an official-source record in the normal vacancy store. Use an atomic upsert guarded by the unique goal, source type and posting identity. Retain the immutable observation reference and response digest. Reopening or concurrent adoption of the same official identity returns one stable vacancy ID. Newer observations can create a new evidence revision under that ID. A conflicting or older observation cannot replace the current revision. Preserve older source types and IDs for existing goal vacancies.

Return the durable vacancy ID and current Selection together with the eligibility and observation references. An older evaluation or packet remains readable. Later material review and claim independently check that the source and lifecycle revisions still match. If a race makes the assessment stale after the local adoption, the record can remain as history and cannot authorize an effect. No external source read, document upload or submission occurs as part of adoption.

`campaign adopt-vacancy` takes `version`, `campaignId` and `assessmentId`. `adopt_for_packet` returns the typed `vacancyId`, `Selection` and `Eligibility`. The unscoped legacy preparation and review entry points require the campaign-scoped packet flow for an official campaign record. This preserves the selected-fact and authority checks when older clients encounter the new record type.

Verify two concurrent adoptions, a same-title different identity, a same canonical posting referred to by supported aliases, a stale assessment and a newer observation. Reopen through the existing vacancy reader. Confirm that the document packet receives the persistent vacancy ID and refuses a stale eligibility reference or a conflicting replacement.
