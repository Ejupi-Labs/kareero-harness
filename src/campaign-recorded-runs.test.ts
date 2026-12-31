// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountRecordedRuns } from './campaign-recorded-runs';
import { createLocalCampaignActivity, type ActivityRow, type ActivityRun, type RunResults } from './local-campaign-activity';
import type { Invoke } from './local-goals';

const id = (n: number) => `87654321-4321-4321-8321-${String(n).padStart(12, '0')}`;
const checkedAt = 1_800_000_000;
const row: ActivityRow = {
  goal: { id: id(1), title: 'Support', createdAt: '2026-01-01T00:00:00.000Z' },
  campaignId: id(2), revision: 3, query: 'rail support', intervalMinutes: 60,
  nextDue: checkedAt + 60, expiresAt: checkedAt + 3_600, used: 3, maxRuns: 3,
  backgroundEnabled: false, paused: false, revoked: false, unresolvedCurrent: false, unresolvedEarlier: false,
  last: { kind: 'attempt', revision: 3, startedAt: checkedAt - 10, outcome: 'completed' },
};
const run = (n: number): ActivityRun => ({ operationId: id(n), revision: 3, due: checkedAt - n * 60,
  startedAt: checkedAt - n * 60 + 1, outcome: 'partial', candidateCount: 1, recordKey: String(n).repeat(64) });
const page = (runs: ActivityRun[], hasPrevious = false, hasNext = false) => ({
  version: 1, status: 'runs', checkedAt, row, group: 'all', runs, hasPrevious, hasNext,
});
const saved = (n: number): RunResults => ({ status: 'run_results', checkedAt, row, run: run(n),
  candidates: [{ title: 'Rail support engineer', domain: 'jobs.example.org' }] });
const flush = async () => { for (let n = 0; n < 32; n++) await Promise.resolve(); };
let close: (() => void) | undefined;
afterEach(() => {
  close?.();
  close = undefined;
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

async function open(call: ReturnType<typeof vi.fn<Invoke>>, settings = false) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const host = document.body.appendChild(document.createElement('main'));
  const entries: { results: RunResults; available: () => boolean; control: HTMLButtonElement; dispose: () => void }[] = [];
  close = mountRecordedRuns(host, row, createLocalCampaignActivity(call), () => close?.(), {
    fromUnconfirmedSettings: settings || undefined,
    offerReview(parent, results, available) {
      expect(parent.querySelector('ol')?.textContent).toContain('Rail support engineer');
      expect(available()).toBe(true);
      const region = document.createElement('div');
      region.className = 'recorded-candidate-choice';
      const control = document.createElement('button');
      control.textContent = 'Review candidates';
      region.append(control);
      parent.append(region);
      const dispose = vi.fn(() => {
        expect(available()).toBe(false);
        expect(control.isConnected).toBe(true);
        expect(parent.hidden).toBe(false);
        region.remove();
      });
      entries.push({ results, available, control, dispose });
      return dispose;
    },
  });
  await flush();
  const button = (label: string, index = 0) => [...host.querySelectorAll('button')].filter(b => b.textContent === label)[index];
  const press = async (label: string) => { button(label).click(); await flush(); };
  return { entries, button, press, host };
}

it('keeps the later page and exact expanded run until hide, refresh or Back', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(page([run(3)], false, true))
    .mockResolvedValueOnce(page([run(4), run(5)], true))
    .mockResolvedValueOnce({ version: 1, ...saved(4) }).mockResolvedValueOnce({ version: 1, ...saved(4) })
    .mockResolvedValueOnce(page([run(4), run(5)], true)).mockResolvedValueOnce({ version: 1, ...saved(5) });
  const { entries, button, press, host } = await open(call);
  await press('Next');
  const original = button('Show saved results');
  await press('Show saved results');
  expect(entries[0].results).toEqual(saved(4));
  expect(document.activeElement).toBe(original);
  host.hidden = true;
  expect(entries[0].available()).toBe(false);
  host.hidden = false;
  await press('Hide saved results');
  expect(entries[0].dispose).toHaveBeenCalledOnce();
  expect(document.activeElement).toBe(original);
  await press('Show saved results');
  expect(entries[0].available()).toBe(false);
  expect(entries[1].available()).toBe(true);
  await press('Refresh');
  expect(entries[1].dispose).toHaveBeenCalledOnce();
  const owner = { version: 1, goalId: row.goal.id, campaignId: row.campaignId, revision: row.revision };
  const initial = { ...owner, action: 'runs', group: 'all', cursor: null };
  const later = { ...initial, cursor: { direction: 'next', operationId: id(3) } };
  const read = (n: number) => ({ ...owner, action: 'run_results', operationId: id(n), recordKey: run(n).recordKey });
  const calls = (inputs: object[]) => inputs.map(input => ['read_campaign_activity', { input }]);
  const throughRefresh = [initial, later, read(4), read(4), later];
  expect(call.mock.calls).toEqual(calls(throughRefresh));
  button('Show saved results', 1).click();
  await flush();
  expect(entries[2].results).toEqual(saved(5));
  await press('Back to activity');
  expect(entries[2].dispose).toHaveBeenCalledOnce();
  expect(call.mock.calls).toEqual(calls([...throughRefresh, read(5)]));
});

