// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import type { CvDraftService, DraftView, FactReference, Result } from './campaign-cv-draft';
import type { MaterialOperation, Paragraph } from './campaign-reviewed-material';

type Layout = { profile: 'two_columns_v1'; widths: 'equal' | 'wider_left' | 'wider_right'; startNext: FactReference | null };
type LayoutPreview = { binding: DraftView['binding']; root: MaterialOperation; revision: MaterialOperation; layout: Layout;
  paragraphs: Paragraph[]; byteLength: number; contentDigest: string };
type PreviewMethod = (view: DraftView, layout: Layout) => Promise<Result<LayoutPreview>>;
type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
const command = 'preview_campaign_cv_layout';
const pantaContext = { assessmentId: draftContext.assessmentId, selection: draftContext.selection, pantaContextId: fixtureId(938) };

function preview(service: CvDraftService): PreviewMethod {
  // The missing optional method must fail this behavioral assertion on the
  // earlier revision without preventing the existing test suite from loading.
  const method = (service as CvDraftService & { previewLayout?: PreviewMethod }).previewLayout;
  expect(method, 'The passive retained CV layout comparison').toBeTypeOf('function');
  return method!;
}

const repeated = 'I organized l’atelier — café & <stock>.';
function retained(context = draftContext) {
  const view = structuredClone(draftFixture(context, context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: '42' } : draftIdentity));
  const draft = view.review.draft;
  const narrative = { fileVersionId: fixtureId(960), contentDigest: 'c'.repeat(64), excerpt: 'Léa D’Avila\nGenève · Synthetic contact' };
  draft.request.narrative = narrative;
  const contributions = ['Stock practice\n' + repeated + '\n' + repeated, repeated + '\nChecked the second crate.', 'Final handover'];
  draft.facts.forEach((fact, index) => {
    fact.contribution = contributions[index];
    draft.request.facts[index].wording = fact.contribution;
  });
  draft.paragraphs = [{ text: draft.source.listingTitle, provenance: { kind: 'opportunity' } },
    ...narrative.excerpt.split('\n').map(text => ({ text, provenance: { kind: 'narrative' as const,
      fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest } })),
    ...draft.facts.flatMap(fact => fact.contribution.split('\n').map(text => ({ text,
      provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision } })))];
  return view;
}

function authored() {
  const view = retained();
  const previous = structuredClone(view.head);
  const operation = { operationId: fixtureId(242), reviewDigest: 'd'.repeat(64) };
  view.previous = previous;
  view.head = { ...previous, operation, parent: previous.operation, ordinal: 2, authoredWordingDigest: 'e'.repeat(64) };
  view.review.operation = operation;
  view.review.draft.request.operationId = operation.operationId;
  const source = view.head.order[0];
  const edit = 'I recorded the stock count in l’atelier.';
  view.review.draft.authoredWording = { version: '1', draftId: view.binding.draftId, root: view.root,
    edits: [{ anchor: { factId: source.id, factRevision: source.revision, emittedOrdinal: 3 },
      confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'b'.repeat(64), text: edit }] };
  view.review.draft.paragraphs.filter(p => p.provenance.kind === 'fact' && p.provenance.id === source.id)[2].text = edit;
  return view;
}

function withOmission() {
  const { before, root, target } = sectionRestoreFixture();
  return { view: { ...before, membershipRoot: root }, target };
}
const layout = (view: DraftView, widths: Layout['widths'] = 'equal', section?: number): Layout => ({
  profile: 'two_columns_v1', widths, startNext: section === undefined ? null : structuredClone(view.head.order[section]),
});
const request = (view: DraftView, choice: Layout) => ({ input: {
  binding: view.binding, root: view.root, revision: view.head.operation, layout: choice,
} });
const reply = (view: DraftView, choice: Layout): LayoutPreview => structuredClone({ ...request(view, choice).input,
  paragraphs: view.review.draft.paragraphs, byteLength: 5897, contentDigest: '38'.repeat(32) });

