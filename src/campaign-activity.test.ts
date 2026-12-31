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

function openApp(activity: Invoke, settings?: Invoke) {
  const native = vi.fn<Invoke>(async (name, args) => {
    if (name === command) return activity(name, args);
    if (settings) return settings(name, args);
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

it('names a pause after lost replies and shows a search that was never sent without using a run', async () => {
  const lost = { ...second, paused: true, pausedAfterLostReplies: true };
  const offline = { ...first, unresolvedEarlier: false, paused: false, used: 0,
    last: { kind: 'attempt', revision: first.revision, startedAt: checkedAt - 60, outcome: 'not_sent' } };
  const view = openApp(vi.fn<Invoke>().mockResolvedValueOnce(page([offline, lost])));
  await flush();
  await view.key(view.button('Campaign activity'));
  expect(view.host.textContent).toContain('Not sent: no connection');
  expect(view.host.textContent).toContain('Paused after three searches without a confirmed reply');
  expect(view.host.textContent).toContain('under this plan wait too. Open Run settings to resume');
});

it('offers no Resume after lost replies when no approved run is left', async () => {
  const spent = { ...second, paused: true, pausedAfterLostReplies: true, used: second.maxRuns, unresolvedCurrent: true,
    last: { kind: 'attempt', revision: second.revision, startedAt: checkedAt - 60, outcome: 'uncertain' } };
  const view = openApp(vi.fn<Invoke>().mockResolvedValueOnce(page([spent])));
  await flush();
  await view.key(view.button('Campaign activity'));
  expect(view.host.textContent).toContain('under this plan wait too');
  expect(view.host.textContent).not.toContain('Open Run settings to resume');
});

it('offers no Resume after lost replies when the plan has expired', async () => {
  const ended = { ...second, paused: true, pausedAfterLostReplies: true, used: 0, expiresAt: checkedAt };
  const view = openApp(vi.fn<Invoke>().mockResolvedValueOnce(page([ended])));
  await flush();
  await view.key(view.button('Campaign activity'));
  expect(view.host.textContent).toContain('under this plan wait too');
  expect(view.host.textContent).not.toContain('Open Run settings to resume');
});

function viewportAt960By700(control: HTMLElement, top: number) {
  const descriptor = Object.getOwnPropertyDescriptor(window, 'visualViewport');
  Object.defineProperty(window, 'visualViewport', {
    configurable: true, value: { offsetTop: 0, offsetLeft: 0, width: 960, height: 700 },
  });
  mounted.push(() => {
    if (descriptor) Object.defineProperty(window, 'visualViewport', descriptor);
    else Reflect.deleteProperty(window, 'visualViewport');
  });
  const originalY = Object.getOwnPropertyDescriptor(window, 'scrollY');
  const startingOffset = 100;
  let offset = startingOffset;
  Object.defineProperty(window, 'scrollY', { configurable: true, get: () => offset });
  mounted.push(() => {
    if (originalY) Object.defineProperty(window, 'scrollY', originalY);
    else Reflect.deleteProperty(window, 'scrollY');
  });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((position?: number | ScrollToOptions, y?: number) => {
    offset = Math.max(0, typeof position === 'number' ? (y ?? offset) : (position?.top ?? offset));
  });
  vi.spyOn(control, 'getBoundingClientRect').mockImplementation(
    () => new DOMRect(32, top + startingOffset - offset, 236.2, 48),
  );
  return scroll;
}

it.each([
  { edge: 'bottom', top: 651.7, clipped: true },
  { edge: 'top', top: 2, clipped: true },
  { edge: 'within the outline clearance', top: 646, clipped: false },
])('keeps the existing settings return button focused and its outline visible at $edge', async ({ top, clipped }) => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page([second]))
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second });
  const view = openApp(activity);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Run settings'));
  const back = view.button('Back to campaign activity');
  const scroll = viewportAt960By700(back, top);
  const outline = 3 + 3;
  const before = back.getBoundingClientRect();
  expect(before.top - outline < 0 || before.bottom + outline > 700).toBe(clipped);
  expect(scroll).not.toHaveBeenCalled();

  back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', shiftKey: top < 6, bubbles: true }));
  back.focus(); // jsdom does not move focus as the default action of Tab or Shift+Tab.
  await flush();
  const after = back.getBoundingClientRect();
  expect(document.activeElement).toBe(back);
  expect(after.top - outline).toBeGreaterThanOrEqual(0);
  expect(after.bottom + outline).toBeLessThanOrEqual(700);
  if (!clipped) expect(scroll).not.toHaveBeenCalled();
  expect(view.native.mock.calls.map(([name]) => name)).toEqual([
    command, command, 'list_goal_campaign_controls', 'manage_installed_campaign_worker',
  ]);
});

