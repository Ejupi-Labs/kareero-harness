// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { layoutInput, type CvLayoutPreview } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import type { CvDraftWorkspace, DraftView } from './campaign-cv-draft';
import type { Invoke } from './local-goals';

type Options = { review: GraphicalReview; call: Invoke; workspace?: CvDraftWorkspace; active: () => boolean; onBack: () => void };
type Resume = (host: HTMLElement, options: Options) => Promise<{ dispose(): void } | null>;
const modules = import.meta.glob<{ resumeGraphicalDraft?: Resume }>('./graphical-cv-history-editor.ts', { eager: true });
function resume(): Resume {
  const action = modules['./graphical-cv-history-editor.ts']?.resumeGraphicalDraft;
  expect(action, 'Return to the current retained CV editor').toBeTypeOf('function');
  return action!;
}
const command = 'read_campaign_cv_draft';
const previewCommand = 'preview_campaign_cv_layout';
const pantaContext = { assessmentId: draftContext.assessmentId, selection: draftContext.selection, pantaContextId: fixtureId(938) };
const automatic = { profile: 'two_columns_v1', widths: 'equal', startNext: null } as const;
const currentPreview = (view: DraftView): CvLayoutPreview => structuredClone({ ...layoutInput(view, automatic),
  paragraphs: view.review.draft.paragraphs, byteLength: 6289, contentDigest: '4a'.repeat(32) });
const readInput = (review: GraphicalReview) => ({ input: { context: review.composition.binding.scope.context,
  draftId: review.composition.binding.draftId, review: review.composition.revision } });
const previewInput = (view: DraftView) => ({ input: layoutInput(view, automatic) });

function historical(view: DraftView): GraphicalReview {
  const composition = layoutInput(view, { profile: 'two_columns_v1', widths: 'wider_right', startNext: view.head.order[1] });
  const operation = { operationId: fixtureId(974), reviewDigest: 'e7'.repeat(32) };
  return structuredClone({ operation, composition, paragraphs: view.review.draft.paragraphs, photo: 'off', state: 'saved',
    byteLength: 5981, contentDigest: '83'.repeat(32), origin: { kind: 'generated', review: operation }, document: {
      fileVersionId: fixtureId(975), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      parentVersionId: null, duplicateOf: null, byteLength: 5981, contentDigest: '83'.repeat(32),
    } });
}

function fixture(context = draftContext) {
  const identity = context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: '42' } : draftIdentity;
  const root = structuredClone(draftFixture(context, identity));
  const second = structuredClone(draftFixture(context, identity, 2, [...root.head.order].reverse(), root.head));
  return { root, second, earlier: historical(root), later: historical(second) };
}

