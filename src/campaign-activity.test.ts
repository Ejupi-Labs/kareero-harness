// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import type { Goal, Invoke } from './local-goals';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const goal: Goal = { id: id(1), title: 'Find my next role', aim: null, createdAt: '2026-12-01T10:20:30Z' };
const later = { ...goal, id: id(2) };
const checkedAt = 1797000000;
const first = {
  goal: { id: goal.id, title: goal.title, createdAt: goal.createdAt }, campaignId: id(20), revision: 3,
  query: 'Warehouse engineer', intervalMinutes: 60, nextDue: checkedAt - 60, expiresAt: checkedAt,
  used: 2, maxRuns: 2, backgroundEnabled: false, paused: true, revoked: false,
  unresolvedCurrent: false, unresolvedEarlier: true,
  last: { kind: 'attempt', revision: 2, startedAt: checkedAt - 3600, outcome: 'uncertain' },
};
const second = { ...first, goal: { ...first.goal, id: later.id }, campaignId: id(21),
  paused: false, used: 0, expiresAt: checkedAt + 3600, unresolvedEarlier: false, last: { kind: 'none' } };
const page = (rows = [first, second], hasPrevious = false, hasNext = false) =>
  ({ version: 1, status: 'page', checkedAt, hasPrevious, hasNext, rows });
const envelope = (action: string, extra = {}) => ({ input: { version: 1, action, ...extra } });
const command = 'read_campaign_activity';
const mounted: Array<() => void> = [];
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});
const flush = async () => { for (let count = 0; count < 48; count++) await Promise.resolve(); };

function openApp(activity: Invoke) {
  const native = vi.fn<Invoke>(async (name, args) => {
    if (name === command) return activity(name, args);
    if (name === 'list_goal_campaign_controls') {
      return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: second.campaignId,
        revision: second.revision, controlRevision: 1, backgroundEnabled: false, paused: false, revoked: false, unsettled: false }] };
    }
    if (name === 'manage_installed_campaign_worker') throw 'platform_unsupported';
    throw Error('Unexpected activity command ' + name);
  });
  const host = document.body.appendChild(document.createElement('main'));
  const options = { entrance: false, campaignActivityInvoke: native, adapter: {
    today: async () => ({ ok: true as const, value: goal }), get: async () => ({ ok: true as const, value: goal }),
    listSavedGoals: async () => ({ ok: true as const, value: { goals: [later], nextGoalId: null } }),
    create: async () => { throw Error('Unexpected goal write'); },
  } };
  const instance = mountApp(host, options);
  mounted.push(instance.dispose);
  const buttons = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('button')]
    .filter(button => button.textContent?.trim() === label && !button.closest('[hidden], [inert]'));
  const button = (label: string) => buttons(label)[0];
  const key = async (target: HTMLButtonElement) => {
    expect(target).toBeTruthy();
    target.focus();
    const init = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
    if (target.dispatchEvent(new KeyboardEvent('keydown', init))) target.click();
    target.dispatchEvent(new KeyboardEvent('keyup', init));
    await flush();
  };
  return { host, native, button, buttons, key };
}

it('opens only by intent and returns to the exact campaign and Today control', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second })
    .mockResolvedValueOnce(page());
  const view = openApp(answer);
  await flush();
  const opener = view.button('Campaign activity');
  expect([...opener.closest('ul')!.querySelectorAll('button')].map(button => button.textContent)).toEqual([
    'Browser inbox', 'Listings', 'Applications', 'Campaign activity',
  ]);
  opener.focus();
  document.documentElement.scrollTop = 73;
  expect(view.native).not.toHaveBeenCalled();
  await view.key(opener);
  expect(view.host.textContent).toContain(first.campaignId);
  expect(view.host.textContent).toContain(second.campaignId);
  expect(view.host.textContent).toContain('An earlier search is unconfirmed');
  expect(view.host.textContent).toMatch(/paused/i);
  expect(view.host.textContent).toMatch(/expired/i);
  expect(view.host.textContent).toMatch(/run limit reached/i);
  expect(view.buttons('Run settings')).toHaveLength(2);
  await view.key(view.buttons('Run settings')[1]);
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  expect(view.host.textContent).toContain(second.campaignId);
  expect(view.host.textContent).toContain(second.goal.id);
  await view.key(view.button('Back to campaign activity'));
  expect(document.activeElement).toBe(view.buttons('Run settings')[1]);
  await view.key(view.button('Back to Today'));
  expect(document.activeElement).toBe(view.button('Campaign activity'));
  expect(document.documentElement.scrollTop).toBe(73);
  expect(view.native.mock.calls).toEqual([
    [command, envelope('first')],
    [command, envelope('select', { goalId: second.goal.id, campaignId: second.campaignId, revision: second.revision })],
    ['list_goal_campaign_controls', { input: { goalId: second.goal.id, campaignId: second.campaignId } }],
    ['manage_installed_campaign_worker', { input: { version: 1, action: 'status' } }],
    [command, envelope('first')],
  ]);
});

