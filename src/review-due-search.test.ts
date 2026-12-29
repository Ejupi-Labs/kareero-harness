// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { writingWire } from './writing-command-wire.test-fixture';
import { newCriterion, newMatching, prepareMatching } from './campaign-matching';
import { mountDueSearchReview } from './review-due-search';
import { createLocalCampaignActivity, type RunResults } from './local-campaign-activity';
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

function mount(activity: Invoke, discovery: Invoke, careerDocumentsInvoke?: Invoke, writingPreferenceInvoke?: Invoke,
  makeId = () => id(90)) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(Date, 'now').mockReturnValue(checkedAt * 1000);
  const host = document.body.appendChild(document.createElement('main'));
  const native = vi.fn(activity), online = vi.fn(discovery);
  const app = mountApp(host, { entrance: false, campaignActivityInvoke: native, careerDocumentsInvoke, writingPreferenceInvoke,
    onlineDiscovery: createOnlineDiscovery(online), makeId, adapter: {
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

it.each([
  { query: row.query, domains: ['example.test'] },
  { query: 'Warehouse support across multiple regions '.repeat(7) + 'remote',
    domains: ['careers.example.test', 'jobs.example.test', 'hiring.example.test'] },
  { query: 'Local operations assistant', domains: [] as string[] },
])('exposes an owned, keyboard-readable decision for $query', async ({ query, domains }) => {
  const selected = { ...row, query };
  const reviewedPlan = { ...plan, query, allowedDomains: domains };
  const reviewedCampaign = { ...campaign, plan: reviewedPlan };
  const reviewedStatus = { ...status, campaigns: [reviewedCampaign] };
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage)
    .mockResolvedValueOnce(page([selected], true, false)).mockResolvedValueOnce(selection(selected));
  const request = pending();
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(reviewedStatus).mockReturnValueOnce(request.promise);
  const view = mount(activity, discovery); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search'));

  const review = view.host.querySelector<HTMLElement>('.campaign-due-review')!;
  const refs = review.querySelector<HTMLElement>('.campaign-activity-references')!;
  const labels = ['Search authorization', 'Search destination', 'Search limits'];
  const groups = [...review.querySelectorAll<HTMLElement>('[role="group"]')];
  expect(groups.map(group => group.getAttribute('aria-label'))).toEqual(labels);
  const run = view.button('Run due search');
  for (const [index, group] of groups.entries()) {
    expect(group.tabIndex).toBe(0);
    expect(group.closest('[hidden], [inert]')).toBeNull();
    const previous = index ? groups[index - 1] : refs;
    expect(previous.compareDocumentPosition(group) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(group.compareDocumentPosition(run) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  }
  expect(groups[0].textContent).toContain('Runs remaining');
  expect(groups[0].textContent).toContain('3 of 4');
  expect(groups[0].textContent).toContain('Authorization expires');
  expect(groups[1].textContent).toContain('OpenAI web search · api.openai.com');
  expect(groups[1].textContent).toContain('Synthetic model');
  expect(groups[1].textContent).toContain(domains.join(', ') || 'No domain restriction');
  for (const value of ['Maximum web searches', '2', 'Maximum output tokens', '1024', 'Maximum leads', '7']) {
    expect(groups[2].textContent).toContain(value);
  }

  const descriptionIds = (run.getAttribute('aria-describedby') ?? '').trim().split(/\s+/);
  expect(descriptionIds).toHaveLength(1);
  const decision = review.querySelector<HTMLElement>(`#${descriptionIds[0]}`)!;
  expect(decision).toBeTruthy();
  expect(decision.closest('.due-search-decision')).toBe(run.closest('.due-search-decision'));
  expect(decision.closest('[hidden], [inert], [aria-live], [role="status"]')).toBeNull();
  expect(decision.querySelector('strong')?.textContent).toBe(query);
  for (const value of ['OpenAI', domains.join(', ') || 'No domain restriction', 'Charges may apply.',
    'No application will be sent.']) expect(decision.textContent).toContain(value);
  expect(run.textContent?.trim()).toBe('Run due search');
  expect(review.textContent).toContain('once');
  expect(review.textContent).toContain(other.id);
  expect(review.textContent).toContain(row.campaignId);

  const beforeFocus = view.online.mock.calls.length;
  for (const group of [...groups, ...groups.slice().reverse()]) {
    group.focus(); expect(document.activeElement).toBe(group);
  }
  expect(view.online.mock.calls).toHaveLength(beforeFocus);
  run.focus(); run.click(); run.click(); await flush();
  expect(view.online.mock.calls.map(([, args]) => (args?.input as { action: string }).action)).toEqual(['status', 'run_due']);
  request.resolve({ version: 1, status: 'completed', operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  await flush();
  run.click(); await flush();
  expect(view.online.mock.calls).toHaveLength(2);
});

const checkedRun = (outcome: 'completed' | 'partial', count: number) => ({
  operationId: id(90), revision: row.revision, due: row.nextDue, startedAt: checkedAt - 30,
  outcome, candidateCount: count, recordKey: 'a'.repeat(64),
});
const newerRun = { operationId: id(91), revision: row.revision, due: checkedAt - 20,
  startedAt: checkedAt - 10, outcome: 'completed', candidateCount: 1, recordKey: 'b'.repeat(64) };
const advanced = { ...row, used: 2, nextDue: checkedAt + 3540,
  last: { kind: 'attempt', revision: row.revision, startedAt: newerRun.startedAt, outcome: 'completed' } };
const savedPage = (run: ReturnType<typeof checkedRun>) => ({ version: 1, status: 'runs', checkedAt,
  row: advanced, group: 'all', hasPrevious: false, hasNext: false, runs: [newerRun, run] });
const savedResults = (run: ReturnType<typeof checkedRun>, candidates: Array<{ title: string; domain: string }>) =>
  ({ version: 1, status: 'run_results', checkedAt, row: advanced, run, candidates });

async function openSubmittedReview(activity: Invoke, discovery: Invoke, careerDocumentsInvoke?: Invoke,
  writingPreferenceInvoke?: Invoke, makeId?: () => string) {
  const view = mount(activity, discovery, careerDocumentsInvoke, writingPreferenceInvoke, makeId); await flush();
  await view.press(view.button('Campaign activity')); await view.press(view.button('Next'));
  await view.press(view.button('Review due search'));
  return view;
}

it.each([
  { outcome: 'partial' as const, candidates: [{ title: 'Loading assistant', domain: 'jobs.example.org' }] },
  { outcome: 'completed' as const, candidates: [] as Array<{ title: string; domain: string }> },
])('checks the submitted $outcome run instead of a newer run for the same-title goal', async ({ outcome, candidates }) => {
  const run = checkedRun(outcome, candidates.length);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run, candidates));
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockResolvedValueOnce({ version: 1, status: outcome,
    operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  const view = await openSubmittedReview(activity, discovery);
  expect(view.button('Check this run')).toBeUndefined();
  const original = view.button('Run due search'); original.focus(); original.click(); original.click(); await flush();
  const check = view.button('Check this run');
  expect(check).toBeTruthy();
  expect(view.host.textContent).toContain('Reads saved results on this device. No new search will run.');
  expect(view.native.mock.calls).toHaveLength(3);
  await view.press(check);
  check.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 }));
  await flush();
  expect(document.activeElement).toBe(check);
  expect(view.host.querySelector('.due-search-result-area h2')?.getAttribute('tabindex')).toBe('0');
  expect(view.native.mock.calls.slice(3)).toEqual([
    ['read_campaign_activity', envelope('runs', { goalId: other.id, campaignId: row.campaignId,
      revision: row.revision, group: 'all', cursor: null })],
    ['read_campaign_activity', envelope('run_results', { goalId: other.id, campaignId: row.campaignId,
      revision: row.revision, operationId: id(90), recordKey: 'a'.repeat(64) })],
  ]);
  const results = view.host.querySelector<HTMLElement>('[aria-label="Saved results for this run"]')!;
  expect(results).toBeTruthy();
  const reply = view.host.querySelector('.due-search-run-reply');
  const result = view.host.querySelector('.due-search-check [role="status"]');
  expect(reply?.textContent).toContain(outcome === 'partial' ? 'first reply reported a partial search' : 'first reply confirmed the search finished');
  expect(reply?.textContent).not.toContain('recorded runs');
  expect(result?.getAttribute('aria-atomic')).toBe('true');
  expect(result?.textContent).toBe(outcome === 'partial' ? 'Partial · 1 saved listing' : 'No saved listings');
  expect(result?.closest('.due-search-check')?.contains(check)).toBe(true);
  expect(results.querySelectorAll('[role="status"]')).toHaveLength(candidates.length ? 1 : 0);
  if (candidates.length) expect(results.querySelector('.recorded-candidate-choice [role="status"]')?.textContent).toBe('');
  if (outcome === 'partial') {
    expect(results.textContent?.toLowerCase()).toContain('partial');
    expect(results.textContent).toContain('Loading assistant');
    expect(results.textContent).toContain('jobs.example.org');
  } else expect(results.textContent).toMatch(/\b0\b|no (saved |matching )?(results|listings)/i);
  expect(results.querySelector('a')).toBeNull();
  expect(results.textContent).not.toContain(id(90));
  expect(results.textContent).not.toContain('a'.repeat(64));
  expect(view.online.mock.calls.map(([, args]) => (args?.input as { action: string }).action)).toEqual(['status', 'run_due']);
  original.click(); await flush();
  expect(view.online).toHaveBeenCalledTimes(2);
});

it.each([
  ['missing', 'No recent match'],
  ['uncertain', 'Still unconfirmed'],
  ['rejected', 'Run unsuccessful'],
  ['completed', 'Results unavailable'],
] as const)('reports the %s state beside Check without suggesting zero results', async (outcome, label) => {
  const run = checkedRun('completed', 1);
  const runs = outcome === 'missing' ? [newerRun] :
    [newerRun, { ...run, outcome, candidateCount: null, recordKey: null }];
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce({
      ...savedPage(run), row: { ...advanced, unresolvedCurrent: outcome === 'uncertain' }, runs,
    });
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockRejectedValueOnce(Error('lost'));
  const view = await openSubmittedReview(activity, discovery);
  await view.press(view.button('Run due search'));
  const check = view.button('Check this run');
  await view.press(check);
  expect(check.closest('.due-search-check')?.querySelector('[role="status"]')?.textContent).toBe(label);
  expect(view.host.textContent).not.toContain('No saved listings');
  expect(view.native.mock.calls).toHaveLength(4);
  expect(view.online.mock.calls).toHaveLength(2);
});

it.each(['lost', 'malformed', 'read unavailable'] as const)(
  'allows a deliberate check of the original request after %s without claiming zero from a failed read', async scenario => {
    const run = checkedRun('partial', 1);
    const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
      .mockResolvedValueOnce(selection());
    if (scenario === 'read unavailable') activity.mockResolvedValueOnce({ version: 1, status: 'unavailable' });
    else activity.mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run,
      [{ title: 'Loading assistant', domain: 'jobs.example.org' }]));
    const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status);
    if (scenario === 'lost') discovery.mockRejectedValueOnce(Error('private provider details'));
    else if (scenario === 'malformed') discovery.mockResolvedValueOnce({ invalid: true });
    else discovery.mockResolvedValueOnce({ version: 1, status: 'partial', operationId: id(90), campaignId: row.campaignId, revision: row.revision });
    const view = await openSubmittedReview(activity, discovery);
    await view.press(view.button('Run due search'));
    const check = view.button('Check this run'); expect(check).toBeTruthy();
    const review = check.closest('.campaign-due-review')!;
    const feedback = review.querySelector('[role="status"]')!;
    const initial = feedback.textContent;
    if (scenario !== 'read unavailable') expect(initial).toContain('could not confirm this run at first');
    await view.press(check);
    const choice = review.querySelector('.recorded-candidate-choice [role="status"]');
    expect([...review.querySelectorAll('[role="status"]')]).toEqual(scenario === 'read unavailable' ? [feedback] : [feedback, choice]);
    if (scenario !== 'read unavailable') expect(choice?.textContent).toBe('');
    expect(review.querySelector('.due-search-run-reply')?.textContent).toBe(initial);
    expect(feedback.closest('.due-search-check')?.contains(check)).toBe(true);
    expect(feedback.textContent).toBe(scenario === 'read unavailable' ? 'History unavailable' : 'Partial · 1 saved listing');
    const region = view.host.querySelector<HTMLElement>('[aria-label="Saved results for this run"]')!;
    expect(region).toBeTruthy();
    expect(view.host.textContent).not.toContain('private provider details');
    if (scenario === 'read unavailable') {
      expect(region.textContent).not.toMatch(/\b0\b|no (saved |matching )?(results|listings)/i);
      expect(view.native.mock.calls.filter(([, args]) => (args?.input as { action: string }).action === 'run_results')).toHaveLength(0);
      expect(view.host.textContent).toContain('Review recorded runs');
    } else expect(region.textContent).toContain('Loading assistant');
    expect(view.online).toHaveBeenCalledTimes(2);
  });

