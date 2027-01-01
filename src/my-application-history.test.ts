// @vitest-environment jsdom
import { localDay } from './calendar-days';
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
function setup(handler?: (request: Record<string, unknown>) => unknown, listed = drafts,
  focusLease?: Parameters<typeof mountOpenApplication>[0]['focusLease']) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  abort = new AbortController(); root = document.createElement('main'); document.body.append(root);
  const invoke = vi.fn<Invoke>(async (_command, args) => {
    const request = args?.request as Record<string, unknown>;
    if (request.operation === 'history') return { status: 'history', drafts: listed, more: null };
    return handler?.(request) ?? history();
  });
  const port = createOpenApplicationNative(child, invoke);
  mountOpenApplication({ root, goal: 'Rail engineer', identity: 'Alder', evidence: id(2), source, port,
    signal: abort.signal, current: () => true, canPrepare: () => true, onPrepare: () => true, onSave: () => true, mayReadAgain: () => true, onReadAgain: async () => false, focusRead() {},
    focusLease: focusLease ?? (trigger => ({ owns: () => document.activeElement === trigger, release() {} })),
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
afterEach(() => { abort?.abort(); root?.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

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

it('ends the outcome date at the local today', async () => {
  const invoke = setup(() => history([applied]));
  await openDraft(1);
  click('Record interview');
  const date = [...root.querySelectorAll('input[type="date"]')].find(visible) as HTMLInputElement;
  expect(date.max).toBe(localDay());
  const tomorrow = new Date(); tomorrow.setDate(tomorrow.getDate() + 1);
  date.value = localDay(tomorrow); date.dispatchEvent(new Event('input', { bubbles: true }));
  click('Review');
  expect(root.textContent).toContain('Enter a valid date for an event that has already happened.');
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


function reportLayout(height: number, title: number, revision: number, result: number) {
  vi.stubGlobal('innerHeight', height);
  vi.stubGlobal('scrollY', 1300);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number) => {
    if (typeof options === 'object' && options.top !== undefined) vi.stubGlobal('scrollY', options.top);
  });
  const absolute = (node: Element) => node.id === 'personal-application-heading' ? title
    : node.classList.contains('personal-application-revision') ? revision
    : node.matches('.personal-application-work > h5') ? result : undefined;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const top = absolute(this);
    return top === undefined ? new DOMRect() : new DOMRect(30, top - window.scrollY, 260, 40);
  });
  return scroll;
}

function reportPanel() { return root.querySelector<HTMLElement>('[data-open-stage="personal"]')!; }

it.each([
  { height: 700, title: 630, revision: 735, result: 1340, entryScroll: 620, resultScroll: 690 },
  { height: 480, title: 600, revision: 1130, result: 1350, entryScroll: 590, resultScroll: 920 },
])('reveals the owned earlier report before and after the read at viewport height $height', async layout => {
  const long = drafts.map(row => ({ ...row, introduction: 'Complete original introduction. '.repeat(60) }));
  const deferred: ((value: unknown) => void)[] = [];
  const captured: unknown[] = [];
  const invoke = setup(request => request.operation === 'read' && (request.draft as { revision: number }).revision === 1
    ? new Promise(done => deferred.push(done)) : history(), long, target => {
    const top = window.scrollY;
    if (target.id === 'personal-application-heading') {
      captured.push([top, reportPanel().getAttribute('aria-busy'), root.querySelector('[data-open-status]')?.textContent]);
    }
    return { owns: () => window.scrollY === top && document.activeElement === target, release() {} };
  });
  const newer = await openDraft(2);
  click('Back to saved drafts');
  expect(document.activeElement).toBe(newer);
  const scroll = reportLayout(layout.height, layout.title, layout.revision, layout.result);
  const earlier = click('My application history for revision 1');
  expect(document.activeElement).toBe(reportPanel().querySelector('h4'));
  expect(captured.at(-1)).toEqual([layout.entryScroll, 'true', 'Reading your application history…']);
  expect(scroll).toHaveBeenLastCalledWith({ top: layout.entryScroll, behavior: 'instant' });
  expect(reportPanel().querySelector('.personal-application-revision')?.textContent).toBe('Revision 1 · CV1.docx');
  expect(reportPanel().textContent).toContain(long[1].introduction);
  deferred[0](history());
  await waitForHistory();
  expect(document.activeElement).toBe(reportPanel().querySelector('h5'));
  expect(document.activeElement?.textContent).toBe('No current report');
  expect(scroll).toHaveBeenLastCalledWith({ top: layout.resultScroll, behavior: 'instant' });
  click('Back to saved drafts');
  expect(document.activeElement).toBe(earlier);

  vi.stubGlobal('scrollY', 1300);
  click('My application history for revision 1');
  expect(captured.at(-1)).toEqual([layout.entryScroll, 'true', 'Reading your application history…']);
  deferred[1](history([applied]));
  await waitForHistory();
  expect(document.activeElement?.textContent).toBe('Report 1 · Reported by you');
  expect(requests(invoke, 'read').map(request => request.draft)).toEqual([long[0], long[1], long[1]]);
  expect(requests(invoke, 'history')).toHaveLength(1);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it.each([{ status: 'unavailable' }, history()])('keeps deliberate scrolling during the earlier read', async result => {
  let complete!: (value: unknown) => void;
  const invoke = setup(() => new Promise(done => { complete = done; }), drafts, target => {
    const top = window.scrollY;
    return { owns: () => window.scrollY === top && document.activeElement === target, release() {} };
  });
  await openSavedDrafts();
  const scroll = reportLayout(480, 600, 660, 1350);
  click('My application history for revision 1');
  const pending = document.activeElement;
  expect(pending).toBe(reportPanel().querySelector('h4'));
  vi.stubGlobal('scrollY', 800);
  scroll.mockClear();
  complete(result);
  await waitForHistory();
  expect(document.activeElement).toBe(pending);
  expect(scroll).not.toHaveBeenCalled();
  expect(window.scrollY).toBe(800);
  expect(requests(invoke, 'read')).toHaveLength(1);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('reveals the requested earlier revision when a pointer opens it without moving keyboard focus', async () => {
  let complete!: (value: unknown) => void;
  const invoke = setup(() => new Promise(done => { complete = done; }));
  await openSavedDrafts();
  reportLayout(480, 600, 660, 1350);
  const recent = button('My application history for revision 2');
  const earlier = button('My application history for revision 1');
  recent.focus();
  earlier.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1, button: 0 }));
  expect(document.activeElement).toBe(reportPanel().querySelector('h4'));
  await vi.waitFor(() => expect(complete).toBeTypeOf('function'));
  complete(history());
  await waitForHistory();
  expect(document.activeElement).toBe(reportPanel().querySelector('h5'));
  expect(requests(invoke, 'read').map(item => item.draft)).toEqual([drafts[1]]);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('ignores a changed reply after the original selected history retires', async () => {
  let complete!: (value: unknown) => void;
  const invoke = setup(() => new Promise(done => { complete = done; }));
  await openSavedDrafts();
  const scroll = reportLayout(480, 600, 660, 1350);
  click('My application history for revision 1');
  const retiredPanel = reportPanel();
  abort.abort();
  const replacement = document.createElement('button');
  replacement.textContent = 'New workspace';
  root.replaceChildren(replacement);
  replacement.focus();
  scroll.mockClear();
  complete(history([applied]));
  await Promise.resolve();
  await Promise.resolve();
  expect(document.activeElement).toBe(replacement);
  expect(retiredPanel.textContent).toBe('');
  expect(scroll).not.toHaveBeenCalled();
  expect(requests(invoke, 'read')).toHaveLength(1);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('reveals an owned unavailable result without opening another draft', async () => {
  let complete!: (value: unknown) => void;
  const invoke = setup(() => new Promise(done => { complete = done; }));
  await openSavedDrafts();
  const scroll = reportLayout(480, 600, 660, 1070);
  click('My application history for revision 1');
  expect(scroll).toHaveBeenLastCalledWith({ top: 590, behavior: 'instant' });
  complete({ status: 'unavailable' });
  await waitForHistory();
  expect(document.activeElement?.textContent).toBe('History unavailable');
  expect(scroll).toHaveBeenLastCalledWith({ top: 640, behavior: 'instant' });
  expect(requests(invoke, 'read').map(request => request.draft)).toEqual([drafts[1]]);
  expect(requests(invoke, 'save')).toHaveLength(0);
});

it('preserves a selection made in the pending earlier report', async () => {
  let complete!: (value: unknown) => void;
  const invoke = setup(() => new Promise(done => { complete = done; }));
  await openSavedDrafts();
  const scroll = reportLayout(480, 600, 660, 1350);
  click('My application history for revision 1');
  const pending = document.activeElement;
  const revision = reportPanel().querySelector('.personal-application-revision')!;
  const selection = document.getSelection()!;
  selection.selectAllChildren(revision);
  try {
    scroll.mockClear();
    complete(history());
    await waitForHistory();
    expect(document.activeElement).toBe(pending);
    expect(selection.toString()).toBe('Revision 1 · CV1.docx');
    expect(scroll).not.toHaveBeenCalled();
    expect(requests(invoke, 'read')).toHaveLength(1);
  } finally { selection.removeAllRanges(); }
});
