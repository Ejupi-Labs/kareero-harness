# Feature Specification — Qualify retained CV rendering

**Feature branch** `qualify-retained-cv-rendering`

**Created** 2026-12-10

**Status** Draft for independent exact-revision approval. Specification only. Windows qualification is pending.

**Input** [Retained CV rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37), supporting [Application materials](https://github.com/Ejupi-Labs/kareero-harness/issues/33).

**Source baseline** `d9927d9925ae4804d991d71eae91287f990759bb`

## User Scenarios & Testing

### US1 — Inspect the actual pages of a saved CV (P1)

A qualification operator can reopen a reviewed, saved synthetic CV by its native version and inspect every page through the proposed Windows ARM64 toolchain. This establishes whether that version and rendering configuration can supply evidence for later preview and review work.

**Independent test.** On the existing native Windows ARM64 runner, observe the installed desktop and launch Writer in the ordinary disposable user's session. Run the short fixture from its verified saved bytes. Reconcile the saved receipt, actual input file, fresh PDF, every page image, ordered text and reviewer disposition.

1. Given the exact installed candidate, verified local tools and expected font faces, a short photo-free CV with accents and punctuation produces one nonblank A4 page. Its ordered text agrees with the reviewed source, its frame and landmarks agree with independently reviewed reference evidence, and the complete page is readable.
2. Given the longer saved CV, natural flow produces exactly two nonblank A4 pages. The reviewed last line on page one, first line on page two and final paragraph are present and in order. Whole-page review verifies both pages, including the break.
3. Given another clean attempt on the same saved bytes and configuration, the page comparison and ordered text reproduce the earlier result. Each PDF's exact digest remains available even if PDF container metadata differs.

### US2 — Refuse misleading page evidence (P1)

Independent QA can reproduce controls that fail at a known stage or show a defect on a known page. This separates readable extraction from visible page fidelity and a plausible stale file from a successful conversion.

**Independent test.** Supply the exact saved source and named control derivatives or the declared conversion fault. Compare with the bound clean reference and inspect the persisted per-case outcome.

1. A page with a known clip retains all normalized text but fails its landmark and visible checks. A blank or extra page, a missing tail and a reordered tail each fail with the expected page and landmark.
2. An unavailable Writer withholds qualification at the prerequisite stage. A nonzero exit and a hard timeout each fail conversion even when a valid old PDF with the expected name is present. The last confirmed stage and the withheld checks remain available.

### US3 — Keep the result with its saved version (P2)

A reviewer can distinguish a new version carrying the same display name from a retry of the original. This preserves the evidence the parent feature may use for later selection.

**Independent test.** Save a same-name variant with different bytes, then request the original version again after closing the fixture process. Check both bindings and earlier records.

1. Requesting the replacement with the original identity is refused before conversion. Its own native identity needs a complete fresh inspection and its own expected source and reference before it may qualify.
2. Retrying the original reopens its original saved bytes and creates a separate attempt. The earlier record and retained version remain readable and linked to their earlier results.

### Edge Cases

- A missing runner, approved installation or working staged Writer, native decoder, required font face, or trustworthy identity observation leaves the affected configuration unqualified. A partial run retains its last proven stage and the reason and scope of the gap.
- A zero exit without exactly one fresh parseable PDF, a changed input, a conflicting reference, a failed repeat, or missing whole-page review withholds a pass. Evidence that is absent is recorded separately from an observed failure.
- Font substitution forms its own explicitly named configuration with its own references, controls and review. It leaves Times New Roman qualification open unless proven separately.

## Requirements

### Functional Requirements

- **FR-001 — Native byte custody.** Extend the existing synthetic generated-material fixture through the ordinary native review and save path for `Kind::Cv`. Reopen the saved receipt and exact bytes from the isolated native store by file version, filename and SHA-256 after the producing process exits. Export those bytes with the native byte count, review binding and independent expectations. Verify the opened regular input and staged copy before use, and verify both staged input and retained source again after the attempt. The DOCX identity is the only file identity eligible for subsequent selection. [Native material contract](../career-campaign-documents/contracts/generated-campaign-materials.md)
- **FR-002 — Real Windows identities.** Bind the reviewed candidate and installed desktop image, Windows image and architecture, and intended ordinary user's session to independent observations of the desktop and actual Writer processes. Identify the official Writer 26.8.3 ARM64 MSI, actual native `soffice.com` and rendering process executable and file hashes, the separately verified native PDFium DLL through pypdfium2 5.15.2, and the enabled and selected regular and bold font files. Tie font evidence to effective use, including substitutions. [Tool and process procedure](plan.md#technical-context)
- **FR-003 — Isolated conversion.** Run the verified `soffice.com` headlessly from the standard user session with a new writable Writer profile, empty output directory and hard timeout. Require a newly created, attributable, nonempty, parseable PDF and record its digest. Bound the process tree and retain refusal, failure and timeout evidence without accepting stale output. Decode all pages with the measured PDFium DLL at the fixed scale and extract text in page order.
- **FR-004 — Expected specimens and layout.** Use a short photo-free CV and a longer CV with two nonblank naturally flowing A4 pages. Establish ordered reviewed text, page starts and ends, final paragraph, accent and punctuation landmarks, the one-inch frame and edge and landmark regions independently of the scored output. Apply the fixed geometry, text, reference and repeat comparisons to every positive page. [Page measurement protocol](plan.md#page-measurement-protocol)
- **FR-005 — Whole-page and control review.** Independent QA verifies every control against the exact run evidence. Product Design independently reviews the complete positive pages and the complete controlled clipped page against their clean counterparts and checks readable text alternatives, page-level defect locations, overlap, clipping and stranded headings or labels. Review conclusions cite exact artifact and page or stage. An automated comparison alone cannot record a qualified disposition.
- **FR-006 — Negative controls.** Cover text-preserving interior clipping, a blank page, an extra page, a missing tail, a reordered tail, unavailable Writer, failed conversion with stale output, and timed-out conversion with stale output. Confirm the pre-existing output guard separately. All controls must be correctly refused, fail inspection, or remain incomplete at the named stage. Record an expected control rejection separately from the inspection verdict. [Control matrix](plan.md#control-matrix)
- **FR-007 — Version isolation and repeatability.** Keep per-attempt evidence append-only. A same-name replacement with different bytes needs a separately checked version and a new inspection. A retry of the original uses its original bytes. Compare two clean attempts per positive version and configuration using ordered per-page text, normalized page pixels, frame and region checks. Preserve the earlier attempt and label any conflicting result.
- **FR-008 — Evidence and authority.** Use only synthetic inputs and sanitized receipts. Bind the exact candidate, prerequisite identities, input tuple, artifact digests, case expectation, page or stage, reference, evaluation and disposition, including the last completed stage and unqualified scope. Independent exact-revision approval precedes implementation. Independent QA verifies the approved criteria for the exact candidate. Bind its verdict and Product Design's visual verdict to the reviewed revisions and artifacts. Driver observations and manual judgments have explicit evidence fields. The native review, explicit save and later selection keep their existing separate authority. Test and review records confer no application, workflow dispatch, delivery or release authority. [Evidence model](data-model.md) · [Governing roles and handoff](plan.md#constitution-check)

### Key Entities

- **Saved specimen** — native immutable identity, reviewed source and staged byte witness.
- **Tool configuration** — Windows, installed candidate, renderer, decoder and font identity.
- **Page reference** — independently frozen semantic and visible claims for an exact saved specimen and configuration.
- **Attempt, case evaluation and review** — immutable link from specimen and procedure to evidence, checks, responsible reviewers and disposition.

## Success Criteria

### Measurable Outcomes

- **SC-001** — A currently reviewed candidate produces attributable evidence for one short and two flowing pages from the exact saved versions, under the intended permissions. Every page agrees with the frozen ordered text and visual criteria and has a positive independent visual review. Verify via [candidate acceptance](acceptance.md).
- **SC-002** — Every required negative reaches its named defect or failed stage, and none receives a passing inspection. The clipping control retains the entire ordered extracted text while visibly losing part of its named landmark. Verify per case and through separate QA and Product Design records.
- **SC-003** — Two independent clean attempts per qualified positive version agree under the defined repeat rule. A replacement has a new binding and evaluation, and original retry and earlier evidence remain independently readable. Verify the complete attempt and version chain.
- **SC-004** — An unavailable prerequisite or stopped attempt produces a usable last-stage record and counts zero passes for the unobserved checks. A reviewer can identify the exact candidate, prerequisites, source version, evidence, outstanding stages and authorized signoffs from the sanitized record.

## Assumptions and scope

The historical [installed document check](../../tests/hosted-desktop/windows-qualification.md#package-and-archive-replays) covers original import and cold byte readback. The baseline native code produces and retains Word bytes and supports exact native readback. Issue 37 calls for fresh rendered-page evidence for plain, photo-free generated DOCX on native Windows ARM64. The inspection PDF and images are test evidence. Product preview UI, editing, arbitrary imported DOCX fidelity, photo rendering, additional platforms, delivery and release are outside this qualification. See [delivery qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/34) for the separate delivery scope.

Fixture labels and measurement thresholds in the plan are acceptance design choices. Actual Windows measurements, final page-break placement, executable and font identities, and independent verdicts are pending.
