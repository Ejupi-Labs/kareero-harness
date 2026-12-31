// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountRecordedRuns } from './campaign-recorded-runs';
import { createLocalCampaignActivity, type ActivityRow, type ActivityRun, type RunResults } from './local-campaign-activity';
import { createOnlineDiscovery } from './local-online-discovery';
import type { Invoke } from './local-goals';
import { offerRecordedCandidates } from './saved-run-candidates';

const id = (n: number) => '87654321-4321-4321-8321-' + String(n).padStart(12, '0');
const now = 1_800_000_000;
const owner: ActivityRow = {
  goal: { id: id(1), title: 'Rail operations', createdAt: '2026-01-01T00:00:00.000Z' },
  campaignId: id(2), revision: 3, query: 'Station support', intervalMinutes: 60,
  nextDue: now + 60, expiresAt: now + 3_600, used: 3, maxRuns: 3,
  backgroundEnabled: false, paused: false, revoked: false, unresolvedCurrent: false, unresolvedEarlier: false,
  last: { kind: 'attempt', revision: 3, startedAt: now - 10, outcome: 'completed' },
};
const run = (n: number): ActivityRun => ({ operationId: id(n), revision: 3, due: now - n * 60,
  startedAt: now - n * 60 + 1, outcome: 'partial', candidateCount: 1, recordKey: String(n).repeat(64) });
const projection = { title: 'Evening station assistant', domain: 'jobs.example.org' };
const saved: RunResults = { status: 'run_results', checkedAt: now, row: owner, run: run(4), candidates: [projection] };
const plan = { goalId: owner.goal.id, connectionId: id(20), connectionGeneration: id(21), query: owner.query,
  allowedDomains: ['jobs.example.org'], maxCandidates: 7, intervalMinutes: owner.intervalMinutes,
  maxRuns: owner.maxRuns, expiresAt: owner.expiresAt };
const campaign = { campaignId: owner.campaignId, revision: owner.revision, plan, nextDue: owner.nextDue,
  used: owner.used, status: 'budget_exhausted', attempts: [], effectiveSearchBudget: { maxWebCalls: 2, maxOutputTokens: 1024 } };
const status = { version: 1, status: 'ok', campaigns: [campaign], choices: { connections: [] } };
const source = { title: projection.title, sourceUrl: 'https://jobs.example.org/4', apiUrl: null, stage: 'pending_source',
  reason: 'source_read_pending', verificationId: null, assessmentId: null, rank: null };
const answer = { version: 1, goalId: owner.goal.id, campaignId: owner.campaignId, expectedRevision: owner.revision,
  operationId: saved.run.operationId, recordKey: saved.run.recordKey, authorized: true, hasMatching: false, matching: null,
  reviewDigest: 'a'.repeat(64), expiresAt: owner.expiresAt, candidates: [source], shortlist: [], status: 'progressed' };