it('orders the selected goal and single-search controls ahead of technical evidence and device-wide actions', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second });
  const view = openApp(activity, async (name) => {
    if (name === 'list_goal_campaign_controls') {
      return { version: 1, nextAfterCampaignId: null, campaigns: [{
        campaignId: second.campaignId, revision: second.revision, controlRevision: 1,
        backgroundEnabled: false, paused: false, revoked: false, unsettled: false,
      }] };
    }
    if (name === 'manage_installed_campaign_worker') {
      return { version: 1, status: 'state', launcher: {
        revision: 1, intent: 'enabled', registration: 'owned', configured: true,
        installedReleaseCurrent: true, running: true,
      } };
    }
    throw Error('Unexpected settings operation ' + name);
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  const opener = view.buttons('Run settings')[1];
  const card = opener.closest('section')!;
  const precedes = (before: Node, after: Node) =>
    expect(before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const paragraph = (scope: ParentNode, literal: string) =>
    [...scope.querySelectorAll('p')].find(item => item.textContent?.trim() === literal)!;
  precedes(card.querySelector('h2')!, opener);
  precedes(paragraph(card, second.query), opener);
  precedes(paragraph(card, 'Eligible time reached'), opener);
  precedes(opener, card.querySelector('summary')!);
  precedes(opener, card.querySelector('dl')!);
  expect(card.textContent).toContain(second.campaignId);
  expect(view.buttons('Run settings')[0].getAttribute('aria-label')).not.toBe(opener.getAttribute('aria-label'));
  expect(view.host.textContent).toContain('An earlier search is unconfirmed');

  await view.key(opener);
  const settings = (document.activeElement as HTMLElement).closest('section')!;
  const selectedQuery = paragraph(settings, second.query);
  const ownReference = paragraph(settings, 'Campaign ' + second.campaignId);
  precedes(selectedQuery, ownReference);
  expect(settings.textContent).toContain(second.goal.title);
  expect(settings.textContent).not.toContain(first.campaignId);
  const campaign = view.button('Pause campaign').closest('section')!;
  const device = view.button('Pause worker on this device').closest('section')!;
  expect(campaign.querySelector('h2')?.textContent).toBe('This campaign');
  expect(device.querySelector('h2')?.textContent).toBe('Worker on this device');
  precedes(campaign, device);
  expect(campaign.contains(view.button('Revoke authorization'))).toBe(true);
  expect(device.textContent).toContain('Device controls apply to all campaigns');
  expect(view.buttons('Confirm revocation')).toEqual([]);
});

it.each([{ moved: false }, { moved: true }])('keeps the original search through one Pause and both returns when focus moved is $moved', async ({ moved }) => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let settlePause!: () => void;
  const pause = new Promise<void>(resolve => { settlePause = resolve; });
  let paused = false;
  const state = () => ({ controlRevision: paused ? 2 : 1, backgroundEnabled: false, paused, revoked: false });
  const selected = { version: 1, status: 'selection', checkedAt, row: second };
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page([first], false, true))
    .mockResolvedValueOnce(page([second], true))
    .mockResolvedValueOnce(selected).mockResolvedValueOnce(page([{ ...second, paused: true }], true));
  const view = openApp(activity, async (name, args) => {
    if (name === 'list_goal_campaign_controls') {
      expect(args).toEqual({ input: { goalId: second.goal.id, campaignId: second.campaignId } });
      return { version: 1, nextAfterCampaignId: null, campaigns: [{
        campaignId: second.campaignId, revision: second.revision, ...state(), unsettled: false,
      }] };
    }
    if (name === 'manage_installed_campaign_worker') {
      expect(args).toEqual({ input: { version: 1, action: 'status' } });
      throw 'platform_unsupported';
    }
    if (name === 'update_goal_campaign_control') {
      await pause;
      paused = true;
      return { version: 1, status: 'control_updated', campaignId: second.campaignId,
        revision: second.revision, control: state() };
    }
    throw Error('Unexpected settings operation ' + name);
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Next'));
  const opener = view.button('Run settings');
  await view.key(opener);

  const heading = document.activeElement as HTMLElement;
  expect(heading.textContent).toBe('Campaign run settings');
  const pan = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  await view.key(view.button('Pause campaign'));
  if (moved) heading.focus();
  pan.mockClear();
  settlePause();
  await flush();
  const resume = view.button('Resume campaign');
  expect(resume).toBeTruthy();
  expect(document.activeElement).toBe(moved ? heading : resume);
  if (moved) expect(pan).not.toHaveBeenCalled();
  const writes = view.native.mock.calls.filter(([name]) => name === 'update_goal_campaign_control');
  expect(writes).toEqual([['update_goal_campaign_control', { input: {
    version: 1, requestId: expect.any(String), goalId: second.goal.id, campaignId: second.campaignId,
    expectedRevision: second.revision, expectedControlRevision: 1, action: 'pause',
  } }]]);
  await view.key(view.button('Back to campaign activity'));
  expect(document.activeElement).toBe(opener);
  expect(activity.mock.calls.at(-1)).toEqual([command, envelope('after', { campaignId: first.campaignId })]);
  await view.key(view.button('Back to Today'));
  expect(document.activeElement).toBe(view.button('Campaign activity'));
});

function compactSettingsTitle(initialTop: number) {
  const view = document.defaultView!;
  const descriptors = new Map(['scrollY', 'visualViewport'].map(key =>
    [key, Object.getOwnPropertyDescriptor(view, key)] as const));
  let offset = 2005;
  Object.defineProperties(view, {
    scrollY: { configurable: true, get: () => offset },
    visualViewport: { configurable: true, value: { offsetTop: 0, offsetLeft: 0, width: 600, height: 480 } },
  });
  mounted.push(() => {
    for (const [key, descriptor] of descriptors) {
      if (descriptor) Object.defineProperty(view, key, descriptor);
      else Reflect.deleteProperty(view, key);
    }
  });
  const scroll = vi.spyOn(view, 'scrollTo').mockImplementation((position?: number | ScrollToOptions, y?: number) => {
    offset = Math.max(0, typeof position === 'number' ? (y ?? offset) : (position?.top ?? offset));
  });
  const nativeRect = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.tagName === 'H1' && this.textContent === 'Campaign run settings') {
      return new DOMRect(32, initialTop + 2005 - offset, 460, 92);
    }
    return nativeRect.call(this);
  });
  return { scroll, position: () => offset };
}

