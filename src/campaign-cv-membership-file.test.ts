// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { draftContext, fixtureId } from './campaign-cv-draft.test-fixture';
import type { DraftView, ExportReceipt } from './campaign-cv-draft';
import type { MaterialReview } from './campaign-reviewed-material';
import type { WordingReceipt } from './campaign-cv-wording';

const entries = ['Direct', 'Agent'] as const;
const present = 'present_campaign_cv_draft_export', save = 'save_campaign_cv_draft_export', check = 'check_campaign_cv_draft_export';
const compareLayout = 'preview_campaign_cv_layout';
const click = async (host: HTMLElement, key: string) => { activateCv(host, key); await flushRestore(); };

function files(entry: typeof entries[number], restored = false) {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { before, after, root, target } = sectionRestoreFixture(context);
  const publication = { ...before.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  root.draft.eligibility.observationRevision = publication;
  for (const view of [before, after]) {
    view.binding.scope.publication = publication;
    view.review.draft.eligibility.observationRevision = publication;
  }
  const view = restored ? after : before, { binding, head, review } = view;
  const input = { ...binding, revision: head.operation };
  const reference = { binding, revision: head.operation };
  const presented = { ...reference, review };
  const receipt: ExportReceipt = { ...reference, origin: { kind: 'generated', review: head.operation }, document: {
    fileVersionId: fixtureId(851), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    byteLength: 2310, contentDigest: review.contentDigest, parentVersionId: null, duplicateOf: fixtureId(850),
  } };
  const pending: MaterialReview = { ...review, state: 'save_pending' };
  const saved: MaterialReview = { ...review, state: 'saved', document: receipt.document };
  const presentFile = vi.fn<() => Promise<unknown>>(async () => structuredClone(presented));
  const saveFile = vi.fn<() => Promise<unknown>>(async () => structuredClone(receipt));
  const checkFile = vi.fn<() => Promise<unknown>>(async () => structuredClone(receipt));
  const previewLayout = vi.fn<() => Promise<unknown>>(async () => { throw Error('Unexpected layout preview'); });
  const requests: [string, unknown][] = [];
  let lastPreview: { byteLength: number; contentDigest: string } | undefined;
  const block = before.review.draft.sectionMembership!.omitted[0];
  const fact = root.draft.facts.find(item => item.id === target.id)!;
  const earlier: WordingReceipt = {
    accuracyConfirmed: true, reviewDigest: '9'.repeat(64), outcome: { state: 'committed', revision: block.capturedFrom },
    wording: { candidate: block.capturedFrom, root: before.root, actor: 'Local editor', contentDigest: 'b'.repeat(64),
      request: { binding, parent: before.root, requestId: block.capturedFrom.operationId, proposed: block.effectiveParagraphs[0],
        target: { factId: target.id, factRevision: target.revision, emittedOrdinal: 1 } },
      source: { fact, originalSourceLine: 1, originalText: fact.contribution, effectiveText: fact.contribution } },
  };
  let current = view;
  const mount = (route = entry) => openSectionRestoreRoute(route, root, () => structuredClone(current), async (name, args) => {
    if (name === 'list_profile_facts') return { facts: root.draft.facts };
    requests.push([name, args?.input]);
    if (name === present) return presentFile();
    if (name === save) return saveFile();
    if (name === check) return checkFile();
    if (name === compareLayout) {
      lastPreview = await previewLayout() as typeof lastPreview;
      return lastPreview;
    }
    if (name === 'campaign_cv_photo' && lastPreview) {
      const input = args?.input as { action: { kind: string } };
      if (input.action.kind === 'retire') return { ...input, result: null };
      if (input.action.kind === 'open') return { ...input, result: {
        outcome: 'ready', generation: null, photo: null, canUndo: false, previewPng: null,
        byteLength: lastPreview.byteLength, contentDigest: lastPreview.contentDigest,
      } };
    }
    if (name === 'campaign_cv_wording' && (args?.input as { action: string }).action === 'latest') return earlier;
    throw Error(name);
  });
  return { mount, requests, input, view, after, pending, saved, presented, receipt, presentFile, saveFile, checkFile, previewLayout, target,
    setCurrent: (next: DraftView) => { current = next; } };
}

afterEach(() => {
  document.getSelection()?.removeAllRanges(); document.body.replaceChildren();
  document.documentElement.scrollTop = 0; vi.restoreAllMocks(); localStorage.clear();
});

async function checkWording(host: HTMLElement) {
  activateCv(host, 'wording-check');
  for (const label of ['Check this save', 'Back to CV draft']) {
    const button = [...host.querySelectorAll<HTMLButtonElement>('.campaign-cv-wording button')].find(b => b.textContent === label)!;
    button.focus(); button.click(); await flushRestore();
  }
}

it.each(entries.flatMap(entry => ['reviewed', 'pending', 'version', 'length', 'duplicate', 'restored', 'after save',
  'after review', 'after recovery', 'reused', 'same', 'first confirmed', 'distinct successor'].map(mode => ({ entry, mode }))))(
  'checks the known Generated file against a subsequent CV read on $entry with $mode', async ({ entry, mode }) => {
    const f = files(entry, mode === 'restored');
    const initial = { ...f.view, review: f.saved };
    if (!mode.startsWith('after') && mode !== 'first confirmed') f.setCurrent(initial);
    const { host, dispose } = await f.mount();
    if (mode.startsWith('after')) {
      if (mode === 'after review') f.presentFile.mockResolvedValueOnce({ ...f.presented, review: f.saved });
      if (mode === 'after recovery') f.saveFile.mockRejectedValueOnce('write_outcome_unknown');
      await click(host, 'present-file');
      if (mode !== 'after review') await click(host, 'save-file');
      if (mode === 'after recovery') await click(host, 'file-check');
    }
    const known = cvControl(host, 'file-saved')?.textContent;
    if (mode !== 'first confirmed') expect(known).toContain(f.receipt.document.fileVersionId);
    const later = structuredClone(initial);
    if (mode === 'reviewed' || mode === 'restored' || mode.startsWith('after')) later.review = f.view.review;
    if (mode === 'pending') later.review = f.pending;
    if (mode === 'version') later.review.document!.fileVersionId = fixtureId(801);
    if (mode === 'length') later.review.document!.byteLength++;
    if (mode === 'duplicate') later.review.document!.duplicateOf = fixtureId(807);
    const successor = structuredClone(f.after);
    successor.review.state = 'saved';
    successor.review.document = { ...f.receipt.document };
    if (mode === 'distinct successor') {
      successor.review.document.duplicateOf = f.receipt.document.fileVersionId;
      successor.review.document.fileVersionId = fixtureId(802);
    }
    const next = mode === 'distinct successor' || mode === 'reused' ? successor : later;
    f.setCurrent(next);
    const requests = f.requests.length;
    await checkWording(host);
    const held = !['same', 'first confirmed', 'distinct successor'].includes(mode);
    expect(!!cvControl(host, 'refresh')).toBe(held);
    expect(cvControl(host, 'file-check')).toBeNull();
    expect(cvControl(host, 'present-file')).toBeNull();
    expect(cvControl(host, 'save-file')).toBeNull();
    if (held) {
      expect(cvControl(host, 'file-saved')?.textContent).toBe(known);
      await click(host, 'refresh');
      expect(cvControl(host, 'file-saved')?.textContent).toBe(known);
      expect(cvControl(host, 'refresh')).toBeTruthy();
      f.setCurrent(initial); await click(host, 'refresh');
      expect(cvControl(host, 'refresh')).toBeNull();
      expect(cvControl(host, 'file-saved')?.textContent).toBe(known);
    } else {
      expect(cvControl(host, 'file-saved')?.textContent).toContain(next.review.document!.fileVersionId);
      expect(cvControl(host, 'file-saved')?.textContent).toContain('Revision ' + next.head.ordinal);
    }
    expect(f.requests.slice(requests).map(([name]) => name)).toEqual(['campaign_cv_wording']);
    dispose();
  });

it.each(entries.flatMap(entry => [
  'known length', 'known digest', 'reverse length', 'reverse digest', 'shared length', 'shared digest', 'cycle',
  'distinct', 'link', 'reverse', 'unknown', 'shared', 'absent',
].map(mode => ({ entry, mode }))))(
  'checks linked file metadata across an omission and restoration on $entry with $mode', async ({ entry, mode }) => {
    const f = files(entry);
    const earlier = structuredClone({ ...f.view, review: f.saved });
    const next = structuredClone(f.after), old = earlier.review.document!;
    const future = fixtureId(860), original = fixtureId(861);
    old.duplicateOf = mode.startsWith('shared') ? original : mode.startsWith('reverse') || mode === 'cycle' ? future : null;
    const fresh: ExportReceipt['document'] = { ...old, fileVersionId: future, duplicateOf:
      mode.startsWith('shared') || mode === 'unknown' ? original :
        mode.startsWith('known') || mode === 'link' || mode === 'cycle' ? old.fileVersionId : null };
    if (mode === 'absent') { delete old.duplicateOf; delete fresh.duplicateOf; }
    if (mode.endsWith('length')) fresh.byteLength++;
    if (mode.endsWith('digest') || mode === 'distinct') fresh.contentDigest = next.review.contentDigest = '7'.repeat(64);
    next.review.state = 'saved'; next.review.document = fresh;
    f.setCurrent(earlier);
    const { host, dispose } = await f.mount();
    f.setCurrent(next);
    await checkWording(host);
    const held = mode.endsWith('length') || mode.endsWith('digest') || mode === 'cycle';
    expect(!!cvControl(host, 'refresh')).toBe(held);
    const version = () => cvControl(host, 'file-saved')?.textContent;
    expect(version()).toContain(held ? old.fileVersionId : future);
    if (held) {
      expect(version()).toContain('Revision 3');
      fresh.byteLength = old.byteLength;
      fresh.contentDigest = next.review.contentDigest = old.contentDigest;
      if (mode === 'cycle') fresh.duplicateOf = null;
      await click(host, 'refresh');
      expect(cvControl(host, 'refresh')).toBeNull();
      expect(version()).toContain(future);
    }
    expect(version()).toContain('Revision 4');
    expect(f.requests.map(([name]) => name)).toEqual(['campaign_cv_wording']);
    dispose();
  });

it.each(entries.flatMap(entry => ['review', 'save', 'check'].flatMap(step =>
  ['reused version', 'changed duplicate'].map(conflict => ({ entry, step, conflict })))))(
  'holds a $conflict on a separate successor during $step on $entry', async ({ entry, step, conflict }) => {
    const f = files(entry);
    f.setCurrent({ ...f.view, review: f.saved });
    const { host, dispose } = await f.mount();
    f.setCurrent(f.after);
    await checkWording(host);
    expect(cvControl(host, 'file-saved')).toBeNull();
    const revision = f.after.head.operation;
    const next = { binding: f.after.binding, revision };
    const crossed: ExportReceipt = { ...next, document: f.receipt.document, origin: { kind: 'generated', review: revision } };
    const exact: ExportReceipt = { ...crossed, document: { ...crossed.document,
      fileVersionId: fixtureId(803), duplicateOf: crossed.document.fileVersionId } };
    if (conflict === 'changed duplicate') crossed.document = { ...exact.document, byteLength: exact.document.byteLength + 1 };
    f.presentFile.mockResolvedValueOnce({ ...next, review: step === 'review'
      ? { ...f.after.review, state: 'saved', document: crossed.document } : f.after.review });
    await click(host, 'present-file');
    if (step === 'review') {
      expect(cvControl(host, 'save-file')).toBeNull();
      expect(cvControl(host, 'file-saved')).toBeNull();
      expect(cvControl(host, 'refresh')).toBeTruthy();
      f.setCurrent({ ...f.after, review: { ...f.after.review, state: 'saved', document: exact.document } });
      await click(host, 'refresh');
      expect(cvControl(host, 'file-saved')?.textContent).toContain(exact.document.fileVersionId);
      expect(f.saveFile).not.toHaveBeenCalled();
    } else {
      if (step === 'save') f.saveFile.mockResolvedValueOnce(crossed);
      else f.saveFile.mockRejectedValueOnce('write_outcome_unknown');
      await click(host, 'save-file');
      if (step === 'check') {
        f.checkFile.mockResolvedValueOnce(crossed);
        await click(host, 'file-check');
      }
      expect(cvControl(host, 'file-saved')).toBeNull();
      f.checkFile.mockResolvedValueOnce(exact);
      await click(host, 'file-check');
      expect(cvControl(host, 'file-saved')?.textContent).toContain(exact.document.fileVersionId);
      expect(f.saveFile).toHaveBeenCalledTimes(1);
    }
    dispose();
  });

it('lists the name and contact details first in the reviewed DOCX of a CV with a left-out section', async () => {
  const f = files('Direct');
  f.view.review.draft.contactDetails = { version: '1', name: 'נועה Example', email: 'noa@example.invalid', lines: [] };
  const { host, dispose } = await f.mount();
  await click(host, 'present-file');
  const shown = [...host.querySelectorAll<HTMLElement>('[data-cv-file-preview] p')];
  expect(shown.map(p => p.textContent))
    .toEqual(['נועה Example', 'noa@example.invalid', ...f.view.review.draft.paragraphs.map(p => p.text)]);
  expect(shown.map(p => p.dir === 'auto').slice(0, 3)).toEqual([true, true, false]);
  dispose();
});

it.each(['review', 'save', 'check'] as const)('says when only a newer version reads the CV file at %s', async step => {
  const f = files('Direct'), words = 'A newer version of Kareero saved this, so update Kareero to open it.';
  const { host, dispose } = await f.mount();
  if (step === 'review') f.presentFile.mockRejectedValueOnce('later_version');
  await click(host, 'present-file');
  if (step !== 'review') {
    f.saveFile.mockRejectedValueOnce(step === 'save' ? 'later_version' : 'write_outcome_unknown');
    await click(host, 'save-file');
    if (step === 'check') {
      expect(host.textContent).not.toContain(words);
      f.checkFile.mockRejectedValueOnce('later_version');
      await click(host, 'file-check');
    }
  }
  expect(host.textContent).toContain(words);
  dispose();
});

it.each(entries.flatMap(entry => [false, true].map(restored => ({ entry, restored }))))(
  'reviews only the effective DOCX paragraphs and saves once on $entry with restoration $restored', async ({ entry, restored }) => {
    const f = files(entry, restored), first = await f.mount(), { host } = first;
    expect(f.requests).toEqual([]);
    expect(cvControl(host, 'save-file')).toBeNull();
    await click(host, 'present-file');
    expect(f.requests).toEqual([[present, f.input]]);
    expect([...host.querySelectorAll('[data-cv-file-preview] p')].map(p => p.textContent))
      .toEqual(f.view.review.draft.paragraphs.map(p => p.text));
    expect(document.activeElement).toBe(cvControl(host, 'file-review'));
    const submit = cvControl(host, 'save-file');
    const description = document.getElementById(submit.getAttribute('aria-describedby')!)!;
    expect(description.textContent).toContain(`Revision ${f.view.head.ordinal}`);
    expect(description.textContent).toContain(restored ? '0 omitted' : '1 omitted');
    await click(host, 'save-file');
    expect(f.requests).toEqual([[present, f.input], [save, f.input]]);
    expect(document.activeElement).toBe(cvControl(host, 'file-saved'));
    expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(cvControl(host, 'file-check')).toBeNull();
    submit.click(); first.dispose();
    f.setCurrent({ ...f.view, review: f.saved });
    const cold = await f.mount(entry === 'Direct' ? 'Agent' : 'Direct');
    expect(cvControl(cold.host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
    expect(cvControl(cold.host, 'file-saved').textContent).toContain(`Revision ${f.view.head.ordinal}`);
    expect(cvControl(cold.host, 'present-file')).toBeNull();
    expect(f.requests).toHaveLength(2);
    cold.dispose();
  });

it.each(entries)('checks an uncertain save after cold entry on the same %s binding without claiming another file', async entry => {
  const f = files(entry), first = await f.mount();
  f.saveFile.mockRejectedValueOnce('write_outcome_unknown');
  await click(first.host, 'present-file'); await click(first.host, 'save-file');
  expect(cvControl(first.host, 'file-check')).toBeTruthy();
  expect(cvControl(first.host, 'save-file')).toBeNull();
  first.dispose();
  f.setCurrent({ ...f.view, review: f.pending });
  const { host, dispose } = await f.mount(entry === 'Direct' ? 'Agent' : 'Direct');
  const button = cvControl(host, 'file-check');
  expect(button.parentElement?.textContent).toContain('This file save is unconfirmed');
  expect(cvControl(host, 'present-file')).toBeNull();
  expect(cvControl(host, 'save-file')).toBeNull();
  expect(f.requests).toEqual([[present, f.input], [save, f.input]]);
  const { receipt, view } = f;
  for (const invalid of [
    { ...receipt, document: null, origin: null }, { ...receipt, revision: view.root },
    { ...receipt, origin: { kind: 'generated', review: view.root } },
    { ...receipt, binding: { ...receipt.binding, draftId: fixtureId(999) } },
    { ...receipt, document: { ...receipt.document, contentDigest: '0'.repeat(64) } },
    { ...receipt, document: { ...receipt.document, byteLength: 0 } },
  ]) {
    f.checkFile.mockResolvedValueOnce(invalid);
    await click(host, 'file-check');
    expect(host.textContent).not.toContain(receipt.document.fileVersionId);
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(cvControl(host, 'compare-layouts').getAttribute('aria-disabled')).toBe('true');
    cvControl(host, 'compare-layouts').click();
    expect(host.querySelector('.campaign-cv-comparison')).toBeNull();
  }
  await click(host, 'file-check');
  expect(cvControl(host, 'file-saved').textContent).toContain(receipt.document.fileVersionId);
  expect(cvControl(host, 'compare-layouts').hasAttribute('aria-disabled')).toBe(false);
  await click(host, 'compare-layouts');
  const panel = host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
  expect(panel.textContent).toContain(view.review.draft.source.listingTitle);
  const close = [...panel.querySelectorAll('button')].find(item => item.textContent === 'Back to CV')!;
  close.focus(); close.click();
  expect(document.activeElement).toBe(cvControl(host, 'compare-layouts'));
  expect(cvControl(host, 'file-saved').textContent).toContain(receipt.document.fileVersionId);
  // The press which opens the layouts reads the latest wording save first.
  expect(f.requests.slice(2)).toEqual([...Array(7).fill([check, f.input]),
    ['campaign_cv_wording', { action: 'latest', binding: view.binding }]]);
  dispose();
});

it('holds a previously claimed file returned during Review and recovers only through passive Check', async () => {
  const f = files('Agent'), { host, dispose } = await f.mount();
  f.presentFile.mockResolvedValueOnce({ ...f.presented, review: f.pending });
  await click(host, 'present-file');
  expect(cvControl(host, 'save-file')).toBeNull();
  expect(document.activeElement).toBe(cvControl(host, 'file-check'));
  await click(host, 'file-check');
  expect(f.requests).toEqual([[present, f.input], [check, f.input]]);
  dispose();
});

it('identifies an existing file returned by Review without issuing another claim', async () => {
  const f = files('Direct'), { host, dispose } = await f.mount();
  f.presentFile.mockResolvedValueOnce({ ...f.presented, review: f.saved });
  await click(host, 'present-file');
  expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
  expect(cvControl(host, 'save-file')).toBeNull();
  expect(cvControl(host, 'file-check')).toBeNull();
  expect(f.requests).toEqual([[present, f.input]]);
  dispose();
});

it('keeps a different equal-byte origin out of the file receipt until an exact Check', async () => {
  const f = files('Agent', true), { host, dispose } = await f.mount();
  f.saveFile.mockResolvedValueOnce({ ...f.receipt, origin: { kind: 'generated', review: f.view.root } });
  await click(host, 'present-file'); await click(host, 'save-file');
  expect(host.textContent).not.toContain(f.receipt.document.fileVersionId);
  expect(cvControl(host, 'save-file')).toBeNull();
  await click(host, 'file-check');
  expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
  expect(f.requests).toEqual([[present, f.input], [save, f.input], [check, f.input]]);
  dispose();
});

it('withholds Save after a crossed binding, omitted occurrence, overlay, revision, bytes or invalid document', async () => {
  const f = files('Direct'), { host, dispose } = await f.mount();
  const { presented, view } = f;
  const words = structuredClone(presented);
  words.review.draft.sectionMembership!.omitted[0].effectiveParagraphs[0] = 'Different retained words.';
  const overlay = structuredClone(presented);
  overlay.review.draft.authoredWording!.edits[0].anchor.emittedOrdinal = 2;
  for (const invalid of [
    words, overlay, { ...presented, revision: view.root }, { ...presented, binding: { ...view.binding, draftId: fixtureId(998) } },
    { ...presented, review: { ...view.review, contentDigest: '0'.repeat(64) } },
    { ...presented, review: { ...view.review, operation: view.root } },
    { ...presented, review: { ...view.review, state: 'saved', document: null } },
  ]) {
    f.presentFile.mockResolvedValueOnce(invalid);
    await click(host, 'present-file');
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(host.querySelector('[data-cv-file-preview]')).toBeNull();
  }
  expect(f.requests).toEqual(Array(7).fill([present, f.input]));
  dispose();
});

it.each(['present', 'save'].flatMap(step => ['stale_evidence', 'review_unavailable', 'stale_parent'].map(reason => ({ step, reason }))))(
  'holds $reason on $step until explicit refresh', async ({ step, reason }) => {
  const f = files('Direct'), { host, dispose } = await f.mount();
  (step === 'present' ? f.presentFile : f.saveFile).mockRejectedValueOnce(reason);
  await click(host, 'present-file');
  if (step === 'save') await click(host, 'save-file');
  expect(host.textContent).toContain(reason === 'stale_parent' ? 'The saved CV changed' : 'Original source could not be verified.');
  expect(host.textContent).toContain('Printed labels for this vacancy.');
  expect(cvControl(host, 'save-file')).toBeNull();
  expect(cvControl(host, 'file-check')).toBeNull();
  expect(cvControl(host, 'present-file').getAttribute('aria-disabled')).toBe('true');
  expect(cvControl(host, 'restore-section-' + f.target.id).getAttribute('aria-disabled')).toBe('true');
  await click(host, 'refresh');
  expect(cvControl(host, 'present-file').hasAttribute('aria-disabled')).toBe(false);
  expect(f.requests).toHaveLength(step === 'present' ? 1 : 2);
  dispose();
});

it('does not remove a selected Check button before the result is released', async () => {
  const f = files('Direct'); f.setCurrent({ ...f.view, review: f.pending });
  const { host, dispose } = await f.mount();
  let finish!: (v: unknown) => void;
  f.checkFile.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  activateCv(host, 'file-check');
  const button = cvControl(host, 'file-check'), selection = document.getSelection()!;
  selection.setBaseAndExtent(button.firstChild!, 15, button.firstChild!, 2);
  const selected = selection.toString();
  finish(f.receipt); await flushRestore();
  expect(button.isConnected).toBe(true);
  expect(selection.toString()).toBe(selected);
  expect(cvControl(host, 'file-saved')).toBeNull();
  button.click();
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
  expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
  expect(f.requests).toEqual([[check, f.input]]);
  dispose();
});

it('withholds the file action during local moves, an omission and a restoration', async () => {
  const f = files('Agent'), { host, dispose } = await f.mount();
  const id = f.view.head.order[0].id;
  for (const [action, undo] of [['down-' + id, 'undo'], ['omit-' + id, 'undo-omission'],
    ['restore-section-' + f.target.id, 'undo-restoration']]) {
    await click(host, action);
    expect(cvControl(host, 'present-file')).toBeNull();
    expect(cvControl(host, 'save-file')).toBeNull();
    await click(host, undo);
  }
  expect(f.requests).toEqual([]);
  dispose();
});

it.each(['present', 'save', 'check'])('preserves a later backward selection, Back focus and scroll during %s', async step => {
  const f = files('Direct');
  if (step === 'check') f.setCurrent({ ...f.view, review: f.pending });
  const { host, dispose } = await f.mount();
  if (step === 'save') await click(host, 'present-file');
  const request = step === 'present' ? f.presentFile : step === 'save' ? f.saveFile : f.checkFile;
  let finish!: (v: unknown) => void;
  request.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  activateCv(host, step === 'present' ? 'present-file' : step === 'save' ? 'save-file' : 'file-check');
  cvControl(host, 'back').focus();
  const words = () => cvControl(host, 'omitted-sections').parentElement!.querySelector('[data-cv-paragraph]')!.firstChild!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(words(), 18, words(), 1);
  const selected = selection.toString();
  document.documentElement.scrollTop = 132;
  finish(step === 'present' ? f.presented : f.receipt); await flushRestore();
  expect(cvControl(host, step === 'present' ? 'save-file' : 'file-saved')).toBeTruthy();
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  expect(document.documentElement.scrollTop).toBe(132);
  expect(selection.toString()).toBe(selected);
  expect(selection.anchorNode).toBe(words()); expect(selection.focusNode).toBe(words());
  expect([selection.anchorOffset, selection.focusOffset]).toEqual([18, 1]);
  dispose();
});

it('retains a selected Review label until release without accepting a stale action', async () => {
  const f = files('Agent'), { host, dispose } = await f.mount();
  let finish!: (v: unknown) => void;
  f.presentFile.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  activateCv(host, 'present-file');
  const button = cvControl(host, 'present-file'), label = button.firstChild!, selection = document.getSelection()!;
  selection.setBaseAndExtent(label, 10, label, 0);
  finish(f.presented); await flushRestore();
  expect(button.isConnected).toBe(true);
  expect(selection.anchorNode).toBe(label);
  expect(cvControl(host, 'save-file')).toBeNull();
  button.click();
  cvControl(host, 'back').focus();
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
  expect(cvControl(host, 'save-file')).toBeTruthy();
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  expect(f.requests).toEqual([[present, f.input]]);
  dispose();
});

// The same settled, saved head can be opened through either real document
// entry. Neither appearance starts a new file review or changes custody.
it.each(entries)('compares the same saved CV through both real entries starting with %s', async entry => {
  const restored = entry === 'Agent';
  const f = files(entry, restored);
  const head = structuredClone({ ...f.view, review: f.saved });
  f.setCurrent(head);
  const { binding, root, review } = head;
  const layout = { profile: 'two_columns_v1', widths: 'wider_left', startNext: head.head.order[1] };
  const request = { binding, root, revision: head.head.operation, layout };
  const paragraphs = review.draft.paragraphs, words = paragraphs.map(paragraph => paragraph.text);
  const graphicalDigest = '8'.repeat(64), graphicalBytes = 2473;
  const reply = { ...request, paragraphs, byteLength: graphicalBytes, contentDigest: graphicalDigest };
  const named = (scope: ParentNode, label: string) => {
    const control = [...scope.querySelectorAll<HTMLButtonElement>('button')].find(item =>
      item.textContent?.trim() === label && !item.closest('[hidden], [inert]'));
    expect(control, label).toBeDefined();
    return control!;
  };
  const press = async (control: HTMLElement) => { control.focus(); control.click(); await flushRestore(); };
  const labelled = <T extends HTMLElement & { labels: NodeListOf<HTMLLabelElement> | null }>(scope: ParentNode,
    selector: string, label: string): T => {
    const found = [...scope.querySelectorAll<T>(selector)].find(item => [...(item.labels ?? [])]
      .some(text => text.textContent?.trim().startsWith(label)) || item.getAttribute('aria-label') === label ||
      (item.getAttribute('aria-labelledby') ?? '').split(/\s+/u).some(id => item.ownerDocument.getElementById(id)?.textContent?.trim() === label));
    expect(found, label).toBeDefined();
    return found!;
  };
  const visibleText = (scope: HTMLElement) => {
    const walker = scope.ownerDocument.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
    const text: string[] = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement;
      if (!parent || parent.closest('[hidden], [inert], [aria-hidden="true"]') ||
          (parent.closest('details:not([open])') && !parent.closest('summary'))) continue;
      text.push(node.textContent ?? '');
    }
    return text.join(' ');
  };
  const orderedWords = (scope: HTMLElement) => {
    const text = visibleText(scope);
    let next = 0;
    for (const word of words) {
      const found = text.indexOf(word, next);
      expect(found, word).toBeGreaterThanOrEqual(next);
      next = found + word.length;
    }
    for (const omission of review.draft.sectionMembership!.omitted)
      for (const word of omission.effectiveParagraphs) expect(text).not.toContain(word);
  };
  for (const route of [entry, entry === 'Direct' ? 'Agent' : 'Direct'] as const) {
    const { host, call, agentCall, dispose } = await f.mount(route);
    try {
      const reads = call.mock.calls.length, sessionReads = agentCall.mock.calls.length, prior = f.requests.length;
      const plain = () => cvControl(host, 'file-saved')?.textContent;
      expect(plain()).toContain(f.receipt.document.fileVersionId);
      expect(plain()).toContain(`Revision ${head.head.ordinal}`);
      expect(cvControl(host, 'present-file')).toBeNull();
      expect(cvControl(host, 'save-file')).toBeNull();
      expect(cvControl(host, 'file-check')).toBeNull();
      const opener = () => named(host, 'Compare CV layouts');
      const panel = () => {
        const scope = host.querySelector<HTMLElement>('.campaign-cv-comparison');
        expect(scope).not.toBeNull();
        expect(scope!.closest('[hidden], [inert]')).toBeNull();
        return scope!;
      };
      await press(opener());
      const initial = panel();
      expect(labelled<HTMLInputElement>(initial, 'input[type="radio"]', 'Plain').checked).toBe(true);
      orderedWords(initial);
      // The press which opens the layouts reads the latest wording save first.
      const latest = ['campaign_cv_wording', { action: 'latest', binding: head.binding }];
      expect(f.requests.slice(prior)).toEqual([latest]);
      await press(labelled<HTMLInputElement>(initial, 'input[type="radio"]', 'Graphical'));
      const widths = labelled<HTMLSelectElement>(panel(), 'select', 'Column widths');
      expect([...widths.options].map(option => [option.value, option.textContent?.trim()])).toEqual([
        ['equal', 'Equal'], ['wider_left', 'Wider left'], ['wider_right', 'Wider right'],
      ]);
      widths.value = layout.widths; widths.dispatchEvent(new Event('change', { bubbles: true })); await flushRestore();
      const placement = labelled<HTMLSelectElement>(panel(), 'select', 'Section placement');
      expect(placement.options).toHaveLength(head.head.order.length);
      expect(placement.options[0].textContent).toMatch(/automatic/i);
      for (const [index, fact] of head.head.order.slice(1).entries()) {
        const word = paragraphs.find(row => row.provenance.kind === 'fact' && row.provenance.id === fact.id)!.text;
        expect(placement.options[index + 1].textContent).toContain(word);
        expect(placement.options[index + 1].textContent).toMatch(new RegExp(`\\b${index + 2}\\b`));
      }
      placement.selectedIndex = 1; placement.dispatchEvent(new Event('change', { bubbles: true })); await flushRestore();
      expect(f.requests.slice(prior)).toEqual([latest]);
      f.previewLayout.mockResolvedValueOnce(structuredClone(reply));
      await press(named(panel(), 'Preview layout'));
      const comparison = panel();
      const editorId = (f.requests[prior + 2]?.[1] as { editorId?: string })?.editorId;
      expect(editorId).toEqual(expect.any(String));
      const open = { editorId, composition: request, action: { kind: 'open' } };
      const retire = { ...open, action: { kind: 'retire' } };
      expect(f.requests.slice(prior)).toEqual([latest, [compareLayout, request], ['campaign_cv_photo', open]]);
      const latestCall = [latest[0], { input: latest[1] }];
      expect(call.mock.calls.slice(reads)).toEqual([latestCall, [compareLayout, { input: request }],
        ['campaign_cv_photo', { input: open }]]);
      expect(comparison.textContent).toMatch(/2[,.\s]?473\s*bytes/iu);
      const readingOrder = [...comparison.querySelectorAll<HTMLElement>('summary')].find(summary => summary.textContent?.trim() === 'Reading order');
      expect(readingOrder).toBeDefined();
      if (!(readingOrder!.parentElement as HTMLDetailsElement).open) await press(readingOrder!);
      orderedWords(readingOrder!.parentElement!);
      expect(visibleText(comparison)).not.toContain(graphicalDigest);
      const fingerprint = [...comparison.querySelectorAll<HTMLDetailsElement>('details')].reverse().find(detail =>
        detail.textContent?.includes(graphicalDigest));
      const reveal = fingerprint?.querySelector<HTMLElement>('summary') ?? [...comparison.querySelectorAll<HTMLElement>('button, summary')]
        .find(control => /SHA-256|fingerprint|file details/i.test(control.textContent ?? ''));
      expect(reveal).toBeDefined(); await press(reveal!);
      expect(visibleText(comparison)).toContain(graphicalDigest);
      await press(named(comparison, 'Back to CV'));
      expect(document.activeElement).toBe(opener());
      expect(plain()).toContain(f.receipt.document.fileVersionId);
      expect(plain()).toContain(`Revision ${head.head.ordinal}`);
      expect(cvControl(host, 'present-file')).toBeNull();
      expect(cvControl(host, 'save-file')).toBeNull();
      expect(cvControl(host, 'file-check')).toBeNull();
      await press(opener());
      expect(labelled<HTMLInputElement>(panel(), 'input[type="radio"]', 'Plain').checked).toBe(true);
      orderedWords(panel());
      await press(named(panel(), 'Back to CV'));
      expect(call.mock.calls.slice(reads)).toEqual([
        latestCall, [compareLayout, { input: request }], ['campaign_cv_photo', { input: open }],
        ['campaign_cv_photo', { input: retire }], latestCall,
      ]);
      expect(agentCall.mock.calls).toHaveLength(sessionReads);
      expect(agentCall.mock.calls.every(([command]) => command === 'get_goal_agent_session')).toBe(true);
    } finally { dispose(); }
  }
  expect(f.requests.map(([name]) => name)).toEqual([
    'campaign_cv_wording', compareLayout, 'campaign_cv_photo', 'campaign_cv_photo', 'campaign_cv_wording',
    'campaign_cv_wording', compareLayout, 'campaign_cv_photo', 'campaign_cv_photo', 'campaign_cv_wording',
  ]);
  expect(f.presentFile).not.toHaveBeenCalled(); expect(f.saveFile).not.toHaveBeenCalled(); expect(f.checkFile).not.toHaveBeenCalled();
  expect(f.previewLayout).toHaveBeenCalledTimes(2);
});
