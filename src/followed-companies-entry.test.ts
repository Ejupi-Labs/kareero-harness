// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import { readFileSync } from 'node:fs';

const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const goal: Goal = { id: id(1), title: 'Rail systems', aim: null, createdAt: '2026-10-05T09:00:00.000Z' };
const agent = {
  goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
  plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [],
};
const entryInput = (entry: string) => ({ input: { entry } });

let root: HTMLElement;
let dispose: (() => void) | undefined;

beforeEach(() => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  root = document.createElement('div');
  document.body.append(root);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  root.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function action(name: string) {
  const button = root.querySelector<HTMLButtonElement>(`[data-action="${name}"]`);
  if (!button) throw new Error(`Action is missing: ${name}`);
  return button;
}

function status() {
  return root.querySelector('#followed-companies-status')?.textContent;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

async function openSavedGoal(call: Invoke, officialCompanyChecks?: boolean, officialCompanyWebsites?: boolean, openApplicationInvoke?: Invoke, companyPrioritiesInvoke?: Invoke) {
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    get: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: vi.fn(),
  };
  dispose = mountApp(root, { adapter, retainedInvoke: call, entrance: false, officialCompanyChecks, officialCompanyWebsites, openApplicationInvoke, companyPrioritiesInvoke }).dispose;
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-recent"]')).toBeTruthy());
  action('open-recent').click();
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-agent"]')).toBeTruthy());
}

it('names the opening and ready goal regions without moving the followed-companies action', async () => {
  const opening = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return opening.promise;
    return nativeCompanyRoute(command);
  });
  const mounting = openSavedGoal(call);
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(1));
  const pending = root.querySelector('section.detail[aria-busy="true"]');
  expect(pending?.querySelector('h1')?.textContent).toBe('Opening goal');
  expect(pending?.getAttribute('aria-labelledby')).toBe(pending?.querySelector('h1')?.id);
  expect(root.querySelector('[data-action="open-followed-companies"]')).toBeNull();

  opening.resolve({ goal, entry: id(2) });
  await mounting;
  const region = root.querySelector('section.goal-workspace[aria-labelledby]');
  const heading = region?.querySelector('header div h1');
  expect(heading?.textContent).toBe(goal.title);
  expect(region?.getAttribute('aria-labelledby')).toBe(heading?.id);
  expect(region?.getAttribute('aria-busy')).not.toBe('true');
  expect(region?.contains(action('open-followed-companies'))).toBe(true);
  expect(region?.querySelector('header')?.contains(action('open-followed-companies'))).toBe(false);
});

it('opens and returns to a fresh Direct parent without a second saved-goal open', async () => {
  const child = deferred<string>();
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') {
      return (args?.input as { entry: string }).entry === id(2) ? child.promise : id(5);
    }
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });

  await openSavedGoal(call);
  action('open-followed-companies').click();
  expect(document.activeElement?.id).not.toBe('followed-companies-heading');
  expect(root.querySelector('main')?.textContent).toContain(goal.title);
  expect(status()).toBe('Opening followed companies…');

  const back = action('back-from-followed-companies');
  back.focus();
  child.resolve(id(3));
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(document.activeElement).toBe(back);
  expect(root.querySelector('main')?.textContent).not.toContain('No followed companies');
  // Nothing can be established, so nothing is offered or claimed.
  expect(root.querySelector('[data-followed-companies-workspace]')?.textContent).toBe('');

  back.click();
  expect(document.activeElement).toBe(action('open-followed-companies'));
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(call.mock.calls).toEqual([
    ['open_saved_goal_entry', { input: { id: goal.id } }],
    ['enter_followed_companies', entryInput(id(2))],
    ['read_followed_companies_shelf', entryInput(id(3))],
    ['return_from_followed_companies', entryInput(id(3))],
    ['enter_followed_companies', entryInput(id(4))],
    ['read_followed_companies_shelf', entryInput(id(5))],
  ]);
});

it('holds ordinary access after native denial and preserves its prior parent for another deliberate entry', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') throw new Error('Unavailable');
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });

  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(root.querySelector('main')?.textContent).not.toContain('Follow a company');

  action('back-from-followed-companies').click();
  expect(document.activeElement).toBe(action('open-followed-companies'));
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(call.mock.calls).toEqual([
    ['open_saved_goal_entry', { input: { id: goal.id } }],
    ['enter_followed_companies', entryInput(id(2))],
    ['enter_followed_companies', entryInput(id(2))],
  ]);
});

it('leaves the feature held when the ordinary saved goal opens without a native handle', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: null };
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);

  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  action('back-from-followed-companies').click();
  expect(document.activeElement).toBe(action('open-followed-companies'));
  expect(call.mock.calls).toEqual([['open_saved_goal_entry', { input: { id: goal.id } }]]);
});

it('retires a late abandoned child while a newer Direct child stays usable', async () => {
  const abandoned = deferred<string>();
  let goalOpens = 0;
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'open_saved_goal_entry') return { goal, entry: ++goalOpens === 1 ? id(2) : id(4) };
    if (command === 'enter_followed_companies') {
      return (args?.input as { entry: string }).entry === id(2) ? abandoned.promise : id(5);
    }
    if (command === 'leave_saved_goal_entry') return null;
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    if (command === 'return_from_followed_companies') return id(6);
    throw new Error(`Unexpected navigation command: ${command}`);
  });

  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('enter_followed_companies', entryInput(id(2))));
  action('today').click();
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-recent"]')).toBeTruthy());
  action('open-recent').click();
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-followed-companies"]')).toBeTruthy());
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const back = action('back-from-followed-companies');
  back.focus();

  abandoned.resolve(id(3));
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', entryInput(id(3))));
  expect(call).not.toHaveBeenCalledWith('leave_saved_goal_entry', entryInput(id(5)));
  expect(status()).toBe('Saved company records are unavailable.');
  expect(document.activeElement).toBe(back);
  back.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('return_from_followed_companies', entryInput(id(5))));
});

it('offers the company entry only after the person returns from Agent to a fresh Direct goal', async () => {
  let goalOpens = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: ++goalOpens === 1 ? id(2) : id(4) };
    if (command === 'enter_person_agent') return { entry: id(3), session: agent };
    if (command === 'leave_saved_goal_entry') return null;
    if (command === 'enter_followed_companies') return id(5);
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    throw new Error(`Unexpected navigation command: ${command}`);
  });

  await openSavedGoal(call);
  action('open-agent').click();
  const backToGoal = await vi.waitFor(() => {
    const back = [...root.querySelectorAll('button')].find(button => button.textContent === 'Back to goal');
    if (!back) throw new Error('Waiting for Agent Back to goal');
    return back;
  });
  expect(root.querySelector('[data-action="open-followed-companies"]')).toBeNull();
  expect(call.mock.calls.some(([command]) => command === 'enter_followed_companies')).toBe(false);

  backToGoal.click();
  await vi.waitFor(() => expect(document.activeElement).toBe(action('open-agent')));
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(call).toHaveBeenCalledWith('enter_followed_companies', entryInput(id(4)));
  expect(call).not.toHaveBeenCalledWith('enter_followed_companies', entryInput(id(3)));
});

it('returns from a pending feature through the original transition and preserves the later goal focus', async () => {
  const opening = deferred<string>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return opening.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('enter_followed_companies', entryInput(id(2))));

  action('back-from-followed-companies').click();
  const later = action('open-agent');
  later.focus();
  opening.resolve(id(3));
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('return_from_followed_companies', entryInput(id(3))));
  expect(call.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(1);
  expect(status()).toBeUndefined();
  expect(document.activeElement).toBe(later);
});

it('withdraws the company child on Settings and returns to a freshly opened saved goal', async () => {
  let goalOpens = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: ++goalOpens === 1 ? id(2) : id(4) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));

  action('settings').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', entryInput(id(3))));
  action('back-settings').click();
  await vi.waitFor(() => expect(document.activeElement).toBe(action('open-followed-companies')));
  expect(status()).toBeUndefined();
  expect(call.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(2);
  expect(call.mock.calls.some(([command]) => command === 'return_from_followed_companies')).toBe(false);
});


it('runs a real passive shelf request and discards a late response after Back', async () => {
  const pending = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return pending.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  expect(status()).toBe('Opening followed companies…');
  action('back-from-followed-companies').click();
  const later = action('open-agent');
  later.focus();
  pending.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('return_from_followed_companies', entryInput(id(3))));
  expect(status()).toBeUndefined();
  expect(document.activeElement).toBe(later);
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
});

it('arrives once with the exact current goal and settled answer in the heading description', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const arrivals: string[] = [];
  root.addEventListener('focusin', event => {
    const heading = event.target as HTMLElement;
    if (heading.id !== 'followed-companies-heading') return;
    const description = (heading.getAttribute('aria-describedby') ?? '').split(/\s+/)
      .map(identifier => document.getElementById(identifier)?.textContent).filter(Boolean).join(' ');
    arrivals.push(description);
  });
  action('open-followed-companies').focus();
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(arrivals).toEqual(['Rail systems Saved company records are unavailable.']);
  expect(document.activeElement?.id).toBe('followed-companies-heading');
  const result = root.querySelector('#followed-companies-answer')!;
  expect(result.getAttribute('role')).not.toBe('status');
  expect(result.getAttribute('aria-live')).not.toBe('polite');
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
});

it('prepares the settled result while Return is held and focuses once on release', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return { status: 'unavailable' };
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const focus = vi.fn();
  root.addEventListener('focusin', focus);
  const opener = action('open-followed-companies');
  opener.focus();
  focus.mockClear();
  opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  opener.click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(focus).not.toHaveBeenCalled();
  const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
  document.body.dispatchEvent(repeat);
  expect(repeat.defaultPrevented).toBe(true);
  document.body.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(document.activeElement?.id).toBe('followed-companies-heading'));
  expect(focus).toHaveBeenCalledTimes(1);
  expect(document.activeElement?.getAttribute('aria-describedby')).toBe('followed-companies-goal followed-companies-status');
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
});

it.each(['Tab to Back', 'selection', 'wheel', 'blur', 'hidden'] as const)('leaves a later %s in place while the ordinary answer settles', async movement => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  action('open-followed-companies').focus();
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  const heading = root.querySelector('#followed-companies-heading');
  const back = action('back-from-followed-companies');
  const selectedGoal = root.querySelector('#followed-companies-goal')!;
  expect(status()).toBe('Opening followed companies…');
  expect(back.disabled).toBe(false);
  const originalFocus = document.activeElement;
  let restoreHidden: (() => void) | undefined;
  if (movement === 'Tab to Back') {
    const tab = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    document.body.dispatchEvent(tab);
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(back);
  } else if (movement === 'selection') {
    document.getSelection()!.selectAllChildren(selectedGoal);
    document.dispatchEvent(new Event('selectionchange'));
  } else if (movement === 'wheel') window.dispatchEvent(new WheelEvent('wheel'));
  else if (movement === 'blur') window.dispatchEvent(new Event('blur'));
  else {
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    restoreHidden = () => hidden.mockRestore();
    document.dispatchEvent(new Event('visibilitychange'));
  }
  try {
    response.resolve({ status: 'ready', rows: [{ title: 'Unapproved synthetic company' }] });
    await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
    expect(document.activeElement).toBe(movement === 'Tab to Back' ? back : originalFocus);
    expect(heading?.getAttribute('aria-describedby')).toBeNull();
    expect(root.querySelector('#followed-companies-answer')?.getAttribute('role')).toBe('status');
    expect(root.querySelector('#followed-companies-answer')?.getAttribute('aria-live')).toBe('polite');
    expect(root.querySelector('main')?.textContent).not.toContain('Unapproved synthetic company');
    if (movement === 'selection') expect(document.getSelection()?.toString()).toBe(goal.title);
    expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
  } finally { restoreHidden?.(); document.getSelection()?.removeAllRanges(); }
});

it.each(['inactive', 'blur repeat', 'alternate repeat', 'uninterrupted repeat', 'malformed', 'pending selection', 'spanning selection'] as const)('protects the company answer from %s', async mode => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies');
  opener.focus();
  const active = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const key = (target: EventTarget, name: string, code: string, repeat = false, type = 'keydown') =>
    target.dispatchEvent(new KeyboardEvent(type, { key: name, code, repeat, bubbles: true, cancelable: true }));
  try {
    if (mode.includes('repeat')) key(opener, 'Enter', 'Enter');
    opener.click();
    await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
    if (mode === 'inactive') active.mockReturnValue(false);
    let previousSelection: string | undefined;
    if (mode.includes('selection')) {
      const selection = document.getSelection()!;
      if (mode === 'pending selection') selection.selectAllChildren(root.querySelector('#followed-companies-status')!);
      else selection.setBaseAndExtent(root.querySelector('#followed-companies-goal')!.firstChild!, 0,
        action('back-from-followed-companies').firstChild!, 'Back to goal'.length);
      previousSelection = selection.toString();
      document.dispatchEvent(new Event('selectionchange'));
    }
    if (mode.includes('repeat')) {
      key(document.body, 'Tab', 'Tab');
      const back = action('back-from-followed-companies');
      expect(document.activeElement).toBe(back);
      if (mode === 'blur repeat') {
        active.mockReturnValue(false);
        window.dispatchEvent(new Event('blur'));
        active.mockReturnValue(true);
        window.dispatchEvent(new Event('focus'));
      }
      expect(key(back, 'Enter', mode === 'alternate repeat' ? 'NumpadEnter' : 'Enter', true)).toBe(false);
      key(back, 'Enter', mode === 'alternate repeat' ? 'NumpadEnter' : 'Enter', false, 'keyup');
      key(back, 'Enter', 'Enter', false, 'keyup');
      expect(key(back, 'Enter', 'Enter')).toBe(true);
    }
    response.resolve(mode === 'malformed' ? { status: 'unavailable', companies: [{ name: 'Unexpected company' }] } : { status: 'unavailable' });
    await vi.waitFor(() => expect(status()).not.toContain('Opening'));
    if (mode === 'inactive') expect(document.activeElement?.id).not.toBe('followed-companies-heading');
    if (mode.includes('selection')) {
      expect(document.getSelection()?.toString()).toBe(previousSelection);
      const previous = root.querySelector('.followed-companies-previous-status');
      expect(previous?.getAttribute('aria-hidden')).toBe('true');
      expect(status()).toBe('Saved company records are unavailable.');
      const current = root.querySelector('#followed-companies-status');
      const live = root.querySelector('.followed-companies [aria-live="polite"]') ?? root.querySelector('[aria-live="polite"]#followed-companies-status');
      expect(live?.textContent).toContain('Saved company records are unavailable.');
      document.getSelection()?.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      expect(previous?.isConnected).toBe(false);
      expect(root.querySelector('#followed-companies-status')).toBe(current);
      expect(current?.parentElement?.id).toBe('followed-companies-answer');
      expect(status()).toBe('Saved company records are unavailable.');
    }
    if (mode === 'malformed') expect(status()).toBe('Followed companies are unavailable for this goal.');
    expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
  } finally { active.mockRestore(); document.getSelection()?.removeAllRanges(); }
});

it.each(['immediate', 'delayed'] as const)('keeps the original focused opener connected until the %s heading transfer', async timing => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return timing === 'delayed' ? response.promise : { status: 'unavailable' };
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies');
  const ancestry = [opener.parentElement!, opener.parentElement!.parentElement!];
  opener.focus();
  const transfers: Array<{ connected: boolean; active: Element | null; ancestry: boolean; heading: HTMLElement }> = [];
  const focus = HTMLElement.prototype.focus;
  const watch = vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement, options) {
    if (this.id === 'followed-companies-heading') transfers.push({ connected: opener.isConnected, active: document.activeElement,
      ancestry: ancestry.every(node => node.isConnected && node.contains(opener)), heading: this });
    focus.call(this, options);
  });
  try {
    opener.click();
    const heading = root.querySelector('#followed-companies-heading');
    const back = action('back-from-followed-companies');
    expect(opener.isConnected).toBe(true);
    expect(document.activeElement).toBe(opener);
    expect(opener.getAttribute('aria-disabled')).toBe('true');
    expect(opener.tabIndex).toBe(-1);
    expect(opener.hasAttribute('data-action')).toBe(false);
    expect(opener.hasAttribute('data-focus')).toBe(false);
    expect(root.querySelector('[data-action="verified-openings"]')).toBeNull();
    expect(Array.from(root.querySelectorAll('button'), button => button.textContent)).toEqual(['Today', 'Settings', 'Followed companies', 'Back to goal']);
    opener.click();
    if (timing === 'delayed') response.resolve({ status: 'unavailable' });
    await vi.waitFor(() => expect(document.activeElement).toBe(heading));
    expect(transfers).toEqual([{ connected: true, active: opener, ancestry: true, heading }]);
    expect(opener.isConnected).toBe(false);
    expect(ancestry.every(node => !node.isConnected)).toBe(true);
    expect(action('back-from-followed-companies')).toBe(back);
    expect(Array.from(root.querySelectorAll('button'), button => button.textContent)).toEqual(['Today', 'Settings', 'Back to goal']);
    expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
    back.click();
    expect(document.activeElement).toBe(action('open-followed-companies'));
    expect(document.activeElement).not.toBe(opener);
  } finally { watch.mockRestore(); }
});

it.each(['release', 'Tab', 'reverse Tab', 'selected departure', 'blur without departure', 'pointer without focus'] as const)('handles the transient company control during %s', async mode => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies');
  if (mode !== 'pointer without focus') opener.focus();
  const key = (name: string, type = 'keydown') => opener.dispatchEvent(new KeyboardEvent(type, { key: name, code: name, bubbles: true, cancelable: true }));
  if (mode === 'release') key('Enter');
  opener.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  const heading = root.querySelector('#followed-companies-heading');
  const back = action('back-from-followed-companies');
  expect(opener.isConnected).toBe(mode !== 'pointer without focus');
  if (mode === 'Tab') {
    expect(key('Tab')).toBe(false);
    expect(document.activeElement).toBe(back);
    expect(opener.isConnected).toBe(false);
  }
  if (mode === 'reverse Tab') {
    expect(opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }))).toBe(true);
    action('settings').focus();
    expect(opener.isConnected).toBe(false);
    expect(document.activeElement).toBe(action('settings'));
  }
  let restoreFocusObservation: (() => void) | undefined;
  if (mode === 'selected departure') {
    const selection = document.getSelection()!;
    const text = opener.firstChild!;
    selection.setBaseAndExtent(text, 0, text, 'Followed companies'.length);
    expect(selection.toString()).toBe('Followed companies');
    document.dispatchEvent(new Event('selectionchange'));
    // Model a focus event whose platform keeps the existing selection.
    // jsdom's native button focus changes the selected text itself.
    const active = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(back);
    restoreFocusObservation = () => active.mockRestore();
    back.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    expect(opener.isConnected).toBe(true);
    expect(selection.toString()).toBe('Followed companies');
  }
  if (mode === 'blur without departure') {
    window.dispatchEvent(new Event('blur'));
    expect(opener.isConnected).toBe(true);
    expect(document.activeElement).toBe(opener);
  }
  response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  if (mode === 'release') {
    expect(document.activeElement).toBe(opener);
    expect(opener.isConnected).toBe(true);
    key('Enter', 'keyup');
    await vi.waitFor(() => expect(document.activeElement).toBe(heading));
    expect(opener.isConnected).toBe(false);
  } else if (mode === 'blur without departure') {
    expect(document.activeElement).toBe(opener);
    expect(opener.isConnected).toBe(true);
    opener.blur(); await Promise.resolve();
    expect(opener.isConnected).toBe(false);
  } else if (mode === 'selected departure') {
    expect(document.getSelection()?.toString()).toBe('Followed companies');
    expect(opener.isConnected).toBe(true);
    document.getSelection()?.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(opener.isConnected).toBe(false);
    expect(document.activeElement).toBe(back);
    restoreFocusObservation?.();
  }
  expect(action('back-from-followed-companies')).toBe(back);
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
});

function companyPointer(target: EventTarget, type: string, buttons: number, pointerId = 7) {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, buttons });
  Object.defineProperties(event, { pointerId: { value: pointerId }, isPrimary: { value: true } });
  target.dispatchEvent(event);
}

it.each(['Back focus', 'collapsed first selection point'] as const)('keeps company press geometry through native release after %s', async mode => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies');
  opener.focus(); opener.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  const back = action('back-from-followed-companies');
  const goalText = root.querySelector('#followed-companies-goal')!;
  const geometry = vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10,
    (opener.isConnected ? 100 : 20) + (status() === 'Opening followed companies…' ? 100 : 150), 140, 50));
  const top = back.getBoundingClientRect().top;
  const target = mode === 'Back focus' ? back : goalText;
  try {
    companyPointer(target, 'pointerdown', 1);
    if (mode === 'Back focus') back.focus();
    else {
      opener.blur(); await Promise.resolve();
      const selection = document.getSelection()!;
      selection.collapse(goalText.firstChild!, 0);
      document.dispatchEvent(new Event('selectionchange'));
    }
    expect(opener.isConnected).toBe(true);
    expect(back.getBoundingClientRect().top).toBe(top);
    response.resolve({ status: 'unavailable' });
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(back.getBoundingClientRect().top).toBe(top);
    if (mode !== 'Back focus') {
      document.getSelection()!.setBaseAndExtent(goalText.firstChild!, 0, goalText.firstChild!, 4);
      document.dispatchEvent(new Event('selectionchange'));
      expect(document.getSelection()?.toString()).toBe('Rail');
    }
    companyPointer(target, 'pointerup', 0);
    expect(back.getBoundingClientRect().top).toBe(top);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
    if (mode === 'Back focus') {
      back.click(); await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
      expect(document.activeElement).toBe(action('open-followed-companies'));
    } else {
      target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
      await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
      expect(document.getSelection()?.toString()).toBe('Rail');
      expect(opener.isConnected).toBe(false);
    }
  } finally { geometry.mockRestore(); document.getSelection()?.removeAllRanges(); }
});

it.each(['release outside', 'cancel', 'lost capture', 'missing release', 'wheel after missing release', 'blur', 'keyboard', 'next pointer'] as const)('settles a delayed company result after %s without activating Back', async mode => {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies'); opener.focus(); opener.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  const back = action('back-from-followed-companies');
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const bounds = vi.spyOn(back, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, window.innerHeight - 20, 200, 30));
  try {
    companyPointer(back, 'pointerdown', 1);
    back.focus(); await Promise.resolve();
    expect(scroll).not.toHaveBeenCalled();
    response.resolve({ status: 'unavailable' });
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(opener.isConnected).toBe(true);
    if (mode === 'release outside') {
      companyPointer(document.body, 'pointerup', 0);
      expect(opener.isConnected).toBe(true);
      frames.splice(0).forEach(frame => frame(1));
    } else if (mode === 'cancel') companyPointer(back, 'pointercancel', 0);
    else if (mode === 'lost capture') companyPointer(back, 'lostpointercapture', 0);
    else if (mode === 'missing release') companyPointer(back, 'pointermove', 0);
    else if (mode === 'wheel after missing release') window.dispatchEvent(new WheelEvent('wheel', { buttons: 0 }));
    else if (mode === 'blur') window.dispatchEvent(new Event('blur'));
    else if (mode === 'keyboard') back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    else {
      companyPointer(back, 'pointerup', 0);
      companyPointer(back, 'pointerout', 0);
      expect(opener.isConnected).toBe(true);
      companyPointer(back, 'pointerdown', 1, 8);
      companyPointer(back, 'pointercancel', 0, 8);
    }
    await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
    expect(opener.isConnected).toBe(false);
    expect(document.activeElement).toBe(back);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
    expect(root.querySelector('#followed-companies-answer')?.getAttribute('aria-live')).toBe('polite');
    back.click();
    expect(document.activeElement).toBe(action('open-followed-companies'));
    await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
  } finally { schedule.mockRestore(); cancel.mockRestore(); scroll.mockRestore(); bounds.mockRestore(); }
});

async function openPendingCompanyPress() {
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') return id(3);
    if (command === 'read_followed_companies_shelf') return response.promise;
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies'); opener.focus(); opener.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  return { opener, back: action('back-from-followed-companies'), response, call };
}

it.each(['during press', 'after outside release'] as const)('uses the workspace outline on actual company Back focus when the answer settles %s', async timing => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const stylesheet = document.createElement('style');
  stylesheet.textContent = readFileSync('src/styles.css', 'utf8');
  document.head.append(stylesheet);
  try {
    const selector = '.followed-companies button[data-action="back-from-followed-companies"]:focus';
    const rules = Array.from(stylesheet.sheet!.cssRules);
    const focusRule = rules.find((rule): rule is CSSStyleRule =>
      rule.type === CSSRule.STYLE_RULE && (rule as CSSStyleRule).selectorText === selector);
    const forcedColors = rules.filter((rule): rule is CSSMediaRule => rule.type === CSSRule.MEDIA_RULE)
      .filter(rule => rule.media.mediaText === '(forced-colors: active)')
      .flatMap(rule => Array.from(rule.cssRules));
    const forcedFocusRule = forcedColors.find((rule): rule is CSSStyleRule =>
      rule.type === CSSRule.STYLE_RULE && (rule as CSSStyleRule).selectorText === selector);

    companyPointer(back, 'pointerover', 0);
    expect(document.activeElement).toBe(opener);
    expect(back.matches(selector)).toBe(false);

    companyPointer(back, 'pointerdown', 1);
    back.focus();
    expect(document.activeElement).toBe(back);
    expect(back.matches(selector)).toBe(true);
    // jsdom does not model native pointer focus-visible heuristics or paint. Require
    // the production focus rule that matches the actual button regardless of modality.
    expect(focusRule?.style.getPropertyValue('outline')).toBe('3px solid var(--focus)');
    expect(focusRule?.style.getPropertyValue('outline-offset')).toBe('3px');
    expect(forcedFocusRule?.style.getPropertyValue('outline-color').toLowerCase()).toBe('highlight');

    if (timing === 'during press') {
      response.resolve({ status: 'unavailable' });
      for (let turn = 0; turn < 20; turn++) await Promise.resolve();
      expect(document.activeElement).toBe(back);
      expect(back.matches(selector)).toBe(true);
    }
    companyPointer(document.body, 'pointerup', 0);
    companyPointer(document.body, 'click', 0);
    if (timing === 'after outside release') response.resolve({ status: 'unavailable' });
    await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
    expect(document.activeElement).toBe(back);
    expect(action('back-from-followed-companies')).toBe(back);
    expect(back.matches(selector)).toBe(true);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);

    action('settings').focus();
    expect(back.matches(selector)).toBe(false);
    expect(action('settings').matches(selector)).toBe(false);
    back.focus();
    expect(back.matches(selector)).toBe(true);
    back.click();
    await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
    expect(document.activeElement).toBe(action('open-followed-companies'));
    expect(action('open-followed-companies').matches(selector)).toBe(false);
  } finally { stylesheet.remove(); }
});

it.each(['before release', 'after release', 'delayed click'] as const)('publishes the company answer after a same-target release %s without losing Back', async timing => {
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains('followed-companies-status')) return new DOMRect(10, 100, 200, this.textContent === 'Opening followed companies…' ? 100 : 150);
    if (this.classList.contains('goal-workspace')) return new DOMRect(10, 0, 200, 80);
    return new DOMRect();
  });
  const { opener, back, response, call } = await openPendingCompanyPress();
  const wrapper = opener.closest('.followed-companies-opening')!;
  const statusNode = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const geometry = vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10,
    (wrapper.isConnected ? 100 : 20) + Math.max(statusNode.textContent === 'Opening followed companies…' ? 100 : 150,
      Number.parseFloat(statusNode.style.minHeight) || 0), 140, 50));
  const top = back.getBoundingClientRect().top;
  companyPointer(back, 'pointerdown', 1); back.focus();
  if (timing !== 'after release') response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  companyPointer(back, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  if (timing === 'after release') response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  frames.splice(0).forEach(frame => frame(2));
  expect(status()).toBe('Saved company records are unavailable.');
  expect(document.activeElement).toBe(back);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  if (timing === 'delayed click') {
    expect(opener.isConnected).toBe(false);
    expect(wrapper.isConnected).toBe(true);
    expect(wrapper.getAttribute('aria-hidden')).toBe('true');
    expect(back.getBoundingClientRect().top).toBe(top);
    companyPointer(back, 'click', 0);
    await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
  } else {
    expect(wrapper.isConnected).toBe(true);
    expect(back.getBoundingClientRect().top).toBe(top);
    if (timing === 'before release') {
      companyPointer(back, 'pointerdown', 1, 8);
      companyPointer(back, 'pointercancel', 0, 8);
    } else back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    expect(wrapper.isConnected).toBe(false);
    expect(statusNode.style.minHeight).toBe('');
    expect(document.activeElement).toBe(back);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  }
  geometry.mockRestore();
});

it.each(['cancel', 'click', 'outside cancel', 'outside click'] as const)('does not release primary company press A on unrelated primary B %s', async event => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const other = event.startsWith('outside') ? document.body : root.querySelector('#followed-companies-goal')!;
  companyPointer(back, 'pointerdown', 1, 7); back.focus();
  companyPointer(other, 'pointerdown', 1, 8);
  response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  companyPointer(other, event.endsWith('cancel') ? 'pointercancel' : 'click', 0, 8);
  back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift', bubbles: true }));
  expect(opener.isConnected).toBe(true);
  expect(status()).toBe('Opening followed companies…');
  companyPointer(back, 'pointerup', 0, 7);
  companyPointer(back, 'click', 0, 7);
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
});

it.each([0, 100])('keeps the selected company goal at scroll %s until selection clears', async scrollTop => {
  const { opener, response } = await openPendingCompanyPress();
  const selectedGoal = root.querySelector('#followed-companies-goal')!;
  const wrapper = opener.closest('.followed-companies-opening')!;
  vi.spyOn(wrapper, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 200, 80));
  const footprint = () => wrapper.isConnected ? (opener.isConnected ? 80 : Number.parseFloat((wrapper as HTMLElement).style.height)) + 20 : 0;
  vi.spyOn(selectedGoal, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, 160 + footprint() - scrollTop, 200, 30));
  vi.spyOn(window, 'scrollY', 'get').mockReturnValue(scrollTop);
  const top = selectedGoal.getBoundingClientRect().top;
  companyPointer(selectedGoal, 'pointerdown', 1); opener.blur(); await Promise.resolve();
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(selectedGoal.firstChild!, 0, selectedGoal.firstChild!, 4);
  document.dispatchEvent(new Event('selectionchange'));
  response.resolve({ status: 'unavailable' });
  companyPointer(selectedGoal, 'pointerup', 0); companyPointer(selectedGoal, 'click', 0);
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(selection.toString()).toBe('Rail');
  expect(selection.anchorNode).toBe(selectedGoal.firstChild);
  expect(selection.focusOffset).toBe(4);
  expect(selectedGoal.getBoundingClientRect().top).toBe(top);
  expect(opener.isConnected).toBe(false);
  expect(wrapper.isConnected).toBe(true);
  expect((wrapper as HTMLElement).style.height).toBe('80px');
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(wrapper.isConnected).toBe(false);
});

it('reserves the natural terminal status while pending and removes only its footprint on an owned result', async () => {
  let width = 300;
  let tallest = 96;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (!this.classList.contains('followed-companies-status')) return new DOMRect();
    if (!this.id) {
      expect(this.inert).toBe(true);
      expect(this.getAttribute('aria-hidden')).toBe('true');
      expect(this.hasAttribute('aria-live')).toBe(false);
      expect(this.closest('[role="status"]')).toBeNull();
      expect(this.style.width).toBe(`${width}px`);
    }
    return new DOMRect(10, 100, width, this.textContent === 'Opening followed companies…' ? 32 : tallest);
  });
  const { response, back } = await openPendingCompanyPress();
  const statusNode = root.querySelector<HTMLElement>('#followed-companies-status')!;
  expect(statusNode.style.minHeight).toBe('96px');
  expect(root.querySelectorAll('.followed-companies-status')).toHaveLength(1);
  width = 170; tallest = 144;
  window.dispatchEvent(new Event('resize'));
  expect(statusNode.style.minHeight).toBe('144px');
  response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(document.activeElement?.id).toBe('followed-companies-heading'));
  expect(statusNode.style.minHeight).toBe('');
  expect(root.querySelectorAll('.followed-companies-status')).toHaveLength(1);
  expect(action('back-from-followed-companies')).toBe(back);
});