it.each([{ initialTop: -1730, clipped: true }, { initialTop: 44, clipped: false }])(
  'reveals the focused settings title only on entry from the later activity page when clipped is $clipped',
  async ({ initialTop, clipped }) => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const answer = vi.fn<Invoke>().mockResolvedValueOnce(page([first], false, true))
      .mockResolvedValueOnce(page([second], true))
      .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second })
      .mockResolvedValueOnce(page([second], true));
    const view = openApp(answer, async name => {
      if (name === 'list_goal_campaign_controls') {
        await pending;
        return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: second.campaignId,
          revision: second.revision, controlRevision: 1, backgroundEnabled: false, paused: false, revoked: false, unsettled: false }] };
      }
      if (name === 'manage_installed_campaign_worker') throw 'platform_unsupported';
      throw Error('Unexpected settings operation ' + name);
    });
    await flush();
    await view.key(view.button('Campaign activity'));
    await view.key(view.button('Next'));
    const opener = view.button('Run settings');
    const geometry = compactSettingsTitle(initialTop);
    await view.key(opener);
    const heading = document.activeElement as HTMLElement;
    expect(heading.textContent).toBe('Campaign run settings');
    expect(heading.parentElement?.textContent).toContain(second.query);
    const box = heading.getBoundingClientRect();
    expect(box.top - 6).toBeGreaterThanOrEqual(0);
    expect(box.bottom + 6).toBeLessThanOrEqual(480);
    if (!clipped) {
      expect(geometry.scroll).not.toHaveBeenCalled();
      expect(geometry.position()).toBe(2005);
    }
    const references = heading.parentElement?.querySelector('summary')!;
    references.focus();
    geometry.scroll.mockClear();
    release();
    await flush();
    expect(document.activeElement).toBe(references);
    expect(geometry.scroll).not.toHaveBeenCalled();
    await view.key(view.button('Back to campaign activity'));
    expect(document.activeElement).toBe(opener);
    await view.key(view.button('Back to Today'));
    expect(document.activeElement).toBe(view.button('Campaign activity'));
  },
);

