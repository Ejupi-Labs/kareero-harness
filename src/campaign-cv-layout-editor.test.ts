// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { deflateSync } from 'node:zlib';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, renderedSections } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import type { CvDraftService, DraftView, ExportReceipt, Result } from './campaign-cv-draft';
import type { CvLayout, CvLayoutPreview } from './campaign-cv-layout';
import type { CvPhoto, CvPhotoStage, CvPhotoState } from './campaign-cv-photo-editor';
import type { SavedDocument } from './career-documents';
import { SavedCvReceipts } from './saved-cv-receipt';
import { validDocument } from './campaign-material-document';

const receipt = (view: DraftView, layout: CvLayout, token = 'a'): Result<CvLayoutPreview> => ({
  ok: true, value: structuredClone({
    binding: view.binding, root: view.root, revision: view.head.operation, layout,
    paragraphs: view.review.draft.paragraphs, byteLength: 4157, contentDigest: token.repeat(64),
  }),
});
const closers = new Set<() => void>();
afterEach(() => {
  for (const close of closers) close();
  closers.clear();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  localStorage.clear();
  vi.restoreAllMocks();
});

function openEditor(initial = structuredClone(draftFixture()), {
  overrides = {}, documentIsValid = () => false, receipts, makeId = () => fixtureId(912),
}: { overrides?: Partial<CvDraftService>; documentIsValid?: (value: SavedDocument, review: MaterialReview) => boolean;
  receipts?: SavedCvReceipts; makeId?: () => string } = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const previewLayout = vi.fn<NonNullable<CvDraftService['previewLayout']>>(async (view, layout) => receipt(view, layout));
  const other = vi.fn(async () => ({ ok: false as const, reason: 'Unexpected operation' }));
  const service: CvDraftService = {
    read: other, takeover: other, stage: other, save: other, check: other,
    history: other, presentFile: other, saveFile: other, checkFile: other, previewLayout, ...overrides,
  };
  const onGraphicalHistory = vi.fn();
  const editor = mountCampaignCvDraft(host, { initial, service, makeId, onBack: vi.fn(), onGraphicalHistory,
    reviewIsValid: value => validHistoricalMaterial(value, draftContext.selection.goalId),
    documentIsValid, receipts });
  const dispose = () => { editor.dispose(); closers.delete(dispose); };
  closers.add(dispose);
  const panel = () => host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
  const opener = () => cvControl(host, 'compare-layouts');
  const button = (label: string) => [...panel().querySelectorAll('button')].find(item => item.textContent === label)!;
  const open = () => {
    expect(opener()?.textContent).toBe('Compare CV layouts');
    opener().focus(); opener().click();
    expect(panel()).toBeTruthy();
    expect(panel().contains(document.activeElement)).toBe(true);
  };
  const show = (name: string) => {
    const radio = [...panel().querySelectorAll<HTMLInputElement>('input[type=radio]')]
      .find(node => node.labels?.[0]?.textContent?.trim() === name)!;
    radio.click();
  };
  const [widths, placement] = ['Column widths', 'Section placement'].map(name => () =>
    [...panel().querySelectorAll('select')].find(node => node.labels?.[0]?.textContent?.trim() === name)!);
  const choose = (node: HTMLSelectElement, value: string) => {
    node.focus(); node.value = value;
    node.dispatchEvent(new Event('change', { bubbles: true }));
  };
  const generate = () => button('Preview layout').click();
  const back = () => { const control = button('Back to CV'); control.focus(); control.click(); };
  return { host, opener, open, initial, panel, show, widths, placement, choose, generate, back, previewLayout, other, dispose, editor,
    onGraphicalHistory };
}

function fileSequence(source = draftFixture(), makeId?: () => string, receipts?: SavedCvReceipts) {
  const operation = { operationId: fixtureId(912), reviewDigest: '9'.repeat(64) };
  const draft = structuredClone(source);
  const passage = draft.review.draft.paragraphs;
  const review = {
    composition: { binding: draft.binding, root: draft.root, revision: draft.head.operation,
      layout: { profile: 'two_columns_v1', widths: 'wider_right', startNext: draft.head.order[1] } },
    operation, paragraphs: passage, photo: 'off', state: 'reviewed', byteLength: 4157,
    contentDigest: 'a'.repeat(64), origin: null, document: null,
  };
  const saved = { ...review, state: 'saved', origin: { kind: 'generated', review: operation },
    document: { filename: 'CV variant.docx', fileVersionId: fixtureId(931), parentVersionId: null,
      format: 'docx', interpretation: 'document', byteLength: 4157, duplicateOf: fixtureId(922),
      contentDigest: review.contentDigest } };
  const call = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(async () => {
    throw Error('A file command must be explicitly expected');
  });
  const off: CvPhotoState = { outcome: 'ready', generation: null, photo: null, previewPng: null, canUndo: false,
    byteLength: review.byteLength, contentDigest: review.contentDigest };
  const photoCall = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(async (_command, args) => {
    const input = args?.input as { action: { kind: string } };
    if (input.action.kind === 'open') return { ...input, result: off };
    if (input.action.kind === 'retire' || input.action.kind === 'finish') return { ...input, result: null };
    throw Error('A photo change must be explicitly expected');
  });
  const photoReply = (result: unknown) => photoCall.mockImplementationOnce(async (_command, args) => ({
    ...(args?.input as object), result: structuredClone(result),
  }));
  const native = createNativeCvDraftService((command, args) =>
    command === 'campaign_cv_photo' ? photoCall(command, args) : call(command, args));
  const f = openEditor(draft, { overrides: { graphicalFile: native.graphicalFile }, makeId, receipts, documentIsValid: validDocument });
  const action = (name: string) => [...f.panel().querySelectorAll('button')]
    .find(button => !button.closest('[hidden]') && button.textContent === name);
  const click = (name: string) => {
    const target = action(name)!;
    expect(target).toBeTruthy();
    target.focus();
    target.click();
    return target;
  };
  const start = () => {
    f.open(); f.show('Graphical');
    f.choose(f.widths(), 'wider_right'); f.choose(f.placement(), '1'); f.generate();
  };
  return { ...f, call, click, action, start, operation, review, saved, photoCall, photoReply, off };
}

it.each(['pending', 'committed', 'none'] as const)(
  'holds the layouts back only for a wording save which can still be saved: %s', async state => {
    const draft = structuredClone(draftFixture());
    const unused = async () => ({ ok: false as const, reason: 'Unexpected operation' });
    const latest = vi.fn(async () => ({ ok: true as const, value: state === 'none' ? null : { outcome: { state },
      wording: { request: { parent: draft.head.operation } } } as never }));
    const f = openEditor(draft, { overrides: { wording: { review: unused, stage: unused, check: unused, commit: unused, latest } } });
    f.opener().focus(); f.opener().click(); await flushRestore();
    const words = 'Check saved CV wording before comparing layouts.';
    if (state !== 'pending') {
      expect(f.panel()).toBeTruthy();
      expect(f.host.textContent).not.toContain(words);
      return;
    }
    expect(f.panel()).toBeNull();
    expect(f.opener().getAttribute('aria-disabled')).toBe('true');
    expect(document.getElementById(f.opener().getAttribute('aria-describedby')!)!.textContent).toBe(words);
    expect(cvControl(f.host, 'wording-check').textContent).toBe('Check saved CV wording');
    expect(document.activeElement).toBe(f.opener());
    f.opener().click(); await flushRestore();
    expect(latest).toHaveBeenCalledTimes(1);
  });

