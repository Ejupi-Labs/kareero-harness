# Linux followed-company shelf reader, format version 1

This specifies the single read format shared by the first native reader and the later real company writer. T002 can implement the Direct owner first. T003A may interpret these formats and read a controlled, independently established original pair; neither step creates or changes a control, registry extension, company directory, main, journal or company record. T003B and T004/T005 must separately review their exclusive migration/provisioning and domain-write operations before producing these records in an ordinary profile. This is a minimum durable production schema, with the source evidence, private reason, immutable observation, association and exact outcome relationships needed by the later writer. Later required fields or lifecycle transitions need an explicitly versioned additive amendment and matching reader qualification. No qualification-only persistent row or separate fixture store format is permitted.

## Original prefix and extension framing

Preserve the exact original bytes of the version-two applicant preparation log through the eighth complete original frame in its original native control object. The eight event sequence is `workspace_reserved`, `creating_workspace`, `workspace_durable`, `reserved`, `creating_registry`, `registry_durable`, `creating_journal`, `journal_durable`. Each retains the existing four-byte unsigned little-endian payload length, 32-byte SHA-256 digest of the original payload, and original JSON payload bytes. Verify all the existing frame payloads, physical witnesses and intent joins exactly as the production enrollment owner does. The original prefix is at most 16,384 bytes, including headers; its SHA-256 is over the complete original bytes through the eighth payload, never over reserialized values. Compare it to the independent settled enrollment's existing `preparation_digest`. The original control publication, settlement file/body/trailer, base registry identity, selected receipt and writing-root witness are unchanged. EOF at the end of the positively verified eight frames is the known unextended format. Existing enrollment writers keep their original strict parser; they do not recognize this extension as an enrollment preparation or recovery operation.