it.each(['Enter', 'NumpadEnter'])('waits for the matching %s release before another deliberate local check', async code => {
  const run = checkedRun('completed', 0);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run, []))
    .mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run, []));
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockRejectedValueOnce(Error('lost'));
  const view = await openSubmittedReview(activity, discovery);
  await view.press(view.button('Run due search'));
  const check = view.button('Check this run');
  check.focus();
  const press = async (shiftKey: boolean) => {
    const event = new KeyboardEvent('keydown', { key: 'Enter', code, shiftKey, repeat: false, bubbles: true, cancelable: true });
    if (check.dispatchEvent(event)) check.click();
    await flush();
    return event.defaultPrevented;
  };
  const release = (physical: string) => check.dispatchEvent(
    new KeyboardEvent('keyup', { key: 'Enter', code: physical, bubbles: true }));
  expect(await press(false)).toBe(false);
  expect(view.native).toHaveBeenCalledTimes(5);
  check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true, bubbles: true }));
  expect(await press(true)).toBe(true);
  release(code === 'Enter' ? 'NumpadEnter' : 'Enter');
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Shift', code: 'ShiftLeft', bubbles: true }));
  expect(await press(false)).toBe(true);
  expect(view.native).toHaveBeenCalledTimes(5);
  release(code);
  expect(await press(false)).toBe(false);
  release(code);
  expect(view.native).toHaveBeenCalledTimes(7);
  expect(view.online).toHaveBeenCalledTimes(2);
});

