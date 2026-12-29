import { describe, expect, it, vi } from 'vitest';
import { personalReportChanges, type ReportChangeRequest } from './personal-report-changes';
import type { ApplicantReport } from './prior-application-history-page';
import type { OriginalReportReceipt } from './previous-report-saves';

const id = (n: number) => '7f186598-6019-48b4-890c-' + String(n).padStart(12, '0');
const entry = id(1), other = id(2);
const posting = { title: 'Baker', organization: 'Harbour Bakery', goalTitle: 'Baking',
  sourceUrl: 'https://boards.greenhouse.io/harbour/jobs/101' };
const twin = { ...posting, sourceUrl: 'https://boards.greenhouse.io/harbour/jobs/102' };
const identity = { reportId: id(3), originalRequestId: id(4) };
const savedAt = '2026-03-01T10:00:00Z';
const first = { reportId: identity.reportId, revision: 1, savedAt, changedAt: savedAt, origin: 'applicant_reported',
  reportedChannel: 'email', applicationDate: '2024-02-29', withdrawn: false } as const;
const original: OriginalReportReceipt = { kind: 'committed_original', requestId: id(4), report: first, posting };
const next = { ...first, revision: 2, changedAt: '2026-03-02T10:00:00Z', reportedChannel: 'employer_website', applicationDate: null } as const;
const last = { ...next, revision: 3, changedAt: '2026-03-03T10:00:00Z', withdrawn: true };
const correction = { ...identity, requestId: id(5), action: 'correct', expectedRevision: 1,
  reportedChannel: 'employer_website', applicationDate: null } as const;
const withdrawal = { ...identity, requestId: id(6), action: 'withdraw', expectedRevision: 2 } as const;
const saved = { kind: 'committed_change', action: 'correct', requestId: id(5), originalRequestId: id(4), posting, report: next };
const withdrawn = { ...saved, action: 'withdraw', requestId: id(6), report: last };
const recorded = { requestId: id(4), action: 'recorded', report: first };
const corrected = { requestId: id(5), action: 'corrected', report: next };
const terminal = { requestId: id(6), action: 'withdrawn', report: last };
const history = { posting, ...identity, current: last, entries: [recorded, corrected, terminal],
  continuation: null, changeAllowed: false };

