// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import { emptyLetterWording, type LetterDraftInput, type LetterRevision } from './campaign-letter-draft';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import type { MaterialReview } from './campaign-reviewed-material';
import type { EarlierLetterChoice, EarlierLetterReader } from './earlier-letter-wording';

const opener = 'Use wording from another letter in this goal';
const use = 'Use selected wording';
const exactWording = { opening: 'Madame Éloïse,', motivation: '  At the old employer.\n\nJe maîtrise le français.', closing: '  ' };
const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
function letter(n: number, vacancy: string, posting: string): MaterialReview {
  const review = draftFixture({ ...draftContext, selection: { ...draftContext.selection, vacancyId: vacancy } },
    { authority: 'greenhouse', tenant: 'sample', postingId: posting }, n).review;
  review.draft.request.kind = 'letter';
  review.draft.request.language = 'fr-CH';
  return review;
}
const target = letter(1, 'target', '41');
const source = letter(2, 'earlier', '42');
const revision: LetterRevision = { id: id(310), original: source.operation, parent: null, ordinal: 1,
  author: 'local_person', savedAt: '2026-12-01T10:00:00Z', before: emptyLetterWording(), wording: exactWording,
  changedSlots: ['opening', 'motivation', 'closing'] };
const choice: EarlierLetterChoice = { source, revision, input: { requestId: id(311), expectedParent: null, wording: exactWording } };
const active: Array<() => void> = [];
afterEach(() => { for (const dispose of active.splice(0)) dispose(); document.body.replaceChildren(); vi.restoreAllMocks(); });

function setup(options: Partial<Parameters<typeof mountCampaignLetterEditor>[1]> = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const reader = { cancelPending: vi.fn(), list: vi.fn<EarlierLetterReader['list']>(async () => ({ letters: [source], nextBefore: null })),
    revisions: vi.fn<EarlierLetterReader['revisions']>(async () => ({ choices: [choice], nextBefore: null })),
    recheck: vi.fn<EarlierLetterReader['recheck']>(async () => true) };
  const checkEmptyLetter = vi.fn(async () => true);
  const save = vi.fn(async (_input: LetterDraftInput) => ({ status: 'held' as const }));
  const mounted = mountCampaignLetterEditor(host, { original: target, editable: true,
    earlierLetters: reader, checkEmptyLetter, makeRequestId: () => id(400), save, onBack() {}, ...options });
  active.push(mounted.dispose);
  const button = (label: string) => [...host.querySelectorAll('button')].find(item => !item.closest('[hidden]') && item.textContent?.includes(label));
  const click = async (label: string) => { const item = button(label)!; expect(item).toBeDefined(); item.focus(); item.click(); await flush(); };
  const fields = [...host.querySelectorAll<HTMLTextAreaElement>('textarea')];
  const boxes = () => [...host.querySelectorAll<HTMLInputElement>('input[type=checkbox]')];
  const words = () => fields.map(field => field.value);
  async function review() { await click(opener); await click(source.operation.operationId); await click(revision.id); }
  return { host, reader, checkEmptyLetter, save, button, click, fields, boxes, words, review, dispose: mounted.dispose };
}

it('reviews the exact earlier revision, inserts selected sections once, then undoes the group or saves the target explicitly', async () => {
  const ui = setup();
  expect(ui.reader.list).not.toHaveBeenCalled();
  expect(ui.checkEmptyLetter).not.toHaveBeenCalled();
  expect(ui.button('Save letter draft')?.getAttribute('aria-disabled')).toBe('true');
  await ui.review();
  expect(ui.checkEmptyLetter).toHaveBeenCalledTimes(1);
  expect(ui.reader.revisions).toHaveBeenCalledWith(source, null);
  expect(ui.host.textContent).toContain('41');
  expect(ui.host.textContent).toContain('42');
  expect(ui.host.textContent).toContain('fr-CH');
  expect(ui.host.textContent).toContain(exactWording.motivation);
  expect(ui.boxes()).toHaveLength(2);
  expect(ui.boxes().every(box => !box.checked)).toBe(true);
  expect(ui.boxes().map(box => box.labels?.[0].textContent)).toEqual(['Use this opening', 'Use this motivation']);
  expect(ui.button(use)?.getAttribute('aria-disabled')).toBe('true');
  ui.boxes()[0].click(); ui.boxes()[1].click();
  await ui.click(use);
  expect(ui.reader.recheck).toHaveBeenCalledWith(choice);
  expect(ui.checkEmptyLetter).toHaveBeenCalledTimes(2);
  expect(ui.words()).toEqual([exactWording.opening, exactWording.motivation, '']);
  expect(document.activeElement).toBe(ui.fields[0]);
  expect(ui.save).not.toHaveBeenCalled();
  expect(ui.button('Save letter draft')?.getAttribute('aria-disabled')).toBe('false');
  ui.fields[0].setSelectionRange(1, 4, 'backward');
  ui.fields[0].dispatchEvent(new InputEvent('beforeinput', { bubbles: true }));
  ui.fields[0].value = 'Madame,';
  ui.fields[0].dispatchEvent(new InputEvent('input', { bubbles: true }));
  await ui.click('Undo wording change');
  expect(ui.words()).toEqual([exactWording.opening, exactWording.motivation, '']);
  expect(ui.fields[0].selectionStart).toBe(1);
  expect(ui.fields[0].selectionEnd).toBe(4);
  expect(ui.fields[0].selectionDirection).toBe('backward');
  await ui.click('Undo wording change');
  expect(ui.words()).toEqual(['', '', '']);
  expect(ui.fields[0].selectionStart).toBe(0);
  expect(ui.fields[1].selectionStart).toBe(0);
  expect(ui.button('Save letter draft')?.getAttribute('aria-disabled')).toBe('true');
  await ui.review();
  expect(ui.boxes().every(box => !box.checked)).toBe(true);
  expect(ui.boxes().map(box => box.labels?.[0].textContent)).toEqual(['Use this opening', 'Use this motivation']);
  ui.boxes()[1].click();
  await ui.click(use);
  await ui.click('Save letter draft');
  expect(ui.save).toHaveBeenCalledExactlyOnceWith({ requestId: id(400), expectedParent: null,
    wording: { opening: '', motivation: exactWording.motivation, closing: '' } });
});