it('says at the review of a two-column file that only equal columns are offered', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  f.call.mockRejectedValueOnce('equal_columns_only');
  f.click('Review graphical CV'); await flushRestore();
  expect(f.panel().textContent).toContain(
    'This CV reads from right to left, so with your contact details Kareero offers equal columns only.');
  expect(f.panel().textContent).not.toContain('Review not confirmed');
});

it.each(['Campaign', 'Panta'])('reviews and explicitly saves only the two-column file in %s', async entry => {
  const source = entry === 'Campaign' ? draftFixture() : draftFixture({
    selection: draftContext.selection, assessmentId: draftContext.assessmentId, pantaContextId: fixtureId(911),
  }, { authority: 'lever', tenant: 'sample', postingId: '42' });
  const before = structuredClone(source);
  const f = fileSequence(source);
  f.start(); await flushRestore();
  expect(f.call).not.toHaveBeenCalled();
  expect(f.photoCall).toHaveBeenCalledTimes(1);
  expect(f.photoCall.mock.calls[0][1]?.input).toMatchObject({ composition: f.review.composition, action: { kind: 'open' } });
  expect(f.action('Save this document')).toBeUndefined();
  expect(f.panel().textContent).toContain('Photo off');
  f.call.mockResolvedValueOnce(f.review);
  const reviewer = f.click('Review graphical CV');
  await flushRestore();
  expect(f.call).toHaveBeenCalledExactlyOnceWith('campaign_graphical_cv_file', { input: {
    kind: 'review', requestId: f.operation.operationId, photo: 'off', composition: f.review.composition,
    contentDigest: f.review.contentDigest, byteLength: f.review.byteLength,
  } });
  expect(f.panel().textContent).toContain('Wider right');
  expect(f.panel().textContent).toContain('Printed labels.');
  expect(f.action('Save this document')).toBeTruthy();
  reviewer.click(); await flushRestore();
  expect(f.call).toHaveBeenCalledTimes(1);
  f.call.mockResolvedValueOnce(f.saved);
  const save = f.click('Save this document');
  save.click(); await flushRestore(); save.click();
  expect(f.call).toHaveBeenCalledTimes(2);
  expect(f.call).toHaveBeenLastCalledWith('campaign_graphical_cv_file', { input: {
    kind: 'save', goalId: draftContext.selection.goalId, operation: f.operation,
  } });
  expect(f.panel().textContent).toContain(f.saved.document.fileVersionId);
  expect(f.panel().textContent).toContain('Document review history');
  expect(f.panel().textContent).not.toContain('Created in memory only');
  f.back();
  expect(cvControl(f.host, 'present-file')).toBeTruthy();
  expect(f.other).not.toHaveBeenCalled();
  expect(f.initial).toEqual(before);
});

it('recovers the exact version when the graphical Save acknowledgement was lost', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  f.call.mockResolvedValueOnce(f.review).mockRejectedValueOnce('outcome_unknown');
  f.click('Review graphical CV'); await flushRestore();
  const original = f.click('Save this document');
  await flushRestore(); original.click();
  expect(f.call).toHaveBeenCalledTimes(2);
  expect(f.panel().textContent).toContain('Document review history');
  expect(f.panel().textContent).toContain('Review ID ' + f.operation.operationId);
  f.call.mockResolvedValueOnce({ ...f.saved, origin: { kind: 'generated', review: f.initial.head.operation } });
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).not.toContain(f.saved.document.fileVersionId);
  f.call.mockResolvedValueOnce({ ...f.review, state: 'save_pending' });
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).toContain('Review ID ' + f.operation.operationId);
  f.call.mockResolvedValueOnce(f.saved);
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).toContain(f.saved.document.fileVersionId);
  for (const [command, args] of f.call.mock.calls.slice(2)) {
    expect(command).toBe('campaign_graphical_cv_file');
    expect(args).toEqual({ input: { kind: 'check', goalId: draftContext.selection.goalId,
      requestId: f.operation.operationId, reviewDigest: f.operation.reviewDigest } });
  }
  expect(f.other).not.toHaveBeenCalled();
});

it('keeps the original pending save when Check returns an earlier review of the same photo', async () => {
  const f = fileSequence();
  const choice: CvPhoto = { assetId: fixtureId(960), width: 96, height: 64, format: 'png', orientation: 1,
    mode: 'fit', crop: { x: 16, y: 0, side: 64 } };
  const generation = fixtureId(961), file = { contentDigest: 'c'.repeat(64), byteLength: 4880 };
  f.photoReply({ outcome: 'ready', generation, photo: choice, previewPng: syntheticPhotoPng(), canUndo: false, ...file });
  f.start(); await flushRestore();
  const review = { ...f.review, ...file, photo: { generation, choice } };
  const saved = { ...f.saved, ...file, photo: review.photo, document: { ...f.saved.document, ...file } };
  f.call.mockResolvedValueOnce(review).mockResolvedValueOnce({ ...review, state: 'save_pending' })
    .mockResolvedValueOnce(review).mockResolvedValueOnce(saved);
  f.click('Review graphical CV'); await flushRestore();
  const save = f.click('Save this document'); await flushRestore();
  const check = f.click('Check saved file'); await flushRestore();
  expect(f.action('Check saved file')).toBe(check);
  expect(f.action('Review graphical CV')).toBeUndefined();
  expect(f.action('Save this document')).toBeUndefined();
  expect(f.panel().textContent).toContain('Save not yet confirmed');
  save.click();
  f.click('Replace photo'); f.choose(f.widths(), 'equal'); await flushRestore();
  expect(f.widths().value).toBe('wider_right');
  expect(f.photoCall).toHaveBeenCalledTimes(1);
  const reference = { goalId: draftContext.selection.goalId, requestId: f.operation.operationId,
    reviewDigest: f.operation.reviewDigest };
  f.click('Document review history');
  expect(f.onGraphicalHistory).toHaveBeenCalledExactlyOnceWith(reference);
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).toContain(saved.document.fileVersionId);
  expect(f.action('Replace photo')!.hasAttribute('aria-disabled')).toBe(false);
  expect(f.call.mock.calls.map(([, args]) => args?.input)).toEqual([
    { kind: 'review', requestId: reference.requestId, composition: review.composition, photo: review.photo, ...file },
    { kind: 'save', goalId: reference.goalId, operation: f.operation },
    { kind: 'check', ...reference }, { kind: 'check', ...reference },
  ]);
});

