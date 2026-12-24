// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { layoutInput } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import type { HistoryItem, MaterialReview } from './campaign-reviewed-material';
import * as native from './native-campaign-reviewed-material';

type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
type Reason = 'collision' | 'unsupported' | 'unavailable';
type Item = HistoryItem | { graphical: GraphicalReview } | { graphicalUnavailable: { operationId: string; reason: Reason } };
type MixedPage = { outcome: 'available'; value: { items: Item[]; nextBefore: string | null } } | { outcome: 'unavailable' };
type Reader = (call: Call, goalId: string, before: string | null) => Promise<MixedPage>;
const goalId = draftContext.selection.goalId;
const command = 'list_campaign_materials';
const mixedInput = (before: string | null = null) => ({ input: { goalId, before, view: 'document_history' } });
const exactInput = (operationId: string) => ({ input: { goalId, before: null, operationId } });
const wirePage = (reviews: unknown[], nextBefore: string | null = null) => ({ reviews, nextBefore });
const available = (items: Item[], nextBefore: string | null = null) => ({ outcome: 'available', value: { items, nextBefore } });
const unavailable = { outcome: 'unavailable' };

function read(): Reader {
  const reader = (native as typeof native & { readDocumentHistoryPage?: Reader }).readDocumentHistoryPage;
  expect(reader, 'The mixed goal document history reader').toBeTypeOf('function');
  return reader!;
}

function plain(id: number, kind: 'cv' | 'letter' = 'cv'): MaterialReview {
  const review = structuredClone(draftFixture().review);
  review.operation.operationId = fixtureId(id);
  review.draft.request.operationId = review.operation.operationId;
  review.draft.request.kind = kind;
  return review;
}

function graphical(id: number, saved = true): GraphicalReview {
  const view = structuredClone(draftFixture());
  const composition = layoutInput(view, { profile: 'two_columns_v1', widths: 'wider_right', startNext: view.head.order[1] });
  const base = { operation: { operationId: fixtureId(id), reviewDigest: 'a7'.repeat(32) }, composition,
    paragraphs: view.review.draft.paragraphs, photo: 'off' as const, byteLength: 5861, contentDigest: '38'.repeat(32) };
  if (!saved) return { ...base, state: 'reviewed', document: null, origin: null };
  return { ...base, state: 'saved', origin: { kind: 'generated', review: base.operation }, document: {
    fileVersionId: fixtureId(id + 100), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    parentVersionId: null, duplicateOf: null, byteLength: base.byteLength, contentDigest: base.contentDigest,
  } };
}
const graphWire = (review: GraphicalReview) => ({ state: 'graphical_cv', review });
const graphHoldWire = (id: number | string, reason: Reason) => ({ state: 'graphical_unavailable', goalId,
  operationId: typeof id === 'number' ? fixtureId(id) : id, reason });
function graphHeld(wire: ReturnType<typeof graphHoldWire>): Item {
  return { graphicalUnavailable: { operationId: wire.operationId, reason: wire.reason } };
}

function section() {
  const { before, root } = sectionRestoreFixture();
  const review = before.review;
  const identity = { operation: review.operation, contentDigest: review.contentDigest, root: before.root };
  return { root, review, identity, wire: { state: 'section_unavailable', goalId, ...identity } };
}