it('keeps the previous selected status and Back geometry when a released Back click is delayed', async () => {
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  const { opener, back, response, call } = await openPendingCompanyPress();
  const original = root.querySelector('#followed-companies-status')!;
  const shelf = root.querySelector('.followed-companies')!;
  const selection = document.getSelection()!;
  selection.selectAllChildren(original);
  document.dispatchEvent(new Event('selectionchange'));
  companyPointer(back, 'pointerdown', 1);
  // Model native focus retaining the existing selected text, as a platform can.
  const active = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(back);
  back.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
  response.resolve({ status: 'unavailable' });
  companyPointer(back, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(selection.toString()).toBe('Opening followed companies…');
  expect(root.querySelector('#followed-companies-status')?.previousElementSibling).toBe(shelf);
  expect(opener.isConnected).toBe(false);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  active.mockRestore();
  companyPointer(back, 'click', 0);
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
  document.getSelection()?.removeAllRanges();
});

it.each([
  ['forward', 'during press'], ['reverse', 'during press'],
  ['forward', 'after release'], ['reverse', 'after release'],
] as const)('preserves selected status and Back coordinates at zero scroll for %s range settling %s', async (direction, timing) => {
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  vi.spyOn(window, 'scrollY', 'get').mockReturnValue(0);
  const { opener, back, response } = await openPendingCompanyPress();
  const original = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const shelf = root.querySelector('.followed-companies')!;
  const moved = () => {
    const current = root.querySelector('#followed-companies-status');
    return current !== original && current?.parentElement === original.parentElement && current.nextElementSibling === original ? 50 : 0;
  };
  vi.spyOn(original, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10, 160 + moved(), 200, 30));
  vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10, 240 + moved(), 140, 50));
  const statusTop = original.getBoundingClientRect().top;
  const backTop = back.getBoundingClientRect().top;
  companyPointer(original, 'pointerdown', 1);
  opener.blur(); await Promise.resolve();
  const selection = document.getSelection()!;
  const statusText = original.firstChild!;
  const backText = back.firstChild!;
  if (direction === 'forward') selection.setBaseAndExtent(statusText, 8, backText, 4);
  else selection.setBaseAndExtent(backText, 4, statusText, 8);
  const text = selection.toString();
  expect(text).toContain('followed companies');
  expect(text).toContain('Back');
  document.dispatchEvent(new Event('selectionchange'));
  if (timing === 'during press') response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  companyPointer(back, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  if (timing === 'after release') response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const current = root.querySelector('#followed-companies-status')!;
  expect(original.getBoundingClientRect().top).toBe(statusTop);
  expect(back.getBoundingClientRect().top).toBe(backTop);
  expect(selection.toString()).toBe(text);
  expect(selection.anchorNode).toBe(direction === 'forward' ? statusText : backText);
  expect(selection.focusNode).toBe(direction === 'forward' ? backText : statusText);
  expect(selection.anchorOffset).toBe(direction === 'forward' ? 8 : 4);
  expect(selection.focusOffset).toBe(direction === 'forward' ? 4 : 8);
  expect(current.previousElementSibling).toBe(shelf);
  expect(root.querySelectorAll('main [aria-live="polite"]')).toHaveLength(1);
  expect(current.getAttribute('aria-live')).toBe('polite');
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(original.isConnected).toBe(false);
  expect(root.querySelector('#followed-companies-status')).toBe(current);
  expect(current.parentElement?.id).toBe('followed-companies-answer');
  expect(root.querySelectorAll('main [aria-live="polite"]')).toHaveLength(0);
});

it('keeps a company answer outside a range extending past the shelf into the app footer', async () => {
  const { opener, back, response } = await openPendingCompanyPress();
  const previous = root.querySelector('#followed-companies-status')!;
  const footer = root.querySelector('.app-footer summary')!;
  const shell = root.querySelector('.app-shell')!;
  const selection = document.getSelection()!;
  opener.blur(); await Promise.resolve();
  selection.setBaseAndExtent(previous.firstChild!, 8, footer.firstChild!, 5);
  const text = selection.toString();
  document.dispatchEvent(new Event('selectionchange'));
  response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const current = root.querySelector('#followed-companies-status')!;
  expect(selection.toString()).toBe(text);
  expect(selection.anchorNode).toBe(previous.firstChild);
  expect(selection.focusNode).toBe(footer.firstChild);
  expect(current.previousElementSibling).toBe(shell);
  expect(current.getAttribute('aria-live')).toBe('polite');
  expect(root.querySelector('#followed-companies-answer')?.getAttribute('aria-live')).toBe('off');
  expect(action('back-from-followed-companies')).toBe(back);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(current.parentElement?.id).toBe('followed-companies-answer');
  expect(previous.isConnected).toBe(false);
});

it.each([
  ['reply before outside click', true, 'click', true],
  ['reply after outside click', false, 'click', true],
  ['outside release without a click', true, 'frame', true],
  ['legacy mouse click on outside release target', true, 'legacy', true],
  ['legacy mouse click on common ancestor', true, 'legacy ancestor', true],
  ['legacy mouse click with unrelated target', true, 'legacy unrelated', false],
  ['legacy mouse click without physical detail', true, 'legacy no detail', false],
  ['legacy secondary mouse click', true, 'legacy secondary', false],
  ['identified click from another pointer', true, 'other pointer click', false],
  ['already fitting', true, 'fitting', false],
  ['oversized group', true, 'oversized', false],
  ['wheel before scroll notification', true, 'wheel', false],
  ['earlier deliberate scroll', true, 'scroll', false],
  ['movement after release', true, 'move', false],
  ['cancelled press', true, 'cancel', false],
  ['lost window', true, 'blur', false],
] as const)('settles a compact company Back group: %s', async (_label, early, mode, shouldReveal) => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const marker = opener.closest('.followed-companies-opening')!;
  const statusNode = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(480);
  vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(600);
  vi.stubGlobal('visualViewport', undefined);
  vi.spyOn(document.documentElement, 'clientHeight', 'get').mockReturnValue(480);
  let desiredScroll = 693;
  const maxScroll = () => marker.isConnected ? 693 : 565;
  const scrollY = () => Math.min(desiredScroll, maxScroll());
  vi.spyOn(document.documentElement, 'scrollHeight', 'get').mockImplementation(() => maxScroll() + 480);
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(scrollY);
  vi.spyOn(window, 'scrollX', 'get').mockReturnValue(17);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options: ScrollToOptions | number, y?: number) => {
    desiredScroll = typeof options === 'number' ? y! : options.top ?? scrollY();
  });
  const statusTop = () => 713.7 - scrollY() - (marker.isConnected ? 0 : mode === 'fitting' ? 120 : 176);
  const statusHeight = mode === 'oversized' && !marker.isConnected ? 460 : 96;
  vi.spyOn(statusNode, 'getBoundingClientRect').mockImplementation(() =>
    new DOMRect(38.4, statusTop(), 523.2, mode === 'oversized' && !marker.isConnected ? 460 : statusHeight));
  vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() =>
    new DOMRect(38.4, statusTop() + (mode === 'oversized' && !marker.isConnected ? 508 : 144), 263.4, 96));
  const before = statusNode.getBoundingClientRect().top;
  companyPointer(back, 'pointerdown', 1);
  back.focus();
  await Promise.resolve();
  const focusEvents: Element[] = [];
  const trackFocus = (event: FocusEvent) => { focusEvents.push(event.target as Element); };
  document.addEventListener('focusin', trackFocus);
  try {
    if (early) response.resolve({ status: 'unavailable' });
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(statusNode.getBoundingClientRect().top).toBe(before);
    expect(back.getBoundingClientRect().top).toBe(before + 144);
    expect(scroll).not.toHaveBeenCalled();
    if (mode === 'scroll') {
      desiredScroll = 690;
      window.dispatchEvent(new Event('scroll'));
    }
    if (mode === 'cancel') companyPointer(back, 'pointercancel', 0);
    else if (mode === 'blur') {
      vi.spyOn(document, 'hasFocus').mockReturnValue(false);
      window.dispatchEvent(new Event('blur'));
    } else {
      const legacyAncestor = mode === 'legacy ancestor';
      const outside = legacyAncestor ? root.querySelector('.app-footer')! : document.body;
      companyPointer(outside, 'pointerup', 0);
      if (mode === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { buttons: 0, deltaY: 40 }));
      else if (mode === 'move') companyPointer(document.body, 'pointermove', 0);
      else if (mode === 'other pointer click') companyPointer(outside, 'click', 0, 8);
      else if (mode.startsWith('legacy')) {
        const target = legacyAncestor ? root.querySelector('.app-shell')!
          : mode === 'legacy unrelated' ? root.querySelector('.app-header')! : outside;
        target.dispatchEvent(new MouseEvent('click', { bubbles: true,
          detail: mode === 'legacy no detail' ? 0 : 1, button: mode === 'legacy secondary' ? 2 : 0 }));
      } else if (mode !== 'frame') companyPointer(outside, 'click', 0);
      frames.splice(0).forEach(frame => frame(1));
    }
    if (!early) {
      expect(status()).toBe('Opening followed companies…');
      if (shouldReveal) expect(statusNode.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      response.resolve({ status: 'unavailable' });
    }
    await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
    expect(marker.isConnected).toBe(false);
    expect(document.activeElement).toBe(back);
    expect(focusEvents).toEqual([]);
    expect(root.querySelectorAll('main [aria-live="polite"]')).toHaveLength(1);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
    if (shouldReveal) {
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(scrollY()).toBe(537);
      expect(statusNode.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      expect(back.getBoundingClientRect().bottom + 6).toBeLessThanOrEqual(480);
      expect(window.scrollX).toBe(17);
    } else expect(scroll).not.toHaveBeenCalled();
  } finally { document.removeEventListener('focusin', trackFocus); }
  if (mode !== 'blur') {
    back.click();
    await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(1));
    expect(document.activeElement).toBe(action('open-followed-companies'));
  }
});

it.each(['focus transfer', 'null relatedTarget', 'legacy click', 'release outside', 'cancel', 'missing click',
  'unrelated legacy click', 'other pointer click', 'blur', 'next input', 'held reply'] as const)(
  'protects a native footer disclosure gesture through %s during a company read', async mode => {
    const { opener, back, response, call } = await openPendingCompanyPress();
    const marker = opener.closest('.followed-companies-opening')!;
    const summary = root.querySelector<HTMLElement>('.app-footer summary')!;
    const details = summary.parentElement as HTMLDetailsElement;
    const heading = root.querySelector<HTMLElement>('#followed-companies-heading')!;
    const original = root.querySelector<HTMLElement>('#followed-companies-status')!;
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    vi.spyOn(summary, 'getBoundingClientRect').mockImplementation(() => new DOMRect(32,
      (marker.isConnected ? 484 : 396) + (status() === 'Opening followed companies…' ? 0 : 50), 114, 21));
    const top = summary.getBoundingClientRect().top;
    companyPointer(summary, 'pointerdown', 1);
    if (mode === 'null relatedTarget') {
      opener.blur();
      await Promise.resolve();
    }
    summary.focus();
    document.getSelection()!.collapse(summary.firstChild!, 0);
    document.dispatchEvent(new Event('selectionchange'));
    expect(marker.isConnected).toBe(true);
    expect(summary.getBoundingClientRect().top).toBe(top);
    if (mode !== 'held reply') response.resolve({ status: 'unavailable' });
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(status()).toBe('Opening followed companies…');
    expect(summary.getBoundingClientRect().top).toBe(top);
    if (mode === 'cancel') companyPointer(summary, 'pointercancel', 0);
    else if (mode === 'blur') window.dispatchEvent(new Event('blur'));
    else {
      companyPointer(mode === 'release outside' ? document.body : summary, 'pointerup', 0);
      expect(summary.getBoundingClientRect().top).toBe(top);
      if (mode === 'legacy click') summary.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1 }));
      else if (mode === 'other pointer click' || mode === 'unrelated legacy click') {
        if (mode === 'other pointer click') companyPointer(document.body, 'click', 0, 8);
        else document.body.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1 }));
        expect(marker.isConnected).toBe(true);
        expect(summary.getBoundingClientRect().top).toBe(top);
      } else if (mode === 'next input') summary.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      else if (!['missing click', 'release outside'].includes(mode)) companyPointer(summary, 'click', 0);
      frames.splice(0).forEach(frame => frame(1));
    }
    if (mode === 'held reply') {
      expect(status()).toBe('Opening followed companies…');
      response.resolve({ status: 'unavailable' });
    }
    await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
    if (['missing click', 'other pointer click', 'unrelated legacy click'].includes(mode)) {
      expect(marker.isConnected).toBe(true);
      expect(opener.isConnected).toBe(false);
      expect(marker instanceof HTMLElement && marker.inert).toBe(true);
      summary.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    }
    expect(details.open).toBe(!['cancel', 'missing click', 'release outside', 'other pointer click', 'unrelated legacy click', 'blur', 'next input'].includes(mode));
    expect(document.activeElement).toBe(summary);
    expect(document.activeElement).not.toBe(heading);
    expect(action('back-from-followed-companies')).toBe(back);
    expect(root.querySelector('#followed-companies-status')).toBe(original);
    expect(marker.isConnected).toBe(false);
    expect(call.mock.calls.filter(([name]) => name === 'read_followed_companies_shelf')).toHaveLength(1);
    expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  });

it('retains the exact reverse company range from the footer while a pending read settles', async () => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const marker = opener.closest('.followed-companies-opening')!;
  const previous = root.querySelector('#followed-companies-status')!;
  const footer = root.querySelector<HTMLElement>('.app-footer summary')!;
  const selection = document.getSelection()!;
  companyPointer(footer, 'pointerdown', 1);
  footer.focus();
  selection.collapse(footer.firstChild!, 5);
  document.dispatchEvent(new Event('selectionchange'));
  expect(marker.isConnected).toBe(true);
  selection.setBaseAndExtent(footer.firstChild!, 5, previous.firstChild!, 8);
  const text = selection.toString();
  document.dispatchEvent(new Event('selectionchange'));
  response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  expect(status()).toBe('Opening followed companies…');
  companyPointer(previous, 'pointerup', 0);
  root.querySelector('.app-shell')!.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1 }));
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(selection.toString()).toBe(text);
  expect(selection.anchorNode).toBe(footer.firstChild);
  expect(selection.focusNode).toBe(previous.firstChild);
  expect(selection.anchorOffset).toBe(5);
  expect(selection.focusOffset).toBe(8);
  expect(action('back-from-followed-companies')).toBe(back);
  expect(document.activeElement).toBe(footer);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(previous.isConnected).toBe(false);
  expect(marker.isConnected).toBe(false);
});

it.each([['pointer', false], ['legacy', false], ['pointer', true], ['legacy', true]] as const)(
  'retains the native footer position when a frame precedes the %s click (reply before release: %s)', async (kind, early) => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const marker = opener.closest<HTMLElement>('.followed-companies-opening')!;
  const summary = root.querySelector<HTMLElement>('.app-footer summary')!;
  const details = summary.parentElement as HTMLDetailsElement;
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  vi.spyOn(summary, 'getBoundingClientRect').mockImplementation(() => new DOMRect(32, marker.isConnected ? 484 : 396, 114, 21));
  vi.spyOn(marker, 'getBoundingClientRect').mockReturnValue(new DOMRect(32, 80, 200, 80));
  const top = summary.getBoundingClientRect().top;
  companyPointer(summary, 'pointerdown', 1);
  summary.focus();
  if (early) {
    response.resolve({ status: 'unavailable' });
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(status()).toBe('Opening followed companies…');
  }
  companyPointer(summary, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  expect(summary.getBoundingClientRect().top).toBe(top);
  if (!early) {
    expect(status()).toBe('Opening followed companies…');
    response.resolve({ status: 'unavailable' });
  }
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(summary.getBoundingClientRect().top).toBe(top);
  expect(marker.inert).toBe(true);
  expect(opener.isConnected).toBe(false);
  expect(details.open).toBe(false);
  companyPointer(document.body, 'click', 0, 8);
  document.body.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1 }));
  expect(marker.inert).toBe(true);
  expect(summary.getBoundingClientRect().top).toBe(top);
  if (kind === 'pointer') companyPointer(summary, 'click', 0);
  else summary.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1 }));
  expect(details.open).toBe(true);
  expect(marker.isConnected).toBe(false);
  expect(document.activeElement).toBe(summary);
  expect(action('back-from-followed-companies')).toBe(back);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
});

it.each(['during press', 'after release'] as const)('keeps Back below the selected status without moving it for a reverse goal range %s', async timing => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const old = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const goal = root.querySelector<HTMLElement>('#followed-companies-goal')!;
  const shelf = root.querySelector('.followed-companies')!;
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  vi.spyOn(window, 'scrollY', 'get').mockReturnValue(0);
  const displacedAboveBack = () => {
    const current = root.querySelector('#followed-companies-status');
    return current !== old && !!current && !!(current.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING);
  };
  vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() => new DOMRect(32, displacedAboveBack() ? 407 : 371, 140, 50));
  const top = back.getBoundingClientRect().top;
  companyPointer(old, 'pointerdown', 1);
  opener.blur(); await Promise.resolve();
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(old.firstChild!, 19, goal.firstChild!, 4);
  const text = selection.toString();
  document.dispatchEvent(new Event('selectionchange'));
  if (timing === 'during press') response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  companyPointer(goal, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  if (timing === 'after release') response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const current = root.querySelector('#followed-companies-status')!;
  expect(back.getBoundingClientRect().top).toBe(top);
  expect(current.previousElementSibling).toBe(shelf);
  expect(selection.toString()).toBe(text);
  expect(selection.anchorNode).toBe(old.firstChild);
  expect(selection.focusNode).toBe(goal.firstChild);
  expect(selection.anchorOffset).toBe(19);
  expect(selection.focusOffset).toBe(4);
  expect(root.querySelectorAll('[aria-live="polite"]#followed-companies-status')).toHaveLength(1);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(old.isConnected).toBe(false);
  expect(current.parentElement?.id).toBe('followed-companies-answer');
});

it.each(['during press', 'after release'] as const)('uses the shell-aligned answer for a reverse artwork range %s', async timing => {
  const { opener, back, response, call } = await openPendingCompanyPress();
  const old = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const shell = root.querySelector('.app-shell')!;
  const disclosure = root.querySelector<HTMLDetailsElement>('.app-footer details')!;
  const summary = disclosure.querySelector<HTMLElement>('summary')!;
  summary.click();
  const artwork = disclosure.querySelector('p')!.firstChild!;
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  companyPointer(disclosure.querySelector('p')!, 'pointerdown', 1);
  opener.blur(); await Promise.resolve();
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(artwork, 10, old.firstChild!, 8);
  const text = selection.toString();
  document.dispatchEvent(new Event('selectionchange'));
  if (timing === 'during press') response.resolve({ status: 'unavailable' });
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
  companyPointer(old, 'pointerup', 0);
  frames.splice(0).forEach(frame => frame(1));
  if (timing === 'after release') response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const current = root.querySelector<HTMLElement>('#followed-companies-status')!;
  expect(current.previousElementSibling).toBe(shell);
  expect(current.classList.contains('followed-companies-displaced-answer')).toBe(true);
  expect(disclosure.open).toBe(true);
  expect(selection.toString()).toBe(text);
  expect(selection.anchorNode).toBe(artwork);
  expect(selection.focusNode).toBe(old.firstChild);
  expect(selection.anchorOffset).toBe(10);
  expect(selection.focusOffset).toBe(8);
  expect(action('back-from-followed-companies')).toBe(back);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  expect(old.isConnected).toBe(false);
  expect(current.parentElement?.id).toBe('followed-companies-answer');
  expect(current.classList.contains('followed-companies-displaced-answer')).toBe(false);
  expect(disclosure.open).toBe(true);
});

it('shares the workspace width, shell width and responsive inline padding for the temporary answer', () => {
  const css = readFileSync('src/styles.css', 'utf8').replace(/\s+/g, '');
  const declaration = (selector: string) => {
    const start = css.indexOf(selector + '{');
    expect(start).toBeGreaterThanOrEqual(0);
    return css.slice(start, css.indexOf('}', start));
  };
  expect(declaration(':root')).toContain('--workspace-shell-width:86rem');
  expect(declaration(':root')).toContain('--workspace-content-width:67rem');
  expect(declaration(':root')).toContain('--workspace-inline-padding:2rem');
  expect(declaration('.app-shell')).toContain('max-width:var(--workspace-shell-width)');
  expect(declaration('.app-shell')).toContain('padding:0var(--workspace-inline-padding)');
  expect(declaration('.content')).toContain('width:min(100%,var(--workspace-content-width))');
  const aligned = declaration('.followed-companies-displaced-answer');
  expect(aligned).toContain('width:min(var(--workspace-content-width),calc(100%-2*var(--workspace-inline-padding)))');
  expect(aligned).toContain('margin-inline-start:max(var(--workspace-inline-padding),calc((100%-var(--workspace-shell-width))/2+var(--workspace-inline-padding)))');
  expect(css).toContain('@media(max-width:650px),(max-height:500px){:root{--workspace-inline-padding:1.2rem');
});

it('retires the aligned answer on departure without taking over manual scrolling or the selected range', async () => {
  const { opener, response, call } = await openPendingCompanyPress();
  const old = root.querySelector<HTMLElement>('#followed-companies-status')!;
  const details = root.querySelector<HTMLDetailsElement>('.app-footer details')!;
  details.querySelector('summary')!.click();
  opener.blur(); await Promise.resolve();
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(details.querySelector('p')!.firstChild!, 10, old.firstChild!, 8);
  const text = selection.toString();
  document.dispatchEvent(new Event('selectionchange'));
  response.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  const current = root.querySelector<HTMLElement>('#followed-companies-status')!;
  expect(current.classList.contains('followed-companies-displaced-answer')).toBe(true);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  vi.spyOn(window, 'scrollY', 'get').mockReturnValue(120);
  window.dispatchEvent(new Event('scroll'));
  expect(scroll).not.toHaveBeenCalled();
  expect(selection.toString()).toBe(text);
  expect(current.isConnected).toBe(true);
  expect(call.mock.calls.filter(([name]) => name === 'return_from_followed_companies')).toHaveLength(0);
  dispose?.();
  expect(current.isConnected).toBe(false);
  expect(root.querySelector('.followed-companies-displaced-answer')).toBeNull();
});

const railCompany = { company: id(20), name: 'Alder Works', officialDomain: 'alder.example', qualifier: 'Rail' };
const hotelCompany = { company: id(21), name: 'Alder Works', officialDomain: 'hotel.example', qualifier: 'Hospitality' };
const source = {
  name: railCompany.name, officialDomain: railCompany.officialDomain, qualifier: railCompany.qualifier,
  publisher: 'Alder Works', sourceUrl: 'https://alder.example/rail', finalUrl: 'https://alder.example/careers',
  observedAt: 1_700_000_000, publisherDate: null, excerpt: 'Companies within the rail group.',
  channel: { destination: 'jobs@alder.example', scope: 'Rail', instructions: 'Send a CV.', excerpt: 'We welcome unsolicited rail applications.' },
};
const currentSource = {
  ...source, observedAt: source.observedAt + 3600, excerpt: 'Rail careers information was updated.', channel: null,
};
const detail = {
  company: railCompany, evidence: id(25), reason: '  My original reason for rail.\n', original: source, current: currentSource,
  checkStatus: 'changed', history: [source], more: id(24),
};
function expectCompanyIdentity(element: Element | null, company: typeof railCompany, action = '') {
  expect(element?.getAttribute('aria-label')).toBe(
    [action, company.name, company.officialDomain, company.qualifier].filter(Boolean).join(' · '),
  );
}
function companyButton(label: string) {
  const button = Array.from(root.querySelectorAll('button')).find(node => !node.hidden && node.textContent?.trim() === label);
  if (!button) throw new Error(`Followed-company control is missing: ${label}`);
  return button;
}
function companyField<T extends HTMLInputElement | HTMLTextAreaElement>(label: string, value: string) {
  const field = Array.from(root.querySelectorAll<HTMLLabelElement>('label')).find(node => node.textContent?.trim() === label)?.control as T | null;
  if (!field) throw new Error(`Followed-company field is missing: ${label}`);
  field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
  return field;
}
function nativeCompanyRoute(command: string) {
  if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
  if (command === 'enter_followed_companies') return id(3);
  if (command === 'return_from_followed_companies') return id(4);
  if (command === 'leave_saved_goal_entry') return null;
  throw new Error(`Unexpected navigation command: ${command}`);
}

it('looks up only on request, preserves a held form and reads the exact winning reason after a duplicate', async () => {
  const reason = '  Vorrei conoscere l’officina.\n';
  const review = id(22);
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'first_review' };
      case 'review_company_source': return { review, goal: goal.title, firstUse: true, source };
      case 'submit_company_follow': throw new Error('No response');
      case 'check_company_follow': return { status: 'already_followed', company: railCompany };
      case 'read_followed_company': return detail;
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  expect(root.querySelector('main')?.textContent).not.toContain('No followed companies');
  expect(call.mock.calls.filter(([name]) => name === 'review_company_source')).toHaveLength(0);
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  const reasonField = companyField<HTMLTextAreaElement>('Why you follow', reason);
  const look = companyButton('Look up official source');
  look.focus();
  look.click();
  await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).not.toBe('true'));
  expect(root.querySelector('main')?.textContent).toContain('also sets up saved companies');
  expect(call).toHaveBeenCalledWith('review_company_source', { input: { entry: id(3), url: source.sourceUrl } });
  expectCompanyIdentity(companyButton('Follow company'), railCompany, 'Follow company');
  const identity = root.querySelector('[data-company-confirmation]');
  expect(identity?.textContent).toBe('Alder Works · alder.example · Rail');
  expect(identity?.nextElementSibling?.contains(companyButton('Follow company'))).toBe(true);
  expect(reasonField.value).toBe(reason);
  reasonField.value = '';
  activateCompanyControlWithReturn(companyButton('Follow company'));
  expectEditorReturnHandoff(reasonField);
  expect(reasonField.getAttribute('aria-invalid')).toBe('true');
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(0);
  reasonField.value = reason;
  reasonField.dispatchEvent(new Event('input', { bubbles: true }));
  companyButton('Follow company').focus();
  companyButton('Follow company').click();
  await vi.waitFor(() => expect(companyButton('Check this follow')).toBeTruthy());
  expect(document.activeElement).toBe(companyButton('Check this follow'));
  expectCompanyIdentity(companyButton('Check this follow'), railCompany, 'Check this follow');
  expect(reasonField.value).toBe(reason);
  expect(reasonField.readOnly).toBe(true);
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toEqual([
    ['submit_company_follow', { input: { entry: id(3), review, reason } }],
  ]);
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
  expect(call).toHaveBeenCalledWith('check_company_follow', { input: { entry: id(3), review } });
  expect(call).toHaveBeenCalledWith('read_followed_company', { input: { entry: id(3), company: railCompany.company } });
  expect(companyButton('Go back to the list')).toBeTruthy();
  expect(root.querySelector('main')?.textContent).toContain('Application channel unknown');
  expect(root.querySelector('main')?.textContent).toContain('We welcome unsolicited rail applications.');
  expect(root.querySelector('.followed-companies a')).toBeNull();
});

it('preserves the reviewed employer selection while a delayed follow settles', async () => {
  const submitted = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return submitted.promise;
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyField<HTMLTextAreaElement>('Why you follow', 'Rail opportunities');
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).not.toBe('true'));
  const submit = companyButton('Follow company');
  submit.focus();
  submit.click();
  const confirmation = root.querySelector('[data-company-confirmation]')!;
  const selected = confirmation.firstChild!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(selected, 0, selected, railCompany.name.length);
  document.dispatchEvent(new Event('selectionchange'));
  submitted.resolve({ status: 'saved', company: railCompany });
  await vi.waitFor(() => expect(companyButton('View saved company')).toBeTruthy());
  expectCompanyIdentity(companyButton('View saved company'), railCompany, 'View saved company');
  expect(confirmation.firstChild).toBe(selected);
  expect(selection.toString()).toBe(railCompany.name);
  expect(call.mock.calls.some(([name]) => name === 'read_followed_company')).toBe(false);
  selection.removeAllRanges();
});

it('retires the reviewed URL on edit and rejects an out-of-date official reply without disclosing it', async () => {
  const stale = deferred<unknown>();
  const newest = { ...source, excerpt: 'Evidence for the current page.' };
  const reviewed = id(22);
  const call = vi.fn<Invoke>(async (command, args) => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return (args?.input as { url: string }).url.endsWith('first')
        ? stale.promise : { review: reviewed, goal: goal.title, firstUse: true, source: newest };
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', 'https://alder.example/first');
  companyButton('Look up official source').click();
  companyField<HTMLInputElement>('Official company page', 'https://alder.example/second');
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(root.textContent).toContain(newest.excerpt));
  stale.resolve({ review: id(23), goal: goal.title, firstUse: true, source: { ...source, excerpt: 'Stale private page evidence' } });
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_review', { input: { entry: id(3), review: id(23) } }));
  expect(root.textContent).not.toContain('Stale private page evidence');
  companyField<HTMLInputElement>('Official company page', 'https://alder.example/third');
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_review', { input: { entry: id(3), review: reviewed } }));
  expect(root.textContent).not.toContain(newest.excerpt);
  expect(root.querySelector('[data-company-confirmation]')?.textContent).toBe('');
  expect(root.querySelector('[data-company-action="submit"]')?.hasAttribute('aria-label')).toBe(false);
  expect(call.mock.calls.some(([name]) => name === 'submit_company_follow')).toBe(false);
});

it('opens and returns to a distinguishable saved row with passive receipt and history checks', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany, hotelCompany] };
      case 'read_followed_company': return detail;
      case 'read_followed_company_history': return { history: [{ ...source, excerpt: 'An earlier rail publication.' }], more: null };
      case 'check_saved_company_follow': return { status: 'saved', company: railCompany };
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(root.querySelectorAll('[data-company-row]')).toHaveLength(2));
  expect(root.textContent).toContain(railCompany.officialDomain);
  expect(root.textContent).toContain(hotelCompany.officialDomain);
  root.querySelector<HTMLButtonElement>(`[data-company-row="${hotelCompany.company}"]`)!.click();
  expect(document.activeElement).toBe(root.querySelector('#company-detail-heading'));
  expectCompanyIdentity(document.activeElement, hotelCompany);
  companyButton('Go back to the list').click();
  expect(document.activeElement).toBe(root.querySelector(`[data-company-row="${hotelCompany.company}"]`));
  root.querySelector<HTMLButtonElement>(`[data-company-row="${railCompany.company}"]`)!.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
  root.querySelector<HTMLDetailsElement>('[data-company-history]')!.open = true;
  companyButton('Load earlier observations').click();
  await vi.waitFor(() => expect(root.textContent).toContain('An earlier rail publication.'));
  expect(call).toHaveBeenCalledWith('read_followed_company_history', { input: { entry: id(3), company: railCompany.company, after: detail.more } });
  expectCompanyIdentity(root.querySelector('#company-detail-heading'), railCompany);
  expectCompanyIdentity(companyButton('Check saved follow'), railCompany, 'Check saved follow');
  companyButton('Check saved follow').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Original follow confirmed.'));
  expect(call).toHaveBeenCalledWith('check_saved_company_follow', { input: { entry: id(3), company: railCompany.company } });
  companyButton('Go back to the list').click();
  expect(document.activeElement).toBe(root.querySelector(`[data-company-row="${railCompany.company}"]`));
  expect(call.mock.calls.some(([name]) => ['review_company_source', 'submit_company_follow'].includes(name))).toBe(false);
});

it('closes private company evidence when the exact native reply retires the Direct entry', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return detail;
      case 'check_saved_company_follow': throw 'stale_parent';
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-row]')).toBeTruthy());
  root.querySelector<HTMLButtonElement>('[data-company-row]')!.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
  companyButton('Check saved follow').focus();
  companyButton('Check saved follow').click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(root.querySelector('[data-company-reason]')).toBeNull();
  expect(root.textContent).not.toContain(source.excerpt);
  expect(document.activeElement).toBe(action('back-from-followed-companies'));
});

const beforeOfficialCheck = { ...detail, current: source, checkStatus: 'confirmed', history: [], more: null };
const afterOfficialCheck = { ...detail, evidence: id(26) };
const sourceInput = (company: typeof railCompany, evidence: string) => ({
  input: { entry: id(3), company: company.company, evidence },
});

async function openCompanyDetail(call: Invoke, company = railCompany, checks = true, websites = false, openApplicationInvoke?: Invoke, companyPrioritiesInvoke?: Invoke) {
  await openSavedGoal(call, checks, websites, openApplicationInvoke, companyPrioritiesInvoke);
  action('open-followed-companies').click();
  const selector = `[data-company-row="${company.company}"]`;
  await vi.waitFor(() => expect(root.querySelector(selector)).toBeTruthy());
  root.querySelector<HTMLButtonElement>(selector)!.click();
}

it.each([
  { desktop: true, check: 1, open: 1, checks: true, websites: true },
  { desktop: true, check: 1, open: undefined, checks: true, websites: false },
  { desktop: true, check: undefined, open: 1, checks: false, websites: true },
  { desktop: true, check: undefined, open: undefined, checks: false, websites: false },
  { desktop: true, check: '1', open: true, checks: false, websites: false },
  { desktop: false, check: 1, open: 1, checks: false, websites: false },
])('keeps official actions independent on desktop $desktop with Check $check and Open $open', async host => {
  vi.stubGlobal('isTauri', host.desktop);
  vi.stubGlobal('__KAREERO_APPLICANT_RECORDS__', 1);
  vi.stubGlobal('__KAREERO_COMPANY_SOURCE_CHECK__', host.check);
  vi.stubGlobal('__KAREERO_COMPANY_WEBSITE__', host.open);
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return beforeOfficialCheck;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  const selector = `[data-company-row="${railCompany.company}"]`;
  await vi.waitFor(() => expect(root.querySelector(selector)).toBeTruthy());
  root.querySelector<HTMLButtonElement>(selector)!.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(beforeOfficialCheck.reason));
  expect(!companyButton('Check official source').closest('[hidden]')).toBe(host.checks);
  expect(Boolean(root.querySelector('[data-company-action="open-source"]'))).toBe(host.websites);
  expect(call).not.toHaveBeenCalledWith('retire_company_evidence', expect.anything());
  companyButton('Go back to the list').click();
  if (host.checks || host.websites) {
    await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_evidence',
      sourceInput(railCompany, beforeOfficialCheck.evidence)));
  }
  expect(call.mock.calls.filter(([name]) => name === 'retire_company_evidence')).toHaveLength(
    host.checks || host.websites ? 1 : 0);
  expect(call.mock.calls.filter(([name]) =>
    name === 'check_company_official_source' || name === 'open_company_source_website')).toEqual([]);
});

it('keeps saved company details local when the source actions are disabled', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return beforeOfficialCheck;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(beforeOfficialCheck.reason));
  expect(companyButton('Check saved follow').closest('[hidden]')).toBeNull();
  expect(root.querySelector('[data-company-action="open-source"]')).toBeNull();
  const control = companyButton('Check official source');
  expect(control.closest('[hidden]')).toBeTruthy();
  control.click();
  companyButton('Go back to the list').click();
  expect(call.mock.calls.filter(([name]) =>
    name === 'check_company_official_source' || name === 'retire_company_evidence')).toEqual([]);
});

