# Finish an interrupted personal report

This completes the Direct Linux recovery in [FR-006](../spec.md) and
[the original operation contract](prior-application-history.md). A person
tried to record a prior application. The original request survived, but
History cannot yet show whether their report was saved. The aim is to finish
that same record and restore normal use of this posting.

## Show what happened before offering a decision

Use the original History child and the complete read for this one posting.
Keep the applicant on the same row with their goal, vacancy reference, original
save number, channel and optional application date. Preserve other reports,
withdrawals, pending corrections and the distinction from a Kareero attempt.
Keep **Check this report** passive, including after a lost response. An
unconfirmed original is not an empty history. No visit, read, timer, earlier
choice, repeated key or Check can start settlement or retry.

1. For a retained, unfinished original, explain beside **Resolve this save**
   that this can stop an unfinished save, but cannot record a report or send
   an application. Keep Check and Back usable. A held press must not activate
   a subsequent action.
2. On this deliberate choice, the native writer resolves exactly that original.
   If a report won, show its own receipt. Otherwise require positive absence
   and a durable fence that excludes the original invocation. On success
   show the same number and original fields, explain that the first save did
   not complete, and offer **Retry this report**. The person can leave without
   recording it. After restart the same explicit resolution can reestablish
   permission for an already fenced, absent original. A previous child cannot
   authorize the new one.
3. Only a separate deliberate Retry can record the frozen original. Never
   re-enter the fields, replace the original request, claim another report,
   increment its save number or retry delivery. Use the existing saved
   receipt and complete History refresh. Keep a confirmed receipt visible
   even when refresh is unavailable. Reconcile a previously absent original
   with a committed one only on matching positive original evidence. Enable
   new records and changes only after the current complete projection permits
   them. Lost replies return to passive Check. Never silently retry.
4. If a form has just lost its response, use the same path for a matching
   retained admission after Check or a cold return. An unowned form, a
   request with no admission, a different posting, a same-title job and a
   later equal report confer no authority. Do not lose entered values when
   refreshing or when the outcome remains uncertain.

## Narrow native contract

Keep the existing privileged local main-window personal-report permission
and prior-application purpose, with two distinct, strict inputs. No authority
is added to the bare goal, shortlist or generic History readers. Other
platforms cannot act. No path, owner, posting or new fields supplied by
the renderer can select another original.

- `prepare_prior_application_report_retry` takes
  `{ entry, request, saveNumber }` with the full existing ReportRequest.
  Check the existing owned admission, original number and unchanged frozen
  fields before any write, then again at the registered owner. Serialize
  against the earlier invocation in writer order. A committed result uses
  the existing ReportResult. Only a verified, unspent durable fence and a
  separate exact reread may return
  `{ kind: "retry_offered", posting, request, saveNumber, consentId }`.
  Use one opaque fresh UUID bound to the exact original, current form, scope
  and storage. No receipt or offer for missing or contradictory evidence.
- `retry_prior_application_report` takes the same strict input plus that
  `consentId`. Return only the existing ReportResult. Verify the current
  original and its matching consent. Record the single retry invocation,
  spend the fence, write the report, first revision and committed operation
  in **one transaction**. After rollback, a new deliberate resolution can
  recover the unspent fence. After commit, the original Check returns the
  receipt. A repeated action checks the same original or holds. It cannot
  issue another report. No automatic reactivation of old consent.
- Keep existing-only access to the already verified enrolled store, writer
  lock, committed file witnesses, original applicant and selection, exact
  posting occurrence, live parent and child through the guarded transaction,
  closed reread and publication. Hold if any check is missing, uncertain,
  withdrawn or replaced. Permit no first-use setup, repair or trust in an
  empty result. Earlier saves remain reachable at the admission bound of 20.
  No alteration of employer, delivery, contacts, preferences, assessment,
  correction or duplicate-prevention data. No network or provider activity.

## Verification in order

- Start with a retained original that previously left the card at Check
  forever. Exercise the ordinary owner and typed command boundary, then the
  same renderer mounted against controlled responses. Challenge malformed
  or crossed inputs, save numbers, owners and responses. Verify the exact
  main permission and no new ambient or cross-platform access.
- Prove both writer orders, late original delivery to storage, two equal
  reports, a same-title sibling, the bound, explicit repeated actions, a
  lost response, rollback after spending but before insert and a new process
  after each durable boundary. Count actual requests, fences, reports and
  revisions. Include the enrolled separate-process path and keep all
  existing acceptance roles distinct.
- Verify cold and current-form recovery, a fresh Check after interruptions,
  Back and reentry, immutable channel and date, delayed and stale answers,
  one visible and announced outcome, selected text, reading position,
  keyboard and pointer, 600 × 480, doubled text and both themes. Check that
  correction and withdrawal become usable only after verified refresh.
  Keep installed evidence separate from mounted and storage checks.
