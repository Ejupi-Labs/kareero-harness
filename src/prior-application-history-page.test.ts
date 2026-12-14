import { expect, it } from 'vitest';
import { checkedHistoryPage } from './prior-application-history-page';

const posting = { title: 'Assistant', goalTitle: 'Operations', organization: null, sourceUrl: 'https://work.example.test/1' };
const report = { reportId: '9135645e-14e4-4a56-ae70-7e2bb3614df2', origin: 'applicant_reported', reportedChannel: 'email',
  applicationDate: null, revision: 1, savedAt: '2026-03-01T00:00:00Z', changedAt: '2026-03-01T00:00:00Z', withdrawn: false };
const attempt = { reference: 'Application 1', preview: 'The original preview', outcome: 'Submitted', receipt: null };
const page = { posting, reports: [report], attempts: [attempt], continuation: null };
const fromNative = (raw: unknown) => checkedHistoryPage(raw, posting, '', new Set(), true);

it.each([
  ['missing continuation', { ...page, continuation: undefined }],
  ['short page with another cursor', { ...page, continuation: 'q'.repeat(64) }],
  ['report ID in place of its issued cursor', { ...page, continuation: report.reportId }],
  ['too many reports', { ...page, reports: Array(21).fill(report) }],
  ['wrong employer', { ...page, posting: { ...posting, organization: 'Another employer' } }],
  ['missing native revision', { ...page, reports: [{ ...report, revision: undefined }] }],
  ['unattributed origin', { ...page, reports: [{ ...report, origin: 'sent' }] }],
  ['invalid calendar date', { ...page, reports: [{ ...report, applicationDate: '2026-02-29' }] }],
  ['invalid change time', { ...page, reports: [{ ...report, changedAt: '2026-02-29T00:00:00Z' }] }],
  ['missing disposition', { ...page, reports: [{ ...report, withdrawn: null }] }],
  ['missing attempt facet', { ...page, attempts: undefined }],
  ['too many attempts', { ...page, attempts: Array(21).fill(attempt) }],
  ['oversized UTF-8 preview', { ...page, attempts: [{ ...attempt, preview: '🍞'.repeat(16_384) }] }],
  ['incomplete attempt receipt', { ...page, attempts: [{ ...attempt, receipt: '' }] }],
])('refuses the whole native History page with %s', (_reason, raw) => {
  expect(fromNative(raw)).toBeNull();
});

it('accepts a complete native page at the inclusive attempt row and UTF-8 byte bounds', () => {
  const attempts = Array.from({ length: 20 }, () => ({ reference: 'r', preview: 'p', outcome: 's', receipt: null }));
  attempts[0].preview += 'é'.repeat((65_536 - 60) / 2);
  expect(fromNative({ ...page, attempts })).toBeTruthy();
  attempts[0].preview += 'p';
  expect(fromNative({ ...page, attempts })).toBeNull();
});