it('uses exact page anchors and keeps stale or invalid results away from Run settings', async () => {
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page([first], false, true))
    .mockResolvedValueOnce(page([second], true))
    .mockResolvedValueOnce({ version: 1, status: 'stale' })
    .mockResolvedValueOnce(page([first], false, true))
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: { ...first, query: 'Replaced search' } });
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Next'));
  expect(view.host.textContent).toContain(second.campaignId);
  expect(view.host.textContent).not.toContain(first.campaignId);
  await view.key(view.button('Previous'));
  expect(view.host.textContent).toMatch(/earlier check/i);
  expect(view.host.textContent).toContain(second.campaignId);
  expect(view.buttons('Run settings').filter(button => !button.disabled && button.getAttribute('aria-disabled') !== 'true')).toHaveLength(0);
  await view.key(view.button('First page'));
  await view.key(view.button('Run settings'));
  expect(view.host.textContent).not.toContain('Replaced search');
  expect(view.host.textContent).not.toContain('Campaign run settings');
  expect(view.native.mock.calls).toEqual([
    [command, envelope('first')],
    [command, envelope('after', { campaignId: first.campaignId })],
    [command, envelope('before', { campaignId: second.campaignId })],
    [command, envelope('first')],
    [command, envelope('select', { goalId: first.goal.id, campaignId: first.campaignId, revision: first.revision })],
  ]);
});

it('refuses a crossed page, distinguishes verified empty, and retires a late refresh', async () => {
  let release!: (reply: unknown) => void;
  const pending = new Promise(resolve => { release = resolve; });
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page([second, first]))
    .mockResolvedValueOnce(page([])).mockReturnValueOnce(pending);
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  expect(view.host.textContent).toMatch(/could not (read|check) campaign activity/i);
  expect(view.buttons('Run settings')).toEqual([]);
  await view.key(view.button('Refresh'));
  expect(view.host.textContent).toContain('No saved campaign searches');
  await view.key(view.button('Refresh'));
  await view.key(view.button('Back to Today'));
  release(page()); await flush();
  expect(document.activeElement).toBe(view.button('Campaign activity'));
  expect(view.host.textContent).not.toContain(first.campaignId);
  expect(view.native.mock.calls).toEqual(Array.from({ length: 3 }, () => [command, envelope('first')]));
});

it('opens Run settings on a click without prior button focus', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second });
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  const opener = view.buttons('Run settings')[1];
  expect(document.activeElement).not.toBe(opener);
  opener.click();
  await flush();
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  expect(view.native.mock.calls.map(([name]) => name)).toEqual([
    command, command, 'list_goal_campaign_controls', 'manage_installed_campaign_worker',
  ]);
});

it('does not open settings on a late clicked selection after focus moves', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let release!: (reply: unknown) => void;
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  const opener = view.buttons('Run settings')[1];
  opener.click();
  expect(document.activeElement).toBe(opener);
  const back = view.button('Back to Today');
  back.focus();
  release({ version: 1, status: 'selection', checkedAt, row: second });
  await flush();
  expect(document.activeElement).toBe(back);
  expect(view.host.textContent).not.toContain('Campaign run settings');
  expect(view.native.mock.calls.map(([name]) => name)).toEqual([command, command]);
});

it.each([
  { label: 'same plan', returned: second, same: true },
  { label: 'changed goal', returned: { ...second, goal: first.goal }, same: false },
  { label: 'changed revision', returned: { ...second, revision: second.revision + 1 }, same: false },
])('returns from settings on a reverse page with $label', async ({ returned, same }) => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const third = { ...second, campaignId: id(22) };
  const reverse = { campaignId: third.campaignId };
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page([first], false, true))
    .mockResolvedValueOnce(page([second], true, true))
    .mockResolvedValueOnce(page([third], true))
    .mockResolvedValueOnce(page([second], true, true))
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second })
    .mockResolvedValueOnce(page([returned], true, true));
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Next'));
  await view.key(view.button('Next'));
  await view.key(view.button('Previous'));
  expect(view.host.textContent).toContain(second.campaignId);
  expect(view.host.textContent).not.toContain(third.campaignId);
  const opener = view.button('Run settings');
  await view.key(opener);
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  await view.key(view.button('Back to campaign activity'));
  expect(answer.mock.calls.at(-1)).toEqual([command, envelope('before', reverse)]);
  if (same) {
    expect(document.activeElement).toBe(opener);
  } else {
    expect(document.activeElement).toBe(view.host.querySelector('#campaign-activity-heading'));
    expect(view.host.querySelector('[role="status"]')?.textContent).toMatch(/selected campaign.*changed/i);
  }
  expect(view.native.mock.calls.map(([name]) => name)).toEqual([
    command, command, command, command, command, 'list_goal_campaign_controls', 'manage_installed_campaign_worker', command,
  ]);
});

it.each([
  { label: 'a current unresolved attempt', row: { ...second, unresolvedCurrent: true, last: { kind: 'unavailable' } }, allowed: false },
  { label: 'a completed current attempt', row: { ...second, last: { kind: 'attempt', revision: second.revision, startedAt: checkedAt, outcome: 'completed' } }, allowed: false },
  { label: 'only earlier unresolved history', row: { ...first, used: 0 }, allowed: true },
])('checks zero runs used with $label', async ({ row, allowed }) => {
  const view = openApp(vi.fn<Invoke>().mockResolvedValueOnce(page([row])));
  await flush();
  await view.key(view.button('Campaign activity'));
  expect(view.buttons('Run settings')).toHaveLength(allowed ? 1 : 0);
  expect(view.host.querySelector('[role="status"]')?.textContent).toMatch(
    allowed ? /saved campaign activity checked/i : /could not check campaign activity/i,
  );
  expect(view.native.mock.calls).toEqual([[command, envelope('first')]]);
});