it('opens only the visible saved Page and preserves later reading position and selection', async () => {
  const opening = deferred<unknown>();
  const current = { ...currentSource, sourceUrl: 'https://alder.example/rail/new?lang=en#careers' };
  const saved = { ...detail, current };
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return saved;
      case 'open_company_source_website': return opening.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true);
  await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
  const open = companyButton('Open source website');
  expectCompanyIdentity(open, railCompany, 'Open source website');
  expect(open.closest('dd')?.textContent).toContain(current.sourceUrl);
  const description = open.getAttribute('aria-describedby')!.split(/\s+/)
    .map(reference => document.getElementById(reference)?.textContent).join(' ');
  expect(description).toContain(current.sourceUrl);
  expect(description).toContain('Opens this page in your default browser. The website may have changed.');
  expect(open.getAttribute('aria-describedby')!.split(/\s+/).some(reference =>
    document.getElementById(reference)?.querySelector('time')?.dateTime === new Date(current.observedAt * 1000).toISOString()
    || document.getElementById(reference)?.getAttribute('datetime') === new Date(current.observedAt * 1000).toISOString())).toBe(true);
  expect(root.querySelector('[data-company-current-source]')?.textContent).toContain(current.finalUrl);
  expect(root.querySelectorAll('[data-company-action="open-source"]')).toHaveLength(1);
  expect(root.querySelector('.followed-companies a')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toEqual([]);

  open.focus();
  const keys = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
  expect(open.dispatchEvent(new KeyboardEvent('keydown', keys))).toBe(true);
  open.click();
  open.click();
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website'))
    .toEqual([['open_company_source_website', sourceInput(railCompany, saved.evidence)]]));
  expect(open.dispatchEvent(new KeyboardEvent('keydown', { ...keys, repeat: true }))).toBe(false);
  const back = companyButton('Go back to the list');
  back.focus();
  const quote = root.querySelector('[data-company-current-source] blockquote')!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(quote.firstChild!, 0, quote.firstChild!, 10);
  expect(document.activeElement).toBe(back);
  expect(selection.anchorNode).toBe(quote.firstChild);
  expect(selection.focusOffset).toBe(10);
  opening.resolve({ status: 'handed_off' });
  await vi.waitFor(() => expect(root.querySelector('[data-company-website-note]')?.textContent)
    .toContain('Handed the page to your default browser.'));
  expect(companyButton('Open source website')).toBe(open);
  expect(document.activeElement).toBe(back);
  expect(selection.anchorNode).toBe(quote.firstChild);
  expect(selection.focusOffset).toBe(10);
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_company')).toHaveLength(1);
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toEqual([]);
  expect(open.dispatchEvent(new KeyboardEvent('keydown', { ...keys, repeat: true }))).toBe(false);
  open.dispatchEvent(new KeyboardEvent('keyup', keys));
  companyButton('Go back to the list').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_evidence', sourceInput(railCompany, saved.evidence)));
});

it.each(['stale', 'unconfirmed', 'malformed', 'lost reply'] as const)(
  'requires a fresh local saved detail after a %s website handoff', async outcome => {
    let reads = 0;
    let openings = 0;
    const call = vi.fn<Invoke>(async command => {
      switch (command) {
        case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
        case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
        case 'open_company_source_website':
          if (++openings > 1) return { status: 'browser_error' };
          if (outcome === 'lost reply') throw Error('A private transport value');
          return outcome === 'malformed' ? { status: 'handed_off', url: source.sourceUrl } : { status: outcome };
        case 'retire_company_evidence': return null;
        default: return nativeCompanyRoute(command);
      }
    });
    await openCompanyDetail(call, railCompany, false, true);
    await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
    const open = companyButton('Open source website');
    open.click();
    await vi.waitFor(() => expect(root.querySelector('[data-company-website-note]')?.textContent)
      .toContain(outcome === 'stale' ? 'Saved page selection is out of date.' : 'The browser handoff is unconfirmed.'));
    expect(root.textContent).not.toContain('private transport value');
    open.click();
    expect(openings).toBe(1);
    expect(reads).toBe(1);
    const recovery = companyButton('Read saved evidence');
    recovery.focus();
    recovery.click();
    await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent).toContain(currentSource.excerpt));
    expect(openings).toBe(1);
    expect(call).toHaveBeenCalledWith('retire_company_evidence', sourceInput(railCompany, beforeOfficialCheck.evidence));
    companyButton('Open source website').click();
    await vi.waitFor(() => expect(root.querySelector('[data-company-website-note]')?.textContent).toContain('Could not open your default browser.'));
    expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website').map(([, args]) => args))
      .toEqual([sourceInput(railCompany, beforeOfficialCheck.evidence), sourceInput(railCompany, afterOfficialCheck.evidence)]);
    expect(companyButton('Open source website').getAttribute('aria-disabled')).toBeNull();
  },
);

it('withholds the website during a competing Check and while its previous observation is retained', async () => {
  const opening = deferred<unknown>();
  const checking = deferred<unknown>();
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'open_company_source_website': return opening.promise;
      case 'check_company_official_source': return checking.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, true, true);
  await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
  const open = companyButton('Open source website');
  const check = companyButton('Check official source');
  open.click();
  check.click();
  expect(check.getAttribute('aria-disabled')).toBe('true');
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('open_company_source_website', sourceInput(railCompany, beforeOfficialCheck.evidence)));
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toEqual([]);
  opening.resolve({ status: 'handed_off' });
  await vi.waitFor(() => expect(check.getAttribute('aria-disabled')).toBeNull());
  check.focus();
  check.click();
  companyButton('Go back to the list').focus();
  open.click();
  checking.resolve({ status: 'changed' });
  await vi.waitFor(() => expect(companyButton('View saved result')).toBeTruthy());
  expect(open.getAttribute('aria-disabled')).toBe('true');
  open.click();
  expect(reads).toBe(1);
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toHaveLength(1);
  const view = companyButton('View saved result');
  view.focus();
  view.click();
  await vi.waitFor(() => expect(companyButton('Open source website')).not.toBe(open));
  expect(companyButton('Open source website').getAttribute('aria-disabled')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toHaveLength(1);
});

it.each(['unavailable', 'wrong_publisher'] as const)('shows the dated evidence for %s with the website appropriately gated', async checkStatus => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return { ...beforeOfficialCheck, checkStatus };
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true);
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
    .toContain('Last successful observation'));
  const current = root.querySelector('[data-company-current-source]')!;
  expect(current.querySelector('time')?.dateTime).toBe(new Date(source.observedAt * 1000).toISOString());
  if (checkStatus === 'wrong_publisher') {
    expect(current.querySelector('[data-company-action="open-source"]')).toBeNull();
    expect(current.textContent).toContain('Opening is unavailable because the publisher could not be confirmed.');
  } else {
    expect(current.querySelector('[data-company-action="open-source"]')).toBeTruthy();
    expect(current.textContent).toContain('Could not verify the official page.');
  }
});

it('withdraws an unadmitted website action when the reader immediately returns to the list', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return beforeOfficialCheck;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true);
  await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
  companyButton('Open source website').click();
  companyButton('Go back to the list').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_evidence',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toEqual([]);
});

it('withdraws an unadmitted official check on Back even when the same company reopens', async () => {
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'check_company_official_source': return { status: 'unconfirmed' };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  companyButton('Check official source').click();
  companyButton('Go back to the list').click();
  root.querySelector<HTMLButtonElement>(`[data-company-row="${railCompany.company}"]`)!.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
    .toContain(currentSource.excerpt));

  const checkCalls = () => call.mock.calls.filter(([name]) => name === 'check_company_official_source');
  expect(call).toHaveBeenCalledWith('retire_company_evidence', sourceInput(railCompany, beforeOfficialCheck.evidence));
  expect(checkCalls()).toEqual([]);
  companyButton('Check official source').click();
  await vi.waitFor(() => expect(checkCalls())
    .toEqual([['check_company_official_source', sourceInput(railCompany, afterOfficialCheck.evidence)]]));
});

it('names the current saved Page for an official check when the original address differs', async () => {
  const current = { ...currentSource, sourceUrl: 'https://alder.example/rail/new?lang=en#careers' };
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return { ...detail, current };
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const description = document.getElementById(companyButton('Check official source').getAttribute('aria-describedby')!);
  expect(description?.textContent).toBe(`Checks the saved page ${current.sourceUrl}. No application is sent.`);
});

it.each([
  { websites: false, initialStatus: 'confirmed', outcome: 'changed' },
  { websites: false, initialStatus: 'confirmed', outcome: 'unconfirmed' },
  { websites: true, initialStatus: 'wrong_publisher', outcome: 'changed' },
  { websites: true, initialStatus: 'wrong_publisher', outcome: 'unconfirmed' },
] as const)('protects official check activation with $initialStatus evidence and a $outcome reply', async ({
  websites, initialStatus, outcome,
}) => {
  const settlement = deferred<unknown>();
  const initial = { ...beforeOfficialCheck, checkStatus: initialStatus };
  let reads = 0;
  let checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? initial : afterOfficialCheck;
      case 'check_company_official_source': return ++checks === 1 ? settlement.promise : { status: 'unconfirmed' };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  const key = (target: EventTarget, type: 'keydown' | 'keyup', repeat = false) => target.dispatchEvent(
    new KeyboardEvent(type, { key: 'Enter', code: 'Enter', repeat, bubbles: true, cancelable: true }),
  );
  await openCompanyDetail(call, railCompany, true, websites);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  expect(root.querySelector('[data-company-action="open-source"]')).toBeNull();
  const check = companyButton('Check official source');
  check.focus();
  expect(key(check, 'keydown')).toBe(true);
  check.click(); // Simulate the native Enter activation.
  await vi.waitFor(() => expect(checks).toBe(1));
  expect(key(check, 'keydown', true)).toBe(false);
  settlement.resolve({ status: outcome });

  if (outcome === 'changed') {
    await vi.waitFor(() => expect(companyButton('Check official source')).not.toBe(check));
    const updated = companyButton('Check official source');
    expect(document.activeElement).toBe(updated);
    expect(key(updated, 'keyup')).toBe(false);
  } else {
    await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Read saved evidence')));
    const recovery = companyButton('Read saved evidence');
    expect(key(recovery, 'keydown', true)).toBe(false);
    expect(key(recovery, 'keyup')).toBe(false);
    expect(reads).toBe(1);
    expect(checks).toBe(1);

    expect(key(recovery, 'keydown')).toBe(true);
    recovery.click(); // A new physical press can perform the local reread.
    const heading = root.querySelector<HTMLElement>('#company-detail-heading')!;
    await vi.waitFor(() => expect(document.activeElement).toBe(heading));
    expect(key(heading, 'keyup')).toBe(false);
  }

  expect(reads).toBe(2);
  expect(checks).toBe(1);
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toEqual([]);
  const updated = companyButton('Check official source');
  updated.focus();
  expect(key(updated, 'keydown')).toBe(true);
  updated.click();
  expect(key(updated, 'keyup')).toBe(true);
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toEqual([
    ['check_company_official_source', sourceInput(railCompany, initial.evidence)],
    ['check_company_official_source', sourceInput(railCompany, afterOfficialCheck.evidence)],
  ]));
});

it('keeps company detail busy until the original evidence and reason are ready', async () => {
  const reading = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return reading.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  const region = root.querySelector('section.company-pane');
  expect(region?.getAttribute('aria-label')).toBe('Saved company details');
  expect(region?.hasAttribute('aria-labelledby')).toBe(false);
  expect(region?.getAttribute('aria-busy')).toBe('true');
  expect(region?.querySelector('[data-company-reason]')).toBeNull();
  expectCompanyIdentity(region?.querySelector('h2') ?? null, railCompany);

  reading.resolve(beforeOfficialCheck);
  await vi.waitFor(() => expect(region?.querySelector('[data-company-reason]')?.textContent).toBe(beforeOfficialCheck.reason));
  expect(region?.getAttribute('aria-busy')).not.toBe('true');
  expectCompanyIdentity(region?.querySelector('h2') ?? null, railCompany);
});

it('retires a late private detail with website opening enabled on its own', async () => {
  const reading = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return reading.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true);
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_company', { input: { entry: id(3), company: railCompany.company } }));
  companyButton('Go back to the list').click();
  reading.resolve(beforeOfficialCheck);
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_evidence',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  expect(root.querySelector('[data-company-current-source]')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toEqual([]);
});

it('ignores an admitted handoff that settles after the reader leaves the original company', async () => {
  const opening = deferred<unknown>();
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  const hotelSource = { ...source, ...hotelCompany, sourceUrl: 'https://hotel.example/work', finalUrl: 'https://hotel.example/jobs' };
  const { company: _company, ...observation } = hotelSource;
  const hotelDetail = { ...beforeOfficialCheck, company: hotelCompany, evidence: id(27), original: observation, current: observation };
  const call = vi.fn<Invoke>(async (command, args) => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany, hotelCompany] };
      case 'read_followed_company': return (args?.input as { company: string }).company === hotelCompany.company
        ? hotelDetail : beforeOfficialCheck;
      case 'open_company_source_website': return opening.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true, undefined, priorities);
  await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
  companyButton('Open source website').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('open_company_source_website',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  companyButton('Go back to the list').click();
  root.querySelector<HTMLButtonElement>(`[data-company-row="${hotelCompany.company}"]`)!.click();
  await vi.waitFor(() => expectCompanyIdentity(companyButton('Open source website'), hotelCompany, 'Open source website'));
  const hotelOpen = companyButton('Open source website');
  const hotelPriorities = companyButton('Priorities for this goal');
  hotelPriorities.focus();
  opening.resolve({ status: 'stale' });
  await new Promise<void>(resolve => setTimeout(resolve, 0));
  expect(root.querySelector('[data-company-website-note]')?.textContent).toBe('');
  expect(document.activeElement).toBe(hotelPriorities);
  expect(companyButton('Priorities for this goal')).toBe(hotelPriorities);
  expect(hotelPriorities.getAttribute('aria-disabled')).toBeNull();
  expect(priorities).not.toHaveBeenCalled();
  hotelPriorities.click();
  await vi.waitFor(() => expect(priorities).toHaveBeenCalledExactlyOnceWith('visit_company_priorities', {
    request: { operation: 'read', entry: id(3), evidence: hotelDetail.evidence },
  }));
  expect(hotelOpen.getAttribute('aria-disabled')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === 'open_company_source_website')).toHaveLength(1);
});

it('uses the existing Direct owner-loss handling for an official website handoff', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return beforeOfficialCheck;
      case 'open_company_source_website': throw 'stale_parent';
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call, railCompany, false, true);
  await vi.waitFor(() => expect(root.querySelector('[data-company-action="open-source"]')).toBeTruthy());
  const open = companyButton('Open source website');
  open.focus();
  open.click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(root.querySelector('[data-company-current-source]')).toBeNull();
  expect(document.activeElement).toBe(action('back-from-followed-companies'));
});

it('checks only the saved official page and shows a withdrawn invitation in dated history', async () => {
  const settlement = deferred<unknown>();
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'check_company_official_source': return settlement.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const button = companyButton('Check official source');
  expectCompanyIdentity(button, railCompany, 'Check official source');
  expect(root.textContent).toContain(source.sourceUrl);
  expect(root.textContent).toContain('No application is sent');
  expect(root.querySelector('.followed-companies a')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(0);
  button.focus();
  button.click();
  button.click();
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source'))
    .toEqual([['check_company_official_source', sourceInput(railCompany, beforeOfficialCheck.evidence)]]));
  expect(root.textContent).toContain('Checking the official page');
  expect(root.textContent).toContain(source.excerpt);
  expect(reads).toBe(1);
  settlement.resolve({ status: 'changed' });
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
    .toContain(currentSource.excerpt));
  expect(root.querySelector('[data-company-current-source]')?.textContent).toContain('Application channel unknown');
  expect(root.querySelector('[data-company-current-source]')?.textContent).not.toContain(source.channel.excerpt);
  const history = root.querySelector('[data-company-history]');
  expect(history?.textContent).toContain(source.channel.excerpt);
  expect(history?.querySelector('time')?.dateTime).toBe(new Date(source.observedAt * 1000).toISOString());
  expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason);
  expect(document.activeElement).toBe(companyButton('Check official source'));
  expect(root.textContent).toContain('Official source changed for Alder Works');
  expect(call).toHaveBeenCalledWith('retire_company_evidence', sourceInput(railCompany, beforeOfficialCheck.evidence));
  expect(reads).toBe(2);
});

it('keeps the previous dated view and later selection, then reads the confirmed result locally', async () => {
  const settlement = deferred<unknown>();
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany, hotelCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'check_company_official_source': return settlement.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const button = companyButton('Check official source');
  button.focus();
  button.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('check_company_official_source',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  const laterFocus = companyButton('Go back to the list');
  laterFocus.focus();
  const quote = root.querySelector('[data-company-current-source] blockquote')!;
  const selected = document.createRange();
  selected.selectNodeContents(quote);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(selected);
  document.dispatchEvent(new Event('selectionchange'));
  settlement.resolve({ status: 'changed' });
  await vi.waitFor(() => expect(companyButton('View saved result')).toBeTruthy());
  expect(root.querySelector('[data-company-current-source] blockquote')).toBe(quote);
  expect(selection.toString()).toBe(source.excerpt);
  expect(document.activeElement).toBe(laterFocus);
  expect(reads).toBe(1);
  selection.removeAllRanges();
  const local = companyButton('View saved result');
  local.focus();
  local.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
    .toContain(currentSource.excerpt));
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
  expect(reads).toBe(2);
});

it.each(['lost reply', 'unexpected response'] as const)('offers a local recovery from a %s without claiming it saved', async problem => {
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'check_company_official_source':
        if (problem === 'lost reply') throw new Error('No response');
        return { status: 'changed', source: currentSource };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const official = companyButton('Check official source');
  official.focus();
  official.click();
  await vi.waitFor(() => expect(companyButton('Read saved evidence')).toBeTruthy());
  expect(root.textContent).not.toContain('Official source changed for Alder Works');
  expect(reads).toBe(1);
  const local = companyButton('Read saved evidence');
  local.focus();
  local.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
    .toContain(currentSource.excerpt));
  expect(root.textContent).toContain('Showing saved evidence');
  expect(root.textContent).not.toContain('Official source changed for Alder Works');
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
  expect(reads).toBe(2);
});

it('retires the departing exact action immediately and ignores its late answer over a namesake', async () => {
  const settlement = deferred<unknown>();
  const hotelSource = {
    ...source, name: hotelCompany.name, officialDomain: hotelCompany.officialDomain, qualifier: hotelCompany.qualifier,
    sourceUrl: 'https://hotel.example/work', finalUrl: 'https://hotel.example/work',
  };
  const hotelDetail = { ...beforeOfficialCheck, company: hotelCompany, evidence: id(27), original: hotelSource, current: hotelSource };
  const call = vi.fn<Invoke>(async (command, args) => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany, hotelCompany] };
      case 'read_followed_company': return (args?.input as { company: string }).company === hotelCompany.company
        ? hotelDetail : beforeOfficialCheck;
      case 'check_company_official_source': return settlement.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  companyButton('Check official source').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('check_company_official_source',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  companyButton('Go back to the list').click();
  expect(document.activeElement).toBe(root.querySelector(`[data-company-row="${railCompany.company}"]`));
  root.querySelector<HTMLButtonElement>(`[data-company-row="${hotelCompany.company}"]`)!.click();
  await vi.waitFor(() => expectCompanyIdentity(companyButton('Check official source'), hotelCompany, 'Check official source'));
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('retire_company_evidence',
    sourceInput(railCompany, beforeOfficialCheck.evidence)));
  const recovery = root.querySelector<HTMLButtonElement>('[data-company-action="read-saved"]')!;
  expect(recovery.hidden).toBe(true);
  settlement.resolve({ status: 'changed' });
  await new Promise<void>(resolve => setTimeout(resolve, 0));
  expect(root.querySelector('[data-company-action="read-saved"]')).toBe(recovery);
  expect(recovery.hidden).toBe(true);
  expect(root.querySelector('[data-company-source-note]')?.textContent).toBe('');
  expectCompanyIdentity(companyButton('Check official source'), hotelCompany, 'Check official source');
  expect(root.textContent).not.toContain('Official source changed for Alder Works');
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_company')).toHaveLength(2);
  expect(call.mock.calls.filter(([name]) => name === 'retire_company_evidence')).toEqual([
    ['retire_company_evidence', sourceInput(railCompany, beforeOfficialCheck.evidence)],
  ]);
});

it.each(['unavailable', 'wrong_publisher'] as const)('keeps the last successful observation when the check records %s', async checkStatus => {
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck :
        { ...beforeOfficialCheck, evidence: id(26), checkStatus };
      case 'check_company_official_source': return { status: checkStatus };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const button = companyButton('Check official source');
  button.focus();
  button.click();
  const expected = checkStatus === 'unavailable' ? 'Could not verify the official page' : 'Could not confirm the same publisher';
  await vi.waitFor(() => expect(root.textContent).toContain(expected));
  await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent).toContain('Last successful observation'));
  const current = root.querySelector('[data-company-current-source]');
  expect(current?.querySelector('time')?.dateTime).toBe(new Date(source.observedAt * 1000).toISOString());
  expect(current?.textContent).toContain(source.channel.excerpt);
  expect(root.querySelector('[data-company-reason]')?.textContent).toBe(beforeOfficialCheck.reason);
  expect(reads).toBe(2);
});

it.each([null, 'missing-hyphens', '00000000-0000-0000-0000-000000000000'])('holds detail with invalid evidence authority %s', async evidence => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return { ...beforeOfficialCheck, evidence };
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(root.textContent).toContain('The saved company evidence is unavailable.'));
  expect(root.textContent).not.toContain('Check official source');
  expect(root.querySelector('[data-company-reason]')).toBeNull();
});

it('reports an unchanged page at its existing observation date and requires fresh evidence for a later check', async () => {
  let reads = 0;
  let checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck :
        { ...beforeOfficialCheck, evidence: id(26), checkStatus: 'unchanged' };
      case 'check_company_official_source': return ++checks === 1 ? { status: 'unchanged' } : { status: 'unconfirmed' };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const first = companyButton('Check official source');
  first.focus();
  first.click();
  await vi.waitFor(() => expect(root.textContent).toContain('Official source unchanged for Alder Works'));
  const current = root.querySelector('[data-company-current-source]');
  expect(current?.querySelector('time')?.dateTime).toBe(new Date(source.observedAt * 1000).toISOString());
  expect(root.querySelector('[data-company-history]')).toBeNull();
  const next = companyButton('Check official source');
  expect(next).not.toBe(first);
  expect(next.getAttribute('aria-disabled')).not.toBe('true');
  next.click();
  await vi.waitFor(() => expect(companyButton('Read saved evidence')).toBeTruthy());
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toEqual([
    ['check_company_official_source', sourceInput(railCompany, beforeOfficialCheck.evidence)],
    ['check_company_official_source', sourceInput(railCompany, id(26))],
  ]);
  expect(reads).toBe(2);
});

it('treats a contradictory saved reread as unconfirmed and does not replace the previous view', async () => {
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck :
        { ...afterOfficialCheck, checkStatus: 'wrong_publisher' };
      case 'check_company_official_source': return { status: 'changed' };
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  const first = companyButton('Check official source');
  first.focus();
  first.click();
  await vi.waitFor(() => expect(companyButton('Read saved evidence')).toBeTruthy());
  expect(root.textContent).not.toContain('Official source changed for Alder Works');
  expect(root.querySelector('[data-company-current-source]')?.textContent).toContain(source.excerpt);
  expect(reads).toBe(2);
  expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
});

it.each(['nested scroll', 'manual wheel', 'collapsed selection', 'collapsed selection without event', 'stable selection notification'] as const)(
  'uses the exact reading position at check settlement after a %s', async interaction => {
    const settlement = deferred<unknown>();
    let reads = 0;
    const call = vi.fn<Invoke>(async command => {
      switch (command) {
        case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
        case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
        case 'check_company_official_source': return settlement.promise;
        case 'retire_company_evidence': return null;
        default: return nativeCompanyRoute(command);
      }
    });
    await openCompanyDetail(call);
    await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
    const official = companyButton('Check official source');
    const sourcePane = root.querySelector<HTMLElement>('[data-company-current-source]')!;
    const quote = sourcePane.querySelector('blockquote')!;
    const text = quote.firstChild!;
    const selection = document.getSelection()!;
    official.focus();
    selection.collapse(text, 1);
    try {
      official.click();
      await vi.waitFor(() => expect(call).toHaveBeenCalledWith(
        'check_company_official_source', sourceInput(railCompany, beforeOfficialCheck.evidence),
      ));
      if (interaction === 'nested scroll') {
        sourcePane.scrollTop = 42;
        sourcePane.dispatchEvent(new Event('scroll'));
      } else if (interaction === 'manual wheel') {
        sourcePane.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 40 }));
      } else {
        if (interaction !== 'stable selection notification') selection.collapse(text, 2);
        if (interaction !== 'collapsed selection without event') document.dispatchEvent(new Event('selectionchange'));
      }
      settlement.resolve({ status: 'changed' });
      if (interaction === 'stable selection notification') {
        await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
          .toContain(currentSource.excerpt));
        expect(reads).toBe(2);
      } else {
        await vi.waitFor(() => expect(companyButton('View saved result')).toBeTruthy());
        expect(root.querySelector('[data-company-current-source] blockquote')).toBe(quote);
        expect(sourcePane.querySelector('time')?.dateTime).toBe(new Date(source.observedAt * 1000).toISOString());
        expect(document.activeElement).toBe(official);
        expect(selection.anchorNode).toBe(text);
        expect(selection.anchorOffset).toBe(interaction.startsWith('collapsed') ? 2 : 1);
        expect(selection.isCollapsed).toBe(true);
        expect(sourcePane.scrollTop).toBe(interaction === 'nested scroll' ? 42 : 0);
        expect(reads).toBe(1);
      }
      expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
    } finally {
      selection.removeAllRanges();
    }
  },
);

it('keeps an explicit local read after the official check deadline and ignores its late answer', async () => {
  const settlement = deferred<unknown>();
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return ++reads === 1 ? beforeOfficialCheck : afterOfficialCheck;
      case 'check_company_official_source': return settlement.promise;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
  vi.useFakeTimers();
  try {
    const official = companyButton('Check official source');
    official.focus();
    official.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toEqual([
      ['check_company_official_source', sourceInput(railCompany, beforeOfficialCheck.evidence)],
    ]);
    await vi.advanceTimersByTimeAsync(20_001);
    const local = companyButton('Read saved evidence');
    expect(reads).toBe(1);
    local.focus();
    local.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(reads).toBe(2);
    expect(root.querySelector('[data-company-current-source]')?.textContent).toContain(currentSource.excerpt);
    settlement.resolve({ status: 'changed' });
    await vi.advanceTimersByTimeAsync(0);
    expect(root.textContent).toContain('Showing saved evidence');
    expect(root.textContent).not.toContain('Official source changed for Alder Works');
    expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
  } finally {
    vi.useRealTimers();
  }
});

it.each(['displaced valid reread', 'failed reread'] as const)(
  'requires a fresh local history cursor after a %s', async refresh => {
    const displaced = refresh === 'displaced valid reread';
    const passive = deferred<unknown>();
    const olderPage = deferred<unknown>();
    const firstCursor = id(40), overtakingCursor = id(41), recoveredCursor = id(42);
    const earlierRows = Array.from({ length: 20 }, (_, index) => ({
      ...source, observedAt: source.observedAt - index - 1, excerpt: `Saved earlier observation ${index + 1}.`,
    }));
    const first = { ...beforeOfficialCheck, history: earlierRows, more: firstCursor };
    const superseding = { ...afterOfficialCheck, history: earlierRows, more: overtakingCursor };
    const reopened = { ...superseding, evidence: id(43), more: recoveredCursor };
    let reads = 0;
    const call = vi.fn<Invoke>(async (command, args) => {
      switch (command) {
        case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
        case 'read_followed_company': {
          reads++;
          if (reads === 1) return first;
          if (reads === 2) return passive.promise;
          return reopened;
        }
        case 'check_company_official_source': return { status: 'changed' };
        case 'retire_company_evidence': return null;
        case 'read_followed_company_history': {
          const { after } = args!.input as { after: string };
          if (after === firstCursor && displaced) return olderPage.promise;
          if (after === recoveredCursor) return {
            history: [{ ...source, observedAt: source.observedAt - 30, excerpt: 'Next page from the refreshed detail.' }],
            more: null,
          };
          throw new Error('The previous history cursor is obsolete');
        }
        default: return nativeCompanyRoute(command);
      }
    });
    await openCompanyDetail(call);
    await vi.waitFor(() => expect(companyButton('Check official source')).toBeTruthy());
    const previousHistory = root.querySelector<HTMLDetailsElement>('[data-company-history]')!;
    previousHistory.open = true;
    const previousMore = companyButton('Load earlier observations');
    const pageRequests = () => call.mock.calls.filter(([name]) => name === 'read_followed_company_history');
    if (displaced) {
      previousMore.click();
      await vi.waitFor(() => expect(pageRequests()).toHaveLength(1));
    }

    const official = companyButton('Check official source');
    official.focus();
    official.click();
    await vi.waitFor(() => expect(reads).toBe(2));
    expect(previousMore.getAttribute('aria-disabled')).toBe('true');
    const olderQuote = previousHistory.querySelector('blockquote')!;
    const laterFocus = previousHistory.querySelector('summary')!;
    const selection = document.getSelection()!;
    if (displaced) {
      laterFocus.focus();
      const range = document.createRange();
      range.selectNodeContents(olderQuote);
      selection.removeAllRanges();
      selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
    }
    passive.resolve(displaced ? superseding : null);
    const recoveryLabel = displaced ? 'View saved result' : 'Read saved evidence';
    try {
      await vi.waitFor(() => expect(companyButton(recoveryLabel).getAttribute('aria-disabled')).not.toBe('true'));
      expect(previousHistory.isConnected && previousHistory.open).toBe(true);
      expect(previousHistory.querySelector('blockquote')).toBe(olderQuote);
      expect(previousHistory.textContent).toContain(`Use ${recoveryLabel}`);
      if (displaced) {
        expect(document.activeElement).toBe(laterFocus);
        expect(selection.toString()).toBe(earlierRows[0].excerpt);
        olderPage.resolve({
          history: [{ ...source, observedAt: source.observedAt - 25, excerpt: 'Late page from the previous cursor.' }],
          more: null,
        });
        await Promise.resolve();
        await Promise.resolve();
      }
      previousMore.click();
      expect(previousHistory.textContent).not.toContain('Late page from the previous cursor.');
      expect(previousMore.getAttribute('aria-disabled')).toBe('true');
      expect(pageRequests()).toHaveLength(displaced ? 1 : 0);
      expect(reads).toBe(2);
    } finally {
      selection.removeAllRanges();
    }

    const recovery = companyButton(recoveryLabel);
    recovery.focus();
    recovery.click();
    await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
      .toContain(currentSource.excerpt));
    const currentHistory = root.querySelector<HTMLDetailsElement>('[data-company-history]')!;
    expect(currentHistory.open).toBe(true);
    const currentMore = companyButton('Load earlier observations');
    expect(document.activeElement).toBe(currentMore);
    currentMore.click();
    await vi.waitFor(() => expect(currentHistory.textContent).toContain('Next page from the refreshed detail.'));
    expect(pageRequests().at(-1)).toEqual([
      'read_followed_company_history', { input: { entry: id(3), company: railCompany.company, after: recoveredCursor } },
    ]);
    expect(call.mock.calls.filter(([name]) => name === 'check_company_official_source')).toHaveLength(1);
    expect(reads).toBe(3);
  },
);

async function openUnconfirmedCompanyFollow(call: Invoke, reason: string, settled = 'Check this follow') {
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  const url = companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  const reasonField = companyField<HTMLTextAreaElement>('Why you follow', reason);
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).not.toBe('true'));
  const submit = companyButton('Follow company');
  submit.focus();
  submit.click();
  await vi.waitFor(() => expect(companyButton(settled)).toBeTruthy());
  return { url, reasonField };
}

it('retries only with the exact frozen reason and one fresh choice from the original local Check', async () => {
  const reason = '  Vorrei conoscere l’officina.\n';
  const review = id(22), firstChoice = id(61), secondChoice = id(62);
  let submissions = 0, checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'first_review' };
      case 'review_company_source': return { review, goal: goal.title, firstUse: true, source };
      case 'submit_company_follow':
        submissions++;
        if (submissions === 2) throw new Error('No retry response');
        return submissions === 1 ? { status: 'unconfirmed' } : { status: 'saved', company: railCompany };
      case 'check_company_follow': return { status: 'not_saved', retry: ++checks === 1 ? firstChoice : secondChoice };
      case 'read_followed_company': return detail;
      default: return nativeCompanyRoute(command);
    }
  });
  const { url, reasonField } = await openUnconfirmedCompanyFollow(call, reason);
  expect(root.querySelector('[data-company-action="retry"]:not([hidden])')).toBeNull();
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow')).toBeTruthy());
  const retry = companyButton('Retry follow');
  expectCompanyIdentity(retry, railCompany, 'Retry follow');
  expect(document.activeElement).toBe(retry);
  expect(url.readOnly && reasonField.readOnly).toBe(true);
  expect(reasonField.value).toBe(reason);
  expect(root.textContent).toContain('Retry with the same page and reason.');
  expect(root.textContent).toContain('also sets up saved companies');
  const submissionCalls = () => call.mock.calls.filter(([name]) => name === 'submit_company_follow');
  expect(submissionCalls()).toHaveLength(1);
  retry.click();
  retry.click();
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Check this follow')));
  expect(root.querySelector('[data-company-action="retry"]:not([hidden])')).toBeNull();
  expect(submissionCalls()).toHaveLength(2);
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow').getAttribute('aria-disabled')).not.toBe('true'));
  companyButton('Retry follow').click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
  expect(submissionCalls()).toEqual([
    ['submit_company_follow', { input: { entry: id(3), review, reason } }],
    ['submit_company_follow', { input: { entry: id(3), review, reason, retry: firstChoice } }],
    ['submit_company_follow', { input: { entry: id(3), review, reason, retry: secondChoice } }],
  ]);
  expect(call.mock.calls.filter(([name]) => name === 'check_company_follow')).toEqual([
    ['check_company_follow', { input: { entry: id(3), review } }],
    ['check_company_follow', { input: { entry: id(3), review } }],
  ]);
  expect(call.mock.calls.filter(([name]) => name === 'review_company_source')).toHaveLength(1);
});

