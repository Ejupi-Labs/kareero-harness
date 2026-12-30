// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  DirectionChange, DirectionOutcome, DirectionReference, DirectionRevision, DirectionSnapshot,
  MountWritingPreferences, WritingPreferenceAdapter, WritingPreferenceViewOptions,
} from './writing-preference-view-contract';

import { mountWritingPreferences as mount } from './writing-preferences';
import { createWritingPreferenceAdapter } from './native-writing-preference-command';
import { literal, writingWire, type WireReply, type WireRequest } from './writing-command-wire.test-fixture';

const text = 'Use short sentences.\nKeep the numbers.';
const changed = 'Keep each paragraph focused.';
const at = '2026-03-05T12:00:00Z';
const empty = (): DirectionSnapshot => ({ current: null, previous: [], pending: null });
const first: DirectionRevision = { id: 'revision-one', state: 'current', text, languages: ['it', 'fr-CH'], confirmedAt: at };
const revised: DirectionRevision = { ...first, id: 'revision-two', text: changed, languages: ['fr-CH'], confirmedAt: '2026-03-06T12:00:00Z' };
const withdrawn: DirectionRevision = { ...revised, id: 'revision-three', state: 'withdrawn', confirmedAt: '2026-03-07T12:00:00Z' };
const withdrawnFirst: DirectionRevision = { ...first, id: 'withdrawn-first', state: 'withdrawn', confirmedAt: '2026-03-05T13:00:00Z' };
const snapshot = (current: DirectionRevision, previous: DirectionReference[] = []): DirectionSnapshot =>
  ({ current, previous, pending: null });
const reference = ({ id, state, languages, confirmedAt }: DirectionRevision): DirectionReference =>
  ({ id, state, languages, confirmedAt });
const original: DirectionChange = { operation: 'operation-1', action: 'create', base: null, text, languages: ['it', 'fr-CH'] };
const result = (visit: string, change: DirectionChange, revision: DirectionRevision, state = snapshot(revision)): DirectionOutcome =>
  ({ kind: 'settled', visit, receipt: { change, revision }, snapshot: state });
const flush = async () => { for (let turn = 0; turn < 20; turn++) await Promise.resolve(); };
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  return { promise: new Promise<T>(done => { resolve = done; }), resolve };
};
function service(state = empty(), visit = 'visit-one') {
  return {
    open: vi.fn<WritingPreferenceAdapter['open']>(async () => ({ kind: 'available', visit, applicantLabel: 'Example applicant', snapshot: state })),
    current: vi.fn<WritingPreferenceAdapter['current']>(async () => ({ kind: 'available', visit, snapshot: state })),
    commit: vi.fn<WritingPreferenceAdapter['commit']>(async (_, change) => result(visit, change, first)),
    check: vi.fn<WritingPreferenceAdapter['check']>(async (_, change) => result(visit, change, first)),
    source: vi.fn<WritingPreferenceAdapter['source']>(async () => ({ kind: 'available', visit, revision: first })),
    retire: vi.fn<WritingPreferenceAdapter['retire']>(),
    setUp: vi.fn<WritingPreferenceAdapter['setUp']>(async () => ({ kind: 'available', visit, applicantLabel: 'Example applicant', snapshot: state })),
    finishSave: vi.fn<WritingPreferenceAdapter['finishSave']>(async () => ({ kind: 'available', visit, applicantLabel: 'Example applicant', snapshot: state })),
  };
}
const disposers: Array<() => void> = [];
let sequence = 0;
afterEach(() => {
  sequence = 0;
  for (const dispose of disposers.splice(0)) dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});
function parent(origin: WritingPreferenceViewOptions['origin'], adapter: WritingPreferenceAdapter) {
  const host = document.createElement('main');
  const opener = document.createElement('button');
  opener.textContent = origin === 'settings' ? 'Open preferences from Settings' : 'Open preferences from Cover letter';
  const panel = document.createElement('section');
  const unrelated = document.createElement('button');
  unrelated.textContent = 'Read another part of the parent';
  host.append(opener, unrelated, panel); document.body.append(host);
  let instance: ReturnType<MountWritingPreferences> | undefined;
  let retired = false;
  const leave = vi.fn(() => {
    close(); opener.focus();
  });
  const career = vi.fn();
  function close() { if (!retired) { retired = true; instance?.dispose(); } }
  opener.addEventListener('click', () => {
    instance = mount(panel, { origin, adapter, makeOperationId: () => 'operation-' + ++sequence, onReturn: leave, onCareerProfile: career });
  });
  opener.focus(); opener.click(); disposers.push(close);
  function button(label: string) {
    const found = [...panel.querySelectorAll('button')].find(node => node.textContent?.trim() === label);
    expect(found, 'button ' + label).toBeDefined();
    return found!;
  }
  function click(label: string) { const control = button(label); control.focus(); control.click(); return control; }
  function choice(label: string) {
    const field = [...panel.querySelectorAll<HTMLInputElement>('input[type=checkbox]')].find(item =>
      [...item.labels ?? []].some(l => l.textContent?.trim() === label));
    expect(field, 'language ' + label).toBeDefined();
    return field!;
  }
  function enter(value: string) {
    const field = panel.querySelector('textarea')!;
    expect(field).toBeTruthy(); field.focus(); field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }
  return { host, panel, opener, unrelated, button, click, choice, enter, leave, career, close };
}
type View = ReturnType<typeof parent>;

it.each(['settings', 'letter'] as const)('checks the last recorded request without saving it again from %s', async origin => {
  const recentChange = { ...original, operation: 'earlier-visit' };
  const current = { ...snapshot(revised, [reference(first)]), recentChange };
  const api = service(current, 'returning-visit');
  const view = parent(origin, api);
  await flush();
  expect(view.panel.textContent).toContain(changed);
  expect(api.check).not.toHaveBeenCalled();
  const response = deferred<DirectionOutcome>();
  api.check.mockReturnValueOnce(response.promise);
  const check = view.click('Check last change');
  check.click();
  expect(api.check).toHaveBeenCalledExactlyOnceWith('returning-visit', recentChange);
  view.unrelated.focus();
  response.resolve(result('returning-visit', recentChange, first, current));
  await flush();
  expect(document.activeElement).toBe(view.unrelated);
  expect(view.panel.textContent).toContain('Checked change');
  expect(view.panel.textContent).toContain(text);
  expect(view.panel.textContent).toContain(changed);
  expect(api.commit).not.toHaveBeenCalled();
});

