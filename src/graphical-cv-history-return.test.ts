// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { layoutInput, type CvLayout } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import { isGoalId, type Invoke } from './local-goals';

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren(); vi.restoreAllMocks();
});

it('returns to the same historical CV, then finds a second same-byte file after its Save reply is lost', async () => {
  const view = structuredClone(draftFixture());
  const goalId = draftContext.selection.goalId;
  const layout: CvLayout = { profile: 'two_columns_v1', widths: 'equal', startNext: null };
  const composition = layoutInput(view, layout);
  const preview = { ...composition, paragraphs: view.review.draft.paragraphs, byteLength: 4192, contentDigest: 'f'.repeat(64) };
  const firstOperation = { operationId: fixtureId(713), reviewDigest: 'c'.repeat(64) };
  const firstVersion = fixtureId(802), secondVersion = fixtureId(803);
  const first: GraphicalReview = { composition, operation: firstOperation, paragraphs: preview.paragraphs,
    photo: 'off', state: 'saved', byteLength: preview.byteLength, contentDigest: preview.contentDigest,
    document: { filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      fileVersionId: firstVersion, parentVersionId: null, duplicateOf: null,
      byteLength: preview.byteLength, contentDigest: preview.contentDigest },
    origin: { kind: 'generated', review: firstOperation } };
  const frozen = structuredClone(first), savedHead = structuredClone(view);
  const captured: { review?: GraphicalReview; saved?: GraphicalReview } = {};
  const graphCommand = 'campaign_graphical_cv_file';
  const graphCheck = (operation: GraphicalReview['operation']) => ({ input: {
    kind: 'check', goalId, requestId: operation.operationId, reviewDigest: operation.reviewDigest,
  } });
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'list_campaign_materials' && input.view === 'document_history') {
      const files = captured.saved ? [first, captured.saved] : [first];
      files.sort((a, b) => b.operation.operationId.localeCompare(a.operation.operationId));
      return { reviews: files.map(review => ({ state: 'graphical_cv', review: structuredClone(review) })), nextBefore: null };
    }
    if (command === 'read_campaign_cv_draft') return structuredClone(view);
    if (command === 'preview_campaign_cv_layout') return structuredClone(preview);
    if (command === 'campaign_cv_photo') {
      const action = input.action as { kind: string };
      if (action.kind === 'open') return { ...input, result: { outcome: 'ready', generation: null, photo: null, previewPng: null,
        canUndo: false, byteLength: preview.byteLength, contentDigest: preview.contentDigest } };
      if (action.kind === 'retire') return { ...input, result: null };
    }
    if (command === graphCommand && input.kind === 'check') {
      const review = [first, captured.saved].find(item => item?.operation.operationId === input.requestId);
      if (!review || input.goalId !== goalId || input.reviewDigest !== review.operation.reviewDigest) throw Error('Wrong exact review');
      return structuredClone(review);
    }
    if (command === graphCommand && input.kind === 'review') {
      if (!isGoalId(input.requestId) || input.requestId === firstOperation.operationId || captured.review) throw Error('Wrong new review');
      const operation = { operationId: input.requestId, reviewDigest: 'a'.repeat(64) };
      captured.review = { ...first, operation, state: 'reviewed', document: null, origin: null };
      return structuredClone(captured.review);
    }
    if (command === graphCommand && input.kind === 'save') {
      if (!captured.review || captured.saved || input.goalId !== goalId) throw Error('Unexpected save');
      captured.saved = { ...captured.review, state: 'saved', origin: { kind: 'generated', review: captured.review.operation }, document: {
        filename: 'CV variant.docx', format: 'docx', interpretation: 'document', fileVersionId: secondVersion,
        parentVersionId: null, duplicateOf: firstVersion, byteLength: preview.byteLength, contentDigest: preview.contentDigest,
      } };
      // The exact file exists, but the reply to its only explicit Save is lost.
      throw 'unavailable';
    }
    throw Error('Unexpected command ' + command);
  });

  const host = document.body.appendChild(document.createElement('main'));
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const leaveHistory = vi.fn();
  const history = mountGoalMaterialHistory(host, goalId, leaveHistory, call, undefined, {
    goalId, requestId: firstOperation.operationId, reviewDigest: firstOperation.reviewDigest, focusOnMount: true,
  });
  const visible = (element: HTMLElement) => !element.closest('[hidden]');
  const button = (label: string, root: ParentNode = host) => [...root.querySelectorAll<HTMLButtonElement>('button')]
    .find(element => element.textContent === label && visible(element));
  const click = async (target: HTMLButtonElement | undefined) => {
    expect(target).toBeTruthy(); expect(target!.getAttribute('aria-disabled')).not.toBe('true');
    target!.focus(); target!.click(); await flush();
  };
  const detail = () => host.querySelector<HTMLElement>('[data-graphical-review]');
  const editor = () => host.querySelector<HTMLElement>('[data-cv-focus="heading"]');
  const fileCalls = () => call.mock.calls.filter(([command]) => command === graphCommand);
  const readInput = { input: { context: composition.binding.scope.context, draftId: composition.binding.draftId, review: composition.revision } };
  const previewInput = { input: composition };
  try {
    await flush();
    const firstDetail = detail()!;
    expect(firstDetail?.dataset.graphicalReview).toBe(firstOperation.operationId);
    expect(firstDetail.textContent).toContain(firstVersion);
    const originalReturn = button('Return to editor', firstDetail)!;
    expect(fileCalls()).toEqual([[graphCommand, graphCheck(firstOperation)]]);

    await click(originalReturn);
    expect(editor()?.textContent).toBe('Campaign CV draft');
    expect(document.activeElement).toBe(editor());
    expect(visible(firstDetail)).toBe(false);
    await click(button('Back to document review history'));
    expect(detail()).toBe(firstDetail);
    expect(visible(firstDetail)).toBe(true);
    expect(firstDetail.textContent).toContain(firstVersion);
    expect(document.activeElement).toBe(originalReturn);
    expect(editor()).toBeNull();
    expect(fileCalls()).toEqual([[graphCommand, graphCheck(firstOperation)]]);

    await click(originalReturn);
    expect(editor()).toBeTruthy();
    await click(button('Compare CV layouts'));
    const comparison = host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
    const graphical = [...comparison.querySelectorAll<HTMLInputElement>('input[type=radio]')]
      .find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!;
    expect(graphical).toBeTruthy();
    graphical.focus(); graphical.click(); await flush();
    await click(button('Preview layout', comparison));
    await click(button('Review graphical CV', comparison));
    expect(captured.review).toBeTruthy();
    const secondOperation = captured.review!.operation;
    expect(secondOperation.operationId).not.toBe(firstOperation.operationId);
    const reviewInput = { input: { kind: 'review', requestId: secondOperation.operationId, composition, photo: 'off',
      byteLength: preview.byteLength, contentDigest: preview.contentDigest } };
    const saveInput = { input: { kind: 'save', goalId, operation: secondOperation } };
    await click(button('Save this document', comparison));
    expect(captured.saved?.state).toBe('saved');
    expect(comparison.textContent).toContain('Save not confirmed');
    const handback = button('Document review history', comparison);
    expect(handback?.hidden).toBe(false);
    await click(handback);

    expect(editor()).toBeNull();
    const secondDetail = detail()!;
    expect(visible(secondDetail)).toBe(true);
    expect(secondDetail.dataset.graphicalReview).toBe(secondOperation.operationId);
    expect(secondDetail.textContent).toContain('Saved locally');
    expect(secondDetail.textContent).toContain(secondVersion);
    expect(secondDetail.textContent).toContain(preview.contentDigest);
    expect(secondDetail.textContent).not.toContain(firstVersion);
    expect(fileCalls()).toEqual([[graphCommand, graphCheck(firstOperation)], [graphCommand, reviewInput],
      [graphCommand, saveInput], [graphCommand, graphCheck(secondOperation)]]);

    const firstRow = [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')]
      .find(row => row.dataset.reviewBinding?.startsWith(firstOperation.operationId + ':graphical:'));
    await click(firstRow);
    expect(detail()?.dataset.graphicalReview).toBe(firstOperation.operationId);
    expect(detail()?.textContent).toContain(firstVersion);
    expect(detail()?.textContent).not.toContain(secondVersion);
    expect(fileCalls()).toEqual([[graphCommand, graphCheck(firstOperation)], [graphCommand, reviewInput],
      [graphCommand, saveInput], [graphCommand, graphCheck(secondOperation)], [graphCommand, graphCheck(firstOperation)]]);
    expect(call.mock.calls.filter(([command]) => command === 'read_campaign_cv_draft'))
      .toEqual([['read_campaign_cv_draft', readInput], ['read_campaign_cv_draft', readInput]]);
    expect(call.mock.calls.filter(([command]) => command === 'preview_campaign_cv_layout'))
      .toEqual(Array.from({ length: 3 }, () => ['preview_campaign_cv_layout', previewInput]));
    expect(call.mock.calls.every(([command]) => ['list_campaign_materials', 'read_campaign_cv_draft',
      'preview_campaign_cv_layout', 'campaign_cv_photo', 'campaign_cv_wording', graphCommand].includes(command))).toBe(true);
    // The only wording command is the read which comes before the layouts open.
    expect(call.mock.calls.filter(([command]) => command === 'campaign_cv_wording')
      .map(([, args]) => (args?.input as { action: string }).action)).toEqual(['latest']);
    expect(call.mock.calls.filter(([command]) => command === 'campaign_cv_photo').map(([, args]) =>
      (args?.input as { action: { kind: string } }).action.kind)).toEqual(['open', 'retire']);
    expect(first).toEqual(frozen);
    expect(view).toEqual(savedHead);
    expect(captured.saved?.document?.duplicateOf).toBe(firstVersion);
    expect(captured.saved?.contentDigest).toBe(first.contentDigest);
    expect(leaveHistory).not.toHaveBeenCalled();
  } finally { history.dispose(); }
});