function surface() {
  const wrapper = document.body.appendChild(document.createElement('main'));
  const history = wrapper.appendChild(document.createElement('section'));
  const selected = history.appendChild(document.createElement('button'));
  selected.textContent = 'Return to editor'; selected.focus();
  const target = wrapper.appendChild(document.createElement('section')); target.hidden = true;
  return { history, selected, target };
}
const sections = (target: HTMLElement) => [...target.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')]
  .map(node => node.dataset.cvFocus?.slice('section-'.length));
const heading = (target: HTMLElement) => target.querySelector('[data-cv-focus="heading"]');
const backButton = (target: HTMLElement) => target.querySelector<HTMLButtonElement>('[data-cv-focus="back"]')!;
afterEach(() => { document.getSelection()?.removeAllRanges(); document.body.replaceChildren(); vi.restoreAllMocks(); });

describe('return from the frozen graphical file to the actual live editor', () => {
  it.each([draftContext, pantaContext])('opens the same saved CV in its original typed source', async context => {
    const f = fixture(context), { target, selected, history } = surface(), original = structuredClone(f.earlier);
    const call = vi.fn<Invoke>().mockResolvedValueOnce(f.root).mockResolvedValueOnce(currentPreview(f.root));
    const remember = vi.fn(), lookup = vi.fn(() => undefined);
    const workspace: CvDraftWorkspace = { holdLeave: () => () => {}, orderIntent: lookup, rememberOrder: remember };
    let editor: { dispose(): void } | null = null;
    const onBack = vi.fn(() => { editor?.dispose(); target.remove(); selected.focus(); });
    editor = await resume()(target, { review: f.earlier, call, workspace, active: () => true, onBack });
    try {
      expect(editor).toBeTruthy();
      expect(target.hidden).toBe(false);
      expect(heading(target)?.textContent).toBe('Campaign CV draft');
      expect(document.activeElement).toBe(heading(target));
      expect(sections(target)).toEqual(f.root.head.order.map(ref => ref.id));
      expect(lookup).toHaveBeenCalledWith(f.root.binding);
      expect(call.mock.calls).toEqual([[command, readInput(f.earlier)], [previewCommand, previewInput(f.root)]]);
      backButton(target).click();
      expect(onBack).toHaveBeenCalledOnce();
      expect(history.contains(selected)).toBe(true);
      expect(document.activeElement).toBe(selected);
      expect(f.earlier).toEqual(original);
      expect(call).toHaveBeenCalledTimes(2);
      editor = null;
    } finally { editor?.dispose(); }
  });

  it.each([draftContext, pantaContext])('opens an advanced head and leaves the earlier graphical arrangement and file untouched', async context => {
    const f = fixture(context), { target, selected } = surface(), original = structuredClone(f.earlier);
    const call = vi.fn<Invoke>().mockResolvedValueOnce(f.second).mockResolvedValueOnce(currentPreview(f.second));
    let editor: { dispose(): void } | null = null;
    const onBack = vi.fn(() => { editor?.dispose(); target.remove(); selected.focus(); });
    editor = await resume()(target, { review: f.earlier, call, active: () => true, onBack });
    try {
      expect(editor).toBeTruthy();
      expect(sections(target)).toEqual(f.second.head.order.map(ref => ref.id));
      expect(target.textContent).toContain('Revision 2');
      expect(target.textContent).not.toContain(f.earlier.document!.fileVersionId);
      expect(call.mock.calls).toEqual([[command, readInput(f.earlier)], [previewCommand, previewInput(f.second)]]);
      backButton(target).click();
      expect(onBack).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(selected);
      expect(f.earlier).toEqual(original);
      expect(call).toHaveBeenCalledTimes(2);
      editor = null;
    } finally { editor?.dispose(); }
  });

  it('uses the ordinary supplementary root and retained omission controls for a current membership revision', async () => {
    const { before, root } = sectionRestoreFixture(), earlierView = structuredClone(draftFixture());
    earlierView.review = root;
    const review = historical(earlierView), { target } = surface();
    const current = { ...before, membershipRoot: root };
    const call = vi.fn<Invoke>().mockResolvedValueOnce(before).mockResolvedValueOnce({ reviews: [root], nextBefore: null })
      .mockResolvedValueOnce(currentPreview(current));
    const editor = await resume()(target, { review, call, active: () => true, onBack: vi.fn() });
    try {
      expect(editor).toBeTruthy();
      expect(sections(target)).toEqual(current.head.order.map(ref => ref.id));
      const restore = target.querySelector<HTMLButtonElement>('[data-cv-focus^="restore-section-"]');
      expect(restore?.textContent).toBe('Restore section');
      expect(restore?.getAttribute('aria-disabled')).not.toBe('true');
      expect(call.mock.calls).toEqual([[command, readInput(review)], ['list_campaign_materials', { input: {
        goalId: review.composition.binding.scope.context.selection.goalId, before: null, operationId: current.root.operationId,
      } }], [previewCommand, previewInput(current)]]);
    } finally { editor?.dispose(); }
  });
});

describe('an ineligible, contradictory or retired return leaves the History selection intact', () => {
  it.each<[string, (view: DraftView) => DraftView | null]>([
    ['missing draft', () => null],
    ['another binding', view => { view.binding.draftId = fixtureId(980); return view; }],
    ['another goal', view => { view.binding.scope.context.selection.goalId = fixtureId(980); return view; }],
    ['another publication', view => { view.binding.scope.publication.identity.postingId = 'different'; return view; }],
    ['another root digest', view => { view.root.reviewDigest = 'b'.repeat(64); return view; }],
    ['same operation with different confirmed wording', view => {
      view.review.draft.facts[0].contribution = 'Different synthetic content.';
      view.review.draft.request.facts[0].wording = view.review.draft.facts[0].contribution;
      view.review.draft.paragraphs.splice(1, 2, { text: view.review.draft.facts[0].contribution,
        provenance: { kind: 'fact', id: view.head.order[0].id, revision: view.head.order[0].revision } });
      return view;
    }],
  ])('does not open %s', async (_label, damage) => {
    const f = fixture(), { target, selected } = surface(), onBack = vi.fn();
    const call = vi.fn<Invoke>(async () => damage(structuredClone(f.root)));
    expect(await resume()(target, { review: f.earlier, call, active: () => true, onBack })).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0);
    expect(document.activeElement).toBe(selected); expect(onBack).not.toHaveBeenCalled();
    expect(call.mock.calls).toEqual([[command, readInput(f.earlier)]]);
  });

  it('does not return an earlier root as the current head of a subsequently reviewed revision', async () => {
    const f = fixture(), { target, selected } = surface();
    const call = vi.fn<Invoke>(async () => f.root);
    expect(await resume()(target, { review: f.later, call, active: () => true, onBack: vi.fn() })).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0); expect(document.activeElement).toBe(selected);
    expect(call.mock.calls).toEqual([[command, readInput(f.later)]]);
  });

  it('refuses an older known revision ID carrying a different digest', async () => {
    const f = fixture(), { target } = surface();
    const previous = { ...f.second.head, operation: { ...f.second.head.operation, reviewDigest: 'f'.repeat(64) } };
    const current = draftFixture(draftContext, draftIdentity, 3, [...f.root.head.order], previous);
    const call = vi.fn<Invoke>(async () => current);
    expect(await resume()(target, { review: f.later, call, active: () => true, onBack: vi.fn() })).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0);
    expect(call.mock.calls).toEqual([[command, readInput(f.later)]]);
  });

  it.each(['stale_evidence', 'review_unavailable'])( 'retains the earlier History when the live authority refuses %s', async reason => {
    const f = fixture(), { target, selected } = surface(), original = structuredClone(f.earlier);
    const call = vi.fn<Invoke>().mockResolvedValueOnce(f.second).mockRejectedValueOnce(reason);
    expect(await resume()(target, { review: f.earlier, call, active: () => true, onBack: vi.fn() })).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0); expect(document.activeElement).toBe(selected);
    expect(f.earlier).toEqual(original);
    expect(call.mock.calls).toEqual([[command, readInput(f.earlier)], [previewCommand, previewInput(f.second)]]);
  });

  it('rejects a correlated current authority reply with words changed from the current revision', async () => {
    const f = fixture(), { target, selected } = surface(), preview = currentPreview(f.second);
    preview.paragraphs[1].text = 'Contradictory current output.';
    const call = vi.fn<Invoke>().mockResolvedValueOnce(f.second).mockResolvedValueOnce(preview);
    expect(await resume()(target, { review: f.earlier, call, active: () => true, onBack: vi.fn() })).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0); expect(document.activeElement).toBe(selected);
    expect(call.mock.calls).toEqual([[command, readInput(f.earlier)], [previewCommand, previewInput(f.second)]]);
  });

  it.each(['draft', 'authority'] as const)('does not open or take focus after a retired delayed %s reply', async phase => {
    const f = fixture(), { target, selected } = surface();
    let release!: (value: unknown) => void, active = true;
    const deferred = new Promise(resolve => { release = resolve; });
    const call = vi.fn<Invoke>();
    if (phase === 'draft') call.mockReturnValueOnce(deferred);
    else call.mockResolvedValueOnce(f.second).mockReturnValueOnce(deferred);
    const pending = resume()(target, { review: f.earlier, call, active: () => active, onBack: vi.fn() });
    for (let i = 0; i < 10; i++) await Promise.resolve();
    expect(call).toHaveBeenCalledTimes(phase === 'draft' ? 1 : 2);
    expect(target.hidden).toBe(true);
    active = false; release(phase === 'draft' ? f.second : currentPreview(f.second));
    expect(await pending).toBeNull();
    expect(target.hidden).toBe(true); expect(target.childNodes.length).toBe(0); expect(document.activeElement).toBe(selected);
    expect(call).toHaveBeenCalledTimes(phase === 'draft' ? 1 : 2);
  });
});
