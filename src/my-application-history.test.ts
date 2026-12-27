// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { escapeHtml } from './workspace-controls';
import { mountOpenApplication } from './open-application';
import { createOpenApplicationNative } from './open-application-native';
import type { Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

const id = (n: number) => '87654321-4321-4321-8321-' + String(n).padStart(12, '0');
const child = { feature: 'followed_companies', useCurrent: work => work(id(1)),
  returnToParent: () => undefined, close() {} } satisfies SavedGoalFeatureEntry<'followed_companies'>;
const source = { name: 'Alder', officialDomain: 'alder.example', qualifier: 'Rail', publisher: 'Alder',
  sourceUrl: 'https://alder.example/jobs', finalUrl: 'https://alder.example/jobs', observedAt: 1,
  publisherDate: null, excerpt: 'Open applications welcome.', channel: { destination: 'rail@alder.example',
    scope: 'Rail', instructions: 'Tell us about your interest.', excerpt: 'Open applications welcome.' } };
const draft = (revision: number) => ({ revision, savedAt: revision + 1, introduction: `Original introduction ${revision}`,
  document: { fileVersionId: id(revision + 3), filename: `CV${revision}.docx`, format: 'docx' as const, contentDigest: 'f'.repeat(64) }, source });
const drafts = [draft(2), draft(1)];
const history = (events: unknown[] = []) => ({ status: 'history', requestId: id(9), events });
const applied = { position: 1, report: 1, kind: 'applied', date: null, recordedAt: 3 };
let abort: AbortController;
let root: HTMLElement;
function visible(element: Element) { return !element.closest('[hidden], [inert], [aria-hidden="true"]'); }
function button(name: string | RegExp) {
  const found = [...root.querySelectorAll('button')].find(item => {
    const label = item.getAttribute('aria-label') || item.textContent?.trim() || '';
    return visible(item) && (typeof name === 'string' ? label === name : name.test(label));
  });
  expect(found, `visible button ${String(name)}`).toBeTruthy();
  return found!;
}
function click(name: string | RegExp) { const control = button(name); control.focus(); control.click(); return control; }
async function openSavedDrafts() {
  click('Saved drafts');
  await vi.waitFor(() => expect(button(/My application history/i)).toBeTruthy());
}
async function waitForHistory() {
  await vi.waitFor(() => {
    const panel = root.querySelector('[data-open-stage="personal"][aria-busy="false"]');
    expect(panel && visible(panel) && panel.querySelector('h5')).toBeTruthy();
  });
}
function setup(handler?: (request: Record<string, unknown>) => unknown, listed = drafts) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  abort = new AbortController(); root = document.createElement('main'); document.body.append(root);
  const invoke = vi.fn<Invoke>(async (_command, args) => {
    const request = args?.request as Record<string, unknown>;
    if (request.operation === 'history') return { status: 'history', drafts: listed, more: null };
    return handler?.(request) ?? history();
  });
  const port = createOpenApplicationNative(child, invoke);
  mountOpenApplication({ root, goal: 'Rail engineer', identity: 'Alder', evidence: id(2), source, port,
    signal: abort.signal, current: () => true, canPrepare: () => true, onPrepare: () => true, onSave: () => true,
    focusLease: trigger => ({ owns: () => document.activeElement === trigger, release() {} }),
    protect: () => undefined, showSource: original => `<details open><summary>View application instructions</summary>
      <p>${escapeHtml(original.channel?.instructions ?? '')}</p></details>` });
  return invoke;
}
async function openDraft(revision: number) {
  await openSavedDrafts();
  const trigger = click(new RegExp(`My application history.*${revision}`, 'i')); await waitForHistory();
  return trigger;
}
function unknownDate() {
  const label = [...root.querySelectorAll('label')].find(item => visible(item) && item.textContent?.includes('Date unknown'));
  expect(label).toBeTruthy();
  const control = (label!.control || label!.querySelector('input')) as HTMLInputElement;
  expect(control?.type).toBe('checkbox'); control.click();
}
function requests(invoke: ReturnType<typeof setup>, operation: string) {
  return invoke.mock.calls.map(([, args]) => args?.request as Record<string, unknown>)
    .filter(request => request.operation === operation);
}
afterEach(() => { abort?.abort(); root?.remove(); vi.restoreAllMocks(); });

it('requires explicit revision selection, preserves the original and returns focus to its exact trigger', async () => {
  const invoke = setup();
  await openSavedDrafts();
  expect(requests(invoke, 'read')).toHaveLength(0);
  expect(root.textContent).toContain('Original introduction 2');
  expect(root.textContent).toContain('Original introduction 1');
  const chosen = click(/My application history.*1/i); await waitForHistory();
  expect(requests(invoke, 'read')).toHaveLength(1);
  expect(requests(invoke, 'read')[0].draft).toEqual(drafts[1]);
  expect(root.textContent).toContain('Rail engineer');
  expect(root.textContent).toContain('Alder');
  click('Back to saved drafts');
  expect(document.activeElement).toBe(chosen);
  expect(root.textContent).toContain('Original introduction 1');
  expect(root.textContent).toContain('Original introduction 2');
});