it('prevents repeated or late checks from reading another decision after Back', async () => {
  const held = pending();
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockReturnValueOnce(held.promise).mockResolvedValueOnce(laterPage);
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockResolvedValueOnce({ version: 1, status: 'completed',
    operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  const view = await openSubmittedReview(activity, discovery);
  await view.press(view.button('Run due search'));
  const check = view.button('Check this run'); check.focus();
  expect(check.dispatchEvent(new KeyboardEvent('keydown',
    { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true }))).toBe(false);
  await flush(); expect(view.native).toHaveBeenCalledTimes(3);
  check.click(); check.click(); await flush();
  expect(view.host.querySelector('.due-search-check [role="status"]')?.textContent).toBe('Checking saved results…');
  expect(view.native).toHaveBeenCalledTimes(4);
  await view.press(view.button('Back to campaign activity'));
  const focus = document.activeElement, text = view.host.textContent;
  held.resolve(savedPage(checkedRun('completed', 0))); await flush();
  expect(document.activeElement).toBe(focus);
  expect(view.host.textContent).toBe(text);
  expect(view.native.mock.calls.filter(([, args]) => (args?.input as { action: string }).action === 'run_results')).toHaveLength(0);
  expect(view.online).toHaveBeenCalledTimes(2);
});

it('does not expose a check until the original submitted request settles', async () => {
  const request = pending();
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection());
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockReturnValueOnce(request.promise);
  const view = await openSubmittedReview(activity, discovery);
  expect(view.button('Check this run')).toBeUndefined();
  const run = view.button('Run due search'); run.click(); run.click(); await flush();
  expect(view.button('Check this run')).toBeUndefined();
  expect(view.native).toHaveBeenCalledTimes(3);
  request.resolve({ version: 1, status: 'completed', operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  await flush(); expect(view.button('Check this run')).toBeTruthy();
  expect(view.online).toHaveBeenCalledTimes(2);
});

it('does not paint an already requested result after returning to activity', async () => {
  const delayed = pending(), run = checkedRun('partial', 1);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(savedPage(run))
    .mockReturnValueOnce(delayed.promise).mockResolvedValueOnce(laterPage);
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce(status).mockResolvedValueOnce({ version: 1, status: 'partial',
    operationId: id(90), campaignId: row.campaignId, revision: row.revision });
  const view = await openSubmittedReview(activity, discovery);
  await view.press(view.button('Run due search'));
  const check = view.button('Check this run'); check.click(); await flush();
  expect(view.native).toHaveBeenCalledTimes(5);
  await view.press(view.button('Back to campaign activity'));
  const before = view.host.textContent, focus = document.activeElement;
  delayed.resolve(savedResults(run, [{ title: 'Loading assistant', domain: 'jobs.example.org' }])); await flush();
  expect(view.host.textContent).toBe(before);
  expect(view.host.textContent).not.toContain('Loading assistant');
  expect(document.activeElement).toBe(focus);
  expect(view.online).toHaveBeenCalledTimes(2);
});

it('retires the exact checked run before reading it again and keeps an empty answer passive', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(Date, 'now').mockReturnValue(checkedAt * 1000);
  const host = document.body.appendChild(document.createElement('main'));
  const run = checkedRun('partial', 1), empty = checkedRun('partial', 0);
  const listings = [{ title: 'Loading assistant', domain: 'jobs.example.org' }];
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(selection())
    .mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run, listings))
    .mockResolvedValueOnce(savedPage(empty)).mockResolvedValueOnce(savedResults(empty, []))
    .mockResolvedValueOnce(savedPage(run)).mockResolvedValueOnce(savedResults(run, listings));
  const online = vi.fn<Invoke>().mockResolvedValueOnce(status).mockRejectedValueOnce(new Error('Lost reply'));
  const entries: { results: RunResults; available: () => boolean; dispose: () => void }[] = [];
  const close = mountDueSearchReview(host, { ...row, last: { ...row.last, kind: 'attempt', outcome: 'completed' } }, {
    activity: createLocalCampaignActivity(activity), service: createOnlineDiscovery(online), makeId: () => id(90),
    back: () => { close(); },
    offerReview(parent, results, available) {
      expect(parent.querySelector('li')?.textContent).toContain('Loading assistant');
      expect(parent.textContent).toContain('partial coverage');
      expect(available()).toBe(true);
      const action = parent.appendChild(document.createElement('button'));
      const dispose = vi.fn(() => {
        expect(available()).toBe(false);
        expect(action.isConnected).toBe(true);
        action.remove();
      });
      entries.push({ results, available, dispose });
      return dispose;
    },
  });
  disposals.push(close);
  await flush();
  const button = (label: string) => [...host.querySelectorAll('button')].find(node => node.textContent === label)!;
  button('Run due search').click();
  await flush();
  expect(entries).toHaveLength(0);
  const check = button('Check this run');
  check.focus();
  check.click();
  await flush();
  expect(entries[0].results).toEqual({ status: 'run_results', checkedAt, row: advanced, run, candidates: listings });
  expect(document.activeElement).toBe(check);
  check.click();
  expect(entries[0].dispose).toHaveBeenCalledOnce();
  await flush();
  expect(host.textContent).toContain('No listings were saved');
  expect(entries).toHaveLength(1);
  check.click();
  await flush();
  expect(entries[0].available()).toBe(false);
  expect(entries[1].available()).toBe(true);
  button('Back to campaign activity').click();
  expect(entries[1].dispose).toHaveBeenCalledOnce();
  expect(online).toHaveBeenCalledTimes(2);
  expect(activity).toHaveBeenCalledTimes(7);
});

