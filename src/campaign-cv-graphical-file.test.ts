// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { CvDraftService, DraftView, FileOrigin, Result } from './campaign-cv-draft';
import type { CvLayoutPreview } from './campaign-cv-layout';
import type { MaterialOperation } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';

type Composition = Pick<CvLayoutPreview, 'binding' | 'root' | 'revision' | 'layout'>;
type Review = Pick<CvLayoutPreview, 'paragraphs' | 'byteLength' | 'contentDigest'> & {
  operation: MaterialOperation; composition: Composition; photo: 'off'; state: 'reviewed' | 'save_pending' | 'saved';
  document: SavedDocument | null; origin: FileOrigin | null;
};
type Service = {
  review(view: DraftView, preview: CvLayoutPreview, requestId: string): Promise<Result<Review>>;
  save(review: Review): Promise<Result<Review>>;
  check(goalId: string, requestId: string, reviewDigest: string | null): Promise<Result<Review | null>>;
  retire(): void;
};
type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
const command = 'campaign_graphical_cv_file';
const requestId = fixtureId(972);
const pantaContext = { assessmentId: draftContext.assessmentId, selection: draftContext.selection, pantaContextId: fixtureId(938) };

function service(call: Call): Service {
  const file = (createNativeCvDraftService(call) as CvDraftService & { graphicalFile?: Service }).graphicalFile;
  expect(file?.review, 'The deliberate graphical CV file review').toBeTypeOf('function');
  expect(file?.save).toBeTypeOf('function');
  expect(file?.check).toBeTypeOf('function');
  expect(file?.retire).toBeTypeOf('function');
  return file!;
}

function fixture(context = draftContext, id = requestId) {
  const view = structuredClone(draftFixture(context, context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: '42' } : draftIdentity));
  const draft = view.review.draft;
  const narrative = { fileVersionId: fixtureId(953), contentDigest: 'c'.repeat(64), excerpt: 'Léa D’Avila\nSynthetic narrative' };
  draft.request.narrative = narrative;
  draft.paragraphs.splice(1, 0, ...narrative.excerpt.split('\n').map(text => ({ text, provenance: {
    kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest,
  } })));
  const same = 'I recorded l’atelier & stock — Genève.';
  draft.facts.slice(0, 2).forEach((fact, index) => {
    fact.contribution = index === 0 ? `${same}\n${same}` : same;
    draft.request.facts[index].wording = fact.contribution;
  });
  draft.paragraphs = [...draft.paragraphs.slice(0, 3), ...draft.facts.flatMap(fact => fact.contribution.split('\n').map(text => ({
    text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision },
  })))];
  const composition: Composition = { binding: view.binding, root: view.root, revision: view.head.operation,
    layout: { profile: 'two_columns_v1', widths: 'wider_left', startNext: view.head.order[1] } };
  const preview: CvLayoutPreview = structuredClone({ ...composition, paragraphs: draft.paragraphs, byteLength: 5981, contentDigest: '38'.repeat(32) });
  const review: Review = structuredClone({ operation: { operationId: id, reviewDigest: 'a7'.repeat(32) }, composition, photo: 'off',
    paragraphs: preview.paragraphs, byteLength: preview.byteLength, contentDigest: preview.contentDigest, state: 'reviewed', document: null, origin: null });
  const saved: Review = structuredClone({ ...review, state: 'saved', document: { fileVersionId: fixtureId(973), filename: 'CV variant.docx',
    format: 'docx', interpretation: 'document', byteLength: review.byteLength, contentDigest: review.contentDigest,
    parentVersionId: null, duplicateOf: null }, origin: { kind: 'generated', review: review.operation } });
  const pending: Review = { ...review, state: 'save_pending' };
  const goal = context.selection.goalId;
  return { view, preview, review, pending, saved, goal, same };
}

const reviewInput = (review: Review) => ({ input: { kind: 'review', requestId: review.operation.operationId,
  composition: review.composition, photo: 'off', byteLength: review.byteLength, contentDigest: review.contentDigest } });
const saveInput = (review: Review) => ({ input: { kind: 'save', goalId: review.composition.binding.scope.context.selection.goalId, operation: review.operation } });
const checkInput = (review: Review, digest: string | null = review.operation.reviewDigest) => ({ input: { kind: 'check',
  goalId: review.composition.binding.scope.context.selection.goalId, requestId: review.operation.operationId, reviewDigest: digest } });