it('keeps a missing Check reply attached to the original request', async () => {
  const recentChange = { ...original, operation: 'original-visit' };
  const api = service({ ...snapshot(first), recentChange });
  api.check.mockRejectedValueOnce(new Error('Interrupted'));
  const view = parent('letter', api);
  await flush();
  view.click('Check last change');
  await flush();
  expect(view.panel.textContent).toContain('Change unconfirmed');
  expect(view.panel.textContent).not.toContain('Edit direction');
  api.check.mockResolvedValueOnce(result('visit-one', recentChange, first));
  view.click('Check this change');
  await flush();
  expect(api.check.mock.calls).toEqual([['visit-one', recentChange], ['visit-one', recentChange]]);
  expect(view.panel.textContent).toContain('Current');
  expect(api.commit).not.toHaveBeenCalled();
});
const disabled = (control: HTMLButtonElement) => control.disabled || control.getAttribute('aria-disabled') === 'true';
function description(control: HTMLElement) {
  return (control.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(Boolean)
    .map(id => document.getElementById(id)?.textContent ?? '').join('\n');
}
function expectScope(control: HTMLElement, wording: string, names: string[]) {
  const details = description(control);
  expect(details).toContain(wording);
  for (const name of names) expect(details).toContain(name);
  expect(details).toContain('Choose “Prepare local letter” to use a supported direction in the selected languages.');
  expect(details).toMatch(/(applicant|profile).*(goals)|goals.*(applicant|profile)/i);
}
function expectUnconfirmedProposal(view: View, button: HTMLElement) {
  for (const passage of [view.panel.textContent, description(button)]) {
    expect(passage).not.toContain('Saved for this applicant across goals.');
    expect(passage).toContain('When you save a direction, it stays with this applicant across goals.');
  }
}
async function fillDirection(view: View) {
  await flush(); view.click('Add a writing preference');
  expect(view.panel.textContent).toContain('Usa frasi brevi');
  expect(view.panel.textContent).toContain('Utilisez des phrases courtes');
  view.enter('  \n ');
  expect(disabled(view.button('Review direction'))).toBe(true);
  view.choice('Italian').click(); view.choice('Swiss French').click();
  expect(disabled(view.button('Review direction'))).toBe(true);
  view.enter(text); expect(disabled(view.button('Review direction'))).toBe(false);
}
async function compose(view: View) {
  await fillDirection(view);
  view.click('Review direction');
}

type ReturnKey = 'Enter' | 'NumpadEnter';
// jsdom does not implement native keyboard activation. Apply its click only
// to the actual focused button after an uncancelled keydown.
function returnKey(code: ReturnKey, repeat = false, type = 'keydown') {
  const target = document.activeElement!;
  const event = new KeyboardEvent(type, { key: 'Enter', code, repeat, bubbles: true, cancelable: true,
    location: code === 'NumpadEnter' ? KeyboardEvent.DOM_KEY_LOCATION_NUMPAD : 0 });
  if (target.dispatchEvent(event) && type === 'keydown' && document.activeElement === target && target instanceof HTMLButtonElement) target.click();
}

function accessibleName(control: HTMLButtonElement) {
  const ids = control.getAttribute('aria-labelledby');
  return (ids ? ids.split(/\s+/).map(id => document.getElementById(id)?.textContent ?? '').join(' ')
    : control.getAttribute('aria-label') ?? control.textContent ?? '').trim();
}
const sourceActions = (view: View) => [...view.panel.querySelectorAll('button')].filter(control => /source/i.test(accessibleName(control)) && !disabled(control));

function visibleSourceContext(view: View, control: HTMLButtonElement) {
  const others = sourceActions(view).filter(action => action !== control);
  let context: HTMLElement = control;
  while (context.parentElement && context.parentElement !== view.panel && !others.some(action => context.parentElement!.contains(action))) {
    context = context.parentElement;
  }
  return context.textContent?.trim() ?? '';
}

function activate(control: HTMLButtonElement, input: 'Space' | 'pointer' | 'assistive') {
  control.focus();
  if (input === 'Space') {
    const key = { key: ' ', code: 'Space', bubbles: true, cancelable: true };
    const down = control.dispatchEvent(new KeyboardEvent('keydown', key));
    const up = control.dispatchEvent(new KeyboardEvent('keyup', key));
    if (down && up && document.activeElement === control) control.click();
  } else if (input === 'pointer') {
    const pointer = { bubbles: true, cancelable: true, button: 0, pointerId: 1, pointerType: 'mouse', isPrimary: true };
    control.dispatchEvent(new PointerEvent('pointerdown', { ...pointer, buttons: 1 }));
    control.dispatchEvent(new PointerEvent('pointerup', pointer));
    control.dispatchEvent(new PointerEvent('click', { ...pointer, detail: 1 }));
  } else control.click();
}

describe.each(['settings', 'letter'] as const)('general writing direction from %s', origin => {
  it('names each language by its own visible label and keeps the selected line in view', async () => {
    const api = service(), view = parent(origin, api);
    await flush(); view.click('Add a writing preference'); view.enter(text);
    const italian = view.choice('Italian'), french = view.choice('Swiss French');
    const label = italian.labels![0], other = french.labels![0];
    for (const [field, caption] of [[italian, label], [french, other]] as const) {
      expect(field.labels).toHaveLength(1);
      expect(field.id).toBeTruthy();
      expect(caption.htmlFor).toBe(field.id);
      expect(caption.control).toBe(field);
      expect(caption.contains(field)).toBe(false);
      expect(field.parentElement).toBe(caption.parentElement);
      expect(field.hasAttribute('aria-label')).toBe(false);
    }
    expect(italian.id).not.toBe(french.id);
    const edge = window.innerHeight;
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    vi.spyOn(italian, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, edge - 24, 16, 16));
    vi.spyOn(italian.parentElement!, 'getBoundingClientRect').mockReturnValue(new DOMRect(26, edge - 30, 302, 70));
    italian.focus();
    expect(document.activeElement).toBe(italian);
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 50, behavior: 'instant' });
    label.click();
    expect(italian.checked).toBe(true);
    expect(french.checked).toBe(false);
    other.click(); label.click();
    expect(italian.checked).toBe(false);
    expect(french.checked).toBe(true);
    view.click('Review direction');
    expectScope(view.button('Save direction'), text, ['Swiss French']);
    expect(api.commit).not.toHaveBeenCalled();
  });

  it('reviews exact multiline wording and named languages, returns to editing, saves once and opens immutable source', async () => {
    const api = service(); const view = parent(origin, api);
    await flush();
    expect(view.panel.textContent).toContain('No saved preferences');
    expect(view.panel.textContent).toContain('Example applicant');
    expect(view.panel.textContent).toContain('When you save a direction, it stays with this applicant across goals.');
    expect(view.panel.textContent).not.toContain('Saved for this applicant across goals.');
    expect(api.commit).not.toHaveBeenCalled();
    await compose(view);
    const save = view.button('Save direction'); expect(document.activeElement).toBe(save);
    expectScope(save, text, ['Italian', 'Swiss French']);
    expect(description(save)).toContain('Example applicant');
    expectUnconfirmedProposal(view, save);
    expect(view.panel.textContent).toContain(text);
    expect(api.commit).not.toHaveBeenCalled();
    view.click('Back to edit');
    expect(view.panel.querySelector('textarea')?.value).toBe(text);
    expect(view.choice('Italian').checked && view.choice('Swiss French').checked).toBe(true);
    view.click('Review direction');
    const pending = deferred<DirectionOutcome>();
    api.commit.mockReturnValueOnce(pending.promise);
    const confirming = view.button('Save direction'); confirming.focus(); confirming.click(); confirming.click();
    expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(view.panel.textContent).toMatch(/pending|saving/i);
    view.unrelated.focus();
    pending.resolve(result('visit-one', original, first)); await flush();
    expect(document.activeElement).toBe(view.unrelated);
    expect(view.panel.textContent).toContain('Current');
    expect(view.panel.textContent).toContain('Saved for this applicant across goals. Choose “Prepare local letter” to use a supported direction in the selected languages.');
    expect(view.panel.textContent).toContain('Entered by you');
    expect(view.panel.textContent).toContain(text);
    expect(view.panel.textContent).toMatch(/2026/);
    const source = view.click('View source'); await flush();
    expect(api.source).toHaveBeenCalledExactlyOnceWith('visit-one', first.id);
    expect(view.panel.textContent).toContain(text);
    expect(view.panel.textContent).toContain('Entered by you');
    view.click('Back to writing preferences');
    expect(document.activeElement?.textContent?.trim()).toBe(source.textContent?.trim());
    view.click('Back'); expect(view.leave).toHaveBeenCalledTimes(1); expect(document.activeElement).toBe(view.opener);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-one');
    expect(api.check).not.toHaveBeenCalled();
  });

  it('keeps new confirmation separate from revision and withdrawal and opens the previous source', async () => {
    const api = service(snapshot(first)); const view = parent(origin, api); await flush();
    view.click('Edit direction'); view.enter(changed); view.choice('Italian').click();
    view.click('Review direction'); const edit = view.button('Save direction');
    expectScope(edit, changed, ['Swiss French']); expect(view.panel.textContent).toContain(text);
    const revision: DirectionChange = { operation: 'operation-1', action: 'revise', base: first.id, text: changed, languages: ['fr-CH'] };
    api.commit.mockResolvedValueOnce(result('visit-one', revision, revised, snapshot(revised, [first])));
    edit.click(); await flush();
    view.click('Withdraw direction');
    expect(api.commit).toHaveBeenCalledTimes(1);
    const withdraw = view.button('Confirm withdrawal');
    expect(description(withdraw)).toContain(changed); expect(description(withdraw)).toContain('Swiss French');
    expect(description(withdraw)).toContain('New local letters will stop using this direction.');
    expect(description(withdraw)).not.toContain('Choose “Prepare local letter” to use');
    const removal: DirectionChange = { operation: 'operation-2', action: 'withdraw', base: revised.id, text: changed, languages: ['fr-CH'] };
    api.commit.mockResolvedValueOnce(result('visit-one', removal, withdrawn, snapshot(withdrawn, [revised, first])));
    withdraw.click(); await flush();
    expect(api.commit.mock.calls).toEqual([['visit-one', revision], ['visit-one', removal]]);
    expect(view.panel.textContent).toContain('Withdrawn');
    expect(view.panel.textContent).toContain('New local letters use the regular style.');
    expect(view.panel.textContent).not.toContain('Current direction');
    api.source.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', revision: revised });
    const earlier = [...view.panel.querySelectorAll('button')].find(b => b.textContent?.trim() === 'View source' &&
      b.getAttribute('aria-label')?.includes(revised.confirmedAt.slice(0, 10)));
    expect(earlier).toBeDefined(); earlier!.click(); await flush();
    expect(api.source).toHaveBeenCalledExactlyOnceWith('visit-one', revised.id);
    expect(view.panel.textContent).toContain(changed);
    view.click('Back to writing preferences'); expect(view.panel.textContent).toContain('Withdrawn');
  });

  it.each((['Enter', 'NumpadEnter'] as const).flatMap(code =>
    (['create', 'withdraw', 'reapply'] as const).map(action => ({ code, action }))))(
    'requires a fresh $code confirmation after reviewing $action', async ({ code, action }) => {
      const api = service(action === 'create' ? empty() : snapshot(first));
      const view = parent(origin, api);
      await flush();
      let trigger = 'Review direction';
      let attempt = original;
      let next = first;
      let previous: DirectionReference[] = [];
      if (action === 'create') await fillDirection(view);
      else if (action === 'withdraw') {
        trigger = 'Withdraw direction';
        attempt = { ...original, action: 'withdraw', base: first.id };
        next = withdrawnFirst;
        previous = [reference(first)];
      } else {
        view.click('Edit direction'); view.enter(changed); view.choice('Italian').click(); view.click('Review direction');
        const losing: DirectionChange = { ...original, action: 'revise', base: first.id, text: changed, languages: ['fr-CH'] };
        api.commit.mockResolvedValueOnce({ kind: 'conflict', visit: 'visit-one', change: losing });
        view.click('Save direction'); await flush();
        const competitor = { ...first, id: 'competing-revision', text: 'Keep the greeting formal.' };
        api.current.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', snapshot: snapshot(competitor, [reference(first)]) });
        view.click('Compare with saved direction'); await flush();
        trigger = 'Review against saved direction';
        attempt = { ...losing, operation: 'operation-2', base: competitor.id };
        next = revised;
        previous = [reference(competitor), reference(first)];
      }
      const before = api.commit.mock.calls.length;
      api.commit.mockResolvedValueOnce(result('visit-one', attempt, next, snapshot(next, previous)));
      view.button(trigger).focus(); returnKey(code);
      const confirm = view.button(action === 'withdraw' ? 'Confirm withdrawal' : 'Save direction');
      expect(document.activeElement).toBe(confirm);
      returnKey(code, true); returnKey(code, true);
      await flush();
      expect(api.commit).toHaveBeenCalledTimes(before);
      returnKey(code, false, 'keyup');
      expect(api.commit).toHaveBeenCalledTimes(before);
      expect(document.activeElement).toBe(confirm);
      returnKey(code); returnKey(code, false, 'keyup'); await flush();
      expect(api.commit).toHaveBeenCalledTimes(before + 1);
      expect(api.commit).toHaveBeenLastCalledWith('visit-one', attempt);
      expect(api.check).not.toHaveBeenCalled();
    });

  it.each(['Space', 'pointer', 'assistive'] as const)('accepts fresh %s confirmation after returning from a held key', async input => {
    const api = service(); const view = parent(origin, api);
    await fillDirection(view);
    view.button('Review direction').focus(); returnKey('Enter');
    returnKey('Enter', false, 'keyup');
    expect(api.commit).not.toHaveBeenCalled();
    const confirm = view.button('Save direction');
    expect(document.activeElement).toBe(confirm);
    activate(confirm, input); await flush();
    expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(view.panel.textContent).toContain('Current');
  });
});