const settle = async () => { for (let n = 0; n < 64; n++) await Promise.resolve(); };
const disposals: Array<() => void> = [];
afterEach(() => {
  disposals.splice(0).forEach(dispose => dispose());
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function fixture() {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(Date, 'now').mockReturnValue(now * 1000);
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn<Invoke>();
  const online = vi.fn<Invoke>();
  const activity = createLocalCampaignActivity(read);
  const discovery = createOnlineDiscovery(online);
  const offer = offerRecordedCandidates(host, owner, { activity, discovery });
  const button = (label: string) => [...host.querySelectorAll('button')]
    .find(item => !item.closest('[hidden]') && item.textContent === label)!;
  const press = async (label: string) => {
    const target = button(label);
    expect(target).toBeTruthy();
    target.focus();
    target.click();
    await settle();
  };
  return { host, read, online, offer, activity, button, press };
}

it('opens the same later page after remount and returns without spending a run or continuing an existing grant', async () => {
  const view = fixture();
  const { host, read, online, offer, activity, press, button } = view;
  const page = (runs: ActivityRun[], hasPrevious: boolean, hasNext: boolean) => ({
    version: 1, status: 'runs', checkedAt: now, row: owner, group: 'all', runs, hasPrevious, hasNext,
  });
  for (const visit of [0, 1]) {
    read.mockResolvedValueOnce(page([run(3)], false, true)).mockResolvedValueOnce(page([run(4), run(5)], true, false))
      .mockResolvedValueOnce({ version: 1, ...saved }).mockResolvedValueOnce({ version: 1, ...saved });
    online.mockResolvedValueOnce(status).mockResolvedValueOnce(answer);
    const close = mountRecordedRuns(host, owner, activity, () => {}, { offerReview: offer });
    await settle();
    await press('Next');
    await press('Show saved results');
    const trigger = button('Review candidates');
    expect(online).toHaveBeenCalledTimes(2 * visit);
    trigger.focus();
    trigger.click();
    trigger.click();
    await settle();
    expect(read).toHaveBeenCalledTimes(4 * (visit + 1));
    expect(online).toHaveBeenCalledTimes(2 * (visit + 1));
    expect(online).toHaveBeenLastCalledWith('goal_campaign_search', { input: {
      goalId: owner.goal.id, action: 'recorded_candidates', request: {
        version: 1, campaignId: owner.campaignId, expectedRevision: owner.revision,
        operationId: id(4), recordKey: run(4).recordKey, step: 'candidate_status',
      },
    } });
    expect(host.querySelector('.recorded-candidate-review')?.textContent).toContain('Partial search');
    expect(button('Continue approved processing')).toBeTruthy();
    await press('Back to saved results');
    expect(button('Review candidates')).toBe(trigger);
    expect(document.activeElement).toBe(trigger);
    expect(button('Hide saved results')).toBeTruthy();
    expect(online).toHaveBeenCalledTimes(2 * (visit + 1));
    expect(read).toHaveBeenCalledTimes(4 * (visit + 1));
    close();
    host.replaceChildren();
  }
});

function expanded(result: RunResults = saved) {
  const view = fixture();
  const section = view.host.appendChild(document.createElement('section'));
  const other = section.appendChild(document.createElement('button'));
  const parent = section.appendChild(document.createElement('div'));
  const dispose = view.offer(parent, result, () => true);
  if (dispose) disposals.push(dispose);
  return { ...view, other, dispose, parent, trigger: view.button('Review candidates') };
}

it.each(['old revision', 'paused', 'revoked', 'expired', 'empty', 'wrong goal', 'missing key'])(
  'keeps the original %s result passive', reason => {
    const result = structuredClone(saved);
    if (reason === 'old revision') result.run.revision--;
    if (reason === 'paused') result.row.paused = true;
    if (reason === 'revoked') result.row.revoked = true;
    if (reason === 'expired') result.row.expiresAt = now;
    if (reason === 'empty') result.candidates = [];
    if (reason === 'wrong goal') result.row.goal.id = id(8);
    if (reason === 'missing key') result.run.recordKey = null;
    const { read, online, trigger } = expanded(result);
    expect(trigger).toBeUndefined();
    expect(read).not.toHaveBeenCalled();
    expect(online).not.toHaveBeenCalled();
  });

it('offers a confirmed result while an earlier search stays unconfirmed', () => {
  const result = structuredClone(saved);
  result.row.unresolvedEarlier = true;
  expect(expanded(result).trigger).toBeTruthy();
});

it.each(['record', 'title', 'plan'])('requires a new list after a changed %s even if the old result returns', async reason => {
  const { read, online, trigger, parent } = expanded();
  read.mockResolvedValueOnce(reason === 'record' ? { version: 1, status: 'stale' } :
    { version: 1, ...saved, candidates: reason === 'title' ? [{ ...projection, title: 'Different role' }] : [projection] })
    .mockResolvedValueOnce({ version: 1, ...saved });
  online.mockResolvedValueOnce({ ...status, campaigns: [{ ...campaign, plan: { ...plan, query: 'Changed' } }] });
  trigger.click();
  await settle();
  expect(parent.textContent).toContain('changed');
  expect(trigger.getAttribute('aria-disabled')).toBe('true');
  trigger.click();
  await settle();
  expect(read).toHaveBeenCalledOnce();
  expect(online).toHaveBeenCalledTimes(reason === 'plan' ? 1 : 0);
});

it.each(['move', 'selection', 'leave'])('drops the late result when I %s during the check', async reason => {
  const { read, online, trigger, other, parent, dispose } = expanded();
  let complete!: (value: unknown) => void;
  read.mockReturnValueOnce(new Promise(resolve => { complete = resolve; }));
  trigger.focus();
  trigger.click();
  const note = parent.querySelector('[role="status"]')!;
  const selection = document.getSelection()!;
  if (reason === 'move') other.focus();
  if (reason === 'leave') dispose?.();
  if (reason === 'selection') selection.selectAllChildren(note);
  complete({ version: 1, ...saved });
  await settle();
  expect(online).not.toHaveBeenCalled();
  if (reason === 'move') expect(document.activeElement).toBe(other);
  if (reason === 'leave') expect(parent.childElementCount).toBe(0);
  if (reason === 'selection') {
    expect(selection.toString()).toBe('Checking this saved run…');
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(note.textContent).toContain('when you are ready');
  }
});

it.each(['title', 'domain', 'expiry'])('refuses a first candidate answer with a different %s', async reason => {
  const { read, online, press, host, button } = expanded();
  read.mockResolvedValueOnce({ version: 1, ...saved });
  const different = { ...source, ...(reason === 'title' ? { title: 'Other job' } :
    reason === 'domain' ? { sourceUrl: 'https://other.example.org/4' } : {}) };
  online.mockResolvedValueOnce(status).mockResolvedValueOnce({
    ...answer, candidates: [different], expiresAt: reason === 'expiry' ? now + 60 : owner.expiresAt,
  });
  await press('Review candidates');
  expect(host.querySelector('.recorded-candidate-steps')?.textContent).toContain('could not confirm this run');
  expect(button('Continue approved processing')).toBeUndefined();
  expect(online).toHaveBeenCalledTimes(2);
});

it('ignores a second or cancelled activation after the first read settles', async () => {
  const { read, online, trigger, host } = expanded();
  read.mockResolvedValueOnce({ version: 1, status: 'unavailable' }).mockResolvedValueOnce({ version: 1, ...saved });
  online.mockResolvedValueOnce(status).mockResolvedValueOnce(answer);
  const click = (detail: number) => new MouseEvent('click', { bubbles: true, cancelable: true, detail });
  trigger.dispatchEvent(click(1));
  await settle();
  trigger.dispatchEvent(click(2));
  const cancelled = click(1);
  cancelled.preventDefault();
  trigger.dispatchEvent(cancelled);
  await settle();
  expect(read).toHaveBeenCalledOnce();
  expect(online).not.toHaveBeenCalled();
  trigger.dispatchEvent(click(1));
  await settle();
  expect(read).toHaveBeenCalledTimes(2);
  expect(host.querySelector('.recorded-candidate-steps')).toBeTruthy();
});

it.each(['document', 'source'])('retires the answer if the %s is hidden', async reason => {
  const { read, online, trigger, host } = expanded();
  let complete!: (value: unknown) => void;
  read.mockReturnValueOnce(new Promise(resolve => { complete = resolve; }));
  trigger.click();
  if (reason === 'source') host.setAttribute('aria-hidden', 'true');
  else vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  complete({ version: 1, ...saved });
  await settle();
  expect(online).not.toHaveBeenCalled();
  expect(host.querySelector('.recorded-candidate-steps')).toBeNull();
  expect(trigger.getAttribute('aria-disabled')).not.toBe('true');
  expect(host.textContent).toContain('Review interrupted');
});