describe('the deliberate graphical file review, save and recovery', () => {
  it.each([draftContext, pantaContext])('preserves the exact source and independently reviews and saves a file', async context => {
    const f = fixture(context);
    const call = vi.fn<Call>().mockResolvedValueOnce(f.review).mockResolvedValueOnce(f.pending).mockResolvedValueOnce(f.saved);
    const file = service(call);
    expect(await file.review(f.view, f.preview, requestId)).toEqual({ ok: true, value: f.review });
    expect(await file.save(f.review)).toEqual({ ok: true, value: f.pending });
    expect(await file.check(f.goal, requestId, f.review.operation.reviewDigest)).toEqual({ ok: true, value: f.saved });
    expect((await file.save(f.review)).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, reviewInput(f.review)], [command, saveInput(f.review)], [command, checkInput(f.review)]]);
    expect(f.saved.paragraphs.filter(p => p.text === f.same)).toHaveLength(3);
  });

  it('finds a lost Review by original ID without granting Save, then allows a deliberate exact re-review', async () => {
    const f = fixture();
    const call = vi.fn<Call>().mockRejectedValueOnce('unavailable').mockResolvedValueOnce(f.review)
      .mockResolvedValueOnce(f.review).mockResolvedValueOnce(f.saved);
    const file = service(call);
    expect((await file.review(f.view, f.preview, requestId)).ok).toBe(false);
    expect(await file.check(f.goal, requestId, null)).toEqual({ ok: true, value: f.review });
    expect((await file.save(f.review)).ok).toBe(false);
    expect(await file.review(f.view, f.preview, requestId)).toEqual({ ok: true, value: f.review });
    expect(await file.save(f.review)).toEqual({ ok: true, value: f.saved });
    expect(call.mock.calls).toEqual([[command, reviewInput(f.review)], [command, checkInput(f.review, null)],
      [command, reviewInput(f.review)], [command, saveInput(f.review)]]);
  });

  it('uses only one current presentation and retires it when the person leaves', async () => {
    const first = fixture(), second = fixture(draftContext, fixtureId(977));
    const call = vi.fn<Call>().mockResolvedValueOnce(first.review).mockResolvedValueOnce(second.review)
      .mockResolvedValueOnce(second.review).mockResolvedValueOnce(first.saved);
    const file = service(call);
    expect((await file.review(first.view, first.preview, requestId)).ok).toBe(true);
    expect((await file.review(second.view, second.preview, second.review.operation.operationId)).ok).toBe(true);
    expect((await file.save(first.review)).ok).toBe(false);
    file.retire();
    expect((await file.save(second.review)).ok).toBe(false);
    expect((await file.check(second.goal, second.review.operation.operationId, second.review.operation.reviewDigest)).ok).toBe(true);
    expect((await file.save(second.review)).ok).toBe(false);
    expect((await file.check(first.goal, requestId, first.review.operation.reviewDigest)).ok).toBe(true);
    expect(call.mock.calls).toEqual([[command, reviewInput(first.review)], [command, reviewInput(second.review)],
      [command, checkInput(second.review)], [command, checkInput(first.review)]]);
  });

  it('ignores a late older review after a newer review was shown', async () => {
    const old = fixture(), current = fixture(draftContext, fixtureId(977));
    let reply!: (value: unknown) => void;
    const delayed = new Promise(resolve => { reply = resolve; });
    const call = vi.fn<Call>().mockReturnValueOnce(delayed).mockResolvedValueOnce(current.review)
      .mockResolvedValueOnce({ ...current.saved, origin: { kind: 'generated', review: current.review.operation } });
    const file = service(call);
    const oldReply = file.review(old.view, old.preview, requestId);
    expect((await file.review(current.view, current.preview, current.review.operation.operationId)).ok).toBe(true);
    reply(old.review);
    expect((await oldReply).ok).toBe(false);
    expect((await file.save(old.review)).ok).toBe(false);
    expect((await file.save(current.review)).ok).toBe(true);
    expect(call.mock.calls).toEqual([[command, reviewInput(old.review)], [command, reviewInput(current.review)], [command, saveInput(current.review)]]);
  });

  it('does not present a retired review reply even if the same preview is still available', async () => {
    const f = fixture();
    let reply!: (value: unknown) => void;
    const delayed = new Promise(resolve => { reply = resolve; });
    const call = vi.fn<Call>().mockReturnValueOnce(delayed).mockResolvedValueOnce(f.review);
    const file = service(call);
    const result = file.review(f.view, f.preview, requestId);
    file.retire(); reply(f.review);
    expect((await result).ok).toBe(false);
    expect((await file.save(f.review)).ok).toBe(false);
    expect(await file.check(f.goal, requestId, null)).toEqual({ ok: true, value: f.review });
    expect(call.mock.calls).toEqual([[command, reviewInput(f.review)], [command, checkInput(f.review, null)]]);
  });

  it('preserves an exact confirmed version on passive read, and allows null only for missing Check', async () => {
    const f = fixture();
    const call = vi.fn<Call>().mockResolvedValueOnce(null).mockResolvedValueOnce(f.saved).mockResolvedValueOnce(null);
    const file = service(call);
    expect(await file.check(f.goal, requestId, null)).toEqual({ ok: true, value: null });
    expect(await file.check(f.goal, requestId, f.review.operation.reviewDigest)).toEqual({ ok: true, value: f.saved });
    expect((await file.save(f.saved)).ok).toBe(false);
    expect((await file.review(f.view, f.preview, requestId)).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, checkInput(f.review, null)], [command, checkInput(f.review)], [command, reviewInput(f.review)]]);
  });
});