it('isolates identical visible results during another read and a sibling review check', async () => {
  let resolve!: (value: unknown) => void;
  const call = vi.fn<Invoke>().mockResolvedValueOnce(page([run(4), run(5)]))
    .mockResolvedValueOnce({ version: 1, ...saved(4) })
    .mockReturnValueOnce(new Promise(done => { resolve = done; }));
  const { entries, button, press } = await open(call);
  await press('Show saved results');
  const first = entries[0];
  button('Show saved results').click();
  expect(first.available()).toBe(false);
  expect(first.control.getAttribute('aria-disabled')).toBe('true');
  resolve({ version: 1, ...saved(5) });
  await flush();
  expect(first.available()).toBe(true);
  expect(first.control.getAttribute('aria-disabled')).not.toBe('true');
  const second = entries[1];
  expect(second.results).toEqual(saved(5));
  second.control.setAttribute('aria-disabled', 'true');
  second.control.parentElement!.setAttribute('aria-busy', 'true');
  expect(first.available()).toBe(false);
  expect(second.available()).toBe(true);
  await flush();
  expect(first.control.getAttribute('aria-disabled')).toBe('true');
  await press('Hide saved results');
  expect(first.dispose).toHaveBeenCalledOnce();
  expect(second.control.getAttribute('aria-disabled')).toBe('true');
  expect(second.available()).toBe(true);
  expect(call).toHaveBeenCalledTimes(3);
});

it('keeps the run settings route passive even after choosing All runs', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce({ ...page([]), group: 'unconfirmed' })
    .mockResolvedValueOnce(page([run(4)])).mockResolvedValueOnce({ version: 1, ...saved(4) });
  const { entries, host, press } = await open(call, true);
  await press('All runs');
  await press('Show saved results');
  expect(host.querySelector('ol')?.textContent).toContain('Rail support engineer');
  expect(entries).toHaveLength(0);
  expect(call).toHaveBeenCalledTimes(3);
});

it('retires the other action but keeps its saved text when a sibling record changes', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(page([run(4), run(5)]))
    .mockResolvedValueOnce({ version: 1, ...saved(4) })
    .mockResolvedValueOnce({ version: 1, ...saved(5), run: { ...run(5), recordKey: run(4).recordKey } });
  const { entries, host, press } = await open(call);
  await press('Show saved results');
  const listing = host.querySelector('li');
  await press('Show saved results');
  expect(entries).toHaveLength(1);
  expect(entries[0].dispose).toHaveBeenCalledOnce();
  expect(entries[0].available()).toBe(false);
  expect(host.querySelector('li')).toBe(listing);
  expect(host.querySelector('.recorded-candidate-choice')).toBeNull();
  expect(call).toHaveBeenCalledTimes(3);
});

it.each([
  ['expired', { expiresAt: 1 }], ['paused', { expiresAt: 4_000_000_000, paused: true }],
  ['revoked', { expiresAt: 4_000_000_000, revoked: true, paused: true }],
])('says where a found vacancy is prepared when the plan is %s', async (_, stopped) => {
  const ended = { ...row, ...stopped };
  const call = vi.fn<Invoke>().mockResolvedValueOnce({ ...page([run(4)]), row: ended })
    .mockResolvedValueOnce({ version: 1, ...saved(4), row: ended });
  const host = document.body.appendChild(document.createElement('main'));
  close = mountRecordedRuns(host, ended, createLocalCampaignActivity(call), () => close?.());
  await flush();
  [...host.querySelectorAll('button')].find(b => b.textContent === 'Show saved results')!.click();
  await flush();
  expect(host.textContent).toContain('open the goal “Support” and use its Campaign shortlist.');
});