type Late = 'busy' | 'unavailable' | 'unconfirmed' | 'rejected' | 'never';
const notSaved = 'This direction was not saved.';
// Submit, leave while the reply is held, and then let it answer.
async function saveAndLeave(api: ReturnType<typeof service>, origin: WritingPreferenceViewOptions['origin'], answer: Late | 'settled') {
  let resolve!: (value: DirectionOutcome) => void, reject!: (reason: unknown) => void;
  api.commit.mockReturnValueOnce(new Promise<DirectionOutcome>((done, fail) => { resolve = done; reject = fail; }));
  const view = parent(origin, api);
  await flush();
  const field = view.panel.querySelector('textarea');
  if (!field) view.click(view.panel.textContent!.includes('Edit direction') ? 'Edit direction' : 'Add a writing preference');
  view.enter(changed);
  if (!view.choice('Swiss French').checked) view.choice('Swiss French').click();
  if (view.choice('Italian').checked) view.choice('Italian').click();
  view.click('Review direction'); view.click('Save direction');
  const change = api.commit.mock.calls.at(-1)![1];
  view.click('Back');
  expect(view.leave).toHaveBeenCalledTimes(1);
  if (answer === 'settled') resolve(result('visit-one', change, revised));
  else if (answer === 'rejected') reject(new Error('Interrupted'));
  else if (answer !== 'never') resolve({ kind: answer, visit: 'visit-one', change });
  await flush();
  return change;
}
async function returnTo(api: ReturnType<typeof service>, origin: WritingPreferenceViewOptions['origin']) {
  const view = parent(origin, api);
  await flush();
  return view;
}
const message = (view: View) => view.panel.querySelector('[role=status]')!.textContent;
function expectNothingKept(view: View) {
  expect(view.panel.querySelector('textarea')).toBeNull();
  expect(view.panel.textContent).not.toContain('not saved');
}

describe.each(['settings', 'letter'] as const)('a direction whose save failed, from %s', origin => {
  it.each(['busy', 'unavailable', 'unconfirmed', 'rejected', 'never'] as const)('is given back after a %s answer', async answer => {
    const api = service();
    await saveAndLeave(api, origin, answer);
    const view = await returnTo(api, origin);
    expect(view.panel.querySelector('textarea')?.value).toBe(changed);
    expect(view.choice('Swiss French').checked).toBe(true);
    expect(view.choice('Italian').checked).toBe(false);
    expect(message(view)).toContain(notSaved);
    expect(document.activeElement?.tagName).toBe('H1');
    view.click('Back');
    expect(view.leave).not.toHaveBeenCalled();
    view.click('Keep editing');
    expect(document.activeElement).toBe(view.panel.querySelector('textarea'));
    api.commit.mockImplementationOnce(async (_, change) => result('visit-one', change, revised));
    view.click('Review direction'); view.click('Save direction'); await flush();
    expect(api.commit.mock.calls.at(-1)![1]).toMatchObject({ action: 'create', base: null, text: changed, languages: ['fr-CH'] });
    expect(view.panel.textContent).toContain('Current');
    view.click('Back');
    expectNothingKept(await returnTo(api, origin));
  });

  it('forgets words which were discarded', async () => {
    const api = service();
    await saveAndLeave(api, origin, 'busy');
    const view = await returnTo(api, origin);
    view.click('Back'); view.click('Discard unsaved wording');
    expectNothingKept(await returnTo(api, origin));
  });

  it('leaves nothing behind once the answer says that it was saved', async () => {
    const api = service();
    await saveAndLeave(api, origin, 'settled');
    expectNothingKept(await returnTo(api, origin));
  });

  it.each(['recorded', 'pending'] as const)('leaves nothing behind once storage holds it as %s', async held => {
    const api = service();
    const change = await saveAndLeave(api, origin, 'never');
    const saved: DirectionRevision = { ...revised, id: 'revision-held' };
    api.open.mockResolvedValue({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: held === 'pending' ? { ...empty(), pending: change } : { ...snapshot(saved), recentChange: change } });
    expectNothingKept(await returnTo(api, origin));
  });

  it('gives a revision back only where its earlier version is', async () => {
    const api = service(snapshot(first));
    await saveAndLeave(api, origin, 'busy');
    const other: DirectionRevision = { ...first, id: 'another-applicant-revision', text: 'Keep the greeting formal.' };
    api.open.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant', snapshot: snapshot(other) });
    const stranger = await returnTo(api, origin);
    expectNothingKept(stranger);
    expect(stranger.panel.textContent).not.toContain(changed);
    stranger.click('Back');
    const view = await returnTo(api, origin);
    expect(view.panel.querySelector('textarea')?.value).toBe(changed);
    expect(message(view)).toContain(notSaved);
  });

  it('does not offer a saved revision again', async () => {
    const api = service(snapshot(first));
    const change = await saveAndLeave(api, origin, 'never');
    const saved: DirectionRevision = { ...revised, id: 'revision-held' };
    api.open.mockResolvedValue({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: { ...snapshot(saved, [reference(first)]), recentChange: change } });
    expectNothingKept(await returnTo(api, origin));
  });

  it('gives back a change which storage refused, to be reviewed against the saved direction', async () => {
    const api = service(snapshot(first));
    const change = await saveAndLeave(api, origin, 'never');
    const other: DirectionRevision = { ...first, id: 'competing-revision', text: 'Keep the greeting formal.' };
    api.open.mockResolvedValue({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: { ...snapshot(other, [reference(first)]), recentChange: change } });
    const view = await returnTo(api, origin);
    expect(view.panel.querySelector('textarea')?.value).toBe(changed);
    expect(message(view)).toContain('This direction was not saved, because the saved direction changed.');
    view.click('Review direction');
    expect(view.panel.textContent).toContain(other.text);
    view.click('Save direction');
    expect(api.commit.mock.calls.at(-1)![1]).toMatchObject({ action: 'revise', base: other.id, text: changed });
  });

  it('gives a refused first direction back although another one is saved', async () => {
    const api = service();
    const change = await saveAndLeave(api, origin, 'never');
    api.open.mockResolvedValue({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: { ...snapshot(first), recentChange: change } });
    const view = await returnTo(api, origin);
    expect(view.panel.querySelector('textarea')?.value).toBe(changed);
    expect(message(view)).toContain('because the saved direction changed');
    view.click('Review direction'); view.click('Save direction');
    expect(api.commit.mock.calls.at(-1)![1]).toMatchObject({ action: 'revise', base: first.id, text: changed });
  });

  async function compareRefusal() {
    const api = service(snapshot(first));
    const other: DirectionRevision = { ...first, id: 'competing-revision', text: 'Keep the greeting formal.' };
    let refused!: DirectionChange;
    api.commit.mockImplementationOnce(async (visit, change) => { refused = change; return { kind: 'conflict', visit, change }; });
    api.current.mockImplementation(async () => ({ kind: 'available', visit: 'visit-one',
      snapshot: { ...snapshot(other, [reference(first)]), recentChange: refused } }));
    const view = parent(origin, api);
    await flush();
    view.click('Edit direction'); view.enter(changed);
    view.click('Review direction'); view.click('Save direction'); await flush();
    view.click('Compare with saved direction'); await flush();
    return { api, view, other };
  }

  it('still asks before leaving a compared refusal, and gives nothing back once discarded', async () => {
    const { api, view } = await compareRefusal();
    view.click('Back');
    expect(view.leave).not.toHaveBeenCalled();
    view.click('Discard unsaved wording');
    expect(view.leave).toHaveBeenCalledTimes(1);
    expectNothingKept(await returnTo(api, origin));
  });

  it('keeps the words of a compared refusal when access is lost', async () => {
    const { api, view } = await compareRefusal();
    api.source.mockResolvedValueOnce({ kind: 'unavailable', visit: 'visit-one' });
    view.click('View source'); await flush();
    expect(view.panel.textContent).toContain('Writing preferences are unavailable.');
    expect(view.panel.textContent).toContain(changed);
  });

  it('forgets words which storage turned out to hold when access is lost', async () => {
    const api = service(snapshot(first));
    let change!: DirectionChange;
    const saved: DirectionRevision = { ...first, id: 'revision-held', text: changed };
    api.commit.mockImplementationOnce(async (visit, sent) => { change = sent; return { kind: 'conflict', visit, change: sent }; });
    api.current.mockImplementation(async () => ({ kind: 'available', visit: 'visit-one',
      snapshot: { ...snapshot(saved, [reference(first)]), recentChange: change } }));
    const view = parent(origin, api);
    await flush();
    view.click('Edit direction'); view.enter(changed);
    view.click('Review direction'); view.click('Save direction'); await flush();
    view.click('Compare with saved direction'); await flush();
    api.source.mockResolvedValueOnce({ kind: 'unavailable', visit: 'visit-one' });
    view.click('View source'); await flush();
    expect(view.panel.textContent).not.toContain(changed);
    expectNothingKept(await returnTo(api, origin));
  });

  it.each(['Back', 'Cancel'] as const)('forgets words emptied by hand and left with %s', async exit => {
    const api = service();
    await saveAndLeave(api, origin, 'busy');
    const view = await returnTo(api, origin);
    view.enter('');
    view.click(exit);
    expect(view.panel.textContent).not.toContain('Discard unsaved wording?');
    expect(view.leave).toHaveBeenCalledTimes(exit === 'Back' ? 1 : 0);
    expectNothingKept(await returnTo(api, origin));
  });

  it('does not open older words over a later withdrawal after the saved text was typed back', async () => {
    const api = service(snapshot(first));
    await saveAndLeave(api, origin, 'busy');
    const view = await returnTo(api, origin);
    view.enter(first.text);
    view.choice('Italian').click();
    view.click('Cancel');
    api.commit.mockImplementationOnce(async (_, change) =>
      result('visit-one', change, withdrawnFirst, snapshot(withdrawnFirst, [reference(first)])));
    view.click('Withdraw direction'); view.click('Confirm withdrawal'); await flush();
    view.click('Back');
    api.open.mockResolvedValue({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: snapshot(withdrawnFirst, [reference(first)]) });
    const later = await returnTo(api, origin);
    expectNothingKept(later);
    expect(later.panel.textContent).toContain('This direction is withdrawn.');
  });

  it('forgets unchanged words submitted again once the page is left', async () => {
    const api = service(snapshot(first));
    api.commit.mockImplementationOnce(async (_, change) => ({ kind: 'busy', visit: 'visit-one', change }));
    const view = await returnTo(api, origin);
    view.click('Edit direction'); view.click('Review direction'); view.click('Save direction'); await flush();
    view.click('Back');
    expect(view.leave).toHaveBeenCalledTimes(1);
    expectNothingKept(await returnTo(api, origin));
  });

  it('gives the words back after finishing a save which did not hold them', async () => {
    const api = service();
    await saveAndLeave(api, origin, 'never');
    api.open.mockResolvedValueOnce({ kind: 'interrupted' });
    const view = await returnTo(api, origin);
    view.click('Finish the interrupted save'); await flush();
    expect(view.panel.querySelector('textarea')?.value).toBe(changed);
    expect(message(view)).toContain(notSaved);
  });

  it('holds the words back while another change is pending', async () => {
    const api = service();
    await saveAndLeave(api, origin, 'never');
    api.open.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant',
      snapshot: { ...empty(), pending: { ...original, operation: 'another-change', text: 'Keep the greeting formal.' } } });
    const held = await returnTo(api, origin);
    expect(held.panel.textContent).toContain('Change unconfirmed');
    expect(held.panel.textContent).not.toContain(changed);
    held.click('Back');
    expect((await returnTo(api, origin)).panel.querySelector('textarea')?.value).toBe(changed);
  });

  it('keeps nothing of a withdrawal whose answer never came', async () => {
    const api = service(snapshot(first));
    api.commit.mockReturnValueOnce(new Promise<DirectionOutcome>(() => {}));
    const view = await returnTo(api, origin);
    view.click('Withdraw direction'); view.click('Confirm withdrawal');
    view.click('Back');
    expect(view.leave).toHaveBeenCalledTimes(1);
    expectNothingKept(await returnTo(api, origin));
  });

  it.each(['another name', 'the same name and saved directions'] as const)('never shows a first direction to an applicant with %s', async who => {
    const api = service();
    await saveAndLeave(api, origin, 'busy');
    api.open.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one',
      applicantLabel: who === 'another name' ? 'Second applicant' : 'Example applicant',
      snapshot: who === 'another name' ? empty() : snapshot(first) });
    const view = await returnTo(api, origin);
    expectNothingKept(view);
    expect(view.panel.textContent).not.toContain(changed);
  });

  it('shows nothing where the applicant cannot be verified, and keeps the words for later', async () => {
    const api = service();
    await saveAndLeave(api, origin, 'never');
    api.open.mockResolvedValueOnce({ kind: 'unavailable' });
    const held = await returnTo(api, origin);
    expect(held.panel.textContent).not.toContain(changed);
    held.click('Open Career profile');
    expect((await returnTo(api, origin)).panel.querySelector('textarea')?.value).toBe(changed);
  });
});

