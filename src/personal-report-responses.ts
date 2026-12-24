import { replyLimit, replyResponseLabels, validReplyDay, validReplyNote, validReplyRecordingTime, type ReplyDraft } from './employer-reply';
import { isGoalId, type Invoke } from './local-goals';
import { personalReportIdentity, personalReportSummary, samePersonalPosting, samePersonalRevision } from './personal-report-changes';
import type { OriginalReportReceipt } from './previous-report-saves';
import type { ApplicantReport, PostingReference } from './prior-application-history-page';

type Identity = { reportId: string; originalRequestId: string };
export type ReportResponseOffer = Readonly<{ posting: PostingReference; identity: Identity;
  expectedRevision: number; expectedSequence: number; requestId: string }>;
export type ReportResponseRequest = Readonly<Identity & ReplyDraft & { requestId: string; expectedRevision: number; expectedSequence: number }>;
export type ReportResponseEntry = ReplyDraft & { requestId: string; sequence: number; reportRevision: number; recordedAt: string };
type Page = Identity & { posting: PostingReference; current: ApplicantReport; total: number;
  entries: ReportResponseEntry[]; continuation: number | null };
export type ReportResponseReceipt = Identity & { kind: 'committed_response'; posting: PostingReference; entry: ReportResponseEntry };
export type ReportResponseResult = ReportResponseReceipt | { kind: 'unavailable' | 'unconfirmed' | 'stale' };
export type ReportResponses = ReturnType<typeof personalReportResponses>;

const pageSize = 20;
const values = ['response', 'receivedOn', 'note'];
const identityFields = ['reportId', 'originalRequestId'];
const operationFields = ['requestId', 'expectedRevision', 'expectedSequence'];
const pageFields = ['posting', ...identityFields, 'current', 'total', 'entries', 'continuation'];

function exact(value: unknown, keys: string[]) {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
function sameIdentity(value: Identity, expected: Identity) {
  return value.reportId === expected.reportId && value.originalRequestId === expected.originalRequestId;
}
function freshId(value: unknown, identity: Identity) {
  return isGoalId(value) && value !== identity.originalRequestId && value !== identity.reportId;
}
function validIndex(value: number, max: number) {
  return Number.isSafeInteger(value) && value >= 0 && value <= max;
}
export function validResponseChoice(draft: Partial<ReplyDraft>): draft is ReplyDraft {
  return typeof draft.response === 'string' && Object.hasOwn(replyResponseLabels, draft.response) &&
    (draft.receivedOn === null || validReplyDay(draft.receivedOn)) && validReplyNote(draft.note);
}
function rowMatches(row: ReportResponseEntry, identity: Identity, sequence: number, maxRevision: number) {
  return exact(row, ['requestId', 'sequence', 'reportRevision', ...values, 'recordedAt']) &&
    freshId(row.requestId, identity) && row.sequence === sequence && validIndex(row.reportRevision, maxRevision) &&
    row.reportRevision > 0 && validResponseChoice(row) && validReplyRecordingTime(row.recordedAt);
}

/** Each read and operation uses only the selected report's child authority. */
export function personalReportResponses(call: Invoke, selected: PostingReference) {
  const posting = { ...selected };
  async function read(child: string, original: OriginalReportReceipt, current: ApplicantReport) {
    const identity = personalReportIdentity(child, original, current, posting);
    if (!identity) return null;
    const entries: ReportResponseEntry[] = [];
    const seen = new Set<string>();
    let total: number | undefined;
    while (entries.length < replyLimit) {
      const page = await call('read_prior_application_report_responses', {
        input: { child, identity, afterSequence: entries.length || null },
      }) as Page;
      if (!exact(page, pageFields) || !sameIdentity(page, identity) || !samePersonalPosting(page.posting, posting) ||
          !personalReportSummary(page.current) || !samePersonalRevision(page.current, current) || !validIndex(page.total, replyLimit) ||
          (total !== undefined && page.total !== total) || !Array.isArray(page.entries) ||
          page.entries.length !== Math.min(pageSize, page.total - entries.length)) return null;
      total = page.total;
      for (const row of page.entries) {
        if (!rowMatches(row, identity, entries.length + 1, current.revision! - Number(current.withdrawn)) ||
            seen.has(row.requestId) || row.reportRevision < (entries.at(-1)?.reportRevision ?? 1)) return null;
        seen.add(row.requestId);
        entries.push(structuredClone(row));
      }
      if (page.continuation === null) return entries.length === total ? entries : null;
      if (page.continuation !== entries.length || entries.length >= total) return null;
    }
    return null;
  }
  async function offer(child: string, original: OriginalReportReceipt, current: ApplicantReport) {
    const identity = personalReportIdentity(child, original, current, posting);
    if (!identity || current.withdrawn) return null;
    const expectedRevision = current.revision;
    const raw = await call('offer_prior_application_report_response', { input: { child, identity, expectedRevision } }) as ReportResponseOffer;
    return exact(raw, ['posting', 'identity', ...operationFields]) && samePersonalPosting(raw.posting, posting) &&
      exact(raw.identity, identityFields) && sameIdentity(raw.identity, identity) && raw.expectedRevision === expectedRevision &&
      validIndex(raw.expectedSequence, replyLimit - 1) && freshId(raw.requestId, identity) ? structuredClone(raw) : null;
  }
  async function observe(command: 'save_prior_application_report_response' | 'check_prior_application_report_response',
    child: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportResponseRequest): Promise<ReportResponseResult> {
    const identity = personalReportIdentity(child, original, previous, posting);
    if (!identity || previous.withdrawn || !exact(request, [...identityFields, ...operationFields, ...values]) ||
        !sameIdentity(request, identity) || !freshId(request.requestId, identity) || request.expectedRevision !== previous.revision ||
        !validIndex(request.expectedSequence, replyLimit - 1) || !validResponseChoice(request)) return { kind: 'unavailable' };
    const frozen = Object.freeze({ ...request });
    const raw = await call(command, { input: { child, request: frozen } }) as ReportResponseResult;
    if (exact(raw, ['kind']) && raw.kind === 'unconfirmed') return { kind: 'unconfirmed' };
    if (exact(raw, ['kind']) && raw.kind === 'stale' && command === 'save_prior_application_report_response') return { kind: 'stale' };
    if (exact(raw, ['kind', 'posting', ...identityFields, 'entry']) && raw.kind === 'committed_response' &&
        sameIdentity(raw, identity) && samePersonalPosting(raw.posting, posting) &&
        rowMatches(raw.entry, identity, frozen.expectedSequence + 1, frozen.expectedRevision) &&
        raw.entry.reportRevision === frozen.expectedRevision && raw.entry.requestId === frozen.requestId &&
        raw.entry.response === frozen.response && raw.entry.receivedOn === frozen.receivedOn && raw.entry.note === frozen.note) {
      return structuredClone(raw);
    }
    return { kind: 'unavailable' };
  }
  return { read, offer,
    save: (child: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportResponseRequest) =>
      observe('save_prior_application_report_response', child, original, previous, request),
    check: (child: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportResponseRequest) =>
      observe('check_prior_application_report_response', child, original, previous, request),
  };
}