describe('goal document history uses its own mixed catalogue', () => {
  it('keeps regular CVs, letters, graphical review and file states, and unavailable identity positions in one order', async () => {
    const later = plain(980), file = graphical(970), early = graphical(960, false), letter = plain(950, 'letter');
    const holds = [graphHoldWire(940, 'collision'), graphHoldWire(930, 'unsupported'), graphHoldWire(920, 'unavailable')];
    const omitted = section();
    const call = vi.fn<Call>(async () => wirePage([later, graphWire(file), graphWire(early), letter, ...holds, omitted.wire]));
    expect(await read()(call, goalId, null)).toEqual(available([{ review: later }, { graphical: file }, { graphical: early },
      { review: letter }, ...holds.map(graphHeld), { unavailable: omitted.identity }]));
    expect(call.mock.calls).toEqual([[command, mixedInput()]]);
  });

  it('advances with the last held collision identity at the twentieth position and includes an older good neighbor', async () => {
    const first = Array.from({ length: 19 }, (_, index) => {
      const id = 980 - index;
      const review = index % 2 ? plain(id) : graphical(id);
      return 'composition' in review ? { raw: graphWire(review), item: { graphical: review } } : { raw: review, item: { review } };
    });
    const collision = graphHoldWire(961, 'collision'), next = plain(960, 'letter');
    const call = vi.fn<Call>().mockResolvedValueOnce(wirePage([...first.map(row => row.raw), collision], collision.operationId))
      .mockResolvedValueOnce(wirePage([next]));
    const list = read();
    expect(await list(call, goalId, null)).toEqual(available([...first.map(row => row.item), graphHeld(collision)], collision.operationId));
    expect(await list(call, goalId, collision.operationId)).toEqual(available([{ review: next }]));
    expect(call.mock.calls).toEqual([[command, mixedInput()], [command, mixedInput(collision.operationId)]]);
  });

  it('resolves a legacy section with the unchanged exact root read, without requesting a second mixed page', async () => {
    const omitted = section(), file = graphical(980);
    const call = vi.fn<Call>().mockResolvedValueOnce(wirePage([graphWire(file), omitted.review])).mockResolvedValueOnce(wirePage([omitted.root]));
    expect(await read()(call, goalId, null)).toEqual(available([{ graphical: file }, { review: { ...omitted.review, membershipRoot: omitted.root } }]));
    expect(call.mock.calls).toEqual([[command, mixedInput()], [command, exactInput(omitted.root.operation.operationId)]]);
  });

  it('uses the verified root already on the mixed page and preserves unrelated graphical proof', async () => {
    const omitted = section(), file = graphical(980);
    const call = vi.fn<Call>(async () => wirePage([graphWire(file), omitted.review, omitted.root]));
    expect(await read()(call, goalId, null)).toEqual(available([{ graphical: file },
      { review: { ...omitted.review, membershipRoot: omitted.root } }, { review: omitted.root }]));
    expect(call.mock.calls).toEqual([[command, mixedInput()]]);
  });

  it('keeps the mixed neighbors when a legacy supplementary root is missing', async () => {
    const omitted = section(), file = graphical(980);
    const call = vi.fn<Call>().mockResolvedValueOnce(wirePage([graphWire(file), omitted.review])).mockResolvedValueOnce(wirePage([]));
    expect(await read()(call, goalId, null)).toEqual(available([{ graphical: file }, { unavailable: omitted.identity }]));
    expect(call.mock.calls).toEqual([[command, mixedInput()], [command, exactInput(omitted.root.operation.operationId)]]);
  });

  it('never obtains Plain source proof from a collision already visible as a held graphical identity', async () => {
    const omitted = section(), file = graphical(980), collision = graphHoldWire(omitted.root.operation.operationId, 'collision');
    const call = vi.fn<Call>().mockResolvedValueOnce(wirePage([graphWire(file), omitted.review, collision])).mockResolvedValueOnce(wirePage([omitted.root]));
    expect(await read()(call, goalId, null)).toEqual(available([{ graphical: file }, { unavailable: omitted.identity }, graphHeld(collision)]));
    expect(call.mock.calls).toEqual([[command, mixedInput()]]);
  });

  it('keeps strict ordinary, exact and original letter routes unchanged and refuses a graphical row in them', async () => {
    const letter = plain(980, 'letter'), file = graphical(970);
    const call = vi.fn<Call>().mockResolvedValueOnce(wirePage([letter])).mockResolvedValueOnce(wirePage([letter]))
      .mockResolvedValueOnce(wirePage([letter])).mockResolvedValueOnce(wirePage([graphWire(file)]));
    expect(await native.readMaterialHistoryPage(call, goalId, null)).toEqual(available([{ review: letter }]));
    expect(await native.readMaterialPage(call, goalId, null, letter.operation.operationId)).toEqual({ outcome: 'available', value: { reviews: [letter], nextBefore: null } });
    expect(await native.readOriginalLetterHistory(call, goalId, letter.operation)).toEqual({ outcome: 'available', value: { reviews: [letter], nextBefore: null } });
    expect(await native.readMaterialHistoryPage(call, goalId, null)).toEqual(unavailable);
    expect(call.mock.calls).toEqual([[command, { input: { goalId, before: null } }], [command, exactInput(letter.operation.operationId)],
      [command, { input: { goalId, before: null, originalLetter: letter.operation } }], [command, { input: { goalId, before: null } }]]);
  });
});

