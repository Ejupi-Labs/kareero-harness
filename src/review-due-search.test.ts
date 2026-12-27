// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createOnlineDiscovery } from './local-online-discovery';
import type { Goal, Invoke } from './local-goals';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const checkedAt = 1797000000;
const goal: Goal = { id: id(1), title: 'Support', aim: null, createdAt: '2026-12-01T10:20:30Z' };
const other: Goal = { ...goal, id: id(2), createdAt: '2026-12-02T10:20:30Z' };
const row = { goal: { id: other.id, title: other.title, createdAt: other.createdAt }, campaignId: id(21), revision: 3,
  query: 'Warehouse support', intervalMinutes: 60, nextDue: checkedAt - 60, expiresAt: checkedAt + 3600,
  used: 1, maxRuns: 4, backgroundEnabled: false, paused: false, revoked: false,
  unresolvedCurrent: false, unresolvedEarlier: false,
  last: { kind: 'attempt', revision: 3, startedAt: checkedAt - 3660, outcome: 'completed' } };
const first = { ...row, goal: { id: goal.id, title: goal.title, createdAt: goal.createdAt }, campaignId: id(20),
  nextDue: checkedAt + 60 };
const plan = { goalId: other.id, connectionId: id(40), connectionGeneration: id(41), query: row.query,
  allowedDomains: ['example.test'], maxCandidates: 7, intervalMinutes: row.intervalMinutes,
  maxRuns: row.maxRuns, expiresAt: row.expiresAt };
const campaign = { campaignId: row.campaignId, revision: row.revision, plan, nextDue: row.nextDue,
  used: row.used, status: 'active', attempts: [], effectiveSearchBudget: { maxWebCalls: 2, maxOutputTokens: 1024 } };
const status = { version: 1, status: 'ok', campaigns: [campaign],
  choices: { connections: [{ id: plan.connectionId, generation: plan.connectionGeneration, model: 'Synthetic model' }] } };
const page = (rows: unknown[], previous: boolean, next: boolean) =>
  ({ version: 1, status: 'page', checkedAt, hasPrevious: previous, hasNext: next, rows });
const selection = (value = row) => ({ version: 1, status: 'selection', checkedAt, row: value });
const envelope = (action: string, extra = {}) => ({ input: { version: 1, action, ...extra } });
const pending = () => { let resolve!: (value: unknown) => void; const promise = new Promise<unknown>(done => { resolve = done; }); return { promise, resolve }; };
const flush = async () => { for (let n = 0; n < 64; n++) await Promise.resolve(); };
const disposals: Array<() => void> = [];
afterEach(() => { disposals.splice(0).forEach(dispose => dispose()); document.body.replaceChildren(); vi.restoreAllMocks(); });

function mount(activity: Invoke, discovery: Invoke) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(Date, 'now').mockReturnValue(checkedAt * 1000);
  const host = document.body.appendChild(document.createElement('main'));
  const native = vi.fn(activity), online = vi.fn(discovery);
  const app = mountApp(host, { entrance: false, campaignActivityInvoke: native,
    onlineDiscovery: createOnlineDiscovery(online), makeId: () => id(90), adapter: {
      today: async () => ({ ok: true as const, value: goal }), get: async () => ({ ok: true as const, value: goal }),
      listSavedGoals: async () => ({ ok: true as const, value: { goals: [other], nextGoalId: null } }),
      create: async () => { throw Error('Unexpected goal mutation'); },
    } });
  disposals.push(app.dispose);
  const button = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('button')]
    .find(node => node.textContent?.trim() === label && !node.closest('[hidden], [inert]'))!;
  const press = async (target: HTMLButtonElement) => {
    expect(target).toBeTruthy(); target.focus();
    const init = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
    if (target.dispatchEvent(new KeyboardEvent('keydown', init))) target.click();
    target.dispatchEvent(new KeyboardEvent('keyup', init)); await flush();
  };
  return { host, native, online, button, press };
}

const firstPage = page([first], false, true), laterPage = page([row], true, false);
const selectInput = envelope('select', { goalId: other.id, campaignId: row.campaignId, revision: row.revision });
const statusInput = { input: { goalId: other.id, action: 'status', request: { version: 1, includeChoices: true, campaignId: row.campaignId } } };

