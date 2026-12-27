import { afterEach, expect, it, vi } from 'vitest';
import { dueSearchAvailable, reviewDueSearch } from './due-campaign-search';
import { createLocalCampaignActivity, type ActivityRow } from './local-campaign-activity';
import type { Invoke } from './local-goals';
import { createOnlineDiscovery, type Campaign } from './local-online-discovery';

const id = (n: number) => `87654321-4321-4321-8321-${String(n).padStart(12, '0')}`;
const now = 1_800_000_000;
const row: ActivityRow = {
  goal: { id: id(1), title: 'Support', createdAt: '2026-01-01T00:00:00.000Z' },
  campaignId: id(2), revision: 3, query: 'rail support', intervalMinutes: 60,
  nextDue: now - 60, expiresAt: now + 60, used: 0, maxRuns: 5,
  backgroundEnabled: false, paused: false, revoked: false,
  unresolvedCurrent: false, unresolvedEarlier: false, last: { kind: 'none' },
};
const campaign: Campaign = {
  campaignId: row.campaignId, revision: row.revision, nextDue: row.nextDue, used: row.used,
  plan: { goalId: row.goal.id, connectionId: id(3), connectionGeneration: id(4), query: row.query,
    intervalMinutes: row.intervalMinutes, expiresAt: row.expiresAt, maxRuns: row.maxRuns,
    allowedDomains: ['jobs.example.org'], maxCandidates: 4, sourcePolicy: 'official_boards_v1' },
  effectiveSearchBudget: { maxWebCalls: 2, maxOutputTokens: 1024 },
  status: 'active', attempts: [],
};
const connection = { id: id(3), generation: id(4), model: 'reviewed-model' };
const selection = { version: 1, status: 'selection', checkedAt: now, row };
const status = { version: 1, status: 'ok', campaigns: [campaign], choices: { connections: [connection] } };
const attempt = { version: 1, status: 'completed', operationId: id(5),
  campaignId: row.campaignId, revision: row.revision };

function visit() {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(selection).mockResolvedValueOnce(status);
  return setup(call);
}

function setup(call: ReturnType<typeof vi.fn<Invoke>>) {
  vi.spyOn(Date, 'now').mockReturnValue(now * 1000);
  let live = true;
  const makeId = vi.fn(() => id(5));
  return {
    call, makeId,
    close: () => { live = false; },
    review: () => reviewDueSearch(row, createLocalCampaignActivity(call), createOnlineDiscovery(call), makeId, () => live),
  };
}

afterEach(() => vi.restoreAllMocks());

it('offers only a due, eligible occurrence, independent of automatic worker settings', () => {
  expect(dueSearchAvailable(row, row.nextDue)).toBe(true);
  expect(dueSearchAvailable(row, row.nextDue - 1)).toBe(false);
  expect(dueSearchAvailable(row, row.expiresAt)).toBe(false);
  for (const change of [{ paused: true }, { revoked: true }, { used: row.maxRuns },
    { unresolvedCurrent: true }, { unresolvedEarlier: true }]) {
    expect(dueSearchAvailable({ ...row, ...change }, now)).toBe(false);
  }
});

it('reads just the exact selected occurrence and submits one discovery without advancing approved sources', async () => {
  const test = visit();
  test.call.mockResolvedValueOnce(attempt);
  const review = await test.review();
  expect(review).toEqual({ model: connection.model, allowedDomains: ['jobs.example.org'],
    maxCandidates: 4, maxWebCalls: 2, maxOutputTokens: 1024, run: expect.any(Function) });
  expect(test.makeId).not.toHaveBeenCalled();
  expect(test.call.mock.calls).toEqual([
    ['read_campaign_activity', { input: { version: 1, action: 'select',
      goalId: row.goal.id, campaignId: row.campaignId, revision: row.revision } }],
    ['goal_campaign_search', { input: { goalId: row.goal.id, action: 'status',
      request: { version: 1, includeChoices: true, campaignId: row.campaignId } } }],
  ]);
  if (!review) throw new Error('Review was unavailable');
  const first = review.run();
  expect(await review.run()).toBe('ignored');
  expect(await first).toBe('completed');
  expect(test.makeId).toHaveBeenCalledTimes(1);
  expect(test.call).toHaveBeenCalledTimes(3);
  expect(test.call).toHaveBeenLastCalledWith('goal_campaign_search', { input: {
    goalId: row.goal.id, action: 'run_due', request: { version: 1, requestId: id(5),
      campaignId: row.campaignId, expectedRevision: row.revision, expectedDue: row.nextDue },
  } });
});

it('refuses changed selection evidence before reading connections', async () => {
  for (const change of [
    { goal: { ...row.goal, id: id(9) } },
    { goal: { ...row.goal, title: 'Different support' } },
    { goal: { ...row.goal, createdAt: '2026-02-01T00:00:00.000Z' } },
    { campaignId: id(9) }, { revision: 4 }, { query: 'other support' }, { intervalMinutes: 30 },
    { nextDue: row.nextDue + 1 }, { used: 1, last: { kind: 'unavailable' } },
    { maxRuns: 4 }, { expiresAt: row.expiresAt + 1 }, { paused: true },
    { revoked: true }, { unresolvedEarlier: true, last: { kind: 'unavailable' } },
  ]) {
    const test = setup(vi.fn<Invoke>().mockResolvedValueOnce({ ...selection, row: { ...row, ...change } }));
    expect(await test.review()).toBeNull();
    expect(test.call).toHaveBeenCalledTimes(1);
    expect(test.makeId).not.toHaveBeenCalled();
  }
});