const contradictorySnapshots = [
  { reason: 'different current wording', state: snapshot({ ...first, text: 'Unattributed writing direction.' }) },
  { reason: 'different current state', state: snapshot({ ...first, state: 'withdrawn' }) },
  { reason: 'different current languages', state: snapshot({ ...first, languages: ['fr-CH'] }) },
  { reason: 'different confirmation time', state: snapshot({ ...first, confirmedAt: revised.confirmedAt }) },
  { reason: 'empty snapshot', state: empty() },
  { reason: 'missing earlier revision', state: snapshot(withdrawn, [reference(revised)]) },
  { reason: 'different earlier state', state: snapshot(withdrawn, [reference({ ...first, state: 'withdrawn' })]) },
  { reason: 'different earlier languages', state: snapshot(withdrawn, [reference({ ...first, languages: ['fr-CH'] })]) },
];

describe.each(['commit', 'check'] as const)('attributable direction result through %s', effect => {
  async function begin() {
    const api = service(effect === 'commit' ? empty() : { ...empty(), pending: original });
    const view = parent(effect === 'commit' ? 'settings' : 'letter', api);
    if (effect === 'commit') await compose(view); else await flush();
    return { api, view, request: effect === 'commit' ? 'Save direction' : 'Check this change' };
  }

  it.each(contradictorySnapshots)('does not confirm or display a receipt with $reason', async ({ state }) => {
    const { api, view, request } = await begin();
    api[effect].mockResolvedValueOnce(result('visit-one', original, first, state));
    view.click(request); await flush();
    expect(api[effect]).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(api[effect === 'commit' ? 'check' : 'commit']).not.toHaveBeenCalled();
    expect(api.current).not.toHaveBeenCalled(); expect(api.source).not.toHaveBeenCalled();
    expect(view.panel.querySelector('[role=status]')?.textContent).toMatch(/unconfirmed|could not.*confirm|not.*confirmed/i);
    expect(view.panel.textContent).not.toContain('Entered by you');
    expect(view.panel.textContent).not.toContain('No saved preferences');
    expect(view.panel.textContent).not.toContain('Unattributed writing direction.');
    expect(view.panel.textContent).not.toContain(withdrawn.text);
    expectScope(view.button('Check this change'), original.text, ['Italian', 'Swiss French']);
  });

  it.each([
    { reason: 'identical pending intent', pending: original },
    { reason: 'altered pending intent', pending: { ...original, text: 'Unattributed writing direction.' } },
  ])('keeps the original checkable when a settlement includes an $reason with the same operation', async ({ pending }) => {
    const { api, view, request } = await begin();
    api[effect].mockResolvedValueOnce(result('visit-one', original, first, { ...snapshot(first), pending }));
    view.click(request); await flush();
    expect(api[effect]).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(api[effect === 'commit' ? 'check' : 'commit']).not.toHaveBeenCalled();
    expect(api.current).not.toHaveBeenCalled(); expect(api.source).not.toHaveBeenCalled();

    const check = view.button('Check this change');
    const unsettledStatus = view.panel.querySelector('[role=status]')?.textContent;
    const unsettledContent = view.panel.textContent;
    const unsettledScope = description(check);
    api.check.mockResolvedValueOnce(result('visit-one', original, first));
    view.click('Check this change'); await flush();
    const expectedChecks = effect === 'check' ? [['visit-one', original], ['visit-one', original]] : [['visit-one', original]];
    expect(api.check.mock.calls).toEqual(expectedChecks);
    expect(api.commit.mock.calls).toEqual(effect === 'commit' ? [['visit-one', original]] : []);
    expect(unsettledStatus).toMatch(/unconfirmed|could not.*confirm|not.*confirmed/i);
    expect(unsettledContent).not.toContain('Entered by you');
    expect(unsettledContent).not.toContain('Unattributed writing direction.');
    expect(unsettledScope).toContain(original.text);
    expect(unsettledScope).toContain('Italian'); expect(unsettledScope).toContain('Swiss French');
    expect(unsettledScope).toMatch(/save|create/i);
    expect(view.panel.textContent).toContain('Current');
    expect(view.panel.textContent).toContain(original.text);
  });

  it('distinguishes a settled original from a pending change on another operation', async () => {
    const { api, view, request } = await begin();
    const later: DirectionChange = { operation: 'operation-2', action: 'revise', base: first.id, text: changed, languages: ['fr-CH'] };
    api[effect].mockResolvedValueOnce(result('visit-one', original, first, { ...snapshot(first), pending: later }));
    view.click(request); await flush();
    expect(api[effect]).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(api[effect === 'commit' ? 'check' : 'commit']).not.toHaveBeenCalled();
    expect(view.panel.querySelector('[role=status]')?.textContent).toMatch(/original.*(saved|confirmed)/i);
    expect(view.panel.textContent).toMatch(/change unconfirmed/i);
    const check = view.button('Check this change');
    expectScope(check, later.text, ['Swiss French']);
    expect(description(check)).toMatch(/revis|edit/i);
    expect(description(check)).not.toContain(original.text);

    api.check.mockResolvedValueOnce(result('visit-one', later, revised, snapshot(revised, [reference(first)])));
    view.click('Check this change'); await flush();
    expect(api.check.mock.calls).toEqual(effect === 'check' ? [['visit-one', original], ['visit-one', later]] : [['visit-one', later]]);
    expect(api.commit.mock.calls).toEqual(effect === 'commit' ? [['visit-one', original]] : []);
    expect(view.panel.textContent).toContain('Current');
    expect(view.panel.textContent).toContain(later.text);
  });

  it('clears personal content for same-visit unavailability even when the response echoes a different change', async () => {
    const { api, view, request } = await begin();
    const different: DirectionChange = { ...original, operation: 'other-operation', text: 'A different direction.' };
    api[effect].mockResolvedValueOnce({ kind: 'unavailable', visit: 'visit-one', change: different });
    view.click(request); await flush();
    expect(api[effect]).toHaveBeenCalledExactlyOnceWith('visit-one', original);
    expect(api[effect === 'commit' ? 'check' : 'commit']).not.toHaveBeenCalled();
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-one');
    expect(view.panel.textContent).toMatch(/unavailable/i);
    expect(view.panel.textContent).toContain('Career profile');
    // Words submitted here stay readable. A change which only storage held does not.
    if (effect === 'commit') {
      expect(view.panel.querySelector('.writing-preferences-wording')?.textContent).toBe(text);
      expect(view.panel.textContent).toContain('could not confirm that this direction was saved');
    } else expect(view.panel.textContent).not.toContain(text);
    expect(view.panel.textContent).not.toContain('A different direction.');
    expect(view.panel.textContent).not.toContain('Example applicant');
    expect(view.panel.textContent).not.toContain('No saved preferences');
    expect(view.panel.textContent).not.toContain('Check this change');
  });
});