it('reviews the later same-title goal and runs its exact occurrence once', async () => {
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(laterPage);
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockResolvedValueOnce({ version: 1, status: 'completed',
    operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  const view = mount(activity, discovery); await flush();
  await view.press(view.button('Campaign activity'));
  await view.press(view.button('Next'));
  expect(view.online).not.toHaveBeenCalled();
  const opener = view.button('Review due search');
  await view.press(opener);
  expect(document.activeElement).toBe(view.host.querySelector('.campaign-due-review h1'));
  expect(document.activeElement?.textContent).toBe('Review due search');
  expect(view.button('Back to campaign activity')).toBeTruthy();
  expect(view.host.textContent).toContain(row.query);
  expect(view.host.textContent).toContain('Synthetic model');
  expect(view.host.textContent).toContain('example.test');
  expect(view.host.textContent).toContain('1024');
  expect(view.host.textContent).toContain('7');
  expect(view.host.textContent).not.toContain(plan.connectionId);
  const run = view.button('Run due search');
  run.focus(); run.click(); run.click(); await flush();
  expect(view.online.mock.calls).toEqual([
    ['goal_campaign_search', statusInput],
    ['goal_campaign_search', { input: { goalId: other.id, action: 'run_due', request: { version: 1, requestId: id(90),
      campaignId: row.campaignId, expectedRevision: row.revision, expectedDue: row.nextDue } } }],
  ]);
  await view.press(view.button('Back to campaign activity'));
  expect(document.activeElement).toBe(view.button('Review due search'));
  expect(view.native.mock.calls).toEqual([
    ['read_campaign_activity', envelope('first')], ['read_campaign_activity', envelope('after', { campaignId: first.campaignId })],
    ['read_campaign_activity', selectInput], ['read_campaign_activity', envelope('after', { campaignId: first.campaignId })],
  ]);
});

it('returns to the same campaign history when the due action is no longer available', async () => {
  const notDue = { ...row, nextDue: checkedAt + 60 };
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(page([notDue], true, false));
  const view = mount(activity, vi.fn<Invoke>().mockResolvedValue(status)); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search')); await view.press(view.button('Back to campaign activity'));
  expect(view.button('Review due search')).toBeUndefined();
  expect(document.activeElement).toBe(view.button('Review recorded runs'));
  expect(view.host.textContent).toContain(row.campaignId);
  expect(view.online.mock.calls).toEqual([['goal_campaign_search', statusInput]]);
});

it.each(['due', 'settings'] as const)('preserves the current action on a late change after return from %s', async target => {
  const delayed = pending();
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockReturnValueOnce(delayed.promise);
  const view = mount(activity, vi.fn<Invoke>().mockResolvedValue(status)); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search')); await view.press(view.button('Back to campaign activity'));
  const due = view.button('Review due search'), settings = view.button('Run settings');
  const history = view.button('Review recorded runs');
  (target === 'due' ? due : settings).focus();
  delayed.resolve(page([{ ...row, nextDue: checkedAt + 3600 }], true, false));
  await flush();
  expect(due.isConnected).toBe(false);
  expect(document.activeElement).toBe(target === 'due' ? history : settings);
  expect(view.online.mock.calls).toEqual([['goal_campaign_search', statusInput]]);
});

it('retires a delayed status on Back without moving focus or starting work', async () => {
  const delayed = pending();
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(laterPage);
  const view = mount(activity, vi.fn<Invoke>().mockReturnValueOnce(delayed.promise)); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search'));
  const back = view.button('Back to campaign activity');
  await view.press(back);
  const focus = document.activeElement;
  const selected = document.getSelection()!;
  const range = document.createRange(); range.selectNodeContents(focus!); selected.removeAllRanges(); selected.addRange(range);
  const text = selected.toString();
  delayed.resolve(status); await flush();
  expect(document.activeElement).toBe(focus);
  expect(selected.toString()).toBe(text);
  expect(view.host.textContent).not.toContain('Synthetic model');
  expect(view.online.mock.calls).toEqual([['goal_campaign_search', statusInput]]);
  selected.removeAllRanges();
});

it('does not publish a late run after leaving and does not repeat the request', async () => {
  const delayed = pending();
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(laterPage);
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockReturnValueOnce(delayed.promise);
  const view = mount(activity, discovery); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search'));
  const run = view.button('Run due search');
  run.focus(); run.click(); run.click(); await flush();
  await view.press(view.button('Back to campaign activity'));
  const focus = document.activeElement;
  const before = view.host.textContent;
  expect(before).toContain('Search completed');
  delayed.resolve({ version: 1, status: 'completed', operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  await flush();
  expect(document.activeElement).toBe(focus);
  expect(view.host.textContent).toBe(before);
  expect(view.online.mock.calls.map(([name, args]) => [name, (args?.input as { action: string }).action])).toEqual([
    ['goal_campaign_search', 'status'], ['goal_campaign_search', 'run_due'],
  ]);
});