describe('the passive retained CV layout service', () => {
  it.each(['equal', 'wider_left', 'wider_right'] as const)('uses the exact saved Panta or Campaign words for %s columns', async widths => {
    for (const context of [draftContext, pantaContext]) {
      const view = retained(context);
      const choice = layout(view, widths, 1);
      const expected = reply(view, choice);
      const call = vi.fn<Call>(async () => structuredClone(expected));
      const read = preview(createNativeCvDraftService(call));
      expect(await read(view, choice)).toEqual({ ok: true, value: expected });
      expect(await read(view, choice)).toEqual({ ok: true, value: expected });
      expect(call.mock.calls).toEqual([[command, request(view, choice)], [command, request(view, choice)]]);
      expect(view.review.draft.paragraphs.filter(p => p.text === repeated)).toHaveLength(3);
    }
  });

  it('accepts automatic flow and a one-line final section after a retained Plain file has been saved', async () => {
    const view = retained();
    view.review.state = 'saved';
    view.review.document = { fileVersionId: fixtureId(961), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      contentDigest: view.review.contentDigest, byteLength: 4987, parentVersionId: null, duplicateOf: null };
    const original = structuredClone(view);
    const call = vi.fn<Call>(async (_name, args) => reply(view, (args!.input as { layout: Layout }).layout));
    const read = preview(createNativeCvDraftService(call));
    for (const choice of [layout(view), layout(view, 'wider_right', 2)]) {
      expect(await read(view, choice)).toEqual({ ok: true, value: reply(view, choice) });
    }
    expect(call.mock.calls).toEqual([[command, request(view, layout(view))], [command, request(view, layout(view, 'wider_right', 2))]]);
    expect(view).toEqual(original);
  });

  it('keeps the one authored occurrence and later equal words in their original saved positions', async () => {
    const view = authored(), choice = layout(view, 'equal', 1);
    const expected = reply(view, choice);
    const call = vi.fn<Call>(async () => structuredClone(expected));
    expect(await preview(createNativeCvDraftService(call))(view, choice)).toEqual({ ok: true, value: expected });
    expect(expected.paragraphs.filter(p => p.text === repeated)).toHaveLength(2);
    expect(expected.paragraphs[5].text).toBe('I recorded the stock count in l’atelier.');
    expect(call).toHaveBeenCalledExactlyOnceWith(command, request(view, choice));
    const restored = structuredClone(expected);
    restored.paragraphs[5].text = repeated;
    call.mockResolvedValueOnce(restored);
    expect((await preview(createNativeCvDraftService(call))(view, choice)).ok).toBe(false);
  });

  it('does not reintroduce an omitted contribution or allow it as a column start', async () => {
    const { view, target } = withOmission();
    const choice = layout(view, 'wider_left', 1);
    const expected = reply(view, choice);
    const call = vi.fn<Call>(async () => structuredClone(expected));
    const read = preview(createNativeCvDraftService(call));
    expect(await read(view, choice)).toEqual({ ok: true, value: expected });
    expect(expected.paragraphs.some(p => p.provenance.kind === 'fact' && p.provenance.id === target.id)).toBe(false);
    const resurrected = structuredClone(expected);
    resurrected.paragraphs.splice(2, 0, { text: 'Printed labels for this vacancy.', provenance: { kind: 'fact', ...target } });
    call.mockResolvedValueOnce(resurrected);
    expect((await read(view, choice)).ok).toBe(false);
    expect((await read(view, { ...choice, startNext: target })).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, request(view, choice)], [command, request(view, choice)]]);
  });
});

