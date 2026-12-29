// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import type { SavedGraphicalReview } from './campaign-cv-graphical-file';
import type { SavedDocument } from './career-documents';
import type { graphicalHistoryDetail } from './goal-graphical-history';
import type { SavedCvPair } from './saved-cv-pair';
import { attachSavedCvPair } from './saved-cv-pair-view';

const revision = 'original-source-revision';
const documentReceipt = (filename: string, fileVersionId: string): SavedDocument => ({
  filename, fileVersionId, format: 'docx', interpretation: 'document', byteLength: 18,
  contentDigest: 'a'.repeat(64), parentVersionId: null,
});
const croppedPhoto: SavedGraphicalReview['photo'] = {
  generation: 'saved-generation',
  choice: { assetId: 'saved-photo', mode: 'crop', format: 'png', width: 128, height: 128,
    orientation: 1, crop: { x: 0, y: 0, side: 96 } },
};
const makeFile = (photo: SavedGraphicalReview['photo'] = 'off') => ({
  photo,
  composition: { revision: { operationId: revision } },
  document: documentReceipt('Graphical CV.docx', 'original-graphical-version'),
}) as SavedGraphicalReview;
const makePair = (previewPng: string | null = null) => ({
  state: 'matched',
  equivalent: true,
  plain: {
    document: documentReceipt('Plain CV.docx', 'original-plain-version'),
    paragraphs: ['  Name', 'Cafe\u0301', 'Repeated', 'Repeated', 'Last line  '],
  },
  graphical: { paragraphs: ['  Name', 'Café', 'Repeated', 'Repeated', 'Last line  '], previewPng },
}) as Extract<SavedCvPair, { state: 'matched' }>;

function mount(read: (file: SavedGraphicalReview, signal: AbortSignal) => Promise<SavedCvPair>,
  file = makeFile(), current = () => true, canReveal = () => true) {
  const panel = document.body.appendChild(document.createElement('section'));
  const actions = document.createElement('div');
  const check = document.createElement('button');
  check.textContent = 'Check saved file';
  actions.append(check);
  const notice = document.createElement('p');
  notice.setAttribute('role', 'status');
  const reviewed = document.createElement('div');
  const outside = document.body.appendChild(document.createElement('button'));
  panel.append(actions, notice, reviewed);
  const view = { panel, actions, notice, reviewed, check } as ReturnType<typeof graphicalHistoryDetail>;
  const handle = attachSavedCvPair(view, file, read, () => ({ current, canReveal }), () => current() ? 'ready' : 'gone');
  const section = () => panel.querySelector<HTMLElement>('[data-saved-cv-pair]');
  const control = (label: string) => [...panel.querySelectorAll('button')].find(button => button.textContent === label)!;
  const activate = (button: HTMLButtonElement) => { button.focus(); button.click(); };
  return { ...view, ...handle, outside, section, control, activate };
}

const settle = async () => { await Promise.resolve(); await Promise.resolve(); };
const texts = (section: HTMLElement) => [...section.querySelectorAll('.saved-cv-pair-text li')].map(li => li.textContent);
afterEach(() => {
  document.body.replaceChildren();
  vi.useRealTimers();
});

it('shows both exact identities and switches the selectable spelling and layout without another read', async () => {
  const pair = makePair();
  const read = vi.fn(async () => pair);
  const view = mount(read);
  expect(read).not.toHaveBeenCalled();
  expect(view.trigger.textContent).toBe('Compare saved CV files');
  view.activate(view.trigger);
  expect(view.notice.textContent).toMatch(/reading|comparing/i);
  await settle();
  const section = view.section()!;
  expect(section.textContent).toContain(revision);
  const files = section.querySelector('ul[role="list"]')!;
  function expectSavedFiles() {
    expect(section.querySelector('ul[role="list"]')).toBe(files);
    expect([...files.children].map(item => [item.tagName, item.textContent])).toEqual([
      ['LI', 'Plain · Plain CV.docx · File version original-plain-version'],
      ['LI', 'Graphical · Graphical CV.docx · File version original-graphical-version'],
    ]);
    expect(files.querySelector('button, a, input, [tabindex], [contenteditable]')).toBeNull();
  }
  expectSavedFiles();
  expect(section.textContent).toMatch(/5 paragraphs/i);
  expect(section.textContent + view.notice.textContent).toMatch(/canonical|equivalent/i);
  expect(document.activeElement).toBe(section.querySelector('h3'));
  for (const [label, expected] of [['Graphical', pair.graphical.paragraphs], ['Plain', pair.plain.paragraphs]] as const) {
    const button = view.control(label);
    view.activate(button);
    expect(button.getAttribute('aria-pressed')).toBe('true');
    expect(document.activeElement).toBe(button);
    expectSavedFiles();
    expect(section.querySelector('ol')?.getAttribute('aria-label')).toBe('Text in the saved ' + label + ' file');
    expect(texts(section)).toEqual(expected);
  }
  expect(read).toHaveBeenCalledTimes(1);
  view.control('Plain').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  expect(view.section()).toBeNull();
  expect(view.reviewed.hidden).toBe(false);
  expect(document.activeElement).toBe(view.trigger);
});

