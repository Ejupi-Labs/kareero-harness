// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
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
  const found = [...root.querySelectorAll('button')].find(item => visible(item) &&
    (typeof name === 'string' ? (item.getAttribute('aria-label') || item.textContent?.trim()) === name :
      name.test(item.getAttribute('aria-label') || item.textContent?.trim() || ''));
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
function setup(handler?: (request: Record<string, unknown>) => unknown) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  abort = new AbortController(); root = document.createElement('main'); document.body.append(root);
  const invoke = vi.fn<Invoke>(async (_command, args) => {
    const request = args?.request as Record<string, unknown>;
    if (request.operation === 'history') return { status: 'history', drafts, more: null };
    return handler?.(request) ?? history();
  });
  const port = createOpenApplicationNative(child, invoke);
  mountOpenApplication({ root, goal: 'Rail engineer', identity: 'Alder', evidence: id(2), source, port,
    signal: abort.signal, current: () => true, canPrepare: () => true, onPrepare: () => true, onSave: () => true,
    focusLease: trigger => ({ owns: () => document.activeElement === trigger, release() {} }),
    protect: () => undefined, showSource: () => '<p>Original instructions</p>' });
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