it('holds an unavailable destination before reading earlier letters and keeps manual writing usable', async () => {
  const ui = setup();
  ui.checkEmptyLetter.mockResolvedValue(false);
  await ui.click(opener);
  expect(ui.reader.list).not.toHaveBeenCalled();
  expect(ui.host.textContent).toMatch(/could not (?:be )?confirm/i);
  ui.fields[0].focus(); ui.fields[0].value = 'My own words';
  ui.fields[0].dispatchEvent(new InputEvent('input', { bubbles: true }));
  expect(ui.words()[0]).toBe('My own words');
  expect(ui.button('Save letter draft')?.getAttribute('aria-disabled')).toBe('false');
});

it('says when only a newer version reads the earlier letters', async () => {
  const ui = setup();
  Object.assign(ui.reader, { needsLaterVersion: () => true });
  ui.reader.list.mockResolvedValue(null as never);
  await ui.click(opener);
  expect(ui.host.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
});

it('says so where saved wording revisions and the selected wording are read', async () => {
  const later = 'A newer version of Kareero saved this, so update Kareero to open it.';
  const ui = setup();
  Object.assign(ui.reader, { needsLaterVersion: () => true });
  ui.reader.revisions.mockResolvedValueOnce(null);
  await ui.click(opener);
  await ui.click(source.operation.operationId);
  expect(ui.host.textContent).toContain(later);
  expect(ui.host.textContent).not.toContain('could not be confirmed');
  await ui.click('Try again');
  await ui.click(revision.id);
  expect(ui.host.textContent).not.toContain(later);
  ui.reader.recheck.mockResolvedValueOnce(false);
  ui.boxes()[0].click();
  await ui.click(use);
  expect(ui.host.textContent).toContain(later);
  expect(ui.host.textContent).not.toContain('could not be confirmed');
  expect(ui.words()).toEqual(['', '', '']);
});

it('does not disclose a late catalogue after typing or entering a different visit', async () => {
  const ui = setup();
  const pending = deferred<Awaited<ReturnType<EarlierLetterReader['list']>>>();
  ui.reader.list.mockReturnValueOnce(pending.promise);
  await ui.click(opener);
  ui.fields[0].focus(); ui.fields[0].value = 'Later manual words';
  ui.fields[0].dispatchEvent(new InputEvent('input', { bubbles: true }));
  pending.resolve({ letters: [source], nextBefore: null }); await flush();
  expect(ui.button(source.operation.operationId)).toBeUndefined();
  expect(document.activeElement).toBe(ui.fields[0]);
  expect(ui.words()[0]).toBe('Later manual words');
  expect(ui.save).not.toHaveBeenCalled();
});

it('rechecks source and destination independently and refuses changed or stale evidence without touching wording', async () => {
  const ui = setup();
  await ui.review(); ui.boxes()[0].click();
  ui.reader.recheck.mockResolvedValueOnce(false);
  await ui.click(use);
  expect(ui.checkEmptyLetter).toHaveBeenCalledTimes(1);
  expect(ui.words()).toEqual(['', '', '']);
  ui.checkEmptyLetter.mockResolvedValueOnce(false);
  await ui.click(use);
  expect(ui.reader.recheck).toHaveBeenCalledTimes(2);
  expect(ui.checkEmptyLetter).toHaveBeenCalledTimes(2);
  expect(ui.words()).toEqual(['', '', '']);
  expect(ui.save).not.toHaveBeenCalled();
});

it('cancels insertion on a changed choice, and preserves composition during a late final target check', async () => {
  const ui = setup();
  await ui.review(); ui.boxes()[0].click();
  const sourceProof = deferred<boolean>(); ui.reader.recheck.mockReturnValueOnce(sourceProof.promise);
  await ui.click(use);
  ui.boxes()[1].click(); sourceProof.resolve(true); await flush();
  expect(ui.checkEmptyLetter).toHaveBeenCalledTimes(1);
  expect(ui.words()).toEqual(['', '', '']);
  const targetProof = deferred<boolean>(); ui.checkEmptyLetter.mockReturnValueOnce(targetProof.promise);
  await ui.click(use);
  ui.fields[2].focus(); ui.fields[2].dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
  ui.fields[2].value = 'é'; ui.fields[2].dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true }));
  targetProof.resolve(true); await flush();
  expect(ui.words()).toEqual(['', '', 'é']);
  expect(document.activeElement).toBe(ui.fields[2]);
  ui.fields[2].dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
  expect(ui.save).not.toHaveBeenCalled();
});

