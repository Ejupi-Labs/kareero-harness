import { describe, expect, it, vi } from 'vitest';
import { personalReportResponses, type ReportResponseRequest } from './personal-report-responses';
import type { OriginalReportReceipt } from './previous-report-saves';

const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const child = id(1), other = id(2);
const posting = { title: 'Materials researcher', organization: 'Harbour Lab', goalTitle: 'Research roles',
  sourceUrl: 'https://example.test/jobs/a' };
const twin = { ...posting, sourceUrl: 'https://example.test/jobs/b' };
const identity = { reportId: id(3), originalRequestId: id(4) };
const report = { reportId: identity.reportId, revision: 1, savedAt: '2026-03-01T10:00:00Z', changedAt: '2026-03-01T10:00:00Z',
  origin: 'applicant_reported', reportedChannel: 'email', applicationDate: '2024-02-29', withdrawn: false } as const;
const original: OriginalReportReceipt = { kind: 'committed_original', report, requestId: identity.originalRequestId, posting };
const offer = { posting, identity, expectedRevision: 1, expectedSequence: 0, requestId: id(5) };
const request: ReportResponseRequest = { ...identity, requestId: offer.requestId, expectedRevision: 1, expectedSequence: 0,
  response: 'interview', receivedOn: '2024-02-29', note: 'First line\n<em>literal</em>' };
const entry = { requestId: request.requestId, sequence: 1, reportRevision: 1, response: request.response,
  receivedOn: request.receivedOn, note: request.note, recordedAt: '2026-03-01T15:00:00.123456Z' };
const saved = { kind: 'committed_response', posting, ...identity, entry };
const empty = { posting, ...identity, current: report, entries: [], continuation: null, total: 0 };

describe('personal report response native contract', () => {
  it('uses the exact child envelope for a passive offer, one Save and a later exact Check', async () => {
    const call = vi.fn().mockResolvedValueOnce(offer).mockResolvedValueOnce({ kind: 'unconfirmed' }).mockResolvedValueOnce(saved);
    const port = personalReportResponses(call, posting);
    expect(await port.offer(child, original, report)).toEqual(offer);
    expect(await port.save(child, original, report, request)).toEqual({ kind: 'unconfirmed' });
    expect(await port.check(other, original, report, request)).toEqual(saved);
    expect(call.mock.calls).toEqual([
      ['offer_prior_application_report_response', { input: { child, identity, expectedRevision: 1 } }],
      ['save_prior_application_report_response', { input: { child, request } }],
      ['check_prior_application_report_response', { input: { child: other, request } }],
    ]);
  });

  it('distinguishes empty from unavailable and joins only one stable, contiguous timeline', async () => {
    const call = vi.fn().mockResolvedValueOnce(empty).mockResolvedValueOnce(null);
    const port = personalReportResponses(call, posting);
    expect(await port.read(child, original, report)).toEqual([]);
    expect(await port.read(child, original, report)).toBeNull();
    const current = { ...report, revision: 2, changedAt: '2026-03-02T10:00:00Z', withdrawn: true };
    const entries = Array.from({ length: 21 }, (_, i) => ({ ...entry, requestId: id(i + 10), sequence: i + 1 }));
    const first = { ...empty, current, total: 21, entries: entries.slice(0, 20), continuation: 20 };
    const last = { ...first, entries: entries.slice(20), continuation: null };
    for (const tail of [last, { ...last, posting: twin }, { ...last, total: 22 }, { ...last, extra: true },
      { ...last, reportId: id(99) }, { ...last, continuation: 20 }, { ...last, current: report },
      { ...last, entries: [entries[0]] }, { ...last, entries: [{ ...entries[20], reportRevision: 2 }] },
      { ...last, entries: [{ ...entries[20], requestId: entries[0].requestId }] },
      { ...last, entries: [{ ...entries[20], recordedAt: '2026-04-31T12:00:00Z' }] }]) {
      const page = vi.fn().mockResolvedValueOnce(first).mockResolvedValueOnce(tail);
      expect(await personalReportResponses(page, posting).read(child, original, current)).toEqual(tail === last ? entries : null);
      expect(page.mock.calls).toEqual([null, 20].map(afterSequence =>
        ['read_prior_application_report_responses', { input: { child, identity, afterSequence } }]));
    }
  });

  it('rejects crossed and malformed offers, requests and receipts, and does not turn a Check into stale', async () => {
    for (const raw of [null, { ...offer, posting: twin }, { ...offer, identity: { ...identity, extra: 1 } },
      { ...offer, requestId: original.requestId }, { ...offer, expectedSequence: 512 }, { ...offer, expectedRevision: 2 }]) {
      expect(await personalReportResponses(vi.fn().mockResolvedValue(raw), posting).offer(child, original, report)).toBeNull();
    }
    const call = vi.fn(), port = personalReportResponses(call, posting);
    for (const bad of [{ ...request, child }, { ...request, originalRequestId: id(70) }, { ...request, expectedSequence: 0.5 },
      { ...request, response: 'sent' }, { ...request, receivedOn: '2025-02-29' }, { ...request, note: ' surrounding ' },
      { ...request, note: 'control\u0000' }, { ...request, note: 'x'.repeat(2001) }]) {
      expect(await port.save(child, original, report, bad as ReportResponseRequest)).toEqual({ kind: 'unavailable' });
    }
    expect(call).not.toHaveBeenCalled();
    for (const raw of [null, { ...saved, posting: twin }, { ...saved, originalRequestId: id(83) }, { ...saved, extra: true },
      { ...saved, entry: { ...entry, requestId: id(87) } }, { ...saved, entry: { ...entry, sequence: 2 } },
      { ...saved, entry: { ...entry, note: 'different' } }, { ...saved, entry: { ...entry, reportRevision: 2 } },
      { ...saved, entry: { ...entry, recordedAt: '2026-03-02T12:00:00+02:00' } }, { kind: 'stale' }]) {
      call.mockResolvedValueOnce(raw);
      expect(await port.check(child, original, report, request)).toEqual({ kind: 'unavailable' });
    }
    call.mockResolvedValueOnce({ kind: 'stale' });
    expect(await port.save(child, original, report, request)).toEqual({ kind: 'stale' });
  });
});