it('keeps saved wording separate from the native number and protects a selection in either layout', async () => {
  const pair = makePair();
  const lines = (name: string) => ['  1. ' + name + '  ', '', 'مرحبا · CV', 'مرحبا · CV', 'English · שלום\u00a0 '];
  const plain = lines('Cafe\u0301'), graphical = lines('Café');
  const read = vi.fn(async () => ({
    ...pair, plain: { ...pair.plain, paragraphs: plain }, graphical: { ...pair.graphical, paragraphs: graphical },
  }));
  const view = mount(read);
  view.activate(view.trigger);
  await settle();
  const section = view.section()!;
  const selection = document.getSelection()!;
  try {
    for (const [layout, expected, other] of [['Plain', plain, 'Graphical'], ['Graphical', graphical, 'Plain']] as const) {
      const list = section.querySelector('ol')!;
      expect(section.querySelectorAll('ol')).toHaveLength(1);
      expect(list.getAttribute('aria-label')).toBe('Text in the saved ' + layout + ' file');
      expect(list.querySelector('button, a, input, [tabindex], [contenteditable]')).toBeNull();
      expect(list.childNodes).toHaveLength(expected.length);
      const paragraphs = [...list.children].map((item, index) => {
        expect(item.tagName).toBe('LI');
        expect(item.childNodes).toHaveLength(1);
        const paragraph = item.firstElementChild!;
        expect(paragraph.tagName).toBe('P');
        expect(paragraph.getAttribute('dir')).toBe('auto');
        expect(paragraph.childElementCount).toBe(0);
        expect(paragraph.textContent).toBe(expected[index]);
        return paragraph;
      });
      const focus = document.activeElement;
      selection.selectAllChildren(paragraphs[0]);
      view.control(other).click();
      expect(selection.toString()).toBe(expected[0]);
      expect(list.querySelector('p')).toBe(paragraphs[0]);
      expect(view.control(layout).getAttribute('aria-pressed')).toBe('true');
      expect(document.activeElement).toBe(focus);
      selection.removeAllRanges();
      view.activate(view.control(other));
      expect(document.activeElement).toBe(view.control(other));
      expect(view.control(other).getAttribute('aria-pressed')).toBe('true');
    }
    expect(read).toHaveBeenCalledOnce();
  } finally {
    selection.removeAllRanges();
    view.clear();
  }
});

it.each([
  ['missing', /plain.*(?:no |not |has yet)|no .*plain/i],
  ['held', /verif|confirm|held/i],
  ['words', /word|text/i],
  ['graphical', /graphical/i],
  ['plain', /plain/i],
] as const)('reports %s without disclosing either file', async (state, expected) => {
  const view = mount(async () => ({ state }));
  view.activate(view.trigger);
  await settle();
  expect(view.section()).toBeNull();
  expect(view.notice.textContent).toMatch(expected);
  expect(view.trigger.getAttribute('aria-disabled')).not.toBe('true');
});

it('returns only to the same receipt when its Compare opener is gone', async () => {
  const read = vi.fn(async () => ({ state: 'missing' as const }));
  const view = mount(read);
  view.activate(view.trigger);
  await settle();
  const back = view.control('Back to saved receipt');
  view.trigger.remove();
  const check = vi.fn();
  view.check.addEventListener('click', check);
  view.activate(back);
  expect(document.activeElement).toBe(view.check);
  expect(check).not.toHaveBeenCalled();
  expect(read).toHaveBeenCalledTimes(1);
});

it('moves from Back to the surviving opener once after a withdrawn read', async () => {
  const view = mount(() => new Promise<SavedCvPair>(() => {}));
  view.activate(view.trigger);
  view.availability(false, true);
  view.availability(false, false);
  const back = view.control('Back to saved receipt');
  back.focus();
  expect(document.activeElement).toBe(back);
  const returned = vi.fn();
  view.trigger.addEventListener('focus', returned);
  back.click();
  expect(document.activeElement).toBe(view.trigger);
  expect(returned).toHaveBeenCalledTimes(1);
  view.outside.focus();
  document.dispatchEvent(new Event('selectionchange'));
  await settle();
  expect(document.activeElement).toBe(view.outside);
  expect(returned).toHaveBeenCalledTimes(1);
  view.clear();
});

it('keeps selected progress through withdrawal and never refocuses on release', async () => {
  const view = mount(() => new Promise<SavedCvPair>(() => {}));
  const selection = document.getSelection()!;
  try {
    view.activate(view.trigger);
    const progress = view.notice.textContent, original = view.notice.firstChild;
    expect(progress).toContain('Reading the saved Plain and Graphical');
    selection.selectAllChildren(view.notice);
    expect(selection.isCollapsed).toBe(false);
    expect(selection.toString()).toBe(progress);
    view.availability(false, true);
    expect(selection.toString()).toBe(progress);
    expect(view.notice.firstChild).toBe(original);
    view.availability(false, false);
    // Browser focus changes can collapse a range. Exercise this return
    // without first moving away from the focused comparison opener.
    expect(document.activeElement).toBe(view.trigger);
    view.control('Back to saved receipt').click();
    expect(document.activeElement).toBe(view.trigger);
    expect(view.notice.firstChild).toBe(original);
    expect(selection.toString()).toBe(progress);
    view.outside.focus();
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await settle();
    expect(view.notice.textContent).toBe('');
    expect(document.activeElement).toBe(view.outside);
  } finally {
    selection.removeAllRanges();
    view.clear();
  }
});