it('opens the exact shortlisted assessment from a submitted partial run and returns to the same saved result', async () => {
  const run = checkedRun('partial', 1);
  const title = 'Loading assistant', domain = 'boards.greenhouse.io';
  const saved = savedResults(run, [{ title, domain }]);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(savedPage(run))
    .mockResolvedValueOnce(saved).mockResolvedValueOnce(saved);
  const matching = prepareMatching({ ...newMatching(), enabled: true,
    criteria: [{ ...newCriterion(), accepted: 'Day shift' }] })!;
  const selected = { ...campaign, plan: { ...plan, allowedDomains: [domain], matching } };
  const binding = { campaignId: row.campaignId, expectedRevision: row.revision, operationId: run.operationId,
    recordKey: run.recordKey };
  const target = { goalId: other.id, campaignId: row.campaignId, assessmentId: id(93) };
  const sourceUrl = 'https://boards.greenhouse.io/example/jobs/42';
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce({ ...status, campaigns: [selected] })
    .mockResolvedValueOnce({ version: 1, status: run.outcome, operationId: run.operationId,
      campaignId: row.campaignId, revision: row.revision })
    .mockResolvedValueOnce({ ...status, campaigns: [{ ...selected, used: advanced.used, nextDue: advanced.nextDue }] })
    .mockResolvedValueOnce({ version: 1, goalId: other.id, ...binding, status: 'shortlisted', authorized: true,
      reviewDigest: 'c'.repeat(64), hasMatching: true, matching, expiresAt: row.expiresAt, shortlist: [target.assessmentId],
      candidates: [{ title, sourceUrl, apiUrl: 'https://boards-api.greenhouse.io/v1/boards/example/jobs/42',
        stage: 'eligible', reason: 'eligible', verificationId: id(92), assessmentId: target.assessmentId, rank: 7 }] });
  const documents = vi.fn<Invoke>().mockResolvedValueOnce({ version: 1, ...target, status: 'candidate',
    candidateDigest: 'd'.repeat(64), title, organization: 'Example warehouse',
    officialIdentity: { authority: 'greenhouse', tenant: 'example', postingId: '42' } });
  const view = await openSubmittedReview(activity, discovery, documents);
  await view.press(view.button('Run due search'));
  await view.press(view.button('Check this run'));
  const result = view.host.querySelector('[aria-label="Saved results for this run"] li')!;
  expect(result.textContent).toContain(title);
  const review = view.button('Review candidates');
  await view.press(review);
  expect(view.host.querySelector('.recorded-candidate-review')?.textContent).toContain('Partial search');
  const prepare = view.button('Prepare application');
  expect(prepare.closest('li')?.textContent).toContain(sourceUrl);
  expect(documents).not.toHaveBeenCalled();
  await view.press(prepare);
  expect(document.activeElement?.textContent).toBe('Campaign document packet');
  expect(view.button('Review documents for this vacancy').closest('li')?.textContent)
    .toContain('Example warehouse · greenhouse / example / 42');
  await view.press(view.button('Back to candidates'));
  expect(document.activeElement).toBe(prepare);
  await view.press(view.button('Back to saved results'));
  expect(document.activeElement).toBe(review);
  expect(view.button('Review candidates')).toBe(review);
  expect(view.host.querySelector('[aria-label="Saved results for this run"] li')).toBe(result);
  expect(view.host.querySelector('.due-search-check [role="status"]')?.textContent).toBe('Partial · 1 saved listing');
  const read = ['read_campaign_activity', envelope('run_results', { goalId: other.id, campaignId: row.campaignId,
    revision: row.revision, operationId: run.operationId, recordKey: run.recordKey })];
  expect(view.native.mock.calls.slice(3)).toEqual([
    ['read_campaign_activity', envelope('runs', { goalId: other.id, campaignId: row.campaignId,
      revision: row.revision, group: 'all', cursor: null })], read, read,
  ]);
  expect(view.online.mock.calls).toEqual([
    ['goal_campaign_search', statusInput],
    ['goal_campaign_search', { input: { goalId: other.id, action: 'run_due', request: { version: 1,
      requestId: run.operationId, campaignId: row.campaignId, expectedRevision: row.revision, expectedDue: row.nextDue } } }],
    ['goal_campaign_search', statusInput],
    ['goal_campaign_search', { input: { goalId: other.id, action: 'recorded_candidates',
      request: { version: 1, ...binding, step: 'candidate_status' } } }],
  ]);
  expect(documents.mock.calls).toEqual([['manage_goal_packet_candidate', { input: { version: 1, action: 'get', ...target } }]]);
});