it('does not reveal a settings title when the person moves away while selection is pending', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let select!: (reply: unknown) => void;
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page([second]))
    .mockReturnValueOnce(new Promise(resolve => { select = resolve; }));
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  const geometry = compactSettingsTitle(-1730);
  await view.key(view.button('Run settings'));
  const other = view.button('Back to Today');
  other.focus();
  select({ version: 1, status: 'selection', checkedAt, row: second });
  await flush();
  expect(document.activeElement).toBe(other);
  expect(view.host.textContent).not.toContain('Campaign run settings');
  expect(geometry.scroll).not.toHaveBeenCalled();
});

it('leaves the ordinary Run settings entry scroll behavior unchanged', async () => {
  const { mountCampaignRunSettings } = await import('./campaign-run-settings');
  const { createCampaignRunSettings } = await import('./local-campaign-run-settings');
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const host = document.body.appendChild(document.createElement('main'));
  const geometry = compactSettingsTitle(-1730);
  const service = createCampaignRunSettings(async () => { throw 'platform_unsupported'; });
  mounted.push(mountCampaignRunSettings(host, {
    service, campaign: { campaignId: second.campaignId, revision: second.revision,
      plan: { goalId: second.goal.id, query: second.query, expiresAt: second.expiresAt } },
    back: vi.fn(), makeId: () => id(59),
  }));
  await flush();
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  expect(geometry.scroll).not.toHaveBeenCalled();
  expect(geometry.position()).toBe(2005);
});

const earlierBlocker = {
  operationId: id(401), revision: 2, due: checkedAt - 3700, startedAt: checkedAt - 3600,
  outcome: 'uncertain', candidateCount: null, recordKey: null,
};
const earlierPartial = {
  operationId: id(402), revision: 1, due: checkedAt - 7900, startedAt: checkedAt - 7800,
  outcome: 'partial', candidateCount: 1, recordKey: 'b'.repeat(64),
};
const unconfirmedRuns = {
  version: 1, status: 'runs', checkedAt, row: first, group: 'unconfirmed',
  hasPrevious: false, hasNext: false, runs: [earlierBlocker],
};
const allRuns = { ...unconfirmedRuns, group: 'all', runs: [earlierBlocker, earlierPartial] };
const runSelection = { goalId: first.goal.id, campaignId: first.campaignId, revision: first.revision };
const recordedCandidates = {
  version: 1, status: 'run_results', checkedAt, row: first, run: earlierPartial,
  candidates: [{ title: 'Engineer <b>on site</b>', domain: 'work.example.org' }],
};

it('finds an earlier unconfirmed run and reads saved results without starting another search', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce(unconfirmedRuns).mockResolvedValueOnce(allRuns)
    .mockResolvedValueOnce(recordedCandidates).mockResolvedValueOnce(page());
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  const [trigger, other] = view.buttons('Review recorded runs');
  expect(trigger.getAttribute('aria-label')).not.toBe(other.getAttribute('aria-label'));
  expect(view.native).toHaveBeenCalledTimes(1);
  await view.key(trigger);
  const active = () => view.host.querySelector<HTMLElement>('.campaign-run-history')!;
  expect(document.activeElement?.textContent).toBe('Recorded runs');
  expect(active().textContent).toContain(first.query);
  expect(active().textContent).toContain('Earlier plan');
  expect(active().textContent).toContain('Search outcome unconfirmed');
  expect(view.button('Unconfirmed').getAttribute('aria-pressed')).toBe('true');
  expect(view.buttons('Show saved results')).toHaveLength(0);
  await view.key(view.button('All runs'));
  expect(active().textContent).toContain('Search incomplete');
  expect(active().textContent).not.toContain('work.example.org');
  const results = view.button('Show saved results');
  await view.key(results);
  expect(active().textContent).toContain('Engineer <b>on site</b>');
  expect(active().textContent).toContain('work.example.org');
  expect(active().querySelector('a, b, iframe, img, form')).toBeNull();
  expect(active().textContent).not.toContain(earlierPartial.recordKey);
  await view.key(view.button('Hide saved results'));
  expect(document.activeElement).toBe(results);
  expect(active().textContent).not.toContain('work.example.org');
  await view.key(view.button('Back to activity'));
  expect(document.activeElement).toBe(trigger);
  expect(view.native.mock.calls).toEqual([
    [command, envelope('first')],
    [command, envelope('runs', { ...runSelection, group: 'unconfirmed', cursor: null })],
    [command, envelope('runs', { ...runSelection, group: 'all', cursor: null })],
    [command, envelope('run_results', { ...runSelection, operationId: earlierPartial.operationId, recordKey: earlierPartial.recordKey })],
    [command, envelope('first')],
  ]);
});