it('cancels crossed reads and keeps a later outside control focused', async () => {
  const deferred: { signal: AbortSignal; resolve: (value: SavedCvPair) => void }[] = [];
  const view = mount((_file, signal) => new Promise(resolve => deferred.push({ signal, resolve })));
  view.activate(view.trigger);
  view.clear();
  expect(deferred[0].signal.aborted).toBe(true);
  view.activate(view.trigger);
  view.outside.focus();
  deferred[1].resolve(makePair());
  deferred[0].resolve(makePair());
  await settle();
  expect(view.section()).toBeNull();
  expect(document.activeElement).toBe(view.outside);
  expect(view.trigger.getAttribute('aria-disabled')).not.toBe('true');
});

it('withholds a crop until decoded and removes its pixels when the comparison closes', async () => {
  const read = vi.fn(async () => makePair('synthetic-preview'));
  const view = mount(read, makeFile(croppedPhoto));
  view.activate(view.trigger);
  await settle();
  const image = view.panel.querySelector('img')!;
  expect(image.hidden).toBe(true);
  expect(view.section()).toBeNull();
  image.dispatchEvent(new Event('load'));
  expect(view.section()).not.toBeNull();
  view.activate(view.control('Graphical'));
  expect(image.hidden).toBe(false);
  expect(image.alt).toMatch(/crop/i);
  view.activate(view.control('Plain'));
  expect(image.hidden || !image.isConnected).toBe(true);
  view.clear();
  expect(image.hasAttribute('src')).toBe(false);
  expect(view.section()).toBeNull();
  expect(read).toHaveBeenCalledTimes(1);
});

it('withholds the pair when image decoding fails and bounds a stalled native read', async () => {
  vi.useFakeTimers();
  const failed = mount(async () => makePair('invalid'), makeFile(croppedPhoto));
  failed.activate(failed.trigger);
  await settle();
  failed.panel.querySelector('img')!.dispatchEvent(new Event('error'));
  expect(failed.section()).toBeNull();
  expect(failed.panel.querySelector('img')).toBeNull();
  expect(failed.notice.textContent).toMatch(/photo|image/i);

  let pending!: AbortSignal;
  const stalled = mount((_file, signal) => new Promise(() => { pending = signal; }));
  stalled.activate(stalled.trigger);
  await vi.advanceTimersByTimeAsync(30_000);
  expect(pending.aborted).toBe(true);
  expect(stalled.trigger.getAttribute('aria-disabled')).not.toBe('true');
  expect(stalled.notice.textContent).toMatch(/try|again/i);
  expect(stalled.section()).toBeNull();
});

it.each(['late read', 'image', 'timeout', 'retired'] as const)(
  'keeps the selected progress message until release after a %s', async mode => {
    vi.useFakeTimers();
    let finish!: (value: SavedCvPair) => void;
    let request!: AbortSignal;
    const view = mount((_file, signal) => new Promise(resolve => {
      request = signal; finish = resolve;
    }), makeFile(croppedPhoto));
    const selected = document.getSelection()!;
    try {
      view.activate(view.trigger);
      if (mode === 'image') {
        finish(makePair('synthetic-preview'));
        await settle();
      }
      const progress = view.notice.textContent;
      selected.selectAllChildren(view.notice);
      if (mode === 'timeout') await vi.advanceTimersByTimeAsync(16_000);
      else if (mode === 'image') view.panel.querySelector('img')!.dispatchEvent(new Event('load'));
      else finish(makePair('synthetic-preview'));
      await settle();
      expect(selected.toString()).toBe(progress);
      expect(view.notice.textContent).toBe(progress);
      expect(view.trigger.hasAttribute('aria-disabled')).toBe(false);
      expect(request.aborted).toBe(true);
      expect(view.panel.querySelector('img, [data-saved-cv-pair]')).toBeNull();
      if (mode === 'retired') view.clear();
      selected.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      await settle();
      if (mode === 'retired') expect(view.notice.textContent).not.toMatch(/again/i);
      else expect(view.notice.textContent).toMatch(/again/i);
      expect(document.activeElement).toBe(view.trigger);
    } finally {
      selected.removeAllRanges();
      view.clear();
    }
  });

it('removes pending image pixels and ignores a retired image load', async () => {
  const view = mount(async () => makePair('synthetic-preview'), makeFile(croppedPhoto));
  view.activate(view.trigger);
  await settle();
  const image = view.panel.querySelector('img')!;
  view.outside.focus();
  view.clear();
  image.dispatchEvent(new Event('load'));
  expect(image.hasAttribute('src')).toBe(false);
  expect(view.panel.contains(image)).toBe(false);
  expect(view.section()).toBeNull();
  expect(document.activeElement).toBe(view.outside);
});