it('requires a new Enter press after Review and after a pending file check', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  const key = (button: HTMLButtonElement, type: 'keydown' | 'keyup', repeat = false) => {
    button.focus();
    const event = new KeyboardEvent(type, { key: 'Enter', code: 'Enter', repeat, bubbles: true, cancelable: true });
    if (button.dispatchEvent(event) && type === 'keydown') button.click();
    return event.defaultPrevented;
  };
  f.call.mockResolvedValueOnce(f.review).mockRejectedValueOnce('outcome_unknown')
    .mockResolvedValueOnce({ ...f.review, state: 'save_pending' }).mockResolvedValueOnce(f.saved);
  expect(key(f.action('Review graphical CV')!, 'keydown')).toBe(false);
  await flushRestore();
  const save = f.action('Save this document')!;
  expect(key(save, 'keydown', true)).toBe(true);
  expect(f.call).toHaveBeenCalledTimes(1);
  key(save, 'keyup');
  expect(key(save, 'keydown')).toBe(false);
  key(save, 'keyup'); await flushRestore();
  const check = f.action('Check saved file')!;
  expect(key(check, 'keydown')).toBe(false);
  await flushRestore();
  expect(key(check, 'keydown', true)).toBe(true);
  expect(f.call).toHaveBeenCalledTimes(3);
  key(check, 'keyup');
  expect(key(check, 'keydown')).toBe(false);
  key(check, 'keyup'); await flushRestore();
  expect(f.call).toHaveBeenCalledTimes(4);
  expect(f.panel().textContent).toContain(f.saved.document.fileVersionId);
});

it('ignores a pointer press begun before a file check became available again', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  let answer!: (result: unknown) => void;
  f.call.mockResolvedValueOnce(f.review).mockRejectedValueOnce('outcome_unknown')
    .mockImplementationOnce(() => new Promise(resolve => { answer = resolve; })).mockResolvedValueOnce(f.saved);
  f.click('Review graphical CV'); await flushRestore();
  f.click('Save this document'); await flushRestore();
  const check = f.click('Check saved file');
  await flushRestore();
  expect(check.getAttribute('aria-disabled')).toBe('true');
  const pointer = { pointerId: 31, isPrimary: true, button: 0, bubbles: true, cancelable: true };
  check.dispatchEvent(new PointerEvent('pointerdown', pointer));
  answer({ ...f.review, state: 'save_pending' });
  await flushRestore();
  expect(check.hasAttribute('aria-disabled')).toBe(false);
  check.dispatchEvent(new PointerEvent('pointerup', pointer));
  expect(check.dispatchEvent(new PointerEvent('click', { ...pointer, detail: 1 }))).toBe(false);
  await flushRestore();
  expect(f.call).toHaveBeenCalledTimes(3);
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).toContain(f.saved.document.fileVersionId);
});

it('does not present a lost review by passive Check or change the request on re-presentation', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  f.call.mockRejectedValueOnce('not_confirmed').mockResolvedValueOnce(f.review).mockResolvedValueOnce(f.review);
  f.click('Review graphical CV'); await flushRestore();
  f.click('Check review'); await flushRestore();
  expect(f.action('Save this document')).toBeUndefined();
  expect(f.call.mock.calls[1][1]).toEqual({ input: { kind: 'check', goalId: draftContext.selection.goalId,
    requestId: f.operation.operationId, reviewDigest: null } });
  f.click('Review graphical CV'); await flushRestore();
  expect(f.call.mock.calls[2]).toEqual(f.call.mock.calls[0]);
  expect(f.action('Save this document')).toBeTruthy();
});

it('retires the held review on changing away and back and keeps later reading in place', async () => {
  const f = fileSequence();
  f.start(); await flushRestore();
  let deliver!: (review: typeof f.review) => void;
  f.call.mockReturnValueOnce(new Promise(resolve => { deliver = resolve; }));
  const stale = f.click('Review graphical CV');
  f.choose(f.widths(), 'equal');
  expect(f.widths().value).toBe('wider_right');
  f.generate();
  expect(f.previewLayout).toHaveBeenCalledTimes(1);
  f.back(); f.start(); await flushRestore();
  const current = f.widths();
  current.focus();
  stale.click();
  deliver(f.review); await flushRestore();
  expect(document.activeElement).toBe(current);
  expect(f.action('Save this document')).toBeUndefined();
  f.call.mockResolvedValueOnce(f.review);
  f.click('Review graphical CV'); await flushRestore();
  const old = f.action('Save this document')!;
  expect(old).toBeTruthy();
  f.show('Plain'); f.show('Graphical');
  old.click(); await flushRestore();
  expect(f.action('Save this document')).toBeUndefined();
  expect(f.call).toHaveBeenCalledTimes(2);
  expect(f.other).not.toHaveBeenCalled();
});

function pending() {
  let answer!: (result: Result<CvLayoutPreview>) => void;
  const wait = new Promise<Result<CvLayoutPreview>>(resolve => { answer = resolve; });
  return { answer, wait };
}

it('names both estimated columns under the preview heading without changing repeated words or keyboard stops', async () => {
  const view = structuredClone(draftFixture());
  const draft = view.review.draft;
  const same = 'I checked 12 deliveries on 8 March 2024.';
  draft.facts.slice(0, 2).forEach((fact, i) => {
    fact.contribution = i === 0 ? same + '\n' + same : same;
    draft.request.facts[i].wording = fact.contribution;
  });
  for (const paragraph of draft.paragraphs.slice(1, 4)) paragraph.text = same;
  const original = structuredClone(view);
  const words = draft.paragraphs.map(line => line.text);
  const f = openEditor(view);
  f.open();
  f.show('Graphical');
  const button = [...f.panel().querySelectorAll('button')].find(item => item.textContent === 'Preview layout')!;
  button.focus();
  f.generate();
  await flushRestore();
  expect(document.activeElement).toBe(button);
  const result = f.panel().querySelector('.cv-layout-result')!;
  expect([...result.querySelectorAll('h3, h4')].map(node => [node.tagName, node.textContent])).toEqual([
    ['H3', 'Graphical · Estimated layout'], ['H4', 'Left column'], ['H4', 'Right column'],
  ]);
  const sheet = result.querySelector('.cv-layout-sheet')!;
  expect(sheet.querySelector(':scope > p')?.textContent).toBe(words[0]);
  for (const [side, lines] of [['left', words.slice(1, 3)], ['right', words.slice(3)]] as const) {
    const column = sheet.querySelector('.cv-layout-' + side)!;
    expect(column.firstElementChild?.matches('h4.cv-layout-marker')).toBe(true);
    expect([...column.children].slice(1).map(node => node.textContent)).toEqual(lines);
  }
  expect(sheet.querySelector('[tabindex], button, a, input, select, summary')).toBeNull();
  expect(result.querySelector('summary')?.textContent).toBe('Reading order');
  expect([...result.querySelectorAll('ol li')].map(item => item.textContent)).toEqual(words);
  expect(f.previewLayout).toHaveBeenCalledExactlyOnceWith(original, {
    profile: 'two_columns_v1', widths: 'equal', startNext: null,
  });
  f.show('Plain');
  expect(result.querySelector('.cv-layout-marker')).toBeNull();
  expect([...result.querySelectorAll('[data-layout-paragraph]')].map(node => node.textContent)).toEqual(words);
  expect(f.initial).toEqual(original);
  expect(f.other).not.toHaveBeenCalled();
});

it('places the empty estimate immediately below its own column heading', async () => {
  const f = openEditor(draftFixture(draftContext, undefined, 1, [draftFixture().head.order[1]]));
  f.open(); f.show('Graphical'); f.generate();
  await flushRestore();
  const right = f.panel().querySelector('.cv-layout-right')!;
  expect([...right.children].map(node => [node.tagName, node.textContent])).toEqual([
    ['H4', 'Right column'], ['SPAN', 'No text starts here in this estimate.'],
  ]);
  expect(f.panel().querySelector('.cv-layout-left h4 + p')?.textContent).toBe('Printed labels.');
  expect(f.other).not.toHaveBeenCalled();
});

