import { isGoalId } from './local-goals';

export type PostingReference = { goalTitle: string; title: string; organization: string | null; sourceUrl: string };

export const channelLabels = { employer_website: 'Employer website', email: 'Email', other: 'Other', unknown: 'Unknown' };
export type Channel = keyof typeof channelLabels;
type ReportFields = { reportedChannel: Channel; applicationDate: string | null };
export type ReportRequest = Readonly<ReportFields & { requestId: string }>;
export type ApplicantReport = ReportFields & { reportId: string; origin: 'applicant_reported'; savedAt: string;
  revision?: number; changedAt?: string; withdrawn?: boolean };
type Attempt = { reference: string; preview: string; outcome: string; receipt: string | null };
export type HistoryPage = { posting: PostingReference; reports: ApplicantReport[]; attempts: Attempt[]; continuation?: string | null };

export function samePosting(raw: unknown, expected: PostingReference): boolean {
  if (!raw || typeof raw !== 'object') return false;
  const row = raw as Partial<PostingReference>;
  return row.goalTitle === expected.goalTitle && row.title === expected.title &&
    row.organization === expected.organization && row.sourceUrl === expected.sourceUrl;
}

export function calendarDate(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value.startsWith('0000-')) return false;
  const date = new Date(value + 'T00:00:00Z');
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
}

export function validReport(row: ApplicantReport): boolean {
  return !!row && isGoalId(row.reportId) && row.origin === 'applicant_reported' &&
    typeof row.reportedChannel === 'string' && Object.hasOwn(channelLabels, row.reportedChannel) &&
    (row.applicationDate === null || typeof row.applicationDate === 'string' && calendarDate(row.applicationDate)) &&
    typeof row.savedAt === 'string' && Number.isFinite(Date.parse(row.savedAt)) &&
    (row.revision === undefined && row.changedAt === undefined && row.withdrawn === undefined || validRevision(row));
}

const pageSize = 20;
const attemptBytesLimit = 65_536;
const encoder = new TextEncoder();
const recordTime = /^\d{4}-\d{2}-\d{2}T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/;

function validRecordTime(value: unknown): value is string {
  return typeof value === 'string' && recordTime.test(value) && calendarDate(value.slice(0, 10)) && Number.isFinite(Date.parse(value));
}

function validRevision(row: ApplicantReport) {
  return typeof row.revision === 'number' && Number.isSafeInteger(row.revision) && row.revision >= 1 &&
    typeof row.withdrawn === 'boolean' && validRecordTime(row.savedAt) && validRecordTime(row.changedAt);
}

function validAttempts(rows: Attempt[]) {
  let bytes = 0;
  if (!Array.isArray(rows) || rows.length > pageSize) return false;
  for (const row of rows) {
    if (!row) return false;
    const fields = [row.reference, row.preview, row.outcome];
    if (row.receipt !== null) fields.push(row.receipt);
    for (const field of fields) {
      if (typeof field !== 'string' || !field || field.length > attemptBytesLimit) return false;
      bytes += encoder.encode(field).byteLength;
      if (bytes > attemptBytesLimit) return false;
    }
  }
  return true;
}

export function checkedHistoryPage(raw: unknown, posting: PostingReference, lastReportId: string,
  seenCursors: ReadonlySet<string>, nativePage: boolean): HistoryPage | null {
  if (!raw || typeof raw !== 'object') return null;
  const page = raw as HistoryPage;
  if (!samePosting(page.posting, posting) || !Array.isArray(page.reports) || page.reports.length > pageSize ||
      !validAttempts(page.attempts)) return null;
  for (const row of page.reports) {
    if (!validReport(row) || row.reportId <= lastReportId) return null;
    if (nativePage && row.revision === undefined) return null;
    lastReportId = row.reportId;
  }
  const next = page.continuation;
  // Older injected one-page readers have no continuation field.
  if ((next === undefined && !nativePage) || next === null) return page;
  // Only native History issues a cursor. Carry the opaque token verbatim and
  // refuse cycles or a purported next page after a short result.
  return typeof next === 'string' && /^[A-Za-z0-9_-]{64}$/.test(next) &&
    page.reports.length === pageSize && !seenCursors.has(next) ? page : null;
}