it('gives the fields back, and offers the same retry again, when a follow waited too long', async () => {
  const review = id(22), choice = id(61), reason = 'Rail opportunities';
  const busy = 'Kareero was still busy with your previous step, so this one was not started. Try again in a moment.';
  let submissions = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review, goal: goal.title, firstUse: false, source };
      case 'submit_company_follow':
        // The native command which never got its turn is rejected with this word.
        if (++submissions === 1 || submissions === 3) throw 'busy';
        return submissions === 2 ? { status: 'unconfirmed' } : { status: 'saved', company: railCompany };
      case 'check_company_follow': return { status: 'not_saved', retry: choice };
      case 'read_followed_company': return detail;
      default: return nativeCompanyRoute(command);
    }
  });
  const { url, reasonField } = await openUnconfirmedCompanyFollow(call, reason, 'Follow company');
  await vi.waitFor(() => expect(root.textContent).toContain(busy));
  expect(url.readOnly || reasonField.readOnly).toBe(false);
  expect(reasonField.value).toBe(reason);
  expect(root.querySelector('[data-company-action="check"]:not([hidden])')).toBeNull();
  expect(document.activeElement).toBe(companyButton('Follow company'));
  companyButton('Follow company').click();
  await vi.waitFor(() => expect(companyButton('Check this follow')).toBeTruthy());
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow')).toBeTruthy());
  companyButton('Retry follow').click();
  await vi.waitFor(() => expect(root.textContent).toContain(busy));
  expect(url.readOnly && reasonField.readOnly).toBe(true);
  expect(document.activeElement).toBe(companyButton('Retry follow'));
  // The retry was not run, so it is still proved that nothing was saved.
  companyButton('Go back to the list').click();
  expect(root.querySelector('[data-company-unsaved-copy]')?.textContent)
    .toBe('Your reason for following and the page address you typed will be cleared.');
  companyButton('Stay here').click();
  // The saved company opens only for a person who is still on the button.
  companyButton('Retry follow').focus();
  companyButton('Retry follow').click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow').slice(2)).toEqual([
    ['submit_company_follow', { input: { entry: id(3), review, reason, retry: choice } }],
    ['submit_company_follow', { input: { entry: id(3), review, reason, retry: choice } }],
  ]);
});

it('withdraws a retry choice when Check supersedes it and preserves the later reading selection', async () => {
  const review = id(22), old = id(61), replacement = id(62);
  const next = deferred<unknown>();
  let checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review, goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow': {
        checks++;
        if (checks === 1) return { status: 'not_saved', retry: old };
        if (checks === 2) return next.promise;
        return { status: 'not_saved', retry: old };
      }
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow')).toBeTruthy());
  const oldRetry = companyButton('Retry follow');
  const check = companyButton('Check this follow');
  check.focus();
  check.click();
  oldRetry.click();
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(1);
  expect(oldRetry.hidden || oldRetry.getAttribute('aria-disabled') === 'true').toBe(true);
  const quote = root.querySelector('[data-company-review] blockquote')!;
  const selected = document.createRange();
  selected.selectNodeContents(quote);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(selected);
  document.dispatchEvent(new Event('selectionchange'));
  next.resolve({ status: 'not_saved', retry: replacement });
  try {
    await vi.waitFor(() => expect(companyButton('Retry follow').getAttribute('aria-disabled')).not.toBe('true'));
    expect(root.querySelector('[data-company-review] blockquote')).toBe(quote);
    expect(selection.toString()).toBe(source.excerpt);
    expect(document.activeElement).toBe(check);
  } finally {
    selection.removeAllRanges();
  }
  check.click();
  await vi.waitFor(() => expect(checks).toBe(3));
  await vi.waitFor(() => expect(check.getAttribute('aria-disabled')).not.toBe('true'));
  expect(root.textContent).not.toContain('Retry with the same page and reason.');
  expect(Array.from(root.querySelectorAll('button')).some(button =>
    button.textContent === 'Retry follow' && !button.hidden && button.getAttribute('aria-disabled') !== 'true',
  )).toBe(false);
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(1);
});

it.each([
  { status: 'not_saved', retry: '00000000-0000-0000-0000-000000000000' },
  { status: 'not_saved', retry: id(61).replaceAll('-', '') },
  { status: 'not_saved', retry: id(61), reason: 'Extra field' },
])('holds a Follow without retry authority after Check returns %j', async reply => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'not_saved', retry: id(62) };
      case 'check_company_follow': return reply;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  expect(root.textContent).toContain('The follow is unconfirmed');
  expect(root.textContent).not.toContain('Retry with the same page and reason.');
  const check = companyButton('Check this follow');
  check.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('check_company_follow', { input: { entry: id(3), review: id(22) } }));
  await vi.waitFor(() => expect(check.getAttribute('aria-disabled')).not.toBe('true'));
  expect(root.textContent).toContain('The follow is unconfirmed');
  expect(root.textContent).not.toContain('Retry with the same page and reason.');
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(1);
});

it.each(['Follow company', 'Check this follow'] as const)(
  'returns the words after %s answers that nothing was saved and saves one company from a new lookup', async answeredBy => {
    const first = id(22), second = id(23);
    let lookups = 0;
    const call = vi.fn<Invoke>(async (command, args) => {
      const review = (args?.input as { review?: string } | undefined)?.review;
      switch (command) {
        case 'read_followed_companies_shelf': return { status: 'empty' };
        case 'review_company_source':
          return { review: ++lookups === 1 ? first : second, goal: goal.title, firstUse: false, source };
        case 'retire_company_review': return null;
        case 'submit_company_follow':
          if (review === second) return { status: 'saved', company: railCompany };
          return answeredBy === 'Follow company' ? { status: 'not_saved', retry: null } : { status: 'unconfirmed' };
        case 'check_company_follow': return { status: 'not_saved', retry: null };
        case 'read_followed_company': return detail;
        default: return nativeCompanyRoute(command);
      }
    });
    const { url, reasonField } = await openUnconfirmedCompanyFollow(call, 'Rail opportunities',
      answeredBy === 'Check this follow' ? answeredBy : 'Look up official source');
    // The activation which asked is still held when focus arrives at the lookup.
    const asked = companyButton(answeredBy === 'Check this follow' ? answeredBy : 'Look up official source');
    if (answeredBy === 'Check this follow') {
      asked.focus();
      asked.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      asked.click();
    }
    await vi.waitFor(() => expect(root.textContent).toContain('Not saved.'));
    expect(root.textContent).not.toContain('unconfirmed');
    const lookup = companyButton('Look up official source');
    expect(document.activeElement).toBe(lookup);
    expect(lookup.getAttribute('aria-disabled')).toBeNull();
    if (answeredBy === 'Check this follow') {
      const repeated = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
      expect(lookup.dispatchEvent(repeated)).toBe(false);
      lookup.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true, cancelable: true }));
    }
    expect(url.readOnly || reasonField.readOnly).toBe(false);
    expect(url.value).toBe(source.sourceUrl);
    expect(reasonField.value).toBe('Rail opportunities');
    expect(root.querySelector('[data-company-review] blockquote')).toBeNull();
    expect(call).toHaveBeenCalledWith('retire_company_review', { input: { entry: id(3), review: first } });
    reasonField.value = 'Their workshop trains people.';
    reasonField.dispatchEvent(new Event('input', { bubbles: true }));
    companyButton('Go back to the list').click();
    expect(document.activeElement?.textContent).toBe('Leave without saving?');
    expect(root.querySelector('[data-company-unsaved-copy]')?.textContent).toBe('Your reason for following and the page address you typed will be cleared.');
    companyButton('Keep writing').click();
    expect(document.activeElement).toBe(reasonField);
    lookup.click();
    await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).toBeNull());
    companyButton('Follow company').focus();
    companyButton('Follow company').click();
    await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason));
    expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow').map(([, args]) => args)).toEqual([
      { input: { entry: id(3), review: first, reason: 'Rail opportunities' } },
      { input: { entry: id(3), review: second, reason: 'Their workshop trains people.' } },
    ]);
  });

it('asks before leaving an unconfirmed follow and keeps it unconfirmed when the person stays', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': throw new Error('No response');
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  const { reasonField } = await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  const back = companyButton('Go back to the list');
  expect(back.getAttribute('aria-disabled')).toBeNull();
  back.click();
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  expect(root.querySelector('[data-company-unsaved-copy]')?.textContent).toContain('If the company was saved');
  // The fields are held for the attempt, so the button does not offer writing.
  expect(() => companyButton('Keep writing')).toThrow();
  companyButton('Stay here').click();
  expect(document.activeElement).toBe(companyButton('Check this follow'));
  expect(reasonField.readOnly).toBe(true);
  expect(root.textContent).toContain('The follow is unconfirmed');
  expect(root.textContent).not.toContain('Not saved.');
  back.click();
  companyButton('Discard reason').click();
  expect(reasonField.isConnected).toBe(false);
  expect(document.activeElement).toBe(companyButton('Follow a company'));
});

it.each([
  ['saved', { status: 'saved', company: railCompany }],
  ['not saved', { status: 'not_saved', retry: null }],
] as const)('keeps an open leaving question true when the follow settles as %s', async (settled, reply) => {
  const answer = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return answer.promise;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities', 'Follow company');
  companyButton('Go back to the list').click();
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  expect(asked.textContent).toContain('This ends Check for this attempt.');
  answer.resolve(reply);
  if (settled === 'saved') {
    await vi.waitFor(() => expect(root.textContent).toContain('Company followed.'));
    expect(asked.hidden).toBe(true);
    expect(document.activeElement).toBe(companyButton('View saved company'));
  } else {
    await vi.waitFor(() => expect(root.textContent).toContain('Not saved.'));
    expect(asked.hidden).toBe(false);
    expect(asked.querySelector('[data-company-unsaved-copy]')?.textContent).toBe('Your reason for following and the page address you typed will be cleared.');
    expect(document.activeElement?.textContent).toBe('Leave without saving?');
  }
});

it.each(['Go back to the list', 'Back to goal'] as const)('asks before %s clears a typed page address alone', async exit => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  const url = companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyButton(exit).click();
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  expect(root.querySelector('[data-company-unsaved-copy]')?.textContent).toBe('The page address you typed will be cleared.');
  companyButton('Keep writing').click();
  expect(document.activeElement).toBe(url);
  expect(url.value).toBe(source.sourceUrl);
  companyButton('Go back to the list').click();
  companyButton('Discard address').click();
  expect(url.isConnected).toBe(false);
  expect(document.activeElement).toBe(companyButton('Follow a company'));
});

it('names what would be cleared while the fields change under an open question', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'empty' };
    return nativeCompanyRoute(command);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  const url = companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyButton('Go back to the list').click();
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  const copy = () => asked.querySelector('[data-company-unsaved-copy]')?.textContent;
  const reason = companyField<HTMLTextAreaElement>('Why you follow', 'Their workshop trains people.');
  expect(copy()).toBe('Your reason for following and the page address you typed will be cleared.');
  expect(companyButton('Discard reason')).toBeTruthy();
  companyField<HTMLInputElement>('Official company page', '');
  expect(copy()).toBe('Your reason for following will be cleared.');
  companyField<HTMLTextAreaElement>('Why you follow', '');
  expect(asked.hidden).toBe(true);
  expect(url.isConnected && reason.isConnected).toBe(true);
});

it('says only what will be cleared once a retry is offered', async () => {
  const answer = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow': return answer.promise;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  companyButton('Check this follow').click();
  companyButton('Go back to the list').click();
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  expect(asked.textContent).toContain('This ends Check for this attempt.');
  answer.resolve({ status: 'not_saved', retry: id(61) });
  await vi.waitFor(() => expect(root.textContent).toContain('Retry with the same page and reason.'));
  expect(asked.hidden).toBe(false);
  expect(asked.querySelector('[data-company-unsaved-copy]')?.textContent).toBe('Your reason for following and the page address you typed will be cleared.');
});

it('no longer says that nothing was saved once a Check or a Retry goes unanswered', async () => {
  const retried = deferred<unknown>();
  let submissions = 0, checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return ++submissions === 1 ? { status: 'unconfirmed' } : retried.promise;
      // The first and third Check prove that nothing was saved; the second gets no answer.
      case 'check_company_follow':
        return ++checks === 2 ? { status: 'unconfirmed' } : { status: 'not_saved', retry: id(60 + checks) };
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  const copy = () => asked.querySelector('[data-company-unsaved-copy]')?.textContent;
  const cleared = 'Your reason for following and the page address you typed will be cleared.';
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow')).toBeTruthy());
  companyButton('Go back to the list').click();
  expect(copy()).toBe(cleared);
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(root.textContent).toContain('The follow is unconfirmed'));
  expect(copy()).toContain('If the company was saved');
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow').getAttribute('aria-disabled')).not.toBe('true'));
  expect(copy()).toBe(cleared);
  companyButton('Retry follow').click();
  await vi.waitFor(() => expect(submissions).toBe(2));
  expect(copy()).toContain('If the company was saved');
  retried.resolve({ status: 'unconfirmed' });
  await vi.waitFor(() => expect(root.textContent).toContain('The follow is unconfirmed'));
  expect(asked.hidden).toBe(false);
  expect(copy()).toContain('If the company was saved');
});

it('still asks for a reason which an already followed company did not record', async () => {
  const answer = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return answer.promise;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  const { reasonField } = await openUnconfirmedCompanyFollow(call, 'Rail opportunities', 'Follow company');
  companyButton('Go back to the list').click();
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  answer.resolve({ status: 'already_followed', company: railCompany });
  await vi.waitFor(() => expect(root.textContent).toContain('Already followed for this goal.'));
  expect(asked.hidden).toBe(false);
  expect(asked.querySelector('[data-company-unsaved-copy]')?.textContent).toBe('Your reason for following and the page address you typed will be cleared.');
  expect(() => companyButton('Keep writing')).toThrow();
  companyButton('Stay here').click();
  expect(document.activeElement).toBe(companyButton('View saved company'));
  companyButton('Go back to the list').click();
  expect(asked.hidden).toBe(false);
  expect(reasonField.isConnected).toBe(true);
  companyButton('Discard reason').click();
  expect(reasonField.isConnected).toBe(false);
  expect(document.activeElement).toBe(companyButton('Follow a company'));
});

it('moves focus to the lookup when the person scrolled while Check found nothing saved', async () => {
  const answer = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow': return answer.promise;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  const check = companyButton('Check this follow');
  check.focus();
  check.click();
  document.dispatchEvent(new Event('wheel'));
  answer.resolve({ status: 'not_saved', retry: null });
  await vi.waitFor(() => expect(root.textContent).toContain('open Followed companies again to see what is saved.'));
  expect(document.activeElement).toBe(companyButton('Look up official source'));
  expect(check.hidden).toBe(true);
});

it('blocks a held activation key when the exact Check moves focus to Retry', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow': return { status: 'not_saved', retry: id(61) };
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  const check = companyButton('Check this follow');
  check.focus();
  check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  check.click(); // The first native keydown would synthesize this click.
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Retry follow')));
  const retry = companyButton('Retry follow');
  const repeated = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
  const released = new KeyboardEvent('keyup', { key: 'Enter', bubbles: true, cancelable: true });
  expect(retry.dispatchEvent(repeated)).toBe(false);
  expect(retry.dispatchEvent(released)).toBe(false);
  expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(1);
  retry.click();
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'submit_company_follow')).toHaveLength(2));
});

it('never offers an original-form retry from a saved-row Check', async () => {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'available', companies: [railCompany] };
      case 'read_followed_company': return detail;
      case 'check_saved_company_follow': return { status: 'not_saved', retry: id(61) };
      default: return nativeCompanyRoute(command);
    }
  });
  await openCompanyDetail(call);
  await vi.waitFor(() => expect(companyButton('Check saved follow')).toBeTruthy());
  companyButton('Check saved follow').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Could not confirm the original follow.'));
  expect(root.querySelector('[data-company-action="retry"]')).toBeNull();
  expect(root.querySelector('[data-company-reason]')?.textContent).toBe(detail.reason);
  expect(call.mock.calls.some(([name]) => name === 'submit_company_follow')).toBe(false);
});

it('reviews employers as a sibling of Direct search and reopens the same query at a fresh first page', async () => {
  const continuation = { offset: 20, seal: 'd'.repeat(64) };
  const refreshed = deferred<{ openings: unknown[]; next: null; unavailableSources: string[] }>();
  const opening = { reference: 'a'.repeat(64), title: 'Earlier search row', employer: 'Exact Works',
    identity: { authority: 'greenhouse', tenant: 'exact-works', postingId: '44' }, verificationId: id(10),
    apiUrl: 'https://boards-api.greenhouse.io/v1/boards/exact-works/jobs/44',
    sourceUrl: 'https://boards.greenhouse.io/exact-works/jobs/44', observedAt: 1760700000,
    responseSha256: 'b'.repeat(64), contentSha256: 'c'.repeat(64), textSha256: 'e'.repeat(64), originGoalLabel: null };
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { entry: string; request?: { terms: string; continuation: unknown } };
    switch (command) {
      case 'open_saved_goal_entry': return { goal, entry: id(2) };
      case 'enter_verified_openings': return input.entry === id(2) ? id(3) : id(7);
      case 'return_from_verified_openings': return id(4);
      case 'enter_followed_companies': return id(5);
      case 'read_followed_companies_shelf': return { status: 'unavailable' };
      case 'return_from_followed_companies': return id(6);
      case 'leave_saved_goal_entry': return null;
      case 'goal_campaign_search':
        if (input.entry === id(7)) return refreshed.promise;
        if (input.request?.continuation) return { openings: [], next: null, unavailableSources: ['employer_unconfirmed'] };
        if (input.request?.terms) return { openings: [opening], next: continuation, unavailableSources: [] };
        return { openings: [], next: null, unavailableSources: [] };
      default: throw new Error(`Unexpected navigation command: ${command}`);
    }
  });
  const control = (label: string) => {
    const matching = [...root.querySelectorAll('button')].find(button => button.textContent === label);
    if (!matching) throw new Error(`Missing control: ${label}`);
    return matching;
  };
  await openSavedGoal(call);
  action('verified-openings').click();
  const input = root.querySelector<HTMLInputElement>('#verified-opening-terms')!;
  input.value = 'Rail electronics';
  input.dispatchEvent(new Event('input'));
  input.form!.requestSubmit();
  await vi.waitFor(() => expect(root.textContent).toContain(opening.title));
  control('Next page of verified openings').click();
  const review = await vi.waitFor(() => control('Review followed companies'));
  review.focus();
  review.click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(root.querySelector('#verified-opening-terms')).toBeNull();
  expect(root.querySelector('#followed-companies-goal')?.textContent).toBe(goal.title);
  expect(root.textContent).not.toContain(opening.employer);
  expect(call).toHaveBeenCalledWith('return_from_verified_openings', entryInput(id(3)));
  expect(call).toHaveBeenCalledWith('enter_followed_companies', entryInput(id(4)));
  expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(5)));
  expect(action('back-from-followed-companies').textContent).toBe('Back to search results');
  action('back-from-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('goal_campaign_search', { input: {
    action: 'current_verified_opening', entry: id(7), request: { action: 'search', terms: 'Rail electronics', continuation: null },
  } }));
  expect(call).toHaveBeenCalledWith('return_from_followed_companies', entryInput(id(5)));
  expect(call).toHaveBeenCalledWith('enter_verified_openings', entryInput(id(6)));
  expect(call.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(1);
  expect(root.querySelector<HTMLInputElement>('#verified-opening-terms')?.value).toBe('Rail electronics');
  expect(root.querySelector('.verified-opening-results li')).toBeNull();
  expect(root.textContent).not.toContain(opening.title);
  refreshed.resolve({ openings: [], next: null, unavailableSources: [] });
  await vi.waitFor(() => expect(root.textContent).toContain('No verified openings match this search.'));
});

const provided = (version: number) => ({
  fileVersionId: id(version), filename: 'My CV.docx', format: 'docx', contentDigest: 'a'.repeat(64),
});

function clickCompany(label: string) {
  const button = [...root.querySelectorAll('button')].find(node => !node.closest('[hidden]') && node.textContent?.trim() === label);
  if (!button) throw new Error('Missing open application control: ' + label);
  button.focus();
  button.click();
  return button;
}

function enableCompanyNotes(marker: unknown = 1, desktop = true) {
  vi.stubGlobal('isTauri', desktop);
  vi.stubGlobal('__KAREERO_APPLICANT_RECORDS__', 1);
  vi.stubGlobal('__KAREERO_PRIVATE_COMPANY_NOTE__', marker);
}

function companyReturn(target: EventTarget, options: KeyboardEventInit = {}, type = 'keydown') {
  return target.dispatchEvent(new KeyboardEvent(type, {
    key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, ...options,
  }));
}

function activateCompanyControlWithReturn(button: HTMLButtonElement) {
  button.focus();
  expect(companyReturn(button)).toBe(true);
  button.click(); // The first native keydown would synthesize this click.
}

function expectEditorReturnHandoff(field: HTMLTextAreaElement) {
  expect(document.activeElement).toBe(field);
  expect(companyReturn(field, { repeat: true })).toBe(false);
  expect(companyReturn(field, {}, 'keyup')).toBe(false);
  expect(companyReturn(field)).toBe(true);
  expect(companyReturn(field, { repeat: true })).toBe(true);
  expect(companyReturn(field, {}, 'keyup')).toBe(true);
}

function pressPrivateNote(label: string) {
  const button = root.querySelector('.private-experience') &&
    [...root.querySelectorAll<HTMLButtonElement>('.private-experience button')].find(item => item.textContent === label);
  if (!button) throw new Error('Missing private note action: ' + label);
  button.focus();
  button.click();
  return button;
}

it('keeps the introduction label and writing area in view when moving from either direction', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    return nativeCompanyRoute(command);
  });
  const filename = 'Application document for the regional services and rail operations programme.docx';
  const documents = [31, 32].map(version => ({ ...provided(version), filename }));
  const visit = vi.fn<Invoke>(async () => ({ status: 'ready', requestId: id(33), head: 0, documents }));
  await openCompanyDetail(call, railCompany, false, false, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  clickCompany('Prepare an open application');
  const editing = await vi.waitFor(() => {
    const section = root.querySelector<HTMLElement>('[data-open-stage="editing"]:not([hidden])');
    expect(section?.querySelector('select')?.options).toHaveLength(3);
    return section!;
  });
  const select = editing.querySelector('select')!;
  const field = editing.querySelector('textarea')!;
  const [label] = Array.from(field.labels!);
  const question = field.closest<HTMLElement>('[data-focus-context]');
  expect(question).not.toBeNull();
  expect([...question!.children]).toEqual([label, field]);
  expect(label.textContent).toBe('Your introduction');
  expect(label.htmlFor).toBe(field.id);
  const help = document.getElementById(field.getAttribute('aria-describedby')!);
  expect(help?.textContent).toBe('Write why you are interested and what you could offer.');
  expect(help?.previousElementSibling).toBe(question);
  const caption = question!.previousElementSibling!;
  let pageTop = 100;
  let height = 180;
  let fieldHeight = 95;
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => pageTop);
  vi.stubGlobal('visualViewport', { offsetTop: 0, get height() { return height; } });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options: ScrollToOptions | number) => {
    if (typeof options !== 'number' && options.top !== undefined) pageTop = options.top;
  });
  vi.spyOn(label, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, 105 - pageTop, 220, 22));
  vi.spyOn(field, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, 140 - pageTop, 220, fieldHeight));
  vi.spyOn(question!, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, 105 - pageTop, 220, 35 + fieldHeight));
  const review = companyButton('Review draft');
  function choose(index: number) {
    select.value = documents[index].fileVersionId;
    select.dispatchEvent(new Event('change', { bubbles: true }));
    expect(caption.textContent).toBe(filename + ' · Version ' + documents[index].fileVersionId);
  }
  select.focus();
  scroll.mockClear();
  choose(0);
  choose(1);
  await Promise.resolve();
  expect(document.activeElement).toBe(select);
  expect(scroll).not.toHaveBeenCalled();

  // jsdom needs the browser's focus move after Tab to be performed explicitly.
  for (const [from, shiftKey, start] of [[select, false, 100], [review, true, 35]] as const) {
    from.focus();
    pageTop = start;
    scroll.mockClear();
    from.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey, bubbles: true }));
    field.focus();
    await Promise.resolve();
    expect(document.activeElement).toBe(field);
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(label.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
    expect(field.getBoundingClientRect().bottom + 6).toBeLessThanOrEqual(height);
  }

  select.focus();
  pageTop = 0;
  height = 125;
  fieldHeight = 320;
  scroll.mockClear();
  field.focus();
  await Promise.resolve();
  expect(scroll).toHaveBeenCalledTimes(1);
  expect(label.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
  expect(field.getBoundingClientRect().top + 35).toBeLessThanOrEqual(height);
  expect(field.getBoundingClientRect().bottom).toBeGreaterThan(height);

  const css = document.createElement('style');
  css.textContent = readFileSync('src/followed-companies.css', 'utf8');
  document.head.append(css);
  try {
    expect(getComputedStyle(field).resize).toBe('vertical');
  } finally {
    css.remove();
  }
  const workspaceCSS = readFileSync('src/styles.css', 'utf8');
  expect(workspaceCSS).toMatch(/textarea:focus-visible[^{]*\{[^}]*outline:\s*3px solid[^}]*outline-offset:\s*3px/);

  companyField<HTMLTextAreaElement>('Your introduction', 'I would contribute to the regional rail programme.');
  field.setSelectionRange(3, 10, 'backward');
  window.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 }));
  pageTop += 45;
  scroll.mockClear();
  window.dispatchEvent(new Event('resize'));
  expect(scroll).not.toHaveBeenCalled();
  expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([3, 10, 'backward']);

  select.focus();
  scroll.mockClear();
  field.focus();
  review.focus();
  await Promise.resolve();
  expect(document.activeElement).toBe(review);
  expect(scroll).not.toHaveBeenCalled();

  clickCompany('Review draft');
  const reviewed = root.querySelector('[data-open-stage="review"]:not([hidden])')!;
  expect(reviewed.querySelector('[data-open-selected]')?.textContent).toBe(caption.textContent);
  expect(reviewed.querySelector('[data-open-text]')?.textContent).toBe(field.value);
  const introduction = field.value;
  clickCompany('Back to editing');
  expect(select.value).toBe(documents[1].fileVersionId);
  expect(caption.textContent).toBe(filename + ' · Version ' + documents[1].fileVersionId);
  expect(field.value).toBe(introduction);
  expect(visit).toHaveBeenCalledTimes(1);
});

it('brings a person without a saved CV to the import and back to the open application', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    return nativeCompanyRoute(command);
  });
  const visit = vi.fn<Invoke>(async (_, args) => (args?.request as { operation: string }).operation === 'history'
    ? { status: 'history', drafts: [], more: null } : { status: 'no_documents' });
  await openCompanyDetail(call, railCompany, false, false, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  const panel = companyButton('Prepare an open application').closest<HTMLElement>('[data-open-application]')!;
  const offer = panel.querySelector<HTMLButtonElement>('[data-open-action="import"]')!;
  expect(offer.hidden).toBe(true);
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(offer.hidden).toBe(false));
  expect(offer.textContent).toBe('Bring in a CV');
  offer.focus(); offer.click();
  const page = () => document.querySelector<HTMLElement>('main:not([hidden])')!;
  await vi.waitFor(() => expect(page().querySelector('h1')?.textContent).toBe('Career documents'));
  [...page().querySelectorAll('button')].find(node => node.textContent === 'Back')!.click();
  await vi.waitFor(() => expect(document.querySelectorAll('main')).toHaveLength(1));
  expect(panel.isConnected).toBe(true);
  expect(document.activeElement).toBe(offer);
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(visit).toHaveBeenCalledTimes(2));
  await vi.waitFor(() => expect(offer.hidden).toBe(false));
  clickCompany('Saved drafts');
  await vi.waitFor(() => expect(panel.querySelector('[data-open-stage="history"]:not([hidden])')).not.toBeNull());
  panel.querySelector<HTMLButtonElement>('[data-open-action="history-back"]')!.click();
  expect(panel.querySelector('[data-open-stage="home"]:not([hidden])')).not.toBeNull();
  expect(offer.hidden).toBe(true);
});

it('reviews the exact private introduction and selected CV in Direct, then checks a lost Save and reads history', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    return nativeCompanyRoute(command);
  });
  const reply = deferred<unknown>();
  const introduction = '  I would help with rail schedules.\n<literal>  ';
  const longName = 'Application document from the freshwater monitoring and community survey ' + 'revision '.repeat(5) + '.docx';
  const docs = [31, 32, 34, 35, 36, 37, 38, 39].map(version => ({ ...provided(version), filename: longName }));
  const requestId = id(33), savedAt = 1_700_000_101;
  const visit = vi.fn<Invoke>(async (command, args) => {
    expect(command).toBe('visit_open_application');
    const req = args?.request as { operation: string };
    if (req.operation === 'prepare') return { status: 'ready', requestId, head: 0, documents: docs };
    if (req.operation === 'save') return reply.promise;
    if (req.operation === 'check') return { status: 'saved', revision: 1, savedAt };
    if (req.operation === 'history') return { status: 'history', drafts: [{ revision: 1, savedAt, introduction,
      document: docs[1], source }], more: null };
    throw new Error('Unsupported request');
  });
  await openCompanyDetail(call, railCompany, true, true, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  expect(visit).not.toHaveBeenCalled();
  const application = companyButton('Prepare an open application').closest<HTMLElement>('[data-open-application]')!;
  const progress = application.querySelector<HTMLElement>('[data-open-status]')!;
  function expectOriginalProgress() {
    expect(application.querySelectorAll('[role="status"]')).toHaveLength(1);
    expect(application.querySelector('[role="status"]')).toBe(progress);
    expect(progress.parentElement).toBe(application);
    expect(progress.previousElementSibling).toBe(application.querySelector('#open-application-heading'));
    expect(progress.nextElementSibling?.getAttribute('data-open-stage')).toBe('home');
    expect(progress.closest('[hidden]')).toBeNull();
    expect(progress.getAttribute('aria-atomic')).toBe('true');
    expect(progress.tabIndex).toBe(-1);
    expect(document.activeElement).not.toBe(progress);
    expect(progress.textContent).not.toContain(detail.reason);
  }
  expectOriginalProgress();
  clickCompany('Prepare an open application');
  expectOriginalProgress();
  expect(progress.textContent).toBe('Checking the official invitation and your CVs…');
  const select = await vi.waitFor(() => {
    const input = root.querySelector<HTMLSelectElement>('[data-open-application] select');
    expect(input?.closest('[hidden]')).toBeNull();
    expect(input?.options).toHaveLength(docs.length + 1);
    return input!;
  });
  const panel = select.closest<HTMLElement>('[data-open-application]')!;
  function activeStage(stage: string, label: string) {
    expect(panel).toBe(application);
    expectOriginalProgress();
    const matches = [...panel.querySelectorAll<HTMLElement>('[data-open-stage]:not([hidden])')];
    expect(matches).toHaveLength(1);
    const active = matches[0];
    expect(active.dataset.openStage).toBe(stage);
    expect(active.tagName === 'SECTION' || active.getAttribute('role') === 'region').toBe(true);
    const heading = document.getElementById(active.getAttribute('aria-labelledby')!);
    expect(heading?.textContent).toBe(label);
    expect(active.contains(heading)).toBe(true);
    expect(active.textContent).not.toContain(detail.reason);
    return active;
  }
  const editing = activeStage('editing', 'Write your introduction');
  expect(progress.textContent).toBe('');
  expect(editing.textContent).toContain(railCompany.officialDomain);
  expect(editing.textContent).toContain(source.channel.destination);
  expect(editing.querySelector('textarea')?.value).toBe('');
  expect(select.multiple).toBe(false);
  expect(select.size).toBeGreaterThan(1);
  expect(select.size).toBeLessThan(select.options.length);
  expect(select.labels?.[0]?.textContent).toBe('Your CV');
  expect(select.selectedOptions).toHaveLength(1);
  expect(select.selectedOptions[0].textContent).toBe('Choose a CV version');
  expect(panel.textContent).toContain(railCompany.qualifier);
  expect(panel.textContent).toContain(goal.title);
  expect(panel.textContent).toContain(source.channel.destination);
  expect(panel.textContent).not.toContain(detail.reason);
  expect(select.value).toBe('');
  expect(Array.from(select.options).slice(1).map(option => option.textContent)).toEqual(
    docs.map(doc => doc.filename + ' · Version ' + doc.fileVersionId));
  select.options[1].value = id(999);
  select.selectedIndex = 1;
  select.dispatchEvent(new Event('change', { bubbles: true }));
  clickCompany('Review draft');
  expect(activeStage('editing', 'Write your introduction')).toBe(editing);
  expect(progress.textContent).toContain('Choose the exact CV version');
  expect(visit).toHaveBeenCalledTimes(1);
  select.options[1].value = docs[0].fileVersionId;
  select.value = docs[1].fileVersionId;
  select.dispatchEvent(new Event('change', { bubbles: true }));
  companyField<HTMLTextAreaElement>('Your introduction', introduction);
  clickCompany('Review draft');
  expect(activeStage('review', 'Review your draft').textContent).toContain(introduction);
  expect(panel.textContent).toContain(introduction);
  expect(panel.querySelector('literal')).toBeNull();
  expect(panel.textContent).toContain(docs[1].fileVersionId);
  expect(visit).toHaveBeenCalledTimes(1);
  clickCompany('Back to editing');
  expect(activeStage('editing', 'Write your introduction')).toBe(editing);
  expect(select.selectedOptions[0].value).toBe(docs[1].fileVersionId);
  expect(panel.querySelector('textarea')?.value).toBe(introduction);
  expect(panel.querySelector('select')?.value).toBe(docs[1].fileVersionId);
  clickCompany('Review draft');
  const save = companyButton('Save draft');
  save.focus();
  const enter = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
  save.dispatchEvent(new KeyboardEvent('keydown', enter));
  save.click();
  const held = new KeyboardEvent('keydown', { ...enter, repeat: true });
  save.dispatchEvent(held);
  expect(held.defaultPrevented).toBe(true);
  save.click();
  save.dispatchEvent(new KeyboardEvent('keyup', enter));
  action('back-from-followed-companies').click();
  expect(panel.isConnected).toBe(true);
  reply.resolve({ status: 'saved', revision: 1, savedAt, alternateFile: docs[0].fileVersionId });
  await vi.waitFor(() => {
    const check = companyButton('Check saved draft');
    expect(check.closest('[hidden]')).toBeNull();
    expect(check.getAttribute('aria-disabled')).not.toBe('true');
  });
  expectOriginalProgress();
  expect(progress.textContent).toContain('Could not confirm whether this draft was saved.');
  expect(panel.textContent).not.toContain('Saved on this device. Nothing sent.');
  expect(companyButton('Open source website').getAttribute('aria-disabled')).toBe('true');
  clickCompany('Check saved draft');
  await vi.waitFor(() => {
    const status = panel.querySelector<HTMLElement>('[data-open-status][role="status"]');
    expect(status?.closest('[hidden]')).toBeNull();
    expect(status?.textContent).toBe('Saved on this device. Nothing sent.');
    expect(activeStage('result', 'Draft result').querySelector('[data-open-result-detail]')?.textContent)
      .toContain('Revision 1 · ');
  });
  clickCompany('Back to company');
  clickCompany('Saved drafts');
  const history = () => panel.querySelector('[data-open-stage="history"]:not([hidden]) [data-open-history]');
  await vi.waitFor(() => expect(history()?.textContent).toContain(introduction));
  expect(activeStage('history', 'Saved drafts').contains(history())).toBe(true);
  expect(history()?.textContent).toContain(docs[1].fileVersionId);
  expect(history()?.textContent).toContain(source.channel.destination);
  const scope = { entry: id(3), evidence: beforeOfficialCheck.evidence };
  const frozen = { requestId, fileVersionId: docs[1].fileVersionId, introduction };
  expect(visit.mock.calls).toEqual([
    ['visit_open_application', { request: { operation: 'prepare', ...scope } }],
    ['visit_open_application', { request: { operation: 'save', ...scope, ...frozen } }],
    ['visit_open_application', { request: { operation: 'check', ...scope, ...frozen } }],
    ['visit_open_application', { request: { operation: 'history', ...scope, before: null } }],
  ]);
  expect(call.mock.calls.map(([command]) => command)).toEqual([
    'open_saved_goal_entry', 'enter_followed_companies', 'read_followed_companies_shelf', 'read_followed_company',
  ]);
});