it('reads saved wording, sets a later one-line section and returns to the same usable Plain controls', async () => {
  const f = openEditor(), original = structuredClone(f.initial);
  const before = f.opener(), plain = cvControl(f.host, 'present-file');
  f.open();
  const panel = f.panel();
  const words = original.review.draft.paragraphs.map(p => p.text);
  const sheet = () => [...panel.querySelectorAll('.cv-layout-sheet [data-layout-paragraph]')].map(p => p.textContent);
  expect(panel.textContent).toContain('Warehouse role');
  expect(panel.textContent).toMatch(/revision 1/i);
  expect(sheet()).toEqual(words);
  expect(plain.closest('[hidden], [inert]')).not.toBeNull();
  plain.click();
  expect(f.other).not.toHaveBeenCalled();
  f.show('Graphical');
  expect(f.previewLayout).not.toHaveBeenCalled();
  expect([...f.widths().options].map(option => option.text)).toEqual(['Equal', 'Wider left', 'Wider right']);
  const positions = f.placement().options;
  expect(positions).toHaveLength(3);
  expect(positions[1].text).toContain('Printed labels.');
  expect(positions[2].text).toContain('Loaded the van.');
  f.choose(f.placement(), positions[1].value);
  f.choose(f.placement(), positions[2].value);
  f.choose(f.widths(), 'wider_right');
  f.generate(); f.generate();
  await flushRestore();
  expect(f.previewLayout).toHaveBeenCalledExactlyOnceWith(original, {
    profile: 'two_columns_v1', widths: 'wider_right', startNext: original.head.order[2],
  });
  expect(sheet()).toEqual(words);
  expect(panel.querySelector('.cv-layout-right [data-layout-paragraph]')?.textContent).toBe('Loaded the van.');
  expect(panel.textContent).toMatch(/estimate/i);
  expect(panel.textContent).toContain('a'.repeat(64));
  expect(panel.textContent).toMatch(/4,?157 bytes/);
  const order = [...panel.querySelectorAll('summary')].find(node => node.textContent === 'Reading order')!;
  order.click();
  expect([...order.closest('details')!.querySelectorAll('li')].map(li => li.textContent)).toEqual(words);
  f.back();
  expect(f.panel()).toBeNull();
  expect(f.opener()).toBe(before);
  expect(document.activeElement).toBe(before);
  expect(cvControl(f.host, 'present-file')).toBe(plain);
  expect(plain.closest('[hidden], [inert]')).toBeNull();
  expect(f.initial).toEqual(original);
  expect(f.other).not.toHaveBeenCalled();
});

it.each(['first', 'last', 'failure'] as const)('ignores a superseded comparison arriving %s after the same width is selected again', async when => {
  const f = openEditor(), old = pending(), current = pending();
  f.previewLayout.mockReturnValueOnce(old.wait).mockReturnValueOnce(current.wait);
  f.open(); f.show('Graphical'); f.generate();
  const width = f.widths();
  f.choose(width, 'wider_left'); f.choose(width, 'equal');
  f.generate();
  const [view, layout] = f.previewLayout.mock.calls[0];
  expect(f.previewLayout.mock.calls[1]).toEqual([view, layout]);
  if (when === 'first') {
    old.answer(receipt(view, layout, 'b')); await flushRestore();
    expect(f.panel().textContent).not.toContain('b'.repeat(64));
  }
  current.answer(receipt(view, layout, 'c')); await flushRestore();
  expect(document.activeElement).toBe(width);
  const result = f.panel().querySelector<HTMLElement>('.cv-layout-sheet')!;
  const selection = document.getSelection()!;
  selection.selectAllChildren(result);
  const words = selection.toString();
  expect(words).toContain('Loaded the van.');
  if (when !== 'first') {
    old.answer(when === 'last' ? receipt(view, layout, 'b') : { ok: false, reason: 'unavailable' });
    await flushRestore();
  }
  expect(result.isConnected).toBe(true);
  expect(selection.toString()).toBe(words);
  expect(f.panel().textContent).toContain('c'.repeat(64));
  expect(f.panel().textContent).not.toContain('b'.repeat(64));
  expect(f.other).not.toHaveBeenCalled();
});

it('withdraws stale output on change and ignores a late result after Back, another visit or disposal', async () => {
  const f = openEditor(), old = pending(), late = pending();
  f.open(); f.show('Graphical'); f.generate(); await flushRestore();
  expect(f.panel().textContent).toContain('a'.repeat(64));
  f.choose(f.widths(), 'wider_left');
  expect(f.panel().textContent).not.toContain('a'.repeat(64));
  f.previewLayout.mockReturnValueOnce(old.wait);
  f.generate();
  const [view, layout] = f.previewLayout.mock.calls[1];
  f.back(); f.open(); f.show('Graphical');
  old.answer(receipt(view, layout, 'd')); await flushRestore();
  expect(f.panel().textContent).not.toContain('d'.repeat(64));
  f.previewLayout.mockReturnValueOnce(late.wait);
  f.generate(); f.dispose();
  const remaining = f.host.textContent;
  late.answer(receipt(view, f.previewLayout.mock.calls[2][1], 'e')); await flushRestore();
  expect(f.host.textContent).toBe(remaining);
  expect(f.other).not.toHaveBeenCalled();
});

it('explains a failed or contradictory read and makes only explicit retries', async () => {
  const f = openEditor();
  f.previewLayout.mockRejectedValueOnce(new Error('private fixture detail'));
  f.previewLayout.mockImplementationOnce(async (view, layout) => {
    const read = receipt(view, layout);
    if (read.ok) read.value.paragraphs[1].text = 'Other goal';
    return read;
  });
  f.open(); f.show('Graphical'); f.generate(); await flushRestore();
  expect(f.panel().textContent).not.toContain('private fixture detail');
  expect(f.panel().querySelector('[role=status]')?.textContent).toMatch(/try again|refresh/i);
  f.generate(); await flushRestore();
  expect(f.panel().textContent).not.toContain('Other goal');
  expect(f.panel().textContent).not.toContain('a'.repeat(64));
  expect(f.previewLayout).toHaveBeenCalledTimes(2);
  f.generate(); await flushRestore();
  expect(f.panel().textContent).toContain('a'.repeat(64));
  f.show('Plain');
  expect(f.panel().textContent).not.toContain('a'.repeat(64));
  expect(f.other).not.toHaveBeenCalled();
});

it('keeps unsaved movement and unresolved recovery ahead of comparison', () => {
  const f = openEditor();
  activateCv(f.host, 'down-' + f.initial.head.order[0].id);
  f.opener()?.click();
  expect(f.panel()).toBeNull();
  expect(f.previewLayout).not.toHaveBeenCalled();
  expect(f.host.textContent).toMatch(/save or undo|undo or save/i);
  activateCv(f.host, 'undo');
  f.open(); f.back();
  const history = draftFixture();
  history.requests.nextBefore = fixtureId(904);
  const other = openEditor(history);
  other.opener()?.click();
  expect(other.panel()).toBeNull();
  expect(other.previewLayout).not.toHaveBeenCalled();
});

