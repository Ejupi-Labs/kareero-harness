import { describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { createGraphicalFileService, type SavedGraphicalReview } from './campaign-cv-graphical-file';
import { layoutInput } from './campaign-cv-layout';
import type { MaterialReview } from './campaign-reviewed-material';
import { png } from './cv-preview-png.test-fixture';
import type { Invoke } from './local-goals';
import type { SavedBinding } from './saved-cv-inspection-contract';
import { createSavedCvPairs } from './saved-cv-pair';
import { SavedCvReceipts } from './saved-cv-receipt';

const list = 'list_campaign_materials';
const graph = 'campaign_graphical_cv_file';
const bind = 'read_saved_campaign_cv_binding';
const compare = 'compare_saved_campaign_cv_text';
const goalId = draftContext.selection.goalId;

function fixture(family: 'Campaign' | 'Panta' = 'Campaign', withPhoto = false) {
  const { assessmentId, selection, campaignId } = draftContext;
  const context = family === 'Campaign' ? { assessmentId, selection, campaignId }
    : { assessmentId, selection, pantaContextId: fixtureId(938) };
  const identity = family === 'Campaign' ? draftIdentity : { authority: 'lever', tenant: 'sample', postingId: fixtureId(939) };
  const view = structuredClone(draftFixture(context, identity));
  const publication = { ...view.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  view.binding.scope.publication = publication;
  const draft = view.review.draft;
  draft.eligibility.observationRevision = publication;
  const narrative = { fileVersionId: fixtureId(950), contentDigest: 'a'.repeat(64), excerpt: 'Café de nuit.\nCafé de nuit.' };
  draft.request.narrative = narrative;
  const narrativeSource = { kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest };
  draft.paragraphs.splice(1, 0, ...narrative.excerpt.split('\n').map(text => ({ text, provenance: narrativeSource })));
  const operation = { operationId: fixtureId(975), reviewDigest: 'c'.repeat(64) };
  const document = { fileVersionId: fixtureId(976), filename: 'CV variant.docx', format: 'docx' as const,
    interpretation: 'document' as const, contentDigest: 'd'.repeat(64), byteLength: 4192, duplicateOf: null, parentVersionId: null };
  const graphical: SavedGraphicalReview = { operation, state: 'saved', document, origin: { kind: 'generated', review: operation },
    composition: layoutInput(view, { profile: 'two_columns_v1', widths: 'wider_right', startNext: view.head.order[1] }),
    paragraphs: structuredClone(draft.paragraphs), contentDigest: document.contentDigest, byteLength: document.byteLength,
    photo: withPhoto ? { generation: fixtureId(979), choice: { assetId: fixtureId(980), width: 800, height: 400,
      format: 'png', orientation: 1, mode: 'crop', crop: { x: 200, y: 64, side: 128 } } } : 'off' };
  const plain: MaterialReview = { ...view.review, state: 'saved', document: {
    ...document, fileVersionId: fixtureId(977), contentDigest: view.review.contentDigest, byteLength: 3015,
  } };
  const { fileVersionId, filename, contentDigest, byteLength } = plain.document!;
  const { verificationId, responseSha256, contentSha256, textSha256 } = publication;
  const binding: SavedBinding = { review: plain.operation, generatedOrigin: plain.operation, fileVersionId, filename, contentDigest,
    byteLength, format: 'docx', interpretation: 'document',
    opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, postingIndex: selection.postingIndex,
      selectionRevision: selection.revision, context: family === 'Campaign' ? { kind: 'campaign', campaignId: campaignId! }
        : { kind: 'panta', pantaContextId: context.pantaContextId! },
      observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } },
    lineage: { kind: 'draft', draftId: view.binding.draftId, root: view.root, revisionId: plain.operation.operationId,
      parentRevisionId: null, claimId: plain.operation.operationId, exportedReview: plain.operation } };
  const graphContents = { paragraphs: graphical.paragraphs.map(row => row.text), previewPng: withPhoto ? png(128, 128) : null };
  const words = { state: 'matches', binding, paragraphs: draft.paragraphs.map(({ text, provenance }, index) => {
    const spelling = index === 1 ? text.normalize('NFD') : text;
    return { text: spelling, source: provenance, style: provenance.kind === 'opportunity' ? 'title' : 'body', equivalent: spelling !== text };
  }) };
  const replies: Record<string, unknown> = {
    [graph]: { goalId, operation, fileVersionId: document.fileVersionId, contentDigest: document.contentDigest,
      byteLength: document.byteLength, ...graphContents },
    [list]: { reviews: [plain], nextBefore: null },
    [bind]: { state: 'confirmed', binding },
    [compare]: words,
  };
  const call = vi.fn<Invoke>(async name => structuredClone(replies[name]));
  const graphicalService = createGraphicalFileService(async input => ({ ok: true, value: await call(graph, { input }) }));
  const receipts = new SavedCvReceipts(goalId, call);
  const pairs = createSavedCvPairs(call, goalId, receipts, graphicalService.readContents);
  const read = (signal = new AbortController().signal) => pairs.read(graphical, signal);
  return { graphical, plain, call, receipts, pairs, graphContents, words, replies, binding, read };
}