describe('personal application changes', () => {
  it('uses the exact original for a correction, passive check and deliberate withdrawal', async () => {
    const offer = { identity, posting, action: 'correct', expectedRevision: 1, requestId: id(5) };
    const call = vi.fn().mockResolvedValueOnce(offer).mockResolvedValueOnce({ kind: 'unconfirmed' })
      .mockResolvedValueOnce(saved).mockResolvedValueOnce(withdrawn).mockResolvedValueOnce(saved);
    const port = personalReportChanges(call, posting);
    expect(await port.offer(entry, original, first, 'correct')).toBe(id(5));
    expect(await port.save(entry, original, first, correction)).toEqual({ kind: 'unconfirmed' });
    expect(await port.check(entry, original, first, correction)).toEqual(saved);
    expect(await port.save(entry, original, next, withdrawal)).toEqual(withdrawn);
    expect(await port.check(other, original, first, correction)).toEqual(saved);
    expect(call.mock.calls).toEqual([
      ['offer_prior_application_report_change', { input: { entry, identity, action: 'correct', expectedRevision: 1 } }],
      ['save_prior_application_report_change', { input: { entry, request: correction } }],
      ['check_prior_application_report_change', { input: { entry, request: correction } }],
      ['save_prior_application_report_change', { input: { entry, request: withdrawal } }],
      ['check_prior_application_report_change', { input: { entry: other, request: correction } }],
    ]);
  });

  it('keeps every attributable change in order without mistaking the current value for the first', async () => {
    const call = vi.fn().mockResolvedValue(history);
    const result = await personalReportChanges(call, posting).read(entry, original, last);
    expect(result).toEqual({ entries: history.entries, changeAllowed: false });
    expect(result?.entries).not.toBe(history.entries);
    expect(call.mock.calls).toEqual([['read_prior_application_report_changes', { input: { entry, identity, afterRevision: null } }]]);
  });

  it('binds each later page to the same child, immutable first receipt, last known revision and permission', async () => {
    const entries = Array.from({ length: 21 }, (_, index) => index ? {
      requestId: id(30 + index), action: 'corrected', report: { ...next, revision: index + 1,
        reportedChannel: index % 2 ? 'other' : 'email' } as ApplicantReport,
    } : recorded);
    const current = entries[20].report;
    const start = { ...history, current, entries: entries.slice(0, 20), continuation: 20, changeAllowed: true };
    const end = { ...start, entries: entries.slice(20), continuation: null };
    for (const final of [end, { ...end, current: { ...current, revision: 22 } }, { ...end, posting: twin },
      { ...end, changeAllowed: false }, { ...end, continuation: 20 }, { ...end, entries: [entries[19]] }]) {
      const call = vi.fn().mockResolvedValueOnce(start).mockResolvedValueOnce(final);
      const read = await personalReportChanges(call, posting).read(entry, original, current);
      expect(read).toEqual(final === end ? { entries, changeAllowed: true } : null);
      expect(call.mock.calls).toEqual([null, 20].map(afterRevision =>
        ['read_prior_application_report_changes', { input: { entry, identity, afterRevision } }]));
    }
  });

  it('rejects gaps, recrossed identities, identical or invalid corrections, and changes following withdrawal', async () => {
    for (const mutation of [
      { posting: twin }, { reportId: id(56) }, { originalRequestId: id(57) }, { changeAllowed: true },
      { entries: [recorded, terminal] }, { entries: [corrected, terminal] }, { continuation: 3 },
      { entries: [recorded, { ...corrected, requestId: id(4) }, terminal] },
      { entries: [{ ...recorded, report: { ...first, reportedChannel: 'other' } }, corrected, terminal] },
      { entries: [recorded, { ...corrected, report: { ...next, applicationDate: '2025-02-29' } }, terminal] },
      { entries: [recorded, { ...corrected, report: { ...first, revision: 2 } }, terminal] },
      { entries: [recorded, { ...terminal, report: { ...first, withdrawn: true, revision: 2 } }, terminal] },
      { entries: [recorded, { ...corrected, report: { ...next, changedAt: '2020-03-01T10:00:00Z' } }, terminal] },
      { entries: [recorded, { ...corrected, report: { ...next, reportedChannel: 'other' } }, terminal] },
      { current: { ...last, withdrawn: false } }, { irrelevant: true },
    ]) {
      const call = vi.fn().mockResolvedValue({ ...history, ...mutation });
      expect(await personalReportChanges(call, posting).read(entry, original, last)).toBeNull();
      expect(call).toHaveBeenCalledOnce();
    }
  });

  it('never sends a surplus field or a stale, unchanged, withdrawn, crossed or impossible edit', async () => {
    const call = vi.fn();
    const port = personalReportChanges(call, posting);
    for (const bad of [{ ...correction, reportedChannel: 'email', applicationDate: first.applicationDate },
      { ...correction, originalRequestId: id(77) }, { ...correction, expectedRevision: 2 },
      { ...correction, applicationDate: undefined }, { ...correction, action: 'withdraw' },
      { ...correction, reportedChannel: 'fake' }, { ...correction, applicationDate: '2025-02-29' },
      { ...correction, reportId: id(30) }, { ...correction, requestId: id(4) }, { ...correction, extra: true }]) {
      expect(await port.save(entry, original, first, bad as ReportChangeRequest)).toEqual({ kind: 'unavailable' });
    }
    expect(await port.offer(entry, original, last, 'correct')).toBeNull();
    expect(await port.offer(entry, { ...original, posting: twin }, first, 'withdraw')).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });

  it('does not trust an offer or receipt from a different operation and never repeats a write', async () => {
    const offer = { identity, posting, action: 'correct', expectedRevision: 1, requestId: id(5) };
    for (const mutation of [{ posting: twin }, { identity: { ...identity, reportId: other } },
      { requestId: id(4) }, { action: 'withdraw' }, { expectedRevision: 2 }, { extra: 'unexpected' }]) {
      const call = vi.fn().mockResolvedValue({ ...offer, ...mutation });
      expect(await personalReportChanges(call, posting).offer(entry, original, first, 'correct')).toBeNull();
    }
    for (const reply of [null, {}, withdrawn, { ...saved, report: last }, { ...saved, posting: twin },
      { ...saved, requestId: id(6) }, { ...saved, originalRequestId: id(7) }, { ...saved, report: first },
      { ...saved, report: { ...next, applicationDate: first.applicationDate } },
      { ...saved, report: { ...next, savedAt: next.changedAt } }, { ...saved, report: { ...next, withdrawn: true } }]) {
      const call = vi.fn().mockResolvedValue(reply);
      const port = personalReportChanges(call, posting);
      expect(await port.save(entry, original, first, correction)).toEqual({ kind: 'unavailable' });
      expect(call).toHaveBeenCalledOnce();
    }
  });
});
