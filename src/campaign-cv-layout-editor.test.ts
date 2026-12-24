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
  overrides = {}, documentIsValid = () => false, makeId = () => fixtureId(912),
}: { overrides?: Partial<CvDraftService>; documentIsValid?: (value: SavedDocument, review: MaterialReview) => boolean;
  makeId?: () => string } = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const previewLayout = vi.fn<NonNullable<CvDraftService['previewLayout']>>(async (view, layout) => receipt(view, layout));
  const other = vi.fn(async () => ({ ok: false as const, reason: 'Unexpected operation' }));
  const service: CvDraftService = {
    read: other, takeover: other, stage: other, save: other, check: other,
    history: other, presentFile: other, saveFile: other, checkFile: other, previewLayout, ...overrides,
  };
  const editor = mountCampaignCvDraft(host, { initial, service, makeId, onBack: vi.fn(),
    reviewIsValid: value => validHistoricalMaterial(value, draftContext.selection.goalId),
    documentIsValid });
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
  return { host, opener, open, initial, panel, show, widths, placement, choose, generate, back, previewLayout, other, dispose, editor };
}

function fileSequence(source = draftFixture(), makeId?: () => string) {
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
    if (input.action.kind === 'retire') return { ...input, result: null };
    throw Error('A photo change must be explicitly expected');
  });
  const photoReply = (result: unknown) => photoCall.mockImplementationOnce(async (_command, args) => ({
    ...(args?.input as object), result: structuredClone(result),
  }));
  const native = createNativeCvDraftService((command, args) =>
    command === 'campaign_cv_photo' ? photoCall(command, args) : call(command, args));
  const f = openEditor(draft, { overrides: { graphicalFile: native.graphicalFile }, makeId });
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
  f.click('Review graphical CV');
  const current = f.widths();
  current.focus();
  f.choose(current, 'equal'); f.choose(current, 'wider_right');
  f.generate(); await flushRestore();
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
    document: { fileVersionId: fixtureId(851), filename: 'CV.docx', format: 'docx', interpretation: 'document',
      byteLength: 2310, contentDigest: view.review.contentDigest, parentVersionId: null, duplicateOf: null } };
}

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
  const wording = { review: unrelated, stage: unrelated, check: unrelated, commit: unrelated, latest: unrelated };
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
  f.open(); f.back();
  expect(document.activeElement).toBe(f.opener());
  expect(f.previewLayout).not.toHaveBeenCalled();
  expect(unrelated).not.toHaveBeenCalled();
  expect(f.other).not.toHaveBeenCalled();
});
