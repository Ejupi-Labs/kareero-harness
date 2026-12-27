import { expect, it, vi } from 'vitest';
import { createLocalCampaignActivity, type ActivityRow, type ActivityRun } from './local-campaign-activity';
import type { Invoke } from './local-goals';

const id = (n: number) => `87654321-4321-4321-8321-${String(n).padStart(12, '0')}`;
const row: ActivityRow = { goal: { id: id(1), title: 'Rail work', createdAt: '2026-01-01T00:00:00.000Z' },
  campaignId: id(2), revision: 3, query: 'rail', intervalMinutes: 60, nextDue: 200, expiresAt: 300,
  used: 2, maxRuns: 5, backgroundEnabled: false, paused: false, revoked: false,
  unresolvedCurrent: false, unresolvedEarlier: true, last: { kind: 'attempt', revision: 3, startedAt: 120, outcome: 'completed' } };
const run: ActivityRun = { operationId: id(3), revision: 2, due: 80, startedAt: 100, outcome: 'uncertain', candidateCount: null, recordKey: null };
const complete: ActivityRun = { operationId: id(4), revision: 3, due: 110, startedAt: 120, outcome: 'completed', candidateCount: 1, recordKey: 'a'.repeat(64) };
const runs = { version: 1, status: 'runs', checkedAt: 150, row, group: 'unconfirmed', hasPrevious: false, hasNext: false, runs: [run] };
const results = { version: 1, status: 'run_results', checkedAt: 150, row, run: complete, candidates: [{ title: 'Engineer', domain: 'jobs.example.org' }] };

it('reads the selected campaign with an explicit group and cursor and returns a detached page', async () => {
  const call = vi.fn<Invoke>().mockResolvedValue(runs);
  const activity = createLocalCampaignActivity(call);
  const result = await activity.runs(row, 'unconfirmed', null);
  const { version: _version, ...expected } = runs;
  expect(result).toEqual(expected);
  expect(call).toHaveBeenCalledExactlyOnceWith('read_campaign_activity', { input: { version: 1, action: 'runs',
    goalId: row.goal.id, campaignId: row.campaignId, revision: row.revision, group: 'unconfirmed', cursor: null } });
  if (result.status === 'runs') { result.runs[0].revision = 1; expect(runs.runs[0].revision).toBe(2); }
});

it('validates run identity, outcome, cursor and first blocker consistency without side effects', async () => {
  const call = vi.fn<Invoke>(); const activity = createLocalCampaignActivity(call);
  for (const bad of [
    { ...runs, runs: [{ ...run, due: run.startedAt + 1 }] },
    { ...runs, runs: [{ ...run, revision: row.revision }] },
    { ...runs, extra: true }, { ...runs, row: { ...row, campaignId: id(8) } },
    { ...runs, group: 'all' }, { ...runs, runs: [] }, { ...runs, runs: [run, run] },
    { ...runs, runs: [{ ...run, revision: 4 }] }, { ...runs, runs: [{ ...run, startedAt: 151 }] },
    { ...runs, runs: [{ ...run, candidateCount: 0 }] }, { ...runs, runs: [{ ...run, outcome: 'completed', candidateCount: 0, recordKey: null }] },
    { ...runs, hasPrevious: true }, { ...runs, runs: [{ ...run, unexpected: true }] },
  ]) {
    call.mockResolvedValueOnce(bad);
    expect(await activity.runs(row, 'unconfirmed', null)).toEqual({ status: 'unavailable' });
  }
  call.mockClear();
  expect(await activity.runs(row, 'all', { direction: 'next', operationId: 'bad' })).toEqual({ status: 'unavailable' });
  expect(call).not.toHaveBeenCalled();
  call.mockResolvedValueOnce({ version: 1, status: 'stale' });
  expect(await activity.runs(row, 'all', null)).toEqual({ status: 'stale' });
});

it('preserves both page directions and requires ordered all-runs metadata', async () => {
  const call = vi.fn<Invoke>(); const activity = createLocalCampaignActivity(call);
  const older = { ...run, outcome: 'unavailable' };
  const page = { ...runs, group: 'all', runs: [complete, older], hasPrevious: true, hasNext: true };
  for (const direction of ['next', 'previous'] as const) {
    call.mockResolvedValueOnce(page);
    expect((await activity.runs(row, 'all', { direction, operationId: id(7) })).status).toBe('runs');
  }
  call.mockResolvedValueOnce({ ...page, runs: [older, complete] });
  expect(await activity.runs(row, 'all', { direction: 'next', operationId: id(7) })).toEqual({ status: 'unavailable' });
});

it('opens only results matching the exact selected record and public hostname', async () => {
  const call = vi.fn<Invoke>().mockResolvedValue(results); const activity = createLocalCampaignActivity(call);
  const reply = await activity.runResults(row, complete);
  expect(reply).toEqual({ status: 'run_results', checkedAt: 150, row, run: complete, candidates: results.candidates });
  expect(call).toHaveBeenCalledWith('read_campaign_activity', { input: { version: 1, action: 'run_results',
    goalId: row.goal.id, campaignId: row.campaignId, revision: row.revision, operationId: complete.operationId, recordKey: complete.recordKey } });
  for (const bad of [{ ...results, run: { ...complete, recordKey: 'b'.repeat(64) } },
    { ...results, candidates: [{ title: 'Engineer', domain: 'https://jobs.example.org' }] },
    { ...results, candidates: [{ title: '', domain: 'jobs.example.org' }] },
    ...['localhost', 'jobs.invalid', 'jobs.onion', 'home.arpa', 'jobs.home.arpa', 'jobs.12', 'jobs.0x7f']
      .map(domain => ({ ...results, candidates: [{ title: 'Engineer', domain }] })),
    { ...results, candidates: [{ ...results.candidates[0], url: 'https://jobs.example.org' }] },
    { ...results, candidates: [] }]) {
    call.mockResolvedValueOnce(bad);
    expect(await activity.runResults(row, complete)).toEqual({ status: 'unavailable' });
  }
  call.mockClear();
  expect(await activity.runResults(row, run)).toEqual({ status: 'unavailable' });
  expect(call).not.toHaveBeenCalled();
});


it('pins the selected plan and run while a native read is pending', async () => {
  let finish!: (value: unknown) => void;
  const call = vi.fn<Invoke>(() => new Promise(resolve => { finish = resolve; }));
  const activity = createLocalCampaignActivity(call);
  const original = structuredClone(row), chosen = structuredClone(complete);
  const waiting = activity.runResults(original, chosen);
  original.query = 'a later query'; chosen.recordKey = 'c'.repeat(64);
  finish(results);
  expect((await waiting).status).toBe('run_results');
  expect(call.mock.calls[0][1]).toMatchObject({ input: { recordKey: 'a'.repeat(64) } });
});
