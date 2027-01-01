import { expect, it, vi } from 'vitest';
import { createCompanyPrioritiesNative } from './company-priorities-native';
import type { PriorityChange } from './company-priorities/types';
import type { Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

const handle = (suffix: string) => 'aa3e4567-e89b-42d3-a456-00000000000' + suffix;
const entry = handle('1'), evidence = handle('2'), requestId = handle('3');
const child: SavedGoalFeatureEntry<'followed_companies'> = {
  feature: 'followed_companies', useCurrent: work => work(entry), returnToParent: () => undefined, close: () => {},
};
const assessment = {
  criteriaRevision: 0, criteriaEffectiveAt: null, evidenceRevision: 0,
  components: { favorable: 0, contrary: 0, conflicting: 0, unknown: 0 },
  attention: null, criteria: [],
};
const view = { assessment, comparison: [], official: null };
const change: PriorityChange = { kind: 'add', criterion: handle('4'), direction: 'supports', source: { kind: 'official' } };

it('sends only the exact current entry and operation-specific input', async () => {
  const review = { requestId, firstSave: false, assessment, comparison: [] };
  const call = vi.fn<Invoke>().mockResolvedValueOnce(view).mockResolvedValueOnce(review)
    .mockResolvedValueOnce({ kind: 'unresolved' }).mockResolvedValueOnce({ kind: 'saved', view })
    .mockResolvedValueOnce({ entries: [], after: null });
  const api = createCompanyPrioritiesNative(child, call)(evidence, () => true);
  await expect(api.read()).resolves.toEqual(view);
  await expect(api.review(change)).resolves.toEqual(review);
  await expect(api.save(requestId)).resolves.toEqual({ kind: 'unresolved' });
  await expect(api.check(requestId)).resolves.toEqual({ kind: 'saved', view });
  await expect(api.history(7)).resolves.toEqual({ entries: [], after: null });
  expect(call.mock.calls).toEqual([
    ['visit_company_priorities', { request: { operation: 'read', entry, evidence } }],
    ['visit_company_priorities', { request: { operation: 'review', entry, evidence, change } }],
    ['visit_company_priorities', { request: { operation: 'save', entry, evidence, requestId } }],
    ['visit_company_priorities', { request: { operation: 'check', entry, evidence, requestId } }],
    ['visit_company_priorities', { request: { operation: 'history', entry, evidence, after: 7 } }],
  ]);
});

it('refuses supplied authority, nested extra keys and invalid history or consent before invoking', async () => {
  const call = vi.fn<Invoke>();
  const api = createCompanyPrioritiesNative(child, call)(evidence, () => true);
  await expect(api.review({ ...change, source: { kind: 'official', url: 'https://example.org/' } } as PriorityChange)).rejects.toBe('unavailable');
  await expect(api.review({ ...change, goal: handle('6') } as PriorityChange)).rejects.toBe('unavailable');
  await expect(api.save('arbitrary')).rejects.toBe('unavailable');
  await expect(api.history(513)).rejects.toBe('unavailable');
  expect(call).not.toHaveBeenCalled();
});

it('rejects malformed, crossed and oversized native results and ignores a retired detail', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce({ ...view, goal: handle('8') })
    .mockResolvedValueOnce({ ...view, comparison: new Array(201).fill({ label: 'Synthetic' }) })
    .mockResolvedValueOnce({ entries: [{ position: 2, at: 0, kind: 'criteria', assessment, evidence: [] }], after: 2 })
    .mockResolvedValueOnce({ kind: 'saved', view: { ...view, assessment: { ...assessment, attention: '0' } } })
    .mockResolvedValueOnce(view);
  let current = true;
  const api = createCompanyPrioritiesNative(child, call)(evidence, () => current);
  await expect(api.read()).rejects.toBe('unavailable');
  await expect(api.read()).rejects.toBe('unavailable');
  await expect(api.history(1)).rejects.toBe('unavailable');
  await expect(api.check(requestId)).rejects.toBe('unavailable');
  const late = api.read();
  current = false;
  await expect(late).rejects.toBe('unavailable');
});

it('retires the still-current owner only for the closed stale parent rejection', async () => {
  const retire = vi.fn();
  const call = vi.fn<Invoke>().mockRejectedValueOnce('unexpected private detail').mockRejectedValueOnce('stale_parent');
  const api = createCompanyPrioritiesNative(child, call, retire)(evidence, () => true);
  await expect(api.read()).rejects.toBe('unavailable');
  expect(retire).not.toHaveBeenCalled();
  await expect(api.read()).rejects.toBe('unavailable');
  expect(retire).toHaveBeenCalledOnce();
});