const damagedReviews: [string, (value: Review) => unknown][] = [
  ['different operation', v => { v.operation.operationId = fixtureId(980); return v; }],
  ['different goal', v => { v.composition.binding.scope.context.selection.goalId = fixtureId(981); return v; }],
  ['different draft', v => { v.composition.binding.draftId = fixtureId(982); return v; }],
  ['different exact publication', v => { v.composition.binding.scope.publication.identity.postingId = 'another'; return v; }],
  ['different saved head', v => { v.composition.revision.reviewDigest = 'b'.repeat(64); return v; }],
  ['different layout', v => { v.composition.layout.widths = 'equal'; return v; }],
  ['different exact words', v => { v.paragraphs[4].text += '!'; return v; }],
  ['one missing repeated occurrence', v => { v.paragraphs.splice(4, 1); return v; }],
  ['same wording from a different fact', v => { v.paragraphs[4].provenance = v.paragraphs[5].provenance; return v; }],
  ['different file fingerprint', v => { v.contentDigest = 'b'.repeat(64); return v; }],
  ['different length', v => { v.byteLength++; return v; }],
  ['photo included', v => ({ ...v, photo: 'on' })],
  ['extra review field', v => ({ ...v, destination: '/unexpected' })],
  ['provided file in place of generated origin', v => ({ ...v, state: 'saved', origin: { kind: 'provided' } })],
];