it.each(['current', 'previous'] as const)('refuses an original %s source with conflicting revision state', async location => {
  const api = service(location === 'current' ? snapshot(first) : snapshot(withdrawn, [reference(first)]));
  const view = parent(location === 'current' ? 'settings' : 'letter', api); await flush();
  const sources = sourceActions(view);
  expect(sources).toHaveLength(location === 'current' ? 1 : 2);
  api.source.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', revision: { ...first, state: 'withdrawn' } });
  const source = sources[location === 'current' ? 0 : 1];
  source.focus(); source.click(); await flush();
  expect(api.source).toHaveBeenCalledExactlyOnceWith('visit-one', first.id);
  expect(view.panel.querySelector('[role=status]')?.textContent).toMatch(/could not.*confirm|unconfirmed|not.*confirmed/i);
  expect(view.panel.textContent).not.toContain('Original direction');
  expect(view.panel.textContent).toContain(location === 'current' ? 'Current' : 'Withdrawn');
  expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
});

it('keeps an already withdrawn competing direction readable without offering a second withdrawal', async () => {
  const api = service(snapshot(first)); const view = parent('letter', api); await flush();
  const losing: DirectionChange = { ...original, action: 'withdraw', base: first.id };
  api.commit.mockResolvedValueOnce({ kind: 'conflict', visit: 'visit-one', change: losing });
  view.click('Withdraw direction'); view.click('Confirm withdrawal'); await flush();
  api.current.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', snapshot: snapshot(withdrawnFirst, [reference(first)]) });
  view.click('Compare with saved direction'); await flush();
  expect(api.current).toHaveBeenCalledExactlyOnceWith('visit-one');
  expect(view.panel.textContent).toMatch(/withdrawn/i);
  expect(view.panel.textContent).toContain(text);
  const options = [...view.panel.querySelectorAll('button')].filter(control => !disabled(control)).map(accessibleName);
  expect(options.some(name => /^(review against saved direction|withdraw direction|confirm withdrawal)$/i.test(name))).toBe(false);
  api.source.mockImplementation(async (_, id) => ({ kind: 'available', visit: 'visit-one', revision: id === first.id ? first : withdrawnFirst }));
  const source = sourceActions(view)[0]; expect(source).toBeDefined();
  source.focus(); source.click(); await flush();
  expect(api.source).toHaveBeenCalledExactlyOnceWith('visit-one', withdrawnFirst.id);
  expect(view.panel.textContent).toContain(text);
  view.click('Back to writing preferences');
  expect(view.panel.textContent).toMatch(/withdrawn/i);
  expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', losing);
  expect(api.check).not.toHaveBeenCalled();
});

describe.each(['settings', 'letter'] as const)('withdrawal wording retained within a visit from %s', origin => {
  it.each(['contradictory wording on the same base', 'identical wording on the same base', 'different wording on an unrelated base'] as const)(
    'compares and checks a different operation with %s', async relation => {
      const wire = writingWire();
      let nextId = 0;
      const adapter = createWritingPreferenceAdapter(wire.invoke, () => `90000000-0000-4000-8000-${String(++nextId).padStart(12, '0')}`);
      const withdrawal = literal('commit_withdraw').request.target;
      if (withdrawal.action !== 'commit') throw new Error('Expected the literal withdrawal');
      const losing = { ...withdrawal.change, operation: '20000000-0000-4000-8000-000000000004' };
      const observed = literal('open_conflict').reply.snapshot as DirectionSnapshot & { current: DirectionRevision };
      const foreign = 'Foreign wording attributed to the same previous direction.';
      const unrelated = relation === 'different wording on an unrelated base';
      const contradictory = relation === 'contradictory wording on the same base';
      const history = unrelated ? {
        ...observed, current: { ...observed.current, id: '30000000-0000-4000-8000-000000000002:4',
          text: 'Keep the greeting formal.', confirmedAt: '2026-01-02T03:04:08Z' },
        previous: [reference(observed.current), ...observed.previous],
      } : observed;
      const different: DirectionChange = { ...losing, operation: '20000000-0000-4000-8000-000000000005',
        ...(unrelated ? { base: observed.current.id, text: observed.current.text, languages: observed.current.languages }
          : { text: contradictory ? foreign : losing.text }) };
      function checkFor(change: DirectionChange) {
        return { name: 'check_conflict', target: (target: WireRequest['target']) => {
          if (target.action !== 'check') throw new Error('Expected the original withdrawal check');
          return { ...target, change };
        }, reply: (reply: WireReply) => ({ ...reply, change }) };
      }
      function currentFor(change: DirectionChange) {
        return { name: 'current', reply: (reply: WireReply) => ({ ...reply, snapshot: { ...history, recentChange: change } }) };
      }
      wire.queue('document', { name: 'open_conflict', reply: reply => ({ ...reply, snapshot: { ...history, recentChange: losing } }) },
        checkFor(losing), currentFor(different));
      const view = parent(origin, adapter);
      await flush();
      expect(view.panel.textContent).toContain(history.current.text);
      view.click('Check last change'); await flush();
      expect(view.panel.textContent).toContain('A different direction was saved');
      expect(view.panel.textContent).toContain(losing.text);
      view.click('Compare with saved direction'); await flush();

      const expectedLast = contradictory ? losing : different;
      if (contradictory) {
        expect(view.panel.textContent).toContain('A different direction was saved');
        expect(view.panel.querySelector('[role=status]')?.textContent).toMatch(/saved direction could not be confirmed/i);
        expect(view.panel.textContent).not.toContain('Compare both directions');
        expect(view.panel.textContent).not.toContain('Review against saved direction');
        expect(view.panel.textContent).toContain(losing.text);
        expect(view.panel.textContent).not.toContain(foreign);
        expect(wire.requests.map(request => request.target.action)).toEqual(['document', 'open', 'check', 'current']);
        // A later consistent read can still use the same visit and exact original request.
        wire.queue(currentFor(losing));
        view.click('Compare with saved direction'); await flush();
      }
      expect(view.panel.textContent).toContain('Compare both directions');
      expect(view.panel.textContent).toContain(losing.text);
      expect(view.panel.textContent).toContain(history.current.text);
      expect(view.panel.textContent).not.toContain(foreign);
      view.click('Review against saved direction');
      expect(view.panel.textContent).toContain('Review withdrawal');
      view.click('Cancel');
      expect(view.panel.textContent).toContain(history.current.text);
      expect(view.panel.textContent).not.toContain(foreign);

      const predecessor = literal('source_confirmed').reply.revision as DirectionRevision;
      const successor = literal('source_withdrawn').reply.revision as DirectionRevision;
      const sources = [...(unrelated ? [observed.current] : []), successor, predecessor];
      for (const revision of sources) {
        wire.queue({ name: revision.state === 'withdrawn' ? 'source_withdrawn' : 'source_confirmed', target: target => {
          if (target.action !== 'source') throw new Error('Expected the original source request');
          return { ...target, revision: revision.id };
        }, reply: reply => ({ ...reply, revision }) });
        const index = history.previous.findIndex(item => item.id === revision.id) + 1;
        expect(index).toBeGreaterThan(0);
        const source = sourceActions(view).find(control => accessibleName(control).startsWith(`View source · Previous version ${index} ·`));
        expect(source).toBeDefined();
        source!.focus(); source!.click(); await flush();
        expect(view.panel.textContent).toContain('Original direction');
        expect(view.panel.textContent).toContain(revision.text);
        expect(view.panel.textContent).not.toContain(foreign);
        view.click('Back to writing preferences');
      }
      expect(wire.requests.filter(request => request.target.action === 'source').map(request => 'revision' in request.target && request.target.revision))
        .toEqual(sources.map(revision => revision.id));

      wire.queue(checkFor(expectedLast));
      view.click('Check last change'); await flush();
      expect(view.panel.textContent).toContain('A different direction was saved');
      expect(view.panel.textContent).toContain(expectedLast.text);
      expect(view.panel.textContent).not.toContain(foreign);
      expect(wire.requests.filter(request => request.target.action === 'check').map(request => 'change' in request.target && request.target.change))
        .toEqual([losing, expectedLast]);
      expect(wire.requests.filter(request => ['commit', 'retire_visit', 'retire_attempt'].includes(request.target.action))).toEqual([]);
      wire.clean();
    });
});

it('discloses the newly saved direction before reapplying a revision over a competing withdrawal', async () => {
  const api = service(snapshot(first)); const view = parent('settings', api); await flush();
  view.click('Edit direction'); view.enter(changed); view.choice('Italian').click(); view.click('Review direction');
  const losing: DirectionChange = { ...original, action: 'revise', base: first.id, text: changed, languages: ['fr-CH'] };
  api.commit.mockResolvedValueOnce({ kind: 'conflict', visit: 'visit-one', change: losing });
  view.click('Save direction'); await flush();
  api.current.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', snapshot: snapshot(withdrawnFirst, [reference(first)]) });
  view.click('Compare with saved direction'); await flush();
  expect(view.panel.textContent).toMatch(/withdrawn/i);
  expect(view.panel.textContent).toContain(text);
  expect(view.panel.textContent).toContain(changed);
  view.click('Review against saved direction');
  const confirm = view.button('Save direction');
  expect(document.activeElement).toBe(confirm);
  expectScope(confirm, changed, ['Swiss French']);
  expect(description(confirm)).toContain('Confirming this direction will save a new current direction for this applicant.');
  expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', losing);
  const retry: DirectionChange = { ...losing, operation: 'operation-2', base: withdrawnFirst.id };
  api.commit.mockResolvedValueOnce(result('visit-one', retry, revised, snapshot(revised, [reference(withdrawnFirst), reference(first)])));
  confirm.click(); await flush();
  expect(api.commit.mock.calls).toEqual([['visit-one', losing], ['visit-one', retry]]);
  expect(view.panel.textContent).toContain('Current');
  expect(view.panel.textContent).toContain(changed);
  expect(api.check).not.toHaveBeenCalled();
});