const mutations: [string, (value: LayoutPreview) => unknown][] = [
  ['an absent response', () => null],
  ['a positional response', v => Object.values(v)],
  ['an extra response field', v => ({ ...v, path: 'local/unrequested.docx' })],
  ['a response with an inherited field', v => Object.assign(Object.create({ extra: true }), v)],
  ['another draft ID', v => { v.binding.draftId = fixtureId(901); return v; }],
  ['another goal', v => { v.binding.scope.context.selection.goalId = fixtureId(902); return v; }],
  ['another vacancy', v => { v.binding.scope.context.selection.vacancyId = 'c'.repeat(64); return v; }],
  ['another assessment', v => { v.binding.scope.context.assessmentId = fixtureId(903); return v; }],
  ['a different source type', v => { delete v.binding.scope.context.campaignId; v.binding.scope.context.pantaContextId = fixtureId(904); return v; }],
  ['another posting index', v => { v.binding.scope.context.selection.postingIndex = 1; return v; }],
  ['another selection revision', v => { v.binding.scope.context.selection.revision = 'e'.repeat(64); return v; }],
  ['another publication', v => { v.binding.scope.publication.identity.postingId = 'other'; return v; }],
  ['another verification', v => { v.binding.scope.publication.verificationId = fixtureId(905); return v; }],
  ['a changed publication digest', v => { v.binding.scope.publication.textSha256 = 'f'.repeat(64); return v; }],
  ['extra publication data', v => { Object.assign(v.binding.scope.publication, { path: '/unexpected' }); return v; }],
  ['extra binding data', v => { Object.assign(v.binding, { author: 'Other' }); return v; }],
  ['another root operation', v => { v.root.operationId = fixtureId(906); return v; }],
  ['a different root digest', v => { v.root.reviewDigest = 'e'.repeat(64); return v; }],
  ['another head operation', v => { v.revision.operationId = fixtureId(907); return v; }],
  ['a different head digest', v => { v.revision.reviewDigest = 'f'.repeat(64); return v; }],
  ['an extra revision field', v => { Object.assign(v.revision, { ordinal: 2 }); return v; }],
  ['another profile', v => { Object.assign(v.layout, { profile: 'other' }); return v; }],
  ['another width', v => { v.layout.widths = 'wider_right'; return v; }],
  ['automatic instead of explicit placement', v => { v.layout.startNext = null; return v; }],
  ['another section revision', v => { v.layout.startNext!.revision = fixtureId(908); return v; }],
  ['a missing placement echo', v => ({ ...v, layout: { profile: v.layout.profile, widths: v.layout.widths } })],
  ['an extra layout field', v => { Object.assign(v.layout, { words: 'Other' }); return v; }],
  ['omitted repeated words', v => { v.paragraphs.splice(5, 1); return v; }],
  ['duplicated words', v => { v.paragraphs.splice(5, 0, v.paragraphs[5]); return v; }],
  ['changed word punctuation', v => { v.paragraphs[4].text = 'I organized l’atelier — café and <stock>.'; return v; }],
  ['reordered sections', v => { [v.paragraphs[6], v.paragraphs[7]] = [v.paragraphs[7], v.paragraphs[6]]; return v; }],
  ['equal words with the other fact provenance', v => { v.paragraphs[4].provenance = v.paragraphs[6].provenance; return v; }],
  ['changed narrative digest', v => { Object.assign(v.paragraphs[1].provenance, { contentDigest: 'e'.repeat(64) }); return v; }],
  ['extra paragraph data', v => { Object.assign(v.paragraphs[4], { html: '<b>Replacement</b>' }); return v; }],
  ['extra provenance data', v => { Object.assign(v.paragraphs[0].provenance, { heading: true }); return v; }],
  ['an empty byte length', v => { v.byteLength = 0; return v; }],
  ['negative length', v => { v.byteLength = -1; return v; }],
  ['fractional length', v => { v.byteLength = 12.5; return v; }],
  ['an unsafe byte length', v => { v.byteLength = Number.MAX_SAFE_INTEGER + 1; return v; }],
  ['a text length', v => ({ ...v, byteLength: '5897' })],
  ['an uppercase SHA-256', v => { v.contentDigest = 'AB'.repeat(32); return v; }],
  ['a truncated SHA-256', v => { v.contentDigest = 'ab'.repeat(31); return v; }],
  ['a nonhex SHA-256', v => { v.contentDigest = 'zz'.repeat(32); return v; }],
];