it('keeps a dismissed run read out of a second same-title goal and explains an empty history', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let finish!: (value: unknown) => void;
  const late = new Promise<unknown>(resolve => { finish = resolve; });
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page()).mockReturnValueOnce(late)
    .mockResolvedValueOnce(page()).mockResolvedValueOnce({ ...allRuns, runs: [], row: second });
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  const [firstTrigger, secondTrigger] = view.buttons('Review recorded runs');
  await view.key(firstTrigger);
  view.button('All runs').click();
  expect(view.native).toHaveBeenCalledTimes(2);
  await view.key(view.button('Back to activity'));
  await view.key(secondTrigger);
  const section = view.host.querySelector<HTMLElement>('.campaign-run-history')!;
  expect(section.textContent).toContain('No recorded runs');
  const back = view.button('Back to activity');
  back.focus();
  finish(unconfirmedRuns);
  await flush();
  expect(document.activeElement).toBe(back);
  expect(section.textContent).not.toContain('Search outcome unconfirmed');
  expect(view.native).toHaveBeenLastCalledWith(command, envelope('runs', {
    goalId: second.goal.id, campaignId: second.campaignId, revision: second.revision, group: 'all', cursor: null,
  }));
});

it('withholds old results when a run changed and rechecks the exact parent page on return', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page()).mockResolvedValueOnce(unconfirmedRuns)
    .mockResolvedValueOnce(allRuns).mockResolvedValueOnce({ version: 1, status: 'stale' })
    .mockResolvedValueOnce(page([{ ...first, revision: 4 }, second]));
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Review recorded runs'));
  await view.key(view.button('All runs'));
  await view.key(view.button('Show saved results'));
  const section = view.host.querySelector<HTMLElement>('.campaign-run-history')!;
  expect(section.textContent).toMatch(/changed/i);
  expect(section.textContent).not.toContain('work.example.org');
  await view.key(view.button('Back to activity'));
  expect(document.activeElement?.textContent).toBe('Campaign activity');
  expect(view.host.textContent).toContain('The selected campaign changed');
  expect(view.native).toHaveBeenCalledTimes(5);
});

it('leaves selected campaign text in place during a delayed return until the selection is released', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let deliver!: (value: unknown) => void;
  const late = new Promise<unknown>(resolve => { deliver = resolve; });
  const answer = vi.fn<Invoke>().mockResolvedValueOnce(page()).mockResolvedValueOnce(unconfirmedRuns)
    .mockReturnValueOnce(late);
  const view = openApp(answer);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Review recorded runs'));
  await view.key(view.button('Back to activity'));
  const subject = view.host.querySelector<HTMLElement>('.campaign-schedules .campaign-search-name')!;
  const refresh = view.button('Refresh');
  refresh.focus();
  // Focusing a control collapses the current selection in this DOM.
  const selected = document.getSelection()!;
  selected.selectAllChildren(subject);
  expect(selected.toString()).toBe(first.query);
  expect(document.activeElement).toBe(refresh);
  deliver(page([second]));
  await flush();
  expect(selected.toString()).toBe(first.query);
  expect(subject.isConnected).toBe(true);
  expect(view.button('Review recorded runs').getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(refresh);
  selected.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  await flush();
  expect(subject.isConnected).toBe(false);
  expect(document.activeElement).toBe(refresh);
  expect(view.native).toHaveBeenCalledTimes(3);
});

it('does not move the reader back to a replaced card after scrolling during return', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let deliver!: (value: unknown) => void;
  const late = new Promise<unknown>(resolve => { deliver = resolve; });
  const view = openApp(vi.fn<Invoke>().mockResolvedValueOnce(page()).mockResolvedValueOnce(unconfirmedRuns)
    .mockReturnValueOnce(late));
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Review recorded runs'));
  await view.key(view.button('Back to activity'));
  const open = view.button('Review recorded runs');
  open.focus();
  window.dispatchEvent(new WheelEvent('wheel', { deltaY: 160 }));
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  deliver(page([second]));
  await flush();
  expect(focus).not.toHaveBeenCalled();
  expect(open.isConnected).toBe(false);
});