it.each(['settings', 'letter'] as const)('identifies and returns to the exact checked source among same-day versions from %s', async origin => {
  const second: DirectionRevision = { ...first, id: 'same-day-second', text: 'Keep the greeting formal.', confirmedAt: '2026-03-05T13:00:00Z' };
  const latest: DirectionRevision = { ...second, id: 'same-day-latest', confirmedAt: '2026-03-05T14:00:00Z',
    ...(origin === 'letter' ? { state: 'withdrawn' as const } : { text: 'Use plain language.' }) };
  const settled = snapshot(latest, [reference(second), reference(first)]);
  const api = service({ ...settled, pending: original });
  const view = parent(origin, api); await flush();
  api.check.mockResolvedValueOnce(result('visit-one', original, first, settled));
  view.click('Check this change'); await flush();
  expect(api.check).toHaveBeenCalledExactlyOnceWith('visit-one', original);
  expect(api.commit).not.toHaveBeenCalled();
  expect(view.panel.textContent).toMatch(/original.*(saved|confirmed)|checked.*(saved|confirmed)/i);
  expect(view.panel.textContent).toContain(latest.text);
  expect(view.panel.textContent).toContain(origin === 'letter' ? 'Withdrawn' : 'Current');

  const actions = sourceActions(view);
  expect(actions.length).toBeGreaterThanOrEqual(3);
  const names = actions.map(accessibleName);
  expect(new Set(names).size).toBe(names.length);
  const visibleContexts = actions.map(action => visibleSourceContext(view, action));
  expect(new Set(visibleContexts).size).toBe(visibleContexts.length);
  const checkedAction = actions.filter((action, index) => /checked|original (?:change|save|request|direction|revision)|saved change|confirmed request/i
    .test([names[index], description(action), visibleContexts[index]].join(' ')));
  expect(checkedAction).toHaveLength(1);
  const checkedName = accessibleName(checkedAction[0]);

  const revisions = [first, second, latest];
  api.source.mockImplementation(async (_, id) => {
    const revision = revisions.find(value => value.id === id);
    return revision ? { kind: 'available', visit: 'visit-one', revision } : { kind: 'unavailable', visit: 'visit-one' };
  });
  for (const name of [checkedName, ...names.filter(value => value !== checkedName)]) {
    const action = sourceActions(view).find(value => accessibleName(value) === name);
    expect(action).toBeDefined();
    action!.focus(); action!.click(); await flush();
    const id = api.source.mock.lastCall?.[1];
    const revision = revisions.find(value => value.id === id);
    expect(revision).toBeDefined();
    if (name === checkedName) {
      expect(id).toBe(first.id);
      expect(view.panel.textContent).not.toContain(latest.text);
    }
    expect(view.panel.textContent).toContain(revision!.text);
    view.click('Back to writing preferences');
    expect(document.activeElement).toBeInstanceOf(HTMLButtonElement);
    expect(accessibleName(document.activeElement as HTMLButtonElement)).toBe(name);
    expect(view.panel.textContent).toContain(latest.text);
  }
  expect(new Set(api.source.mock.calls.map(([, id]) => id))).toEqual(new Set(revisions.map(value => value.id)));
  expect(api.check).toHaveBeenCalledExactlyOnceWith('visit-one', original);
  expect(api.commit).not.toHaveBeenCalled();
});

it.each(['same visit', 'reconstructed visit'] as const)('checks the exact unsettled original after newer withdrawal in %s', async mode => {
  const latest = snapshot(withdrawn, [revised, first]);
  const api = service(mode === 'same visit' ? empty() : { ...latest, pending: original });
  const view = parent('letter', api);
  if (mode === 'same visit') {
    await compose(view); api.commit.mockResolvedValueOnce({ kind: 'unconfirmed', visit: 'visit-one', change: original });
    view.click('Save direction'); await flush();
  } else await flush();
  const check = view.button('Check this change');
  expectScope(check, text, ['Italian', 'Swiss French']);
  expect(description(check)).toMatch(/save|create/i);
  expectUnconfirmedProposal(view, check);
  api.check.mockResolvedValueOnce(result('visit-one', original, first, latest));
  check.click(); await flush();
  expect(api.check).toHaveBeenCalledExactlyOnceWith('visit-one', original);
  expect(api.commit).toHaveBeenCalledTimes(mode === 'same visit' ? 1 : 0);
  expect(view.panel.textContent).toMatch(/original.*(saved|confirmed)/i);
  expect(view.panel.textContent).toContain('Withdrawn');
  expect(view.panel.textContent).not.toContain('Current direction');
});

it.each(['revise', 'withdraw'] as const)('checks the exact pending %s with its original language and action', async action => {
  const api = service(snapshot(first)); const view = parent('settings', api); await flush();
  if (action === 'revise') {
    view.click('Edit direction'); view.enter(changed); view.choice('Italian').click(); view.click('Review direction');
  } else view.click('Withdraw direction');
  const attempt: DirectionChange = action === 'revise'
    ? { operation: 'operation-1', action, base: first.id, text: changed, languages: ['fr-CH'] }
    : { operation: 'operation-1', action, base: first.id, text, languages: ['it', 'fr-CH'] };
  api.commit.mockResolvedValueOnce({ kind: 'unconfirmed', visit: 'visit-one', change: attempt });
  view.click(action === 'revise' ? 'Save direction' : 'Confirm withdrawal'); await flush();
  const control = view.button('Check this change');
  expect(description(control)).toContain(attempt.text);
  expect(description(control)).toContain('Swiss French');
  if (action === 'withdraw') expect(description(control)).toContain('Italian');
  expect(description(control)).toMatch(action === 'revise' ? /revis|edit/i : /withdraw/i);
  const completed = action === 'revise' ? revised : { ...first, id: 'withdrawn-first', state: 'withdrawn' as const };
  api.check.mockResolvedValueOnce(result('visit-one', attempt, completed, snapshot(completed, [first])));
  control.click(); await flush();
  expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', attempt);
  expect(api.check).toHaveBeenCalledExactlyOnceWith('visit-one', attempt);
  expect(view.panel.textContent).toContain(action === 'revise' ? 'Current' : 'Withdrawn');
});

it('retains the competing proposal and requires another review and a fresh operation on the new base', async () => {
  const api = service(snapshot(first)); const view = parent('settings', api); await flush();
  view.click('Edit direction'); view.enter(changed); view.click('Review direction');
  const attempted: DirectionChange = { operation: 'operation-1', action: 'revise', base: first.id, text: changed, languages: ['it', 'fr-CH'] };
  api.commit.mockResolvedValueOnce({ kind: 'conflict', visit: 'visit-one', change: attempted });
  view.click('Save direction'); await flush();
  expect(api.current).not.toHaveBeenCalled(); expect(api.commit).toHaveBeenCalledTimes(1);
  expectUnconfirmedProposal(view, view.button('Compare with saved direction'));
  const competitor = { ...first, id: 'competitor', text: 'Keep the greeting formal.' };
  api.current.mockResolvedValueOnce({ kind: 'available', visit: 'visit-one', snapshot: snapshot(competitor, [first]) });
  view.click('Compare with saved direction'); await flush();
  expect(view.panel.textContent).toContain(competitor.text);
  expect(view.panel.textContent).toContain(changed);
  const intent = view.panel.querySelector('.writing-preferences-review');
  expect(intent?.textContent).toContain('Your intended change');
  expect(intent?.textContent).not.toContain('Saved for this applicant across goals.');
  view.click('Review against saved direction'); expect(api.commit).toHaveBeenCalledTimes(1);
  const retry: DirectionChange = { ...attempted, operation: 'operation-2', base: competitor.id };
  api.commit.mockResolvedValueOnce(result('visit-one', retry, revised));
  view.click('Save direction'); await flush();
  expect(api.commit.mock.calls).toEqual([['visit-one', attempted], ['visit-one', retry]]);
});

it('keeps an altered response unconfirmed and distinguishes unqualified access from an empty list', async () => {
  const api = service(); const view = parent('settings', api);
  await compose(view);
  api.commit.mockResolvedValueOnce(result('visit-one', { ...original, text: 'A different intent' }, first));
  view.click('Save direction'); await flush();
  expect(view.panel.textContent).not.toContain('Entered by you');
  expect(view.button('Check this change')).toBeTruthy();
  expect(api.check).not.toHaveBeenCalled();
  view.close();
  const unknown = service(empty(), 'new-visit'); unknown.open.mockResolvedValueOnce({ kind: 'unavailable' });
  const next = parent('letter', unknown); await flush();
  expect(next.panel.textContent).toMatch(/unavailable/i);
  expect(next.panel.textContent).toContain('Career profile');
  expect(next.panel.textContent).not.toContain('No saved preferences');
  expect(next.panel.textContent).not.toContain(text);
  expect(unknown.commit).not.toHaveBeenCalled();
});

it.each(['open', 'commit', 'check', 'source', 'current'] as const)('retires delayed %s before a same-name applicant replaces the view', async effect => {
  const api = service(effect === 'source' || effect === 'current' ? snapshot(first) : effect === 'check' ? { ...empty(), pending: original } : empty());
  const release = deferred<any>();
  if (effect === 'open') api.open.mockReturnValueOnce(release.promise);
  const view = parent('settings', api); await flush();
  if (effect === 'commit') { await compose(view); api.commit.mockReturnValueOnce(release.promise); view.click('Save direction'); }
  if (effect === 'check') { api.check.mockReturnValueOnce(release.promise); view.click('Check this change'); }
  if (effect === 'source') { api.source.mockReturnValueOnce(release.promise); view.click('View source'); }
  if (effect === 'current') {
    view.click('Edit direction'); view.enter(changed); view.click('Review direction');
    const attempt = { ...original, action: 'revise' as const, base: first.id, text: changed };
    api.commit.mockResolvedValueOnce({ kind: 'conflict', visit: 'visit-one', change: attempt });
    view.click('Save direction'); await flush(); api.current.mockReturnValueOnce(release.promise); view.click('Compare with saved direction');
  }
  view.close(); expect(view.panel.textContent).not.toContain(text);
  const next = parent('letter', service(empty(), 'visit-two')); await flush(); next.unrelated.focus();
  const before = next.panel.textContent;
  release.resolve(effect === 'open' ? { kind: 'available', visit: 'visit-one', applicantLabel: 'Example applicant', snapshot: snapshot(first) }
    : effect === 'source' ? { kind: 'available', visit: 'visit-one', revision: first }
      : effect === 'current' ? { kind: 'available', visit: 'visit-one', snapshot: snapshot(first) }
        : result('visit-one', original, first));
  await flush();
  expect(view.panel.textContent).not.toContain(text);
  expect(next.panel.textContent).toBe(before);
  expect(next.panel.textContent).not.toContain(text);
  expect(document.activeElement).toBe(next.unrelated);
  expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-one');
});