describe('binding a layout reply to the complete current retained ledger', () => {
  it.each(mutations)('rejects %s', async (_label, damage) => {
    const view = retained(), choice = layout(view, 'equal', 1);
    const call = vi.fn<Call>(async () => damage(reply(view, choice)));
    expect((await preview(createNativeCvDraftService(call))(view, choice)).ok).toBe(false);
    expect(call).toHaveBeenCalledExactlyOnceWith(command, request(view, choice));
  });

  it.each<[string, (view: DraftView, choice: Layout) => unknown]>([
    ['the first section', (v, choice) => ({ ...choice, startNext: v.head.order[0] })],
    ['a foreign section', (_v, choice) => ({ ...choice, startNext: { id: fixtureId(910), revision: fixtureId(911) } })],
    ['a changed revision of an existing section', (_v, choice) => ({ ...choice, startNext: { ...choice.startNext!, revision: fixtureId(912) } })],
    ['unknown widths', (_v, choice) => ({ ...choice, widths: 'wide' })],
    ['unknown profile', (_v, choice) => ({ ...choice, profile: 'two_columns_v2' })],
    ['a missing nullable placement', (_v, choice) => ({ profile: choice.profile, widths: choice.widths })],
    ['undefined placement', (_v, choice) => ({ ...choice, startNext: undefined })],
    ['a positional layout', (_v, choice) => Object.values(choice)],
    ['extra layout data', (_v, choice) => ({ ...choice, paragraphs: ['Words from caller'] })],
    ['extra section data', (_v, choice) => ({ ...choice, startNext: { ...choice.startNext!, text: repeated } })],
  ])('does not ask native code to compare %s', async (_label, damage) => {
    const view = retained(), choice = layout(view, 'equal', 1);
    const call = vi.fn<Call>(async () => reply(view, choice));
    expect((await preview(createNativeCvDraftService(call))(view, damage(view, choice) as Layout)).ok).toBe(false);
    expect(call).not.toHaveBeenCalled();
  });

  it.each(['view', 'layout'] as const)('does not present a late result for a changed caller %s', async changed => {
    const view = retained(), choice = layout(view, 'equal', 1), expected = reply(view, choice);
    let release!: (value: unknown) => void;
    const held = new Promise(resolve => { release = resolve; });
    const call = vi.fn<Call>(async () => held);
    const result = preview(createNativeCvDraftService(call))(view, choice);
    if (changed === 'view') view.head.operation.reviewDigest = 'f'.repeat(64);
    else choice.widths = 'wider_left';
    release(expected);
    expect((await result).ok).toBe(false);
    expect(call.mock.calls).toEqual([[command, { input: { binding: expected.binding, root: expected.root,
      revision: expected.revision, layout: expected.layout } }]]);
  });

  it.each<[string, (view: DraftView) => void]>([
    ['a foreign goal binding', v => { v.binding.scope.context.selection.goalId = fixtureId(915); }],
    ['a contradictory head and review', v => { v.review.operation = { ...v.review.operation, reviewDigest: 'f'.repeat(64) }; }],
    ['extra binding data', v => { Object.assign(v.binding, { paragraph: repeated }); }],
    ['unsupported saved wording', v => { v.review.draft.paragraphs[4].text = 'Changed words without an authored receipt.'; }],
  ])('does not ask native code to compare %s', async (_label, damage) => {
    const view = retained(); damage(view);
    const choice = layout(view, 'equal', 1);
    const call = vi.fn<Call>(async () => reply(view, choice));
    expect((await preview(createNativeCvDraftService(call))(view, choice)).ok).toBe(false);
    expect(call).not.toHaveBeenCalled();
  });

  it('preserves the native stale-evidence refusal without making another request', async () => {
    const view = retained(), choice = layout(view);
    const call = vi.fn<Call>(async () => { throw 'stale_evidence'; });
    expect(await preview(createNativeCvDraftService(call))(view, choice)).toEqual({ ok: false, reason: 'stale_evidence' });
    expect(call).toHaveBeenCalledExactlyOnceWith(command, request(view, choice));
  });
});