describe('graphical file proof', () => {
  it.each(damagedReviews)('refuses to present %s in a Review reply', async (_label, damage) => {
    const f = fixture(), call = vi.fn<Call>(async () => damage(structuredClone(f.review)));
    const file = service(call);
    expect((await file.review(f.view, f.preview, requestId)).ok).toBe(false);
    expect((await file.save(f.review)).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, reviewInput(f.review)]]);
  });

  it.each<[string, (value: Review) => unknown]>([
    ['a foreign goal', v => { v.composition.binding.scope.context.selection.goalId = fixtureId(981); return v; }],
    ['a foreign operation', v => { v.operation.operationId = fixtureId(981); return v; }],
    ['a foreign digest', v => { v.operation.reviewDigest = 'b'.repeat(64); return v; }],
    ['conflicting source types', v => { v.composition.binding.scope.context.pantaContextId = fixtureId(982); return v; }],
    ['a malformed selection', v => { v.composition.binding.scope.context.selection.postingIndex = -1; return v; }],
    ['an unknown publication field', v => { Object.assign(v.composition.binding.scope.publication, { path: '/unexpected' }); return v; }],
    ['a first fact as column placement', v => { const p = v.paragraphs[3].provenance;
      if (p.kind === 'fact') v.composition.layout.startNext = { id: p.id, revision: p.revision }; return v; }],
    ['a missing placement echo', v => { delete (v.composition.layout as { startNext?: unknown }).startNext; return v; }],
    ['no fact body', v => { v.paragraphs.splice(3); return v; }],
    ['a late narrative', v => { v.paragraphs.push(v.paragraphs.splice(2, 1)[0]); return v; }],
    ['a reopened fact group', v => { v.paragraphs.push(v.paragraphs.splice(3, 1)[0]); return v; }],
    ['an invalid fact ID', v => { Object.assign(v.paragraphs[3].provenance, { id: 'foreign' }); return v; }],
    ['unexpected document detail', v => { Object.assign(v.document!, { path: '/unexpected' }); return v; }],
    ['a different filename', v => { v.document!.filename = 'Other.docx'; return v; }],
    ['a different length', v => { v.document!.byteLength++; return v; }],
    ['a different digest', v => { v.document!.contentDigest = 'b'.repeat(64); return v; }],
    ['a parent source', v => { v.document!.parentVersionId = fixtureId(982); return v; }],
    ['a self duplicate', v => { v.document!.duplicateOf = v.document!.fileVersionId; return v; }],
    ['a missing origin', v => ({ ...v, origin: null })],
    ['a contradictory origin operation', v => { v.origin!.review.operationId = fixtureId(982); return v; }],
    ['a changed origin digest', v => { v.origin = { kind: 'generated', review: { ...v.operation, reviewDigest: 'f'.repeat(64) } }; return v; }],
    ['an extra field in the origin', v => { Object.assign(v.origin!, { profile: 'plain' }); return v; }],
    ['a pending state claiming a document', v => ({ ...v, state: 'save_pending' })],
    ['a malformed fingerprint', v => { v.contentDigest = 'FF'.repeat(32); return v; }],
    ['inherited review fields', v => Object.assign(Object.create({ foreign: true }), v)],
  ])('refuses historical proof containing %s', async (_label, damage) => {
    const f = fixture(), call = vi.fn<Call>(async () => damage(structuredClone(f.saved)));
    expect((await service(call).check(f.goal, requestId, f.review.operation.reviewDigest)).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, checkInput(f.review)]]);
  });

  it('does not accept a mismatched Save receipt or issue a replacement claim', async () => {
    const f = fixture(), invalid = structuredClone(f.saved);
    invalid.composition.layout.widths = 'wider_right';
    const call = vi.fn<Call>().mockResolvedValueOnce(f.review).mockResolvedValueOnce(invalid).mockResolvedValueOnce(f.saved);
    const file = service(call);
    expect((await file.review(f.view, f.preview, requestId)).ok).toBe(true);
    expect((await file.save(f.review)).ok).toBe(false);
    expect((await file.save(f.review)).ok).toBe(false);
    expect(await file.check(f.goal, requestId, f.review.operation.reviewDigest)).toEqual({ ok: true, value: f.saved });
    expect(call.mock.calls).toEqual([[command, reviewInput(f.review)], [command, saveInput(f.review)], [command, checkInput(f.review)]]);
  });

  it('accepts a positively resolved duplicate of a separately identified version', async () => {
    const f = fixture();
    f.saved.document!.duplicateOf = fixtureId(989);
    const call = vi.fn<Call>(async () => f.saved);
    expect(await service(call).check(f.goal, requestId, f.saved.operation.reviewDigest)).toEqual({ ok: true, value: f.saved });
  });

  it('never sends supplied words, previewed data from another head, or malformed recovery identifiers', async () => {
    const f = fixture(), call = vi.fn<Call>(), file = service(call);
    const wrong = structuredClone(f.preview); wrong.paragraphs[4].text += '!';
    expect((await file.review(f.view, wrong, requestId)).ok).toBe(false);
    expect((await file.review(f.view, f.preview, 'not a UUID')).ok).toBe(false);
    expect((await file.review(f.view, f.preview, f.view.root.operationId)).ok).toBe(false);
    expect((await file.check('different goal', requestId, null)).ok).toBe(false);
    expect((await file.check(f.goal, 'incorrect request', null)).ok).toBe(false);
    expect((await file.check(f.goal, requestId, 'incorrect digest')).ok).toBe(false);
    expect((await file.save(f.review)).ok).toBe(false);
    expect(call).not.toHaveBeenCalled();
  });
});

it('binds photo generation and the exact framed asset to review and save even for equal file bytes', async () => {
  const f = fixture();
  const native = vi.fn<Call>();
  const file = createNativeCvDraftService(native).graphicalFile!;
  const choice = { generation: fixtureId(992), choice: { assetId: fixtureId(991), width: 96, height: 64,
    format: 'png' as const, orientation: 1, mode: 'crop' as const, crop: { x: 16, y: 0, side: 64 } } };
  const sibling = { ...choice, generation: fixtureId(993) };
  const included = { ...f.review, photo: choice };
  native.mockResolvedValueOnce({ ...included, photo: sibling });
  expect((await file.review(f.view, f.preview, requestId, choice)).ok).toBe(false);
  expect((await file.save(included as never)).ok).toBe(false);
  native.mockResolvedValueOnce(included);
  expect(await file.review(f.view, f.preview, requestId, choice)).toEqual({ ok: true, value: included });
  const reviewed = { ...included, state: 'reviewed' as const, document: null, origin: null };
  expect((await file.save({ ...reviewed, photo: sibling })).ok).toBe(false);
  native.mockResolvedValueOnce({ ...f.saved, photo: sibling });
  expect((await file.save(reviewed)).ok).toBe(false);
  expect(native.mock.calls[0][1]?.input).toMatchObject({ photo: choice });
  expect(native.mock.calls).toHaveLength(3);
});
