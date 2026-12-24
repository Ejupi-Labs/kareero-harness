import { isGoalId } from './local-goals';
import { replyLimit, replyResponseLabels, validReplyNote, type ReplyDraft } from './employer-reply';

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

export type CampaignEmailResult = { status: 'proved_empty' }
  | { status: 'accepted' | 'uncertain'; reference: string; preview: string };

function exactFields(value: unknown, fields: readonly string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));
}

export type PersonalHistorySummary = {
  goalId: string; campaignId: string; assessmentId: string; posting: PostingReference;
  activeCount: number; withdrawnCount: number; latest: ReportFields | null; unsettled: boolean;
};

function reportCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 20;
}

export function checkedPersonalHistoryReturn(raw: unknown, entry: string, goal: string,
  selected: { campaignId: string; assessmentId: string; reference?: PostingReference },
): { entry: string; summary: PersonalHistorySummary | null } | null {
  if (!exactFields(raw, ['entry', 'summary']) || raw.entry !== entry) return null;
  if (raw.summary === null) return { entry, summary: null };
  const row = raw.summary;
  if (!exactFields(row, ['goalId', 'campaignId', 'assessmentId', 'posting', 'activeCount', 'withdrawnCount', 'latest', 'unsettled'])
    || row.goalId !== goal || row.campaignId !== selected.campaignId || row.assessmentId !== selected.assessmentId
    || !reportCount(row.activeCount) || !reportCount(row.withdrawnCount) || row.activeCount + row.withdrawnCount > 20
    || typeof row.unsettled !== 'boolean') return null;
  const posting = row.posting;
  if (!selected.reference || !exactFields(posting, ['goalTitle', 'title', 'organization', 'sourceUrl'])
    || !samePosting(posting, selected.reference)) return null;
  let latest: ReportFields | null = null;
  if (row.activeCount === 0) {
    if (row.latest !== null) return null;
  } else {
    const report = row.latest;
    if (!exactFields(report, ['reportedChannel', 'applicationDate']) || typeof report.reportedChannel !== 'string'
      || !Object.hasOwn(channelLabels, report.reportedChannel)
      || !(report.applicationDate === null || typeof report.applicationDate === 'string' && calendarDate(report.applicationDate))) return null;
    latest = { reportedChannel: report.reportedChannel as Channel, applicationDate: report.applicationDate };
  }
  return { entry, summary: { goalId: goal, campaignId: selected.campaignId, assessmentId: selected.assessmentId,
    posting: { ...selected.reference }, activeCount: row.activeCount, withdrawnCount: row.withdrawnCount, latest, unsettled: row.unsettled } };
}

export function checkedCampaignEmail(raw: unknown, posting: PostingReference): CampaignEmailResult | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const row = raw as Record<string, unknown>;
  if (!exactFields(row.posting, ['goalTitle', 'title', 'organization', 'sourceUrl']) || !samePosting(row.posting, posting)) return null;
  if (row.status === 'proved_empty' && exactFields(row, ['status', 'posting'])) return { status: 'proved_empty' };
  if (row.status !== 'accepted' && row.status !== 'uncertain') return null;
  const fields = ['status', 'posting', 'reference', 'preview'];
  if (row.status === 'uncertain') {
    if (row.receipt !== null) return null;
    fields.push('receipt');
  }
  if (!exactFields(row, fields) || !isGoalId(row.reference) || row.reference.length !== 36 || typeof row.preview !== 'string' ||
      row.preview !== posting.title || !row.preview.length || row.preview.length > 800 ||
      [...row.preview].length > 400 || /[\p{Cc}\p{Cs}]/u.test(row.preview)) return null;
  return { status: row.status, reference: row.reference, preview: row.preview };
}

export function calendarDate(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value.startsWith('0000-')) return false;
  const date = new Date(value + 'T00:00:00Z');
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
}

export type CampaignHistoryReply = ReplyDraft & { revision: number; recordedAt: string };
const replyRecording = /^\d{4}-\d{2}-\d{2}T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d{0,8}[1-9])?Z$/u;

export function checkedCampaignHistoryReplies(raw: unknown, posting: PostingReference, attempt: string): CampaignHistoryReply[] | null {
  if (!exactFields(raw, ['posting', 'reference', 'replies']) || !isGoalId(attempt) || attempt.length !== 36 || raw.reference !== attempt
      || !exactFields(raw.posting, ['goalTitle', 'title', 'organization', 'sourceUrl']) || !samePosting(raw.posting, posting)
      || !Array.isArray(raw.replies) || raw.replies.length > replyLimit) return null;
  const replies: CampaignHistoryReply[] = [];
  let previous: number | undefined;
  for (const row of raw.replies) {
    if (!exactFields(row, ['revision', 'response', 'receivedOn', 'note', 'recordedAt'])
        || typeof row.revision !== 'number' || !Number.isSafeInteger(row.revision) || row.revision < 2
        || (previous !== undefined && row.revision >= previous)
        || typeof row.response !== 'string' || !Object.hasOwn(replyResponseLabels, row.response)
        || !(row.receivedOn === null || typeof row.receivedOn === 'string' && calendarDate(row.receivedOn))
        || !validReplyNote(row.note) || typeof row.recordedAt !== 'string' || replyRecording.exec(row.recordedAt)?.[0] !== row.recordedAt
        || !calendarDate(row.recordedAt.slice(0, 10))) return null;
    replies.push({ revision: row.revision, response: row.response as ReplyDraft['response'],
      receivedOn: row.receivedOn, note: row.note, recordedAt: row.recordedAt });
    previous = row.revision;
  }
  return replies;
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
