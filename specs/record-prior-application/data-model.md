# Data model — Prior application history

These are logical product records. Physical names and storage layout are chosen after review of the native configuration and recovery requirements.

## Owned posting

| Field | Constraints and ownership |
| --- | --- |
| `OwnedPosting.ownerScope` | Required native stable applicant, attributable physical profile namespace and stable authorized goal. Equal public postings in two legitimate workspaces have distinct local owners. The live authorization and held physical objects are re-proved for each admission and release. A renderer label, goal ID or guessed path alone supplies no owner. |
| `OwnedPosting.officialIdentity` | Required issuing authority, native employer/tenant account and posting ID. Resolve through the verified saved source. Title, employer text and URL are display evidence rather than equality keys. |
| `OwnedPosting.occurrence` | Required native saved occurrence/version bound to the exact goal and official posting. Capture the selected original occurrence and rejoin its current typed selection at admission. Changed current actionability does not erase the historical original. |
| `OwnedPosting.publicReference` | Goal name, original title, employer and distinguishable public posting reference or original public source where supported. Retain the native original attribution. A later same-title posting cannot provide another observation's source or receipt. |

## Applicant report

| Field | Constraints and ownership |
| --- | --- |
| `ApplicantReport.reportId` | Stable native identity. Exactly one durable report per positively committed initial request; replay cannot create a second. A separate deliberate report has its own identity. |
| `ApplicantReport.origin` | Immutable `applicant_reported` provenance, original owner/posting/occurrence and original request association. No relationship to a fabricated attempt, preview, approval or provider receipt. |
| `ApplicantReport.reportedChannel` | `employer_website`, `email`, `other` or `unknown`. A current revision may change this value only via deliberate Correct. Preserve the value first submitted in the immutable original revision. |
| `ApplicantReport.applicationDate` | Optional calendar date, with validated year, month and day and no inferred time or timezone. Absence means unknown. A correction can set, change or remove the date; it cannot change the native record time. |
| `ApplicantReport.savedAt` | Required separately recorded native save timestamp. Immutable across replay, correction and withdrawal. Never substitute it for the applicant's supplied application date. |
| `ApplicantReport.currentRevision` | Required native current revision of the same stable report. An exact write uses the expected prior revision, advances once and keeps attributable prior revisions. Old controls hold following a newer correction or withdrawal. |
| `ApplicantReport.disposition` | Active or withdrawn. Withdrawal is an explicit attributable terminal revision against the same report. It preserves original details and provenance. Correcting a mistaken posting uses a separate report from the intended owner/goal/posting entry. |

## Report revision

| Field | Constraints and ownership |
| --- | --- |
| `ReportRevision.change` | Original Save, correction, or deliberate withdrawal. A correction touches only reported channel/date on the same posting. Retain its parent revision and command identity. Withdrawal cannot edit an actual attempt or move any report. |
| `ReportRevision.attributedAt` | Required native recording timestamp for the revision. Initial time equals the report's save time. Later revision times never change either original timestamp or the supplied date. |

## Original report operation

| Field | Constraints and ownership |
| --- | --- |
| `ReportOperation.requestId` | Required exact original request identity. Bind to the native operation and its scope. Cannot be reassigned to a different target, values, action or owner. |
| `ReportOperation.frozenIntent` | Immutable operation kind, stable owner/goal/posting plus the selected occurrence reviewed at Save, typed fields, and expected report revision for Correct/Withdraw. Compare this canonical bounded intent for replay and current retry. Resolve live authority separately and never treat stable historical data as a current permission. |
| `ReportOperation.receipt` | The durable original report/revision result, committed atomically with the report or revision. Never infer it by scanning later operations for equal fields or by seeing a current report on the same posting. |
| `ReportOperation.readDisposition` | `committed_original`, `proved_absent`, `unconfirmed` or scoped refusal. Cold read rejoins the exact owned request and frozen intent from fresh native and renderer lifetimes or holds when original custody cannot be proved. Committed requires exact original continuity. Proved absence requires positive absence of the exact original plus a fence against any late commit by its earlier invocation. Empty History or a later match cannot establish either disposition. |

## Existing records

An actual Kareero attempt retains its existing attempt and preview identity, outcome, original provider or portal receipt state and authority. The imported-history store retains its own subjects and duplicate-policy interpretation. Both may be observed separately for verification. A reported application reads/writes only its approved local namespace and cannot invent, replace or reconcile either existing record.