it('offers writing preferences from the Campaign activity packet and returns to the unfinished letter', async () => {
  const run = checkedRun('partial', 1);
  const title = 'Loading assistant', domain = 'boards.greenhouse.io';
  const saved = savedResults(run, [{ title, domain }]);
  const activity = vi.fn<Invoke>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(laterPage)
    .mockResolvedValueOnce(selection()).mockResolvedValueOnce(savedPage(run))
    .mockResolvedValueOnce(saved).mockResolvedValueOnce(saved);
  const matching = prepareMatching({ ...newMatching(), enabled: true,
    criteria: [{ ...newCriterion(), accepted: 'Day shift' }] })!;
  const selected = { ...campaign, plan: { ...plan, allowedDomains: [domain], matching } };
  const binding = { campaignId: row.campaignId, expectedRevision: row.revision, operationId: run.operationId,
    recordKey: run.recordKey };
  const target = { goalId: other.id, campaignId: row.campaignId, assessmentId: id(93) };
  const sourceUrl = 'https://boards.greenhouse.io/example/jobs/42';
  const discovery = vi.fn<Invoke>().mockResolvedValueOnce({ ...status, campaigns: [selected] })
    .mockResolvedValueOnce({ version: 1, status: run.outcome, operationId: run.operationId,
      campaignId: row.campaignId, revision: row.revision })
    .mockResolvedValueOnce({ ...status, campaigns: [{ ...selected, used: advanced.used, nextDue: advanced.nextDue }] })
    .mockResolvedValueOnce({ version: 1, goalId: other.id, ...binding, status: 'shortlisted', authorized: true,
      reviewDigest: 'c'.repeat(64), hasMatching: true, matching, expiresAt: row.expiresAt, shortlist: [target.assessmentId],
      candidates: [{ title, sourceUrl, apiUrl: 'https://boards-api.greenhouse.io/v1/boards/example/jobs/42',
        stage: 'eligible', reason: 'eligible', verificationId: id(92), assessmentId: target.assessmentId, rank: 7 }] });
  const identity = { authority: 'greenhouse', tenant: 'example', postingId: '42' };
  const candidate = { version: 1, ...target, candidateDigest: 'd'.repeat(64), title, organization: 'Example warehouse',
    officialIdentity: identity };
  const selection_ = { goalId: other.id, vacancyId: 'campaign-vacancy', postingIndex: null, revision: 'b'.repeat(64) };
  const documents = vi.fn<Invoke>(async (name, args) => {
    if (name === 'manage_goal_packet_candidate') {
      return (args?.input as { action: string }).action === 'get' ? { ...candidate, status: 'candidate' }
        : { ...candidate, status: 'adopted', vacancyId: selection_.vacancyId, selection: selection_,
          eligibility: { goalId: other.id, assessmentId: target.assessmentId, selectedFacts: [], vacancySourceIdentity: identity,
            observationRevision: { identity, verificationId: id(92), responseSha256: 'c'.repeat(64),
              contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) } } };
    }
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    throw Error('Unavailable ' + name);
  });
  const wire = writingWire();
  // The search reserves one fixed request; the writing visit needs a fresh identifier for each exchange.
  let writing = false, issued = 0;
  const view = await openSubmittedReview(activity, discovery, documents, (command, args) => command === 'manage_writing_preference'
    ? wire.invoke(command, args) : Promise.reject(Error('Unavailable ' + command)), () => writing ? id(500 + ++issued) : id(90));
  await view.press(view.button('Run due search'));
  await view.press(view.button('Check this run'));
  const result = view.host.querySelector('[aria-label="Saved results for this run"] li')!;
  expect(result.textContent).toContain(title);
  const review = view.button('Review candidates');
  await view.press(review);
  expect(view.host.querySelector('.recorded-candidate-review')?.textContent).toContain('Partial search');
  const prepare = view.button('Prepare application');
  expect(prepare.closest('li')?.textContent).toContain(sourceUrl);
  expect(documents).not.toHaveBeenCalled();
  await view.press(prepare);
  expect(document.activeElement?.textContent).toBe('Campaign document packet');
  expect(view.button('Review documents for this vacancy').closest('li')?.textContent)
    .toContain('Example warehouse · greenhouse / example / 42');
  await view.press(view.button('Review documents for this vacancy'));
  await view.press(view.button('Prepare a document from confirmed facts'));
  const preparation = view.host.querySelector('.material-preparation')!;
  const control = view.button('Writing preferences');
  expect(control).toBeTruthy();
  wire.queue('document', 'open_unavailable');
  writing = true;
  await view.press(control);
  await view.press(view.button('Open Career profile'));
  expect(view.host.querySelector('#profile-heading')?.textContent).toBe('Career profile');
  const stay = view.button('Continue without writing preferences');
  if (stay) await view.press(stay);
  await view.press(view.button('Back to Cover letter preparation'));
  expect(view.host.querySelector('#main-content .material-preparation')).toBe(preparation);
  wire.clean();
});