const controlsCommand = 'list_goal_campaign_controls';
const workerCommand = 'manage_installed_campaign_worker';
const settingsFor = (row: Pick<typeof first, 'campaignId' | 'revision' | 'paused' | 'revoked'>, unsettled: boolean) => ({
  version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: row.campaignId,
    revision: row.revision, controlRevision: 1, backgroundEnabled: false, paused: row.paused,
    revoked: row.revoked, unsettled }],
});

it('reviews the earlier blocker from checked settings and returns to the same settings and Activity page', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  // Fresh settings find a blocker even though the previous Activity snapshot did not.
  const selected = { ...second, paused: true };
  const confirmedPage = page([selected], true);
  const runs = { ...unconfirmedRuns, row: { ...selected, unresolvedEarlier: true, last: first.last } };
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page([first], false, true))
    .mockResolvedValueOnce(confirmedPage)
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: selected })
    .mockResolvedValueOnce(runs).mockResolvedValueOnce(confirmedPage);
  const settings = vi.fn<Invoke>(async name => {
    if (name === controlsCommand) return settingsFor(selected, true);
    if (name === workerCommand) throw 'platform_unsupported';
    throw Error('Unexpected settings operation');
  });
  const view = openApp(activity, settings);
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Next'));
  const activityOpener = view.button('Run settings');
  await view.key(activityOpener);
  const settingsPanel = view.host.querySelector<HTMLElement>('.campaign-activity-settings')!;
  const opener = view.button('Review unconfirmed runs');
  const resume = view.button('Resume campaign');
  expect(settingsPanel.textContent).toContain('Resuming the plan does not settle that search.');
  expect(settingsPanel.textContent).toContain(selected.goal.id);
  expect(settingsPanel.textContent).not.toContain(first.goal.id);
  await view.key(opener);
  expect(settingsPanel.hidden).toBe(true);
  expect(document.activeElement?.textContent).toBe('Recorded runs');
  expect(view.host.querySelector('.campaign-run-history')?.textContent).toContain('Earlier plan · Revision 2');
  expect(view.button('Unconfirmed').getAttribute('aria-pressed')).toBe('true');
  opener.click();
  resume.click();
  expect(view.host.querySelectorAll('.campaign-run-history')).toHaveLength(1);
  await view.key(view.button('Back to run settings'));
  expect(settingsPanel.hidden).toBe(false);
  expect(document.activeElement).toBe(opener);
  expect(view.button('Resume campaign')).toBeTruthy();
  await view.key(view.button('Back to campaign activity'));
  expect(document.activeElement).toBe(activityOpener);
  expect(view.button('Previous').getAttribute('aria-disabled')).not.toBe('true');
  const selectedScope = { goalId: selected.goal.id, campaignId: selected.campaignId, revision: selected.revision };
  expect(activity.mock.calls).toEqual([
    [command, envelope('first')], [command, envelope('after', { campaignId: first.campaignId })],
    [command, envelope('select', selectedScope)],
    [command, envelope('runs', { ...selectedScope, group: 'unconfirmed', cursor: null })],
    [command, envelope('after', { campaignId: first.campaignId })],
  ]);
  const controls = [controlsCommand, { input: { goalId: selected.goal.id, campaignId: selected.campaignId } }];
  const worker = [workerCommand, { input: { version: 1, action: 'status' } }];
  expect(settings.mock.calls).toEqual([controls, worker, controls, worker]);
});

it.each(['settled', 'stale', 'unavailable'])('withholds the unconfirmed-run action on a %s settings read', async state => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: first });
  const view = openApp(activity, async name => {
    if (name !== controlsCommand || state === 'unavailable') throw 'platform_unsupported';
    return settingsFor(state === 'stale' ? { ...first, revision: first.revision + 1 } : first, false);
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.buttons('Run settings')[0]);
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(0);
  expect(activity).toHaveBeenCalledTimes(2);
});