## Lifecycle

1. A local form has an exact current selection and unsaved typed values. Editing and Back leave no report effect.
2. A deliberate Save uses one frozen request. Its durable transaction either records one original receipt, leaves a positively provable absence, or temporarily leaves an unresolved outcome. Responding after a view leaves never confers new display authority.
3. Passive Check joins exact original ownership, request and intent. Warm repeat or cold reads return the durable original when present. In lost-response cases, a fresh native and renderer lifetime recovers original custody or holds; neither infers another operation. Retry is a separate deliberate action keeping the same request and intent once absence is positively proved, the earlier invocation is fenced and current exact authority is rejoined.
4. Correction appends a new revision to the same report. Withdrawal appends a visible historical disposition. Neither can replace the original receipt. Another exact selected posting requires its own separate deliberate Save.

## Evidence for an original Campaign attempt

The child supplies its applicant and held profile, goal, Campaign, assessment and official observation. The controlled issuer separately supplies the exact adopted `Selection` for that same child, including goal, vacancy ID, optional posting index and saved evidence revision. Compare all fields. An absent index and index zero are different. The assessment revision does not identify this saved occurrence. Keep the supplied proof attributable through release and identify it as controlled in the results.

The matched mail record supplies the original operation ID and review digest. The packet supplies its full saved receipt for comparison, never the independent selection. The page retains only the original attempt reference, preview, uncertain outcome and absent receipt alongside separately owned report rows. The live checks, file handles and staged bytes expire with this one read. No durable field or serialized shape changes.

## Selection from a saved official vacancy

In AC-003a the comparison supplies the selected vacancy. In [AC-003b](acceptance-matrix.md) the application resolves it within the existing Direct History child. The controlled outer owner supplies the applicant, goal, Campaign and assessment. The native child verifies its original binding and publication. Only direct Campaign assessments with a verified official posting qualify for this additional comparison. Preserve the existing public posting fields, report occurrence digest, continuation scope and report-only paths.

| Evidence | Meaning during this read |
| --- | --- |
| Official projection | From the original verified observation and held goal, derive the expected listing and vacancy identifiers with the existing official projection. This identifies a lookup, without establishing that the vacancy was saved. |
| Saved occurrence | The exact existing official row for that goal must agree on provider, listing and vacancy, verification and source digests, lead, source, observation and checked times. Apply the saved adoption rules. An observed row has no predecessor. A changed row has a valid earlier observation and the selected current lead. Its previous lead cannot answer the lookup. |
| Native choice | Derive the full evidence and revision with the existing assessment choice calculation using the held goal title, verified saved state and single source at index zero. Compare the full source and selection, including the distinction between `Some(0)` and `None`. Neither the Campaign revision, the packet nor a supplied expected result selects this value. |

The choice and its verification last only through this response. It adds no stored field, public identifier or wire member.

### Earlier observation on a changed vacancy

For AC-003b, apply the existing [Greenhouse](../../src-tauri/crates/provider-connections/src/greenhouse.rs) and [other official posting](../../src-tauri/crates/provider-connections/src/ats_posting.rs) text rules. Require a title. Employer and location may be absent. Preserve each present value unchanged and require nonblank text of at most 1,024 UTF-8 bytes. Tab, carriage return and line feed are the only permitted control characters.

The [official vacancy writer](../../src-tauri/src/vacancy_store.rs) stores a canonical UTC whole second representable as signed 64-bit nanoseconds. Require a strictly earlier observation with that same instant in all three earlier source times. Preserve recognized URL aliases for the same official posting. These checks establish whether this predecessor is possible. Only the current lead determines the choice.

## Campaign email shown in personal History

[AC-003c](contracts/read-the-original-campaign-email.md) projects one existing mail attempt or a proved empty channel for the current child. Its reference is the original attempt ID, a canonical lowercase hyphenated RFC 4122 version 4 UUID. Its preview is the original reviewed vacancy title. A null receipt carries the existing uncertainty. The public posting fields are a display check only. No added record, durable key, report admission, continuation or access token survives this read.

[AC-003d](contracts/read-the-accepted-campaign-email.md) adds an accepted result only for the existing settled mail source and its original matching receipt. Its four fields are status, posting, reference and preview. The original provider identifier and time remain private. This result carries no new authority and makes no claim about arrival at the employer.