describe('the passive pair of exact saved CV versions', () => {
  it.each(['Campaign', 'Panta'] as const)('reads both originals for %s even with no Plain row on the current page', async family => {
    const f = fixture(family, family === 'Campaign');
    expect(f.call).not.toHaveBeenCalled();
    expect(await f.read()).toEqual({ state: 'matched', equivalent: true, graphical: f.graphContents,
      plain: { document: f.plain.document, paragraphs: f.words.paragraphs.map(row => row.text) } });
    expect(f.call.mock.calls.map(([name]) => name)).toEqual([graph, list, bind, compare]);
    expect(f.call).toHaveBeenNthCalledWith(2, list, { input: { goalId, before: null, operationId: f.plain.operation.operationId } });
    const plainReference = { input: { kind: 'history', goalId, operation: f.plain.operation, document: f.plain.document } };
    expect(f.call).toHaveBeenNthCalledWith(3, bind, plainReference);
    expect(f.call).toHaveBeenNthCalledWith(4, compare, plainReference);
    expect(f.receipts.last(f.plain.operation.operationId)).toBeUndefined();
  });

  it('distinguishes a proved unsaved original from an empty, unreadable or pending lookup', async () => {
    for (const [project, expected] of [
      [(row: MaterialReview) => [{ ...row, state: 'reviewed', document: null }], 'missing'],
      [(row: MaterialReview) => [{ ...row, state: 'save_pending', document: null }], 'held'],
      [() => [], 'held'],
      [(row: MaterialReview) => [row, row], 'held'],
      [() => null, 'held'],
    ] as const) {
      const f = fixture(), reviews = project(f.plain);
      f.replies[list] = reviews && { reviews, nextBefore: null };
      expect(await f.read()).toEqual({ state: expected });
      expect(f.call.mock.calls.map(([name]) => name)).toEqual([graph, list]);
    }
  });

  it('refuses another digest, publication, applicant selection, and reordered or reattributed source words', async () => {
    for (const change of [
      (row: MaterialReview) => { row.operation.reviewDigest = '9'.repeat(64); },
      (row: MaterialReview) => { row.draft.eligibility.observationRevision = { ...row.draft.eligibility.observationRevision, sourceUrl: 'https://example.test/another' }; },
      (row: MaterialReview) => { row.draft.request.selection.revision = '9'.repeat(64); },
      (row: MaterialReview) => { row.draft.paragraphs.reverse(); },
      (row: MaterialReview) => { row.draft.paragraphs[1].provenance = row.draft.paragraphs.at(-1)!.provenance; },
    ]) {
      const f = fixture(), crossed = structuredClone(f.plain);
      change(crossed);
      f.replies[list] = { reviews: [crossed], nextBefore: null };
      expect(await f.read()).toEqual({ state: 'held' });
      expect(f.call.mock.calls.map(([name]) => name)).toEqual([graph, list]);
    }
  });

  it('requires a current modern export claim for the precise draft and version', async () => {
    for (const lineage of [
      { kind: 'legacy', proof: 'generic_save_under_v2' } as const,
      { draftId: fixtureId(982) },
      { root: { operationId: fixtureId(983), reviewDigest: 'e'.repeat(64) }, parentRevisionId: fixtureId(983) },
    ]) {
      const f = fixture();
      f.replies[bind] = { state: 'confirmed', binding: { ...f.binding,
        lineage: 'kind' in lineage ? lineage : { ...f.binding.lineage, ...lineage } } };
      expect(await f.read()).toEqual({ state: 'plain' });
      expect(f.call.mock.calls.map(([name]) => name)).toEqual([graph, list, bind]);
    }
    const f = fixture();
    f.replies[bind] = { state: 'confirmed', binding: { ...f.binding, fileVersionId: fixtureId(984) } };
    expect(await f.read()).toEqual({ state: 'plain' });
    expect(f.call.mock.calls.map(([name]) => name)).toEqual([graph, list, bind]);
  });

  it('keeps visited conflicts held without retiring the independently known Plain receipt', async () => {
    const f = fixture(), replacement = structuredClone(f.plain), id = f.plain.operation.operationId;
    replacement.document!.fileVersionId = fixtureId(985);
    expect(f.receipts.observe(f.plain)).toBe(true);
    f.pairs.observe(f.plain);
    f.pairs.observe(replacement);
    f.pairs.observe(f.plain);
    expect(f.pairs.held(id)).toBe(true);
    expect(await f.read()).toEqual({ state: 'held' });
    expect(f.call).not.toHaveBeenCalled();
    expect(f.receipts.held(id)).toBe(false);
    expect(f.receipts.select(f.plain, 'history')).toBeDefined();
    const cold = fixture();
    cold.pairs.hold(id);
    cold.pairs.observe(cold.plain);
    expect(cold.pairs.held(id)).toBe(true);
    expect(await cold.read()).toEqual({ state: 'held' });
    expect(cold.call).not.toHaveBeenCalled();
  });

  it('does not replace a known Plain file with an equal-byte sibling or an unsaved projection', async () => {
    for (const absent of [false, true]) {
      const f = fixture(), id = f.plain.operation.operationId;
      const replacement = structuredClone(f.plain);
      if (absent) {
        replacement.state = 'reviewed'; replacement.document = null;
      } else {
        replacement.document!.fileVersionId = fixtureId(985);
      }
      f.pairs.observe(f.plain);
      f.replies[list] = { reviews: [replacement], nextBefore: null };
      expect(await f.read()).toEqual({ state: 'held' });
      f.replies[list] = { reviews: [f.plain], nextBefore: null };
      expect(f.pairs.held(id)).toBe(true);
      expect(await f.read()).toEqual({ state: 'held' });
    }
  });

  it('refuses noncanonical words, an incompletely decoded final paragraph and a wrong photo', async () => {
    const changed = fixture();
    changed.words.paragraphs.at(-1)!.text = 'Changed despite the equivalent flag.';
    changed.words.paragraphs.at(-1)!.equivalent = true;
    expect(await changed.read()).toEqual({ state: 'words' });
    const incomplete = fixture();
    incomplete.words.paragraphs.pop();
    expect(await incomplete.read()).not.toHaveProperty('plain');
    const cropped = fixture('Campaign', true);
    cropped.replies[graph] = { ...cropped.replies[graph] as object, previewPng: png(127, 128) };
    expect(await cropped.read()).toEqual({ state: 'graphical' });
    expect(cropped.call.mock.calls.map(([name]) => name)).toEqual([graph]);
  });

  it.each([graph, list, bind, compare])('cancels the %s cut without the next call or a late positive pair', async suspended => {
    const f = fixture();
    let started!: () => void, finish!: (value: unknown) => void;
    const entered = new Promise<void>(resolve => { started = resolve; });
    const pending = new Promise<unknown>(resolve => { finish = resolve; });
    f.call.mockImplementation(async name => {
      if (name !== suspended) return structuredClone(f.replies[name]);
      started();
      return pending;
    });
    const controller = new AbortController();
    const answer = f.read(controller.signal);
    await entered;
    controller.abort();
    expect(await answer).toEqual({ state: 'held' });
    finish(structuredClone(f.replies[suspended]));
    await Promise.resolve();
    expect(f.call.mock.calls.map(([name]) => name)).toEqual(
      [graph, list, bind, compare].slice(0, [graph, list, bind, compare].indexOf(suspended) + 1));
  });
});