it('says that a save which waited too long saved nothing, and nothing new about a check', async () => {
  const call = vi.fn<Invoke>().mockRejectedValue('busy');
  const api = createCompanyPrioritiesNative(child, call)(evidence, () => true);
  await expect(api.save(requestId)).resolves.toEqual({ kind: 'absent' });
  await expect(api.check(requestId)).rejects.toBe('unavailable');
  await expect(api.read()).rejects.toBe('unavailable');
});

const citation = (url: string) => ({
  description: 'Recorded public account', sourceType: 'Interview', url, quote: 'Shifts start at six.',
  accessed: '2026-10-05', published: null, team: null,
});
const personalChange = (url: string): PriorityChange => ({
  kind: 'add', criterion: handle('4'), direction: 'supports', source: { kind: 'personal', ...citation(url) },
});

it('round trips the whole Unicode personal citation through review, save, reopen and history', async () => {
  const prefix = 'https://example.org/';
  const boundary = prefix + '路'.repeat(2048 - prefix.length);
  for (const url of [prefix + '路'.repeat(1500), boundary]) {
    const statement = {
      id: handle('5'), criterion: handle('4'), direction: 'supports', passage: citation(url),
      official: false, at: 1, status: 'active', statusAt: null,
    };
    const result = {
      ...assessment, criteriaRevision: 1, criteriaEffectiveAt: 1, evidenceRevision: 1,
      attention: 1, components: { ...assessment.components, favorable: 1 },
      criteria: [{ criterion: { id: handle('4'), text: 'Hours', team: null, importance: 1 }, outcome: 'favorable',
        judgments: [statement] }],
    };
    const saved = { ...view, assessment: result };
    const preview = { requestId, firstSave: false, assessment: result, comparison: [] };
    const history = { entries: [{ position: 2, at: 1, kind: 'add', assessment: result, evidence: [statement] }], after: null };
    const call = vi.fn<Invoke>().mockResolvedValueOnce(preview).mockResolvedValueOnce({ kind: 'saved', view: saved })
      .mockResolvedValueOnce(saved).mockResolvedValueOnce(history);
    const api = createCompanyPrioritiesNative(child, call)(evidence, () => true);
    await expect(api.review(personalChange(url))).resolves.toEqual(preview);
    expect(call.mock.calls[0]?.[1]).toEqual({
      request: { operation: 'review', entry, evidence, change: personalChange(url) },
    });
    await expect(api.save(requestId)).resolves.toEqual({ kind: 'saved', view: saved });
    await expect(api.read()).resolves.toEqual(saved);
    await expect(api.history(null)).resolves.toEqual(history);
  }
  const rejected = vi.fn<Invoke>();
  await expect(createCompanyPrioritiesNative(child, rejected)(evidence, () => true)
    .review(personalChange(boundary + '路'))).rejects.toBe('unavailable');
  expect(rejected).not.toHaveBeenCalled();
});

it('preserves the official byte limit while refusing the full reserved IPv4 range for personal citations', async () => {
  const overOfficialLimit = 'https://example.org/' + '路'.repeat(1500);
  const passage = { ...citation(overOfficialLimit), sourceType: 'Official company evidence' };
  const call = vi.fn<Invoke>().mockResolvedValueOnce({
    ...view, official: { passage, outcome: 'confirmed', observedAt: 1 },
  }).mockResolvedValueOnce({ requestId, firstSave: false, assessment, comparison: [] });
  const api = createCompanyPrioritiesNative(child, call)(evidence, () => true);
  await expect(api.read()).rejects.toBe('unavailable');
  for (const url of ['https://192.0.25.4/site', 'https://192.0.255.1/', 'https://192.0.6404/site',
    'https://@example.org/path', 'https://example.org/with space', 'https://example.org/path?',
    'https://example.org/path#', 'https://[::1]/path']) {
    await expect(api.review(personalChange(url))).rejects.toBe('unavailable');
  }
  expect(call).toHaveBeenCalledTimes(1);
  await expect(api.review(personalChange('https://192.1.25.4/site'))).resolves.toMatchObject({ requestId });
  expect(call).toHaveBeenCalledTimes(2);
});