it.each(['hidden', 'returned'] as const)('leaves a late saved introduction undisclosed when the window was %s', async mode => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return detail;
    return nativeCompanyRoute(command);
  });
  const result = deferred<unknown>();
  const request = vi.fn<Invoke>(() => result.promise);
  await openCompanyDetail(call, railCompany, false, false, request);
  await vi.waitFor(() => expect(companyButton('Saved drafts')).toBeTruthy());
  clickCompany('Saved drafts');
  await vi.waitFor(() => expect(request).toHaveBeenCalledTimes(1));
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  document.dispatchEvent(new Event('visibilitychange'));
  if (mode === 'returned') {
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
  }
  result.resolve({ status: 'history', drafts: [{ revision: 1, savedAt: 1_700_000_101, introduction: 'for my eyes only',
    document: provided(31), source }], more: null });
  await vi.waitFor(() => expect(root.textContent).toContain('Read saved drafts again'));
  expect(root.textContent).not.toContain('for my eyes only');
  hidden.mockReturnValue(false);
  document.dispatchEvent(new Event('visibilitychange'));
  expect(request).toHaveBeenCalledTimes(1);
  clickCompany('Saved drafts');
  await vi.waitFor(() => expect(root.textContent).toContain('for my eyes only'));
  expect(request).toHaveBeenCalledTimes(2);
  hidden.mockRestore();
});

it('keeps draft history available without a current channel and drops a late response after leaving Direct', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return detail;
    return nativeCompanyRoute(command);
  });
  const response = deferred<unknown>();
  const visit = vi.fn<Invoke>(() => response.promise);
  await openCompanyDetail(call, railCompany, false, false, visit);
  await vi.waitFor(() => expect(companyButton('Saved drafts')).toBeTruthy());
  const panel = root.querySelector('[data-open-application]')!;
  const official = root.querySelector('[data-company-current-source]')!;
  expect(panel.nextElementSibling).toBe(official);
  expect(official.querySelector('blockquote')?.textContent).toBe(currentSource.excerpt);
  expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('true');
  expect(companyButton('Saved drafts').getAttribute('aria-disabled')).toBe('false');
  clickCompany('Saved drafts');
  await vi.waitFor(() => expect(visit).toHaveBeenCalledTimes(1));
  action('back-from-followed-companies').click();
  response.resolve({ status: 'history', drafts: [{ revision: 1, savedAt: 1_700_000_101, introduction: 'private late reply',
    document: provided(31), source }], more: null });
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(root.textContent).not.toContain('private late reply');
  expect(document.activeElement).toBe(action('open-followed-companies'));
  expect(visit).toHaveBeenCalledTimes(1);
});

it('describes the empty Saved drafts heading across repeat reads and namesakes', async () => {
  const message = 'No drafts saved for this company and goal.';
  const railWords = 'Synthetic rail introduction kept in its own history.';
  const retiredWords = 'Synthetic private introduction from the retired reply.';
  const late = deferred<unknown>();
  const hotelSource = { ...currentSource, officialDomain: hotelCompany.officialDomain, qualifier: hotelCompany.qualifier,
    sourceUrl: 'https://hotel.example/work', finalUrl: 'https://hotel.example/work' };
  const hotel = { ...detail, company: hotelCompany, evidence: id(27), reason: 'Synthetic hospitality reason',
    original: hotelSource, current: hotelSource, history: [], more: null };
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') return (args?.input as { company: string }).company === hotelCompany.company ? hotel : detail;
    if (command === 'retire_company_evidence') return null;
    return nativeCompanyRoute(command);
  });
  const saved = (introduction: string) => ({ status: 'history', drafts: [{ revision: 1,
    savedAt: 1_700_000_101, introduction, document: provided(31), source }], more: null });
  const emptyHistory = { status: 'history', drafts: [], more: null };
  const elsewhere = deferred<unknown>();
  const replies = [emptyHistory, emptyHistory, elsewhere.promise, saved(railWords), { status: 'unavailable' }, late.promise, emptyHistory];
  const visit = vi.fn<Invoke>(async () => replies.shift());
  const history = () => root.querySelector<HTMLElement>('[data-open-stage="history"]:not([hidden])');
  const key = (control: HTMLButtonElement) => {
    activateCompanyControlWithReturn(control);
    companyReturn(control, {}, 'keyup');
  };
  const scope = (domain: string, focus?: HTMLElement) => {
    const region = history()!;
    expect(region.querySelector('h4')?.textContent).toBe('Saved drafts');
    expect(region.getAttribute('aria-labelledby')).toBe(region.querySelector('h4')?.id);
    expect(region.textContent).toContain(domain);
    expect(region.textContent).toContain(goal.title);
    expect(document.activeElement).toBe(focus ?? region.querySelector('h4'));
    return region;
  };
  const assertEmpty = async (domain: string, focus?: HTMLElement) => {
    await vi.waitFor(() => expect(history()).toBeTruthy());
    const region = scope(domain, focus);
    const heading = region.querySelector('h4')!;
    const description = document.getElementById(heading.getAttribute('aria-describedby') ?? '')!;
    expect(description?.matches('p')).toBe(true);
    expect(region.contains(description)).toBe(true);
    expect(description.textContent).toBe(message);
    expect(description.closest('[aria-live], [role="status"], [hidden], [aria-hidden="true"]')).toBeNull();
    const status = root.querySelector('[data-open-status]')!;
    expect(status.textContent).toBe('');
    expect(status.parentElement?.querySelectorAll('[role="status"]')).toHaveLength(1);
    expect(status.previousElementSibling?.id).toBe('open-application-heading');
    expect(root.textContent?.split(message)).toHaveLength(2);
    expect(region.querySelector('[data-open-history]')?.children).toHaveLength(0);
    return region;
  };
  const back = (region: HTMLElement) => {
    const control = [...region.querySelectorAll('button')].find(item => item.textContent === 'Back to company')!;
    key(control);
    expect(history()).toBeNull();
    expect(region.querySelector('h4')?.hasAttribute('aria-describedby')).toBe(false);
    expect(document.activeElement).toBe(companyButton('Saved drafts'));
    expect(root.textContent).not.toContain(message);
  };
  await openCompanyDetail(call, railCompany, false, false, visit);
  await vi.waitFor(() => expect(companyButton('Saved drafts')).toBeTruthy());
  for (let read = 0; read < 2; read++) {
    key(companyButton('Saved drafts'));
    back(await assertEmpty(railCompany.officialDomain));
  }
  key(companyButton('Saved drafts'));
  await vi.waitFor(() => expect(visit).toHaveBeenCalledTimes(3));
  const laterFocus = companyButton('Go back to the list');
  laterFocus.focus();
  elsewhere.resolve(emptyHistory);
  back(await assertEmpty(railCompany.officialDomain, laterFocus));
  key(companyButton('Saved drafts'));
  await vi.waitFor(() => expect(history()?.textContent).toContain(railWords));
  expect(history()?.querySelector('h4')?.hasAttribute('aria-describedby')).toBe(false);
  expect(root.textContent).not.toContain(message);
  back(scope(railCompany.officialDomain));
  key(companyButton('Saved drafts'));
  await vi.waitFor(() => expect(root.textContent).toContain('The application draft is unavailable.'));
  expect(history()).toBeNull();
  expect(root.textContent).not.toContain(message);
  expect(root.querySelector('[data-open-stage="history"]:not([hidden])')?.textContent ?? '').not.toContain(railWords);

  key(companyButton('Saved drafts'));
  await vi.waitFor(() => expect(visit).toHaveBeenCalledTimes(6));
  expect(root.textContent).toContain('Reading saved drafts');
  expect(root.textContent).not.toContain(message);
  clickCompany('Go back to the list');
  const namesake = root.querySelector<HTMLButtonElement>(`[data-company-row="${hotelCompany.company}"]`)!;
  key(namesake);
  await vi.waitFor(() => expect(companyButton('Saved drafts')).toBeTruthy());
  key(companyButton('Saved drafts'));
  const peer = await assertEmpty(hotelCompany.officialDomain);
  late.resolve(saved(retiredWords));
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(history()).toBe(peer);
  await assertEmpty(hotelCompany.officialDomain);
  expect(root.textContent).not.toMatch(new RegExp(`${railWords}|${retiredWords}`));
  expect(visit.mock.calls).toEqual([...Array(6).fill(detail.evidence), hotel.evidence].map(evidence => [
    'visit_open_application', { request: { operation: 'history', entry: id(3), evidence, before: null } },
  ]));
});

it.each(['invalid review', 'keep working', 'back to editing'] as const)(
  'preserves keyboard ownership after company draft %s', async mode => {
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return beforeOfficialCheck;
      return nativeCompanyRoute(command);
    });
    const document = provided(31);
    const visit = vi.fn<Invoke>(async () => ({ status: 'ready', requestId: id(33), head: 0, documents: [document] }));
    await openCompanyDetail(call, railCompany, false, false, visit);
    await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
    clickCompany('Prepare an open application');
    const select = await vi.waitFor(() => {
      const field = root.querySelector<HTMLSelectElement>('[data-open-application] select');
      expect(field?.closest('[hidden]')).toBeNull();
      return field!;
    });
    select.value = document.fileVersionId;
    select.dispatchEvent(new Event('change', { bubbles: true }));
    const text = mode === 'invalid review' ? '' : 'I would like to discuss the regional rail programme.';
    const field = companyField<HTMLTextAreaElement>('Your introduction', text);
    if (mode === 'keep working') {
      action('back-from-followed-companies').click();
      activateCompanyControlWithReturn(companyButton('Keep working'));
      expectEditorReturnHandoff(field);
    } else if (mode === 'invalid review') {
      activateCompanyControlWithReturn(companyButton('Review draft'));
      expectEditorReturnHandoff(field);
      expect(field.getAttribute('aria-invalid')).toBe('true');
    } else {
      clickCompany('Review draft');
      activateCompanyControlWithReturn(companyButton('Back to editing'));
      const review = companyButton('Review draft');
      expect(root.ownerDocument.activeElement).toBe(review);
      expect(companyReturn(review, { repeat: true })).toBe(false);
      expect(companyReturn(review, {}, 'keyup')).toBe(false);
    }
    expect(select.value).toBe(document.fileVersionId);
    expect(field.value).toBe(text);
    expect(visit).toHaveBeenCalledTimes(1);
  },
);

it('protects dirty review and requires a fresh company detail before preparing the next revision', async () => {
  const next = { ...beforeOfficialCheck, evidence: id(27) };
  let details = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return details++ === 0 ? beforeOfficialCheck : next;
    if (command === 'retire_company_evidence') return null;
    return nativeCompanyRoute(command);
  });
  const doc = provided(31);
  const visit = vi.fn<Invoke>(async (_command, args) => {
    const req = args?.request as { operation: string };
    return req.operation === 'prepare'
      ? { status: 'ready', requestId: id(33), head: 0, documents: [doc] }
      : { status: 'saved', revision: 1, savedAt: 1_700_000_101 };
  });
  const compare = vi.fn<Invoke>(async () => emptyPriorityView);
  await openCompanyDetail(call, railCompany, false, false, visit, compare);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  clickCompany('Prepare an open application');
  const cv = await vi.waitFor(() => {
    const select = root.querySelector<HTMLSelectElement>('[data-open-application] select');
    expect(select?.closest('[hidden]')).toBeNull();
    return select!;
  });
  cv.value = doc.fileVersionId;
  cv.dispatchEvent(new Event('change', { bubbles: true }));
  const words = companyField<HTMLTextAreaElement>('Your introduction', 'Read my earlier contribution.');
  action('back-from-followed-companies').click();
  expect(root.querySelector('#open-discard-heading')?.closest('[hidden]')).toBeNull();
  clickCompany('Keep working');
  expect(document.activeElement).toBe(words);
  expect(words.value).toBe('Read my earlier contribution.');
  clickCompany('Review draft');
  words.value = 'Changed outside the review.';
  clickCompany('Save draft');
  expect(visit.mock.calls).toHaveLength(1);
  clickCompany('Review draft');
  clickCompany('Save draft');
  await vi.waitFor(() => expect(root.textContent).toContain('Saved on this device. Nothing sent.'));
  clickCompany('Back to company');
  expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('true');
  companyButton('Prepare an open application').click();
  expect(visit.mock.calls).toHaveLength(2);
  const former = companyButton('Priorities for this goal');
  expect(former.getAttribute('aria-disabled')).toBe('true');
  former.click();
  expect(compare).not.toHaveBeenCalled();
  clickCompany('Read saved company evidence');
  await vi.waitFor(() => expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('false'));
  const current = companyButton('Priorities for this goal');
  expect(current).not.toBe(former);
  expect(current.getAttribute('aria-disabled')).not.toBe('true');
  clickCompany('Priorities for this goal');
  await vi.waitFor(() => expect(compare).toHaveBeenCalledExactlyOnceWith('visit_company_priorities', {
    request: { operation: 'read', evidence: next.evidence, entry: id(3) },
  }));
  await vi.waitFor(() => companyButton('Set priorities'));
  clickCompany('Back to company');
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(visit.mock.calls).toHaveLength(3));
  expect(visit.mock.calls.at(-1)).toEqual(['visit_open_application', {
    request: { operation: 'prepare', evidence: next.evidence, entry: id(3) },
  }]);
});

it.each(['completed', 'refused', 'late'] as const)('reports a %s saved company refresh as a local read', async completion => {
  const localRead = deferred<unknown>();
  const fresh = { ...beforeOfficialCheck, evidence: id(27) };
  let details = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') {
      details += 1;
      return details === 1 ? beforeOfficialCheck : details === 2 ? localRead.promise : fresh;
    }
    if (command === 'retire_company_evidence') return null;
    return nativeCompanyRoute(command);
  });
  const first = provided(31), second = provided(32), firstWords = 'Original private introduction.';
  const visit = vi.fn<Invoke>(async (_command, args) => {
    const req = args?.request as { operation: string };
    if (req.operation === 'prepare') return { status: 'ready', requestId: details === 1 ? id(33) : id(34),
      head: details === 1 ? 0 : 1, documents: [first, second] };
    if (req.operation === 'save') return { status: 'saved', revision: 1, savedAt: 1_700_000_101 };
    if (req.operation === 'history') return { status: 'history', drafts: [{ revision: 1, savedAt: 1_700_000_101,
      introduction: firstWords, document: first, source }], more: null };
    throw new Error('Unsupported request');
  });
  await openCompanyDetail(call, railCompany, true, true, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  clickCompany('Prepare an open application');
  async function pick(file: typeof first) {
    await vi.waitFor(() => expect(root.querySelector('[data-open-application] select')?.closest('[hidden]')).toBeNull());
    const select = root.querySelector<HTMLSelectElement>('[data-open-application] select')!;
    select.value = file.fileVersionId;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }
  await pick(first);
  companyField<HTMLTextAreaElement>('Your introduction', firstWords);
  clickCompany('Review draft');
  clickCompany('Save draft');
  await vi.waitFor(() => expect(root.textContent).toContain('Saved on this device. Nothing sent.'));
  clickCompany('Back to company');
  const heading = root.querySelector('#company-detail-heading');
  const status = root.querySelector('[data-company-note]');
  const sourceNotice = root.querySelector('[data-company-source-note]');
  const sourceBefore = sourceNotice?.textContent;
  const refresh = companyButton('Read saved company evidence');
  clickCompany('Read saved company evidence');
  expect(status?.textContent).toBe('Reading saved company evidence…');
  expect(refresh.getAttribute('aria-disabled')).toBe('true');
  companyButton('Prepare an open application').click();
  expect(visit.mock.calls).toHaveLength(2);
  if (completion === 'late') {
    clickCompany('Go back to the list');
    const focus = document.activeElement;
    localRead.resolve(fresh);
    await vi.waitFor(() => expect(call.mock.calls.some(([name, args]) =>
      name === 'retire_company_evidence' && JSON.stringify(args).includes(fresh.evidence))).toBe(true));
    expect(document.activeElement).toBe(focus);
    expect(root.querySelector('#company-detail-heading')).toBeNull();
    return;
  }
  localRead.resolve(completion === 'refused' ? null : fresh);
  if (completion === 'refused') {
    await vi.waitFor(() => expect(status?.textContent).toMatch(/could not read the saved company evidence/i));
    expect(document.activeElement).toBe(refresh);
    expect(refresh.hasAttribute('aria-disabled')).toBe(false);
    expect(refresh.disabled).toBe(false);
    expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('true');
    clickCompany('Read saved company evidence');
  }
  await vi.waitFor(() => expect(status?.textContent).toContain('Saved company evidence refreshed for'));
  expect(root.querySelector('[data-company-note]')).toBe(status);
  expect(status?.textContent).toContain(railCompany.qualifier);
  expect(sourceNotice?.textContent).toBe(sourceBefore);
  expect(refresh.isConnected).toBe(false);
  expect(document.activeElement).toBe(heading);
  expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('false');
  clickCompany('Saved drafts');
  await vi.waitFor(() => expect(root.textContent).toContain(firstWords));
  expect(root.textContent).toContain(first.fileVersionId);
  clickCompany('Back to company');
  clickCompany('Prepare an open application');
  await pick(second);
  expect(root.querySelector<HTMLSelectElement>('[data-open-application] select')?.value).toBe(second.fileVersionId);
  expect(visit.mock.calls.filter(([, args]) => (args?.request as { operation: string }).operation === 'save')).toHaveLength(1);
  expect(call.mock.calls.some(([name]) => name === 'check_company_official_source' || name === 'visit_company_note')).toBe(false);
});

async function openNoteWhileReturnIsHeld(text: string | null, code: 'Enter' | 'NumpadEnter') {
  enableCompanyNotes();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') return { status: 'ready', editor: id(451), text };
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  const opener = await vi.waitFor(() => companyButton(text === null ? 'Add note' : 'Edit note'));
  const key = (target: EventTarget, options: KeyboardEventInit = {}, type = 'keydown') =>
    target.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code, bubbles: true, cancelable: true, ...options }));
  opener.focus();
  expect(key(opener)).toBe(true);
  opener.click(); // The first native keydown would synthesize this click.
  const field = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
  expect(document.activeElement).toBe(field);
  expect(opener.isConnected).toBe(false);
  return { field, key, call };
}

it.each([
  [null, 'Enter'], [null, 'NumpadEnter'], ['An existing private note.', 'Enter'],
  ['An existing private note.', 'NumpadEnter'],
] as const)('protects the replacement private note during held Return (%s, %s)', async (text, code) => {
  const { field, key, call } = await openNoteWhileReturnIsHeld(text, code);
  const position = text === null ? 0 : 2;
  field.setSelectionRange(position, position);
  const insertLine = (repeat: boolean) => {
    const allowed = key(field, { repeat });
    // jsdom does not implement the textarea keyboard default action.
    if (allowed) {
      field.setRangeText('\n', field.selectionStart, field.selectionEnd, 'end');
      field.dispatchEvent(new Event('input', { bubbles: true }));
    }
    return allowed;
  };
  expect(insertLine(true)).toBe(false);
  expect(field.value).toBe(text ?? '');
  expect(field.selectionStart).toBe(position);
  expect(field.selectionEnd).toBe(position);
  expect(document.activeElement).toBe(field);
  const alternate = code === 'Enter' ? 'NumpadEnter' : 'Enter';
  expect(key(field, { code: alternate, repeat: true })).toBe(true);
  expect(key(field, { code: alternate }, 'keyup')).toBe(true);
  expect(key(field, { repeat: true, isComposing: true })).toBe(true);
  expect(key(field, { key: ' ', code: 'Space', repeat: true })).toBe(true);
  expect(insertLine(true)).toBe(false);
  expect(key(field, {}, 'keyup')).toBe(false);
  expect(insertLine(false)).toBe(true);
  expect(insertLine(true)).toBe(true);
  expect(key(field, {}, 'keyup')).toBe(true);
  expect(field.value).toBe((text ?? '').slice(0, position) + '\n\n' + (text ?? '').slice(position));
  expect(call.mock.calls.filter(([command]) => command === 'visit_company_note')).toHaveLength(1);
});

it.each(['Enter', 'NumpadEnter'] as const)('retires only the matching composed Return release (%s)', async code => {
  const { field, key } = await openNoteWhileReturnIsHeld(null, code);
  const alternate = code === 'Enter' ? 'NumpadEnter' : 'Enter';
  expect(key(field, { key: 'Process', code: alternate, isComposing: true }, 'keyup')).toBe(true);
  expect(key(field, { repeat: true })).toBe(false);
  expect(key(field, { key: 'Process', isComposing: true }, 'keyup')).toBe(true);
  expect(key(field)).toBe(true);
  expect(key(field, { repeat: true })).toBe(true);
  expect(key(field, {}, 'keyup')).toBe(true);
});

it.each(['field focus loss', 'window blur', 'hidden document', 'dispose'] as const)(
  'retires the replacement note guard on %s', async boundary => {
    const { field, key } = await openNoteWhileReturnIsHeld(null, 'Enter');
    const unrelated = document.createElement('textarea');
    root.append(unrelated);
    if (boundary === 'field focus loss') {
      unrelated.focus();
      expect(key(unrelated, { repeat: true })).toBe(true);
      field.focus();
      expect(key(field, { repeat: true })).toBe(true);
      expect(key(field, {}, 'keyup')).toBe(false);
    } else {
      if (boundary === 'window blur') window.dispatchEvent(new Event('blur'));
      if (boundary === 'hidden document') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange'));
        hidden.mockReturnValue(false);
      }
      if (boundary === 'dispose') {
        dispose?.();
        dispose = undefined;
        root.append(field);
        field.focus();
      }
      expect(key(field, { repeat: true })).toBe(true);
      expect(key(field, {}, 'keyup')).toBe(true);
    }
    expect(field.value).toBe('');
  },
);

it.each(['locally invalid', 'held reply', 'released before reply'] as const)(
  'keeps the original note Save press separate after %s', async mode => {
    enableCompanyNotes();
    const response = deferred<unknown>();
    const call = vi.fn<Invoke>(async (command, args) => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return beforeOfficialCheck;
      if (command === 'visit_company_note') {
        const input = args?.input as { action: string };
        if (input.action === 'save') return response.promise;
        return { status: 'ready', editor: id(451), text: null };
      }
      return nativeCompanyRoute(command);
    });
    await openCompanyDetail(call, railCompany, false);
    await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
    pressPrivateNote('Open private note');
    const add = await vi.waitFor(() => companyButton('Add note'));
    add.click();
    const text = mode === 'locally invalid' ? ' ' : 'Original draft for the rail employer.';
    const initial = companyField<HTMLTextAreaElement>('Your private note', text);
    const save = companyButton('Save note');
    activateCompanyControlWithReturn(save);
    if (mode !== 'locally invalid') {
      await vi.waitFor(() => expect(initial.readOnly).toBe(true));
      if (mode === 'released before reply') expect(companyReturn(save, {}, 'keyup')).toBe(true);
      response.resolve({ status: 'invalid' });
      await vi.waitFor(() => expect(root.querySelector('.private-experience-status')?.textContent)
        .toContain('The note could not be saved.'));
    }
    const field = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
    expect(field.value).toBe(text);
    expect(document.activeElement).toBe(field);
    if (mode === 'released before reply') {
      expect(companyReturn(field)).toBe(true);
      expect(companyReturn(field, { repeat: true })).toBe(true);
      expect(companyReturn(field, {}, 'keyup')).toBe(true);
    } else {
      expectEditorReturnHandoff(field);
    }
    expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toHaveLength(mode === 'locally invalid' ? 1 : 2);
  },
);

async function openNoteForHeldSave() {
  enableCompanyNotes();
  const text = 'Retain these original draft words.';
  const saveReply = deferred<unknown>();
  const renewal = deferred<unknown>();
  const actions: string[] = [];
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      actions.push(input.action);
      if (actions.length === 1) return { status: 'ready', editor: id(451), text: null };
      if (input.action === 'save') return saveReply.promise;
      return renewal.promise;
    }
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', text);
  return { text, field, saveReply, renewal, actions, save: companyButton('Save note') };
}

// Neither a second press of the busy button nor Control moves anything.
const stillKeys: [string, KeyboardEventInit][] = [
  ['a second Return', {}], ['Control', { key: 'Control', code: 'ControlLeft' }],
];

it.each(stillKeys)('moves focus on after an ordinary note Save despite %s', async (_, keys) => {
  const { saveReply, save, field } = await openNoteForHeldSave();
  activateCompanyControlWithReturn(save);
  await vi.waitFor(() => expect(field.readOnly).toBe(true));
  companyReturn(save, {}, 'keyup');
  if (companyReturn(save, keys) && !keys.key) save.click();
  saveReply.resolve({ status: 'recorded', editor: id(452) });
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Edit note')));
});

it.each(stillKeys.flatMap(([name, keys]) => ['the pressed button', 'Close private note']
  .map(on => [name, on, keys] as const)))(
  'moves focus on after a note set up despite %s on %s', async (_, on, keys) => {
    enableCompanyNotes();
    const reply = deferred<unknown>();
    const call = vi.fn<Invoke>(async (command, args) => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return beforeOfficialCheck;
      if (command === 'visit_company_note') {
        return (args?.input as { action: string }).action === 'set-up'
          ? reply.promise : { status: 'set-up-again' };
      }
      return nativeCompanyRoute(command);
    });
    await openCompanyDetail(call, railCompany, false);
    await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
    pressPrivateNote('Open private note');
    await vi.waitFor(() => expect(companyButton('Set up private notes again')).toBeTruthy());
    const button = pressPrivateNote('Set up private notes again');
    let pressed = button;
    if (on === 'Close private note') {
      pressed = companyButton('Close private note');
      pressed.focus();
    }
    if (companyReturn(pressed, keys) && !keys.key) pressed.click();
    reply.resolve({ status: 'ready', editor: id(451), text: null });
    await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Add note')));
    expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toHaveLength(2);
  },
);

it.each(['original submitter', 'canceled click and different submitter'] as const)(
  'binds the note Save across a native click checkpoint only for the %s', async mode => {
    const { text, field, saveReply, actions, save } = await openNoteForHeldSave();
    const form = field.form!;
    const original = mode === 'original submitter';
    const submitter = original ? save : document.createElement('button');
    if (!original) {
      submitter.type = 'submit';
      form.append(submitter);
      save.addEventListener('click', event => event.preventDefault(), { once: true });
    }
    save.focus();
    expect(companyReturn(save)).toBe(true);
    // jsdom runs click and its default submission in one stack. Separate the
    // stages so the click listener can reach the browser's microtask checkpoint.
    if (original) save.type = 'button';
    save.click();
    save.type = 'submit';
    await Promise.resolve();
    expect(actions).toEqual(['open-company']);
    form.dispatchEvent(new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter }));
    await vi.waitFor(() => expect(actions).toEqual(['open-company', 'save']));
    expect(field.readOnly).toBe(true);
    saveReply.resolve({ status: 'invalid' });
    await vi.waitFor(() => expect(root.querySelector('.private-experience-status')?.textContent)
      .toContain('The note could not be saved.'));
    const editor = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
    expect(editor.value).toBe(text);
    expect(document.activeElement).toBe(editor);
    if (original) expectEditorReturnHandoff(editor);
    else {
      expect(companyReturn(editor, { repeat: true })).toBe(true);
      expect(companyReturn(editor, {}, 'keyup')).toBe(false);
    }
  },
);

it.each([
  ['Enter', false], ['NumpadEnter', false], ['Enter', true], ['NumpadEnter', true],
] as const)('keeps delayed note Save paired with %s when composition releases its match: %s', async (code, matching) => {
  const { field, saveReply, actions, save } = await openNoteForHeldSave();
  save.focus();
  expect(companyReturn(save, { code })).toBe(true);
  save.click();
  expect(field.readOnly).toBe(true);
  const alternate = code === 'Enter' ? 'NumpadEnter' : 'Enter';
  expect(companyReturn(save, { key: 'Process', code: alternate, isComposing: true }, 'keyup')).toBe(true);
  if (matching) expect(companyReturn(save, { key: 'Process', code, isComposing: true }, 'keyup')).toBe(true);
  saveReply.resolve({ status: 'invalid' });
  await vi.waitFor(() => expect(root.querySelector('.private-experience-status')?.textContent)
    .toContain('The note could not be saved.'));
  const editor = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
  expect(document.activeElement).toBe(editor);
  if (!matching) {
    expect(companyReturn(editor, { code, repeat: true })).toBe(false);
    expect(companyReturn(editor, { code }, 'keyup')).toBe(false);
  }
  expect(companyReturn(editor, { code })).toBe(true);
  expect(companyReturn(editor, { code, repeat: true })).toBe(true);
  expect(companyReturn(editor, { code }, 'keyup')).toBe(true);
  expect(actions).toEqual(['open-company', 'save']);
});

it.each([
  ['conflict', 'held'], ['unavailable', 'held'], ['conflict', 'released'], ['unavailable', 'interrupted'],
] as const)('keeps the original draft after %s with Read current note %s', async (outcome, ownership) => {
  const { text, saveReply, renewal, actions, save } = await openNoteForHeldSave();
  save.focus();
  save.click();
  saveReply.resolve({ status: outcome });
  const read = await vi.waitFor(() => companyButton('Read current note'));
  activateCompanyControlWithReturn(read);
  await vi.waitFor(() => expect(actions).toEqual(['open-company', 'save', 'open-company']));
  const outside = companyButton('Go back to the list');
  if (ownership === 'released') expect(companyReturn(read, {}, 'keyup')).toBe(true);
  if (ownership === 'interrupted') outside.focus();
  renewal.resolve({ status: 'ready', editor: id(452), text: 'Updated saved note.' });
  const field = await vi.waitFor(() => {
    const editor = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
    expect(editor?.value).toBe(text);
    return editor;
  });
  if (ownership === 'held') expectEditorReturnHandoff(field);
  else {
    if (ownership === 'interrupted') {
      expect(document.activeElement).toBe(outside);
      field.focus();
      expect(companyReturn(field, { repeat: true })).toBe(true);
      expect(companyReturn(field, {}, 'keyup')).toBe(false);
    } else expect(document.activeElement).toBe(field);
    expect(companyReturn(field)).toBe(true);
    expect(companyReturn(field, { repeat: true })).toBe(true);
    expect(companyReturn(field, {}, 'keyup')).toBe(true);
  }
  expect(field.value).toBe(text);
  expect(root.querySelector('.private-experience-latest')?.textContent).toContain('Updated saved note.');
});

it.each(['save', 'check'] as const)('retires the ordinary private company note after a stale %s', async loss => {
  enableCompanyNotes();
  const text = 'Private text belonging to the original company';
  const actions: string[] = [];
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      actions.push(input.action);
      if (input.action === 'open-company') return { status: 'ready', editor: id(451), text: null };
      if (input.action === loss) throw 'stale_parent';
      throw 'unavailable';
    }
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  companyField<HTMLTextAreaElement>('Your private note', text);
  pressPrivateNote('Save note');
  if (loss === 'check') {
    await vi.waitFor(() => expect(companyButton('Check')).toBeTruthy());
    pressPrivateNote('Check');
  }
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(root.querySelector('.private-experience')).toBeNull();
  expect(root.querySelector('[data-company-current-source]')).toBeNull();
  expect(root.textContent).not.toContain(text);
  // The page says that the typed note is gone, and focus lands on that.
  expect(closedNote()).toBe('Kareero can no longer show this company. Kareero could not confirm the change to your '
    + 'private note and removed what you typed from this page. Open this goal again to continue.');
  expect(document.activeElement).toBe(root.querySelector('[data-company-closed-note]'));
  expect(actions).toEqual(loss === 'save' ? ['open-company', 'save'] : ['open-company', 'save', 'check']);
});

