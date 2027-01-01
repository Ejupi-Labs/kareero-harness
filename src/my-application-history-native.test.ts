import { expect, it, vi } from 'vitest';
import { createOpenApplicationNative } from './open-application-native';
import { validHistoryDate } from './my-application-history-native';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import type { Invoke } from './local-goals';

const id = (n: number) => '87654321-4321-4321-8321-' + String(n).padStart(12, '0');
const child = { feature: 'followed_companies', useCurrent: work => work(id(1)),
  returnToParent: () => undefined, close() {} } satisfies SavedGoalFeatureEntry<'followed_companies'>;
const source = { name: 'Alder', officialDomain: 'alder.example', qualifier: 'Rail', publisher: 'Alder',
  sourceUrl: 'https://alder.example/jobs', finalUrl: 'https://alder.example/jobs', observedAt: 1,
  publisherDate: null, excerpt: 'Open applications welcome.', channel: { destination: 'rail@alder.example',
    scope: 'Rail', instructions: 'Tell us about your interest.', excerpt: 'Open applications welcome.' } };
const draft = { revision: 1, savedAt: 2, introduction: 'Hello',
  document: { fileVersionId: id(4), filename: 'CV.docx', format: 'docx' as const, contentDigest: 'f'.repeat(64) }, source };
const applied = { position: 1, report: 1, kind: 'applied', date: '2024-01-02', recordedAt: 2 };
const offer = { position: 2, report: 1, kind: 'offer', date: '2024-01-03', recordedAt: 3 };
const intent = { requestId: id(3), kind: 'applied' as const, date: '2024-01-02', report: 1 };

it('validates canonical calendar dates without coercion', () => {
  for (const date of ['1900-01-01', '2000-02-29', '2024-12-31']) expect(validHistoryDate(date)).toBe(true);
  for (const date of ['1899-12-31', '1900-02-29', '2023-02-29', '2024-2-01', '2024-04-31', '2024-01-01T00:00:00Z']) expect(validHistoryDate(date)).toBe(false);
});

it('reads only a complete consistent bounded event stream for the selected draft', async () => {
  const invoke = vi.fn<Invoke>();
  const native = createOpenApplicationNative(child, invoke).myHistory;
  const good = { status: 'history', requestId: id(3), events: [applied, offer] };
  invoke.mockResolvedValueOnce(good);
  expect(await native.read(id(2), draft, () => true)).toEqual(good);
  expect(invoke).toHaveBeenCalledWith('visit_my_application_history', { request: { operation: 'read', entry: id(1), evidence: id(2), draft } });
  for (const events of [[offer], [applied, { ...offer, position: 3 }], [applied, offer, { ...offer, position: 3 }],
    [applied, { ...offer, date: '2024-01-01' }], [applied, { ...offer, report: 2 }],
    [applied, { ...offer, kind: 'withdrawn' }, { ...offer, position: 3 }],
    [applied, { ...offer, kind: 'withdrawn' }],
    [applied, { ...offer, private: 'no' }], Array(65).fill(applied)]) {
    invoke.mockResolvedValueOnce({ ...good, events });
    expect(await native.read(id(2), draft, () => true)).toEqual({ status: 'unavailable' });
  }
  invoke.mockClear();
  expect(await native.read(id(2), { ...draft, revision: 0 }, () => true)).toEqual({ status: 'unavailable' });
  expect(invoke).not.toHaveBeenCalled();
});

it('settles only the exact frozen intent and never retries an ambiguous response', async () => {
  const invoke = vi.fn<Invoke>();
  const native = createOpenApplicationNative(child, invoke).myHistory;
  invoke.mockResolvedValueOnce({ status: 'saved', requestId: id(3), event: applied });
  expect(await native.save(id(2), intent, () => true)).toEqual({ status: 'saved', requestId: id(3), event: applied });
  expect(invoke).toHaveBeenCalledWith('visit_my_application_history', { request: { operation: 'save', entry: id(1), evidence: id(2), ...intent } });
  for (const value of [{ status: 'saved', requestId: id(4), event: applied },
    { status: 'saved', requestId: id(3), event: { ...applied, date: null } },
    { status: 'saved', requestId: id(3), event: { ...applied, position: 2 } },
    { status: 'not_saved', extra: true }, null]) {
    invoke.mockResolvedValueOnce(value);
    expect(await native.check(id(2), intent, () => true)).toEqual({ status: 'unconfirmed' });
  }
  expect(invoke).toHaveBeenCalledTimes(6);
  invoke.mockClear();
  expect(await native.save(id(2), { ...intent, date: '9999-12-31' }, () => true)).toEqual({ status: 'unconfirmed' });
  expect(await native.save(id(2), intent, () => false)).toEqual({ status: 'unconfirmed' });
  expect(invoke).not.toHaveBeenCalled();
});

it('requires a withdrawal to be undated before invoking any operation', async () => {
  const invoke = vi.fn<Invoke>();
  const native = createOpenApplicationNative(child, invoke).myHistory;
  const dated = { ...intent, kind: 'withdrawn' as const };
  expect(await native.save(id(2), dated, () => true)).toEqual({ status: 'unconfirmed' });
  expect(await native.check(id(2), dated, () => true)).toEqual({ status: 'unconfirmed' });
  expect(invoke).not.toHaveBeenCalled();
});

it('says that a save which waited too long was not saved, and nothing new about a check', async () => {
  const invoke = vi.fn<Invoke>().mockRejectedValue('busy');
  const native = createOpenApplicationNative(child, invoke).myHistory;
  expect(await native.save(id(2), intent, () => true)).toEqual({ status: 'not_saved' });
  expect(await native.check(id(2), intent, () => true)).toEqual({ status: 'unconfirmed' });
  expect(await native.read(id(2), draft, () => true)).toEqual({ status: 'unavailable' });
});
