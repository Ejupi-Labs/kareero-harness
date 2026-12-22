// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import type { CvDraftService, DraftView, Result } from './campaign-cv-draft';
import type { CvLayout, CvLayoutPreview } from './campaign-cv-layout';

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

function openEditor(initial = structuredClone(draftFixture())) {
  const host = document.body.appendChild(document.createElement('main'));
  const previewLayout = vi.fn<NonNullable<CvDraftService['previewLayout']>>(async (view, layout) => receipt(view, layout));
  const other = vi.fn(async () => ({ ok: false as const, reason: 'Unexpected operation' }));
  const service: CvDraftService = {
    read: other, takeover: other, stage: other, save: other, check: other,
    history: other, presentFile: other, saveFile: other, checkFile: other, previewLayout,
  };
  const editor = mountCampaignCvDraft(host, { initial, service, makeId: () => fixtureId(912), onBack: vi.fn(),
    reviewIsValid: value => validHistoricalMaterial(value, draftContext.selection.goalId),
    documentIsValid: () => false });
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
  return { host, opener, open, initial, panel, show, widths, placement, choose, generate, back, previewLayout, other, dispose };
}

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