it('opens an ordinary private note on Direct only by choice and checks the exact lost save', async () => {
  enableCompanyNotes();
  const text = '  Private rail note.\n<literal>  ';
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string; editor?: string };
      if (input.action === 'open-company') return { status: 'ready', editor: id(401), text: null };
      if (input.action === 'save') return { status: 'not-confirmed' };
      if (input.action === 'check') return { status: 'ready', editor: id(402), text };
      if (input.action === 'remove') return { status: 'recorded', editor: id(403) };
    }
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  expect(root.querySelector('.private-experience-employer')?.textContent).toBe('Alder Works · alder.example · Rail');
  expect(root.querySelector('[data-company-exclusion-action]')).toBeNull();
  const requests = () => call.mock.calls.filter(([name]) => name === 'visit_company_note');
  expect(requests()).toEqual([]);
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', text);
  expect(document.activeElement).toBe(field);
  action('back-from-followed-companies').click();
  expect(root.textContent).toContain('Discard your unsaved note changes?');
  pressPrivateNote('Keep editing');
  expect(root.querySelector<HTMLTextAreaElement>('.private-experience textarea')?.value).toBe(text);
  pressPrivateNote('Save note');
  await vi.waitFor(() => expect(companyButton('Check')).toBeTruthy());
  action('back-from-followed-companies').click();
  expect(root.textContent).toContain('Leave without checking this note change?');
  pressPrivateNote('Stay here');
  pressPrivateNote('Check');
  await vi.waitFor(() => expect(root.querySelector('.private-experience-text')?.textContent).toBe(text));
  expect(root.querySelector('.private-experience literal')).toBeNull();
  for (const live of root.querySelectorAll('[role=status], [aria-live]')) expect(live.textContent).not.toContain(text);
  expect(call.mock.calls.filter(([name, args]) => name !== 'visit_company_note' && JSON.stringify(args ?? {}).includes('Private rail note'))).toEqual([]);
  pressPrivateNote('Remove note');
  pressPrivateNote('Cancel');
  expect(requests()).toHaveLength(3);
  pressPrivateNote('Remove note');
  pressPrivateNote('Confirm removal');
  await vi.waitFor(() => expect(root.textContent).toContain('Private note removed.'));
  pressPrivateNote('Close private note');
  expect(document.activeElement).toBe(companyButton('Open private note'));
  const entry = id(3);
  expect(requests()).toEqual([
    ['visit_company_note', { input: { entry, action: 'open-company', evidence: beforeOfficialCheck.evidence } }],
    ['visit_company_note', { input: { entry, action: 'save', editor: id(401), location: 'company', text } }],
    ['visit_company_note', { input: { entry, action: 'check', editor: id(401), location: 'company' } }],
    ['visit_company_note', { input: { entry, action: 'remove', editor: id(402), location: 'company' } }],
  ]);
});

it.each([['changed', 1, true], ['unavailable', 1, true], ['wrong_publisher', 1, true],
  [undefined, 1, true], ['confirmed', '1', true], ['confirmed', 1, false]] as const)(
  'holds the ordinary note at source %s, capability %s, desktop %s', async (checkStatus, marker, desktop) => {
    enableCompanyNotes(marker, desktop);
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return { ...beforeOfficialCheck, checkStatus };
      return nativeCompanyRoute(command);
    });
    await openCompanyDetail(call, railCompany, false);
    await vi.waitFor(() => expect(call.mock.calls.some(([name]) => name === 'read_followed_company')).toBe(true));
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(root.querySelector('.private-experience')).toBeNull();
    expect(call.mock.calls.some(([name]) => name.includes('note') || name === 'visit_private_experience')).toBe(false);
  });

it('publishes the company shelf and details only after the current keyboard arrival and owned data are ready', async () => {
  enableCompanyNotes();
  const shelfReply = deferred<unknown>();
  const detailReply = deferred<unknown>();
  const noteReply = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return shelfReply.promise;
    if (command === 'read_followed_company') return detailReply.promise;
    if (command === 'visit_company_note') return noteReply.promise;
    return nativeCompanyRoute(command);
  });
  await openSavedGoal(call);
  const opener = action('open-followed-companies');
  opener.focus();
  opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  opener.click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('read_followed_companies_shelf', entryInput(id(3))));
  const shelf = root.querySelector('.followed-companies')!;
  expect(shelf.getAttribute('aria-busy')).toBe('true');
  expect(shelf.querySelector('[data-company-row]')).toBeNull();

  shelfReply.resolve({ status: 'available', companies: [railCompany] });
  await Promise.resolve();
  await Promise.resolve();
  expect(shelf.getAttribute('aria-busy')).toBe('true');
  expect(document.activeElement).toBe(opener);
  opener.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(shelf.getAttribute('aria-busy')).not.toBe('true'));
  const company = shelf.querySelector<HTMLButtonElement>(`[data-company-row="${railCompany.company}"]`)!;
  expect(company.textContent).toContain(railCompany.officialDomain);
  expect(opener.isConnected).toBe(false);
  expect(document.activeElement).toBe(root.querySelector('#followed-companies-heading'));

  company.click();
  const detail = shelf.querySelector('.company-pane')!;
  expect(detail.getAttribute('aria-busy')).toBe('true');
  const labelledBy = detail.getAttribute('aria-labelledby');
  const name = labelledBy ? document.getElementById(labelledBy)?.textContent : detail.getAttribute('aria-label');
  expect(name).toBe('Saved company details');
  expect([...detail.querySelectorAll('button')].some(button => button.textContent === 'Open private note')).toBe(false);
  const back = companyButton('Go back to the list');
  back.focus();
  detailReply.resolve(beforeOfficialCheck);
  await vi.waitFor(() => expect(detail.getAttribute('aria-busy')).not.toBe('true'));
  expect(document.activeElement).toBe(back);
  expect(detail.textContent).toContain(railCompany.officialDomain);
  expect(detail.textContent).toContain('Original source confirmed.');
  expect(detail.querySelector('[data-company-note]')?.textContent)
    .toBe('Saved details for Alder Works · alder.example · Rail.');
  expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toHaveLength(0);

  pressPrivateNote('Open private note');
  const note = detail.querySelector('.private-experience')!;
  const noteLabel = note.getAttribute('aria-labelledby');
  expect(noteLabel ? document.getElementById(noteLabel)?.textContent : note.getAttribute('aria-label')).toBe('Private note');
  expect(note.getAttribute('aria-busy')).toBe('true');
  expect(note.querySelector('textarea')).toBeNull();
  noteReply.resolve({ status: 'ready', editor: id(405), text: null });
  await vi.waitFor(() => expect(note.getAttribute('aria-busy')).not.toBe('true'));
  expect(companyButton('Add note')).toBeTruthy();
  expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toEqual([
    ['visit_company_note', { input: { entry: id(3), action: 'open-company', evidence: beforeOfficialCheck.evidence } }],
  ]);
});

it.each(['hidden and returned', 'a same-name company'] as const)(
  'does not disclose an old ordinary private note after %s replaces its open', async loss => {
    enableCompanyNotes();
    const response = deferred<unknown>();
    const hotel = { ...hotelCompany, officialDomain: railCompany.officialDomain };
    const hotelSource = { ...source, officialDomain: hotel.officialDomain, qualifier: hotel.qualifier };
    const hotelEvidence = id(404);
    const call = vi.fn<Invoke>(async (command, args) => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotel] };
      if (command === 'read_followed_company') return (args?.input as { company: string }).company === railCompany.company
        ? beforeOfficialCheck : { ...beforeOfficialCheck, company: hotel, evidence: hotelEvidence, current: hotelSource, original: hotelSource };
      if (command === 'visit_company_note') return (args?.input as { evidence: string }).evidence === hotelEvidence
        ? { status: 'ready', editor: id(405), text: 'Hospitality note' } : response.promise;
      return nativeCompanyRoute(command);
    });
    await openCompanyDetail(call, railCompany, false);
    await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
    pressPrivateNote('Open private note');
    await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toHaveLength(1));
    if (loss === 'hidden and returned') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      try { document.dispatchEvent(new Event('visibilitychange')); }
      finally { hidden.mockRestore(); }
      document.dispatchEvent(new Event('visibilitychange'));
      companyButton('Go back to the list').focus();
    } else {
      companyButton('Go back to the list').click();
      root.querySelector<HTMLButtonElement>(`[data-company-row="${hotel.company}"]`)!.click();
      await vi.waitFor(() => expect(root.querySelector('.private-experience-employer')?.textContent).toContain('Hospitality'));
      pressPrivateNote('Open private note');
      await vi.waitFor(() => expect(root.textContent).toContain('Hospitality note'));
      pressPrivateNote('Edit note');
      const field = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
      expect(document.activeElement).toBe(field);
      expect(field.value).toBe('Hospitality note');
      expect(field.labels?.[0].htmlFor).toBe(field.id);
      expect(field.getAttribute('aria-describedby')?.split(/\s+/)
        .map(id => document.getElementById(id)?.textContent)).toEqual([
        'Alder Works · alder.example · Hospitality',
        'Only you see this note. Saving it has no effect on searches.',
      ]);
    }
    response.resolve({ status: 'ready', editor: id(406), text: 'Private old rail note' });
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(root.textContent).not.toContain('Private old rail note');
    if (loss === 'hidden and returned') expect(document.activeElement).toBe(companyButton('Go back to the list'));
  });

it.each([
  { outcome: 'recorded', delayed: false, status: 'Private note saved.', next: 'Edit note' },
  { outcome: 'recorded', delayed: true, status: 'Private note saved.', next: 'Edit note' },
  { outcome: 'invalid', delayed: true, status: 'The note could not be saved. Check its length and use plain text.', next: 'Save note' },
  { outcome: 'conflict', delayed: true, status: 'The private note changed. Read the current note before making another change.', next: 'Read current note' },
  { outcome: 'unavailable', delayed: true, status: 'The private note is unavailable.', next: 'Read current note' },
  { outcome: 'lost', delayed: true, status: 'The change is not confirmed. Check the current note.', next: 'Check' },
] as const)('announces one ordinary note outcome after $outcome (delayed: $delayed)', async ({ outcome, delayed, status, next }) => {
  enableCompanyNotes();
  // This is private note text, never evidence of a successful Save.
  const text = 'Private note saved.';
  const editor = id(414);
  const response = deferred<unknown>();
  const result = outcome === 'recorded' ? { status: outcome, editor: id(415) } : { status: outcome };
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      if (input.action === 'open-company') return { status: 'ready', editor, text: null };
      if (input.action === 'save') {
        if (!delayed) return result;
        const reply = await response.promise;
        if (outcome === 'lost') throw new Error('Synthetic missing reply');
        return reply;
      }
      if (input.action === 'check') return { status: 'ready', editor: id(416), text };
    }
    return nativeCompanyRoute(command);
  });
  const requests = () => call.mock.calls.filter(([name]) => name === 'visit_company_note');
  const progress = () => [...root.querySelectorAll('[role="status"],[aria-live="polite"]')]
    .filter(node => node.textContent === 'Saving private note…');
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', text);
  const region = field.closest('section')!;
  const confirmation = region.querySelector('[role="status"]')!;
  const save = pressPrivateNote('Save note');
  if (delayed) {
    await vi.waitFor(() => expect(requests()).toHaveLength(2));
    expect(progress()).toHaveLength(1);
    expect(progress()[0].closest('[aria-busy="true"],[hidden],[aria-hidden="true"]')).toBeNull();
    expect(region.getAttribute('aria-busy')).toBe('true');
    expect(save.closest('[aria-busy="true"]')).not.toBe(region);
    expect(save.closest('[aria-busy="true"]')).not.toBeNull();
    expect(confirmation.textContent).toBe('');
    expect(field.value).toBe(text);
    expect(field.readOnly).toBe(true);
    expect(region.textContent).toContain('Alder Works · alder.example · Rail');
    expect(region.textContent).toContain('Only you see this note.');
    expect(document.activeElement).toBe(save);
    save.click();
    companyButton('Go back to the list').click();
    expect(field.isConnected).toBe(true);
    expect(requests()).toHaveLength(2);
    response.resolve(result);
  }
  await vi.waitFor(() => expect(confirmation.textContent).toBe(status));
  expect(confirmation.isConnected).toBe(true);
  expect(region.getAttribute('aria-busy')).not.toBe('true');
  expect(companyButton(next).closest('[aria-busy="true"]')).toBeNull();
  expect(progress()).toHaveLength(0);
  expect([...root.querySelectorAll('[role="status"],[aria-live="polite"]')]
    .filter(node => node.textContent === 'Private note saved.')).toEqual(outcome === 'recorded' ? [confirmation] : []);
  expect(requests().slice(1)).toEqual([
    ['visit_company_note', { input: { entry: id(3), action: 'save', location: 'company', editor, text } }],
  ]);
  if (outcome === 'recorded') {
    expect(region.querySelector('textarea')).toBeNull();
    expect(region.querySelector('.private-experience-text')?.textContent).toBe(text);
  } else if (outcome === 'invalid') {
    expect(region.querySelector('textarea')?.value).toBe(text);
  } else if (outcome === 'lost') {
    expect(region.querySelector('.private-experience-text')).toBeNull();
    pressPrivateNote('Check');
    await vi.waitFor(() => expect(confirmation.textContent).toBe('Private note saved.'));
    expect(requests().at(-1)).toEqual([
      'visit_company_note', { input: { entry: id(3), action: 'check', location: 'company', editor } },
    ]);
    expect(requests()).toHaveLength(3);
  }
});


it.each([
  { visit: 'immediate', result: 'recorded' },
  { visit: 'held', result: 'recorded' },
  { visit: 'after leaving focus', result: 'recorded' },
  { visit: 'unconfirmed', result: 'not-confirmed' },
  { visit: 'conflicting', result: 'conflict' },
] as const)('keeps one Note content group through an $visit private note save', async ({ visit, result }) => {
  enableCompanyNotes();
  const response = deferred<unknown>();
  const text = '  Private rail note.\n<literal>  ';
  const editor = id(481);
  const updated = result === 'recorded' ? { status: result, editor: id(482) } : { status: result };
  const entry = id(3);
  const openRequest = { entry, action: 'open-company', evidence: beforeOfficialCheck.evidence };
  const saveRequest = { entry, action: 'save', location: 'company', editor, text };
  let opens = 0;
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') {
      expect((args?.input as { company: string }).company).toBe(railCompany.company);
      return beforeOfficialCheck;
    }
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      if (input.action === 'open-company') return ++opens === 1
        ? { status: 'ready', editor, text: null }
        : { status: 'ready', editor: id(484), text: 'Different words saved in this same company.' };
      if (input.action === 'save') return visit === 'immediate' ? updated : response.promise;
      if (input.action === 'check') return { status: 'ready', editor: id(483), text };
    }
    return nativeCompanyRoute(command);
  });
  const requests = () => call.mock.calls.filter(([name]) => name === 'visit_company_note');
  const nativeCall = (input: object) => ['visit_company_note', { input }];
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', text);
  const form = field.closest('form')!;
  const region = field.closest<HTMLElement>('.private-experience')!;
  const heading = region.querySelector(':scope > h3')!;
  const employer = heading.nextElementSibling!;
  const privacy = employer.nextElementSibling!;
  const status = region.querySelector('[role="status"]')!;
  const progress = root.querySelector('.private-experience-progress')!;

  function noteGroup() {
    const groups = [...region.querySelectorAll<HTMLElement>('[role="group"], fieldset')].filter(node => {
      const references = node.getAttribute('aria-labelledby');
      const name = references ? references.split(/\s+/).map(key => document.getElementById(key)?.textContent).join(' ')
        : node.getAttribute('aria-label') ?? node.querySelector(':scope > legend')?.textContent;
      return name?.trim() === 'Note content';
    });
    expect(groups).toHaveLength(1);
    const group = groups[0]!;
    expect(group.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
    expect(group.tabIndex).toBe(-1);
    expect(region.querySelector(':scope > h3')).toBe(heading);
    expect(heading.nextElementSibling).toBe(employer);
    expect(employer.nextElementSibling).toBe(privacy);
    expect(employer.textContent).toBe('Alder Works · alder.example · Rail');
    expect(privacy.textContent).toBe('Only you see this note. Saving it has no effect on searches.');
    expect(region.querySelector('[role="status"]')).toBe(status);
    expect(group.contains(status)).toBe(false);
    expect(group.contains(progress)).toBe(false);
    return group;
  }

  const original = noteGroup();
  expect(original.contains(form)).toBe(true);
  expect(original.querySelector('form')).toBe(form);
  const save = companyButton('Save note');
  expect(save.form).toBe(form);
  activateCompanyControlWithReturn(save);
  companyReturn(save, {}, 'keyup');
  const later = visit === 'after leaving focus' ? companyButton('Go back to the list') : null;
  if (visit !== 'immediate') {
    await vi.waitFor(() => expect(requests()).toEqual([nativeCall(openRequest), nativeCall(saveRequest)]));
    expect(noteGroup()).toBe(original);
    expect(original.querySelector('form')).toBe(form);
    expect(form.querySelector('textarea')).toBe(field);
    expect(field.value).toBe(text);
    expect(field.readOnly).toBe(true);
    expect(document.activeElement).toBe(save);
    expect(progress.textContent).toBe('Saving private note…');
    expect(progress.closest('[aria-busy="true"]')).toBeNull();
    expect(status.textContent).toBe('');
    save.click();
    expect(requests()).toHaveLength(2);
    if (later) {
      save.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      later.focus(); // jsdom requires an explicit focus move for the browser's Tab action.
      expect(document.activeElement).toBe(later);
    }
    response.resolve(updated);
  }

  const next = result === 'recorded' ? 'Edit note' : result === 'conflict' ? 'Read current note' : 'Check';
  await vi.waitFor(() => expect(companyButton(next)).toBeTruthy());
  const action = companyButton(next);
  expect(noteGroup()).toBe(original);
  expect(form.isConnected).toBe(false);
  expect(original.querySelector('form')).toBeNull();
  expect(original.contains(action)).toBe(true);
  expect(action.disabled).toBe(false);
  expect(action.getAttribute('aria-disabled')).not.toBe('true');
  expect(progress.textContent).toBe('');
  expect(document.activeElement).toBe(later ?? action);
  expect(requests()).toEqual([nativeCall(openRequest), nativeCall(saveRequest)]);

  const confirmations = () => [...root.querySelectorAll('[role="status"],[aria-live="polite"]')]
    .filter(node => node.textContent === 'Private note saved.');
  if (result === 'recorded') {
    expect(original.querySelector('.private-experience-text')?.textContent).toBe(text);
    expect(confirmations()).toEqual([status]);
  } else {
    expect(original.querySelector('.private-experience-text')).toBeNull();
    expect(confirmations()).toEqual([]);
    pressPrivateNote(next);
    if (result === 'conflict') {
      await vi.waitFor(() => expect(original.querySelector('textarea')?.value).toBe(text));
      expect(original.querySelector('.private-experience-latest')?.textContent).toContain('Different words saved in this same company.');
      expect(confirmations()).toEqual([]);
      expect(requests()).toEqual([nativeCall(openRequest), nativeCall(saveRequest), nativeCall(openRequest)]);
    } else {
      await vi.waitFor(() => expect(original.querySelector('.private-experience-text')?.textContent).toBe(text));
      expect(confirmations()).toEqual([status]);
      expect(requests()).toEqual([
        nativeCall(openRequest), nativeCall(saveRequest), nativeCall({ entry, action: 'check', location: 'company', editor }),
      ]);
    }
    expect(noteGroup()).toBe(original);
  }
});

it.each([railCompany, hotelCompany])('keeps the selected employer and $officialDomain caption through Add note', async company => {
  enableCompanyNotes();
  const hotelSource = {
    ...source, name: hotelCompany.name, officialDomain: hotelCompany.officialDomain, qualifier: hotelCompany.qualifier,
    sourceUrl: 'https://hotel.example/work', finalUrl: 'https://hotel.example/work',
  };
  const hotelDetail = { ...beforeOfficialCheck, company: hotelCompany, evidence: id(27), original: hotelSource, current: hotelSource };
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') {
      expect((args?.input as { company: string }).company).toBe(company.company);
      return company === railCompany ? beforeOfficialCheck : hotelDetail;
    }
    if (command === 'visit_company_note') return { status: 'ready', editor: id(410), text: null };
    return nativeCompanyRoute(command);
  });

  await openCompanyDetail(call, company, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  const pane = root.querySelector('.company-pane')!;
  const heading = pane.querySelector(':scope > h2')!;
  const caption = heading.nextElementSibling;
  const note = pane.querySelector('.private-experience')!;
  const noteHeading = note.querySelector(':scope > h3')!;
  const employer = noteHeading.nextElementSibling!;
  const privacy = employer.nextElementSibling!;

  function expectOriginalPane() {
    expect(root.querySelector('.company-pane')).toBe(pane);
    expect([...pane.querySelectorAll(':scope > h2')]).toEqual([heading]);
    expectCompanyIdentity(heading, company);
    expect(heading.textContent).toBe(company.name);
    expect([...pane.querySelectorAll(':scope > p.company-row-identity')]).toEqual([caption]);
    expect(heading.nextElementSibling).toBe(caption);
    expect(caption?.textContent).toBe(company.officialDomain + ' · ' + company.qualifier);
    expect(pane.querySelector('.private-experience')).toBe(note);
    expect(note.querySelector(':scope > h3')).toBe(noteHeading);
    expect(noteHeading.textContent).toBe('Private note');
    expect(noteHeading.nextElementSibling).toBe(employer);
    expect(employer.nextElementSibling).toBe(privacy);
    expect(employer.textContent).toBe([company.name, company.officialDomain, company.qualifier].join(' · '));
    expect(privacy.textContent).toBe('Only you see this note. Saving it has no effect on searches.');
  }

  expectOriginalPane();
  pressPrivateNote('Add note');
  expectOriginalPane();
  const fields = [...note.querySelectorAll('textarea')];
  expect(fields).toHaveLength(1);
  const field = fields[0];
  expect(field.labels?.[0].textContent).toBe('Your private note');
  expect(field.value).toBe('');
  expect(document.activeElement).toBe(field);
  expect(field.getAttribute('aria-describedby')?.split(/\s+/)
    .map(reference => document.getElementById(reference))).toEqual([employer, privacy]);
  const form = field.closest('form')!;
  expect(form).not.toBeNull();
  expect(form.getAttribute('aria-labelledby')?.split(/\s+/)
    .map(reference => document.getElementById(reference))).toEqual([employer, privacy]);
  expect(companyButton('Save note').closest('form')).toBe(form);
  expect(companyButton('Cancel').closest('form')).toBe(form);
  pressPrivateNote('Cancel');
  pressPrivateNote('Add note');
  const reopened = note.querySelector('textarea')!;
  expect(reopened).not.toBe(field);
  expect(document.activeElement).toBe(reopened);
  expect(reopened.closest('form')?.getAttribute('aria-labelledby')?.split(/\s+/)
    .map(reference => document.getElementById(reference))).toEqual([employer, privacy]);
  expectOriginalPane();
  const evidence = company === railCompany ? beforeOfficialCheck.evidence : hotelDetail.evidence;
  expect(call.mock.calls.filter(([command]) => command === 'visit_company_note')).toEqual([
    ['visit_company_note', { input: { entry: id(3), action: 'open-company', evidence } }],
  ]);
});

it('keeps the original ordinary Check when a save settles after hiding', async () => {
  enableCompanyNotes();
  const response = deferred<unknown>();
  const text = 'Private text from the original edit';
  const editor = id(410);
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return { ...beforeOfficialCheck, checkStatus: 'unchanged' };
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      if (input.action === 'open-company') return { status: 'ready', editor, text: null };
      if (input.action === 'save') return response.promise;
      if (input.action === 'check') return { status: 'ready', editor: id(412), text };
    }
    return nativeCompanyRoute(command);
  });
  const requests = () => call.mock.calls.filter(([name]) => name === 'visit_company_note');
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', text);
  const region = field.closest('section')!;
  expect(field.id).toBeTruthy();
  expect(field.labels).toHaveLength(1);
  expect(field.labels![0].htmlFor).toBe(field.id);
  const descriptions = field.getAttribute('aria-describedby')!.split(/\s+/)
    .map(id => document.getElementById(id));
  expect(descriptions.map(node => node?.textContent)).toEqual([
    'Alder Works · alder.example · Rail',
    'Only you see this note. Saving it has no effect on searches.',
  ]);
  expect(descriptions.every(node => region.contains(node))).toBe(true);
  expect(field.outerHTML).not.toContain(text);
  pressPrivateNote('Save note');
  await vi.waitFor(() => expect(requests()).toHaveLength(2));
  const laterFocus = companyButton('Go back to the list');
  laterFocus.focus();
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  try { document.dispatchEvent(new Event('visibilitychange')); }
  finally { hidden.mockRestore(); }
  document.dispatchEvent(new Event('visibilitychange'));
  response.resolve({ status: 'recorded', editor: id(411) });
  await vi.waitFor(() => expect(companyButton('Check')).toBeTruthy());
  expect(document.activeElement).toBe(laterFocus);
  expect(root.querySelector('.private-experience-text')).toBeNull();
  expect(requests()).toHaveLength(2);
  pressPrivateNote('Check');
  await vi.waitFor(() => expect(root.querySelector('.private-experience-text')?.textContent).toBe(text));
  expect(requests().at(-1)).toEqual([
    'visit_company_note', { input: { entry: id(3), action: 'check', location: 'company', editor } },
  ]);
});

it.each([
  { settlement: 'invalid', later: 'inside', expected: 'Cancel' },
  { settlement: 'recorded', later: 'inside', expected: 'Edit note' },
  { settlement: 'recorded', later: 'outside', expected: 'Go back to the list' },
  { settlement: 'recorded', later: 'hidden', expected: null },
  { settlement: 'recorded', later: 'reading', expected: null },
  { settlement: 'invalid', later: 'wheel', expected: null },
] as const)('keeps delayed ordinary note focus after Tab $later with $settlement', async ({ settlement, later, expected }) => {
  enableCompanyNotes();
  const response = deferred<unknown>();
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      if (input.action === 'open-company') return { status: 'ready', editor: id(420), text: null };
      if (input.action === 'save') return response.promise;
    }
    return nativeCompanyRoute(command);
  });
  const requests = () => call.mock.calls.filter(([name]) => name === 'visit_company_note');
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  companyField<HTMLTextAreaElement>('Your private note', 'Private text entered before using Tab');
  const save = pressPrivateNote('Save note');
  await vi.waitFor(() => expect(requests()).toHaveLength(2));
  expect(document.activeElement).toBe(save);
  const next = companyButton(later === 'outside' ? 'Go back to the list' : 'Cancel');
  if (later === 'hidden') {
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    try { document.dispatchEvent(new Event('visibilitychange')); }
    finally { hidden.mockRestore(); }
    document.dispatchEvent(new Event('visibilitychange'));
  }
  save.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
  // jsdom requires an explicit focus move for the browser's Tab action.
  next.focus();
  expect(document.activeElement).toBe(next);
  if (later === 'reading') {
    const reason = root.querySelector('[data-company-reason]')!;
    document.getSelection()!.collapse(reason.firstChild!, 2);
    document.dispatchEvent(new Event('selectionchange'));
  }
  if (later === 'wheel') next.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
  response.resolve(settlement === 'recorded' ? { status: settlement, editor: id(421) } : { status: settlement });
  const outcome = later === 'hidden' ? 'The change is not confirmed.'
    : settlement === 'recorded' ? 'Private note saved.' : 'The note could not be saved.';
  await vi.waitFor(() => expect(root.querySelector('.private-experience-status')?.textContent).toContain(outcome));
  expect(document.activeElement).toBe(expected ? companyButton(expected) : document.body);
  if (later === 'reading') {
    expect(document.getSelection()!.anchorNode).toBe(root.querySelector('[data-company-reason]')!.firstChild);
    expect(document.getSelection()!.anchorOffset).toBe(2);
    document.getSelection()!.removeAllRanges();
  }
  expect(requests()).toHaveLength(2);
});