function syntheticPhotoPng() {
  function chunk(name: string, data: Buffer) {
    const body = Buffer.concat([Buffer.from(name), data]);
    let crc = 0xffffffff;
    for (const byte of body) {
      crc ^= byte;
      for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
    }
    const size = Buffer.alloc(4), checksum = Buffer.alloc(4);
    size.writeUInt32BE(data.length); checksum.writeUInt32BE((crc ^ 0xffffffff) >>> 0);
    return Buffer.concat([size, body, checksum]);
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(96); header.writeUInt32BE(64, 4); header[8] = 8; header[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.alloc(64 * (96 * 3 + 1)))), chunk('IEND', Buffer.alloc(0))]).toString('base64');
}

it('keeps the previous file decision during staging and replaces it only with a confirmed photo generation', async () => {
  let nextId = 912;
  const f = fileSequence(draftFixture(), () => fixtureId(nextId++));
  f.start(); await flushRestore();
  f.call.mockResolvedValueOnce(f.review);
  f.click('Review graphical CV'); await flushRestore();
  const originalSave = f.action('Save this document')!;
  const photo: CvPhoto = { assetId: fixtureId(960), width: 96, height: 64, format: 'png', orientation: 1,
    mode: 'fit', crop: { x: 16, y: 0, side: 64 } };
  const stage: CvPhotoStage = { token: fixtureId(961), photo, previewPng: syntheticPhotoPng() };
  f.photoReply(stage);
  f.click('Choose local photo'); await flushRestore();
  expect(f.action('Save this document')).toBe(originalSave);
  expect(originalSave.getAttribute('aria-disabled')).toBe('true');
  originalSave.click();
  f.choose(f.widths(), 'equal');
  expect(f.widths().value).toBe('wider_right');
  expect(f.call).toHaveBeenCalledTimes(1);
  f.photoReply(null); f.click('Cancel'); await flushRestore();
  expect(f.action('Save this document')).toBe(originalSave);
  expect(originalSave.getAttribute('aria-disabled')).not.toBe('true');
  expect(f.panel().textContent).toContain(f.review.contentDigest);

  const generation = fixtureId(963);
  const picked: CvPhotoState = { outcome: 'ready', generation, photo, previewPng: stage.previewPng, canUndo: true,
    byteLength: 4880, contentDigest: 'c'.repeat(64) };
  f.photoReply({ ...stage, token: fixtureId(962) });
  f.click('Choose local photo'); await flushRestore();
  f.photoReply(picked); f.click('Use photo in this CV'); await flushRestore();
  expect(f.action('Save this document')).toBeUndefined();
  expect(originalSave.isConnected).toBe(false);
  expect(f.panel().textContent).toContain(picked.contentDigest);
  expect(f.panel().textContent).not.toContain(f.review.contentDigest);
  expect(f.panel().querySelector('.cv-layout-sheet svg[viewBox]')?.getAttribute('viewBox')).toBe('0 0 96 64');
  const choice = { generation, choice: photo };
  f.call.mockImplementationOnce(async (_command, args) => ({ ...f.review, photo: choice,
    operation: { ...f.operation, operationId: (args?.input as { requestId: string }).requestId },
    byteLength: picked.byteLength, contentDigest: picked.contentDigest }));
  f.click('Review graphical CV'); await flushRestore();
  expect(f.call.mock.calls[1][1]?.input).toMatchObject({ photo: choice, byteLength: picked.byteLength, contentDigest: picked.contentDigest });
  expect(f.action('Save this document')).toBeTruthy();

  const cleared: CvPhotoState = { ...f.off, generation: fixtureId(964), canUndo: true };
  f.photoReply(cleared); f.click('Remove photo'); await flushRestore();
  expect(f.action('Save this document')).toBeUndefined();
  expect(f.panel().querySelector('.cv-layout-sheet svg')).toBeNull();
  expect(f.panel().textContent).toContain(f.review.contentDigest);
  f.call.mockImplementationOnce(async (_command, args) => ({ ...f.review,
    operation: { ...f.operation, operationId: (args?.input as { requestId: string }).requestId },
    photo: { generation: cleared.generation, choice: null } }));
  f.click('Review graphical CV'); await flushRestore();
  expect(f.call.mock.calls[2][1]?.input).toMatchObject({ photo: { generation: cleared.generation, choice: null },
    contentDigest: f.review.contentDigest });
  expect(f.action('Save this document')).toBeTruthy();
});

function finished(f: ReturnType<typeof fileSequence>) {
  return f.photoCall.mock.calls.map(([, args]) => (args?.input as { action: { kind: string; generation?: string } }).action)
    .filter(action => action.kind === 'finish').map(action => action.generation);
}

it('keeps a removed photo through another layout and deletes it only when the comparison is left', async () => {
  const f = fileSequence();
  const removed = { ...f.off, generation: fixtureId(964), canUndo: true };
  f.photoCall.mockImplementation(async (_command, args) => {
    const input = args?.input as { action: { kind: string } };
    return { ...input, result: input.action.kind === 'open' ? removed : null };
  });
  f.start(); await flushRestore();
  expect(f.panel().textContent).toContain('A photo you removed is still kept for this CV.');
  f.choose(f.widths(), 'equal'); f.generate(); await flushRestore();
  f.show('Plain'); await flushRestore();
  expect(finished(f)).toEqual([]);
  f.back();
  expect(finished(f)).toEqual([fixtureId(964)]);
  f.dispose();
  expect(finished(f)).toEqual([fixtureId(964)]);
});

it('deletes nothing on leaving after Undo brought the removed photo back', async () => {
  const f = fileSequence();
  const photo: CvPhoto = { assetId: fixtureId(960), width: 96, height: 64, format: 'png', orientation: 1,
    mode: 'fit', crop: { x: 16, y: 0, side: 64 } };
  const removed = { ...f.off, generation: fixtureId(964), canUndo: true };
  const restored: CvPhotoState = { outcome: 'ready', generation: fixtureId(965), photo, previewPng: syntheticPhotoPng(),
    canUndo: false, byteLength: 4880, contentDigest: 'c'.repeat(64) };
  f.photoReply(removed);
  f.start(); await flushRestore();
  f.photoReply(restored); f.click('Undo photo change'); await flushRestore();
  f.back();
  expect(finished(f)).toEqual([]);
});

// The page opens with a kept removal and asks for Undo. Each kind of request gets one answer.
async function undoOfKeptRemoval(answers: { change: () => Promise<unknown>; check?: () => Promise<unknown> }) {
  const f = fileSequence();
  const removed = { ...f.off, generation: fixtureId(964), canUndo: true };
  f.photoCall.mockImplementation(async (_command, args) => {
    const input = args?.input as { action: { kind: 'open' | 'change' | 'check' | 'retire' | 'finish' } };
    const { kind } = input.action;
    const result = kind === 'open' ? removed : kind === 'change' ? await answers.change() :
      kind === 'check' ? await answers.check!() : null;
    return { ...input, result };
  });
  f.start(); await flushRestore();
  f.click('Undo photo change'); await flushRestore();
  return f;
}
const refused = () => Promise.reject(Error('Synthetic refusal'));