describe('mixed catalogue boundaries', () => {
  it.each<[string, () => unknown]>([
    ['unknown wrapper', () => ({ ...graphWire(graphical(901)), state: 'unknown_format' })],
    ['missing graphical review', () => ({ state: 'graphical_cv' })],
    ['additional graphical wrapper field', () => ({ ...graphWire(graphical(901)), goalId })],
    ['an inherited wrapper field', () => Object.assign(Object.create({ extra: true }), graphWire(graphical(901)))],
    ['foreign graphical goal', () => { const review = graphical(901); review.composition.binding.scope.context.selection.goalId = fixtureId(88); return graphWire(review); }],
    ['bad graphical receipt', () => { const review = graphical(901); review.document!.filename = 'Other.docx'; return graphWire(review); }],
    ['unknown held reason', () => ({ ...graphHoldWire(901, 'unsupported'), reason: 'other' })],
    ['foreign held goal', () => ({ ...graphHoldWire(901, 'unavailable'), goalId: fixtureId(88) })],
    ['malformed held operation', () => ({ ...graphHoldWire(901, 'collision'), operationId: 'untested' })],
    ['held position with additional file', () => ({ ...graphHoldWire(901, 'collision'), review: graphical(901) })],
    ['ordinary review claiming a different family', () => ({ ...plain(901), variant: 'graphical' })],
    ['ordinary draft with extra data', () => { const review = plain(901); Object.assign(review.draft, { path: '/unexpected' }); return review; }],
    ['ordinary document with extra data', () => { const review = plain(901); const file = graphical(990).document!;
      review.state = 'saved'; review.document = { ...file, contentDigest: review.contentDigest }; Object.assign(review.document, { path: '/unexpected' }); return review; }],
    ['ordinary paragraph with additional origin data', () => { const review = plain(901); Object.assign(review.draft.paragraphs[0], { hidden: true }); return review; }],
  ])('refuses %s before attempting any supplemental source read', async (_label, damage) => {
    const omitted = section();
    const call = vi.fn<Call>(async () => wirePage([omitted.review, damage()]));
    expect(await read()(call, goalId, null)).toEqual(unavailable);
    expect(call.mock.calls).toEqual([[command, mixedInput()]]);
  });

  it('rejects unknown pages, duplicate positions across families, nonadvancing replies and cursor contradictions', async () => {
    const omitted = section(), group = Array.from({ length: 20 }, (_, index) => graphHoldWire(990 - index, 'unavailable'));
    const id = fixtureId(901), plainRow = plain(901), graphicalRow = graphWire(graphical(901)), hold = graphHoldWire(901, 'collision');
    const cases = [
      { ...wirePage([omitted.review]), view: 'material' }, { reviews: [omitted.review] },
      wirePage([plainRow, graphicalRow]), wirePage([graphicalRow, hold]), wirePage([hold, plainRow]),
      wirePage([plainRow, omitted.review]), wirePage([plainRow], id), wirePage(group, id), wirePage([...group, hold]),
      wirePage([omitted.review, hold], 'invalid'),
    ];
    for (const result of cases) {
      const call = vi.fn<Call>(async () => result);
      expect(await read()(call, goalId, null)).toEqual(unavailable);
      expect(call.mock.calls).toEqual([[command, mixedInput()]]);
    }
    for (const cursor of [id, fixtureId(900)]) {
      const call = vi.fn<Call>(async () => wirePage([hold]));
      expect(await read()(call, goalId, cursor)).toEqual(unavailable);
      expect(call.mock.calls).toEqual([[command, mixedInput(cursor)]]);
    }
  });

  it('rejects malformed goal and cursor before calling native and preserves a real native refusal', async () => {
    const call = vi.fn<Call>(async () => { throw 'unavailable'; });
    const list = read();
    expect(await list(call, 'invalid', null)).toEqual(unavailable);
    expect(await list(call, goalId, 'invalid')).toEqual(unavailable);
    expect(call).not.toHaveBeenCalled();
    expect(await list(call, goalId, null)).toEqual(unavailable);
    expect(call.mock.calls).toEqual([[command, mixedInput()]]);
  });
});