it('keeps the ordinary company note separate when preparing and saving an introduction', async () => {
  enableCompanyNotes();
  vi.stubGlobal('__KAREERO_OPEN_APPLICATION__', 1);
  const privateText = 'My private sentence about that prior interview.';
  const edit = 'Another private sentence only for my own note.';
  const introduction = 'I would like to help the rail team with scheduling.';
  const excerpt = Array.from({ length: 18 }, (_, index) =>
    'Official evidence about scheduled rail work and its requirements for period ' + (index + 1) + '.').join('\n');
  const longSource = { ...source, excerpt };
  const firstCv = provided(459);
  const cv = provided(460);
  const preparation = deferred<unknown>();
  const requestId = id(461);
  const opens = [id(462), id(463)];
  let openCount = 0;
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return { ...beforeOfficialCheck, original: longSource, current: longSource };
    if (command === 'visit_company_note') {
      const input = args?.input as { action: string };
      if (input.action === 'open-company') return { status: 'ready', editor: opens[openCount++], text: privateText };
      if (input.action === 'save') return { status: 'not-confirmed' };
    }
    return nativeCompanyRoute(command);
  });
  const outward = vi.fn<Invoke>(async (command, args) => {
    expect(command).toBe('visit_open_application');
    const request = args?.request as { operation: string };
    if (request.operation === 'prepare') return preparation.promise;
    if (request.operation === 'save') return { status: 'saved', revision: 1, savedAt: 1_700_000_101 };
    throw new Error('Unexpected open application operation');
  });
  vi.stubGlobal('__TAURI_INTERNALS__', {
    invoke: (command: string, args?: Record<string, unknown>) =>
      command === 'visit_open_application' ? outward(command, args) : call(command, args),
  });
  await openCompanyDetail(call, railCompany, true, true);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(root.querySelector('.private-experience-text')?.textContent).toBe(privateText));
  pressPrivateNote('Edit note');
  const originalField = companyField<HTMLTextAreaElement>('Your private note', edit);
  const originalForm = originalField.closest('form')!;
  const references = (element: Element, attribute: string) => element.getAttribute(attribute)?.split(/\s+/)
    .map(reference => document.getElementById(reference));
  const originals = references(originalField, 'aria-describedby');
  expect(references(originalForm, 'aria-labelledby')).toEqual(originals);
  originalField.focus();
  originalField.setSelectionRange(3, 15, 'backward');
  originalField.scrollTop = 42;
  const note = originalForm.closest<HTMLElement>('.company-private-note')!;
  const panel = root.querySelector<HTMLElement>('[data-open-application]')!;
  const official = root.querySelector<HTMLElement>('[data-company-current-source]')!;
  const detail = note.parentElement!;
  const prepare = companyButton('Prepare an open application');
  const history = companyButton('Saved drafts');
  const website = companyButton('Open source website');
  const instructions = official.querySelector('summary')!;
  expect(note.previousElementSibling?.querySelector('h3')?.textContent).toBe('Why you follow');
  expect(note.nextElementSibling).toBe(panel);
  expect(panel.nextElementSibling).toBe(official);
  expect(official.querySelector('blockquote')?.textContent).toBe(excerpt);
  expect(official.textContent).toContain('The website may have changed.');
  expect(official.textContent).toContain(source.channel.instructions);
  expect(root.querySelectorAll('[data-open-application]')).toHaveLength(1);
  expect(companyButton('Check official source').compareDocumentPosition(website) & Node.DOCUMENT_POSITION_PRECEDING)
    .toBe(Node.DOCUMENT_POSITION_PRECEDING);
  const stops = [...detail.querySelectorAll<HTMLElement>('button, textarea, a[href], summary')]
    .filter(node => (node.tagName === 'SUMMARY' || node.tabIndex === 0)
      && !node.matches(':disabled, [aria-disabled=true]') && !node.closest('[hidden], [inert]'));
  const route = [originalField, companyButton('Save note'), companyButton('Cancel'), prepare];
  expect(stops.slice(stops.indexOf(originalField), stops.indexOf(originalField) + 7))
    .toEqual([...route, history, website, instructions]);
  // The mounted test drives the default focus changes in DOM order. The
  // installed journey measures the native Tab and reveal behavior.
  for (const control of route.slice(1)) control.focus();
  for (const control of route.slice(0, -1).reverse()) control.focus();
  expect(document.activeElement).toBe(originalField);
  expect([originalField.value, originalField.selectionStart, originalField.selectionEnd,
    originalField.selectionDirection, originalField.scrollTop]).toEqual([edit, 3, 15, 'backward', 42]);
  activateCompanyControlWithReturn(prepare);
  companyReturn(prepare, {}, 'keyup');
  expect(outward).not.toHaveBeenCalled();
  expect(root.textContent).toContain('Discard your unsaved note changes?');
  const keep = companyButton('Keep editing');
  expect(document.activeElement).toBe(keep);
  companyButton('Prepare an open application').click();
  expect(outward).not.toHaveBeenCalled();
  expect(companyButton('Keep editing')).toBe(keep);
  activateCompanyControlWithReturn(keep);
  const noteField = root.querySelector<HTMLTextAreaElement>('.private-experience textarea');
  expect(noteField?.value).toBe(edit);
  expect(document.activeElement).toBe(noteField);
  const reopenedForm = noteField!.closest('form')!;
  expect(reopenedForm).not.toBe(originalForm);
  expect(references(reopenedForm, 'aria-labelledby')).toEqual(originals);
  expect(references(noteField!, 'aria-describedby')).toEqual(originals);
  expect(noteField?.labels?.[0].htmlFor).toBe(noteField?.id);
  expect(noteField?.getAttribute('aria-describedby')?.split(/\s+/)
    .map(id => document.getElementById(id)?.textContent)).toEqual([
    'Alder Works · alder.example · Rail',
    'Only you see this note. Saving it has no effect on searches.',
  ]);
  expect([noteField?.selectionStart, noteField?.selectionEnd, noteField?.selectionDirection, noteField?.scrollTop])
    .toEqual([3, 15, 'backward', 42]);
  expectEditorReturnHandoff(noteField!);
  expect([noteField!.selectionStart, noteField!.selectionEnd, noteField!.selectionDirection, noteField!.scrollTop])
    .toEqual([3, 15, 'backward', 42]);
  noteField!.setSelectionRange(8, 8, 'none');
  noteField!.scrollTop = 24;
  clickCompany('Prepare an open application');
  companyButton('Keep editing').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  const restored = root.querySelector<HTMLTextAreaElement>('.private-experience textarea')!;
  expect(document.activeElement).toBe(restored);
  expect(restored.value).toBe(edit);
  expect([restored.selectionStart, restored.selectionEnd, restored.scrollTop]).toEqual([8, 8, 24]);
  expect(outward).not.toHaveBeenCalled();
  clickCompany('Prepare an open application');
  pressPrivateNote('Discard changes');
  expect(note.querySelector('.private-experience-text')?.textContent).toBe(privateText);
  expect(note.nextElementSibling).toBe(panel);
  clickCompany('Prepare an open application');
  expect(root.querySelector('[data-open-application]')).toBe(panel);
  expect(panel.nextElementSibling).toBe(official);
  const heading = document.getElementById(panel.getAttribute('aria-labelledby') ?? '');
  expect(heading?.textContent).toBe('Open application');
  expect(panel.contains(heading)).toBe(true);
  expect(panel.closest('[aria-labelledby]')).toBe(panel);
  const localStatus = panel.querySelector<HTMLElement>('[role="status"]')!;
  const noteStatus = root.querySelector<HTMLElement>('.private-experience-status')!;
  expect(noteStatus).toBeTruthy();
  expect(panel.contains(noteStatus)).toBe(false);
  await vi.waitFor(() => expect(localStatus.textContent).toBe('Checking the official invitation and your CVs…'));
  expect(localStatus.parentElement).toBe(panel);
  expect(localStatus.previousElementSibling).toBe(heading);
  expect(panel.querySelector<HTMLElement>('[data-open-stage]:not([hidden])')?.dataset.openStage).toBe('home');
  expect(localStatus.closest('[hidden]')).toBeNull();
  preparation.resolve({ status: 'ready', requestId, head: 0, documents: [firstCv, cv] });
  const select = await vi.waitFor(() => {
    const field = panel.querySelector('select')!;
    expect(field.closest('[hidden]')).toBeNull();
    return field;
  });
  expect(root.textContent).not.toContain(privateText);
  expect(panel.querySelector('[role="status"]')).toBe(localStatus);
  expect(localStatus.parentElement).toBe(panel);
  expect(localStatus.previousElementSibling).toBe(heading);
  expect(select.closest<HTMLElement>('[data-open-stage]')?.dataset.openStage).toBe('editing');
  expect(localStatus.textContent).toBe('');
  expect(panel.querySelector('textarea')?.value).toBe('');
  expect(select.value).toBe('');
  expect(Array.from(select.options).slice(1).map(option => option.value)).toEqual([firstCv.fileVersionId, cv.fileVersionId]);
  expect(document.activeElement).toBe(panel.querySelector('[data-open-stage="editing"] h4'));
  select.value = cv.fileVersionId;
  select.dispatchEvent(new Event('change', { bubbles: true }));
  companyField<HTMLTextAreaElement>('Your introduction', introduction);
  clickCompany('Review draft');
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(root.querySelector('.private-experience-text')?.textContent).toBe(privateText));
  pressPrivateNote('Edit note');
  companyField<HTMLTextAreaElement>('Your private note', edit);
  clickCompany('Save draft');
  expect(outward).toHaveBeenCalledTimes(1);
  pressPrivateNote('Keep editing');
  pressPrivateNote('Save note');
  await vi.waitFor(() => expect(companyButton('Check')).toBeTruthy());
  clickCompany('Save draft');
  expect(outward).toHaveBeenCalledTimes(1);
  expect(root.textContent).toContain('Leave without checking this note change?');
  pressPrivateNote('Stay here');
  expect(document.activeElement).toBe(companyButton('Check'));
  clickCompany('Save draft');
  pressPrivateNote('Leave without checking');
  expect(panel.querySelector('textarea')?.value).toBe(introduction);
  expect(select.value).toBe(cv.fileVersionId);
  expect(panel.textContent).not.toContain(privateText);
  expect(panel.textContent).not.toContain(edit);
  expect(panel.textContent).not.toContain(beforeOfficialCheck.reason);
  clickCompany('Save draft');
  await vi.waitFor(() => expect(localStatus.textContent).toBe('Saved on this device. Nothing sent.'));
  expect(localStatus.parentElement).toBe(panel);
  expect(localStatus.previousElementSibling).toBe(heading);
  expect(panel.querySelector('[data-open-stage="result"]:not([hidden])')?.textContent).toContain('Revision 1 · ');
  const scope = { entry: id(3), evidence: beforeOfficialCheck.evidence };
  expect(outward.mock.calls).toEqual([
    ['visit_open_application', { request: { operation: 'prepare', ...scope } }],
    ['visit_open_application', { request: {
      operation: 'save', ...scope, requestId, fileVersionId: cv.fileVersionId, introduction,
    } }],
  ]);
  expect(call.mock.calls.filter(([name]) => name === 'visit_company_note')).toEqual([
    ['visit_company_note', { input: { ...scope, action: 'open-company' } }],
    ['visit_company_note', { input: { ...scope, action: 'open-company' } }],
    ['visit_company_note', { input: { entry: scope.entry, action: 'save', editor: opens[1], location: 'company', text: edit } }],
  ]);
});

it('cancels the original private read when preparing an introduction and allows an explicit reopen', async () => {
  enableCompanyNotes();
  vi.stubGlobal('__KAREERO_OPEN_APPLICATION__', 1);
  const late = deferred<unknown>();
  const earlierText = 'Private text belonging to the aborted request.';
  const reopenedText = 'Private text read deliberately after preparing.';
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') {
      return ++reads === 1 ? late.promise : { status: 'ready', editor: id(465), text: reopenedText };
    }
    return nativeCompanyRoute(command);
  });
  const outward = vi.fn<Invoke>().mockResolvedValue({
    status: 'ready', requestId: id(467), head: 0, documents: [provided(466)],
  });
  vi.stubGlobal('__TAURI_INTERNALS__', {
    invoke: (command: string, args?: Record<string, unknown>) =>
      command === 'visit_open_application' ? outward(command, args) : call(command, args),
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  const pending = pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(reads).toBe(1));
  clickCompany('Prepare an open application');
  const heading = root.querySelector<HTMLElement>('[data-open-stage="editing"] h4')!;
  await vi.waitFor(() => expect(document.activeElement).toBe(heading));
  expect(pending.isConnected).toBe(false);
  late.resolve({ status: 'ready', editor: id(464), text: earlierText });
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(root.textContent).not.toContain(earlierText);
  expect(document.activeElement).toBe(heading);
  expect(reads).toBe(1);
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(root.querySelector('.private-experience-text')?.textContent).toBe(reopenedText));
  expect(root.querySelector('[data-open-application]')?.textContent).not.toContain(reopenedText);
  expect(reads).toBe(2);
  expect(outward.mock.calls).toEqual([['visit_open_application', {
    request: { operation: 'prepare', entry: id(3), evidence: beforeOfficialCheck.evidence },
  }]]);
});

const emptyPriorityAssessment = {
  criteriaRevision: 0, criteriaEffectiveAt: null, evidenceRevision: 0,
  components: { favorable: 0, contrary: 0, conflicting: 0, unknown: 0 },
  attention: null, criteria: [],
};
const emptyPriorityView = { assessment: emptyPriorityAssessment, comparison: [], official: null };

it('reads priorities only after deliberate entry and returns to the original company control', async () => {
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false, false, undefined, priorities);
  const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
  const detailNode = root.querySelector('[data-company-detail]');
  expect(priorities).not.toHaveBeenCalled();
  opener.focus();
  opener.click();
  const panel = root.querySelector('.company-priorities')!;
  expect(document.activeElement).toBe(panel.querySelector('h3'));
  expect(panel.textContent).toContain(goal.title);
  expect(panel.textContent).toContain(railCompany.qualifier);
  expect(panel.textContent).toContain(beforeOfficialCheck.original.sourceUrl);
  await vi.waitFor(() => expect(priorities.mock.calls).toEqual([
    ['visit_company_priorities', { request: { operation: 'read', entry: id(3), evidence: beforeOfficialCheck.evidence } }],
  ]));
  companyButton('Back to company').click();
  expect(root.querySelector('.company-priorities')).toBeNull();
  expect(root.querySelector('[data-company-detail]')).toBe(detailNode);
  expect(companyButton('Priorities for this goal')).toBe(opener);
  expect(document.activeElement).toBe(opener);
  expect(call.mock.calls.filter(([name]) => name === 'read_followed_company')).toHaveLength(1);
});

it.each(['unavailable', 'stale_parent'])('keeps company context only for recoverable comparison error %s', async error => {
  const priorities = vi.fn<Invoke>().mockRejectedValue(error);
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false, false, undefined, priorities);
  const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
  opener.click();
  await vi.waitFor(() => expect(priorities).toHaveBeenCalledTimes(1));
  if (error === 'stale_parent') {
    await vi.waitFor(() => expect(opener.isConnected).toBe(false));
    expect(root.querySelector('.company-priorities')).toBeNull();
  } else {
    await vi.waitFor(() => expect(root.querySelector('.company-priorities [role="status"]')?.textContent).toMatch(/unavailable/i));
    companyButton('Back to company').click();
    expect(opener.isConnected).toBe(true);
  }
});

it('does not request priorities while an unsaved private note still needs a decision', async () => {
  enableCompanyNotes();
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') return { status: 'ready', editor: id(470), text: null };
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false, false, undefined, priorities);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  const field = companyField<HTMLTextAreaElement>('Your private note', 'Local unsaved words');
  companyButton('Priorities for this goal').click();
  expect(priorities).not.toHaveBeenCalled();
  expect(root.querySelector('.company-priorities')).toBeNull();
  pressPrivateNote('Keep editing');
  expect(field.value).toBe('Local unsaved words');
});

it('opens comparison after Agent returns through a fresh Direct child and guards external departure', async () => {
  let goalOpens = 0;
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: ++goalOpens === 1 ? id(2) : id(4) };
    if (command === 'enter_person_agent') return { entry: id(3), session: agent };
    if (command === 'leave_saved_goal_entry') return null;
    if (command === 'enter_followed_companies') return id(5);
    if (command === 'return_from_followed_companies') return id(6);
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    throw new Error('Unexpected navigation command');
  });
  await openSavedGoal(call, false, false, undefined, priorities);
  action('open-agent').click();
  const backToGoal = await vi.waitFor(() => companyButton('Back to goal'));
  expect(root.querySelector('[data-company-action="open-priorities"]')).toBeNull();
  expect(priorities).not.toHaveBeenCalled();
  backToGoal.click();
  await vi.waitFor(() => expect(document.activeElement).toBe(action('open-agent')));
  action('open-followed-companies').click();
  const row = await vi.waitFor(() => {
    const button = root.querySelector<HTMLButtonElement>('[data-company-row]');
    expect(button).toBeTruthy();
    return button!;
  });
  row.click();
  const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
  const scroll = document.scrollingElement ?? document.documentElement;
  scroll.scrollTop = 42;
  opener.click();
  await vi.waitFor(() => expect(priorities).toHaveBeenCalledWith('visit_company_priorities', {
    request: { operation: 'read', entry: id(5), evidence: beforeOfficialCheck.evidence },
  }));
  const set = await vi.waitFor(() => companyButton('Set priorities'));
  set.click();
  const draft = companyField<HTMLInputElement>('Priority 1 wording', 'Stable hours');
  action('back-from-followed-companies').click();
  expect(call.mock.calls.some(([command]) => command === 'return_from_followed_companies')).toBe(false);
  companyButton('Keep editing').click();
  expect(draft.isConnected && draft.value === 'Stable hours').toBe(true);
  companyButton('Back to company').click();
  companyButton('Discard changes').click();
  expect(document.activeElement).toBe(opener);
  expect(scroll.scrollTop).toBe(42);
  expect(priorities).toHaveBeenCalledTimes(1);
  action('back-from-followed-companies').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('return_from_followed_companies', entryInput(id(5))));
});

it.each(['saved', 'unconfirmed', 'later focus', 'retry'] as const)(
  'requalifies a %s priority save on deliberate Back before preparing from the same company',
  async outcome => {
    const requestId = id(490), nextEvidence = id(491);
    const freshRead = deferred<unknown>();
    let originalWitnessCurrent = true;
    let reads = 0;
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany, hotelCompany] };
      if (command === 'read_followed_company') {
        reads++;
        if (reads === 1) return beforeOfficialCheck;
        if (reads === 2 && outcome === 'retry') return { ...beforeOfficialCheck, company: hotelCompany };
        return freshRead.promise;
      }
      if (command === 'retire_company_evidence') return null;
      return nativeCompanyRoute(command);
    });
    const application = vi.fn<Invoke>(async (command, args) => {
      expect(command).toBe('visit_open_application');
      const request = args?.request as { operation: string; evidence: string };
      expect(request.operation).toBe('prepare');
      if (!originalWitnessCurrent && request.evidence === beforeOfficialCheck.evidence) {
        return { status: 'unavailable' };
      }
      expect(request.evidence).toBe(nextEvidence);
      return { status: 'ready', requestId: id(492), head: 0, documents: [provided(493)] };
    });
    const priorities = vi.fn<Invoke>(async (command, args) => {
      expect(command).toBe('visit_company_priorities');
      const request = args?.request as { operation: string; requestId?: string };
      if (request.operation === 'read') return emptyPriorityView;
      if (request.operation === 'review') return { requestId, firstSave: false, assessment: emptyPriorityAssessment, comparison: [] };
      expect(request.requestId).toBe(requestId);
      if (request.operation === 'save') {
        originalWitnessCurrent = false;
        return outcome === 'unconfirmed' ? { kind: 'unresolved' } : { kind: 'saved', view: emptyPriorityView };
      }
      expect(request.operation).toBe('check');
      return { kind: 'unresolved' };
    });
    await openCompanyDetail(call, railCompany, false, false, application, priorities);
    const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
    const scroll = document.scrollingElement ?? document.documentElement;
    scroll.scrollTop = 42;
    clickCompany('Priorities for this goal');
    await vi.waitFor(() => expect(companyButton('Set priorities')).toBeTruthy());
    clickCompany('Set priorities');
    companyField<HTMLInputElement>('Priority 1 wording', 'Stable hours');
    clickCompany('Review changes');
    await vi.waitFor(() => expect(companyButton('Save reviewed change')).toBeTruthy());
    clickCompany('Save reviewed change');
    if (outcome === 'unconfirmed') {
      await vi.waitFor(() => expect(companyButton('Check save')).toBeTruthy());
      clickCompany('Back to company');
      clickCompany('Keep checking');
      expect(reads).toBe(1);
      clickCompany('Check save');
      await vi.waitFor(() => expect(root.querySelector('.company-priority-status')?.textContent).toContain('still unconfirmed'));
      clickCompany('Back to company');
      clickCompany('Leave without checking');
    } else {
      await vi.waitFor(() => expect(root.querySelector('.company-priority-status')?.textContent).toBe('Change saved.'));
      expect(reads).toBe(1);
      clickCompany('Back to company');
    }

    await vi.waitFor(() => expect(reads).toBe(2));
    expect(application).not.toHaveBeenCalled();
    expect(root.querySelector('[data-company-detail]')?.closest('[hidden]')).toBeTruthy();
    if (outcome === 'retry') {
      await vi.waitFor(() => expect(companyButton('Read saved company evidence again')).toBeTruthy());
      expect(root.textContent).not.toContain(hotelCompany.qualifier);
      clickCompany('Read saved company evidence again');
      await vi.waitFor(() => expect(reads).toBe(3));
    }
    const later = action('back-from-followed-companies');
    if (outcome === 'later focus') {
      later.focus();
      scroll.scrollTop = 101;
      document.dispatchEvent(new Event('scroll'));
    }
    freshRead.resolve({ ...beforeOfficialCheck, evidence: nextEvidence });
    await vi.waitFor(() => expect(root.querySelector('[data-company-detail]')?.closest('[hidden]')).toBeNull());
    expect(companyButton('Priorities for this goal')).toBe(opener);
    expect(document.activeElement).toBe(outcome === 'later focus' ? later : opener);
    expect(scroll.scrollTop).toBe(outcome === 'later focus' ? 101 : 42);
    clickCompany('Prepare an open application');
    await vi.waitFor(() => expect(application).toHaveBeenCalledTimes(1));
    expect(application).toHaveBeenCalledWith('visit_open_application', {
      request: { operation: 'prepare', entry: id(3), evidence: nextEvidence },
    });
    expect(call.mock.calls.filter(([name]) => name === 'read_followed_company').every(([, args]) =>
      (args?.input as { company: string }).company === railCompany.company)).toBe(true);
    expect(priorities.mock.calls.map(([, args]) => (args?.request as { operation: string }).operation))
      .toEqual(outcome === 'unconfirmed' ? ['read', 'review', 'save', 'check'] : ['read', 'review', 'save']);
  },
);

it.each([
  { sourceAction: 'official', status: 'unconfirmed' },
  { sourceAction: 'website', status: 'stale' },
  { sourceAction: 'website', status: 'handed_off' },
])('gates the original priority opener during $sourceAction and after $status', async ({ sourceAction, status }) => {
  const operation = deferred<unknown>();
  const fresh = deferred<unknown>();
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  const sourceCommand = sourceAction === 'official' ? 'check_company_official_source' : 'open_company_source_website';
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return ++reads === 1 ? beforeOfficialCheck : fresh.promise;
    if (command === sourceCommand) return operation.promise;
    if (command === 'retire_company_evidence') return null;
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, sourceAction === 'official', sourceAction === 'website', undefined, priorities);
  const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
  const action = companyButton(sourceAction === 'official' ? 'Check official source' : 'Open source website');
  action.focus();
  action.click();
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === sourceCommand)).toHaveLength(1));
  expect(companyButton('Priorities for this goal')).toBe(opener);
  expect(opener.getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(action);
  opener.click();
  expect(priorities).not.toHaveBeenCalled();
  operation.resolve({ status });
  const retained = status === 'handed_off';
  if (retained) {
    await vi.waitFor(() => expect(action.getAttribute('aria-disabled')).toBeNull());
    expect(reads).toBe(1);
    expect(companyButton('Priorities for this goal')).toBe(opener);
    expect(document.activeElement).toBe(action);
  } else {
    const recovery = await vi.waitFor(() => companyButton('Read saved evidence'));
    expect(opener.getAttribute('aria-disabled')).toBe('true');
    opener.click();
    expect(priorities).not.toHaveBeenCalled();
    recovery.focus();
    recovery.click();
    await vi.waitFor(() => expect(reads).toBe(2));
    expect(opener.getAttribute('aria-disabled')).toBe('true');
    fresh.resolve(afterOfficialCheck);
    await vi.waitFor(() => expect(root.querySelector('[data-company-current-source]')?.textContent)
      .toContain(currentSource.excerpt));
  }
  expect(priorities).not.toHaveBeenCalled();
  const current = companyButton('Priorities for this goal');
  expect(current.getAttribute('aria-disabled')).toBeNull();
  current.click();
  await vi.waitFor(() => expect(priorities).toHaveBeenCalledExactlyOnceWith('visit_company_priorities', {
    request: { operation: 'read', entry: id(3), evidence: retained ? beforeOfficialCheck.evidence : afterOfficialCheck.evidence },
  }));
  expect(call.mock.calls.filter(([name]) => name === sourceCommand)).toHaveLength(1);
});

it.each(['Go back to the list', 'back-from-followed-companies', 'today', 'settings'] as const)(
  'asks before the typed reason to follow is lost through %s', async exit => {
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'first_review' };
      return nativeCompanyRoute(command);
    });
    await openSavedGoal(call);
    action('open-followed-companies').click();
    await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
    companyButton('Follow a company').click();
    const reason = companyField<HTMLTextAreaElement>('Why you follow', 'Their workshop trains people.');
    const leave = () => (exit === 'Go back to the list' ? companyButton(exit) : action(exit)).click();
    leave();
    expect(reason.isConnected).toBe(true);
    expect(document.activeElement?.textContent).toBe('Leave without saving?');
    companyButton('Keep writing').click();
    expect(document.activeElement).toBe(reason);
    expect(reason.value).toBe('Their workshop trains people.');
    leave();
    companyButton('Discard reason').click();
    expect(reason.isConnected).toBe(false);
    companyButton('Follow a company').click();
    expect(root.querySelector('textarea')?.value).toBe('');
  });

it.each(['not_saved', 'stale', 'document_changed', 'excluded', 'policy_unavailable', 'limit'] as const)(
  'keeps the introduction readable when saving it is refused as %s', async status => {
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return beforeOfficialCheck;
      return nativeCompanyRoute(command);
    });
    const visit = vi.fn<Invoke>(async (_, args) => (args?.request as { operation: string }).operation === 'prepare'
      ? { status: 'ready', requestId: id(33), head: 0, documents: [provided(31)] } : { status });
    await openCompanyDetail(call, railCompany, true, true, visit);
    await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
    clickCompany('Prepare an open application');
    const select = await vi.waitFor(() => {
      const input = root.querySelector<HTMLSelectElement>('[data-open-application] select');
      expect(input?.closest('[hidden]')).toBeNull();
      return input!;
    });
    select.selectedIndex = 1;
    // This DOM refreshes its selected options only after the tree changes.
    select.options[1].setAttribute('value', select.options[1].value);
    select.dispatchEvent(new Event('change', { bubbles: true }));
    const introduction = 'I would help with rail schedules.';
    companyField<HTMLTextAreaElement>('Your introduction', introduction);
    clickCompany('Review draft');
    clickCompany('Save draft');
    await vi.waitFor(() => expect(root.querySelector('[data-open-stage="result"]:not([hidden])')).toBeTruthy());
    const kept = () => root.querySelector('[data-open-refused-text]')!;
    expect(kept().closest('[hidden]')).toBeNull();
    expect(kept().textContent).toBe(introduction);
    clickCompany('Back to company');
    expect(kept().textContent).toBe(introduction);
    expect(root.querySelector('[data-open-discard]')?.textContent).toContain('was not saved and will be cleared');
    clickCompany('Keep working');
    action('back-from-followed-companies').click();
    expect(kept().isConnected).toBe(true);
    expect(root.querySelector('[data-open-discard]:not([hidden])')).toBeTruthy();
    clickCompany('Discard local changes');
    const discarded = kept();
    expect(discarded.textContent).toBe('');
    action('back-from-followed-companies').click();
    expect(discarded.isConnected).toBe(false);
  });

it.each(['unavailable', 'unconfirmed'] as const)(
  'keeps the introduction readable while a save and its check stay %s', async status => {
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return beforeOfficialCheck;
      return nativeCompanyRoute(command);
    });
    const visit = vi.fn<Invoke>(async (_, args) => (args?.request as { operation: string }).operation === 'prepare'
      ? { status: 'ready', requestId: id(33), head: 0, documents: [provided(31)] } : { status });
    await openCompanyDetail(call, railCompany, true, true, visit);
    await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
    clickCompany('Prepare an open application');
    const select = await vi.waitFor(() => {
      const input = root.querySelector<HTMLSelectElement>('[data-open-application] select');
      expect(input?.closest('[hidden]')).toBeNull();
      return input!;
    });
    select.selectedIndex = 1;
    // This DOM refreshes its selected options only after the tree changes.
    select.options[1].setAttribute('value', select.options[1].value);
    select.dispatchEvent(new Event('change', { bubbles: true }));
    const introduction = 'I would help with rail schedules.';
    companyField<HTMLTextAreaElement>('Your introduction', introduction);
    clickCompany('Review draft');
    clickCompany('Save draft');
    await vi.waitFor(() => expect(companyButton('Check saved draft').getAttribute('aria-disabled')).toBe('false'));
    const kept = () => root.querySelector('[data-open-refused-text]')!;
    const readable = () => {
      expect(kept().closest('[hidden]')).toBeNull();
      expect(kept().textContent).toBe(introduction);
      expect(root.querySelector('[data-open-refused-note]')?.textContent).not.toContain('not saved');
    };
    readable();
    clickCompany('Check saved draft');
    await vi.waitFor(() => expect(visit).toHaveBeenCalledTimes(3));
    await vi.waitFor(() => expect(companyButton('Check saved draft').getAttribute('aria-disabled')).toBe('false'));
    readable();
    clickCompany('Back to company');
    expect(root.querySelector('[data-open-discard]:not([hidden])')?.textContent).toContain('clears your introduction');
    clickCompany('Keep working');
    readable();
    clickCompany('Back to company');
    clickCompany('Discard local changes');
    expect(kept().textContent).toBe('');
  });

it.each([
  ['not_saved', 'The draft was not saved. Nothing was changed. Your introduction is still here. Prepare it again to try once more.'],
  ['watch_limit', 'Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Nothing was saved or changed. Close some programs, then try again. Your introduction is still here.'],
  ['busy', 'The draft was not saved. Nothing was changed. Your introduction is still here. Prepare it again to try once more.'],
] as const)('prepares the kept words and CV again after a save answers %s', async (status, message) => {
  let reads = 0, readable = true, short = false;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') {
      return readable ? { ...beforeOfficialCheck, evidence: id(40 + ++reads) } : null;
    }
    return nativeCompanyRoute(command);
  });
  const visit = vi.fn<Invoke>(async (_, args) => {
    const { operation } = args?.request as { operation: string };
    // The native command which never got its turn is rejected with this word.
    if (operation !== 'prepare' && status === 'busy') throw 'busy';
    if (operation !== 'prepare') return { status };
    return short ? { status: 'watch_limit' }
      : { status: 'ready', requestId: id(33), head: 0, documents: [provided(31), provided(32)] };
  });
  await openCompanyDetail(call, railCompany, true, true, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  clickCompany('Prepare an open application');
  const selected = () => root.querySelector<HTMLSelectElement>('[data-open-application] select')!;
  await vi.waitFor(() => expect(selected().closest('[hidden]')).toBeNull());
  selected().selectedIndex = 2;
  // This DOM refreshes its selected options only after the tree changes.
  selected().options[2].setAttribute('value', selected().options[2].value);
  selected().dispatchEvent(new Event('change', { bubbles: true }));
  const introduction = 'I would help with rail schedules.';
  companyField<HTMLTextAreaElement>('Your introduction', introduction);
  clickCompany('Review draft');
  clickCompany('Save draft');
  const panel = () => root.querySelector<HTMLElement>('[data-open-application]')!;
  const said = () => panel().querySelector('[data-open-status]')!.textContent;
  const kept = () => panel().querySelector('[data-open-refused-text]')!;
  await vi.waitFor(() => expect(said()).toBe(message));
  expect(kept().closest('[hidden]')).toBeNull();
  expect(kept().textContent).toBe(introduction);
  expect(document.activeElement).toBe(companyButton('Prepare again'));

  // A company which cannot be read leaves the words where they are.
  readable = false;
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(said()).toBe('Could not read the saved company evidence. Your introduction is still here. Try again.'));
  expect(kept().textContent).toBe(introduction);
  expect(companyButton('Prepare again').getAttribute('aria-disabled')).toBe('false');
  // Leaving still asks, also when the company could not be read.
  clickCompany('Back to company');
  expect(panel().querySelector('[data-open-discard]:not([hidden])')?.textContent).toContain('was not saved and will be cleared');
  clickCompany('Keep working');
  expect(document.activeElement).toBe(companyButton('Prepare again'));

  // A shortage which lasts keeps them on the new page too.
  readable = true;
  short = true;
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(said()).toContain('Close some programs, then try again.'));
  await vi.waitFor(() => expect(companyButton('Prepare again').getAttribute('aria-disabled')).toBe('false'));
  expect(kept().closest('[hidden]')).toBeNull();
  expect(kept().textContent).toBe(introduction);
  expect(document.activeElement).toBe(companyButton('Prepare again'));

  short = false;
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review draft'));
  expect(panel().querySelector<HTMLTextAreaElement>('textarea')!.value).toBe(introduction);
  expect(selected().selectedOptions[0].textContent).toContain(id(32));
  expect(visit.mock.calls.filter(([, args]) => (args?.request as { operation: string }).operation === 'save'))
    .toHaveLength(1);
});

it.each(['changed', 'unavailable', 'wrong_publisher'] as const)(
  'explains why the private note is not offered at source %s', async checkStatus => {
    enableCompanyNotes();
    const call = vi.fn<Invoke>(async command => {
      if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
      if (command === 'read_followed_company') return { ...beforeOfficialCheck, checkStatus };
      return nativeCompanyRoute(command);
    });
    await openCompanyDetail(call, railCompany, false);
    await vi.waitFor(() => expect(root.querySelector('[data-company-note-held]')?.textContent)
      .toContain('only while its official source is confirmed. A note you saved is kept.'));
  });

it('names the storage a profile lacks and offers nothing for it', async () => {
  enableCompanyNotes();
  let answer = 'no-storage';
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return beforeOfficialCheck;
    if (command === 'visit_company_note') return { status: answer };
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, false);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  const shown = () => root.querySelector('.private-experience')!.textContent;
  await vi.waitFor(() => expect(shown()).toContain('This Career profile has no storage for private notes.'));
  expect([...root.querySelectorAll('.private-experience button')].map(button => button.textContent))
    .toEqual(['Close private note']);
  answer = 'unavailable';
  companyButton('Close private note').click();
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(shown()).toContain('The private note is unavailable.'));
  expect(shown()).not.toContain('earlier Kareero version');
  expect(shown()).not.toContain('first note was being saved');
});

type DraftReply = (operation: string) => unknown;
const draftOperation = (args: unknown) => (args as { request: { operation: string } }).request.operation;
const draftPanel = () => root.querySelector<HTMLElement>('[data-open-application]')!;
const draftSaid = () => draftPanel().querySelector('[data-open-status]')!.textContent;
const closedNote = () => root.querySelector('[data-company-closed-note]')?.textContent;
const closedWords = () => root.querySelector<HTMLTextAreaElement>('[data-company-closed-words] textarea');
const closedTexts = () => [...root.querySelectorAll('[data-company-closed-words]')].map(field =>
  [field.querySelector('label')!.textContent, field.querySelector('textarea')!.value]);
const ready = () => ({ status: 'ready', requestId: id(33), head: 0, documents: [provided(31)] });
const keptIntroduction = 'I would help with rail schedules.';
const closedAfterShortage = 'Kareero can no longer show this company. Your introduction was not saved. Copy it now if you want to keep it. Then close some programs and open this goal again.';
const closedWithoutWords = 'Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Close some programs, then open this goal again.';

/** Open a company whose reads and drafts answer as the test decides. */
async function openDraftPage(draft: DraftReply, read: (count: number) => unknown = () => undefined,
  other: (command: string) => unknown = () => undefined) {
  let reads = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') {
      const count = ++reads;
      return await read(count) ?? { ...beforeOfficialCheck, evidence: id(40 + count) };
    }
    return other(command) ?? nativeCompanyRoute(command);
  });
  const visit = vi.fn<Invoke>(async (_, args) => await draft(draftOperation(args)));
  await openCompanyDetail(call, railCompany, true, true, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  return { call, visit };
}

async function saveIntroduction() {
  clickCompany('Prepare an open application');
  const select = () => draftPanel().querySelector('select')!;
  await vi.waitFor(() => expect(select().closest('[hidden]')).toBeNull());
  select().selectedIndex = 1;
  // This DOM refreshes its selected options only after the tree changes.
  select().options[1].setAttribute('value', select().options[1].value);
  select().dispatchEvent(new Event('change', { bubbles: true }));
  companyField<HTMLTextAreaElement>('Your introduction', keptIntroduction);
  clickCompany('Review draft');
  clickCompany('Save draft');
}

function expectClosedView(message: string) {
  expect(closedNote()).toBe(message);
  expect(root.querySelector('[data-open-application]')).toBeNull();
  expect(root.querySelector('[data-company-reason]')).toBeNull();
  expect(root.textContent).not.toContain(source.excerpt);
  expect(() => companyButton('Prepare again')).toThrow();
}

function expectKeptWords() {
  const field = closedWords()!;
  expect(field.value).toBe(keptIntroduction);
  expect(field.readOnly).toBe(true);
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, keptIntroduction.length]);
}

function leaveClosedView() {
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-discard]:not([hidden])')?.textContent).toContain('was not saved and will be cleared');
  clickCompany('Keep working');
  expectKeptWords();
  action('back-from-followed-companies').click();
  clickCompany('Discard local changes');
  expect(closedWords()).toBeNull();
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-note]')).toBeNull();
}

it('keeps the words and offers no new preparation when a refused save closed the visit', async () => {
  await openDraftPage(operation => operation === 'prepare' ? ready() : { status: 'watch_limit_closed' });
  await saveIntroduction();
  await vi.waitFor(() => expect(closedNote()).toBeTruthy());
  expectClosedView(closedAfterShortage);
  expectKeptWords();
  leaveClosedView();
});

it('says to open the goal again when a shortage closed the visit before any words', async () => {
  await openDraftPage(() => ({ status: 'watch_limit_closed' }));
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(closedNote()).toBeTruthy());
  expectClosedView(closedWithoutWords);
  expect(closedWords()).toBeNull();
  expect(document.activeElement?.textContent).toBe(closedWithoutWords);
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-note]')).toBeNull();
});