it('deletes nothing when the comparison is left while Undo is unanswered', async () => {
  const f = await undoOfKeptRemoval({ change: () => new Promise(() => undefined) });
  f.back();
  expect(finished(f)).toEqual([]);
});

it.each(['before Check', 'after a failed Check'])('deletes nothing when the comparison is left %s of a refused Undo', async when => {
  const f = await undoOfKeptRemoval({ change: refused, check: refused });
  if (when === 'after a failed Check') { f.click('Check photo change'); await flushRestore(); }
  f.back();
  expect(finished(f)).toEqual([]);
});

it('says again what leaving deletes once Check finds that Undo changed nothing', async () => {
  const f = await undoOfKeptRemoval({ change: refused, check: async () => null });
  f.click('Check photo change'); await flushRestore();
  expect(f.panel().textContent).toContain('No photo change was recorded. Your previous choice is active. ' +
    'A photo you removed is still kept for this CV. Undo can bring it back. When you leave this page, Kareero deletes this copy.');
  expect(finished(f)).toEqual([]);
  f.back();
  expect(finished(f)).toEqual([fixtureId(964)]);
});

it('withholds baseline bytes and graphical review while a native photo read is unconfirmed or missing', async () => {
  const f = fileSequence();
  let answer!: (result: unknown) => void; let request!: object;
  f.photoCall.mockImplementationOnce((_command, args) => {
    request = args?.input as object;
    return new Promise(resolve => { answer = resolve; });
  });
  f.start(); await flushRestore();
  expect(f.panel().textContent).not.toContain(f.review.contentDigest);
  expect(f.action('Review graphical CV')).toBeUndefined();
  expect(f.action('Preview layout')?.getAttribute('aria-disabled')).toBe('true');
  answer({ ...request, result: { outcome: 'missing', generation: fixtureId(966), canUndo: false } }); await flushRestore();
  expect(f.action('Review graphical CV')).toBeUndefined();
  expect(f.panel().textContent).not.toContain(f.review.contentDigest);
  expect(f.action('Replace photo')).toBeTruthy();
  f.photoReply({ ...f.off, generation: fixtureId(967) });
  f.click('Continue without photo'); await flushRestore();
  expect(f.panel().textContent).toContain(f.review.contentDigest);
  expect(f.action('Review graphical CV')).toBeTruthy();
});

function retainedReceipt(view: DraftView): ExportReceipt {
  return { binding: view.binding, revision: view.head.operation,
    origin: { kind: 'generated', review: view.head.operation },
    document: { fileVersionId: fixtureId(851), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      byteLength: 2310, contentDigest: view.review.contentDigest, parentVersionId: null, duplicateOf: null } };
}

it('explains why an opening without sections cannot become a two-column file', async () => {
  const view = draftFixture(draftContext, undefined, 1, []);
  const fileVersionId = fixtureId(971), contentDigest = 'e'.repeat(64), excerpt = 'Synthetic introduction';
  view.review.draft.request.narrative = { fileVersionId, contentDigest, excerpt };
  view.review.draft.paragraphs.push({ text: excerpt, provenance: { kind: 'narrative', fileVersionId, contentDigest } });
  const f = fileSequence(view);
  f.open(); f.show('Graphical'); f.generate(); await flushRestore();
  expect(f.panel().textContent).toContain('include a section before saving a two-column file');
  expect(f.panel().querySelector('.cv-layout-sheet h4, .cv-layout-columns')).toBeNull();
  expect(f.panel().textContent).toContain(excerpt);
  expect(f.action('Review graphical CV')).toBeUndefined();
  expect(f.photoCall).not.toHaveBeenCalled();
  expect(f.call).not.toHaveBeenCalled();
  f.back();
});

it('keeps the original hold when the missing photo is cleared and the decision remounts', async () => {
  const view = draftFixture(), original = retainedReceipt(view);
  view.review = { ...view.review, state: 'saved', document: original.document };
  const receipts = new SavedCvReceipts(draftContext.selection.goalId, vi.fn());
  expect(receipts.observe(view.review)).toBe(true);
  const f = fileSequence(view, undefined, receipts);
  f.photoReply({ outcome: 'missing', generation: fixtureId(969), canUndo: false });
  f.start(); await flushRestore();
  let resolve!: (value: unknown) => void;
  f.photoCall.mockImplementationOnce((_command, args) => new Promise(done => {
    resolve = result => done({ ...args!.input as object, result });
  }));
  f.click('Continue without photo');
  receipts.hold(view.review.operation.operationId);
  expect(receipts.observe(view.review)).toBe(true);
  resolve({ ...f.off, generation: fixtureId(970) }); await flushRestore();
  expect(f.panel().textContent).toContain(original.document.fileVersionId);
  f.click('Review graphical CV'); await flushRestore();
  expect(f.panel().textContent).toContain('Check the original Word file');
  expect(f.call).not.toHaveBeenCalled();
  expect(f.action('Save this document')).toBeUndefined();
  f.back();
});

it.each(['Campaign', 'Panta'])('keeps the first Word file and the exact cropped version through a late %s Save', async entry => {
  const view = entry === 'Campaign' ? draftFixture() : draftFixture({
    selection: draftContext.selection, assessmentId: draftContext.assessmentId, pantaContextId: fixtureId(919),
  }, { authority: 'lever', tenant: 'sample', postingId: '42' });
  const original = retainedReceipt(view);
  view.review = { ...view.review, state: 'saved', document: original.document };
  const receipts = new SavedCvReceipts(draftContext.selection.goalId, vi.fn());
  expect(receipts.observe(view.review)).toBe(true);
  let id = 911;
  const f = fileSequence(view, () => fixtureId(id++), receipts);
  f.start(); await flushRestore();
  const photo: CvPhoto = { assetId: fixtureId(960), width: 96, height: 64, format: 'png', orientation: 1,
    mode: 'fit', crop: { x: 16, y: 0, side: 64 } };
  const previewPng = syntheticPhotoPng();
  f.photoReply({ token: fixtureId(961), photo, previewPng });
  f.click('Choose local photo'); await flushRestore();
  f.show('Crop photo');
  const generation = fixtureId(962), choice = { ...photo, mode: 'crop' as const };
  const file = { contentDigest: 'c'.repeat(64), byteLength: 4880 };
  f.photoReply({ outcome: 'ready', generation, photo: choice, previewPng, canUndo: true, ...file });
  f.click('Use photo in this CV'); await flushRestore();
  expect(document.activeElement).toBe(f.action('Edit photo'));
  expect(f.panel().textContent).toContain('Existing Plain file: CV variant.docx · Version ' + original.document.fileVersionId);
  const review = { ...f.review, ...file, photo: { generation, choice } };
  const saved = { ...f.saved, ...file, photo: review.photo, document: { ...f.saved.document, ...file } };
  let release!: (value: unknown) => void;
  f.call.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
  const blockEdits = () => {
    f.action('Remove photo')!.click();
    f.action('Replace photo')!.click();
    f.show('Plain');
    f.choose(f.placement(), 'auto');
    f.generate();
    expect(f.placement().value).toBe('1');
    expect(f.previewLayout).toHaveBeenCalledTimes(1);
    expect(f.photoCall).toHaveBeenCalledTimes(3);
  };
  const reviewer = f.click('Review graphical CV');
  reviewer.click(); blockEdits();
  expect(f.call).toHaveBeenCalledExactlyOnceWith('campaign_graphical_cv_file', { input: {
    kind: 'review', requestId: f.operation.operationId, composition: review.composition, photo: review.photo, ...file,
  } });
  release(review); await flushRestore();
  expect(document.activeElement).toBe(f.placement());
  f.photoReply(null);
  const replace = f.click('Replace photo'); await flushRestore();
  expect(document.activeElement).toBe(replace);
  expect(f.panel().textContent).toContain('Photo choice cancelled.');
  f.call.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
  const save = f.click('Save this document');
  save.click();
  f.action('Edit photo')!.click();
  f.choose(f.widths(), 'equal');
  expect(f.widths().value).toBe('wider_right');
  expect(f.call).toHaveBeenCalledTimes(2);
  receipts.hold(view.review.operation.operationId);
  release(saved); await flushRestore();
  expect(document.activeElement).toBe(f.widths());
  expect(f.panel().textContent).toContain('Check the original Word file');
  expect(receipts.observe(view.review)).toBe(true);
  f.action('Remove photo')!.click();
  expect(f.photoCall).toHaveBeenCalledTimes(4);
  const other = { ...saved, document: { ...saved.document, fileVersionId: fixtureId(990) } };
  f.call.mockResolvedValueOnce(other).mockResolvedValueOnce(saved);
  f.click('Check saved file'); await flushRestore();
  expect(f.panel().textContent).not.toContain(other.document.fileVersionId);
  expect(f.action('Save this document')).toBeUndefined();
  f.click('Check saved file'); await flushRestore();
  const goalId = draftContext.selection.goalId;
  const check = { kind: 'check', goalId, requestId: review.operation.operationId, reviewDigest: review.operation.reviewDigest };
  expect(f.call.mock.calls.slice(1).map(([, args]) => args?.input)).toEqual([
    { kind: 'save', goalId, operation: review.operation }, check, check,
  ]);
  expect(f.panel().textContent).toContain(saved.document.fileVersionId);
  expect(f.panel().textContent).toContain('Check the original Word file separately');
  expect(receipts.last(view.review.operation.operationId)).toEqual(original.document);
  expect(f.initial).toEqual(view);
});