it('requires a deliberate language and meaningful bounded Unicode wording without changing valid text', async () => {
  const api = service(); const view = parent('letter', api); await flush();
  view.click('Add a writing preference');
  view.enter('A valid direction');
  expect(disabled(view.button('Review direction'))).toBe(true);
  view.choice('Swiss French').click();
  for (const invalid of [' ', 'Line\twith a tab', 'Word\u007f', 'Word\u0085', 'x'.repeat(2001)]) {
    view.enter(invalid);
    expect(disabled(view.button('Review direction'))).toBe(true);
  }
  const exact = ' ' + 'é'.repeat(1996) + '𐐷\n ';
  expect([...exact]).toHaveLength(2000);
  view.enter(exact);
  const field = view.panel.querySelector('textarea')!;
  field.setSelectionRange(1, 5);
  expect(field.selectionStart).toBe(1); expect(field.selectionEnd).toBe(5);
  expect(disabled(view.button('Review direction'))).toBe(false);
  view.click('Review direction');
  expectScope(view.button('Save direction'), exact, ['Swiss French']);
  view.click('Back to edit');
  expect(view.panel.querySelector('textarea')?.value).toBe(exact);
  expect(api.commit).not.toHaveBeenCalled();
});

it('keeps the original pending check when a reply has no attributable result', async () => {
  const api = service(); const view = parent('settings', api); await compose(view);
  api.commit.mockRejectedValueOnce(new Error('interrupted'));
  view.click('Save direction'); await flush();
  api.check.mockResolvedValueOnce({ kind: 'not_found', visit: 'visit-one', change: original });
  view.click('Check this change'); await flush();
  expect(view.panel.textContent).toContain('unconfirmed');
  expect(view.panel.textContent).not.toContain('Entered by you');
  expect(view.button('Check this change')).toBeTruthy();
  expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', original);
  expect(api.check).toHaveBeenCalledExactlyOnceWith('visit-one', original);
});

it('preserves selected review words when the pending reply settles during later reading', async () => {
  const api = service(); const view = parent('settings', api); await compose(view);
  const reply = deferred<DirectionOutcome>(); api.commit.mockReturnValueOnce(reply.promise);
  view.click('Save direction');
  const passage = [...view.panel.querySelectorAll('p')].find(node => node.textContent === text)!;
  const selection = document.getSelection()!;
  const range = document.createRange(); range.setStart(passage.firstChild!, 0); range.setEnd(passage.firstChild!, 19);
  selection.removeAllRanges(); selection.addRange(range);
  const selected = selection.toString();
  expect(selected).toBe('Use short sentences');
  reply.resolve(result('visit-one', original, first)); await flush();
  expect(selection.toString()).toBe(selected);
  expect(passage.isConnected).toBe(true);
  expect(view.panel.textContent).toContain('Current');
  expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-one', original);
});

it('retires current content when authority is lost during a source read', async () => {
  const api = service(snapshot(first)); const view = parent('letter', api); await flush();
  api.source.mockResolvedValueOnce({ kind: 'unavailable', visit: 'visit-one' });
  view.click('View source'); await flush();
  expect(view.panel.textContent).toMatch(/unavailable/i);
  expect(view.panel.textContent).toContain('Career profile');
  expect(view.panel.textContent).not.toContain(text);
  expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-one');
  expect(api.commit).not.toHaveBeenCalled();
});

// Reproduce a short result above the visible area after native focus has
// positioned its heading. jsdom has no layout or automatic focus scrolling.
function measureConfirmation(view: View, initialTop = -50, gap = 125) {
  const scroll = document.scrollingElement ?? document.documentElement;
  const previous = scroll.scrollTop;
  scroll.scrollTop = 350;
  disposers.push(() => { scroll.scrollTop = previous; });
  const status = view.panel.querySelector<HTMLElement>('[role="status"]')!;
  const measure = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const top = initialTop + 350 - scroll.scrollTop;
    if (this === status) return new DOMRect(24, top, 552, 92);
    if (this.tagName === 'H2' && view.panel.contains(this)) return new DOMRect(24, top + gap, 552, 50);
    return measure.call(this);
  });
  return { status, scroll };
}