it('refuses a crossed campaign, changed counters, missing connection or duplicate native record', async () => {
  for (const reply of [
    { ...status, campaigns: [] }, { ...status, campaigns: [campaign, campaign] },
    ...[{ campaignId: id(9) }, { revision: 2 }, { nextDue: now }, { used: 1 }, { status: 'uncertain' },
      { plan: { ...campaign.plan, goalId: id(8) } }, { plan: { ...campaign.plan, expiresAt: row.expiresAt + 1 } }]
      .map(change => ({ ...status, campaigns: [{ ...campaign, ...change }] })),
    ...[[], [connection, connection], [{ ...connection, generation: id(8) }], [{ ...connection, id: id(8) }]]
      .map(connections => ({ ...status, choices: { connections } })),
  ]) {
    const test = setup(vi.fn<Invoke>().mockResolvedValueOnce(selection).mockResolvedValueOnce(reply));
    expect(await test.review()).toBeNull();
    expect(test.call).toHaveBeenCalledTimes(2);
    expect(test.makeId).not.toHaveBeenCalled();
  }
});

it.each([
  [{ ...attempt, status: 'partial' }, 'partial'],
  [{ ...attempt, status: 'uncertain' }, 'uncertain'],
  [{ version: 1, status: 'idle' }, 'idle'],
  [{ ...attempt, operationId: id(8) }, 'unconfirmed'],
  [{ ...attempt, campaignId: id(8) }, 'unconfirmed'],
  [{ ...attempt, revision: 2 }, 'unconfirmed'],
  [{ ...attempt, status: 'finished' }, 'unconfirmed'],
  [{ ...attempt, status: 'constructor' }, 'unconfirmed'],
  [{ status: 'completed' }, 'unconfirmed'],
])('returns only the bounded outcome for %j', async (reply, outcome) => {
  const test = visit();
  test.call.mockResolvedValueOnce(reply);
  const review = await test.review();
  expect(await review?.run()).toBe(outcome);
  expect(await review?.run()).toBe('ignored');
  expect(test.call).toHaveBeenCalledTimes(3);
});

it('does not dispatch on expiry, clock rollback, or a detached control', async () => {
  for (const time of [row.expiresAt, row.nextDue - 1]) {
    const test = visit();
    const review = await test.review();
    vi.mocked(Date.now).mockReturnValue(time * 1000);
    expect(await review?.run()).toBe('not_due');
    expect(await review?.run()).toBe('ignored');
    expect(test.call).toHaveBeenCalledTimes(2);
  }
  const test = visit();
  const review = await test.review();
  test.close();
  expect(await review?.run()).toBe('ignored');
  expect(test.call).toHaveBeenCalledTimes(2);
});

it('retires selections and submitted actions on leaving, without replay or later data', async () => {
  let finish!: (value: unknown) => void;
  const first = setup(vi.fn<Invoke>(() => new Promise(resolve => { finish = resolve; })));
  const waiting = first.review();
  first.close();
  finish(selection);
  expect(await waiting).toBeNull();
  expect(first.call).toHaveBeenCalledTimes(1);

  const second = visit();
  second.call.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  const review = await second.review();
  const running = review?.run();
  second.close();
  finish(attempt);
  expect(await running).toBe('ignored');
  expect(await review?.run()).toBe('ignored');
  expect(second.call).toHaveBeenCalledTimes(3);
});

it('leaves the domain list empty when unrestricted and closes a lost reply as unconfirmed', async () => {
  const unrestricted = { ...campaign, plan: { ...campaign.plan, allowedDomains: [] } };
  const test = setup(vi.fn<Invoke>().mockResolvedValueOnce(selection)
    .mockResolvedValueOnce({ ...status, campaigns: [unrestricted] })
    .mockRejectedValueOnce(new Error('private details')));
  const review = await test.review();
  expect(review?.allowedDomains).toEqual([]);
  expect(await review?.run()).toBe('unconfirmed');
  expect(await review?.run()).toBe('ignored');
  expect(test.call).toHaveBeenCalledTimes(3);
});

it('stops if the view retires during the connection read or occurrence approval', async () => {
  let began!: () => void;
  let finish!: (value: unknown) => void;
  const started = new Promise<void>(resolve => { began = resolve; });
  const first = setup(vi.fn<Invoke>().mockResolvedValueOnce(selection).mockImplementationOnce(() => {
    began();
    return new Promise(resolve => { finish = resolve; });
  }));
  const pending = first.review();
  await started;
  first.close();
  finish(status);
  expect(await pending).toBeNull();
  expect(first.call).toHaveBeenCalledTimes(2);

  const second = visit();
  const review = await second.review();
  second.makeId.mockImplementationOnce(() => {
    vi.mocked(Date.now).mockReturnValue(row.expiresAt * 1000);
    return id(5);
  });
  expect(await review?.run()).toBe('not_due');
  expect(second.call).toHaveBeenCalledTimes(2);
});