it('records an unknown application date only after review, then rereads the same revision', async () => {
  const invoke = setup(request => request.operation === 'save'
    ? { status: 'saved', requestId: request.requestId, event: applied }
    : history(request.operation === 'read' && requests(invoke, 'save').length ? [applied] : []));
  await openDraft(1);
  click('I applied outside Kareero');
  unknownDate();
  expect(requests(invoke, 'save')).toHaveLength(0);
  click('Review');
  expect(root.textContent).toMatch(/private|device/i);
  expect(requests(invoke, 'save')).toHaveLength(0);
  click('Save record'); await waitForHistory();
  expect(requests(invoke, 'save')).toHaveLength(1);
  expect(requests(invoke, 'save')[0]).toMatchObject({ kind: 'applied', date: null, report: 1 });
  expect(requests(invoke, 'read')).toHaveLength(2);
  expect(requests(invoke, 'read')[1].draft).toEqual(drafts[1]);
  expect(root.textContent).toMatch(/reported by you/i);
  expect(button('Record interview')).toBeTruthy();
  expect(button('Record offer')).toBeTruthy();
  expect(button('Withdraw report')).toBeTruthy();
});

it('keeps the original request for Check and rereads only after a confirmed result', async () => {
  const invoke = setup(request => {
    if (request.operation === 'save') return { status: 'unconfirmed' };
    if (request.operation === 'check') return { status: 'saved', requestId: request.requestId, event: applied };
    return history(requests(invoke, 'check').length ? [applied] : []);
  });
  await openDraft(2); click('I applied outside Kareero'); unknownDate(); click('Review'); click('Save record'); await waitForHistory();
  expect(requests(invoke, 'read')).toHaveLength(1);
  click('Check'); await waitForHistory();
  const save = requests(invoke, 'save')[0]; const check = requests(invoke, 'check')[0];
  expect(check).toMatchObject({ requestId: save.requestId, kind: save.kind, date: save.date, report: save.report });
  expect(requests(invoke, 'save')).toHaveLength(1);
  expect(requests(invoke, 'read')).toHaveLength(2);
  expect(requests(invoke, 'read')[1].draft).toEqual(drafts[0]);
});

