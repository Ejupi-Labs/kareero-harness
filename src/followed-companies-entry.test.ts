// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';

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
  root = document.createElement('div');
  document.body.append(root);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  root.remove();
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

async function openSavedGoal(call: Invoke) {
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    get: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: vi.fn(),
  };
  dispose = mountApp(root, { adapter, retainedInvoke: call, entrance: false }).dispose;
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-recent"]')).toBeTruthy());
  action('open-recent').click();
  await vi.waitFor(() => expect(root.querySelector('[data-action="open-agent"]')).toBeTruthy());
}

it('opens and returns to a fresh Direct parent without a second saved-goal open', async () => {
  const child = deferred<string>();
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') {
      return (args?.input as { entry: string }).entry === id(2) ? child.promise : id(5);
    }
    if (command === 'return_from_followed_companies') return id(4);
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error(`Unexpected navigation command: ${command}`);
  });

  await openSavedGoal(call);
  action('open-followed-companies').click();
  expect(document.activeElement?.textContent).toBe('Followed companies');
  expect(root.querySelector('main')?.textContent).toContain(goal.title);
  expect(status()).toBe('Opening followed companies…');

  const back = action('back-from-followed-companies');
  back.focus();
  child.resolve(id(3));
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(document.activeElement).toBe(back);
  expect(root.querySelector('main')?.textContent).not.toContain('No followed companies');

  back.click();
  expect(document.activeElement).toBe(action('open-followed-companies'));
  action('open-followed-companies').click();
  await vi.waitFor(() => expect(status()).toBe('Saved company records are unavailable.'));
  expect(call.mock.calls).toEqual([
    ['open_saved_goal_entry', { input: { id: goal.id } }],
    ['enter_followed_companies', entryInput(id(2))],
    ['return_from_followed_companies', entryInput(id(3))],
    ['enter_followed_companies', entryInput(id(4))],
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