describe.each(['settings', 'letter'] as const)('visible confirmations from %s', origin => {
  it.each(['create', 'revise', 'withdraw', 'check'] as const)('shows both the %s result and its focused heading', async action => {
    const api = service(action === 'create' ? empty() : action === 'check' ? { ...empty(), pending: original } : snapshot(first));
    const view = parent(origin, api);
    await flush();
    if (action === 'create') await compose(view);
    if (action === 'revise') {
      view.click('Edit direction'); view.enter(changed); view.choice('Italian').click(); view.click('Review direction');
      api.commit.mockImplementationOnce(async (visit, intent) => result(visit, intent, revised, snapshot(revised, [first])));
    }
    if (action === 'withdraw') {
      view.click('Withdraw direction');
      api.commit.mockImplementationOnce(async (visit, intent) => result(visit, intent, withdrawnFirst, snapshot(withdrawnFirst, [first])));
    }
    const { status } = measureConfirmation(view);
    view.click(action === 'check' ? 'Check this change' : action === 'withdraw' ? 'Confirm withdrawal' : 'Save direction');
    await flush();
    expect(view.panel.querySelectorAll('[role="status"]')).toHaveLength(1);
    expect(status.textContent).toMatch(/confirmed|saved/i);
    const heading = view.panel.querySelector('h2')!;
    expect(document.activeElement).toBe(heading);
    expect(heading.textContent).toBe(action === 'withdraw' ? 'Withdrawn' : 'Current');
    expect(status.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    expect(heading.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight);
    expect(api.commit).toHaveBeenCalledTimes(action === 'check' ? 0 : 1);
    expect(api.check).toHaveBeenCalledTimes(action === 'check' ? 1 : 0);
  });

  it.each(['already visible', 'too tall', 'later reading', 'external focus'] as const)('keeps the existing position for %s', async mode => {
    const api = service();
    const view = parent(origin, api);
    await compose(view);
    const reply = deferred<DirectionOutcome>(); api.commit.mockReturnValueOnce(reply.promise);
    const { scroll } = measureConfirmation(view, mode === 'already visible' ? 35 : -50,
      mode === 'too tall' ? window.innerHeight - 10 : 125);
    view.click('Save direction');
    if (mode === 'external focus') view.unrelated.focus();
    if (mode === 'later reading') document.dispatchEvent(new Event('scroll'));
    reply.resolve(result('visit-one', original, first));
    await flush();
    expect(scroll.scrollTop).toBe(350);
    if (mode === 'external focus') expect(document.activeElement).toBe(view.unrelated);
    expect(view.panel.textContent).toContain('Current');
  });
});

describe('missing writing storage', () => {
  const missing = 'Kareero found no saved writing directions for this applicant.';
  const setUpLabel = 'Set up writing preferences';
  const buttons = (view: ReturnType<typeof parent>) => [...view.panel.querySelectorAll('button')].map(node => node.textContent);

  it.each(['settings', 'letter'] as const)('creates storage from %s only when the person asks', async origin => {
    const api = service();
    api.open.mockResolvedValue({ kind: 'not_set_up' });
    const view = parent(origin, api);
    await flush();
    expect(view.panel.textContent).toContain(missing);
    expect(api.setUp).not.toHaveBeenCalled();
    view.click(setUpLabel);
    await flush();
    expect(api.setUp).toHaveBeenCalledOnce();
    expect(view.panel.querySelector('[role=status]')!.textContent).toBe('Writing preferences are set up.');
    expect(view.panel.textContent).toContain('Applicant · Example applicant');
    expect(buttons(view)).toContain('Add a writing preference');
    expect(buttons(view)).not.toContain(setUpLabel);
  });

  it('offers setup again after a failure and ignores a second press while it runs', async () => {
    const api = service();
    api.open.mockResolvedValue({ kind: 'not_set_up' });
    const held = deferred<Awaited<ReturnType<WritingPreferenceAdapter['setUp']>>>();
    api.setUp.mockReturnValueOnce(held.promise).mockRejectedValueOnce(new Error('interrupted'));
    const view = parent('settings', api);
    await flush();
    view.click(setUpLabel);
    view.click(setUpLabel);
    expect(api.setUp).toHaveBeenCalledOnce();
    held.resolve({ kind: 'unavailable' });
    await flush();
    expect(view.panel.textContent).toContain('could not confirm that writing preferences were set up');
    view.click(setUpLabel);
    await flush();
    view.click(setUpLabel);
    await flush();
    expect(api.setUp).toHaveBeenCalledTimes(3);
    expect(buttons(view)).toContain('Add a writing preference');
  });

  it.each(['open', 'setup'] as const)('states that refused storage was left unchanged after %s', async step => {
    const api = service();
    api.open.mockResolvedValue({ kind: step === 'open' ? 'refused' : 'not_set_up' });
    api.setUp.mockResolvedValue({ kind: 'refused' });
    const view = parent('settings', api);
    await flush();
    if (step === 'setup') { view.click(setUpLabel); await flush(); }
    expect(view.panel.textContent).toContain('It was left unchanged.');
    expect(buttons(view)).not.toContain(setUpLabel);
    expect(buttons(view)).not.toContain('Add a writing preference');
  });

  it('retires a visit that arrives after the person left during setup', async () => {
    const api = service();
    api.open.mockResolvedValue({ kind: 'not_set_up' });
    const held = deferred<Awaited<ReturnType<WritingPreferenceAdapter['setUp']>>>();
    api.setUp.mockReturnValue(held.promise);
    const view = parent('settings', api);
    await flush();
    view.click(setUpLabel);
    view.click('Back');
    held.resolve({ kind: 'available', visit: 'late-visit', applicantLabel: 'Example applicant', snapshot: empty() });
    await flush();
    expect(api.retire).toHaveBeenCalledWith('late-visit');
    expect(view.panel.textContent).toBe('');
  });

  it('asks native to create storage only after the explicit press, through the command adapter', async () => {
    const wire = writingWire();
    wire.queue('document', 'open_not_set_up', 'document', 'set_up_unavailable', 'document', 'set_up');
    let nextId = 0;
    const view = parent('settings', createWritingPreferenceAdapter(wire.invoke, () => `90000000-0000-4000-8000-${String(++nextId).padStart(12, '0')}`));
    await flush();
    const actions = () => wire.requests.map(request => request.target.action);
    expect(actions()).not.toContain('set_up');
    view.click(setUpLabel);
    await flush();
    view.click(setUpLabel);
    await flush();
    expect(actions().filter(action => action === 'set_up')).toHaveLength(2);
    expect(view.panel.querySelector('[role=status]')!.textContent).toBe('Writing preferences are set up.');
    wire.clean();
  });
});

describe('a save that stopped', () => {
  const label = 'Finish the interrupted save';
  const buttons = (view: ReturnType<typeof parent>) => [...view.panel.querySelectorAll('button')].map(node => node.textContent);

  it.each(['settings', 'letter'] as const)('is finished from %s only when the person asks', async origin => {
    const api = service();
    api.open.mockResolvedValue({ kind: 'interrupted' });
    api.finishSave.mockResolvedValueOnce({ kind: 'unavailable' });
    const view = parent(origin, api);
    await flush();
    expect(view.panel.textContent).toContain('stopped while saving');
    expect(buttons(view)).not.toContain('Set up writing preferences');
    expect(api.finishSave).not.toHaveBeenCalled();
    view.click(label);
    await flush();
    expect(view.panel.querySelector('[role=status]')!.textContent).toBe('The save is still unfinished.');
    view.click(label);
    await flush();
    expect(api.finishSave).toHaveBeenCalledTimes(2);
    expect(api.setUp).not.toHaveBeenCalled();
    expect(view.panel.querySelector('[role=status]')!.textContent).toContain('The interrupted save is finished.');
    expect(buttons(view)).toContain('Add a writing preference');
  });

  it('can finish a change that the store holds as pending, leaving the old visit', async () => {
    const pending: DirectionChange = { operation: 'operation-one', action: 'create', base: null, text: 'Use short sentences', languages: ['it'] };
    const api = service({ ...empty(), pending });
    const view = parent('settings', api);
    await flush();
    api.finishSave.mockResolvedValue({ kind: 'available', visit: 'visit-two', applicantLabel: 'Example applicant', snapshot: empty() });
    view.click('Finish this change');
    await flush();
    expect(api.retire).toHaveBeenCalledWith('visit-one');
    expect(api.finishSave).toHaveBeenCalledOnce();
    expect(api.commit).not.toHaveBeenCalled();
    expect(buttons(view)).toContain('Add a writing preference');
  });

  it('asks native to finish through the command adapter after an explicit press', async () => {
    const wire = writingWire();
    wire.queue('document', 'open_interrupted', 'document', 'finish_save_unavailable', 'document', 'finish_save');
    let nextId = 0;
    const view = parent('settings', createWritingPreferenceAdapter(wire.invoke, () => `91000000-0000-4000-8000-${String(++nextId).padStart(12, '0')}`));
    await flush();
    const actions = () => wire.requests.map(request => request.target.action);
    expect(actions()).not.toContain('finish_save');
    view.click(label);
    await flush();
    view.click(label);
    await flush();
    expect(actions().filter(action => action === 'finish_save')).toHaveLength(2);
    expect(view.panel.querySelector('[role=status]')!.textContent).toContain('The interrupted save is finished.');
    wire.clean();
  });
});

it('keeps the reviewed wording and offers the save again when another operation holds the storage', async () => {
  const wire = writingWire();
  const submitted = literal('commit_create').request.target;
  if (submitted.action !== 'commit') throw new Error('Expected the literal save');
  wire.queue('document', 'open_genesis',
    { name: 'commit_unconfirmed', reply: reply => ({ ...reply, kind: 'busy' }) }, 'commit_create');
  let nextId = 0, operations = 0;
  const adapter = createWritingPreferenceAdapter(wire.invoke, () => `90000000-0000-4000-8000-${String(++nextId).padStart(12, '0')}`);
  const panel = document.body.appendChild(document.createElement('main'));
  const view = mount(panel, { origin: 'letter', adapter, onReturn: vi.fn(), onCareerProfile: vi.fn(),
    makeOperationId: () => { operations++; return submitted.change.operation; } });
  disposers.push(view.dispose);
  const click = (label: string) => [...panel.querySelectorAll('button')].find(node => node.textContent === label)!.click();
  await flush();
  click('Add a writing preference');
  const field = panel.querySelector('textarea')!;
  field.value = submitted.change.text;
  field.dispatchEvent(new Event('input', { bubbles: true }));
  for (const box of panel.querySelectorAll<HTMLInputElement>('input[type=checkbox]')) {
    if ((submitted.change.languages as readonly string[]).includes(box.value)) box.click();
  }
  click('Review direction');
  click('Save direction');
  await flush();
  expect(panel.querySelector('[role=status]')!.textContent).toBe('Kareero is busy with another operation. Nothing was saved. You can try again.');
  expect(panel.querySelector('.writing-preferences-wording')!.textContent).toBe(submitted.change.text);
  expect(panel.textContent).not.toContain('Career profile to review');
  expect(wire.requests.map(request => request.target.action)).not.toContain('retire_visit');
  click('Back to edit');
  expect(panel.querySelector('textarea')!.value).toBe(submitted.change.text);
  click('Review direction');
  click('Save direction');
  await flush();
  expect(operations).toBe(2);
  expect(panel.querySelector('[role=status]')!.textContent).toBe('Save direction: original change confirmed.');
  wire.clean();
});

describe('leaving with wording that was not saved', () => {
  const question = 'Your wording has not been saved.';
  const asked = (view: ReturnType<typeof parent>) =>
    [...view.panel.querySelectorAll('p')].some(line => line.textContent === question && !line.closest('[hidden]'));
  const field = (view: ReturnType<typeof parent>) => view.panel.querySelector('textarea')!;
  function type(view: ReturnType<typeof parent>, value: string) {
    field(view).value = value; field(view).dispatchEvent(new Event('input', { bubbles: true }));
  }
  async function open(origin: 'settings' | 'letter', state = empty()) {
    const api = service(state);
    const view = parent(origin, api);
    await flush();
    return { api, view };
  }

  it.each(['settings', 'letter'] as const)('asks before Back from %s, keeps the text and selection, or discards on request', async origin => {
    const { api, view } = await open(origin);
    view.click('Add a writing preference'); type(view, text);
    field(view).setSelectionRange(2, 6);
    view.click('Back');
    expect(view.leave).not.toHaveBeenCalled();
    expect(asked(view)).toBe(true);
    expect(document.activeElement).toBe(view.button('Keep editing'));
    view.click('Keep editing');
    expect(asked(view)).toBe(false);
    expect(document.activeElement).toBe(field(view));
    expect([field(view).value, field(view).selectionStart, field(view).selectionEnd]).toEqual([text, 2, 6]);
    view.click('Back'); view.click('Discard unsaved wording');
    expect(view.leave).toHaveBeenCalledTimes(1);
    expect(view.panel.textContent).toBe('');
    expect(api.commit).not.toHaveBeenCalled();
  });

  it('asks before Cancel and from the review of the same text', async () => {
    const { view } = await open('settings', snapshot(first));
    view.click('Edit direction'); type(view, changed);
    view.click('Cancel');
    expect(asked(view)).toBe(true);
    view.click('Keep editing');
    view.click('Review direction'); view.click('Back');
    expect(asked(view)).toBe(true);
    expect(view.leave).not.toHaveBeenCalled();
    view.click('Back to edit'); view.click('Cancel'); view.click('Discard unsaved wording');
    expect(view.panel.textContent).toContain('General direction');
    view.click('Back');
    expect(view.leave).toHaveBeenCalledTimes(1);
  });

  it('withdraws the question when the person types again', async () => {
    const { view } = await open('settings');
    view.click('Add a writing preference'); type(view, text);
    view.click('Back');
    type(view, changed);
    expect(asked(view)).toBe(false);
    expect(view.leave).not.toHaveBeenCalled();
  });

  it('leaves at once when an opened direction was not changed', async () => {
    const { view } = await open('settings', snapshot(first));
    view.click('Edit direction'); view.click('Back');
    expect(view.leave).toHaveBeenCalledTimes(1);
  });

  it('asks while a refused change is held only on the page', async () => {
    const { api, view } = await open('settings');
    api.commit.mockImplementationOnce(async (visit, change) => ({ kind: 'conflict', visit, change }));
    view.click('Add a writing preference'); type(view, text);
    view.panel.querySelector('input')!.click();
    view.click('Review direction'); view.click('Save direction');
    await flush();
    view.click('Back');
    expect(asked(view)).toBe(true);
    expect(view.leave).not.toHaveBeenCalled();
  });

  it('leaves a change that storage holds as pending without asking', async () => {
    const { view } = await open('settings', { current: null, previous: [], pending: original });
    view.click('Back');
    expect(view.leave).toHaveBeenCalledTimes(1);
  });
});