it.each(['settled', 'stale', 'unavailable'])('returns focus to the settings heading when the blocker becomes %s', async state => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: first })
    .mockResolvedValueOnce(unconfirmedRuns);
  let checks = 0;
  const view = openApp(activity, async name => {
    if (name !== controlsCommand) throw 'platform_unsupported';
    if (checks++ === 0) return settingsFor(first, true);
    if (state === 'unavailable') throw Error('Settings unavailable');
    return settingsFor(state === 'stale' ? { ...first, campaignId: second.campaignId } : first, false);
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.buttons('Run settings')[0]);
  await view.key(view.button('Review unconfirmed runs'));
  await view.key(view.button('Back to run settings'));
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(0);
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  expect(view.host.querySelector('.campaign-activity-settings [role="status"]')?.textContent).toMatch(
    state === 'settled' ? /No unconfirmed search remains/ : /changed or could not be read/);
  expect(activity).toHaveBeenCalledTimes(3);
});

it('dismisses pending history and does not steal focus while rechecking the same settings', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let deliverRuns!: (value: unknown) => void;
  let deliverSettings!: (value: unknown) => void;
  const runs = new Promise<unknown>(resolve => { deliverRuns = resolve; });
  const reread = new Promise<unknown>(resolve => { deliverSettings = resolve; });
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: first }).mockReturnValueOnce(runs);
  let checks = 0;
  const view = openApp(activity, async name => {
    if (name !== controlsCommand) throw 'platform_unsupported';
    return checks++ === 0 ? settingsFor(first, true) : reread;
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.buttons('Run settings')[0]);
  await view.key(view.button('Review unconfirmed runs'));
  expect(view.host.querySelector('.campaign-run-history [role="status"]')?.textContent).toMatch(/Checking/);
  await view.key(view.button('Back to run settings'));
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(0);
  const back = view.button('Back to campaign activity');
  expect(back.disabled).toBe(false);
  back.focus();
  deliverRuns(unconfirmedRuns);
  deliverSettings(settingsFor(first, true));
  await flush();
  expect(document.activeElement).toBe(back);
  expect(view.host.querySelector('.campaign-run-history')).toBeNull();
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(1);
  expect(activity).toHaveBeenCalledTimes(3);
});

it('disposes the settings recheck on return to Activity before a late reply', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  let deliver!: (value: unknown) => void;
  const late = new Promise<unknown>(resolve => { deliver = resolve; });
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: first })
    .mockResolvedValueOnce({ version: 1, status: 'stale' }).mockResolvedValueOnce(page());
  let checks = 0;
  const view = openApp(activity, async name => {
    if (name !== controlsCommand) throw 'platform_unsupported';
    return checks++ === 0 ? settingsFor(first, true) : late;
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.buttons('Run settings')[0]);
  await view.key(view.button('Review unconfirmed runs'));
  expect(view.host.querySelector('.campaign-run-history [role="status"]')?.textContent).toMatch(/changed/);
  await view.key(view.button('Back to run settings'));
  await view.key(view.button('Back to campaign activity'));
  const focus = document.activeElement;
  deliver(settingsFor(first, true));
  await flush();
  expect(document.activeElement).toBe(focus);
  expect(view.host.querySelector('.campaign-activity-settings, .campaign-run-history')).toBeNull();
  expect(activity).toHaveBeenCalledTimes(4);
});

it('keeps the settings reading position and selected feedback through a closed-run handback', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const position = document.documentElement;
  const previous = Object.getOwnPropertyDescriptor(document, 'scrollingElement');
  Object.defineProperty(document, 'scrollingElement', { configurable: true, value: position });
  mounted.push(() => {
    position.scrollTop = 0;
    if (previous) Object.defineProperty(document, 'scrollingElement', previous);
    else Reflect.deleteProperty(document, 'scrollingElement');
  });
  const revoked = { ...first, revoked: true };
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(page([revoked]))
    .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: revoked })
    .mockResolvedValueOnce({ ...unconfirmedRuns, row: revoked });
  let deliver!: (value: unknown) => void;
  const late = new Promise<unknown>(resolve => { deliver = resolve; });
  let checks = 0;
  const view = openApp(activity, async name => {
    if (name !== controlsCommand) throw 'platform_unsupported';
    return checks++ === 0 ? settingsFor(revoked, true) : late;
  });
  await flush();
  await view.key(view.button('Campaign activity'));
  await view.key(view.button('Run settings'));
  expect(view.buttons('Resume campaign')).toHaveLength(0);
  position.scrollTop = 160;
  await view.key(view.button('Review unconfirmed runs'));
  position.scrollTop = 21;
  await view.key(view.button('Back to run settings'));
  expect(position.scrollTop).toBe(160);
  const feedback = view.host.querySelector<HTMLElement>('.campaign-activity-settings [role="status"]')!;
  const selected = document.getSelection()!;
  selected.selectAllChildren(feedback);
  const words = selected.toString();
  expect(words).toMatch(/Checking/);
  position.scrollTop = 202;
  window.dispatchEvent(new Event('scroll'));
  deliver(settingsFor(revoked, true));
  await flush();
  expect(selected.toString()).toBe(words);
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(0);
  selected.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  await flush();
  expect(position.scrollTop).toBe(202);
  expect(document.activeElement?.textContent).toBe('Campaign run settings');
  expect(view.buttons('Review unconfirmed runs')).toHaveLength(1);
  expect(feedback.textContent).toBe('Campaign settings checked.');
});