The only supported additional section is the exact ASCII discriminator `kareero-company-lifecycle-v1\n` (a final LF) following immediately after the eighth frame. No whitespace, padding or interleaved original frames are permitted. Bound the complete extension, including discriminator and frame headers, to 65,536 bytes, with at most seven frames, each payload 1–8,192 bytes. Check every arithmetic boundary and read to actual EOF. Each extension frame uses the same little-endian length and SHA-256(payload) header format; it is a separate record type, not an original enrollment `Record`. A valid extension ends at the end of one complete frame. A missing first frame, unknown discriminator/version, length violation, unknown fields, wrong digest, invalid canonical payload, unexpected sequence, trailing bytes or truncated final frame is structurally unconfirmed. Never skip trailing bytes or interpret them as base EOF. Only the [recovery at the next start](followed-company.md#durable-recovery-and-compatibility) removes an entry whose written length is short of its declared length; no reader does.

For this format, `id` is exactly 16 nonzero native identifier bytes written as 32 lowercase hexadecimal characters without separators. `digest` is exactly 32 bytes encoded as 64 lowercase hexadecimal characters. Convert them to raw BLOB values when checking SQLite. `witness` is the canonical existing Linux ObjectWitness representation as a JSON object with fields in this order: `device` (unsigned 64-bit decimal), `inode` (unsigned 64-bit decimal), `handle_type` (signed 32-bit decimal), `handle` (array of 1–128 byte integers). Require actual original owner-only object custody, kernel handle identity and the existing file/directory permissions from the enrollment verifier; the JSON alone is not proof. For JSON in this contract use UTF-8 compact serialization with no insignificant whitespace, fixed supplied field order, decimal integers without leading zeros, unescaped ASCII for fixed tokens, lowercase `null`, no duplicate or unknown keys and no trailing newline. For string fields use Rust `serde_json` compact escaping rules; ensure deserialize and canonical reserialization reproduce exactly the stored bytes. Original v2 prefix payloads are not recoded by this rule.

The raw chain seed is SHA-256 over the ASCII bytes `kareero-company-lifecycle-chain-v1\0` (one NUL), followed by the raw 32-byte original prefix digest, raw SHA-256 of the entire independently held completed settlement file (including its original header, payload and completion trailer), and raw original 32-byte registry scope computed by `OriginalRegistryPair::identity()` over the existing exact original objects. Call this `H0`. For each frame `i`, require `seq=i` and `previous=hex(H(i-1))`; compute `Hi=SHA256(ASCII bytes kareero-company-lifecycle-frame-v1\0 || raw H(i-1) || complete frame i bytes)`. `complete frame` includes its length header, payload digest and exact canonical payload. Exclude the discriminator from the hash input apart from its fixed format/domain discriminator; require it byte-for-byte before reading the frames.

Each extension payload is a canonical JSON object with the following fields in exactly this order, all present. Nullable fields use literal `null` only at the permitted stages.

| Field | Type and native source |
| --- | --- |
| `version`, `seq`, `previous`, `event` | Version integer `1`, sequence integer 1–7, digest containing the prior raw chain hash, exact event string from the table below. |
| `applicant`, `enrollment`, `selection`, `enrollment_operation` | IDs from the original independently settled first enrollment receipt, not the renderer or registry extension. Selection is the original first selection generation; it remains a fixed historical anchor even if a future active proof is different. |
| `original_control_digest`, `settlement_digest`, `registry_scope` | Digests of the original account-control publication as retained by settlement, exact completed settlement file, and original registry scope. Derive and compare independently. |
| `writing_child`, `writing_root`, `namespace` | Exact original writing child ID and physical witness from the immutable settlement, plus the native-nominated nonzero feature namespace ID. Same through every event. |
| `migration_operation`, `migration_intent` | Nonzero original migration operation ID and digest of its separately authorized frozen intent, fixed by the first frame; the writer's exact consent canonicalization is reviewed with T003B. |
| `provisioning_operation`, `provisioning_intent` | `null` before provisioning start; thereafter fixed nonzero ID and digest of its separately authorized first-provisioning/Follow frozen intent. Reader compares exact authoritative bytes, does not recreate lost transient consent. |
| `directory`, `main`, `journal` | Physical witnesses, `null` until their corresponding created event. Once established, unchanged and distinct through the final event. |
| `store_schema`, `store_scope` | `null` until the original journal has been recorded. Thereafter integer `1` and the derived scope digest below, fixed through Ready. |

Every event repeats and matches all earlier established fields; only the indicated newly established fields may leave `null`. The permitted event sequence and associated registry row reconciliation is fixed as follows. No skip, duplicate, reordered or restarted event sequence qualifies.

| Seq/event | New fields/effect evidence | Registry reconciliation and company readiness |
| --- | --- | --- |
| 1 `migration_started` | Native nominated namespace, original migration operation and intent established; no physical directory or pair witness | Original five-table registry (extension not yet created) or the exact new table with `never_used` record tied to `H1` is migration incomplete. No empty or write grant. |
| 2 `migration_settled` | Appended after the corresponding original registry migration has committed and closed; no new fields established | Registry row exactly `never_used`, `chain_head=H1`, all provisioning fields null. Only this two-sided matched complete state can be NeverUsed. |
| 3 `provisioning_started` | Fixed provision operation and intent established before any namespace effect | Registry row may still be prior matched `never_used` or `provisioning`, `chain_head=H3`; both cases are incomplete for company data. |
| 4 `directory_created` | Establish original private dedicated directory witness | Registry stays `provisioning`, `chain_head=H3`, null object fields; independent control records the exact physical created effect. Company held. |
| 5 `main_created` | Establish original main witness | As above; company held. |
| 6 `journal_created` | Establish inactive journal witness and derived store schema/scope | Registry may still be `provisioning` with null pair fields, or exactly `ready`, `chain_head=H6`, with matching all witnesses/schema/scope after actual close. Company held until 7. |
| 7 `ready` | Appended only after actual supported company schema and initial native Follow/provision settlement plus original registry Ready commit and close | Registry must be exact `ready` with head H6, all repeated fields identical. Then and only then, and only if actual pair reads verify, project the authorized current-goal shelf. No additional event in v1. |

EOF after a complete valid prefix of events is a recognized interrupted lifecycle, not absent. What the person may then do is in [finish or set up again](followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) (not built yet). Any missing, contradictory or unsupported correlation is company unavailable. A base-only registry and no extension is unattested. A later successful joint transition that retains a prior exact matching lifecycle may complete only its own recorded intent through the independently reviewed T003B owner. T003A never appends frames, repairs, generates hashes for a new grant, advances an attempt or initializes the registry or pair.

## Set up again entry, version 2

Not built yet: see [tasks](../../finish-a-stopped-first-save/tasks.md). Until then this entry is an unknown event and the protected results are held.

This entry amends the sequence above. It is appended only by the person's [set up again](followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow), after entry 3, 4, 5 or 6 of an attempt. It has the same framing, field order and canonical encoding as a version 1 entry.

| Field | Value |
| --- | --- |
| `version` | `2` |
| `seq` | The previous entry's `seq` plus one |
| `previous` | The chain hash of the previous entry |
| `event` | `set_up_again` |
| `applicant`, `enrollment`, `selection`, `enrollment_operation`, `original_control_digest`, `settlement_digest`, `registry_scope`, `writing_child`, `writing_root` | As in the first entry |
| `namespace`, `migration_operation` | New nonzero IDs, used by no earlier entry |
| `migration_intent` | SHA-256 of the ASCII bytes `kareero-company-set-up-again-v1\0` (one NUL), the raw 32 bytes of `previous`, the 16 bytes of the new namespace and the 16 bytes of the new migration operation |
| `provisioning_operation`, `provisioning_intent`, `directory`, `main`, `journal`, `store_schema`, `store_scope` | `null` |

It takes the place of `migration_settled` for the new attempt. The events `provisioning_started`, `directory_created`, `main_created`, `journal_created` and `ready` follow it as version 1 entries which repeat its namespace, migration operation and intent. `seq` keeps counting.

The rules for a version 1 reader change as follows:

- The extension has no fixed number of entries. Its limit stays 65,536 bytes, and `seq` equals the entry's position. Nothing follows `ready`.
- `set_up_again` is accepted only after `provisioning_started`, `directory_created`, `main_created` or `journal_created`. The fields it renews are exempt from the rule that every event repeats all earlier established fields; the original identity fields are not.
- Every position counted above is taken within the latest attempt. The `never_used` head is its `migration_started` entry (`H1`) or its `set_up_again` entry, the `provisioning` head its `provisioning_started` entry and the `ready` head its `journal_created` entry.
- A `set_up_again` entry whose registry row matches it is `never_used`: an authorized empty shelf. A row which still matches the abandoned attempt is incomplete, and only set up again completes it.
- A request which began any earlier attempt is refused. It is compared with the intent of every `migration_started` and `provisioning_started` entry, each with the namespace and operations of its own attempt.
- Under the writing folder, the allowed `followed-companies-` names are the namespaces of all attempts in this log. Only the latest one is opened.

## Exact additive registry variant and reconciliation

The known unextended registry remains the exact five existing SQL table definitions in `applicant_enrollment_bootstrap/linux/registry/schema.rs`; require those actual stored definition strings, the existing signature/version, original scope, original intent/binding/receipt, and the same active-selection and first-only cardinality constraints where the operation requires them. The only other supported structural variant is those five unchanged definitions plus the following single exact SQL definition. Retain the five original rows/tables and original registry version `1`; the separately versioned feature table is not the applicant registry version or a new selection. Creation and any write to this table are outside T002/T003A.

```sql
CREATE TABLE applicant_followed_companies (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    version INTEGER NOT NULL CHECK (version = 1),
    phase TEXT NOT NULL CHECK (phase IN ('never_used', 'provisioning', 'ready')),
    chain_head BLOB NOT NULL CHECK (length(chain_head) = 32),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16),
    selection BLOB NOT NULL CHECK (length(selection) = 16),
    enrollment_operation BLOB NOT NULL CHECK (length(enrollment_operation) = 16),
    original_control_digest BLOB NOT NULL CHECK (length(original_control_digest) = 32),
    settlement_digest BLOB NOT NULL CHECK (length(settlement_digest) = 32),
    registry_scope BLOB NOT NULL CHECK (length(registry_scope) = 32),
    writing_child BLOB NOT NULL CHECK (length(writing_child) = 16),
    writing_root BLOB NOT NULL,
    namespace BLOB NOT NULL CHECK (length(namespace) = 16),
    migration_operation BLOB NOT NULL CHECK (length(migration_operation) = 16),
    migration_intent BLOB NOT NULL CHECK (length(migration_intent) = 32),
    provisioning_operation BLOB CHECK (length(provisioning_operation) = 16),
    provisioning_intent BLOB CHECK (length(provisioning_intent) = 32),
    directory BLOB,
    main BLOB,
    journal BLOB,
    store_schema INTEGER CHECK (store_schema = 1),
    store_scope BLOB CHECK (length(store_scope) = 32),
    FOREIGN KEY (applicant, enrollment) REFERENCES applicant_bindings (applicant, enrollment),
    FOREIGN KEY (enrollment_operation) REFERENCES applicant_receipts (operation),
    CHECK (
        (phase = 'never_used' AND provisioning_operation IS NULL AND provisioning_intent IS NULL
            AND directory IS NULL AND main IS NULL AND journal IS NULL
            AND store_schema IS NULL AND store_scope IS NULL)
        OR (phase = 'provisioning' AND provisioning_operation IS NOT NULL AND provisioning_intent IS NOT NULL
            AND directory IS NULL AND main IS NULL AND journal IS NULL
            AND store_schema IS NULL AND store_scope IS NULL)
        OR (phase = 'ready' AND provisioning_operation IS NOT NULL AND provisioning_intent IS NOT NULL
            AND directory IS NOT NULL AND main IS NOT NULL AND journal IS NOT NULL
            AND store_schema = 1 AND store_schema IS NOT NULL AND store_scope IS NOT NULL)
    )
) STRICT
```

The quoted CREATE statement, including internal whitespace and excluding the final newline of the code fence, is the exact stored non-null `sqlite_schema.sql` definition; no extra definitions, altered base table SQL, triggers, views or application-defined functions are admitted. SQLite-generated constraint indexes with null SQL are allowed only as implied by the given definitions. The extension row is a singleton. Check actual row count one for a matched settled lifecycle; zero in a known structural extension is company incomplete/damaged. Compare every field to the authoritative frame, decoding hex IDs/digests to raw BLOBs and encoding each witness as exactly its canonical UTF-8 compact JSON bytes stored as BLOB, not text or a separate digest. `selection`, `enrollment_operation`, `writing_child` and `writing_root` must join the exact immutable original enrollment receipt, original attributable namespace intent, binding and recorded witness, independently of any current slot. `chain_head` matches H1, H3 or H6 as above. The later settlement events (2 and 7) independently confirm those actual original registry row commits; do not make a new registry row claim the hash of an event emitted only after registry close. An orphan row or a known but nonmatching phase is company unavailable. No base-row count, generation, receipt, original registry identity or original prepared journal is changed by a reader.

Use a common existing-only original preparation-prefix and registry schema classifier below all production enrollment readers, including ordinary `Capture` in saved-goal entry, active company and public-opening visits, warm named owning receipt and eligible historic `read_returning`. The original v2 base remains valid when the original prefix, original physical pair, exact base definitions/rows, intent, receipt and required active/history predicates are independently proved. A structurally recognized extension and structurally known registry variant can leave company lifecycle unavailable due incomplete or conflicting company correlation without withdrawing an independently proved original enrollment/public/historical read. The latter must not read company rows or acquire their grant. An unknown extension discriminator/version, malformed/truncated frame/trailing bytes or unknown altered registry structure is not an allowed base format and holds protected enrollment/Capture/historical/public/company results. A damaged or unverified original prefix, origin, physical registry/journal or original enrollment row also holds every dependent protected result. Ordinary saved goal and existing legacy data keep their existing independent access. First binding creation, Continue and any other original enrollment writer retain exact original strict eligibility and must not append or initialize this company extension; the migration writer is separate and remains held. Verify old original strict writes cannot claim fresh eligibility or mutate a recognized extended pair. A compatible new reader can preserve the original base predicates; an older binary holds the unsupported extended protected variant without modifying it.

## Exact company pair and relational schema

Under the verified original enrolled writing directory, the only v1 company directory name is ASCII `followed-companies-` followed by the exact lowercase 32-hex native nominated namespace ID from the matching control and original registry. Only that directory and `followed-companies.sqlite3` and `followed-companies.sqlite3-journal` inside it are authorized. Do not follow symlinks, open a peer outside the scope or infer an original from bytes at a matching name. Use native verified owner-only directory and private original single-link files with the existing Linux ObjectWitness proof, no unsupported `-wal` or `-shm`, and an inactive independently witnessed PERSIST journal. Match the directory, main and journal witnesses exactly, independently from the company database itself. Verify no company directory at the nominated name for the paired NeverUsed result. No filesystem creation or change for a read/Check. Qualify Ready only with original objects, both lifecycle records, supported schema and actual `read_prepared_pair` through close, with the original profile/goal and native company selection guards held. The main and journal identities must be distinct. For this v1 scope, bound the company main and peer each to 64 MiB and reject unexpected oversized state before SQLite open.

Compute `store_scope` as SHA-256 of ASCII `kareero-followed-companies-store-v1\0` (one NUL) followed by the UTF-8 canonical compact JSON array, in this exact order, of original control digest, settlement digest, original registry scope, applicant, enrollment, writing child, writing-root witness, namespace ID, directory witness, main witness, journal witness. All elements use the encodings defined above. The scope is bound independently by the original owner before feature content is accepted; the database identity row only confirms that same derived scope.

The exact company schema v1 comprises these five stored non-null table definitions and one non-null partial index definition; use exact stored `sqlite_schema.sql` strings without the final code-fence newline. SQLite generated indexes with null SQL are accepted only as implied by these constraints. No additional application tables, indexes, views or triggers qualify this variant. The minimum model is sufficient to persist real attributable company identities, goal reasons, frozen reviewed/current observations and exact successful Follow decisions in a later ordinary writer. No ordinary process may produce this schema under T002/T003A. The separately approved T003B/T004/T005 writer must populate these exact core fields and joins and apply the original authority/transaction validations; any later evidence or receipt extension must be explicitly versioned and qualified, not silently added to this initial reader.

```sql
CREATE TABLE followed_company_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-followed-companies'),
    version INTEGER NOT NULL CHECK (version = 1),
    scope BLOB NOT NULL CHECK (length(scope) = 32),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16)
) STRICT
```

```sql
CREATE TABLE followed_company_identities (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    name TEXT NOT NULL CHECK (length(CAST(name AS BLOB)) BETWEEN 1 AND 256),
    official_domain TEXT NOT NULL CHECK (length(CAST(official_domain AS BLOB)) BETWEEN 1 AND 253),
    qualifier TEXT CHECK (length(CAST(qualifier AS BLOB)) BETWEEN 1 AND 256),
    identity_proof TEXT NOT NULL CHECK (length(CAST(identity_proof AS BLOB)) BETWEEN 1 AND 8192)
) STRICT
```

```sql
CREATE TABLE followed_company_follows (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    reason TEXT NOT NULL CHECK (length(CAST(reason AS BLOB)) BETWEEN 1 AND 4096),
    reviewed_observation BLOB NOT NULL CHECK (length(reviewed_observation) = 16),
    current_observation BLOB NOT NULL CHECK (length(current_observation) = 16),
    check_status TEXT NOT NULL CHECK (check_status IN ('confirmed', 'unchanged', 'changed', 'unavailable', 'wrong_publisher')),
    FOREIGN KEY (company) REFERENCES followed_company_identities (id),
    FOREIGN KEY (reviewed_observation, id, company) REFERENCES followed_company_observations (id, association, company) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (current_observation, id, company) REFERENCES followed_company_observations (id, association, company) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (goal, company),
    UNIQUE (id, company),
    UNIQUE (id, goal, company)
) STRICT
```

```sql
CREATE TABLE followed_company_observations (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    source_url TEXT NOT NULL CHECK (length(CAST(source_url AS BLOB)) BETWEEN 1 AND 4096),
    final_url TEXT NOT NULL CHECK (length(CAST(final_url AS BLOB)) BETWEEN 1 AND 4096),
    publisher TEXT NOT NULL CHECK (length(CAST(publisher AS BLOB)) BETWEEN 1 AND 256),
    observed_at INTEGER NOT NULL CHECK (observed_at >= 0),
    publisher_date TEXT CHECK (length(CAST(publisher_date AS BLOB)) BETWEEN 1 AND 128),
    excerpt TEXT NOT NULL CHECK (length(CAST(excerpt AS BLOB)) BETWEEN 1 AND 16384),
    source_body_digest BLOB NOT NULL CHECK (length(source_body_digest) = 32),
    source_proof TEXT NOT NULL CHECK (length(CAST(source_proof AS BLOB)) BETWEEN 1 AND 8192),
    channel_destination TEXT CHECK (length(CAST(channel_destination AS BLOB)) BETWEEN 1 AND 4096),
    channel_scope TEXT CHECK (length(CAST(channel_scope AS BLOB)) BETWEEN 1 AND 1024),
    channel_instructions TEXT CHECK (length(CAST(channel_instructions AS BLOB)) BETWEEN 1 AND 16384),
    channel_excerpt TEXT CHECK (length(CAST(channel_excerpt AS BLOB)) BETWEEN 1 AND 16384),
    evidence_digest BLOB NOT NULL CHECK (length(evidence_digest) = 32),
    FOREIGN KEY (association, company) REFERENCES followed_company_follows (id, company) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (id, association, company),
    CHECK ((channel_destination IS NULL AND channel_scope IS NULL AND channel_instructions IS NULL AND channel_excerpt IS NULL)
        OR (channel_destination IS NOT NULL AND channel_scope IS NOT NULL AND channel_instructions IS NOT NULL AND channel_excerpt IS NOT NULL))
) STRICT
```

```sql
CREATE TABLE followed_company_follow_outcomes (
    request BLOB PRIMARY KEY CHECK (length(request) = 16),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    original_observation BLOB NOT NULL CHECK (length(original_observation) = 16),
    intent_digest BLOB NOT NULL CHECK (length(intent_digest) = 32),
    outcome TEXT NOT NULL CHECK (outcome IN ('saved', 'already_followed')),
    FOREIGN KEY (association, goal, company) REFERENCES followed_company_follows (id, goal, company),
    FOREIGN KEY (original_observation, association, company) REFERENCES followed_company_observations (id, association, company)
) STRICT
```

```sql
CREATE UNIQUE INDEX followed_company_one_original_save ON followed_company_follow_outcomes (association) WHERE outcome = 'saved'
```

The owner identity row is exactly one, with derived scope, applicant and enrollment. All native ID BLOB values are nonzero and exactly 16 bytes, not just length-matching zero IDs. `goal` is the UUID bytes of the exact native accepted saved goal. `identity_proof` canonical compact JSON has these fixed ordered keys: `version` (integer 1), `name`, `official_domain`, `qualifier` (string or null), `publisher`, `source_authority`, `jurisdiction` (string or null), `organization_identifier` (string or null), `corroboration` (nonblank bounded string). Name/domain/qualifier must match the identity columns exactly. `source_authority` is a nonblank native-established identifier; the later reviewed source policy determines admissibility, not a string asserted by the caller. `source_proof` uses the same canonical object shape for the attributable organization in that particular observation. Name and publisher are at most 256 bytes each, official domain 253 bytes, qualifier 256 bytes, source authority 1,024 bytes, jurisdiction (if supplied) 128 bytes, organization identifier (if supplied) 256 bytes and corroboration 4,096 bytes. Strings are valid UTF-8 and nonblank when required, reject NUL/control characters in display and identity fields, enforce field bounds by UTF-8 bytes, and reject leading/trailing whitespace in identity labels. Domains are lower ASCII DNS host names (IDNA represented as A-labels), with no URL path/port/userinfo, trailing dot or credentials, positively established by the separately approved source policy. An unresolved shared-domain choice needs a useful distinct qualifier before real Follow. Shelf reader does not interpret source text as new attribution or qualify an unsolicited channel. The writer review must prove positive organization/source authority before introducing these durable rows. The original source-body digest is raw SHA-256 of the bounded received source bytes; preserve its native provenance. `evidence_digest` is SHA-256 of ASCII `kareero-company-observation-v1\0` followed by compact canonical JSON array of id, association, company, source URL, final URL, publisher, observed_at integer Unix seconds, publisher date or null, exact excerpt, lowercase hex source_body_digest, source_proof canonical JSON as a JSON string, channel destination/scope/instructions/excerpt or null, in that exact order. Record IDs are lowercase 32-hex in this digest input. The reader can verify this byte binding without parsing or classifying actual company page content. Precise source lookup, identity equivalence and exact request intent formation remain separate T004/T005 approvals. A successful Follow receipt retains the original frozen intent digest and exact winning association and observation. Passive exact Check and positive no-write receipts may require later approved additive definitions; a later writer may not infer them from an empty receipt list or rewrite this schema.

## Bounded shelf projection and closed IPC

Read one original prepared-pair snapshot through its final custody check and close. Limit v1 to 10,000 identities, 10,000 follows, 50,000 observations and 50,000 successful/duplicate outcomes per original store, and at most 200 follows for the active goal. Check counts first and withhold when a bound is exceeded. Exact association uniqueness is `(goal, company)` under the native store's original scope. For current-goal positive rows require the exact matching company identity, both reviewed and current observations joined on `(id, association, company)`, and exactly one original saved outcome for the same association, goal, company and its reviewed observation. Treat a missing/mismatched join or malformed required evidence as unavailable rather than omit the damaged row. Validate bounded original row fields and canonical required proof/digest, using only corresponding current-goal related rows. The later native writer must create the initial stable company identity from its attributable reviewed source and establish positive equivalence before linking another goal's observation to that company. The shelf reader verifies the exact native company/association/receipt joins, canonical identity and observation proof, and original evidence digest; it cannot re-establish identity equivalence from label equality across goals. Later attributable observations may differ while retaining their original proof and company identity. Source equivalence and changes remain the separately approved producer's decision. Reject indistinguishable same-goal shelf labels with identical name/domain/qualifier rather than combining records or inventing a discriminator. Check foreign key integrity and exact cardinality for those rows; malformed unrelated private data grants no access. Enumerate at most 200 through a bounded fixed-order query by `name COLLATE BINARY, official_domain COLLATE BINARY, qualifier COLLATE BINARY, id` or equivalent explicitly bounded stable ordering against the same snapshot. Project only the identity label fields needed by the shelf. Do not expose native or persistent IDs, goal/applicant selections, reason, observation/excerpt, channel, receipt or proof in this increment. A Ready store with an intact original and no authorized goal association is genuinely empty. A missing namespace or original pair is never synthesized as this empty result.

Register only the main-window passive `read_followed_companies_shelf` alongside the existing company entry/return commands. Its exact invocation uses `{input:{entry:"<opaque current company child>"}}`, the existing `EntryInput` string and strict unknown-field rejection. Resolve caller and Direct goal from the current native child. No additional fields, foreign ID, purpose selector, applicant, root, goal or search term are accepted. Ordinary IPC success is a tagged object with exactly one status and the fields allowed below. Rust error serialization for stale or unauthorized child is the existing opaque snake-case string `stale_parent`; a valid currently admitted child whose company domain cannot be verified yields `unavailable`, with final same-child original recheck even on that failed domain. A retired entry always takes precedence over any computed store state. No typed refusal reveals identity or physical facts.

- `{"status":"unavailable"}` for current eligible owner with unattested, incomplete, damaged or unreadable/busy company store, or unsupported state in T002 before the reader is qualified.
- `{"status":"empty"}` only for matched positively established NeverUsed under the original verified root, or an intact Ready pair after successful scoped read of zero rows. No ordinary positive empty state is qualified by T002/T003A synthetic fixtures.
- `{"status":"available","companies":[{"name":"…","officialDomain":"…","qualifier":null}]}` for intact qualified Ready data on the current goal. `qualifier` may be a bounded string. At most 200 items. No other fields or renderer-provided record IDs.

T002 implements the actual passive command as owner-only with storage unavailable, exercising the real root visit and rechecking before release. In `src/main.ts` the existing `child.useCurrent(async () => true)` placeholder becomes an actual invocation of this named command with the live child entry; preserve the approved held wording, later-view presentation guards and Back. T002 does not interpret lifecycle formats or mount a data list. T003A extends that same command with the canonical existing-only reader and typed results; controlled native positives test the same command owner and reader, not an alternate authorization seam. No ordinary Follow, detail, history, Check, source or extra capability is registered. Ordinary positive shelf UI and exact-record commands are deferred to their reviewed integration. Cross-goal tests use the current-goal native bounded query and direct refused unsupported commands, not invented detail/receipt API on this slice.

### Statuses after a stopped first follow

Not built yet: see [tasks](../../finish-a-stopped-first-save/tasks.md). These statuses are added to the closed set above. No other field, identity or physical fact is returned.

- `{"status":"set_up_again","newEntry":true}` when [set up again](followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) is offered. `newEntry` is true when the action appends `set_up_again`, so that the page warns about earlier versions. It is false after entry 1, and when the entry is already there and the action only completes the row.
- `{"status":"unfinished_first_follow"}` when the first company is saved and the list can be finished.
- `{"status":"unfinished_save"}` when a ready store has an active journal of a stopped later save which the start-up recovery did not end. The two [journals which are left alone](followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) are not such a save: they are `unusable`.
- `{"status":"unusable"}` when Kareero positively finds storage which it cannot use.

A busy account or store and an owner which cannot be verified stay `unavailable`. `stale_parent` keeps precedence.

## Later first-company review on an unextended owner

An ordinary originally settled v2 workspace with positively verified first owner, exact eight-frame EOF and exact original five-table registry is an eligible **unextended owner** only after a native check establishes those originals and no contradictory feature reservation, candidate or apparent reserved company namespace evidence. This classification is separate from known NeverUsed and from an incomplete/damaged, unknown-format or inaccessible feature. It is not evidence that no earlier company was ever saved. While T002/T003A are the only approved stages, all unextended owners receive `unavailable` with ordinary Back; no source action is offered or granted. Never use a missing database, absence of an extension alone, or a stale claimant to decide eligibility.

When T003B migration and T004 source review are separately approved and integrated, add a distinct neutral **first review available** outcome for this positively qualified unextended first owner. The UI offers the already approved deliberate **Follow a company** form and **Look up official source** from that owner-ready state, explaining that saved company records are not yet qualified. Do not claim an empty shelf, display invented rows, require Check/re-enrollment or make any source request on entry. An incomplete, damaged, disputed or unavailable feature remains held with an appropriate Back/recovery route; never convert it to first review or new storage. Known NeverUsed or an intact Ready empty shelf uses the existing empty-shelf presentation. Both old original v2 and newly confirmed first bindings follow the same first-review route under exact owner proof. The first deliberate lookup carries only the selected public URL through separately authorized source policy; keep the private reason local. The subsequent reviewed **Follow company** consent is a distinct action, current original identity and frozen request. Its separately approved native exclusive migration and provisioning authority can create only the exact independently recorded original extension and pair, with no adoption of unknown older materials and no ordinary creation on read or lookup. A failed or uncertain migration remains held for its own exact owning recovery. No historical receipt or unproved absence grants first-use power.

Before enabling the new affordance, Product Design reviews the neutral state, action label, Back/focus and private form retention. Independent native cases compare a genuine original unextended v2, newly confirmed first binding, proven NeverUsed, intact Ready, missing/damaged original, incomplete lifecycle and stale child. Show the real native action and receiver ledger. Unextended eligible owners in both age groups can deliberately enter review, perform one approved lookup and then issue a separate reviewed first Follow without re-enrollment or Check. The passive route, unavailable/contested states and withdrawn review have zero source or company effects. The rendered first-review outcome contains no badge or claim of empty records. Once later save is accepted, cold exact local reopening and all original end-to-end gates remain mandatory. Unknown complete rollback of all independently authoritative originals has no claimed detection absent a monotonic witness; known rollback or conflicting proofs remain unavailable and cannot turn into first-review eligibility.

## Complete the read after a projection refuses rows

For a Ready pair, distinguish failure to obtain an admitted snapshot, failure reported by the projection inside an admitted snapshot and failure to complete the snapshot. At the company call site keep the projection's success or refusal as a value inside the prepared read result. This lets the existing shared reader remove its authorizer, verify original custody, cross the guarded before-close check, close the actual read connection and verify completion without committing. No projection outcome bypasses this sequence by returning a domain error directly to the shared reader.

If any outer check refuses the read, do not inspect or publish a row. Do not retry on another connection or claim a later step occurred. Recheck the still-held original pair after a successful guarded finish, before interpreting either inner outcome. Only success may confer positive continuity. A rejected projection, a failed finish or an unreadable pair yields the current unavailable outcome. The separate current-entry and owner proof at release retains precedence, including stale_parent after ownership loss. Never retry a failed projection as an empty result. Keep pre-snapshot refusal, unrelated registry and history readers, schema, owner fences, grants and writer behavior unchanged.

## Transfer the focused company opener without automatic caret recovery

On an owned Direct visit with the actual opener focused, keep that node and its minimum ancestor chain connected until focus moves. Strip its delegated action and restoration key immediately. Make it visibly unavailable and outside repeat tab order. Keep the existing label and focus ring. No native disable, concealment, inert ancestor, clone, reparenting or intervening focus. Retire the other goal content and controls and their listeners normally. Keep the existing leave checks, feature lifetime and exactly one passive native read. Do not create a retained opener for pointer entry without focus.

Mount the real heading, visible goal, honest pending status and separate usable Back once. The stored page cannot dispatch an old action. On owned settlement prepare the status and heading description while live feedback is off. Recheck ownership and actual activation release, including a held Return or Space. Transfer focus directly to that connected heading once. Retire the temporary control and empty ancestors after confirmed transfer. Preserve the same heading and Back, complete focus outlines and reading position. Neither a timer nor a second notification may supply the transfer.

Treat forward Tab during the wait as a direct path to Back from the retained opener or the existing body case. Keep natural reverse travel, competing key suppression and the original modifier and keypad behavior. A later interaction, selection, scroll, blur, hidden window or navigation permanently wins. Keep the selected evidence intact and the earlier single unowned publication policy. Clean up after real focus departure when the departing subtree is no longer selected, or on disposal. If the person remains on the unavailable control, do not pretend another request is pending. Do not strand it as a new task. Dispose on exit, abandon superseded replies and restore only the newly mounted parent action on Back.

## Keep pointer geometry through native dispatch

A pointer press takes precedence immediately. While the opener still occupies space, do not collapse it on focus change, a null-related-target microtask, collapsed selection or settlement in a way that moves the pressed control or first selection point. Preserve the layout through native activation or cancellation. Keep the existing actionless, non-tabbable semantics. Avoid any new operable target, hidden focus or stale page. Keep exact native selections and their reading position. A later departure may remove the marker when safe, without moving the chosen destination. An uninterrupted keyboard handoff must still retire it immediately after genuine transfer.

Use native pointer and click behavior. Do not intercept ordinary selection or emulate a click. Release elsewhere, pointer cancellation, blur, loss of a release event, keyboard navigation or disposal may never leave a stale guard on a later interaction. Never restore automatic heading focus for a displaced arrival or revive a superseded request.

## Keep the visible Back group through passive release

When a real primary press started on Back and its release ends without activation in the same visit, the status and Back can already be visible together although the heading and goal are above the viewport. Keep that pair readable through removal of the temporary opener or reserved status height. This is a local layout correction after native dispatch has resolved, separate from the original owned heading arrival.

Apply it only to that release's cleanup while the original connected Back remains the actual focused control, the document has focus and is visible, the status and full Back outline were already within the visible viewport before cleanup, and the complete current pair still fits. The same pointer must have released. An active press, genuine selection, later pointer or keyboard action, intentional scrolling (including wheel input before a scroll notification), window loss, cancellation or retired visit disallows correction. A browser scroll clamp caused by the cleanup itself does not establish a new user choice. Measure the existing group before that cleanup and its actual bounds after it. Use the smallest vertical viewport adjustment needed to restore the complete current status and Back outline when it is possible within the document's scroll limits. Leave the horizontal reading position intact. When both already fit without movement, leave the viewport as it is. When they cannot fit, keep natural reading and normal focused-control behavior.

Keep the temporary layout through actual activation or cancellation as before. If Back activates, return once to the original parent, with no release correction in the retired shelf. A same-target release without a click still follows its existing native-dispatch guard. Only cleanup still attributable to that passive release may be corrected. An outside release, a genuinely absent click, cancellation and a text drag are separate outcomes. If the reply is still pending at a passive release, keep the genuine pending status visible under the same bounded cleanup rule. A later reply remains subject to the existing later-reading guard. A later selection or movement cannot be undone to make the answer visible. Retire temporary layout normally. Maintain one current status, the same Back node and ordinary action, and the existing feedback path. Do not retain obsolete footprints solely for visibility, focus the heading, create a second notification, schedule a later reveal or extend the behavior to other routes.

## Place the company result outside selected text

On this visit only, when publication would replace selected progress, keep the same selected nodes, original direction, text, client positions and scroll through reply, physical release and copy. Preserve the connected Back control and its existing position even when the selection ends before Back. A return, cancellation, lost focus or an independent later input keeps its existing authority. Never prevent native selection, write the clipboard on behalf of the reader, add a focus stop, move focus automatically, or delay navigation.

Publish one current answer outside that range. Prefer a location below the Back group that cannot change either endpoint or add text to the selection. If the selection crosses into the artwork, keep its notice, summary and disclosure state unchanged. A temporary answer outside the shell follows the same centered content width and responsive inline padding as the active workspace, including at compact width and large text. Keep the answer available by ordinary scrolling if necessary and avoid horizontal overflow. Preserve the existing single live result. When the original progress is no longer selected, retire it and return the current answer to its ordinary place without a second publication or a new operation. Clear temporary state on departure.

## Show focus on the current Back button

A native press can leave the original **Back to goal** focused even when the browser no longer matches the keyboard focus selector. The calculated space around the button does not establish that the indicator was painted. On this control, use actual focus to draw the workspace outline. Use the existing solid three CSS pixel stroke and three CSS pixel offset, the current theme focus color and the system Highlight color in forced colors. Keep the native border separate from the outline.

A change in focus styling must leave the button box and page flow unchanged. It cannot initiate a scroll, move focus, delay a reply, alter accessible text, fire a click or affect another Back action. Keep the existing cancellation, reading and return rules. There is no new stored state or native operation.