it.each(['preparation', 'read'] as const)(
  'keeps the words when the visit is closed at the %s after Prepare again', async moment => {
    let saved = false;
    await openDraftPage(operation => {
      if (operation === 'save') { saved = true; return { status: 'watch_limit' }; }
      return saved ? { status: 'watch_limit_closed' } : ready();
    }, count => {
      if (moment === 'read' && count > 1) throw 'stale_parent';
      return undefined;
    });
    await saveIntroduction();
    await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
    clickCompany('Prepare again');
    await vi.waitFor(() => expect(closedNote()).toBeTruthy());
    expectClosedView(closedAfterShortage);
    expectKeptWords();
    leaveClosedView();
  });

const closedUnsettled = 'Kareero can no longer show this company and could not confirm whether your draft was saved. Copy your introduction now if you want to keep it. Then open this goal again. If the draft was saved, Saved drafts lists it.';

/** A refused first save, then the same words prepared again up to the form. */
async function prepareRefusedAgain(afterRefusal: DraftReply, other?: (command: string) => unknown) {
  let refused = false;
  await openDraftPage(operation => {
    if (operation === 'prepare') return ready();
    if (!refused) { refused = true; return { status: 'watch_limit' }; }
    return afterRefusal(operation);
  }, undefined, other);
  await saveIntroduction();
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review draft'));
}

it.each(['save', 'check'] as const)(
  'does not call prepared-again words unsaved when the %s of them closes the visit', async moment => {
    await prepareRefusedAgain(operation => {
      if (operation === moment) throw 'stale_parent';
      return { status: 'unconfirmed' };
    });
    clickCompany('Review draft');
    clickCompany('Save draft');
    if (moment === 'check') {
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Check saved draft'));
      clickCompany('Check saved draft');
    }
    await vi.waitFor(() => expect(closedNote()).toBeTruthy());
    expectClosedView(closedUnsettled);
    expectKeptWords();
    expect(root.querySelector('label[for="company-closed-introduction"]')!.textContent).toBe('Your introduction');
    action('back-from-followed-companies').click();
    expect(root.querySelector('[data-company-closed-discard]:not([hidden])')?.textContent)
      .toContain('This clears your introduction from this page. Any draft already saved stays in Saved drafts.');
    expect(root.textContent).not.toContain('not saved');
  });

it.each(['save', 'check'] as const)(
  'keeps first-saved words and does not call them unsaved when the %s of them closes the visit', async moment => {
    await openDraftPage(operation => {
      if (operation === 'prepare') return ready();
      if (operation === moment) throw 'stale_parent';
      return { status: 'unconfirmed' };
    });
    await saveIntroduction();
    if (moment === 'check') {
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Check saved draft'));
      clickCompany('Check saved draft');
    }
    await vi.waitFor(() => expect(closedNote()).toBeTruthy());
    expectClosedView(closedUnsettled);
    expectKeptWords();
    expect(root.textContent).not.toContain('not saved');
  });

it('says that a preparation which waited too long was not started', async () => {
  await openDraftPage(() => { throw 'busy'; });
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(draftSaid()).toBe('Kareero was still busy with your previous step, so this one was not started. Try again in a moment.'));
  expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('false');
});

it.each(['form', 'review'] as const)(
  'keeps prepared-again words as unsaved when the visit closes at the %s', async stage => {
    enableCompanyNotes();
    await prepareRefusedAgain(() => ready(), command => {
      if (command === 'visit_company_note') throw 'stale_parent';
      return undefined;
    });
    if (stage === 'review') clickCompany('Review draft');
    await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
    pressPrivateNote('Open private note');
    await vi.waitFor(() => expect(closedNote()).toBeTruthy());
    expectClosedView(closedAfterShortage.replace('Then close some programs and open', 'Then open'));
    expect(closedWords()!.value).toBe(keptIntroduction);
  });

it.each(['form', 'review'] as const)(
  'keeps first words which were never sent when the visit closes at the %s', async stage => {
    enableCompanyNotes();
    await openDraftPage(() => ready(), undefined, command => {
      if (command === 'visit_company_note') throw 'stale_parent';
      return undefined;
    });
    clickCompany('Prepare an open application');
    const select = () => draftPanel().querySelector('select')!;
    await vi.waitFor(() => expect(select().closest('[hidden]')).toBeNull());
    companyField<HTMLTextAreaElement>('Your introduction', keptIntroduction);
    if (stage === 'review') {
      select().selectedIndex = 1;
      // This DOM refreshes its selected options only after the tree changes.
      select().options[1].setAttribute('value', select().options[1].value);
      select().dispatchEvent(new Event('change', { bubbles: true }));
      clickCompany('Review draft');
    }
    await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
    pressPrivateNote('Open private note');
    await vi.waitFor(() => expect(closedNote()).toBeTruthy());
    expectClosedView(closedAfterShortage.replace('Then close some programs and open', 'Then open'));
    expectKeptWords();
    leaveClosedView();
  });

it('offers the read at once when words are discarded while a later page reads the company', async () => {
  const held = deferred<unknown>();
  let saved = false;
  await openDraftPage(operation => {
    if (operation === 'save') { saved = true; return { status: 'watch_limit' }; }
    return saved ? { status: 'watch_limit' } : ready();
  }, count => count === 3 ? held.promise : undefined);
  await saveIntroduction();
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(draftSaid()?.endsWith('Close some programs, then try again.')).toBe(true));
  await vi.waitFor(() => expect(companyButton('Prepare again').getAttribute('aria-disabled')).toBe('false'));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(draftSaid()).toBe('Reading saved company evidence…'));
  clickCompany('Go back to the list');
  clickCompany('Discard local changes');
  expect(draftSaid()).toBe('Read saved company evidence again before preparing another draft.');
  const read = companyButton('Read saved company evidence');
  expect(read.hidden).toBe(false);
  expect(document.activeElement).toBe(read);
  held.resolve({ ...beforeOfficialCheck, evidence: id(60) });
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(read.isConnected).toBe(true);
  clickCompany('Read saved company evidence');
  await vi.waitFor(() => expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('false'));
});

it('says that a private note comes first and reads nothing', async () => {
  enableCompanyNotes();
  let saved = false;
  const page = await openDraftPage(operation => {
    if (operation === 'save') { saved = true; return { status: 'watch_limit' }; }
    return saved ? { status: 'watch_limit' } : ready();
  }, () => undefined, command => command === 'visit_company_note'
    ? { status: 'ready', editor: id(451), text: null } : undefined);
  await saveIntroduction();
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(draftSaid()?.endsWith('Close some programs, then try again.')).toBe(true));
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  companyField<HTMLTextAreaElement>('Your private note', 'Ask about the night shift.');
  const reads = () => page.call.mock.calls.filter(([command]) => command === 'read_followed_company').length;
  const before = reads();
  clickCompany('Prepare again');
  await Promise.resolve();
  expect(draftSaid()).toBe('Save or discard your private note first, then choose Prepare again. Your introduction is still here.');
  expect(reads()).toBe(before);
  expect(draftPanel().querySelector('[data-open-refused-text]')!.textContent).toBe(keptIntroduction);
});

it('offers to read the company again after a failed read, also after the words are discarded', async () => {
  let saved = false;
  const page = await openDraftPage(operation => {
    if (operation === 'save') { saved = true; return { status: 'watch_limit' }; }
    return saved ? { status: 'watch_limit' } : ready();
  }, count => count === 3 ? 'unreadable' : undefined);
  await saveIntroduction();
  await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(draftSaid()?.endsWith('Close some programs, then try again.')).toBe(true));
  clickCompany('Prepare again');
  await vi.waitFor(() => expect(draftSaid()).toContain('Could not read the saved company evidence.'));
  const read = () => companyButton('Read saved company evidence');
  expect(read().hidden).toBe(false);
  expect(read().getAttribute('aria-disabled')).toBeNull();
  clickCompany('Back to company');
  clickCompany('Discard local changes');
  expect(draftSaid()).toBe('Read saved company evidence again before preparing another draft.');
  expect(document.activeElement).toBe(read());
  const prepares = page.visit.mock.calls.length;
  clickCompany('Read saved company evidence');
  await vi.waitFor(() => expect(companyButton('Prepare an open application').getAttribute('aria-disabled')).toBe('false'));
  expect(page.visit.mock.calls.length).toBe(prepares);
});

it.each(['preparation', 'read'] as const)(
  'does not bring back words discarded while the %s after Prepare again runs', async moment => {
    const held = deferred<unknown>();
    let saved = false;
    await openDraftPage(operation => {
      if (operation === 'save') { saved = true; return { status: 'watch_limit' }; }
      return saved && moment === 'preparation' ? held.promise : ready();
    }, count => moment === 'read' && count === 2 ? held.promise : undefined);
    await saveIntroduction();
    await vi.waitFor(() => expect(document.activeElement).toBe(companyButton('Prepare again')));
    clickCompany('Prepare again');
    await vi.waitFor(() => expect(draftSaid()).toBe(moment === 'read'
      ? 'Reading saved company evidence…' : 'Checking the official invitation and your CVs…'));
    // Leaving the company page asks, also while this runs.
    clickCompany('Go back to the list');
    clickCompany('Discard local changes');
    held.resolve(moment === 'read' ? { ...beforeOfficialCheck, evidence: id(60) } : ready());
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(draftPanel().querySelector('textarea')!.value).toBe('');
    expect(draftPanel().querySelector('[data-open-refused-text]')!.textContent).toBe('');
    expect(draftPanel().querySelector('[data-open-stage="editing"]')!.hasAttribute('hidden')).toBe(true);
    expect(draftSaid()).not.toContain('still here');
  });

const stoppedPanel = () => root.querySelector<HTMLElement>('[data-followed-companies-workspace]')!;
const stoppedButtons = () => [...stoppedPanel().querySelectorAll('button')].map(button => button.textContent);
const stoppedText = () => [...stoppedPanel().querySelectorAll('p')].map(paragraph => paragraph.textContent);
const companiesHeading = () => root.querySelector('#followed-companies-heading');
const setUpText = 'The first save did not finish, and Kareero found no saved followed company for this profile. '
  + 'Setting up again prepares empty storage on this computer. You can then enter it again. Nothing already saved is changed.';
const olderVersionWarning = 'An earlier version of Kareero cannot open this Career profile afterwards.';

async function openStopped(shelf: () => unknown, act: () => unknown = () => null) {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'read_followed_companies_shelf') return shelf();
    if (command === 'set_up_followed_companies_again' || command === 'finish_followed_companies_save') return act();
    return nativeCompanyRoute(command);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(stoppedText().length).toBeGreaterThan(0));
  const sent = () => call.mock.calls.map(([name]) => name)
    .filter(name => name === 'set_up_followed_companies_again' || name === 'finish_followed_companies_save');
  return { call, sent };
}

it.each([
  { shelf: { status: 'set_up_again', newEntry: true }, text: [setUpText, olderVersionWarning],
    button: ['Set up followed companies again'], line: 'The first save did not finish.' },
  { shelf: { status: 'set_up_again', newEntry: false }, text: [setUpText],
    button: ['Set up followed companies again'], line: 'The first save did not finish.' },
  { shelf: { status: 'unfinished_first_follow' }, text: ['Your first company was saved, but the list was not finished. '
    + 'Finishing makes your followed companies available again and does not follow the company a second time. '
    + 'It is listed under the goal where you followed it.'],
  button: ['Finish the interrupted save'], line: 'A save did not finish.' },
  { shelf: { status: 'unfinished_save' }, text: ['Kareero stopped while saving. The last change is not confirmed as saved. '
    + 'Your earlier records are unavailable until that save is finished.'],
  button: ['Finish the interrupted save'], line: 'A save did not finish.' },
  { shelf: { status: 'unusable' }, text: ['Kareero found storage for this record that it cannot use. It was left unchanged.'],
    button: [], line: 'Followed companies cannot be used.' },
])('says a stopped list as $shelf.status and writes nothing', async ({ shelf, text, button, line }) => {
  const { call, sent } = await openStopped(() => shelf);
  expect(stoppedText()).toEqual(text);
  expect(stoppedButtons()).toEqual(button);
  expect(status()).toBe(line);
  expect(sent()).toEqual([]);
  expect(call.mock.calls.map(([name]) => name).filter(name => name !== 'open_saved_goal_entry'))
    .toEqual(['enter_followed_companies', 'read_followed_companies_shelf']);
});

it('sets up once, announces it and shows the empty list with focus on the heading', async () => {
  const answer = deferred<unknown>();
  let shelf: unknown = { status: 'set_up_again', newEntry: true };
  const { call, sent } = await openStopped(() => shelf, () => answer.promise);
  const button = companyButton('Set up followed companies again');
  button.focus();
  button.click();
  button.click();
  expect(button.textContent).toBe('Setting up followed companies again…');
  expect(button.getAttribute('aria-disabled')).toBe('true');
  expect(status()).toBe('Setting up followed companies again…');
  expect(root.querySelector('#followed-companies-answer')?.getAttribute('aria-live')).toBe('polite');
  await vi.waitFor(() => expect(sent()).toEqual(['set_up_followed_companies_again']));
  expect(call).toHaveBeenCalledWith('set_up_followed_companies_again', entryInput(id(3)));
  shelf = { status: 'empty' };
  answer.resolve(null);
  await vi.waitFor(() => expect(status()).toBe('Followed companies are set up again.'));
  expect(companyButton('Follow a company')).toBeTruthy();
  expect(root.textContent).not.toContain(setUpText);
  expect(document.activeElement).toBe(companiesHeading());
});

it('keeps the state and its button when the turn of a set up did not come', async () => {
  const { sent } = await openStopped(() => ({ status: 'set_up_again', newEntry: false }), () => Promise.reject('busy'));
  const button = companyButton('Set up followed companies again');
  button.focus();
  button.click();
  await vi.waitFor(() => expect(status()).toBe(
    'Kareero was still busy with your previous step, so this one was not started. Try again in a moment.'));
  expect(companyButton('Set up followed companies again')).toBe(button);
  expect(button.getAttribute('aria-disabled')).toBeNull();
  expect(document.activeElement).toBe(button);
  button.click();
  await vi.waitFor(() => expect(sent()).toHaveLength(2));
});

it.each([
  { state: { status: 'set_up_again', newEntry: true }, press: 'Set up followed companies again',
    unanswered: 'Kareero could not confirm the setup. You can try again.', line: 'Setup is not confirmed.',
    done: 'Followed companies are set up again.' },
  { state: { status: 'unfinished_first_follow' }, press: 'Finish the interrupted save',
    unanswered: 'Kareero could not confirm that the save was finished. You can try again.',
    line: 'The finished save is not confirmed.', done: 'The interrupted save is finished.' },
  { state: { status: 'unfinished_save' }, press: 'Finish the interrupted save',
    unanswered: 'Kareero could not confirm that the save was finished. You can try again.',
    line: 'The finished save is not confirmed.',
    done: 'Your earlier records are available again. The change you were saving was not saved. Enter it again.' },
])('offers the action of $state.status again without an answer, then says what is back', async ({ state, press, unanswered, line, done }) => {
  let shelf: unknown = state;
  let answered = false;
  const { sent } = await openStopped(() => shelf, () => answered ? null : Promise.reject(new Error('No response')));
  companyButton(press).focus();
  companyButton(press).click();
  await vi.waitFor(() => expect(status()).toBe(line));
  expect(stoppedText()[0]).toBe(unanswered);
  expect(document.activeElement).toBe(companyButton(press));
  answered = true;
  shelf = { status: 'available', companies: [railCompany] };
  companyButton(press).click();
  await vi.waitFor(() => expect(status()).toBe(done));
  expect(sent()).toHaveLength(2);
  expect(root.querySelector(`[data-company-row="${railCompany.company}"]`)).toBeTruthy();
});

it('removes a stopped state and its button when the visit is withdrawn during the action', async () => {
  await openStopped(() => ({ status: 'set_up_again', newEntry: true }), () => Promise.reject('stale_parent'));
  companyButton('Set up followed companies again').focus();
  companyButton('Set up followed companies again').click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are unavailable for this goal.'));
  expect(stoppedPanel().childElementCount).toBe(0);
  expect(document.activeElement).toBe(action('back-from-followed-companies'));
});

const typedReason = () => root.querySelector('[data-company-typed-reason]');

async function followAnAlreadyFollowed(reason: string) {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'already_followed', company: railCompany };
      case 'read_followed_company': return beforeOfficialCheck;
      case 'retire_company_review': return null;
      case 'retire_company_evidence': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, reason, 'Go back to the list');
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')).toBeTruthy());
}

it('shows a reason which an already followed company did not keep beside the saved one and asks before it goes', async () => {
  await followAnAlreadyFollowed('Another rail reason');
  expect(typedReason()?.querySelector('h3')?.textContent).toBe('The reason you just typed (not saved)');
  expect(typedReason()?.querySelector('p')?.textContent).toBe('Another rail reason');
  expect(root.querySelector('[data-company-reason]')?.textContent).toBe(beforeOfficialCheck.reason);
  const asked = root.querySelector<HTMLElement>('[data-company-unsaved]')!;
  companyButton('Go back to the list').click();
  expect(asked.hidden).toBe(false);
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  companyButton('Stay here').click();
  expect(asked.hidden).toBe(true);
  expect(document.activeElement?.id).toBe('company-detail-heading');
  action('back-from-followed-companies').click();
  expect(asked.hidden).toBe(false);
  expect(typedReason()).toBeTruthy();
  companyButton('Discard reason').click();
  expect(typedReason()).toBeNull();
  expect(document.activeElement).toBe(root.querySelector(`[data-company-row="${railCompany.company}"]`));
});

it('says nothing about a reason which equals the saved one', async () => {
  await followAnAlreadyFollowed(beforeOfficialCheck.reason);
  expect(typedReason()).toBeNull();
  companyButton('Go back to the list').click();
  expect(root.querySelector('[data-company-action="open-form"]')).toBeTruthy();
});

it.each([
  { command: 'review_company_source', press: 'Look up official source', unsettled: false,
    message: 'Kareero can no longer show this company. Your reason for following and the page address you typed were not saved. Copy them now if you want to keep them. Then open this goal again.' },
  { command: 'submit_company_follow', press: 'Follow company', unsettled: true,
    message: 'Kareero can no longer show this company and could not confirm whether it was followed. Copy your reason and the page address you typed now if you want to keep them. Then open this goal again. If the company was followed, Followed companies lists it.' },
])('keeps a typed reason and address when the visit closes during $command', async ({ command: withdrawn, press, unsettled, message }) => {
  const call = vi.fn<Invoke>(async command => {
    if (command === withdrawn) throw 'stale_parent';
    if (command === 'read_followed_companies_shelf') return { status: 'empty' };
    if (command === 'review_company_source') return { review: id(22), goal: goal.title, firstUse: false, source };
    if (command === 'retire_company_review') return null;
    return nativeCompanyRoute(command);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyField<HTMLTextAreaElement>('Why you follow', 'Rail opportunities');
  if (press === 'Follow company') {
    companyButton('Look up official source').click();
    await vi.waitFor(() => expect(companyButton(press).getAttribute('aria-disabled')).not.toBe('true'));
  }
  companyButton(press).focus();
  companyButton(press).click();
  await vi.waitFor(() => expect(closedNote()).toBe(message));
  const field = closedWords()!;
  expect(field.value).toBe('Rail opportunities');
  expect(field.readOnly).toBe(true);
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, field.value.length]);
  expect(closedTexts()).toEqual([
    [unsettled ? 'Your reason for following' : 'Your reason for following (not saved)', 'Rail opportunities'],
    [unsettled ? 'The page address you typed' : 'The page address you typed (not saved)', source.sourceUrl],
  ]);
  action('back-from-followed-companies').click();
  expect(root.querySelector<HTMLElement>('[data-company-closed-discard]')!.hidden).toBe(false);
  expect(root.querySelector('[data-company-closed-discard] p')?.textContent).toBe(unsettled
    ? 'This clears your reason and the page address from this page. If the company was followed, it stays followed.'
    : 'Your reason for following and the page address you typed were not saved and will be cleared.');
  clickCompany('Discard local changes');
  expect(closedWords()).toBeNull();
  expect(closedNote()).toBe('Your words were cleared. Open this goal again to continue.');
});

it.each([
  { during: 'typing', removed: 'Your unsaved private note was removed.' },
  { during: 'saving', removed: 'Kareero could not confirm the change to your private note and removed what you typed from this page.' },
])('says that a private note was removed when the visit closes while $during', async ({ during, removed }) => {
  enableCompanyNotes();
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'read_followed_companies_shelf') return { status: 'available', companies: [railCompany] };
    if (command === 'read_followed_company') return { ...beforeOfficialCheck, more: id(70) };
    if (command === 'read_followed_company_history') throw 'stale_parent';
    if (command === 'visit_company_note') {
      if ((args?.input as { action: string }).action === 'save') throw 'stale_parent';
      return { status: 'ready', editor: id(451), text: null };
    }
    if (command === 'retire_company_evidence') return null;
    return nativeCompanyRoute(command);
  });
  await openCompanyDetail(call, railCompany, true);
  await vi.waitFor(() => expect(companyButton('Open private note')).toBeTruthy());
  pressPrivateNote('Open private note');
  await vi.waitFor(() => expect(companyButton('Add note')).toBeTruthy());
  pressPrivateNote('Add note');
  companyField<HTMLTextAreaElement>('Your private note', 'A private line');
  if (during === 'saving') pressPrivateNote('Save note');
  else clickCompany('Load earlier observations');
  await vi.waitFor(() => expect(closedNote()).toBe(
    'Kareero can no longer show this company. ' + removed + ' Open this goal again to continue.'));
  expect(root.textContent).not.toContain('A private line');
  expect(closedWords()).toBeNull();
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-note]')).toBeNull();
});

const stoppedWords = () => [...root.querySelectorAll('[data-company-stopped-words]')].map(field => {
  const input = field.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea')!;
  return [field.querySelector('label')!.textContent, input.value, input.readOnly];
});
const bothStopped = [['Official company page', source.sourceUrl, true], ['Why you follow', 'Rail opportunities', true]];
const unsavedCopy = () => root.querySelector('[data-company-unsaved]:not([hidden]) [data-company-unsaved-copy]')?.textContent;

it('shows the stopped state after a Check which cannot confirm and brings the typed text back after set up', async () => {
  let shelf: unknown = { status: 'empty' };
  let set = false;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return shelf;
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: true, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow':
        if (!set) shelf = { status: 'set_up_again', newEntry: false };
        return { status: 'unconfirmed' };
      case 'set_up_followed_companies_again':
        set = true;
        shelf = { status: 'empty' };
        return null;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  companyButton('Check this follow').focus();
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(status()).toBe('The first save did not finish.'));
  expect(stoppedText()).toContain(setUpText);
  expect(stoppedWords()).toEqual(bothStopped);
  const button = companyButton('Set up followed companies again');
  expect(document.activeElement).toBe(button);
  expect(call).toHaveBeenCalledWith('retire_company_review', { input: { entry: id(3), review: id(22) } });
  action('back-from-followed-companies').click();
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  expect(unsavedCopy()).toBe('Your reason for following and the page address you typed will be cleared.');
  companyButton('Stay here').click();
  expect(document.activeElement).toBe(button);
  button.click();
  await vi.waitFor(() => expect(status()).toBe('Followed companies are set up again. What you wrote is not saved yet.'));
  const url = root.querySelector<HTMLInputElement>('[data-company-url]')!;
  const reason = root.querySelector<HTMLTextAreaElement>('[data-company-reason-field]')!;
  expect([url.value, url.readOnly, reason.value, reason.readOnly])
    .toEqual([source.sourceUrl, false, 'Rail opportunities', false]);
  expect(root.querySelector('[data-company-followed]')).toBeNull();
  expect(document.activeElement).toBe(companiesHeading());
  expect(call.mock.calls.filter(([name]) => name === 'review_company_source')).toHaveLength(1);
  companyButton('Go back to the list').click();
  expect(unsavedCopy()).toBe('Your reason for following and the page address you typed will be cleared.');
});

it('names the followed companies above the typed text after finishing a first follow', async () => {
  let shelf: unknown = { status: 'empty' };
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return shelf;
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: true, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow':
        shelf = { status: 'unfinished_first_follow' };
        return { status: 'unconfirmed' };
      case 'finish_followed_companies_save':
        shelf = { status: 'available', companies: [railCompany] };
        return null;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(status()).toBe('A save did not finish.'));
  expect(stoppedWords()).toEqual(bothStopped);
  companyButton('Finish the interrupted save').focus();
  companyButton('Finish the interrupted save').click();
  await vi.waitFor(() => expect(status()).toBe('The interrupted save is finished.'));
  expect(root.querySelector('[data-company-followed] h3')?.textContent).toBe('Followed for this goal');
  expect([...root.querySelectorAll('[data-company-followed] li')].map(item => item.textContent))
    .toEqual(['Alder Works · alder.example · Rail']);
  expect(root.querySelector<HTMLTextAreaElement>('[data-company-reason-field]')!.value).toBe('Rail opportunities');
});

async function lookUpInAStoppedList(reason: string) {
  let shelf: unknown = { status: 'empty' };
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return shelf;
      case 'review_company_source':
        shelf = { status: 'set_up_again', newEntry: true };
        throw new Error('Unavailable');
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyField<HTMLTextAreaElement>('Why you follow', reason);
  companyButton('Look up official source').focus();
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(status()).toBe('The first save did not finish.'));
  return call;
}

it('says that the list stopped, not that the page is wrong, when a lookup fails because of it', async () => {
  await lookUpInAStoppedList('Rail opportunities');
  expect(root.textContent).not.toContain('could not be verified');
  expect(stoppedWords()).toEqual(bothStopped);
  expect(document.activeElement).toBe(companyButton('Set up followed companies again'));
  action('back-from-followed-companies').click();
  companyButton('Discard reason').click();
  expect(stoppedWords()).toEqual([]);
  expect(document.activeElement).toBe(companyButton('Set up followed companies again'));
  action('back-from-followed-companies').click();
  expect(root.querySelector('.followed-companies')).toBeNull();
});

it('asks about an address typed alone beside a stopped state', async () => {
  await lookUpInAStoppedList('');
  expect(stoppedWords()).toEqual([bothStopped[0]]);
  action('back-from-followed-companies').click();
  expect(unsavedCopy()).toBe('The page address you typed will be cleared.');
  expect(companyButton('Discard address')).toBeTruthy();
});

it('shows no state for a visit which was left while the list was read again', async () => {
  const reread = deferred<unknown>();
  let reads = 0;
  const { sent } = await openStopped(() => ++reads === 2 ? reread.promise : { status: 'set_up_again', newEntry: false });
  companyButton('Set up followed companies again').click();
  await vi.waitFor(() => expect(reads).toBe(2));
  expect(sent()).toHaveLength(1);
  action('back-from-followed-companies').click();
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(stoppedButtons()).toEqual(['Set up followed companies again']));
  reread.resolve({ status: 'empty' });
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(stoppedButtons()).toEqual(['Set up followed companies again']);
  expect(status()).toBe('The first save did not finish.');
});

it('keeps a typed address alone when the visit closes', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'review_company_source') throw 'stale_parent';
    if (command === 'read_followed_companies_shelf') return { status: 'empty' };
    return nativeCompanyRoute(command);
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyButton('Look up official source').focus();
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(closedNote()).toBe('Kareero can no longer show this company. The page address you typed was not saved. Copy it now if you want to keep it. Then open this goal again.'));
  expect(closedTexts()).toEqual([['The page address you typed (not saved)', source.sourceUrl]]);
  expect(document.activeElement).toBe(closedWords());
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-discard] p')?.textContent)
    .toBe('The page address you typed was not saved and will be cleared.');
  clickCompany('Discard local changes');
  expect(closedNote()).toBe('The page address you typed was cleared. Open this goal again to continue.');
});

it('says that nothing was saved when the visit closes after Check proved it', async () => {
  let checks = 0;
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'unconfirmed' };
      case 'check_company_follow':
        if (++checks === 2) throw 'stale_parent';
        return { status: 'not_saved', retry: id(61) };
      default: return nativeCompanyRoute(command);
    }
  });
  await openUnconfirmedCompanyFollow(call, 'Rail opportunities');
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(companyButton('Retry follow')).toBeTruthy());
  await vi.waitFor(() => expect(companyButton('Check this follow').getAttribute('aria-disabled')).toBeNull());
  companyButton('Check this follow').click();
  await vi.waitFor(() => expect(closedNote()).toContain('were not saved.'));
  expect(closedNote()).not.toContain('could not confirm');
});

async function followAlreadyFollowedWith(
  read: () => unknown, openApplicationInvoke?: Invoke, priorities?: Invoke,
  other: (command: string) => unknown = () => undefined,
) {
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return { status: 'already_followed', company: railCompany };
      case 'read_followed_company': return read();
      case 'retire_company_review': return null;
      case 'retire_company_evidence': return null;
      default: return other(command) ?? nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call, true, true, openApplicationInvoke, priorities);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  companyField<HTMLTextAreaElement>('Why you follow', 'Another rail reason');
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).not.toBe('true'));
  companyButton('Follow company').focus();
  companyButton('Follow company').click();
  await vi.waitFor(() => expect(typedReason()).toBeTruthy());
  return call;
}

it('carries the typed reason to View saved company when focus stayed on the form', async () => {
  const answer = deferred<unknown>();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'read_followed_companies_shelf': return { status: 'empty' };
      case 'review_company_source': return { review: id(22), goal: goal.title, firstUse: false, source };
      case 'submit_company_follow': return answer.promise;
      case 'read_followed_company': return beforeOfficialCheck;
      case 'retire_company_review': return null;
      default: return nativeCompanyRoute(command);
    }
  });
  await openSavedGoal(call);
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(companyButton('Follow a company')).toBeTruthy());
  companyButton('Follow a company').click();
  companyField<HTMLInputElement>('Official company page', source.sourceUrl);
  const reason = companyField<HTMLTextAreaElement>('Why you follow', 'Another rail reason');
  companyButton('Look up official source').click();
  await vi.waitFor(() => expect(companyButton('Follow company').getAttribute('aria-disabled')).not.toBe('true'));
  companyButton('Follow company').focus();
  companyButton('Follow company').click();
  reason.focus();
  answer.resolve({ status: 'already_followed', company: railCompany });
  await vi.waitFor(() => expect(companyButton('View saved company')).toBeTruthy());
  companyButton('View saved company').click();
  expect(typedReason()?.querySelector('p')?.textContent).toBe('Another rail reason');
});

it('keeps the reason beside the saved one when the visit closes', async () => {
  const saved = deferred<unknown>();
  const answer = followAlreadyFollowedWith(() => saved.promise);
  await answer;
  saved.resolve(Promise.reject('stale_parent'));
  await vi.waitFor(() => expect(closedNote()).toBe('Kareero can no longer show this company. Your reason for following was not saved. Copy it now if you want to keep it. Then open this goal again.'));
  expect(closedTexts()).toEqual([['Your reason for following (not saved)', 'Another rail reason']]);
});

it('says that an introduction and a reason are both kept when the visit closes', async () => {
  const visit = vi.fn<Invoke>(async (_, args) =>
    draftOperation(args) === 'prepare' ? ready() : { status: 'watch_limit_closed' });
  await followAlreadyFollowedWith(() => beforeOfficialCheck, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  await saveIntroduction();
  await vi.waitFor(() => expect(closedNote()).toBe(closedAfterShortage
    + ' Your reason for following is kept here too, and was not saved.'));
  expect(closedTexts()).toEqual([
    ['Your introduction (not saved)', keptIntroduction],
    ['Your reason for following (not saved)', 'Another rail reason'],
  ]);
  action('back-from-followed-companies').click();
  expect(root.querySelector('[data-company-closed-discard] p')?.textContent)
    .toBe('Your introduction was not saved and will be cleared. Your reason for following will be cleared too.');
});

it('still asks about an unsaved introduction after Discard reason', async () => {
  const visit = vi.fn<Invoke>(async () => ready());
  await followAlreadyFollowedWith(() => beforeOfficialCheck, visit);
  await vi.waitFor(() => expect(companyButton('Prepare an open application')).toBeTruthy());
  clickCompany('Prepare an open application');
  await vi.waitFor(() => expect(draftPanel().querySelector('select')!.closest('[hidden]')).toBeNull());
  companyField<HTMLTextAreaElement>('Your introduction', keptIntroduction);
  clickCompany('Go back to the list');
  clickCompany('Discard reason');
  expect(typedReason()).toBeNull();
  expect(root.querySelector('[data-open-discard]:not([hidden])')).toBeTruthy();
  expect(root.querySelector('[data-company-action="open-form"]')).toBeNull();
});

it.each([
  { press: 'Check official source', command: 'check_company_official_source', reply: { status: 'unchanged' } },
  { press: 'Open source website', command: 'open_company_source_website', reply: { status: 'handed_off' } },
])('$press stays with the company and keeps the typed reason without asking', async ({ press, command, reply }) => {
  let reads = 0;
  const call = await followAlreadyFollowedWith(
    () => ({ ...beforeOfficialCheck, evidence: id(40 + ++reads), checkStatus: 'unchanged' }),
    undefined, undefined, sent => sent === command ? reply : undefined);
  await vi.waitFor(() => expect(companyButton(press)).toBeTruthy());
  companyButton(press).focus();
  companyButton(press).click();
  await vi.waitFor(() => expect(call.mock.calls.filter(([name]) => name === command)).toHaveLength(1));
  if (command === 'check_company_official_source') await vi.waitFor(() => expect(reads).toBe(2));
  expect(unsavedCopy()).toBeUndefined();
  expect(typedReason()?.querySelector('p')?.textContent).toBe('Another rail reason');
});

it('opens priorities without asking, and asks about the typed reason on the company when leaving them', async () => {
  const priorities = vi.fn<Invoke>().mockResolvedValue(emptyPriorityView);
  await followAlreadyFollowedWith(() => beforeOfficialCheck, undefined, priorities);
  const opener = await vi.waitFor(() => companyButton('Priorities for this goal'));
  opener.click();
  expect(root.querySelector('.company-priorities')).toBeTruthy();
  action('back-from-followed-companies').click();
  expect(root.querySelector('.company-priorities')).toBeNull();
  expect(document.activeElement?.textContent).toBe('Leave without saving?');
  expect(typedReason()?.closest('[hidden]')).toBeNull();
});