it('keeps unconfirmed-run navigation off ordinary Run settings even when a blocker exists', async () => {
  const { mountCampaignRunSettings } = await import('./campaign-run-settings');
  const { createCampaignRunSettings } = await import('./local-campaign-run-settings');
  const service = createCampaignRunSettings(async name => {
    if (name === controlsCommand) return settingsFor(first, true);
    throw 'platform_unsupported';
  });
  const host = document.body.appendChild(document.createElement('main'));
  const review = vi.fn(() => true);
  mounted.push(mountCampaignRunSettings(host, {
    service, campaign: { campaignId: first.campaignId, revision: first.revision,
      plan: { goalId: first.goal.id, query: first.query, expiresAt: first.expiresAt } },
    back: vi.fn(), makeId: () => id(59), reviewUnconfirmed: review,
  }));
  await flush();
  expect(host.textContent).toContain('An existing search is in progress or its outcome is uncertain.');
  expect(host.textContent).not.toContain('Review unconfirmed runs');
  expect(review).not.toHaveBeenCalled();
});

it.each(['confirmed blocker', 'settled', 'unavailable', 'stale'])(
  'uses the fresh settings warning until the initial history check is %s', async outcome => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    let resolve!: (value: unknown) => void;
    const pending = new Promise<unknown>(value => { resolve = value; });
    const activity = vi.fn<Invoke>().mockResolvedValueOnce(page())
      .mockResolvedValueOnce({ version: 1, status: 'selection', checkedAt, row: second })
      .mockReturnValueOnce(pending);
    const view = openApp(activity, async name => {
      if (name === controlsCommand) return settingsFor(second, true);
      throw 'platform_unsupported';
    });
    await flush();
    await view.key(view.button('Campaign activity'));
    await view.key(view.buttons('Run settings')[1]);
    await view.key(view.button('Review unconfirmed runs'));
    const history = view.host.querySelector<HTMLElement>('.campaign-run-history')!;
    const warning = history.querySelector<HTMLElement>('.campaign-run-warning')!;
    expect(warning.hidden).toBe(false);
    expect(warning.textContent).toContain('may already have reached the provider');
    expect(warning.textContent).toContain('stays counted as a run and is not repeated');
    expect(history.querySelector('[role="status"]')?.textContent).toMatch(/Checking recorded runs/);
    const fresh = { ...unconfirmedRuns, row: second, runs: [] };
    if (outcome === 'confirmed blocker') {
      resolve({ ...fresh, row: { ...second, unresolvedEarlier: true, last: first.last }, runs: [earlierBlocker] });
    } else if (outcome === 'settled') {
      resolve(fresh);
    } else {
      resolve({ version: 1, status: outcome });
    }
    await flush();
    expect(warning.hidden).toBe(outcome === 'settled');
    expect(view.button('Back to run settings')).toBeTruthy();
    if (outcome === 'settled') expect(history.textContent).toContain('No unconfirmed runs');
    if (outcome === 'unavailable') expect(history.querySelector('[role="status"]')?.textContent).toMatch(/could not check/);
    if (outcome === 'stale') expect(history.querySelector('[role="status"]')?.textContent).toContain('go back to run settings');
    expect(activity).toHaveBeenLastCalledWith(command, envelope('runs', {
      goalId: second.goal.id, campaignId: second.campaignId, revision: second.revision, group: 'unconfirmed', cursor: null,
    }));
  },
);
