# Vacancy source trial format

A package author can create this UTF-8 JSON text without installing a Kareero toolchain. The fields below are literal, case-sensitive names. A definition describes one source on one platform. It has no executable expressions, account, URL, file path, script, credential, service or permission request.

```json
{
  "schema": 1,
  "name": "Workshop openings",
  "publisher": "Community feed examples",
  "platform": "Atelier vacancies",
  "version": 1,
  "capability": "preview_examples",
  "fields": {
    "id": "jobKey",
    "title": "position",
    "employer": "organization",
    "location": "workplace",
    "status": "state"
  }
}
```

All keys are required. No extra or repeated keys. Schema 1 supports only `preview_examples`. Unsupported schema or capability must explain what the trial accepts. Version is an integer from 1 through 65,535 and identifies a submitted revision within the claimed source. The UI shows the exact supplied metadata for every accepted version. No version inherits access. Name, publisher and platform each have 1–80 Unicode scalar values. Field names are distinct, ASCII letters followed by ASCII letters, digits or underscore, at most 40 characters. A literal name selects exactly one direct property. No traversal, substitution or invocation.

## Pages and identity

```json
{"pages":[{"state":"complete","items":[
  {"jobKey":"MT-101","position":"Technicien·ne de maintenance","organization":"Atelier des Cèdres SA","workplace":"Lausanne, VD","state":"open"}
]}]}
```

A top-level object contains only `pages`. Each page is an object containing exactly `state` and `items`. Each item is a flat object with exactly the five mapped string fields. Repeated keys are invalid, including two spellings decoded to the same key. Id is 1–80 Unicode scalar values. Title, employer and location each have 1–200. Status is exactly `open` or `closed`. Reject blank text, leading or trailing whitespace and control characters. Keep each accepted field exactly as submitted, including case, accents and punctuation. Treat all data as text. Never interpret content as markup or a link.

- Process pages in supplied order, starting at page 1. `more` admits a page and expects another. `complete` admits the last page, even an empty one. `unavailable` must have no items and explicitly stops the sample. Page numbers identify the supplied order, never a remote fetch.
- Entries are accepted as an entire page. On an unsupported page, a malformed item or an unavailable page, stop at that page and keep only the preceding complete pages. Name the problem and page, and the item and field where relevant. A final `more` indicates more examples are needed. Extra pages following a terminal page make the sample inconsistent. Never silently accept the tail or present the result as complete. Preserve earlier valid observations.
- Group within this trial by exact source and id, in first encounter order. Two distinct ids stay separate even if every other value matches. For each distinct observation retain its title, employer, site, status, and every one-based page and item position, including exact repeats on the same page. Counting repeats means extra positions of an identical observation. Differing values for an id, even a changed status, create an unresolved conflict. Show each version and its positions. Do not choose a winner, count a disputed closure as confirmed or carry an earlier trial into the next.
- Report checked pages, unique openings, exact repeats, conflicting openings and unambiguously closed openings. Openings include closed and conflicting records. Never infer closure from missing data or silently discard observations. There is no cross-source identity claim.

## Create from a sample

A locally generated definition takes the source name as both name and platform, `Kareero` as the local generator, and version 1. These are display values, never authority. Use the first item of the first supplied page to infer exactly one field from each of the following families.

| Role | Supported names |
| --- | --- |
| Identifier | `id`, `jobKey`, `postingId` |
| Title | `title`, `position`, `role` |
| Employer | `employer`, `organization`, `company` |
| Location | `location`, `workplace`, `site` |
| Status | `status`, `state` |

Do not choose between aliases. Missing, ambiguous, unknown or unusable first-item fields need an explanation. An unavailable or empty first page cannot establish a mapping. The complete-empty control uses a supplied compatible definition. After inference apply the same rules as for a supplied definition to every page, including the first. Offer a reusable definition only when at least the first page passed. Its JSON contains only the approved definition fields and no example values. Reusing the text later is a new supplied trial with unverified attribution.

## Native boundary

One presentation-free operation named `preview_vacancy_source` on the local bundled main desktop receives exactly one `input` object. It chooses one of two shapes with literal plain strings.

```json
{"input":{"mode":"supplied","definition":"...","pages":"..."}}
```

```json
{"input":{"mode":"create","name":"...","pages":"..."}}
```

Enforce the complete shape and byte limits before interpreting the strings. A definition is at most 4,096 UTF-8 bytes and page text at most 65,536. Use 1–8 pages with 0–12 items per page. Reject an oversized envelope, oversized page count or unparsable document as a whole. A well-formed page array with a later invalid page or too many items keeps the valid prefix. Keep decoding bounded. All calculations, grouping and provenance belong to the native interpreter. Use structured bounded outcomes. Do not return or log raw bad payloads, implementation details or pasted fragments in diagnostics.

The result identifies the mode, supported metadata and exact mapping for accepted definitions, reuse text for an eligible generated definition, coverage, checked counts, ordered observations with positions and a diagnostic on any incomplete outcome. A definition or input error without a usable result names a field and a reason. The UI never promotes an unknown or missing response to success. See the [shape and states](../data-model.md).