it.each(['fresh', 'known', 'conflicting file', 'conflicting words', 'held', 'incomplete'] as const)(
  'requires read-only agreement with the shared original before comparing a cold %s record', async scenario => {
    const initial = draftFixture();
    const original = retainedReceipt(initial);
    const history = { ...initial.review, state: 'saved' as const, document: original.document };
    const nativeRead = vi.fn(async () => { throw Error('A comparison must not inspect the original file'); });
    const receipts = new SavedCvReceipts(draftContext.selection.goalId, nativeRead);
    if (scenario !== 'fresh' && scenario !== 'incomplete') expect(receipts.observe(history)).toBe(true);
    if (scenario === 'held') receipts.hold(history.operation.operationId);
    initial.review = structuredClone(history);
    if (scenario === 'conflicting file') initial.review.document!.fileVersionId = fixtureId(852);
    if (scenario === 'conflicting words') initial.review.draft.paragraphs[1].text = 'Other retained wording.';
    if (scenario === 'incomplete') delete initial.review.document!.duplicateOf;
    const f = openEditor(initial, { documentIsValid: validDocument, receipts });
    if (scenario === 'fresh' || scenario === 'known') {
      f.open(); f.show('Graphical'); f.generate(); await flushRestore();
      expect(f.previewLayout).toHaveBeenCalledTimes(1);
      expect(f.panel().textContent).toContain('a'.repeat(64));
      f.back();
    } else {
      expect(f.opener().getAttribute('aria-disabled')).toBe('true');
      expect(f.host.textContent).toContain('Recheck the file in Document review history');
      f.opener().removeAttribute('aria-disabled');
      f.opener().click();
      expect(f.opener().getAttribute('aria-disabled')).toBe('true');
      expect(f.panel()).toBeNull();
      expect(f.previewLayout).not.toHaveBeenCalled();
    }
    expect(receipts.held(history.operation.operationId)).toBe(scenario === 'held');
    expect(receipts.last(history.operation.operationId)).toEqual(
      scenario === 'fresh' || scenario === 'incomplete' ? undefined : original.document);
    expect(nativeRead).not.toHaveBeenCalled();
    expect(f.other).not.toHaveBeenCalled();
  });

it('blocks a stale Compare and late layout result when the original is held before the action or reply', async () => {
  const view = draftFixture(), original = retainedReceipt(view);
  const receipts = new SavedCvReceipts(draftContext.selection.goalId, vi.fn());
  view.review = { ...view.review, state: 'saved', document: original.document };
  expect(receipts.observe(view.review)).toBe(true);
  const cold = openEditor(view, { documentIsValid: validDocument, receipts });
  const stale = cold.opener();
  expect(stale.getAttribute('aria-disabled')).toBeNull();
  receipts.hold(view.review.operation.operationId);
  stale.click();
  expect(cold.panel()).toBeNull();
  expect(stale.getAttribute('aria-disabled')).toBe('true');
  expect(cold.previewLayout).not.toHaveBeenCalled();

  expect(receipts.observe(view.review)).toBe(true);
  const f = openEditor(view, { documentIsValid: validDocument, receipts }), late = pending();
  f.previewLayout.mockReturnValueOnce(late.wait);
  f.open(); f.show('Graphical'); f.generate();
  const [source, layout] = f.previewLayout.mock.calls[0];
  receipts.hold(view.review.operation.operationId);
  late.answer(receipt(source, layout, 'd'));
  await flushRestore();
  expect(f.panel().textContent).not.toContain('d'.repeat(64));
  f.generate(); await flushRestore();
  expect(f.previewLayout).toHaveBeenCalledTimes(1);
  f.back();
  stale.click();
  expect(cold.panel()).toBeNull();
  expect(receipts.held(view.review.operation.operationId)).toBe(true);
  expect(f.other).not.toHaveBeenCalled();
});