it('cancels a delayed revision read and retains the actual opener focus', async () => {
  const ui = setup();
  await ui.click(opener);
  const pending = deferred<Awaited<ReturnType<EarlierLetterReader['revisions']>>>();
  ui.reader.revisions.mockReturnValueOnce(pending.promise);
  await ui.click(source.operation.operationId);
  await ui.click('Cancel');
  expect(document.activeElement).toBe(ui.button(opener));
  pending.resolve({ choices: [choice], nextBefore: null }); await flush();
  expect(ui.button(revision.id)).toBeUndefined();
  expect(document.activeElement).toBe(ui.button(opener));
  expect(ui.words()).toEqual(['', '', '']);
});

it.each(['blur', 'wheel', 'selection'])('leaves the comparison open after %s while the destination is being checked', async interaction => {
  const ui = setup();
  await ui.review();
  ui.boxes()[0].click();
  const proof = deferred<boolean>();
  ui.checkEmptyLetter.mockReturnValueOnce(proof.promise);
  await ui.click(use);
  const selection = document.getSelection()!;
  try {
    if (interaction === 'blur') window.dispatchEvent(new Event('blur'));
    else if (interaction === 'wheel') ui.host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
    else {
      const range = document.createRange();
      range.selectNodeContents(ui.host.querySelector('.earlier-letter-section p')!);
      selection.removeAllRanges(); selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
    }
    proof.resolve(true); await flush();
    expect(ui.words()).toEqual(['', '', '']);
    expect(ui.boxes()[0].checked).toBe(true);
    expect(ui.button(use)?.getAttribute('aria-disabled')).toBe('false');
    if (interaction === 'selection') expect(selection.toString()).toBe(exactWording.opening);
  } finally { selection.removeAllRanges(); }
  await ui.click(use);
  expect(ui.words()).toEqual([exactWording.opening, '', '']);
  expect(ui.save).not.toHaveBeenCalled();
});

it('keeps already read letters and revisions usable when returning from another step during pagination', async () => {
  const ui = setup();
  const letters = deferred<Awaited<ReturnType<EarlierLetterReader['list']>>>();
  const revisions = deferred<Awaited<ReturnType<EarlierLetterReader['revisions']>>>();
  ui.reader.list.mockResolvedValueOnce({ letters: [source], nextBefore: id(87) }).mockReturnValueOnce(letters.promise);
  ui.reader.revisions.mockResolvedValueOnce({ choices: [choice], nextBefore: '32' }).mockReturnValueOnce(revisions.promise);
  await ui.click(opener);
  await ui.click('More earlier letters');
  ui.reader.cancelPending.mockClear();
  await ui.click(source.operation.operationId);
  expect(ui.reader.cancelPending).toHaveBeenCalled();
  letters.resolve({ letters: [], nextBefore: null }); await flush();
  await ui.click('Earlier revisions');
  ui.reader.cancelPending.mockClear();
  await ui.click(revision.id);
  expect(ui.reader.cancelPending).toHaveBeenCalled();
  revisions.resolve({ choices: [], nextBefore: null }); await flush();
  await ui.click('Back to revisions');
  ui.reader.revisions.mockResolvedValueOnce(null);
  await ui.click('Earlier revisions');
  expect(ui.reader.revisions).toHaveBeenLastCalledWith(source, '32');
  expect(document.activeElement).toBe(ui.button('Try again'));
  await ui.click('Back to earlier letters');
  ui.reader.list.mockResolvedValueOnce(null);
  await ui.click('More earlier letters');
  expect(ui.reader.list).toHaveBeenLastCalledWith(id(87));
  expect(document.activeElement).toBe(ui.button('Try again'));
  expect(ui.save).not.toHaveBeenCalled();
});

it('has no earlier-wording action on a read-only or revised target', () => {
  const held = setup({ editable: false }); expect(held.button(opener)).toBeUndefined();
  const revised = setup({ revision: { ...revision, original: target.operation } });
  expect(revised.button(opener)).toBeUndefined();
  expect(held.reader.list).not.toHaveBeenCalled(); expect(revised.reader.list).not.toHaveBeenCalled();
});