it('does not expose a late private read after foreground ownership changes', async () => {
  let resolve!: (value: unknown) => void;
  const invoke = setup(request => request.operation === 'read' ? new Promise(done => { resolve = done; }) : history());
  await openSavedDrafts(); click(/My application history.*1/i);
  await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  expect(requests(invoke, 'read')).toHaveLength(1);
  window.dispatchEvent(new Event('blur'));
  resolve(history([applied])); await waitForHistory();
  expect(root.textContent).not.toMatch(/reported by you/i);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('reviews a dated response before any write', async () => {
  const invoke = setup(() => history([applied]));
  await openDraft(1);
  click('Record interview');
  const date = [...root.querySelectorAll('input[type="date"]')].find(visible) as HTMLInputElement | undefined;
  expect(date).toBeTruthy();
  date!.value = '2024-02-29'; date!.dispatchEvent(new Event('input', { bubbles: true }));
  date!.dispatchEvent(new Event('change', { bubbles: true }));
  click('Review');
  expect(root.textContent).toContain('2024-02-29');
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('reviews a withdrawal without requiring a date', async () => {
  const invoke = setup(() => history([applied]));
  await openDraft(1);
  click('Withdraw report'); click('Review');
  expect(root.textContent).toMatch(/record|history/i);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('retains the focused return action while the saved record and its reread arrive', async () => {
  let complete!: () => void;
  let stored = false;
  const invoke = setup(request => request.operation === 'save' ? new Promise(done => {
    complete = () => {
      stored = true;
      done({ status: 'saved', requestId: request.requestId, event: applied });
    };
  }) : history(stored ? [applied] : []));
  const original = await openDraft(1);
  click('I applied outside Kareero'); unknownDate(); click('Review');
  const save = click('Save record');
  await vi.waitFor(() => expect(complete).toBeTypeOf('function'));
  const back = button('Back to saved drafts');
  expect(button('Edit').disabled).toBe(true);
  back.focus();
  back.click(); save.click();
  expect(requests(invoke, 'save')).toHaveLength(1);
  complete();
  await waitForHistory();
  expect(requests(invoke, 'read')).toHaveLength(2);
  expect(root.textContent).toMatch(/reported by you/i);
  expect(document.activeElement).toBe(back);
  back.click();
  expect(document.activeElement).toBe(original);
});

it('does not save a review after another window took the foreground', async () => {
  const invoke = setup();
  await openDraft(1);
  click('I applied outside Kareero'); unknownDate(); click('Review');
  window.dispatchEvent(new Event('blur'));
  click('Save record');
  expect(requests(invoke, 'save')).toHaveLength(0);
  expect(button('Review')).toBeTruthy();
});

it('keeps each revision action beside its heading and switches from the newer report without a passive read', async () => {
  const long = [2, 1].map(number => ({ ...draft(number),
    introduction: `Original introduction ${number}: ` + 'Detailed synthetic work experience. '.repeat(60),
    source: { ...source, channel: { ...source.channel, instructions: `Original instructions ${number}: ` + 'Read the complete instructions. '.repeat(35) } },
  }));
  let releaseEarlier!: (value: unknown) => void;
  const invoke = setup(request => request.operation === 'read' && (request.draft as { revision: number }).revision === 1
    ? new Promise(done => { releaseEarlier = done; }) : history(), long);
  await openSavedDrafts();
  const cards = [...root.querySelectorAll<HTMLElement>('[data-open-history] > li')];
  expect(cards).toHaveLength(2);
  const controls = cards.map((card, index) => {
    const revision = 2 - index;
    const heading = card.querySelector('h5')!;
    const control = heading.nextElementSibling as HTMLButtonElement;
    const label = `My application history for revision ${revision}`;
    expect(heading.textContent).toMatch(new RegExp(`^Revision ${revision} ·`));
    expect(control.tagName).toBe('BUTTON');
    expect(control.textContent?.trim()).toBe(label);
    expect(control.getAttribute('aria-label') ?? control.textContent?.trim()).toBe(label);
    expect(card.contains(control)).toBe(true);
    expect(card.textContent).toContain(long[index].introduction);
    expect(card.textContent).toContain(long[index].document.filename);
    expect(card.textContent).toContain(long[index].document.contentDigest);
    expect(card.textContent).toContain(long[index].source.channel.instructions);
    return control;
  });
  expect(requests(invoke, 'read')).toHaveLength(0);
  controls[0].focus(); controls[0].click(); await waitForHistory();
  expect(requests(invoke, 'read')).toHaveLength(1);
  expect(requests(invoke, 'read')[0].draft).toEqual(long[0]);
  click('Back to saved drafts');
  expect(document.activeElement).toBe(controls[0]);
  expect(cards[0].contains(controls[0])).toBe(true);
  expect(requests(invoke, 'history')).toHaveLength(1);
  // Check DOM order, then simulate how Tab moves focus through native details in the browser.
  const disclosures = cards.map(card => card.querySelector('summary')!);
  const actions = [...root.querySelectorAll('[data-open-history] :is(button, summary, a[href], [tabindex])')].filter(visible);
  expect(actions).toEqual([controls[0], disclosures[0], controls[1], disclosures[1]]);
  controls[0].dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
  disclosures[0].focus();
  expect(document.activeElement).toBe(disclosures[0]);
  expect(requests(invoke, 'read')).toHaveLength(1);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
  const earlierHeading = cards[1].querySelector('h5')!;
  vi.spyOn(earlierHeading, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -40, 260, 42));
  vi.spyOn(controls[1], 'getBoundingClientRect').mockReturnValue(new DOMRect(30, 12, 260, 65));
  disclosures[0].dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
  controls[1].focus();
  controls[1].dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
  expect(scroll).toHaveBeenCalledWith({ top: -50, behavior: 'instant' });
  expect(disclosures[0].closest('details')?.open).toBe(true);
  expect(document.activeElement).toBe(controls[1]);
  expect(requests(invoke, 'read')).toHaveLength(1);
  expect(requests(invoke, 'save')).toHaveLength(0);
  controls[1].click();
  await vi.waitFor(() => expect(releaseEarlier).toBeTypeOf('function'));
  expect(requests(invoke, 'read')).toHaveLength(2);
  expect(requests(invoke, 'read')[1].draft).toEqual(long[1]);
  const later = document.createElement('button'); later.textContent = 'Other control'; document.body.append(later);
  try {
    later.focus(); releaseEarlier(history()); await waitForHistory();
    expect(document.activeElement).toBe(later);
    const panel = root.querySelector<HTMLElement>('[data-open-stage="personal"]')!;
    expect(panel.textContent).toContain('Revision 1 · CV1.docx');
    expect(panel.textContent).not.toContain('Revision 2 · CV2.docx');
    expect(panel.textContent).toContain('No current report');
    expect(requests(invoke, 'save')).toHaveLength(0);
  } finally { later.remove(); }
});
