import { afterEach, expect, it, vi } from 'vitest';
import { openPersonGoal } from './retained-search-entry';
import { agentReadTimeoutMs } from './local-agent-session';
import type { Invoke } from './local-goals';

const id = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;
const goal = { id: id(1), title: 'Local employment', aim: null, createdAt: '2026-07-14T12:05:10.000Z' };
const agent = { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
  vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
const request = (entry: string) => ({ input: { entry } });
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
afterEach(() => vi.useRealTimers());

it('transfers the original Direct parent to both typed children and returns without reopening the goal', async () => {
  const handles = [id(3), id(4), id(5), id(6)];
  const call = vi.fn<Invoke>(async command => command === 'open_saved_goal_entry' ? { goal, entry: id(2) } : handles.shift());
  const parent = openPersonGoal(goal.id, call);
  expect(await parent.goal).toEqual(goal);
  const company = parent.entry.openFeature('followed_companies')!;
  expect(parent.entry.openFeature('verified_openings')).toBeUndefined();
  expect(await company.useCurrent(async child => child)).toBe(id(3));
  const returned = company.returnToParent()!;
  expect(company.returnToParent()).toBeUndefined();
  expect(await company.useCurrent(async () => { throw Error('retired'); })).toBeNull();
  const verified = returned.openFeature('verified_openings')!;
  expect(await verified.useCurrent(async child => child)).toBe(id(5));
  const direct = verified.returnToParent()!;
  await direct.list();
  expect(call.mock.calls).toEqual([
    ['open_saved_goal_entry', { input: { id: goal.id } }], ['enter_followed_companies', request(id(2))],
    ['return_from_followed_companies', request(id(3))], ['enter_verified_openings', request(id(4))],
    ['return_from_verified_openings', request(id(5))], ['list_retained_panta_collections', request(id(6))],
  ]);
});

it('limits the person Agent to verified openings and restores its actual parent without a second goal open', async () => {
  let opens = 0;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_person_agent') return { entry: id(3), session: agent };
    if (command === 'enter_verified_openings') return opens++ ? id(6) : id(4);
    if (command === 'return_from_verified_openings') return id(5);
    throw Error('unexpected command');
  });
  const session = openPersonGoal(goal.id, call).entry.move('enter_person_agent')!;
  expect(session.openFeature('followed_companies')).toBeUndefined();
  const first = session.openFeature('verified_openings')!;
  expect(await first.useCurrent(async child => child)).toBe(id(4));
  const back = first.returnToParent()!;
  expect(back.openFeature('followed_companies')).toBeUndefined();
  expect(await back.openFeature('verified_openings')!.useCurrent(async child => child)).toBe(id(6));
  expect(call).toHaveBeenCalledWith('enter_verified_openings', request(id(3)));
  expect(call).toHaveBeenCalledWith('enter_verified_openings', request(id(5)));
  expect(call.mock.calls.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(1);
});

it('suppresses work that returns after leaving a child and releases exactly that retired child', async () => {
  const result = deferred<string>();
  const started = deferred<string>();
  const call = vi.fn<Invoke>(async command => command === 'open_saved_goal_entry' ? { goal, entry: id(2) } : id(3));
  const child = openPersonGoal(goal.id, call).entry.openFeature('verified_openings')!;
  const late = child.useCurrent(async entry => { started.resolve(entry); return result.promise; });
  expect(await started.promise).toBe(id(3));
  child.close();
  result.resolve('earlier selection');
  expect(await late).toBeNull();
  expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', request(id(3)));
  expect(child.returnToParent()).toBeUndefined();
});

it('returns from a denied feature to the same parent and can later use a separately checked transition', async () => {
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_followed_companies') throw Error('Held');
    if (command === 'enter_verified_openings') return id(3);
  });
  const company = openPersonGoal(goal.id, call).entry.openFeature('followed_companies')!;
  const work = vi.fn(async () => 'unexpected');
  expect(await company.useCurrent(work)).toBeNull();
  const next = company.returnToParent()!.openFeature('verified_openings')!;
  expect(await next.useCurrent(async child => child)).toBe(id(3));
  expect(work).not.toHaveBeenCalled();
  expect(call).toHaveBeenCalledWith('enter_verified_openings', request(id(2)));
  expect(call.mock.calls.map(([name]) => name)).not.toContain('return_from_followed_companies');
});

it('retires a late child after the acquisition deadline without sending another goal open', async () => {
  vi.useFakeTimers();
  const delayed = deferred<string>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'enter_verified_openings') return delayed.promise;
  });
  const child = openPersonGoal(goal.id, call).entry.openFeature('verified_openings')!;
  const work = vi.fn(async () => 'late');
  const pending = child.useCurrent(work);
  await vi.advanceTimersByTimeAsync(agentReadTimeoutMs + 1);
  expect(await pending).toBeNull();
  delayed.resolve(id(3));
  await vi.advanceTimersByTimeAsync(0);
  expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', request(id(3)));
  expect(work).not.toHaveBeenCalled();
});

it('opens application history only from the saved goal and returns using the exact selected child', async () => {
  const handles = [id(6), id(7)];
  const call = vi.fn<Invoke>(async command => command === 'open_saved_goal_entry' ? { goal, entry: id(2) } : handles.shift());
  const parent = openPersonGoal(goal.id, call).entry;
  const row = { campaignId: id(3), assessmentId: id(4) };
  expect(parent.openApplicationHistory({ ...row, assessmentId: 'missing' })).toBeUndefined();
  const child = parent.openApplicationHistory(row)!;
  expect(parent.openApplicationHistory(row)).toBeUndefined();
  expect(await child.useCurrent(async handle => handle)).toBe(id(6));
  const direct = child.returnToParent()!;
  await direct.list();
  expect(call.mock.calls).toEqual([
    ['open_saved_goal_entry', { input: { id: goal.id } }],
    ['enter_prior_application_history', { input: { entry: id(2), row } }],
    ['return_from_prior_application_history', request(id(6))],
    ['list_retained_panta_collections', request(id(7))],
  ]);
  const personAgent = openPersonGoal(goal.id, call).entry.move('enter_person_agent')!;
  expect(personAgent.openApplicationHistory(row)).toBeUndefined();
});

it('retires a delayed native document-history move after the new owner was withdrawn', async () => {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
  const delayed = deferred<string>();
  const started = deferred<void>();
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'move_saved_materials_entry') { started.resolve(); return delayed.promise; }
    return null;
  });
  try {
    const parent = openPersonGoal(goal.id, call);
    await parent.goal;
    const history = parent.entry.moveMaterials('open_history')!;
    await started.promise;
    history.close();
    delayed.resolve(id(3));
    expect(await history.ready()).toBe(false);
    expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', request(id(3)));
  } finally { Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__'); }
});