it('uses an exact deliberate Check to clear a shared hold for the current pending head', async () => {
  const view = draftFixture();
  const publication = { ...view.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  view.binding.scope.publication = publication;
  view.review.draft.eligibility.observationRevision = publication;
  const original = retainedReceipt(view);
  const receipts = new SavedCvReceipts(draftContext.selection.goalId, vi.fn());
  expect(receipts.observe({ ...view.review, state: 'saved', document: original.document })).toBe(true);
  receipts.hold(view.review.operation.operationId);
  view.review.state = 'save_pending';
  const checkFile = vi.fn<CvDraftService['checkFile']>(async () => ({ ok: true, value: original }));
  const f = openEditor(view, { overrides: { checkFile }, documentIsValid: validDocument, receipts });
  f.opener().click();
  expect(f.panel()).toBeNull();
  expect(receipts.held(view.review.operation.operationId)).toBe(true);
  activateCv(f.host, 'file-check'); await flushRestore();
  expect(checkFile).toHaveBeenCalledExactlyOnceWith({ binding: view.binding, revision: view.head.operation });
  expect(receipts.held(view.review.operation.operationId)).toBe(false);
  expect(f.editor.confirmedFileReceipt()).toEqual(original);
  f.open(); f.back();
  expect(document.activeElement).toBe(f.opener());
  expect(f.other).not.toHaveBeenCalled();
});

it('withholds layout comparison after a same-head refresh of an unresolved original, until the exact file is checked', async () => {
  const original = draftFixture();
  const initial = structuredClone(original);
  initial.review.state = 'save_pending';
  // The initial history conflicts with the displayed saved revision. Refresh
  // can resolve that conflict without independently settling the Word file.
  initial.requests.saves.push({ request: { binding: initial.binding, requestId: fixtureId(888), parent: initial.root,
    order: initial.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'c'.repeat(64),
    outcome: { state: 'unchanged', revision: { ...initial.head, savedAt: '2026-12-01T10:00:00.000Z' } } });
  const saved = retainedReceipt(original);
  const read = vi.fn<CvDraftService['read']>(async () => ({ ok: true, value: structuredClone(original) }));
  const checkFile = vi.fn<CvDraftService['checkFile']>(async () => ({ ok: true, value: saved }));
  const f = openEditor(initial, { overrides: { read, checkFile },
    documentIsValid: value => JSON.stringify(value) === JSON.stringify(saved.document) });
  expect(f.opener().getAttribute('aria-disabled')).toBe('true');
  const firstOpener = f.opener();
  activateCv(f.host, 'refresh'); await flushRestore();
  expect(read).toHaveBeenCalledExactlyOnceWith(original.binding.scope.context, original.binding.draftId);
  expect(cvControl(f.host, 'refresh')).toBeNull();
  firstOpener.click(); f.opener().click();
  expect(f.panel()).toBeNull();
  expect(f.opener().getAttribute('aria-disabled')).toBe('true');
  expect(f.host.textContent).toMatch(/Check the earlier (?:file )?save|Check the earlier file/i);
  expect(cvControl(f.host, 'present-file')).toBeNull();
  expect(cvControl(f.host, 'save-file')).toBeNull();
  expect(f.previewLayout).not.toHaveBeenCalled();
  activateCv(f.host, 'file-check'); await flushRestore();
  expect(checkFile).toHaveBeenCalledExactlyOnceWith({ binding: original.binding, revision: original.head.operation });
  expect(f.editor.confirmedFileReceipt()).toEqual(saved);
  expect(document.activeElement).toBe(cvControl(f.host, 'file-saved'));
  f.open(); f.show('Graphical'); f.generate(); await flushRestore(); f.back();
  expect(f.previewLayout).toHaveBeenCalledTimes(1);
  expect(document.activeElement).toBe(f.opener());
  expect(cvControl(f.host, 'file-saved').textContent).toContain(saved.document.fileVersionId);
  expect(f.other).not.toHaveBeenCalled();
});

it('keeps an independent local order and wording while a retained Check is delayed', async () => {
  const initial = draftFixture(); initial.review.state = 'save_pending';
  const saved = retainedReceipt(initial);
  let release!: (value: Result<ExportReceipt>) => void;
  const delayed = new Promise<Result<ExportReceipt>>(resolve => { release = resolve; });
  const checkFile = vi.fn<CvDraftService['checkFile']>(async () => ({ ok: true, value: saved }));
  checkFile.mockReturnValueOnce(delayed);
  const unrelated = vi.fn(async () => ({ ok: false as const, reason: 'Unexpected wording write' }));
  const latest = vi.fn(async () => ({ ok: true as const, value: null }));
  const wording = { review: unrelated, stage: unrelated, check: unrelated, commit: unrelated, latest };
  const f = openEditor(initial, { overrides: { checkFile, wording },
    documentIsValid: value => JSON.stringify(value) === JSON.stringify(saved.document) });
  const compare = f.opener();
  activateCv(f.host, 'file-check'); await flushRestore();
  compare.click();
  expect(f.panel()).toBeNull();
  const first = initial.head.order[0];
  activateCv(f.host, 'down-' + first.id);
  const moved = renderedSections(f.host);
  expect(moved).not.toEqual(initial.head.order.map(ref => ref.id));
  activateCv(f.host, `edit-wording-${first.id}-${first.revision}-1`);
  const field = f.host.querySelector<HTMLTextAreaElement>('.campaign-cv-wording-host textarea')!;
  field.value = 'Checked every new stock entry.';
  field.dispatchEvent(new Event('input', { bubbles: true }));
  field.focus(); field.setSelectionRange(2, 9, 'backward');
  compare.click(); release({ ok: true, value: saved }); await flushRestore();
  expect(f.panel()).toBeNull();
  expect(document.activeElement).toBe(field);
  expect(field.value).toBe('Checked every new stock entry.');
  expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 9, 'backward']);
  expect(f.editor.confirmedFileReceipt()).toBeNull();
  const cancel = [...f.host.querySelectorAll('button')].find(button => button.textContent === 'Cancel edit')!;
  cancel.focus(); cancel.click();
  const discard = [...f.host.querySelectorAll('button')].find(button => button.textContent === 'Discard unsaved wording')!;
  discard.focus(); discard.click(); await flushRestore();
  expect(renderedSections(f.host)).toEqual(moved);
  expect(f.opener().getAttribute('aria-disabled')).toBe('true');
  activateCv(f.host, 'undo');
  expect(renderedSections(f.host)).toEqual(initial.head.order.map(ref => ref.id));
  f.opener().click(); expect(f.panel()).toBeNull();
  activateCv(f.host, 'file-check'); await flushRestore();
  expect(checkFile).toHaveBeenCalledTimes(2);
  expect(f.editor.confirmedFileReceipt()).toEqual(saved);
  // With a wording service the latest wording save is read before the layouts open.
  f.opener().focus(); f.opener().click(); await flushRestore();
  expect(f.panel()).toBeTruthy(); expect(f.panel().contains(document.activeElement)).toBe(true);
  f.back();
  expect(document.activeElement).toBe(f.opener());
  expect(f.previewLayout).not.toHaveBeenCalled();
  expect(unrelated).not.toHaveBeenCalled();
  // Only the press which could open the layouts read it.
  expect(latest).toHaveBeenCalledExactlyOnceWith(initial.binding);
  expect(f.other).not.toHaveBeenCalled();
});

it('says that nothing was saved when the file of a review was not kept, and reviews it anew', async () => {
  let next = 912;
  const f = fileSequence(draftFixture(), () => fixtureId(next++));
  f.start(); await flushRestore();
  f.call.mockResolvedValueOnce(f.review);
  f.click('Review graphical CV'); await flushRestore();
  f.call.mockResolvedValueOnce({ ...f.review, state: 'file_not_kept' });
  f.click('Save this document'); await flushRestore();
  expect(f.panel().textContent).toContain(
    'Kareero no longer keeps the Word file of that review, so nothing was saved from it. Review this CV again.');
  // The focused action stays until focus leaves it, and does nothing.
  expect(f.action('Save this document')!.getAttribute('aria-disabled')).toBe('true');
  expect(f.action('Check saved file')).toBeUndefined();
  f.call.mockRejectedValueOnce('unavailable');
  f.click('Review graphical CV'); await flushRestore();
  const asked = f.call.mock.calls[2][1]?.input as { kind: string; requestId: string };
  expect(asked.kind).toBe('review');
  expect(asked.requestId).not.toBe(f.operation.operationId);
});
